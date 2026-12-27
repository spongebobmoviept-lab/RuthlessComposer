//! The window to choose files where the desktop has no portal: zenity, a small program many Linux desktops have. `rfd` starts it
//! too, but without a title, in a folder of its own, and nobody could close it again.
use kit::files::{Question, What};
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::{ffi::{OsStrExt, OsStringExt}, process::CommandExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// Whether the desktop has a window for files of its own. Asked as `rfd` asks later; without one it would take zenity.
pub fn portal() -> bool {
    let ask = || -> zbus::Result<()> {
        let c = zbus::blocking::connection::Builder::session()?.method_timeout(Duration::from_secs(10)).build()?;
        c.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.DBus.Properties"), "Get", &("org.freedesktop.portal.FileChooser", "version")).map(|_| ())
    };
    ask().is_ok()
}

fn words(q: &Question) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec!["--file-selection".into(), format!("--title={}", q.title).into()];
    match q.what {
        What::File => {}
        What::Files => v.extend(["--multiple".into(), "--separator=\n".into()]),
        What::Folder => v.push("--directory".into()),
        What::Save => v.extend(["--save".into(), "--confirm-overwrite".into()]),
    }
    let name = if q.what == What::Save { q.name.as_str() } else { "" };
    if q.folder.is_some() || !name.is_empty() {
        let mut f = OsString::from("--filename=");
        // With a slash at the end it is a folder to begin in, not something to choose. Zenity 4.0 (Ubuntu 24.04) opens the
        // folder above all the same; with a space after the slash every version opens the right one.
        if let Some(d) = &q.folder { f.push(d); if !d.as_os_str().as_bytes().ends_with(b"/") { f.push("/") } }
        f.push(if matches!(q.what, What::File | What::Files) { " " } else { name });
        v.push(f);
    }
    if q.what != What::Folder {
        for (name, ends) in &q.kinds {
            let all: Vec<String> = ends.iter().flat_map(|e| if e == "*" { vec!["*".into()] } else { vec![format!("*.{e}"), format!("*.{}", e.to_uppercase())] }).collect();
            v.push(format!("--file-filter={name} | {}", all.join(" ")).into());
        }
        if !q.kinds.is_empty() && q.what != What::Save { v.push("--file-filter=All files | *".into()) }
    }
    v
}

/// Shows it and waits. `over`: nobody waits for the answer any more, so it closes. `None`: there is no such window here;
/// `Some(None)`: cancelled. It also closes when this program ends, however that happens.
pub fn ask(program: &OsStr, q: &Question, over: impl Fn() -> bool) -> Option<Option<Vec<PathBuf>>> {
    let began = Instant::now();
    let mut leash = c4_ai::Leash::new();
    let mut child = Command::new(program).args(words(q)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0).spawn().ok()?;
    leash.hold(child.id());
    let (tx, rx) = channel();
    let mut out = child.stdout.take()?;
    std::thread::spawn(move || { let mut v = vec![]; let _ = out.read_to_end(&mut v); let _ = tx.send(v); });
    let said = loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) => break v,
            Err(RecvTimeoutError::Timeout) if !over() => {}
            Err(_) => { leash.end(); let _ = child.wait(); return Some(None) }
        }
    };
    let ok = child.wait().is_ok_and(|s| s.success());
    let paths: Vec<PathBuf> = said.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|l| PathBuf::from(OsString::from_vec(l.to_vec()))).collect();
    // Nobody says no that fast.
    if !ok && paths.is_empty() && began.elapsed() < Duration::from_millis(400) { return None }
    Some(Some(paths).filter(|p| ok && !p.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn question(what: What) -> Question { Question { title: "Load Project from File".into(), yes: "Load".into(), what, name: "House.c4p".into(), kinds: vec![("Projects".into(), vec!["c4p".into(), "zip".into()])], folder: Some("/tmp/my houses".into()), help: String::new() } }
    #[test]
    fn it_gets_the_title_and_the_folder() {
        let has = |what, w: &str| words(&question(what)).iter().any(|x| x == w);
        for w in [What::File, What::Files, What::Folder, What::Save] { assert!(has(w, "--title=Load Project from File")); }
        assert!(has(What::File, "--filename=/tmp/my houses/ ") && has(What::Files, "--filename=/tmp/my houses/ ") && has(What::Folder, "--filename=/tmp/my houses/") && has(What::Save, "--filename=/tmp/my houses/House.c4p"));
        assert!(has(What::File, "--file-filter=Projects | *.c4p *.C4P *.zip *.ZIP") && has(What::File, "--file-filter=All files | *"));
        assert!(has(What::Files, "--multiple") && has(What::Folder, "--directory") && has(What::Save, "--save"));
    }
    #[test]
    fn it_answers_is_cancelled_and_is_closed() {
        let d = tempfile::tempdir().unwrap();
        let stand_in = |text: &str| { let p = d.path().join(format!("zenity-{}", text.len())); std::fs::write(&p, format!("#!/bin/sh\n{text}\n")).unwrap(); std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap(); p };
        let q = question(What::Files);
        let two = stand_in("printf '/a/one.c4p\\n/a/b c.zip\\n'");
        assert_eq!(ask(two.as_os_str(), &q, || false), Some(Some(vec!["/a/one.c4p".into(), "/a/b c.zip".into()])));
        assert_eq!(ask(stand_in("sleep 0.6; exit 1").as_os_str(), &q, || false), Some(None));
        assert_eq!(ask(stand_in("exit 1").as_os_str(), &q, || false), None, "it could not open its window");
        assert_eq!(ask(OsStr::new("/there/is/no/zenity"), &q, || false), None);
        // Cancel in Composer: the window goes, and nobody waits for it.
        let pid = d.path().join("pid");
        let long = stand_in(&format!("echo $$ > '{}'; exec sleep 60", pid.display()));
        let t = Instant::now();
        assert_eq!(ask(long.as_os_str(), &q, || pid.exists() && t.elapsed() > Duration::from_millis(300)), Some(None));
        assert!(t.elapsed() < Duration::from_secs(5));
        let pid = std::fs::read_to_string(&pid).unwrap();
        assert!(!std::path::Path::new("/proc").join(pid.trim()).exists(), "it still runs");
    }
}
