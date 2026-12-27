//! Where the account sign-in is kept between runs: the system keyring (Secret Service) when
//! the `keyring` feature is on and the computer has a keyring that lasts, otherwise files only
//! their owner can read (mode 600) in the configuration folder.
//!
//! The password is kept only when the person says so ("Keep me signed in on this computer"),
//! so that the program signs in again by itself when the token has run out after a day. the owner
//! decided that on Dec 23, 2026: "I don't want to use it and then it sign me out over and over
//! again." In a file it is scrambled with what only this computer has; that is no lock, whoever
//! can sign in as this user can read it, as with a keyring once it is open.

use super::{config_dir, CloudError, CloudResult};
use std::path::{Path, PathBuf};

const SERVICE: &str = "c4composer";
const ENTRY: &str = "control4-account";
const FILE: &str = "account.json";
const PASS_ENTRY: &str = "control4-password";
/// The folder for what is kept scrambled; the OvrC sign-in lies there too.
const KEPT_DIR: &str = "kept";
const PASS_FILE: &str = "control4-password.kept";
const MARK: &[u8] = b"C4K1";

/// The password that is kept with the person's yes, and the account name it belongs to.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptPassword {
    /// Account name (what was typed to sign in).
    pub user: String,
    /// Never log it.
    pub password: String,
}

impl KeptPassword {
    /// It is the password of this account (`None`: nobody was signed in before, so it is). The program never goes on by
    /// itself as somebody else than the one who was signed in.
    pub fn is_of(&self, user: Option<&str>) -> bool {
        user.is_none_or(|u| u.trim().eq_ignore_ascii_case(self.user.trim()))
    }
}

impl std::fmt::Debug for KeptPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeptPassword").field("user", &self.user).field("password", &"<hidden>").finish()
    }
}

/// What is kept about a signed-in account.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StoredAccount {
    /// Account name (what was typed to sign in).
    pub user: String,
    /// The account token. Never log it.
    pub token: String,
    /// When the token runs out, seconds since 1970.
    pub expires_at: u64,
    /// Shown name of the account, when known.
    #[serde(default)]
    pub name: Option<String>,
}

impl std::fmt::Debug for StoredAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredAccount")
            .field("user", &self.user)
            .field("token", &"<hidden>")
            .field("expires_at", &self.expires_at)
            .field("name", &self.name)
            .finish()
    }
}

/// Where a token ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    /// The system keyring.
    Keyring,
    /// The owner-only file.
    File,
}

/// The token store. Its calls block briefly (a keyring call goes over D-Bus): from async
/// code run them with `tokio::task::spawn_blocking`.
#[derive(Debug, Clone)]
pub struct TokenStore {
    dir: PathBuf,
    keyring: bool,
}

impl Default for TokenStore {
    fn default() -> Self {
        TokenStore::new()
    }
}

impl TokenStore {
    /// The keyring when available (feature `keyring`), with the file in the
    /// configuration folder as fallback. A run with a settings folder of its own
    /// ([`own_settings`](crate::place::own_settings)) gets that folder alone.
    pub fn new() -> TokenStore {
        if let Some(d) = crate::place::own_settings() {
            return TokenStore::file_only(d);
        }
        TokenStore {
            dir: config_dir(),
            keyring: cfg!(feature = "keyring"),
        }
    }

    /// The owner-only file in `dir`, and no keyring.
    pub fn file_only(dir: impl Into<PathBuf>) -> TokenStore {
        TokenStore {
            dir: dir.into(),
            keyring: false,
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    fn kept_path(&self) -> PathBuf {
        self.dir.join(KEPT_DIR).join(PASS_FILE)
    }

    /// Write to the keyring? Only to one that keeps things after the computer restarts.
    fn ring(&self) -> bool {
        self.keyring && keyring_lasts()
    }

    /// Keep the password, so that the program can sign in again by itself. Only with the
    /// person's yes. The keyring when it lasts, else a scrambled file only the owner can read.
    pub fn save_password(&self, user: &str, password: &str) -> CloudResult<Backend> {
        let kept = KeptPassword { user: user.to_string(), password: password.to_string() };
        let text = serde_json::to_string(&kept).map_err(|e| CloudError::Config(format!("cannot write the sign-in: {e}")))?;
        if self.ring() && keyring_set(PASS_ENTRY, &text).is_ok() {
            let _ = std::fs::remove_file(self.kept_path());
            return Ok(Backend::Keyring);
        }
        let mut bytes = MARK.to_vec();
        bytes.extend(text.bytes().zip(veil(PASS_ENTRY, text.len())).map(|(a, k)| a ^ k));
        write_private(&self.dir.join(KEPT_DIR), &self.kept_path(), &bytes)?;
        Ok(Backend::File)
    }

    /// The kept password, if any. Never show or log it.
    pub fn load_password(&self) -> Option<KeptPassword> {
        if self.keyring {
            if let Ok(Some(text)) = keyring_get(PASS_ENTRY) {
                if let Ok(k) = serde_json::from_str::<KeptPassword>(&text) {
                    return Some(k);
                }
            }
        }
        let bytes = std::fs::read(self.kept_path()).ok()?;
        let body = bytes.strip_prefix(MARK)?;
        let plain: Vec<u8> = body.iter().zip(veil(PASS_ENTRY, body.len())).map(|(a, k)| a ^ k).collect();
        serde_json::from_slice(&plain).ok()
    }

    /// Forget the kept password everywhere; the token stays.
    pub fn clear_password(&self) -> CloudResult<()> {
        if self.keyring {
            let _ = keyring_delete(PASS_ENTRY);
        }
        match std::fs::remove_file(self.kept_path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CloudError::Config(format!("cannot remove the kept sign-in: {e}"))),
        }
    }

    /// Keep the account. Tries the keyring first; when that works any old file is
    /// removed, so the token is in one place only.
    pub fn save(&self, account: &StoredAccount) -> CloudResult<Backend> {
        let text = serde_json::to_string(account).map_err(|e| CloudError::Config(format!("cannot write the account: {e}")))?;
        if self.ring() && keyring_set(ENTRY, &text).is_ok() {
            let _ = std::fs::remove_file(self.path());
            return Ok(Backend::Keyring);
        }
        write_private(&self.dir, &self.path(), text.as_bytes())?;
        Ok(Backend::File)
    }

    /// The kept account, if any, and where it was found. A token that has run out is
    /// still returned: the caller decides (see `Cloud::restore`).
    pub fn load(&self) -> CloudResult<Option<(StoredAccount, Backend)>> {
        if self.keyring {
            if let Ok(Some(text)) = keyring_get(ENTRY) {
                if let Ok(a) = serde_json::from_str::<StoredAccount>(&text) {
                    return Ok(Some((a, Backend::Keyring)));
                }
            }
        }
        match std::fs::read_to_string(self.path()) {
            Ok(text) => match serde_json::from_str::<StoredAccount>(&text) {
                Ok(a) => Ok(Some((a, Backend::File))),
                Err(_) => Ok(None), // a damaged file is the same as none: sign in again
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(CloudError::Config(format!("cannot read the account file: {e}"))),
        }
    }

    /// Forget the account everywhere (sign out): the token and a kept password.
    pub fn clear(&self) -> CloudResult<()> {
        if self.keyring {
            let _ = keyring_delete(ENTRY);
        }
        self.clear_password()?;
        match std::fs::remove_file(self.path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CloudError::Config(format!("cannot remove the account file: {e}"))),
        }
    }
}

/// Write a file only its owner can read: the folder is made 700, the file is created 600
/// under a temporary name and renamed into place.
fn write_private(dir: &Path, path: &Path, bytes: &[u8]) -> CloudResult<()> {
    use std::io::Write;
    let err = |e: std::io::Error| CloudError::Config(format!("cannot write the account file: {e}"));
    std::fs::create_dir_all(dir).map_err(err)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp).map_err(err)?;
    f.write_all(bytes).map_err(err)?;
    f.sync_all().map_err(err)?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(err)
}

/// As many bytes as wanted that only this computer and this entry give (the same as the OvrC
/// sign-in uses for its files). Where a computer has no id of its own in a file, as a Mac or a
/// Windows PC, the keyring is there and this is only the last resort.
fn veil(entry: &str, len: usize) -> Vec<u8> {
    let here = std::fs::read_to_string("/etc/machine-id")
        .or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id"))
        .unwrap_or_default();
    let mut out = Vec::with_capacity(len + 32);
    let mut n = 0u32;
    while out.len() < len {
        let mut h = openssl::sha::Sha256::new();
        h.update(b"c4composer kept sign-in 1");
        h.update(here.trim().as_bytes());
        h.update(entry.as_bytes());
        h.update(&n.to_le_bytes());
        out.extend_from_slice(&h.finish());
        n += 1;
    }
    out.truncate(len);
    out
}

/// On Linux the password service can run without a keyring of its own that lasts (nobody ever
/// made one, as after signing in to the computer with a face or without a password). What is
/// written then is gone after a restart, so it is asked once, without opening any window.
#[cfg(all(feature = "keyring", unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))]
fn keyring_lasts() -> bool {
    use secret_service::{blocking::SecretService, EncryptionType};
    static LASTS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LASTS.get_or_init(|| SecretService::connect(EncryptionType::Plain).is_ok_and(|s| s.get_default_collection().is_ok()))
}

#[cfg(all(feature = "keyring", not(all(unix, not(any(target_os = "macos", target_os = "ios", target_os = "android"))))))]
fn keyring_lasts() -> bool {
    true
}

#[cfg(not(feature = "keyring"))]
fn keyring_lasts() -> bool {
    false
}

#[cfg(feature = "keyring")]
fn keyring_set(entry: &str, text: &str) -> Result<(), String> {
    keyring::Entry::new(SERVICE, entry)
        .and_then(|e| e.set_password(text))
        .map_err(|e| e.to_string())
}

#[cfg(feature = "keyring")]
fn keyring_get(entry: &str) -> Result<Option<String>, String> {
    match keyring::Entry::new(SERVICE, entry).and_then(|e| e.get_password()) {
        Ok(t) => Ok(Some(t)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(feature = "keyring")]
fn keyring_delete(entry: &str) -> Result<(), String> {
    match keyring::Entry::new(SERVICE, entry).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(not(feature = "keyring"))]
fn keyring_set(_entry: &str, _text: &str) -> Result<(), String> {
    let _ = (SERVICE, ENTRY);
    Err("built without the keyring".to_string())
}

#[cfg(not(feature = "keyring"))]
fn keyring_get(_entry: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(feature = "keyring"))]
fn keyring_delete(_entry: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("c4core-store-{tag}-{}-{}", std::process::id(), super::super::uuid4_hex()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn the_file_is_owner_only_and_round_trips() {
        let dir = temp("rt");
        let store = TokenStore::file_only(&dir);
        assert!(store.load().unwrap().is_none());
        let a = StoredAccount {
            user: "dealer@example.invalid".into(),
            token: "TOKEN-VALUE".into(),
            expires_at: 4_000_000_000,
            name: Some("Example Account".into()),
        };
        assert_eq!(store.save(&a).unwrap(), Backend::File);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(FILE)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let dmode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(dmode, 0o700);
        }
        assert_eq!(store.load().unwrap(), Some((a.clone(), Backend::File)));
        // Saving again replaces it; nothing is left behind.
        store.save(&StoredAccount { token: "OTHER".into(), ..a.clone() }).unwrap();
        assert_eq!(store.load().unwrap().unwrap().0.token, "OTHER");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        store.clear().unwrap();
        assert!(store.load().unwrap().is_none());
        store.clear().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_kept_password_comes_back_and_does_not_stand_in_the_file() {
        let dir = temp("pw");
        let store = TokenStore::file_only(&dir);
        assert!(store.load_password().is_none());
        assert_eq!(store.save_password("dealer@example.invalid", "made-up-secret").unwrap(), Backend::File);
        let file = dir.join(KEPT_DIR).join(PASS_FILE);
        let raw = std::fs::read(&file).unwrap();
        assert!(raw.starts_with(MARK));
        assert!(!raw.windows(14).any(|w| w == b"made-up-secret") && !raw.windows(6).any(|w| w == b"dealer"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(dir.join(KEPT_DIR)).unwrap().permissions().mode() & 0o777, 0o700);
        }
        let kept = store.load_password().unwrap();
        assert_eq!((kept.user.as_str(), kept.password.as_str()), ("dealer@example.invalid", "made-up-secret"));
        assert!(!format!("{kept:?}").contains("made-up-secret"));
        // Something else in its place reads as nothing, and signing out takes it away.
        std::fs::write(&file, b"not ours").unwrap();
        assert!(store.load_password().is_none());
        store.save_password("u", "p").unwrap();
        store.clear().unwrap();
        assert!(store.load_password().is_none() && !file.exists());
        store.clear_password().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_means_sign_in_again_and_the_token_is_not_printed() {
        let dir = temp("bad");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), b"{not json").unwrap();
        assert!(TokenStore::file_only(&dir).load().unwrap().is_none());
        let a = StoredAccount {
            user: "u".into(),
            token: "TOKEN-VALUE".into(),
            expires_at: 1,
            name: None,
        };
        assert!(!format!("{a:?}").contains("TOKEN-VALUE"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
