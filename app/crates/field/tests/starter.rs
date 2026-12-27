//! #33: what the page says of the small program that starts this one, and when that one is known to be good. A test program of its
//! own: what the launcher says stands in the environment, which is one for all tests of a program.
#[path = "fake.rs"]
#[allow(dead_code)]
mod fake;
use area::json;
use fake::*;
use field::update::Versions;

#[test]
fn the_page_tells_of_an_old_or_broken_starter() {
    let set = |k: &str, v: &str| unsafe { std::env::set_var(k, v) };
    let mine = field::report::version();
    set("COMPOSER_LAUNCHER", "/installed/composer"); set("COMPOSER_RUNS", mine); set("COMPOSER_BUILT_IN", "0.1.0");
    let d = dir();
    let (s, v) = (service(&d, "http://127.0.0.1:9", &Chain::default()), Versions(d.0.join("app")));
    let file = d.0.join("app/choice");
    std::fs::create_dir_all(d.0.join("app")).unwrap();
    let choose = |more: &str| std::fs::write(&file, format!("use={mine}\nback=built-in\ntrial=no\nfailed=\nbuiltin=0.1.0\nhome=/installed/composer\n{more}")).unwrap();
    choose("");
    let says = || s.status()["update"]["starter"].clone();
    // A package of before: an update cannot replace its starter, and the page says what to do.
    assert!(says().as_str().unwrap().contains("(0.1.0)") && says().as_str().unwrap().contains("install the package"), "{}", says());
    set("COMPOSER_LAUNCHER_HANDS_OVER", "1");
    assert_eq!(says(), json!(null));
    // Started by the installed one: that says nothing of the other.
    v.confirm(mine);
    assert_eq!(v.choice().launcher, "");
    choose(&format!("launcher={mine} began 12ab\n"));
    set("COMPOSER_LAUNCHER_VIA", mine);
    v.confirm(mine);
    assert_eq!(v.choice().launcher, format!("{mine} ok 12ab"));
    assert_eq!(says(), json!(null));
    choose(&format!("launcher={mine} bad 12ab\n"));
    assert!(says().as_str().unwrap().contains("did not work here"));
    // What was known is of that version only.
    std::fs::create_dir_all(d.0.join("app/versions/9.1.0/app")).unwrap();
    std::fs::write(d.0.join(format!("app/versions/9.1.0/app/composer-app{}", std::env::consts::EXE_SUFFIX)), "x").unwrap();
    v.switch("9.1.0", mine, "0.1.0", true).unwrap();
    assert_eq!((v.choice().launcher.as_str(), v.choice().home.as_str()), ("", "/installed/composer"));
}
