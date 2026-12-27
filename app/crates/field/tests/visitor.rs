//! #14: another package than the installed one, started by hand beside it. A test program of its own: what the launcher says
//! stands in the environment, which is one for all tests of a program.
#[path = "fake.rs"]
#[allow(dead_code)]
mod fake;
use area::json;
use fake::*;
use field::update::{Versions, file_name, sha256};

fn put(folder: &std::path::Path, version: &str) {
    std::fs::create_dir_all(folder).unwrap();
    let mut t = tar::Builder::new(flate2::write::GzEncoder::new(vec![], flate2::Compression::fast()));
    let mut add = |name: String, data: &[u8]| { let mut h = tar::Header::new_gnu(); h.set_size(data.len() as u64); h.set_mode(0o755); h.set_cksum(); t.append_data(&mut h, name, data).unwrap(); };
    add(format!("composer-{version}/app/composer-app{}", std::env::consts::EXE_SUFFIX), b"#!/bin/sh\nexit 0\n");
    add(format!("composer-{version}/app/VERSION"), version.as_bytes());
    let name = file_name(version);
    std::fs::write(folder.join(&name), t.into_inner().unwrap().finish().unwrap()).unwrap();
    let sum = sha256(&folder.join(&name)).unwrap();
    std::fs::write(folder.join("SHA256SUMS"), format!("{sum}  {name}\n")).unwrap();
}

#[test]
fn a_visitor_changes_the_choice_only_when_a_person_does() {
    // Set before anything else runs in this program: it has this one test.
    unsafe { std::env::set_var("COMPOSER_LAUNCHER", "/elsewhere/composer"); std::env::set_var("COMPOSER_RUNS", "built-in"); std::env::set_var("COMPOSER_BUILT_IN", "0.1.0"); std::env::set_var("COMPOSER_VISITOR", "1"); }
    let d = dir();
    let (s, v) = (service(&d, "http://127.0.0.1:9", &Chain::default()), Versions(d.0.join("app")));
    // The installed package has one that it tries out, and it is the very version this one is.
    let mine = field::report::version();
    let theirs = format!("use={mine}\nback=built-in\ntrial=yes\nfailed=\nbuiltin=0.1.0\nhome=/installed/composer\n");
    std::fs::create_dir_all(d.0.join("app")).unwrap();
    std::fs::write(d.0.join("app/choice"), &theirs).unwrap();
    let now = || std::fs::read_to_string(d.0.join("app/choice")).unwrap();
    // It ran for a while, and a new version lies in the folder: neither is its business.
    v.confirm(mine);
    put(&d.0.join("app/new"), "9.1.0");
    s.look_here();
    assert_eq!(now(), theirs);
    // It does not tell of the other one's next start, but the new version can be seen.
    let u = s.status()["update"].clone();
    assert_eq!((s.ready(), &u["next"], &u["back"], &u["newer"][0]["version"]), (None, &json!(null), &json!(null), &json!("9.1.0")));
    assert!(s.call("update_back", json!({ "confirm": true })).is_err());
    assert_eq!(now(), theirs);
    // A person installs it here: that is a choice, and from now on this is the installed one.
    s.call("update_install", json!({ "version": "9.1.0" })).unwrap();
    assert_eq!((v.choice().using.as_str(), v.choice().home.as_str(), v.visiting()), ("9.1.0", "/elsewhere/composer", false));
    assert_eq!(s.status()["update"]["next"], "9.1.0");
}
