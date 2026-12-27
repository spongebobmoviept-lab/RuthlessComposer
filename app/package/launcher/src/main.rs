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
struct Choice { using: String, back: String, trial: bool, failed: String, builtin: String, /** The launcher of the package that is installed: the choice is made for it. Empty in a choice of 0.2.25 or before. */ home: String }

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
        match k { "use" => c.using = v.into(), "back" => c.back = v.into(), "trial" => c.trial = v == "yes", "failed" => c.failed = v.into(), "builtin" => c.builtin = v.into(), "home" => c.home = v.into(), _ => {} }
    }
    c
}
fn write(dir: &Path, c: &Choice) {
    let part = dir.join("choice.new");
    let text = format!("use={}\nback={}\ntrial={}\nfailed={}\nbuiltin={}\n{}", c.using, c.back, if c.trial { "yes" } else { "no" }, c.failed, c.builtin, if c.home.is_empty() { String::new() } else { format!("home={}\n", c.home) });
    if std::fs::write(&part, text).is_ok() { let _ = std::fs::rename(part, dir.join("choice")); }
}
/// Digits and dots only: it is the name of a folder.
fn number(v: &str) -> Option<Vec<u32>> { let n: Option<Vec<u32>> = v.split('.').map(|p| if p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None }).collect(); n.filter(|n| n.len() == 3) }
fn program(dir: &Path) -> PathBuf { dir.join("app").join(if cfg!(windows) { "composer-app.exe" } else { "composer-app" }) }

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let (from, to) = (e.path(), dst.join(e.file_name()));
        if e.file_type()?.is_dir() { copy_dir(&from, &to)? } else { std::fs::copy(&from, &to)?; }
    }
    Ok(())
}
/// A short signature of the program about to be run: its version, and the size and change-time of its
/// main file. Two different packages differ here — a newer version by its number, and a rebuild of the
/// same number (or a hand-installed copy in another folder) by its size or change-time — so the fixed
/// copy is remade when the installed program changes and is never left pointing at the old one.
fn signature(prog: &Path, version: &str) -> String {
    let m = std::fs::metadata(prog).ok();
    let size = m.as_ref().map_or(0, |m| m.len());
    let at = m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    format!("{version} {size} {at}")
}
/// Run whichever version is chosen from one fixed path (`<data>/app/run`), so the program never
/// changes location from one update to the next and a single Windows Firewall "Allow" keeps
/// working. Best effort: on any problem the caller runs from the original folder, exactly as
/// before, so a copy that cannot be made never stops the program from starting.
fn stable(dir: &Path, version: &str, src: &Path) -> Option<PathBuf> {
    let run = dir.join("run");
    // The signature holds the version and the size and change-time of the program. A different
    // package — a newer version, a rebuild of the same number, or one installed by hand in another
    // folder — has a different signature, so the fixed copy is remade and never left pointing at the
    // old program. Already matching: start it without copying again.
    let sig = signature(&program(src), version);
    if std::fs::read_to_string(run.join("using")).ok().as_deref() == Some(sig.as_str()) && program(&run).is_file() { return Some(run) }
    let part = dir.join("run.new");
    let _ = std::fs::remove_dir_all(&part);
    copy_dir(&src.join("app"), &part.join("app")).ok()?;
    if !program(&part).is_file() { let _ = std::fs::remove_dir_all(&part); return None }
    std::fs::write(part.join("using"), &sig).ok()?;
    // Never delete run/ in place: on Windows a version that is still running holds its files, and a
    // half-removed folder would be broken. Move the old one aside whole (it moves entirely or not at
    // all), waiting a moment in case a version that just closed is still letting go. If it cannot be
    // moved, give up and let the caller run from the version's own folder.
    if run.exists() {
        let old = dir.join("run.old");
        let _ = std::fs::remove_dir_all(&old);
        let mut moved = std::fs::rename(&run, &old);
        for _ in 0..40 { if moved.is_ok() { break } std::thread::sleep(std::time::Duration::from_millis(25)); moved = std::fs::rename(&run, &old); }
        if moved.is_err() { let _ = std::fs::remove_dir_all(&part); return None }
    }
    std::fs::rename(&part, &run).ok()?;
    let _ = std::fs::remove_dir_all(dir.join("run.old"));
    Some(run)
}
/// The fixed path could not be used (a file in it was held open, or a copy failed), so we run from the
/// version's own folder this time; note it, because the firewall may ask once more on this start.
fn log_fallback(dir: &Path, v: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("run.log")) {
        let _ = f.write_all(format!("ran {v} from its own folder, not the fixed one; the firewall may ask again this time\n").as_bytes());
    }
}

/// Folders with the libraries this computer does not have.
#[cfg(target_os = "linux")]
fn missing_libraries(dir: &Path) -> Vec<PathBuf> {
    use std::ffi::{CString, c_char, c_int, c_void};
    unsafe extern "C" { fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void; }
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join("app").join("lib")).into_iter().flatten().flatten().filter(|e| CString::new(e.file_name().to_string_lossy().as_bytes()).is_ok_and(|n| unsafe { dlopen(n.as_ptr(), 1) }.is_null())).map(|e| e.path()).collect();
    v.sort();
    v
}
/// `visitor`: another package than the installed one, started by hand. The program then leaves the choice alone.
fn command(root: &Path, runs: &str, builtin: &str, visitor: bool) -> Command {
    let mut c = Command::new(program(root));
    c.args(std::env::args_os().skip(1)).env("COMPOSER_LAUNCHER", std::env::current_exe().unwrap_or_default()).env("COMPOSER_RUNS", runs).env("COMPOSER_BUILT_IN", builtin);
    if visitor { c.env("COMPOSER_VISITOR", "1"); } else { c.env_remove("COMPOSER_VISITOR"); }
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
/// A program just written to disk can be reported busy (ETXTBSY) for a moment when it is run at once; short waits clear it.
fn busy(e: &std::io::Error) -> bool { e.raw_os_error() == Some(26) }
/// Start it and be gone, where the system can do that.
fn hand_over(mut c: Command) -> ! {
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt;
      for _ in 0..200 { let e = c.exec(); if !busy(&e) { stop(&format!("Composer could not be started: {e}")) } std::thread::sleep(std::time::Duration::from_millis(5)); }
      stop("Composer could not be started: its file stayed busy.") }
    #[cfg(not(unix))]
    { for _ in 0..200 { match c.status() { Ok(s) => std::process::exit(s.code().unwrap_or(1)), Err(e) if busy(&e) => std::thread::sleep(std::time::Duration::from_millis(5)), Err(e) => stop(&format!("Composer could not be started: {e}")) } }
      stop("Composer could not be started: its file stayed busy.") }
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
    // Whose choice is it? The path of the installed package stands in it since a person or the updater last chose a version.
    // Before that (an older choice, or the package was taken away) it is of the package whose number stands in it.
    let home = Path::new(&c.home);
    let live = !c.home.is_empty() && home.is_file();
    let mine = if live { home.canonicalize().is_ok_and(|h| h == me) } else { using == BUILT_IN || c.builtin == builtin };
    // An AI at the door is no sign that a new version works, nor that it does not.
    let window = std::env::args().nth(1).as_deref() != Some("--mcp");
    // Only the installed package, started as a window, changes what the next start runs.
    let writes = mine && window;
    // Another package beside the installed one runs what it brought.
    if live && !mine { (using, c) = (BUILT_IN.into(), Choice { builtin: builtin.clone(), ..Choice::default() }) }
    // A newer package was installed by hand, or the version is gone from the disk.
    let newer = c.builtin != builtin && number(&builtin) > number(&using);
    if using != BUILT_IN && (newer || number(&using).is_none() || !program(&root(&using)).is_file()) {
        c = Choice { using: BUILT_IN.into(), builtin: builtin.clone(), home: c.home, ..Choice::default() };
        if writes { write(&dir, &c) }
        using = BUILT_IN.into();
    }
    // From one fixed path, so each update is the same program to the firewall. Falls back to the version's own folder.
    let launch = |v: &str| -> PathBuf { let r = root(v); let ver = if v == BUILT_IN { builtin.as_str() } else { v }; match stable(&dir, ver, &r) { Some(p) => p, None => { log_fallback(&dir, v); r } } };
    if using != BUILT_IN && c.trial && window {
        let r = { let mut c = command(&launch(&using), &using, &builtin, !mine); let mut r = c.status(); let mut n = 0; while r.as_ref().err().is_some_and(busy) && n < 200 { std::thread::sleep(std::time::Duration::from_millis(5)); r = c.status(); n += 1; } r };
        let now = read(&dir);
        if r.as_ref().is_ok_and(|s| s.success()) || !now.trial || now.using != using {
            if writes && now.trial && now.using == using { write(&dir, &Choice { trial: false, ..now }) }
            std::process::exit(r.ok().and_then(|s| s.code()).unwrap_or(1))
        }
        // It stopped with an error before it had run for a while: back to the one before.
        let back = if number(&c.back).is_some() && program(&root(&c.back)).is_file() { c.back.clone() } else { BUILT_IN.to_string() };
        if writes { write(&dir, &Choice { using: back.clone(), back: String::new(), trial: false, failed: using, builtin: builtin.clone(), home: now.home }) }
        using = back;
    }
    hand_over(command(&launch(&using), &using, &builtin, !mine))
}
