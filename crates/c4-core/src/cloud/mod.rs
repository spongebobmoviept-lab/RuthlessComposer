//! Account sign-in and remote access without Composer and without a VPN (feature
//! `cloud`). A port of `engine/c4remote.py`, documented in `protocol/REMOTE-NATIVE.md`.
//!
//! **Compiled and unit-tested only.** Nothing in this crate's tests or examples contacts a
//! Control4 host; the live proof of this chain is the Python client's. Treat every public
//! item here as *untested live from this crate* until it has been run for real.
//!
//! The chain:
//!
//! 1. [`Cloud::login`]: account name, password and the application key give an account
//!    token (valid a day). The password is used once and never stored.
//! 2. [`Cloud::authorize`]: a per-controller token plus the permissions.
//!    [`Authorization::check_remote`] must pass (`/remote` and `/remote/director`): when
//!    it does not, remote access is off for that system and the invite would be refused.
//! 3. [`Cloud::invite`]: the relay answers with an address and a key.
//! 4. [`Tunnel`]: TLS to that address (the far end is the controller itself, checked
//!    against Control4's own CA and the controller id), the key as a preamble, then a
//!    control channel on which services (director, sysman, https, ...) are requested.
//! 5. Each connection to a service is a new TLS connection with that service's key as
//!    preamble, and then the raw bytes of the service. For the Director that is its own
//!    TLS with the dealer certificate and then c4soap: [`Tunnel::director`].
//!
//! ```no_run
//! # async fn demo() -> Result<(), c4_core::cloud::CloudError> {
//! use c4_core::cloud::{read_app_key, Cloud, RelayConfig, TokenStore, Tunnel};
//!
//! let mut cloud = Cloud::new(&read_app_key()?);
//! cloud.login("dealer@example.invalid", "the password").await?;
//! TokenStore::new().save(&cloud.to_stored(None).unwrap())?;      // token only, never the password
//!
//! let tunnel = Tunnel::open(&cloud, "control4_ea1_000FFF000000", RelayConfig::from_config()).await?;
//! let identity = c4_core::Identity::from_env()?;
//! let director = tunnel.director(&identity, Default::default()).await?;
//! println!("{}", director.director_info().await?.raw);
//! # Ok(()) }
//! ```

mod account;
pub mod enroll;
pub mod json;
mod relay;
mod store;

pub use account::{
    check_common_name, controller_ids_in, invite_body, uuid4, uuid4_hex, Authorization, Cloud, Https, InviteAnswer, Permission,
    Transport,
};
pub use relay::{key_bytes, preamble, service_request, Forward, RelayConfig, Remote, ServiceAnswer, Tunnel};
pub use store::{Backend, KeptPassword, StoredAccount, TokenStore};

use crate::error::Error;
use std::path::PathBuf;

/// The account service.
pub const API_HOST: &str = "apis.control4.com";
/// The relay's connection manager.
pub const REMOTE_HOST: &str = "remote.control4.com";
/// The realm a controller is invited in.
pub const REALM: &str = "remote.control4.com:5080";
/// The device id this client presents (the one Composer's remote access uses).
pub const DEVICE: &str = "RAS_Application_UUID";
/// The services an authorisation is asked for.
pub const SERVICES: &str = "director,sysman";

/// The ports Composer asks the relay for, by service label.
pub mod service_port {
    #![allow(missing_docs)]
    pub const DIRECTOR: u16 = 5021;
    pub const SYSMAN: u16 = 5810;
    pub const HTTPS: u16 = 443;
    pub const HTTP: u16 = 80;
    pub const SSH: u16 = 22;
}

/// What can go wrong with the account service or the relay.
#[derive(Debug)]
pub enum CloudError {
    /// No account is signed in, or its token has run out: sign in again.
    NotSignedIn,
    /// The account service refused the name or password.
    SignInRefused,
    /// Remote access is turned off for this system on its account.
    RemoteAccessOff,
    /// The far end of the relay is not the controller that was asked for.
    WrongController,
    /// The relay refused a service.
    ServiceRefused(String),
    /// A request was answered with an error status.
    Http {
        /// The request, without anything private (`POST invite`).
        what: String,
        /// The HTTP status.
        status: u16,
    },
    /// A reply did not have what it must have.
    BadReply(String),
    /// A file this needs is missing or unusable (application key, CA file, token file).
    Config(String),
    /// Network, TLS, timeout.
    Core(Error),
}

impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CloudError::NotSignedIn => write!(f, "not signed in: sign in to the Control4 account again"),
            CloudError::SignInRefused => write!(f, "the account name or password was not accepted"),
            CloudError::RemoteAccessOff => write!(f, "remote access is turned off for this system"),
            CloudError::WrongController => write!(f, "the far end is not the requested controller"),
            CloudError::ServiceRefused(s) => write!(f, "the relay refused the {s} service"),
            CloudError::Http { what, status } => write!(f, "{what}: HTTP {status}"),
            CloudError::BadReply(m) => write!(f, "unexpected reply: {m}"),
            CloudError::Config(m) => write!(f, "{m}"),
            CloudError::Core(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CloudError {}

impl From<Error> for CloudError {
    fn from(e: Error) -> Self {
        CloudError::Core(e)
    }
}

impl From<std::io::Error> for CloudError {
    fn from(e: std::io::Error) -> Self {
        CloudError::Core(Error::Io(e))
    }
}

/// `Result` with [`CloudError`].
pub type CloudResult<T> = std::result::Result<T, CloudError>;

/// The configuration folder: `$C4COMPOSER_CONFIG_DIR`, or each system's own place for it. On Linux that is
/// `~/.config/c4composer` (the folder the Python engine shares); on macOS `~/Library/Application Support/c4composer`
/// (there is no Python engine to share with on a Mac); on Windows `%APPDATA%\c4composer`.
pub fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("C4COMPOSER_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    #[cfg(target_os = "macos")]
    {
        crate::place::config().join("c4composer")
    }
    #[cfg(not(target_os = "macos"))]
    {
        if cfg!(windows) {
            crate::place::config().join("c4composer")
        } else {
            crate::place::home().join(".config").join("c4composer")
        }
    }
}

/// The application key from `<config>/app-key`. The key is returned, not logged.
pub fn read_app_key() -> CloudResult<String> {
    let p = config_dir().join("app-key");
    let from_file = std::fs::read_to_string(&p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    // Control4 ships the same application key inside every Composer; it only names the program to
    // the account service, and the dealer sign-in is the real gate. So a built-in copy is fine, and a
    // fresh machine needs nothing but the dealer login. A file in the folder still wins, if one is put there.
    let s = from_file.unwrap_or_else(|| BUNDLED_APP_KEY.trim().to_string());
    if s.is_empty() {
        return Err(CloudError::Config("the application key is missing".to_string()));
    }
    Ok(s)
}

/// The application key and Control4's CA certificate, as Composer carries them. Baked in so the
/// program works on any machine; neither is anything of the dealer's.
const BUNDLED_APP_KEY: &str = include_str!("bundled/app-key");
const BUNDLED_CA: &str = include_str!("bundled/control4-ca.pem");

/// Put the built-in `app-key` and `control4-ca.pem` in the configuration folder on first run, so the
/// account sign-in and the relay work without the dealer having to find either file. A file already
/// there is left alone. Best effort: a read-only folder is not an error here, because [`read_app_key`]
/// also falls back to the built-in key.
pub fn ensure_control4_files() {
    let dir = config_dir();
    for (name, body) in [("app-key", BUNDLED_APP_KEY), ("control4-ca.pem", BUNDLED_CA)] {
        let p = dir.join(name);
        let there = std::fs::read_to_string(&p).map(|s| !s.trim().is_empty()).unwrap_or(false);
        if !there {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&p, body.trim_end_matches(['\n', '\r']));
        }
    }
}

/// Where Control4's own CA certificate is expected: `<config>/control4-ca.pem` (Composer
/// ships it as `Director/clientca.pem`). The controller's relay certificate is checked
/// against it.
pub fn ca_path() -> PathBuf {
    config_dir().join("control4-ca.pem")
}

#[cfg(test)]
mod config_dir_tests {
    //! Pins [`config_dir`] per system (so the macOS arm cannot move the Linux one unnoticed) and
    //! proves the `C4COMPOSER_CONFIG_DIR` override. This is the one c4-core test that changes an
    //! environment variable; no other test reads `C4COMPOSER_CONFIG_DIR`, and it restores the
    //! previous value, so it cannot race. It never touches `XDG_*` (on Linux `config_dir` hardcodes
    //! `~/.config`; the macOS assertion is skipped if `XDG_CONFIG_HOME` is set where the test runs).
    use super::config_dir;
    use std::path::PathBuf;

    #[test]
    fn config_dir_is_per_system_and_the_env_override_wins() {
        let key = "C4COMPOSER_CONFIG_DIR";
        let saved = std::env::var_os(key);
        std::env::remove_var(key);

        // With no override: each system's own place, below the person's home folder.
        let per_system = config_dir();
        let home = crate::place::home();
        #[cfg(all(not(target_os = "macos"), not(windows)))]
        assert_eq!(per_system, home.join(".config").join("c4composer"));
        #[cfg(target_os = "macos")]
        if std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).is_none() {
            assert_eq!(per_system, home.join("Library/Application Support").join("c4composer"));
        }
        let _ = &home;

        // An explicit override wins everywhere; an empty value is ignored (falls back per system).
        let chosen = PathBuf::from("/tmp/c4composer-config-dir-test");
        std::env::set_var(key, &chosen);
        assert_eq!(config_dir(), chosen);
        // Such a run keeps its sign-ins in that folder, and never asks the password store of the computer.
        if std::env::var_os("COMPOSER_CONFIG").is_none() {
            let store = format!("{:?}", super::TokenStore::new());
            assert!(store.contains("c4composer-config-dir-test") && store.contains("keyring: false"), "{store}");
        }
        std::env::set_var(key, "");
        assert_eq!(config_dir(), per_system, "an empty override is ignored");

        match saved {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
    }
}
