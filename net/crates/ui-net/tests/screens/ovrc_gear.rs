//! The gear itself in the tab OvrC: names, rooms, notifications, ports, outlets, and the page Overview. On made-up answers.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use area::{Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn open() -> Look { let mut l = Look::sized(IN, 1500.0, 1400.0, |r| r); l.see("Front Gate"); l.tab("ovrc"); l.see("Rack Switch"); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
/// What a person said yes to.
fn yes(l: &mut Look) -> usize { calls(l, "answer").iter().filter(|a| a["yes"] == true).count() }

#[test]
fn a_device_gets_a_name_a_note_and_a_room() {
    let mut l = open();
    l.pick("Rack Switch");
    l.press("Rename...");
    l.see("Now: Rack Switch");
    assert!(l.find("Save...")[0].off, "nothing is different yet");
    l.write("New name", "Rack Switch 24");
    l.press("Save...");
    l.see("Really device_change?");
    // A no goes back to what was typed.
    l.press("Back to the form");
    assert_eq!((l.find("New name")[0].value.as_str(), yes(&mut l)), ("Rack Switch 24", 0));
    l.press("Save...");
    l.press("Change it");
    l.see("Done: device_change.");
    assert_eq!(calls(&mut l, "device_change").last().unwrap(), &json!({ "device": id(0x103), "name": "Rack Switch 24" }));
    assert!(l.find("New name").is_empty() && yes(&mut l) == 1);
    l.press("Note...");
    l.write("Note", "Behind the door");
    l.press("Save...");
    l.press("Change it");
    l.not("What the next one should know");
    l.see("Behind the door");
    l.press("Tell me when it goes down");
    l.see("Change the notifications?");
    l.press("Change it");
    l.until("the switch is off", |l| l.t.calls("ovrc", "device_bell") == [json!({ "devices": [id(0x103)], "on": false })]);
}

/// The plain op where nothing can be cut off, and the one for a person only, with the name typed, where the house hangs on it.
#[test]
fn ports_with_what_hangs_on_them() {
    let mut l = open();
    l.pick("Rack Switch");
    for t in ["Keeps the house online", "Porch Access Point", "1000 Mbps", "6.5 W", "Nothing plugged in"] { l.see(t) }
    assert!(l.find("Restart Port 2...").is_empty(), "it gives no power");
    l.press("Restart Port 3...");
    l.press("Restart it");
    l.see("Sent. It should be back in a minute or two.");
    assert_eq!(calls(&mut l, "port_restart"), [json!({ "device": id(0x103), "port": "lan-3" })]);
    l.press("Rename Port 3...");
    l.press("Name it after what is plugged in: Porch Access Point");
    l.press("Save...");
    l.press("Rename it");
    l.see("Done: port_change.");
    assert_eq!(calls(&mut l, "port_change"), [json!({ "device": id(0x103), "port": "lan-3", "name": "Porch Access Point" })]);
    l.press("Name 1 port after what is plugged in...");
    l.press("Write them");
    l.see("Done: names_write.");
    assert_eq!(calls(&mut l, "names_write"), [json!({ "device": id(0x103), "names": [{ "at": "lan-3", "name": "Porch Access Point" }] })]);
    l.press("Names as before...");
    l.press("Put them back");
    l.see("Done: ports_back.");
    l.press("Restart Uplink...");
    l.see("Type the name to go on:");
    assert!(l.find("Do it")[0].off);
    l.write("The name", "uplink");
    l.press("Do it");
    l.see("Done: port_network.");
    assert_eq!(calls(&mut l, "port_network"), [json!({ "device": id(0x103), "port": "lan-1", "do": "restart" })]);
}

#[test]
fn an_outlet_gets_a_name_and_what_hangs_on_it_stands_there() {
    let mut l = open();
    l.pick("Rack WattBox");
    l.see("Television");
    assert!(l.find("Names and settings as before...").is_empty());
    l.press("Change Rack TV...");
    l.press("Name it after what is plugged in: Television");
    l.write("Wait before it comes on", "0");
    l.see("The wait is 1 to 600 seconds");
    l.write("Wait before it comes on", "30");
    l.press("Save...");
    l.press("Change it");
    l.see("Done: outlet_change.");
    assert_eq!(calls(&mut l, "outlet_change"), [json!({ "device": id(0x104), "outlet": 2, "name": "Television", "delay": 30 })]);
    l.press("Names and settings as before...");
    l.see("Put the outlets back?");
}

#[test]
fn its_page_a_ping_and_what_happened() {
    let mut l = open();
    l.pick("Rack Switch");
    l.press("Its web page...");
    l.press("Open it");
    l.see("Done: device_web.");
    l.press("Ping it");
    l.see("4 of 4 came back");
    assert_eq!(calls(&mut l, "reach").last().unwrap()["location"], id(0x11));
    assert!(calls(&mut l, "activities").is_empty(), "only when somebody wants to see it");
    l.press("What happened lately");
    l.see("went offline");
    // What the hub only saw can go out of the list.
    l.press("Also seen on the network (3)");
    l.pick("Office Printer");
    l.press("Take it out of the list...");
    l.press("Take it out");
    l.see("Done: device_forget.");
}

/// A device in the wrong house: another location, or back into his inventory.
#[test]
fn a_device_goes_to_another_house() {
    let mut l = Look::sized(Start { newjob: true, ..IN }, 1500.0, 1400.0, |r| r);
    l.see("Front Gate");
    l.tab("ovrc");
    l.pick("Rack Switch");
    l.press("Move to another location...");
    l.see("Rack Switch, now in Lake House, Main House.");
    l.press("Lake House, Boat House");
    l.press("Go on...");
    l.until("the question", |l| l.t.calls("ovrc", "device_move") == [json!({ "device": id(0x103), "location": id(0x12) })]);
    assert_eq!(yes(&mut l), 0);
}

#[test]
fn the_page_overview() {
    let mut l = open();
    l.page("Overview");
    for t in ["5 online", "1 offline", "198.51.100.7", "410 Mbps down, 22 Mbps up", "18 ms", "Rack Switch is plugged into Rack Router, port 2", "Rack Switch: went offline", "outlet 2 went on"] { l.see(t) }
    assert!(l.find("Test the ping...")[0].off && calls(&mut l, "clients").is_empty() && calls(&mut l, "line_test").is_empty(), "nothing is started by looking");
    l.press("Test the speed...");
    l.press("Start the test");
    l.see("412 Mbps down, 22 Mbps up.");
    l.press("Show who is on the network");
    l.see("Kitchen Phone");
    l.write("Address or name", "192.0.2.9");
    l.press("Trace the route");
    l.see("1  192.0.2.1  1 ms");
    l.press("Mail me the log...");
    l.see("Get the log of the hub?");
}

#[test]
fn notices_are_seen_and_the_company_has_its_numbers() {
    let mut l = open();
    l.see("2 customers need attention, 1 firmware update");
    l.page("Notifications");
    l.press("Mark all as seen...");
    l.press("Mark them");
    l.not("Mark all as seen...");
    l.press("Notifications off...");
    l.press("Change it");
    l.until("the house", |l| l.t.calls("ovrc", "house_bell") == [json!({ "location": id(0x11), "on": false })]);
}

/// Everything can be reached in the smallest window, too.
#[test]
fn in_the_smallest_window() {
    let mut l = Look::sized(IN, 808.0, 500.0, |r| r);
    l.see("Front Gate");
    l.tab("ovrc");
    l.page("Overview");
    l.see("5 online");
    for t in ["Show who is on the network", "Let OvrC look again..."] { l.reach(t, 0); l.press(t) }
    l.press("Cancel");
    l.reach("Mail me the log...", 0);
    l.page("Devices");
    l.pick("Rack Switch");
    for t in ["Room...", "Ping it", "Rename Uplink...", "What happened lately"] { l.reach(t, 0) }
}
