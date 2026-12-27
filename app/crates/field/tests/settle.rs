//! A newer package that a person unpacked by hand and uses from then on. A test program of its own, because what the launcher
//! says stands in the environment.
#[path = "fake.rs"]
#[allow(dead_code)]
mod fake;
use area::json;
use fake::*;
use field::update::Versions;

#[test]
fn a_newer_package_that_runs_becomes_the_installed_one_when_there_is_no_other() {
    // Set before anything else runs in this program: it has this one test.
    unsafe { std::env::set_var("COMPOSER_LAUNCHER", "/unpacked/composer"); std::env::set_var("COMPOSER_RUNS", "built-in"); std::env::set_var("COMPOSER_BUILT_IN", "9.0.0"); std::env::set_var("COMPOSER_VISITOR", "1"); }
    let d = dir();
    let (s, v) = (service(&d, "http://127.0.0.1:9", &Chain::default()), Versions(d.0.join("app")));
    std::fs::create_dir_all(d.0.join("app")).unwrap();
    let put = |t: &str| std::fs::write(d.0.join("app/choice"), t).unwrap();
    let now = || std::fs::read_to_string(d.0.join("app/choice")).unwrap();
    let old = |more: &str| format!("use=0.0.3\nback=built-in\ntrial=no\nfailed=\nbuiltin=0.0.2\n{more}");
    // An installed one that is there keeps its choice, and the page says what that means here.
    let there = d.0.join("installed");
    std::fs::write(&there, "x").unwrap();
    let theirs = old(&format!("home={}\n", there.display()));
    put(&theirs);
    v.confirm("9.0.0");
    assert_eq!(now(), theirs);
    assert_eq!(s.status()["update"]["beside"], true);
    // One that is not newer than what was used takes nothing, wherever the other one is.
    for (use_, builtin) in [("9.0.0", "0.0.2"), ("9.0.1", "0.0.2"), ("0.0.3", "9.0.0")] {
        let c = format!("use={use_}\nback=built-in\ntrial=no\nfailed=\nbuiltin={builtin}\n");
        put(&c);
        v.confirm("9.0.0");
        assert_eq!(now(), c);
    }
    // A choice that does not say whose it is, and one of a package that was thrown away.
    for c in [old(""), old("home=/thrown/away/composer\n")] {
        put(&c);
        assert!(v.visiting());
        v.confirm("9.0.0");
        let is = v.choice();
        assert_eq!((is.using.as_str(), is.builtin.as_str(), is.home.as_str(), v.visiting()), ("built-in", "9.0.0", "/unpacked/composer", false), "{c}");
        assert_eq!(s.status()["update"]["beside"], false);
    }
    // And a person can say so while the other one is there.
    put(&theirs);
    s.call("update_here", json!({})).unwrap();
    assert!(!v.visiting() && now().contains("home=/unpacked/composer"), "{}", now());
}
