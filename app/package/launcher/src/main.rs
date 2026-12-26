//! ```text
//! <installed>/composer               this
//! <installed>/app/composer-app       the version that came with the package, app/VERSION
//! <installed>/app/lib/<name>/<name>  system libraries, used only where the computer lacks one
//! <data>/c4composer/app/choice       which version to start (written by the program, crates/field/src/update.rs)
//! <data>/c4composer/app/versions/<v>/app/composer-app
//! ```
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::{Path, PathBuf};
use std::process::Command;

const BUILT_IN: &str = "built-in";
#[derive(Default, Clone)]
struct Choice { using: String, back: String, trial: bool, failed: String, builtin: String }

fn data() -> PathBuf {
    let var = |v: &str| std::env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var("COMPOSER_CONFIG") { return d.join("app") }
    if cfg!(windows) { return var("LOCALAPPDATA").unwrap_or_default().join("c4composer").join("app") }
    var("XDG_DATA_HOME").unwrap_or_else(|| var("HOME").unwrap_or_default().join(".local/share")).join("c4composer").join("app")
}
fn read(dir: &Path) -> Choice {
    let mut c = Choice::default();
    for l in std::fs::read_to_string(dir.join("choice")).unwrap_or_default().lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k { "use" => c.using = v.into(), "back" => c.back = v.into(), "trial" => c.trial = v == "yes", "failed" => c.failed = v.into(), "builtin" => c.builtin = v.into(), _ => {} }
    }
    c
}
fn write(dir: &Path, c: &Choice) {
    let part = dir.join("choice.new");
    let text = format!("use={}\nback={}\ntrial={}\nfailed={}\nbuiltin={}\n", c.using, c.back, if c.trial { "yes" } else { "no" }, c.failed, c.builtin);
    if std::fs::write(&part, text).is_ok() { let _ = std::fs::rename(part, dir.join("choice")); }
}
/// Digits and dots only: it is the name of a folder.
fn number(v: &str) -> Option<Vec<u32>> { let n: Option<Vec<u32>> = v.split('.').map(|p| if p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None }).collect(); n.filter(|n| n.len() == 3) }
fn program(dir: &Path) -> PathBuf { dir.join("app").join(if cfg!(windows) { "composer-app.exe" } else { "composer-app" }) }

/// Folders with the libraries this computer does not have.
#[cfg(target_os = "linux")]
fn missing_libraries(dir: &Path) -> Vec<PathBuf> {
    use std::ffi::{CString, c_char, c_int, c_void};
    unsafe extern "C" { fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void; }
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join("app").join("lib")).into_iter().flatten().flatten().filter(|e| CString::new(e.file_name().to_string_lossy().as_bytes()).is_ok_and(|n| unsafe { dlopen(n.as_ptr(), 1) }.is_null())).map(|e| e.path()).collect();
    v.sort();
    v
}
fn command(root: &Path, runs: &str, builtin: &str) -> Command {
    let mut c = Command::new(program(root));
    c.args(std::env::args_os().skip(1)).env("COMPOSER_LAUNCHER", std::env::current_exe().unwrap_or_default()).env("COMPOSER_RUNS", runs).env("COMPOSER_BUILT_IN", builtin);
    #[cfg(target_os = "linux")]
    {
        let mut v = missing_libraries(root);
        if !v.is_empty() {
            v.extend(std::env::var_os("LD_LIBRARY_PATH").iter().flat_map(std::env::split_paths));
            if let Ok(p) = std::env::join_paths(v) { c.env("LD_LIBRARY_PATH", p); }
        }
    }
    c
}
/// Start it and be gone, where the system can do that.
fn hand_over(mut c: Command) -> ! {
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; let e = c.exec(); stop(&format!("Composer could not be started: {e}")) }
    #[cfg(not(unix))]
    { match c.status() { Ok(s) => std::process::exit(s.code().unwrap_or(1)), Err(e) => stop(&format!("Composer could not be started: {e}")) } }
}
fn stop(text: &str) -> ! { eprintln!("{text}"); std::process::exit(1) }

fn main() {
    let me = std::env::current_exe().and_then(|p| p.canonicalize()).unwrap_or_else(|e| stop(&format!("The program folder was not found: {e}")));
    let here = me.parent().unwrap_or(Path::new(".")).to_path_buf();
    let dir = data();
    let builtin = std::fs::read_to_string(here.join("app").join("VERSION")).unwrap_or_default().trim().to_string();
    let mut c = read(&dir);
    let root = |v: &str| if number(v).is_some() { dir.join("versions").join(v) } else { here.clone() };
    let mut using = if c.using.is_empty() { BUILT_IN.to_string() } else { c.using.clone() };
    // A newer package was installed by hand, or the version is gone from the disk.
    let newer = c.builtin != builtin && number(&builtin) > number(&using);
    if using != BUILT_IN && (newer || number(&using).is_none() || !program(&root(&using)).is_file()) {
        c = Choice { using: BUILT_IN.into(), builtin: builtin.clone(), ..Choice::default() };
        write(&dir, &c);
        using = BUILT_IN.into();
    }
    // An AI at the door is no sign that a new version works, nor that it does not.
    let window = std::env::args().nth(1).as_deref() != Some("--mcp");
    if using != BUILT_IN && c.trial && window {
        let r = command(&root(&using), &using, &builtin).status();
        let now = read(&dir);
        if r.as_ref().is_ok_and(|s| s.success()) || !now.trial || now.using != using {
            if now.trial && now.using == using { write(&dir, &Choice { trial: false, ..now }) }
            std::process::exit(r.ok().and_then(|s| s.code()).unwrap_or(1))
        }
        // It stopped with an error before it had run for a while: back to the one before.
        let back = if number(&c.back).is_some() && program(&root(&c.back)).is_file() { c.back.clone() } else { BUILT_IN.to_string() };
        write(&dir, &Choice { using: back.clone(), back: String::new(), trial: false, failed: using, builtin: builtin.clone() });
        using = back;
    }
    hand_over(command(&root(&using), &using, &builtin))
}
