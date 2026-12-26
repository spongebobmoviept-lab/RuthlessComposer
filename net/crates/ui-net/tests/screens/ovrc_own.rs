//! "You and your company", and what only the sign-in page has: OvrC's terms and a forgotten password. The real engine is behind the first.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::real::Real;
use area::{Value, json};
use c4_area_ovrc::testing::{COLLEAGUE, WAY_IN};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
const OUT: Start = Start { scanned: true, project: false, other: false, ovrc: false, believes: false, newjob: false, takeover: false };
fn start() -> (Real, Look) {
    let real = Real::new();
    let mut l = Look::sized(IN, 1500.0, 1800.0, |r| real.behind(r));
    l.see("Front Gate");
    l.tab("ovrc");
    l.see("Rack Switch");
    l.press("You and your company");
    l.see("Messages of OvrC");
    (real, l)
}
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }

#[test]
fn what_ovrc_tells_him_and_its_messages() {
    let (real, mut l) = start();
    let one = real.stand.changes().len();
    let name = l.things().into_iter().find(|t| t.role == egui::accesskit::Role::Switch || t.role == egui::accesskit::Role::CheckBox).expect("a switch").name;
    l.press(&name);
    l.press("Change it");
    l.wait(30, "it went out", |_| real.stand.changes().len() > one);
    l.press("Put it away New...");
    l.press("Put it away");
    l.not("Put it away New...");
    l.press("Back to the customers");
    l.see("Rack Switch");
}

#[test]
fn a_password_goes_out_once_and_stays_nowhere() {
    let (_real, mut l) = start();
    l.press("Your sign-in");
    l.write("The password now", "made-up-password");
    l.write("The new one", "MADE-UP-9");
    l.write("The new one again", "MADE-UP-8");
    assert!(l.find("Change it...")[0].off, "it is not the same twice");
    l.write("The new one again", "MADE-UP-9");
    l.press("Would OvrC take it?");
    l.wait(30, "an answer", |l| l.has("OvrC takes this password.") || l.has("OvrC does not take this password."));
    l.press("Change it...");
    l.write("The address", "dealer@example.invalid");
    l.press("Change it");
    l.wait(30, "it is changed", |l| l.has("The password is changed"));
    assert!(l.find("Change it...")[0].off, "the fields are empty again");
}

#[test]
fn the_company_as_the_customer_sees_it() {
    let (real, mut l) = start();
    l.press("Your company");
    l.press("Change the help line...");
    l.write("Phone", "555 0100");
    l.press("Save...");
    l.press("Change it");
    l.wait(30, "it went out", |_| real.last().1.to_string().contains("555 0100"));
    assert_eq!(calls(&mut l, "company_change").len(), 1);
    l.press("Another logo...");
    l.see("The logo of your company");
}

#[test]
fn a_colleague_and_a_group() {
    let (real, mut l) = start();
    l.press("People and groups");
    l.see("Ash Hill");
    l.press("Show his link Ash Hill");
    l.see(WAY_IN);
    l.press("New group...");
    l.write("Name", "Cameras");
    l.press("Ash Hill");
    assert!(l.find("Save...")[0].off, "nobody knows yet whom it reaches");
    l.press("Maple Lane");
    l.press("Save...");
    l.write("The name", "Cameras");
    l.press("Make it");
    l.wait(30, "the group", |l| !l.find("Change Cameras...").is_empty() || l.has("There is no"));
    let a = calls(&mut l, "group_new").pop().unwrap();
    assert_eq!((&a["name"], &a["people"], a["customers"].as_array().unwrap().len(), a.get("admin")), (&json!("Cameras"), &json!([COLLEAGUE]), 1, None));
    // Out of the company only with his name typed.
    let n = real.stand.changes().len();
    l.press("Take him out Ash Hill...");
    l.until("the question", |l| !l.find("Take him out").is_empty());
    assert!(l.find("Take him out")[0].off && real.stand.changes().len() == n);
    l.write("The name", "Ash Hill");
    l.press("Take him out");
    l.wait(30, "he is out", |l| l.find("Take him out Ash Hill...").is_empty());
}

#[test]
fn a_report_of_another_month_and_it_fits() {
    let (_real, mut l) = start();
    l.press("Reports");
    l.see("What OvrC counted for your company");
    l.take("Month", "March");
    l.until("March", |l| calls(l, "reports").last().is_some_and(|a| a["month"] == 3));
    l.size(1008.0, 640.0);
    for p in ["What OvrC tells you", "Your sign-in", "Your company", "People and groups", "Reports"] { l.press(p); super::fits(&l, p) }
}

/// OvrC has new terms: they are read here, and only a click says yes.
#[test]
fn new_terms_are_read_and_agreed_to_here() {
    let mut l = Look::with(OUT, |r| r
        .on("ovrc", "status", |_| Ok(json!({ "signed_in": false, "signing": false, "browser_only": false, "questions": [], "user": "dealer@example.invalid", "since": 0, "step": "terms", "why": "OvrC has new terms.", "kept_in": "", "store_is": "", "store": true, "unfinished": null })))
        .on("ovrc", "terms", |_| Ok(json!({ "at": 1, "terms": { "id": "t-7", "says": "Made up terms." }, "privacy": { "id": "p-3", "says": "Made up privacy." }, "wants_yes": true })))
        .on("ovrc", "terms_accept", |_| Ok(json!({ "signed_in": true, "user": "dealer@example.invalid" }))));
    l.tab("ovrc");
    l.see("Made up terms.");
    l.see("Made up privacy.");
    assert!(calls(&mut l, "terms_accept").is_empty());
    l.press("I agree, sign me in");
    l.until("the yes", |l| calls(l, "terms_accept") == [json!({ "terms": "t-7", "privacy": "p-3" })]);
}

#[test]
fn a_forgotten_password() {
    let mut l = Look::with(OUT, |r| r.on("ovrc", "password_lost", |_| Ok(json!({ "sent": true, "says": "OvrC sends a mail if it knows this address." }))).on("ovrc", "password_new", |_| Ok(json!({ "sent": true, "says": "The new password is set. Sign in with it now." }))));
    l.tab("ovrc");
    l.press("I forgot the password");
    l.write("Email", "dealer@example.invalid");
    l.press("Send me the mail");
    l.see("OvrC sends a mail if it knows this address.");
    l.write("The link", "https://made-up.example.invalid/reset?id=abc-1");
    l.write("New password", "MADE-UP-9");
    assert!(l.find("Set it")[0].off);
    l.write("Once more", "MADE-UP-9");
    l.press("Set it");
    l.see("The new password is set. Sign in with it now.");
    assert_eq!(calls(&mut l, "password_new"), [json!({ "link_secret": "https://made-up.example.invalid/reset?id=abc-1", "new_secret": "MADE-UP-9" })]);
    assert!(!l.has("MADE-UP-9"));
}
