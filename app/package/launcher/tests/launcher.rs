//! The real launcher with small scripts in place of the program.
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Box_ { dir: PathBuf }
impl Drop for Box_ { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
fn script(root: &Path, version: &str, body: &str) {
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::write(root.join("app/VERSION"), version).unwrap();
    std::fs::write(root.join("app/composer-app"), format!("#!/bin/sh\necho \"{version} $COMPOSER_RUNS $*\"\n{body}\n")).unwrap();
    std::fs::set_permissions(root.join("app/composer-app"), std::fs::Permissions::from_mode(0o755)).unwrap();
}
impl Box_ {
    fn new(name: &str) -> Box_ {
        let dir = std::env::temp_dir().join(format!("launcher-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data/app")).unwrap();
        script(&dir.join("inst"), "0.1.0", "");
        std::fs::copy(env!("CARGO_BIN_EXE_composer-launcher"), dir.join("inst/composer")).unwrap();
        Box_ { dir }
    }
    fn version(&self, v: &str, body: &str) { script(&self.dir.join("data/app/versions").join(v), v, body) }
    fn choose(&self, s: &str) { std::fs::write(self.dir.join("data/app/choice"), s).unwrap() }
    fn choice(&self) -> String { std::fs::read_to_string(self.dir.join("data/app/choice")).unwrap_or_default() }
    fn run(&self) -> String { self.run_at("inst") }
    fn run_at(&self, inst: &str) -> String { self.start(inst, "--area") }
    /// Another package in a folder of its own.
    fn package(&self, inst: &str, version: &str) {
        script(&self.dir.join(inst), version, "echo \"visitor=$COMPOSER_VISITOR\"");
        std::fs::copy(env!("CARGO_BIN_EXE_composer-launcher"), self.dir.join(inst).join("composer")).unwrap();
    }
    fn home(&self) -> String { self.dir.join("inst/composer").display().to_string() }
    fn start(&self, inst: &str, first: &str) -> String {
        // Under parallel tests a just-copied binary can be reported busy (ETXTBSY) for a moment; wait and try again.
        loop {
            match Command::new(self.dir.join(inst).join("composer")).arg(first).arg("two words").env("COMPOSER_CONFIG", self.dir.join("data")).output() {
                Ok(o) => return String::from_utf8(o.stdout).unwrap(),
                Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(e) => panic!("{e}"),
            }
        }
    }
}
#[test]
fn without_a_choice_the_installed_one_starts() { let b = Box_::new("plain"); assert_eq!(b.run(), "0.1.0 built-in --area two words\n") }
#[test]
fn a_good_update_is_kept() {
    let b = Box_::new("good");
    b.version("0.2.0", "");
    b.choose("use=0.2.0\nback=built-in\ntrial=yes\nbuiltin=0.1.0\n");
    assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n");
    assert!(b.choice().contains("trial=no") && b.choice().contains("use=0.2.0"));
}
#[test]
fn a_broken_update_goes_back_at_once() {
    let b = Box_::new("broken");
    b.version("0.2.0", ""); b.version("0.3.0", "kill -SEGV $$");
    b.choose("use=0.3.0\nback=0.2.0\ntrial=yes\nbuiltin=0.1.0\n");
    assert_eq!(b.run(), "0.3.0 0.3.0 --area two words\n0.2.0 0.2.0 --area two words\n");
    assert!(b.choice().contains("use=0.2.0") && b.choice().contains("failed=0.3.0"));
    assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n");
}
#[test]
fn a_crash_long_after_the_trial_changes_nothing() {
    let b = Box_::new("later");
    // The program says that it is fine, and crashes afterwards.
    b.version("0.2.0", "f=\"$COMPOSER_CONFIG/app/choice\"; sed s/trial=yes/trial=no/ \"$f\" > \"$f.x\" && mv \"$f.x\" \"$f\"; exit 1");
    b.choose("use=0.2.0\nback=built-in\ntrial=yes\nbuiltin=0.1.0\n");
    assert_eq!(b.run().lines().count(), 1);
    assert!(b.choice().contains("use=0.2.0"));
}
#[test]
fn a_missing_version_or_a_bad_name_falls_back() {
    let b = Box_::new("missing");
    for v in ["0.9.0", "../../x"] { b.choose(&format!("use={v}\nbuiltin=0.1.0\n")); assert_eq!(b.run(), "0.1.0 built-in --area two words\n"); assert!(b.choice().contains("use=built-in")) }
}
#[test]
fn a_newer_package_wins_over_an_old_update() {
    let b = Box_::new("package");
    b.version("0.2.0", "");
    script(&b.dir.join("inst"), "0.3.0", "");
    b.choose("use=0.2.0\nback=built-in\ntrial=no\nbuiltin=0.1.0\n");
    assert_eq!(b.run(), "0.3.0 built-in --area two words\n");
    // Chosen on purpose after that: respected.
    b.choose("use=0.2.0\nback=built-in\ntrial=no\nbuiltin=0.3.0\n");
    assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n");
}
#[test]
fn every_version_runs_from_one_fixed_path() {
    // So Windows Firewall sees the same program across updates and one "Allow" lasts.
    let b = Box_::new("firewall");
    b.version("0.2.0", ""); b.version("0.3.0", "");
    let run = b.dir.join("data/app/run");
    b.choose("use=0.2.0\nback=built-in\ntrial=no\nbuiltin=0.1.0\n");
    assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n");
    assert!(run.join("app").join(if cfg!(target_os = "macos") { "Composer" } else { "composer-app" }).exists(), "it runs from the one fixed path");
    assert!(std::fs::read_to_string(run.join("using")).unwrap().starts_with("0.2.0 "), "the fixed copy is marked with the version it holds");
    // A newer version reuses the very same folder: same path, so no new firewall prompt.
    b.choose("use=0.3.0\nback=0.2.0\ntrial=no\nbuiltin=0.1.0\n");
    assert_eq!(b.run(), "0.3.0 0.3.0 --area two words\n");
    assert!(std::fs::read_to_string(run.join("using")).unwrap().starts_with("0.3.0 "), "the fixed copy now holds the newer version");
}
#[test]
fn two_packages_with_one_data_folder_each_start_their_own() {
    // Vitrea's find: a second package (different built-in version) sharing one data folder must start
    // its OWN program from the fixed path, never the first package's copy left behind in run/.
    let b = Box_::new("twopkg");
    script(&b.dir.join("inst2"), "0.3.0", "");
    std::fs::copy(env!("CARGO_BIN_EXE_composer-launcher"), b.dir.join("inst2/composer")).unwrap();
    assert_eq!(b.run_at("inst"), "0.1.0 built-in --area two words\n");
    assert_eq!(b.run_at("inst2"), "0.3.0 built-in --area two words\n", "the second package starts its own program, not the first from run/");
    // And back to the first package: the fixed copy is remade for it again.
    assert_eq!(b.run_at("inst"), "0.1.0 built-in --area two words\n");
}

/// #14: a package that somebody only tries, or that an AI starts, changed what the installed one starts.
#[test]
fn another_package_leaves_the_choice_alone() {
    let b = Box_::new("visitor");
    b.version("0.2.0", "");
    b.package("older", "0.0.9"); b.package("newer", "0.3.0");
    for trial in ["no", "yes"] {
        let chosen = format!("use=0.2.0\nback=built-in\ntrial={trial}\nfailed=\nbuiltin=0.1.0\nhome={}\n", b.home());
        b.choose(&chosen);
        for (inst, v) in [("older", "0.0.9"), ("newer", "0.3.0")] { for first in ["--area", "--mcp"] {
            assert_eq!(b.start(inst, first), format!("{v} built-in {first} two words\nvisitor=1\n"));
            assert_eq!(b.choice(), chosen, "{inst} {first}");
        } }
        assert_eq!(b.start("inst", "--mcp"), "0.2.0 0.2.0 --mcp two words\n");
        assert_eq!(b.choice(), chosen);
        assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n", "the installed one still starts what was chosen");
        assert!(b.choice().contains("trial=no") && b.choice().contains(&format!("home={}", b.home())));
    }
}
#[test]
fn a_choice_of_an_older_version_keeps_what_was_chosen() {
    let b = Box_::new("old-choice");
    b.version("0.2.0", "");
    b.package("newer", "0.3.0"); b.package("middle", "0.1.5");
    // Written by 0.2.25 or before: it does not say whose it is.
    let old = "use=0.2.0\nback=built-in\ntrial=no\nfailed=\nbuiltin=0.1.0\n";
    b.choose(old);
    // A newer package runs its own version, an older one what was chosen; neither writes.
    assert!(b.run_at("newer").starts_with("0.3.0 built-in"));
    assert!(b.start("newer", "--mcp").starts_with("0.3.0 built-in"));
    assert!(b.run_at("middle").starts_with("0.2.0 0.2.0"));
    assert_eq!(b.choice(), old);
    assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n");
}
#[test]
fn a_newer_package_in_the_same_place_wins_and_stays_the_installed_one() {
    let b = Box_::new("over");
    b.version("0.2.0", "");
    script(&b.dir.join("inst"), "0.3.0", "");
    let chosen = format!("use=0.2.0\nback=built-in\ntrial=no\nfailed=\nbuiltin=0.1.0\nhome={}\n", b.home());
    b.choose(&chosen);
    // An AI that comes first gets the new one as well, and leaves the writing to the window.
    assert_eq!(b.start("inst", "--mcp"), "0.3.0 built-in --mcp two words\n");
    assert_eq!(b.choice(), chosen);
    assert_eq!(b.run(), "0.3.0 built-in --area two words\n");
    assert!(b.choice().contains("use=built-in") && b.choice().contains("builtin=0.3.0") && b.choice().contains(&format!("home={}", b.home())));
}
#[test]
fn when_the_installed_package_is_gone_the_next_one_takes_over() {
    let b = Box_::new("gone");
    b.version("0.2.0", "");
    b.package("moved", "0.1.0");
    b.choose(&format!("use=0.2.0\nback=built-in\ntrial=yes\nfailed=\nbuiltin=0.1.0\nhome={}\n", b.dir.join("was/composer").display()));
    assert_eq!(b.run_at("moved"), "0.2.0 0.2.0 --area two words\n");
    assert!(b.choice().contains("trial=no"), "{}", b.choice());
}

// ---- #33: the launcher that came with an update

impl Box_ {
    /// The launcher of a version: this one, marked at its end so that it is another file.
    fn brings(&self, v: &str) {
        let mut b = std::fs::read(env!("CARGO_BIN_EXE_composer-launcher")).unwrap();
        b.extend(v.as_bytes());
        self.puts(v, &b);
    }
    fn puts(&self, v: &str, b: &[u8]) {
        let p = self.dir.join("data/app/versions").join(v).join("composer");
        std::fs::write(&p, b).unwrap();
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn chosen(&self, more: &str) -> String { let s = format!("use=0.2.0\nback=built-in\ntrial=no\nfailed=\nbuiltin=0.1.0\nhome={}\n{more}", self.home()); self.choose(&s); s }
}
const SAYS: &str = "echo \"via=$COMPOSER_LAUNCHER_VIA for=$COMPOSER_LAUNCHER_FOR by=$COMPOSER_LAUNCHER\"";
#[test]
fn the_launcher_of_an_update_takes_over_once_it_worked() {
    let b = Box_::new("takes-over");
    b.version("0.2.0", SAYS);
    b.brings("0.2.0");
    let before = std::fs::read(b.dir.join("inst/composer")).unwrap();
    // The version itself is on trial first. Its launcher is not touched in that start.
    b.choose(&b.chosen("").replace("trial=no", "trial=yes"));
    assert_eq!(b.run(), format!("0.2.0 0.2.0 --area two words\nvia= for= by={}\n", b.home()));
    assert!(b.choice().contains("trial=no") && !b.choice().contains("launcher="));
    // An AI at the door tries nothing.
    assert!(b.start("inst", "--mcp").contains("via= "));
    assert!(!b.choice().contains("launcher="));
    // Then it is tried, and from then on it does the work. To the program the installed one is still the one to start.
    for _ in 0..2 {
        assert_eq!(b.run(), format!("0.2.0 0.2.0 --area two words\nvia=0.2.0 for= by={}\n", b.home()));
        assert!(b.choice().contains("launcher=0.2.0 ok ") && b.choice().contains(&format!("home={}\n", b.home())), "{}", b.choice());
    }
    assert!(b.start("inst", "--mcp").contains("via=0.2.0 "));
    assert_eq!(std::fs::read(b.dir.join("inst/composer")).unwrap(), before, "the installed file stays as it is");
}
#[test]
fn a_launcher_that_does_not_work_never_stops_the_program() {
    for (name, file) in [("bad-exit", &b"#!/bin/sh\nexit 3\n"[..]), ("bad-crash", b"#!/bin/sh\nkill -SEGV $$\n"), ("bad-file", b"not a program"), ("bad-empty", b""), ("bad-idle", b"#!/bin/sh\nexit 0\n")] {
        let b = Box_::new(name);
        b.version("0.2.0", "");
        b.puts("0.2.0", file);
        b.chosen("");
        for _ in 0..2 {
            assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n", "{name}");
            assert!(b.choice().contains("launcher=0.2.0 bad ") && b.choice().contains("use=0.2.0\n"), "{name}: {}", b.choice());
        }
        // Known as good, and broken since: the program starts all the same.
        b.brings("0.2.0"); b.chosen("");
        assert_eq!((b.run().as_str(), b.choice().contains("launcher=0.2.0 ok ")), ("0.2.0 0.2.0 --area two words\n", true));
        b.puts("0.2.0", file);
        assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n", "{name}");
        std::fs::remove_file(b.dir.join("data/app/versions/0.2.0/composer")).unwrap();
        assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n", "{name}");
        b.puts("0.2.0", file);
        // The computer went off in the middle of the first try: it is left alone.
        b.chosen("launcher=0.2.0 try\n");
        assert_eq!(b.run(), "0.2.0 0.2.0 --area two words\n");
        // A later version brings another one, which gets its own try.
        b.version("0.3.0", SAYS); b.brings("0.3.0");
        b.choose(&b.choice().replace("use=0.2.0", "use=0.3.0"));
        assert!(b.run().contains("via=0.3.0 "), "{}", b.choice());
    }
}
#[test]
fn a_visitor_never_hands_over() {
    let b = Box_::new("visitor-hands");
    b.version("0.2.0", SAYS); b.brings("0.2.0");
    b.package("other", "0.0.9");
    b.chosen(""); b.run();
    let chosen = b.choice();
    assert!(chosen.contains("launcher=0.2.0 ok "));
    assert_eq!(b.run_at("other"), "0.0.9 built-in --area two words\nvisitor=1\n");
    assert_eq!(b.choice(), chosen);
    // A launcher that is only told it works for the installed one, from another place, is a visitor still.
    let o = Command::new(b.dir.join("other/composer")).env("COMPOSER_CONFIG", b.dir.join("data")).env("COMPOSER_LAUNCHER_FOR", b.home()).output().unwrap();
    assert!(String::from_utf8(o.stdout).unwrap().contains("visitor=1"));
    assert_eq!(b.choice(), chosen);
}
/// Without a folder of its own for a test, as on a person's computer: the program (`c4_core::place::data()`) puts an update
/// here, and here it has to be found. On a Mac the two were not the same up to 0.2.28, and no update ever started.
#[test]
fn an_update_is_found_where_the_program_puts_it() {
    let b = Box_::new("place");
    let app = b.dir.join("home").join(if cfg!(target_os = "macos") { "Library/Application Support" } else { ".local/share" }).join("c4composer/app");
    script(&app.join("versions/0.2.0"), "0.2.0", "");
    std::fs::write(app.join("choice"), format!("use=0.2.0\nback=built-in\ntrial=no\nfailed=\nbuiltin=0.1.0\nhome={}\n", b.home())).unwrap();
    let o = loop {
        let mut c = Command::new(b.dir.join("inst/composer"));
        match c.arg("--area").env("HOME", b.dir.join("home")).env_remove("COMPOSER_CONFIG").env_remove("XDG_DATA_HOME").output() {
            Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(10)),
            o => break o.unwrap(),
        }
    };
    let said = String::from_utf8(o.stdout).unwrap();
    assert!(said.starts_with("0.2.0 "), "{said}");
}
/// The name of the file is what a Mac calls the program in "Force Quit". An older copy without it is made again.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_calls_it_composer() {
    let b = Box_::new("name");
    script(&b.dir.join("inst"), "0.1.0", "echo \"file=$(basename \"$0\")\"");
    assert!(b.run().contains("file=Composer\n"));
    b.version("0.2.0", "echo \"file=$(basename \"$0\")\"");
    b.choose("use=0.2.0\nback=built-in\ntrial=no\nbuiltin=0.1.0\n");
    let said = b.run();
    assert!(said.starts_with("0.2.0 ") && said.contains("file=Composer\n"), "{said}");
}
