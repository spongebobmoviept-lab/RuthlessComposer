//! Speed: the internet line, and the way to another computer.
use crate::{Look, house};
use area::json;
use house::Start;

fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l.page("Speed"); l }

#[test]
fn the_internet() {
    let mut l = open();
    // Nothing runs by itself; what was measured before is there.
    l.see("Tests of this job");
    assert_eq!(l.times("speed_test"), 0);
    l.see("Download 187 Mb/s");
    l.press("Start the test");
    assert_eq!(l.last("speed_test"), json!({ "to": "internet", "megabytes": 400 }));
    l.see("Download 200 Mb/s");
    l.see("Measured");
    assert_eq!(l.rows().len(), 3);
    // An older one comes back with a click.
    let old = l.rows().pop().unwrap();
    l.pick(&old);
    l.see("Download 42 Mb/s");
}

#[test]
fn never_measured() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "speeds", |_| Ok(json!({ "results": [] }))).on("net", "speed_test", |_| Err(area::AreaError::new(502, "not_the_internet", "Something else answered in place of the internet, like the sign-in page of a guest network."))));
    l.page("Speed");
    l.see("How fast is the internet here?");
    l.press("Start the test");
    l.see("Something else answered in place of the internet");
}

#[test]
fn another_computer() {
    let mut l = open();
    l.press("Another computer");
    l.see("How fast is the way to another computer?");
    assert!(l.find("Start the test")[0].off);
    // The computers of the list are one click away; this one is not among them.
    assert!(l.find("laptop").is_empty());
    l.press("RACK-PC");
    l.press("Start the test");
    assert_eq!(l.last("speed_test"), json!({ "to": "10.77.0.40" }));
    l.see("From the other computer 94 Mb/s");
    l.see("The limit here is the link of this computer");
    l.write("Address of the other computer", "10.77.0.1");
    l.key(egui::Key::Enter);
    l.see("does not offer a speed test");
}

#[test]
fn for_other_computers() {
    let mut l = open();
    l.press("Another computer");
    l.press("Let other computers test against this one");
    l.see("On the other computer, open this page and type");
    l.see("10.77.0.50");
    // The page list shows that something is running.
    l.page("Speed");
    l.press("Let other computers test against this one");
    l.not("On the other computer, open this page and type");
    assert_eq!(l.times("service_stop"), 1);
}

#[test]
fn every_job_has_its_own_tests() {
    let mut l = open();
    l.see("Download 187 Mb/s");
    let n = l.times("speeds");
    l.page("Devices");
    l.press("Example House");
    l.press("Lake House");
    l.until("the other list", |l| l.rows().len() < 5);
    l.page("Speed");
    l.until("they are read again", |l| l.times("speeds") == n + 1);
}

/// Only computers that take a test stand there. Without one it says how to switch it on.
#[test]
fn nobody_takes_a_test() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "speed_partners", |_| Ok(json!({ "ready": [], "not": [{ "name": "RACK-PC", "address": "10.77.0.40" }], "asked": 1 }))));
    l.page("Speed");
    l.press("Another computer");
    l.see("No computer in the list takes a test right now.");
    l.see("on RACK-PC open this program");
    assert!(l.find("RACK-PC").is_empty(), "a click on it would only give an error");
    let n = l.times("speed_partners");
    l.press("Look again");
    assert_eq!(l.times("speed_partners"), n + 1);
}
