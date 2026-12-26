//! Where the sign-in is kept: the password store of this computer (Secret Service on Linux, the Keychain on a
//! Mac, the Credential Manager on Windows). On a computer whose store keeps nothing that lasts, a private
//! folder of this user instead: the owner decided so on Dec 23, 2026 ("I could let it save the sign in ... I don't
//! want to use it and then it sign me out over and over again"). `native/OVRC.md`, 2.5.

use crate::wire::Secret;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The store does not answer, is locked, or did not take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Closed;

/// A password store. Its calls block.
pub trait Vault: Send + Sync {
    fn get(&self, entry: &str) -> Result<Option<Vec<u8>>, Closed>;
    fn set(&self, entry: &str, what: &[u8]) -> Result<(), Closed>;
    /// Also good when there was nothing.
    fn delete(&self, entry: &str) -> Result<(), Closed>;
    /// Could something be kept here? Asks nobody for a password and opens no window.
    fn ready(&self) -> bool;
    /// Where it is kept, for the person: "keyring" or "file".
    fn place(&self) -> &'static str {
        "keyring"
    }
}

/// A private folder on this computer, for one whose password store keeps nothing that lasts (see `Ring::ready`:
/// after signing in to the computer with a face or without a password there often is no keyring). One file for
/// each entry, readable by this user only, and scrambled with what only this computer has, so that a copy of it
/// read somewhere else is noise. That is no lock: whoever can sign in as this user can read it, as with a keyring
/// once it is open.
pub struct Files {
    dir: std::path::PathBuf,
}
const MARK: &[u8] = b"C4K1";
impl Files {
    pub fn in_dir(dir: impl Into<std::path::PathBuf>) -> Files {
        Files { dir: dir.into() }
    }
    fn path(&self, entry: &str) -> std::path::PathBuf {
        self.dir.join(format!("{entry}.kept"))
    }
    /// The folder for this user alone. Also put right when its rights were loosened.
    fn folder(&self) -> std::io::Result<()> {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b.create(&self.dir)?;
        only_mine(&self.dir, 0o700);
        Ok(())
    }
    /// What a program that was stopped in the middle of writing left beside the entry.
    fn sweep(&self, entry: &str) -> std::io::Result<()> {
        let Ok(all) = std::fs::read_dir(&self.dir) else { return Ok(()) };
        for f in all.flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let left = name.strip_prefix(entry).and_then(|r| r.strip_prefix('.')).and_then(|r| r.strip_suffix(".new"));
            if left.is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())) {
                match std::fs::remove_file(f.path()) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
            }
        }
        Ok(())
    }
    /// As many bytes as wanted that only this computer and this entry give.
    fn veil(entry: &str, len: usize) -> Vec<u8> {
        use sha2::{Digest, Sha256};
        let here = std::fs::read_to_string("/etc/machine-id").or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id")).unwrap_or_default();
        let mut out = Vec::with_capacity(len + 32);
        let mut n = 0u32;
        while out.len() < len {
            let mut h = Sha256::new();
            h.update(b"c4composer kept sign-in 1");
            h.update(here.trim().as_bytes());
            h.update(entry.as_bytes());
            h.update(n.to_le_bytes());
            out.extend_from_slice(h.finalize().as_slice());
            n += 1;
        }
        out.truncate(len);
        out
    }
}
/// Take away what others may do with it, if there is anything to take away.
fn only_mine(path: &std::path::Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o777 != mode) {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
        }
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
}
impl Vault for Files {
    fn get(&self, entry: &str) -> Result<Option<Vec<u8>>, Closed> {
        let path = self.path(entry);
        // Another program may have loosened them: put right at every look, not only at the next sign-in.
        only_mine(&self.dir, 0o700);
        only_mine(&path, 0o600);
        match std::fs::read(path) {
            Ok(b) if b.starts_with(MARK) => {
                let body = &b[MARK.len()..];
                Ok(Some(body.iter().zip(Files::veil(entry, body.len())).map(|(a, k)| a ^ k).collect()))
            }
            // Not ours, or damaged: the same as nothing.
            Ok(_) => Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Closed),
        }
    }
    fn set(&self, entry: &str, what: &[u8]) -> Result<(), Closed> {
        use std::io::Write;
        self.folder().map_err(|_| Closed)?;
        let (path, tmp) = (self.path(entry), self.dir.join(format!("{entry}.{}.new", std::process::id())));
        let _ = std::fs::remove_file(&tmp);
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&tmp).map_err(|_| Closed)?;
        let mut b = MARK.to_vec();
        b.extend(what.iter().zip(Files::veil(entry, what.len())).map(|(a, k)| a ^ k));
        f.write_all(&b).and_then(|_| f.sync_all()).map_err(|_| Closed)?;
        drop(f);
        std::fs::rename(&tmp, &path).map_err(|_| Closed)
    }
    fn delete(&self, entry: &str) -> Result<(), Closed> {
        let left = self.sweep(entry);
        match std::fs::remove_file(self.path(entry)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Closed),
            _ => left.map_err(|_| Closed),
        }
    }
    fn ready(&self) -> bool {
        self.folder().is_ok()
    }
    fn place(&self) -> &'static str {
        "file"
    }
}

/// The password store when it keeps things, else the private folder. Which one is looked at once for the run.
///
/// Whoever starts the program with a folder of its own (`C4COMPOSER_CONFIG_DIR`) gets that folder alone: the password store
/// knows only one program of this name, and there lies the sign-in of the person.
#[cfg_attr(any(test, feature = "testing"), allow(dead_code))]
pub struct Best<R: Vault> {
    ring: R,
    files: Files,
    lasting: std::sync::OnceLock<bool>,
}
#[cfg(not(any(test, feature = "testing")))]
impl Best<Ring> {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Best<Ring> {
        Best::over(Ring, dir, std::env::var_os("C4COMPOSER_CONFIG_DIR").is_some_and(|d| !d.is_empty()))
    }
}
#[cfg_attr(any(test, feature = "testing"), allow(dead_code))]
impl<R: Vault> Best<R> {
    /// `own`: the folder was chosen for this run, so the password store is never asked.
    pub fn over(ring: R, dir: impl Into<std::path::PathBuf>, own: bool) -> Best<R> {
        let lasting = std::sync::OnceLock::new();
        if own {
            let _ = lasting.set(false);
        }
        Best { ring, files: Files::in_dir(dir), lasting }
    }
    fn ring(&self) -> bool {
        *self.lasting.get_or_init(|| self.ring.ready())
    }
}
impl<R: Vault> Vault for Best<R> {
    fn get(&self, entry: &str) -> Result<Option<Vec<u8>>, Closed> {
        if self.ring() {
            if let Ok(Some(b)) = self.ring.get(entry) {
                return Ok(Some(b));
            }
        }
        self.files.get(entry)
    }
    fn set(&self, entry: &str, what: &[u8]) -> Result<(), Closed> {
        if self.ring() && self.ring.set(entry, what).is_ok() {
            let _ = self.files.delete(entry);
            return Ok(());
        }
        self.files.set(entry, what)
    }
    fn delete(&self, entry: &str) -> Result<(), Closed> {
        let a = if self.ring() { self.ring.delete(entry) } else { Ok(()) };
        a.and(self.files.delete(entry))
    }
    fn ready(&self) -> bool {
        self.ring() || self.files.ready()
    }
    fn place(&self) -> &'static str {
        if self.ring() { "keyring" } else { "file" }
    }
}

/// The one of this computer. A test never has it.
#[cfg(not(any(test, feature = "testing")))]
pub struct Ring;
#[cfg(not(any(test, feature = "testing")))]
impl Ring {
    fn entry(name: &str) -> Result<keyring::Entry, Closed> {
        keyring::Entry::new("c4composer", name).map_err(|_| Closed)
    }
}
#[cfg(not(any(test, feature = "testing")))]
impl Vault for Ring {
    fn get(&self, entry: &str) -> Result<Option<Vec<u8>>, Closed> {
        match Ring::entry(entry)?.get_secret() {
            Ok(b) => Ok(Some(b)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(Closed),
        }
    }
    fn set(&self, entry: &str, what: &[u8]) -> Result<(), Closed> {
        // As bytes: as text it takes twice the space on Windows, which has little.
        Ring::entry(entry)?.set_secret(what).map_err(|_| Closed)
    }
    fn delete(&self, entry: &str) -> Result<(), Closed> {
        match Ring::entry(entry)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Closed),
        }
    }
    /// On Linux the service can run without a keyring of its own that lasts (nobody ever made one, as
    /// after signing in to the computer without a password). Reading says "nothing there" then, and only
    /// writing fails, so it has to be asked before anybody is promised that the sign-in is kept.
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
    fn ready(&self) -> bool {
        use secret_service::{blocking::SecretService, EncryptionType};
        SecretService::connect(EncryptionType::Plain).is_ok_and(|s| s.get_default_collection().is_ok())
    }
    #[cfg(not(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android")))))]
    fn ready(&self) -> bool {
        true
    }
}

pub const ACCOUNT: &str = "ovrc-account";
pub const TOKEN: &str = "ovrc-token";
pub const DEVICE: &str = "ovrc-device";
/// How a Wi-Fi network was before the last change from this computer. Its password stands in it, so it lies here and in no file.
pub const WIFI: &str = "ovrc-wifi";

/// What is wanted from the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Code,
    Terms,
    Other,
    Password,
    Again,
}
impl Step {
    pub fn key(self) -> &'static str {
        match self {
            Step::Code => "code",
            Step::Terms => "terms",
            Step::Other => "other",
            Step::Password => "password",
            Step::Again => "again",
        }
    }
}

/// Why the last sign-in did not work. While it stands, no sign-in runs by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    pub step: Step,
    pub why: String,
}

/// The sign-in, as it is kept: three entries, because the store of Windows takes 2560 bytes for each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub who: Who,
    pub token: Token,
    pub device: Option<Secret>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    pub email: Option<String>,
    pub password: Option<Secret>,
    pub since: u64,
    #[serde(default)]
    pub stopped: Option<Stopped>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    /// Empty: OvrC ended it. The key stays, for when the web page cannot be read.
    pub token: Secret,
    pub key: Secret,
    /// When this token came.
    #[serde(default)]
    pub at: u64,
}
#[derive(Serialize, Deserialize)]
struct Device {
    device_token: Secret,
}

#[derive(Clone)]
pub struct Store {
    vault: Arc<dyn Vault>,
    /// A call that never came back (a store that waits to be unlocked) is not followed by another.
    hangs: Arc<AtomicBool>,
    line: Arc<tokio::sync::Mutex<()>>,
}

/// How long the store may take: the person may have to unlock it first.
const WAIT: Duration = Duration::from_secs(25);

impl Store {
    pub fn over(vault: Arc<dyn Vault>) -> Store {
        Store { vault, hangs: Arc::default(), line: Arc::default() }
    }

    /// Where the sign-in is kept on this computer: "keyring" or "file".
    pub fn place(&self) -> &'static str {
        self.vault.place()
    }

    async fn run<T: Send + 'static>(&self, f: impl FnOnce(&dyn Vault) -> Result<T, Closed> + Send + 'static) -> Result<T, Closed> {
        let _one = self.line.lock().await;
        if self.hangs.swap(true, Ordering::SeqCst) {
            return Err(Closed);
        }
        let (vault, hangs) = (self.vault.clone(), self.hangs.clone());
        let work = tokio::task::spawn_blocking(move || {
            // Let go also when it breaks.
            struct Free(Arc<AtomicBool>);
            impl Drop for Free {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _free = Free(hangs);
            f(vault.as_ref())
        });
        match tokio::time::timeout(WAIT, work).await {
            Ok(Ok(r)) => r,
            _ => Err(Closed),
        }
    }

    /// `Ok(None)`: the store is there and nothing of ours is in it.
    pub async fn load(&self) -> Result<Option<Kept>, Closed> {
        self.run(|v| {
            // A damaged entry is the same as none.
            fn read<T: serde::de::DeserializeOwned>(b: Option<Vec<u8>>) -> Option<T> {
                serde_json::from_slice(&b?).ok()
            }
            let Some(who) = read::<Who>(v.get(ACCOUNT)?) else { return if v.ready() { Ok(None) } else { Err(Closed) } };
            Ok(Some(Kept { who, token: read(v.get(TOKEN)?).unwrap_or_default(), device: read::<Device>(v.get(DEVICE)?).map(|d| d.device_token) }))
        })
        .await
    }

    /// Keep it. What does not fit beside email and password is left out and never left old: the program
    /// signs in with the rest at the next start.
    pub async fn save(&self, k: Kept) -> Result<(), Closed> {
        self.run(move |v| {
            let bytes = |r: serde_json::Result<Vec<u8>>| r.map_err(|_| Closed);
            let put = |entry: &str, b: Vec<u8>| -> Result<(), Closed> {
                if v.set(entry, &b).is_err() {
                    v.delete(entry)?;
                }
                Ok(())
            };
            if let Err(e) = v.set(ACCOUNT, &bytes(serde_json::to_vec(&k.who))?) {
                for n in [ACCOUNT, TOKEN, DEVICE] {
                    let _ = v.delete(n);
                }
                return Err(e);
            }
            put(TOKEN, bytes(serde_json::to_vec(&k.token))?)?;
            match k.device {
                Some(d) => put(DEVICE, bytes(serde_json::to_vec(&Device { device_token: d }))?),
                None => v.delete(DEVICE),
            }
        })
        .await
    }

    /// Keep a Wi-Fi network as it was. Only the last one.
    pub async fn keep_wifi(&self, record: Vec<u8>) -> Result<(), Closed> {
        self.run(move |v| v.set(WIFI, &record)).await
    }
    pub async fn kept_wifi(&self) -> Result<Option<Vec<u8>>, Closed> {
        self.run(|v| v.get(WIFI)).await
    }

    /// Forget it, and look whether it is gone.
    pub async fn clear(&self) -> Result<(), Closed> {
        self.run(|v| {
            let mut gone = Ok(());
            for n in [ACCOUNT, TOKEN, DEVICE, WIFI] {
                if v.delete(n).is_err() || v.get(n) != Ok(None) {
                    gone = Err(Closed);
                }
            }
            gone
        })
        .await
    }
}

#[cfg(test)]
mod kept_in_a_file {
    use super::*;

    #[test]
    fn a_private_file_keeps_it_and_does_not_show_it() {
        let dir = tempfile::tempdir().unwrap();
        let f = Files::in_dir(dir.path().join("kept"));
        assert!(f.ready() && f.get(ACCOUNT) == Ok(None));
        f.set(ACCOUNT, b"{\"password\":\"made-up-secret\"}").unwrap();
        assert_eq!(f.get(ACCOUNT), Ok(Some(b"{\"password\":\"made-up-secret\"}".to_vec())));
        let file = dir.path().join("kept").join("ovrc-account.kept");
        let raw = std::fs::read(&file).unwrap();
        assert!(raw.starts_with(b"C4K1") && !raw.windows(14).any(|w| w == b"made-up-secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Another entry has another veil, and what is not ours reads as nothing.
        f.set(TOKEN, b"{\"password\":\"made-up-secret\"}").unwrap();
        assert_ne!(std::fs::read(dir.path().join("kept").join("ovrc-token.kept")).unwrap(), raw);
        std::fs::write(&file, b"something else").unwrap();
        assert_eq!(f.get(ACCOUNT), Ok(None));
        f.delete(ACCOUNT).unwrap();
        assert_eq!((f.get(ACCOUNT), f.delete(ACCOUNT)), (Ok(None), Ok(())));
        assert_eq!(f.place(), "file");
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_is_private_from_the_start_and_nothing_stays_behind() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let to = |p: &std::path::Path, m| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        let top = tempfile::tempdir().unwrap();
        let dir = top.path().join("kept");
        let f = Files::in_dir(&dir);
        assert!(f.ready());
        assert_eq!(mode(&dir), 0o700, "before anything is in it");
        f.set(ACCOUNT, b"made up").unwrap();
        let file = dir.join("ovrc-account.kept");
        // Loosened by somebody: put right by looking.
        to(&dir, 0o755);
        to(&file, 0o644);
        assert_eq!(f.get(ACCOUNT), Ok(Some(b"made up".to_vec())));
        assert_eq!((mode(&dir), mode(&file)), (0o700, 0o600));
        // A program that was stopped while it wrote, and a file that is not ours.
        let (left, other) = (dir.join("ovrc-account.4242.new"), dir.join("ovrc-account.notes.new"));
        for p in [&left, &other] { std::fs::write(p, b"half").unwrap() }
        f.delete(ACCOUNT).unwrap();
        assert_eq!((left.exists(), file.exists(), other.exists()), (false, false, true));
    }
}
