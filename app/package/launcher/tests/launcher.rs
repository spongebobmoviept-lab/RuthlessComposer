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
    b.version("0.2.0", "sed -i s/trial=yes/trial=no/ \"$COMPOSER_CONFIG/app/choice\"; exit 1");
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
    assert!(run.join("app/composer-app").exists(), "it runs from the one fixed path");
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
