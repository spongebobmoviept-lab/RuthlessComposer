//! Sign-ins that a person typed. They stay in memory until the program closes, or in the
//! keychain of this computer when that was asked for. Never in a file, a log or an answer.
use crate::engine::{Engine, read_json, write_json};
use crate::http::{Login, slow};
use crate::sys::{self, Place};
use c4_ctx::{AreaError, AreaResult, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SERVICE: &str = "c4composer-network";

#[derive(Default)]
pub struct Logins(Mutex<BTreeMap<String, Login>>);

fn keychain_on() -> bool {
    !cfg!(test) && std::env::var("C4NET_KEYCHAIN").as_deref() != Ok("off")
}
/// Which sign-ins the keychain has: only the device and the user name.
type Index = BTreeMap<String, String>;
fn index(dir: &Path) -> Index {
    read_json(&dir.join("sign-ins.json")).unwrap_or_default()
}

async fn keychain<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    if !keychain_on() {
        return Err("the keychain is switched off".into());
    }
    tokio::task::spawn_blocking(f).await.map_err(|_| "the keychain did not answer".to_string())?
}
fn entry(key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, key).map_err(|e| e.to_string())
}

impl Logins {
    /// `key` names the use and the device: `camera:00:0F:FF:01:02:03`, `ssh:10.0.0.5:22`.
    pub async fn get(&self, dir: &Path, key: &str) -> Option<Login> {
        if let Some(l) = self.0.lock().unwrap().get(key) {
            return Some(l.clone());
        }
        let user = index(dir).get(key)?.clone();
        let k = key.to_string();
        let password = keychain(move || entry(&k)?.get_password().map_err(|e| e.to_string())).await.ok()?;
        let l = Login { user, password };
        self.0.lock().unwrap().insert(key.into(), l.clone());
        Some(l)
    }
    /// Keep it. Says where it is kept, in words.
    pub async fn set(&self, dir: &Path, key: &str, l: Login, remember: bool) -> &'static str {
        self.0.lock().unwrap().insert(key.into(), l.clone());
        if !remember {
            return "until the program closes";
        }
        let k = key.to_string();
        let password = l.password.clone();
        match keychain(move || entry(&k)?.set_password(&password).map_err(|e| e.to_string())).await {
            Ok(()) => {
                let mut i = index(dir);
                i.insert(key.into(), l.user);
                let _ = write_json(&dir.join("sign-ins.json"), &i);
                "in the keychain of this computer"
            }
            Err(_) => "until the program closes, because this computer has no keychain that answers",
        }
    }
    pub async fn forget(&self, dir: &Path, key: &str) {
        self.0.lock().unwrap().remove(key);
        let mut i = index(dir);
        if i.remove(key).is_some() {
            let _ = write_json(&dir.join("sign-ins.json"), &i);
            let k = key.to_string();
            let _ = keychain(move || entry(&k)?.delete_credential().map_err(|e| e.to_string())).await;
        }
    }
    /// Is there one, and for which user? Never the password.
    pub fn who(&self, dir: &Path, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).map(|l| l.user.clone()).or_else(|| index(dir).get(key).cloned())
    }
    /// Every sign-in the program has: device and user name.
    pub fn list(&self, dir: &Path) -> Value {
        let saved = index(dir);
        let mut all: BTreeMap<String, (String, bool)> = self.0.lock().unwrap().iter().map(|(k, l)| (k.clone(), (l.user.clone(), saved.contains_key(k)))).collect();
        for (k, u) in &saved {
            all.entry(k.clone()).or_insert((u.clone(), true));
        }
        json!({ "sign_ins": all.into_iter().map(|(k, (u, s))| json!({ "device": k, "user": u, "saved": s })).collect::<Vec<_>>() })
    }
}

/// Whose sign-in it is.
#[derive(Clone, Debug, PartialEq)]
enum Owner {
    /// One device, whatever address it has.
    Device(String),
    /// An address in the house with this router.
    House(String),
    /// An address, for as long as the program runs and this computer stays where it is.
    Here,
}
/// When a kept sign-in was last seen to fit its address, and where that was when a person typed it.
#[derive(Default)]
pub struct Sure(pub Mutex<HashMap<(String, Ipv4Addr), (Instant, Option<Place>)>>);

/// The kept sign-in is of no use now: it has to be typed again. Not the same as "there is none".
pub const AGAIN: &str = "sign_in_again";

impl Engine {
    /// The names under which a sign-in for this address can be kept, the best first.
    fn owners(&self, what: &str, host: &str) -> Vec<(String, Owner)> {
        let mac = self.device(None, Some(host)).map(|d| d.mac).unwrap_or_default();
        let site = self.job.lock().unwrap().site.clone();
        let mut all = vec![(format!("{what}:{host}"), Owner::Here)];
        if !site.is_empty() {
            all.insert(0, (format!("{what}:{host}@{site}"), Owner::House(site)));
        }
        if !mac.is_empty() {
            all.insert(0, (format!("{what}:{mac}"), Owner::Device(mac)));
        }
        all
    }
    /// The kept sign-in for this address, but only when the same device still has it. The list can
    /// be of an earlier day, and another house can have the same addresses: a password never goes
    /// to a stranger.
    pub async fn login(&self, what: &str, host: &str) -> AreaResult<Option<Login>> {
        let Ok(ip) = host.parse::<Ipv4Addr>() else { return Ok(None) };
        let mut no = None;
        for (key, owner) in self.owners(what, host) {
            if self.logins.who(&self.dir, &key).is_none() {
                continue;
            }
            match self.fits(ip, &key, &owner).await {
                Ok(()) => {
                    if let Some(l) = self.logins.get(&self.dir, &key).await {
                        return Ok(Some(l));
                    }
                }
                Err(e) => no = no.or(Some(e)),
            }
        }
        no.map_or(Ok(None), Err)
    }
    async fn fits(&self, ip: Ipv4Addr, key: &str, owner: &Owner) -> AreaResult<()> {
        let id = (key.to_string(), ip);
        let (seen, typed) = self.sure.0.lock().unwrap().get(&id).cloned().unzip();
        if seen.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return Ok(());
        }
        let (now, typed) = (sys::place(ip).await, typed.flatten());
        let house = match owner {
            Owner::House(router) => router.clone(),
            _ => self.job.lock().unwrap().site.clone(),
        };
        let ok = match owner {
            Owner::Device(mac) if now.near => now.mac.as_ref() == Some(mac),
            Owner::Here => false,
            _ => now.router.as_ref() == Some(&house),
        };
        if ok || typed.as_ref().is_some_and(|t| t.same(&now)) {
            self.sure.0.lock().unwrap().insert(id, (Instant::now(), typed));
            return Ok(());
        }
        Err(match owner {
            _ if now.near && now.mac.is_none() => slow(&ip.to_string()),
            Owner::Device(_) if now.near => AreaError::new(409, "other_device", format!("Another device has the address {ip} now, so the kept sign-in was not sent to it. Scan again to see what it is.")),
            _ => AreaError::new(401, AGAIN, format!("This computer is on another network than when {ip} was found, so the kept sign-in was not sent. Type it again if this is the right device.")),
        })
    }
    /// Keep what a person typed and the device accepted. Says where it is kept, in words.
    pub async fn keep_login(&self, what: &str, host: &str, l: Login, remember: bool) -> &'static str {
        let (key, owner) = self.owners(what, host).swap_remove(0);
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            let here = sys::place(ip).await;
            self.sure.0.lock().unwrap().insert((key.clone(), ip), (Instant::now(), Some(here)));
        }
        let known = owner != Owner::Here;
        let kept = self.logins.set(&self.dir, &key, l, remember && known).await;
        if remember && !known { "until the program closes, because this device is not in the list yet" } else { kept }
    }
    /// The user name of the sign-in that is kept for this address.
    pub fn who(&self, what: &str, host: &str) -> Option<String> {
        self.owners(what, host).iter().find_map(|(key, _)| self.logins.who(&self.dir, key))
    }
    pub async fn forget_login(&self, what: &str, host: &str) {
        for (key, _) in self.owners(what, host) {
            self.logins.forget(&self.dir, &key).await;
        }
    }
    /// What came of a try with the kept sign-in. One that is refused is thrown away at once: some
    /// devices lock after a few wrong tries.
    pub async fn tried<T>(&self, what: &str, host: &str, r: AreaResult<T>) -> AreaResult<T> {
        match r {
            Err(e) if e.code == "sign_in_refused" => {
                self.forget_login(what, host).await;
                Err(AreaError::new(401, AGAIN, format!("{host} does not accept the kept user name and password any more. Type the new ones.")))
            }
            r => r,
        }
    }
}

/// What to say when a device wants a sign-in and there is none.
pub fn needed(host: &str) -> AreaError {
    AreaError::new(401, "sign_in_needed", format!("{host} wants a user name and a password."))
}
pub fn refused(host: &str) -> AreaError {
    AreaError::new(401, "sign_in_refused", format!("{host} did not accept this user name and password. Too many wrong tries can lock some devices for a while."))
}
pub fn typed(user: &str, password: &str) -> AreaResult<Login> {
    if user.trim().is_empty() || user.contains(['"', '\r', '\n', ':']) {
        return Err(AreaError::bad_request("Type the user name."));
    }
    Ok(Login { user: user.trim().into(), password: password.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn keeps_sign_ins_out_of_files() {
        let dir = std::env::temp_dir().join(format!("c4net-login-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let l = Logins::default();
        let said = l.set(&dir, "camera:10.77.0.20", typed("viewer", "made-up-word").unwrap(), true).await;
        assert!(said.contains("no keychain"));
        assert_eq!(l.get(&dir, "camera:10.77.0.20").await.unwrap().password, "made-up-word");
        assert!(!l.list(&dir).to_string().contains("made-up-word"));
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none(), "nothing may be written");
        l.forget(&dir, "camera:10.77.0.20").await;
        assert!(l.get(&dir, "camera:10.77.0.20").await.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(typed("a\r\nb", "x").is_err());
    }
}
