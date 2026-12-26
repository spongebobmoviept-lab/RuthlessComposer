//! The page Power of a house, and what a WattBox does by itself. On made-up answers.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use area::{Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn open() -> Look { let mut l = Look::sized(IN, 1500.0, 3600.0, |r| r); l.see("Front Gate"); l.tab("ovrc"); l.see("Rack Switch"); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
fn care() -> Look { let mut l = open(); l.pick("Rack WattBox"); l.press("What it does by itself"); l.see("It pings every 5 minutes"); l }
fn typed(l: &mut Look, name: &str, yes: &str, op: &str, want: Value) {
    assert!(l.find(yes)[0].off, "{op}: the name comes first");
    l.write("The name", name);
    l.press(yes);
    l.see(&format!("Done: {op}."));
    assert_eq!(calls(l, op).last().unwrap(), &want);
}

/// His row 48: every outlet of the house in one list, whatever the box is, and the way to the makes OvrC does not know.
#[test]
fn every_outlet_of_the_house_in_one_list() {
    let mut l = open();
    l.page("Power");
    l.see("3 outlets and 2 powered ports.");
    l.see("Porch Access Point");
    l.see("Attic WattBox: It does not answer.");
    l.not("Port 7");
    l.press("Also the ports that feed nothing (1)");
    l.see("Port 7");
    l.press("Restart Port 3 of Rack Switch...");
    l.press("Restart it");
    l.until("it was asked", |l| calls(l, "port_restart") == [json!({ "device": id(0x103), "port": "lan-3" })]);
    // Two marked ones go one after the other, and what the house needs cannot be marked.
    assert!(l.find("Mark Modem of Rack WattBox").is_empty());
    l.press("Mark Rack TV of Rack WattBox");
    l.press("Mark Subwoofer of Rack WattBox");
    l.press("Restart the 2 marked...");
    l.press("Restart them");
    l.see("Done: outlets_restart.");
    assert_eq!(calls(&mut l, "outlets_restart"), [json!({ "device": id(0x104), "outlets": [2, 5] })]);
    // The modem: the engine refuses the plain way, and the same goes on with its name typed.
    l.press("Restart Modem of Rack WattBox...");
    l.see("The house needs this outlet to stay online");
    l.write("The name", "modem");
    l.press("Do it");
    l.until("it was asked", |l| calls(l, "outlet_network") == [json!({ "device": id(0x104), "outlet": 1, "do": "restart" })]);
    l.press("What Rack WattBox does by itself");
    l.see("It pings every 5 minutes");
}

#[test]
fn the_other_makes_are_one_click_away() {
    let mut l = open();
    l.page("Power");
    l.press("Power outlets in Tools");
    l.until("the page Network", |l| l.here() == "net");
}

#[test]
fn it_restarts_the_modem_when_nothing_answers() {
    let mut l = care();
    assert_eq!(calls(&mut l, "watt_care"), [json!({ "device": id(0x104) })]);
    l.see("It is off for the whole WattBox, so the rules below do nothing yet.");
    l.press("Do they answer now?");
    l.see("Answers, 12 ms");
    l.press("Restart outlets by itself");
    typed(&mut l, "Rack WattBox", "Yes, do it", "self_restart", json!({ "device": id(0x104), "on": true }));
    l.press("Add an address...");
    l.write("New name", "Bank");
    l.see("The address looks like 8.8.8.8 or google.com");
    l.write("Address or name", "bank.example.com");
    l.press("Save...");
    l.press("Change it");
    l.see("Done: self_restart_host.");
    assert_eq!(calls(&mut l, "self_restart_host"), [json!({ "device": id(0x104), "name": "Bank", "host": "bank.example.com", "protocol": "TCP" })]);
    l.press("When it restarts 1 Modem...");
    assert!(l.find("Save...")[0].off, "nothing is different yet");
    l.press("Internet");
    l.see("Choose what it looks at");
    l.press("Cancel");
    l.press("Change how often...");
    l.write("Restarts one after the other, at most", "0");
    l.see("0 is without end");
    l.press("Save...");
    typed(&mut l, "Rack WattBox", "Change it", "self_restart_times", json!({ "device": id(0x104), "tries": 0 }));
}

#[test]
fn a_timer_is_made_changed_and_taken_back() {
    let mut l = care();
    l.press("Add a timer...");
    l.write("New name", "Modem weekly");
    l.see("Choose an outlet");
    l.press("1 Modem");
    l.write("At", "05:30");
    l.see("Choose a day");
    l.press("Sun");
    l.press("Save...");
    typed(&mut l, "Rack WattBox", "Change it", "timer_set", json!({ "device": id(0x104), "name": "Modem weekly", "do": "restart", "outlets": [1], "time": "05:30", "days": [1] }));
    l.press("Timer Night");
    typed(&mut l, "Rack WattBox", "Change it", "timer_set", json!({ "device": id(0x104), "timer": 1, "on": false }));
    l.press("Timers as before...");
    typed(&mut l, "Rack WattBox", "Put it back", "power_back", json!({ "device": id(0x104), "what": "timers" }));
}

#[test]
fn the_buttons_the_battery_and_the_warmth() {
    let mut l = care();
    l.see("Switch on: outlet 2, \"Rack TV\"");
    l.press("Press Movie...");
    typed(&mut l, "Movie", "Press it", "button_press", json!({ "device": id(0x104), "button": "button1" }));
    l.see("76.1 °F");
    l.see("Nothing plugged in");
    l.press("The warning makes a sound");
    l.press("Change it");
    l.see("Done: battery_alarm.");
    assert_eq!(calls(&mut l, "battery_alarm"), [json!({ "device": id(0x104), "muted": true })]);
    // What this model does not show is said, with the way to where it may stand.
    l.see("OvrC does not show this for this model: its alarms.");
    assert!(!l.find("Look in OvrC").is_empty() && !l.find("Set the buttons in OvrC").is_empty());
}

#[test]
fn nothing_is_cut_off_in_a_narrow_window() {
    for (w, h) in [(808.0, 4200.0), (1600.0, 3600.0)] {
        let mut l = Look::sized(IN, w, h, |r| r);
        l.see("Front Gate");
        l.tab("ovrc");
        l.see("Main House");
        if l.find("Network").is_empty() { l.press("Lake House"); l.press("Main House"); }
        l.until("the pages", |l| !l.find("Network").is_empty());
        let whole = |l: &Look, at: &str| {
            // A long place in the project is shortened in the table of the devices, and whole beside it.
            let bad: Vec<String> = l.painted().into_iter().filter(|p| !p.text.contains(" › ")).filter(|p| p.short || p.rect.left() < p.room.left() - 1.5 || p.rect.right() > p.room.right() + 1.5).map(|p| p.text).collect();
            assert!(bad.is_empty(), "{w} wide, {at}: {bad:?}");
        };
        l.page("Power");
        l.see("3 outlets and 2 powered ports.");
        whole(&l, "Power");
        l.press("What Rack WattBox does by itself");
        l.see("It pings every 5 minutes");
        whole(&l, "What it does by itself");
        for b in ["Add an address...", "When it restarts 1 Modem...", "Change how often...", "Change the timer Night...", "1 Modem on battery...", "Rename sensor 1...", "Rename the button Movie..."] {
            l.press(b);
            l.see("Save...");
            whole(&l, b);
            l.press("Cancel");
            l.not("Save...");
        }
    }
}
