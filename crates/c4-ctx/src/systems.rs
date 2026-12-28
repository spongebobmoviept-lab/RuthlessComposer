//! The systems this computer has been connected to: name, way in, when last, and whether it is
//! marked look only. Kept in `systems.json` in the data folder, readable by this user only.

use crate::log::now_ms;
use crate::{AreaError, AreaResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// The way to a system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    /// Straight over the network.
    #[default]
    Local,
    /// Through the signed-in account.
    Remote,
}

/// One known system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct System {
    /// The controller's own id, or empty when it did not say.
    #[serde(default)]
    pub uuid: String,
    /// Address, or the controller id for a remote one.
    pub host: String,
    /// Port of a local one.
    #[serde(default)]
    pub port: u16,
    /// The way in used last.
    #[serde(default)]
    pub route: Route,
    /// The name the controller gives.
    #[serde(default)]
    pub name: String,
    /// Software version, when known.
    #[serde(default)]
    pub version: Option<String>,
    /// When it was last connected, milliseconds since 1970.
    #[serde(default)]
    pub last_seen_ms: u64,
    /// Look only: nothing on it can be changed from this program.
    #[serde(default)]
    pub read_only: bool,
    /// The version newer than this program knows on which a person allowed changes. The next one is asked about again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<String>,
}

/// The list. See [`Ctx::systems`](crate::Ctx::systems).
pub struct Systems {
    path: PathBuf,
    turn: Mutex<()>,
    now: Mutex<ForNow>,
}
/// Look only for one connection, as an AI asks for it. Never written to the list: what stays is a person's choice.
#[derive(Default)]
struct ForNow {
    /// The address that is about to be connected.
    next: Option<String>,
    /// The one it holds for, until somebody opens a system again or allows changes.
    open: Option<String>,
}

impl Systems {
    pub(crate) fn new(dir: PathBuf) -> Systems {
        Systems {
            path: dir.join("systems.json"),
            turn: Mutex::new(()),
            now: Mutex::default(),
        }
    }

    fn load(&self) -> AreaResult<Vec<System>> {
        match std::fs::read(&self.path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|_| {
                AreaError::internal(format!(
                    "The list of known systems is damaged ({}).",
                    self.path.display()
                ))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(AreaError::internal(format!(
                "The list of known systems cannot be read: {e}"
            ))),
        }
    }

    /// Every known system, the last used first.
    pub fn list(&self) -> AreaResult<Vec<System>> {
        let mut v = self.load()?;
        v.sort_by_key(|s| std::cmp::Reverse(s.last_seen_ms));
        Ok(v)
    }

    /// True when this system is marked look only, by its id or by its address. When the list cannot
    /// be read the answer is yes: a protection that cannot be checked is not skipped.
    pub fn is_read_only(&self, uuid: &str, host: &str) -> bool {
        if self.now.lock().unwrap().open.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(host)) {
            return true;
        }
        match self.load() {
            Ok(v) => v.iter().any(|s| s.read_only && is_it(s, uuid, host)),
            Err(_) => true,
        }
    }

    fn change(&self, f: impl FnOnce(&mut Vec<System>)) -> AreaResult<()> {
        let _turn = self.turn.lock().unwrap();
        let mut v = self.load()?;
        f(&mut v);
        write_private(&self.path, &serde_json::to_vec_pretty(&v)?)
    }

    /// Remember that this system was connected now. Its look-only mark stays as it was.
    pub(crate) fn seen(&self, mut s: System) -> AreaResult<()> {
        s.last_seen_ms = now_ms();
        self.change(|v| {
            // Marked under its id, or under its address before anybody knew its id: either way it stays marked.
            s.read_only = v.iter().any(|x| x.read_only && is_it(x, &s.uuid, &s.host));
            s.allowed = v.iter().find(|x| is_it(x, &s.uuid, &s.host)).and_then(|x| x.allowed.clone());
            // What only knew the address is this controller now.
            if !s.uuid.is_empty() && v.iter().any(|x| same_id(&x.uuid, &s.uuid)) {
                v.retain(|x| !(x.uuid.is_empty() && x.host.eq_ignore_ascii_case(&s.host)));
            }
            match v.iter_mut().find(|x| is_it(x, &s.uuid, &s.host)) {
                Some(x) => *x = s,
                None => v.push(s),
            }
        })
    }

    /// Mark whatever answers at this address look only before it is connected, so that nothing can be changed there
    /// from its first moment on. The entry goes by the address alone: [`Systems::seen`] hands its mark to the controller
    /// that answers. Another house that is known at the same address keeps what it has. Returns true when this call
    /// created the address mark, and false when one was already there (a person's, or an earlier attempt's): a caller
    /// that takes the mark back after a failed connect must do so only when this call created it, never a mark that
    /// was already in place, or it would strip a person's protection without a word.
    pub fn mark_before(&self, host: &str, port: u16) -> AreaResult<bool> {
        let mut created = false;
        self.change(|v| match v.iter_mut().find(|x| x.uuid.is_empty() && x.host.eq_ignore_ascii_case(host)) {
            Some(x) => x.read_only = true,
            None => { v.push(System { uuid: String::new(), host: host.to_string(), port, route: Route::Local, name: String::new(), version: None, last_seen_ms: 0, read_only: true, allowed: None }); created = true; }
        })?;
        Ok(created)
    }

    /// Look only from the first moment of the connection that comes next. `for_now`: for that connection alone, and nothing is
    /// saved. True when a mark was made that has to go when nothing answers, see [`Systems::look_undo`].
    pub fn look_first(&self, host: &str, port: u16, for_now: bool) -> AreaResult<bool> {
        if !for_now {
            return self.mark_before(host, port);
        }
        self.now.lock().unwrap().next = Some(host.trim().to_string());
        Ok(false)
    }
    /// The connection did not come about. `marked`: what [`Systems::look_first`] answered. What holds for the open connection
    /// stays: a second try at the same address, which any call makes by itself, is look only as well.
    pub fn look_undo(&self, host: &str, marked: bool) -> AreaResult<()> {
        self.now.lock().unwrap().next = None;
        if marked { self.unmark_before(host) } else { Ok(()) }
    }
    /// Somebody opens a system: what held for the connection before is over.
    pub(crate) fn opens(&self, host: &str) {
        let mut n = self.now.lock().unwrap();
        n.open = n.next.take().filter(|h| h.eq_ignore_ascii_case(host.trim()));
    }
    /// The open system, from now on (`Some`) or no longer (`None`).
    pub(crate) fn only_now(&self, host: Option<&str>) {
        *self.now.lock().unwrap() = ForNow { next: None, open: host.map(str::to_string) };
    }
    pub(crate) fn is_only_now(&self) -> bool { self.now.lock().unwrap().open.is_some() }

    /// Take back [`Systems::mark_before`] when nothing answered at that address: the way to a remote system is a port on
    /// this computer, and the next one that comes by it is another house. A controller that is known keeps its mark.
    pub fn unmark_before(&self, host: &str) -> AreaResult<()> {
        self.change(|v| v.retain(|x| !(x.uuid.is_empty() && x.last_seen_ms == 0 && x.host.eq_ignore_ascii_case(host))))
    }

    /// Mark a known system look only, or lift that. For the session that is open use
    /// [`Ctx::set_read_only`](crate::Ctx::set_read_only), which also tells the connection; this is for a system on the
    /// list that is not open (the connect screen). Lifting is a person's own click, never an AI's call.
    pub fn mark(&self, uuid: &str, host: &str, read_only: bool) -> AreaResult<()> {
        let mut found = false;
        self.change(|v| {
            for x in v.iter_mut().filter(|x| is_it(x, uuid, host)) {
                x.read_only = read_only;
                found = true;
            }
        })?;
        if found {
            Ok(())
        } else {
            Err(AreaError::not_found("That system is not in the list of known systems."))
        }
    }

    /// Did a person allow changes on this system although its version is newer than this program knows? When the list cannot be
    /// read the answer is no.
    pub(crate) fn is_allowed(&self, uuid: &str, host: &str, version: &str) -> bool {
        self.load().is_ok_and(|v| v.iter().any(|s| is_it(s, uuid, host) && s.allowed.as_deref().is_some_and(|a| crate::tested::short(a) == crate::tested::short(version))))
    }
    pub(crate) fn allow(&self, uuid: &str, host: &str, version: &str) -> AreaResult<()> {
        self.change(|v| for x in v.iter_mut().filter(|x| is_it(x, uuid, host)) { x.allowed = Some(version.to_string()) })
    }

    /// Take a system off the list. Nothing on the controller changes.
    pub fn forget(&self, uuid: &str, host: &str) -> AreaResult<bool> {
        let mut gone = false;
        self.change(|v| {
            let n = v.len();
            v.retain(|x| !is_it(x, uuid, host));
            gone = v.len() < n;
        })?;
        Ok(gone)
    }
}

fn same_id(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}
/// Two houses can use the same address, so the id decides when there is one.
fn is_it(s: &System, uuid: &str, host: &str) -> bool {
    if s.uuid.is_empty() || uuid.is_empty() {
        s.host.eq_ignore_ascii_case(host)
    } else {
        same_id(&s.uuid, uuid)
    }
}

/// Write a file whole or not at all, readable by this user only.
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> AreaResult<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> (Systems, PathBuf) {
        let dir = std::env::temp_dir().join(format!("c4-systems-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        (Systems::new(dir.clone()), dir)
    }
    fn house(uuid: &str, host: &str) -> System {
        System { uuid: uuid.into(), host: host.into(), port: 5021, route: Route::Local, name: "House".into(), version: None, last_seen_ms: 0, read_only: false, allowed: None }
    }

    #[test]
    fn look_only_before_the_first_connection() {
        let (s, dir) = list();
        // Another house was at this address before, and may be changed.
        s.seen(house("other", "10.0.0.5")).unwrap();
        assert!(!s.is_read_only("other", "10.0.0.5"));
        s.mark_before("10.0.0.5", 5021).unwrap();
        // Whatever answers there now is look only, also before its id is known.
        assert!(s.is_read_only("", "10.0.0.5") && s.is_read_only("new", "10.0.0.5"));
        s.seen(house("new", "10.0.0.5")).unwrap();
        assert!(s.is_read_only("new", "10.0.0.5"));
        // The entry that only knew the address became this controller, and the other house kept what it had.
        let all = s.list().unwrap();
        assert_eq!(all.iter().map(|x| (x.uuid.as_str(), x.read_only)).collect::<Vec<_>>().len(), 2, "{all:?}");
        assert!(all.iter().any(|x| x.uuid == "new" && x.read_only) && all.iter().any(|x| x.uuid == "other" && !x.read_only), "{all:?}");
        // It stays marked when it is seen again, and at another address.
        s.seen(house("new", "10.0.0.9")).unwrap();
        assert!(s.is_read_only("new", "10.0.0.9"));
        // Nothing answered: the mark for the address goes, the one of a known controller stays.
        s.mark_before("127.0.0.1", 40000).unwrap();
        s.seen(house("far", "127.0.0.1")).unwrap();
        s.mark_before("127.0.0.1", 40001).unwrap();
        s.unmark_before("127.0.0.1").unwrap();
        assert!(s.is_read_only("far", "127.0.0.1") && !s.is_read_only("another", "127.0.0.1"));
        // A list that cannot be read protects everything.
        std::fs::write(dir.join("systems.json"), b"not json").unwrap();
        assert!(s.is_read_only("anything", "anywhere"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
