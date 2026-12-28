//! Where things are kept on this computer: one answer for the whole program, on every system.
//!
//! Linux uses the usual folders below the home folder (`~/.config`, `~/.local/share`, `~/.local/state`).
//! macOS uses the Mac's own folders (`~/Library/Application Support` for settings and data, `~/Library/Logs`
//! for logs). Windows has none of these, and mostly no `HOME` either: there it is the person's own `AppData`.
//! The launcher (`app/package/launcher`) looks in the same places; its test `an_update_is_found_where_the_program_puts_it` pins that.
//!
//! Each kind of folder is its own small function with a per-system answer, so adding the Windows arm (or any
//! later system) is a one-line change in [`place`].
use std::path::PathBuf;

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}
/// The settings folder somebody gave this one run (`COMPOSER_CONFIG`, or `C4COMPOSER_CONFIG_DIR`): a second copy, a test.
/// Such a run keeps its sign-ins there alone. The password store of the computer knows only one program of this name, and
/// there lie the sign-ins of the person.
pub fn own_settings() -> Option<PathBuf> { env("COMPOSER_CONFIG").or_else(|| env("C4COMPOSER_CONFIG_DIR")) }
/// The person's own folder.
pub fn home() -> PathBuf {
    env("HOME").or_else(|| env("USERPROFILE")).unwrap_or_else(|| PathBuf::from("."))
}
/// One kind of folder, with a per-system answer. An explicit `set` (the XDG override) wins on every system;
/// then macOS uses its own `~/Library` folder (`mac`), Windows its own `AppData` folder (`windows`), and every
/// other system the usual dot-folder below home (`rest`). Windows is kept as its own arm so a Windows port
/// only fills it in here.
fn place(set: &str, mac: &str, windows: &str, rest: &str) -> PathBuf {
    if let Some(p) = env(set) {
        return p;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (windows, rest);
        home().join(mac)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = mac;
        if cfg!(windows) { env(windows).unwrap_or_else(|| home().join(rest)) } else { home().join(rest) }
    }
}
/// What the program keeps for the person: plans, drivers, guides. macOS keeps data in Application Support too
/// (it has no separate data folder).
pub fn data() -> PathBuf {
    place("XDG_DATA_HOME", "Library/Application Support", "LOCALAPPDATA", ".local/share")
}
/// The folders with the driver files a person added, the one new files go to first. A copy that was given a data folder of its
/// own (`C4D_DATA_DIR`: a second copy, a test) adds there, and reads the usual one too.
pub fn drivers() -> Vec<PathBuf> {
    let usual = data().join("c4composer").join("drivers");
    env("C4D_DATA_DIR").map(|d| d.join("drivers").join("Library")).into_iter().chain([usual]).collect()
}
/// Settings. On macOS these are JSON files under Application Support, not a `defaults` plist in Preferences.
pub fn config() -> PathBuf {
    place("XDG_CONFIG_HOME", "Library/Application Support", "APPDATA", ".config")
}
/// Logs and reports. macOS: `~/Library/Logs`.
pub fn state() -> PathBuf {
    place("XDG_STATE_HOME", "Library/Logs", "LOCALAPPDATA", ".local/state")
}

#[cfg(test)]
mod tests {
    //! Pins the per-system answer of each folder, so a change to the macOS arm cannot move the
    //! Linux (or Windows) one without a test going red. Reads the ambient environment but never
    //! changes it, so it cannot race another test; an assertion is skipped when the matching XDG
    //! override happens to be set in the environment the test runs in. (The override itself is
    //! the same `env(set)` first line on every system; it is exercised race-free in
    //! `cloud::config_dir`'s test through `C4COMPOSER_CONFIG_DIR`.)
    use super::*;

    /// The folder below `home()` that this system keeps a kind of thing in, when no XDG override
    /// is set. `None` on a system this test does not pin (only macOS and the plain dot-folder case;
    /// Windows uses `%APPDATA%`/`%LOCALAPPDATA%`, not a fixed folder below home).
    fn expected(kind: &str) -> Option<&'static str> {
        Some(match (kind, cfg!(target_os = "macos"), cfg!(windows)) {
            ("config", true, _) | ("data", true, _) => "Library/Application Support",
            ("state", true, _) => "Library/Logs",
            ("config", false, false) => ".config",
            ("data", false, false) => ".local/share",
            ("state", false, false) => ".local/state",
            _ => return None,
        })
    }

    #[test]
    fn each_folder_is_in_the_right_place_for_this_system() {
        let home = home();
        for (kind, got, var) in [
            ("config", config(), "XDG_CONFIG_HOME"),
            ("data", data(), "XDG_DATA_HOME"),
            ("state", state(), "XDG_STATE_HOME"),
        ] {
            if env(var).is_some() {
                continue; // an explicit XDG override wins; nothing per-system to pin here.
            }
            if let Some(tail) = expected(kind) {
                assert_eq!(got, home.join(tail), "{kind} ({var}) on this system");
            }
        }
    }
}
