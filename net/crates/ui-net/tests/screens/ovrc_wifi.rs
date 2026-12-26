//! The page Wi-Fi of a house. On made-up answers.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::{WIFI_PASSWORD, id};
use area::{Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn open() -> Look { let mut l = Look::sized(IN, 1500.0, 2400.0, |r| r); l.see("Front Gate"); l.tab("ovrc"); l.see("Rack Switch"); l.page("Wi-Fi"); l.see("5 GHz: channel 44 (its own choice)"); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }

/// Only when somebody wants to see it, and gone again.
#[test]
fn a_password_is_read_only_when_somebody_asks() {
    let mut l = open();
    assert!(calls(&mut l, "wifi_net").is_empty() && !l.has(WIFI_PASSWORD));
    l.press("Show the password of Lake");
    l.see(WIFI_PASSWORD);
    l.press("Hide it");
    l.not(WIFI_PASSWORD);
    // Filled in, and still not readable over the shoulder.
    l.press("Change Lake...");
    l.see("It is only kept in OvrC first.");
    assert!(!l.has(WIFI_PASSWORD));
}

#[test]
fn a_change_waits_until_somebody_applies_it() {
    let mut l = open();
    l.press("Change Lake...");
    l.until("what is filled in", |l| l.find("Name").iter().any(|t| t.value == "Lake"));
    assert!(l.find("Save...")[0].off, "nothing is different yet");
    l.write("Name", "Lake 2");
    l.see("has to be joined again by hand");
    l.press("Save...");
    l.write("The name", "Lake");
    l.press("Change it");
    l.see("Not in the house yet");
    assert_eq!(calls(&mut l, "wifi_net_change"), [json!({ "location": id(0x11), "network": "net-lake", "name": "Lake 2" })]);
    l.see("the network \"Lake\" changes");
    l.press("Apply...");
    l.write("The name", "Main House");
    l.press("Apply");
    l.not("Not in the house yet");
    assert_eq!(calls(&mut l, "wifi_apply"), [json!({ "location": id(0x11) })]);
}

#[test]
fn a_new_network_for_guests_and_one_less() {
    let mut l = open();
    l.press("Add one for guests...");
    l.write("Name", "Visitors");
    l.see("The password has 8 to 63 characters");
    l.write("Password", "MADE-UP-2");
    l.press("Save...");
    l.press("Make it");
    l.see("Done: wifi_net_new.");
    assert_eq!(calls(&mut l, "wifi_net_new"), [json!({ "location": id(0x11), "name": "Visitors", "password_secret": "MADE-UP-2", "security": "WPA2-PSK", "shown": true, "apart": true, "bands": ["2.4", "5"], "points": [id(0x105)], "guest": { "gateway": "192.168.50.1", "mask": "255.255.255.0", "from": "192.168.50.10", "to": "192.168.50.200" } })]);
    // The first network of the house stays.
    assert!(l.find("Delete Lake...").is_empty());
    l.press("Delete Garage...");
    l.press("Cancel");
    l.press("Show the networks for guests");
    l.see("1 guest network.");
}

#[test]
fn a_channel_and_the_groups_of_the_owner() {
    let mut l = open();
    l.press("Change 2.4 GHz of Porch Access Point...");
    l.press("Channel");
    l.press("11");
    l.press("Save...");
    l.press("Change it");
    l.see("Done: wifi_radio.");
    assert_eq!(calls(&mut l, "wifi_radio"), [json!({ "location": id(0x11), "device": id(0x105), "band": "2.4", "channel": "11" })]);
    l.press("Find the best channels...");
    l.press("Look for them");
    l.see("Done: wifi_best.");
    assert!(calls(&mut l, "wifi_groups").is_empty());
    l.press("Show them");
    l.press("Pause Tablets...");
    l.press("Yes, do it");
    l.see("Done: wifi_group_pause.");
}

#[test]
fn a_house_without_an_access_point_of_ovrc_says_so() {
    let mut l = open();
    l.press("Lake House");
    l.press("Boat House");
    l.see("OvrC has no access point of its own in this house");
    assert!(!l.find("Look in OvrC").is_empty());
}

#[test]
fn nothing_is_cut_off_in_a_narrow_window() {
    for (w, h) in [(808.0, 3200.0), (1600.0, 2400.0)] {
        let mut l = Look::sized(IN, w, h, |r| r);
        l.see("Front Gate");
        l.tab("ovrc");
        l.see("Main House");
        if l.find("Network").is_empty() { l.press("Lake House"); l.press("Main House"); }
        l.until("the pages", |l| !l.find("Network").is_empty());
        let whole = |l: &Look, at: &str| {
            let bad: Vec<String> = l.painted().into_iter().filter(|p| p.short || p.rect.left() < p.room.left() - 1.5 || p.rect.right() > p.room.right() + 1.5).map(|p| p.text).collect();
            assert!(bad.is_empty(), "{w} wide, {at}: {bad:?}");
        };
        l.page("Wi-Fi");
        l.see("5 GHz: channel 44 (its own choice)");
        whole(&l, "Wi-Fi");
        for b in ["Change Lake...", "Add a network...", "Add one for guests...", "Change 5 GHz of Porch Access Point..."] {
            l.press(b);
            l.see("Save...");
            whole(&l, b);
            l.press("Cancel");
            l.not("Save...");
        }
    }
}
