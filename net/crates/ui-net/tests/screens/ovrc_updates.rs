//! Updates in the tab OvrC: from the device itself, and the page Updates of a house. On made-up answers.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use area::record::Recording;
use area::{Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn open(f: impl FnOnce(Recording) -> Recording) -> Look { let mut l = Look::sized(IN, 1500.0, 1400.0, f); l.see("Front Gate"); l.tab("ovrc"); l.see("Rack Switch"); l }
fn yes(l: &mut Look) -> usize { l.t.calls("ovrc", "answer").iter().filter(|a| a["yes"] == true).count() }

/// "A newer firmware is there" is no dead end any more.
#[test]
fn a_newer_firmware_has_its_button_on_the_device() {
    let mut l = open(|r| r);
    l.pick("Rack Router");
    l.see("A newer firmware is there");
    l.press("Update it...");
    l.see("Really update_start?");
    assert!(l.find("Update it")[0].off, "the name has to be typed first");
    l.write("The name", "rack switch");
    l.press("Update it");
    l.see("Done: update_start.");
    assert_eq!((l.t.calls("ovrc", "update_start"), yes(&mut l)), (vec![json!({ "device": id(0x102) })], 1));
}

#[test]
fn the_page_has_them_in_their_order_and_what_is_missing_has_its_button() {
    let mut l = open(|r| r.on("tools", "backup_start", |_| Ok(json!({}))).on("tools", "backup_status", |_| Ok(json!({ "state": "done", "complete": true }))));
    l.page("Updates");
    for t in ["One after the other, from the top down.", "OvrC gets no answer from it.", "Last, and alone", "Control4 OS 3.4.3 becomes 4.0.0", "With it: Kitchen Screen (Kitchen)", "Make a backup first."] { l.see(t) }
    assert!(l.find("Update Gym Amplifier...")[0].off && l.find("Update Main Controller...")[0].off && !l.find("Update Rack Switch...")[0].off);
    l.press("What is new for Rack Switch");
    l.see("2.4.1 becomes 2.5.0");
    l.see("Fixes the made-up fault.");
    // The backup is made here, and then it is looked again what else is missing.
    let before = l.t.calls("ovrc", "os_state").len();
    l.press("Back up first");
    l.see("The backup is done.");
    l.until("it looks again", |l| l.t.calls("ovrc", "os_state").len() > before);
    l.press("Update Rack Switch...");
    l.press("Cancel");
    assert_eq!(yes(&mut l), 0);
}

#[test]
fn how_far_a_controller_is_and_nothing_else_meanwhile() {
    let run = |over: bool| json!({ "over": over, "to": "4.0.0", "says": if over { "The update is done." } else { "The new version is loaded." }, "good": if over { json!(true) } else { Value::Null }, "can_stop": !over, "devices": [{ "name": "Main Controller", "main": true, "state": if over { "Done" } else { "Updating" }, "percent": 40, "version": "3.4.3" }] });
    let mut l = open(move |r| r.on("ovrc", "os_state", move |_| Ok(json!({ "now": "3.4.3", "new": "4.0.0", "others": [], "in_the_way": [], "can": false, "why": "runs", "why_not": "An update runs on this controller.", "run": run(false) }))));
    l.page("Updates");
    l.see("The new version is loaded.");
    l.see("Updating, 40%, 3.4.3");
    assert!(l.find("Update Rack Switch...")[0].off, "one after the other");
    l.press("Stop Main Controller...");
    l.write("The name", "Main Controller");
    l.press("Stop it");
    l.see("Done: os_stop.");
    assert_eq!(l.t.calls("ovrc", "os_stop"), [json!({ "device": id(0x101) })]);
}

#[test]
fn a_controller_that_is_not_registered_leads_to_control() {
    let mut l = open(|r| r.on("ovrc", "os_state", |_| Ok(json!({ "now": "3.4.3", "new": "4.0.0", "others": [], "in_the_way": ["Update the made-up driver first"], "can": false, "why": "not_registered", "why_not": "OvrC only updates a controller that is registered.", "run": Value::Null }))));
    l.page("Updates");
    l.see("Update the made-up driver first");
    l.press("Register it under Control");
    l.see("Register this controller...");
}
