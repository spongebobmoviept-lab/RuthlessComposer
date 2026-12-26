//! The page Network in the tab OvrC, and what a device has of it: its fixed address, its own settings, the power of a port. On made-up answers.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use area::{Value, json};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn open() -> Look { let mut l = Look::sized(IN, 1500.0, 2400.0, |r| r); l.see("Front Gate"); l.tab("ovrc"); l.see("Rack Switch"); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }

#[test]
fn one_click_gives_a_device_the_same_address_for_good() {
    let mut l = open();
    l.pick("Rack Switch");
    l.press("Always give it this address...");
    // Everything is filled in: what OvrC knows about it.
    l.until("what is filled in", |l| l.find("Name").iter().any(|t| t.value == "Rack Switch") && l.find("Address").iter().any(|t| t.value == "192.0.2.3"));
    l.press("Save...");
    l.press("Yes, do it");
    l.see("Done: reserve.");
    assert_eq!(calls(&mut l, "reserve"), [json!({ "location": id(0x11), "mac": "D4:6A:91:20:00:02", "address": "192.0.2.3", "name": "Rack Switch" })]);
    assert!(l.find("Save...").is_empty(), "the window is gone");
    l.pick("Rack Router");
    l.not("Always give it this address...");
}

#[test]
fn the_fixed_addresses_of_a_house() {
    let mut l = open();
    l.page("Network");
    l.see("1 device always gets the same address.");
    l.see("Has 192.0.2.1 right now");
    l.press("Change the address of Main Controller...");
    assert!(l.find("Save...")[0].off, "nothing is different yet");
    l.write("Address", "192.0.2");
    l.see("The address has to look like 192.168.1.20");
    l.write("Address", "192.0.2.41");
    l.press("Save...");
    // A no goes back to what was typed.
    l.press("Back to the form");
    assert_eq!(l.find("Address")[0].value, "192.0.2.41");
    l.press("Save...");
    l.press("Yes, do it");
    l.see("Done: reserve.");
    l.press("Remove the address of Main Controller...");
    l.press("Yes, do it");
    l.until("it was asked", |l| calls(l, "reserve").last().is_some_and(|a| a["remove"] == true && a["mac"] == "00:0F:FF:00:00:01"));
    l.press("Fixed addresses as before...");
    l.press("Put them back");
    l.see("Done: reservations_back.");
}

#[test]
fn a_house_without_a_router_of_ovrc_says_so() {
    let mut l = open();
    l.press("Lake House");
    l.press("Boat House");
    l.see("Boat Switch");
    l.page("Network");
    l.see("OvrC has no router of its own in this house. The router of this house has its own page for fixed addresses.");
    assert!(calls(&mut l, "router").is_empty() && l.find("Add a fixed address...").is_empty());
}

/// Each change of the router: what is filled in, and its name typed.
#[test]
fn the_router_and_its_name() {
    let mut l = open();
    l.page("Network");
    l.see("192.0.2.100 to 192.0.2.199");
    let go = |l: &mut Look, name: &str, op: &str, want: Value| {
        assert!(l.find("Change it")[0].off, "{op}: the name comes first");
        l.write("The name", name);
        l.press("Change it");
        l.see(&format!("Done: {op}."));
        assert_eq!(calls(l, op).last().unwrap(), &want);
    };
    l.press("Change the addresses of House (VLAN 1)...");
    l.write("Last address", "192.0.2.180");
    l.press("Save...");
    go(&mut l, "Rack Router", "range_change", json!({ "device": id(0x102), "network": "1", "from": "192.0.2.100", "to": "192.0.2.180" }));
    l.press("Change VLAN 20...");
    l.press("Its devices reach the other networks");
    l.press("Save...");
    go(&mut l, "Rack Router", "vlan_change", json!({ "device": id(0x102), "vlan": 20, "routing": true }));
    l.see("Opened by a device itself");
    l.press("Switch off Game...");
    go(&mut l, "Rack Router", "forward_change", json!({ "device": id(0x102), "do": "off", "name": "Game", "port": 3074 }));
    // The page of the router from the internet wants its port first.
    l.press("The router's own page can be opened from the internet");
    l.see("Through OvrC you reach that page without this.");
    l.write("Port", "7000");
    l.press("Save...");
    go(&mut l, "Rack Router", "firewall_change", json!({ "device": id(0x102), "what": "remoteManagement", "on": true, "port": 7000 }));
    l.press("Change the line to the internet...");
    l.press("The provider gives the address");
    l.write("DNS server", "198.51.100.53");
    l.press("Save...");
    go(&mut l, "Main House", "internet_change", json!({ "device": id(0x102), "line": 1, "dhcp": false, "address": "198.51.100.7", "mask": "255.255.255.0", "gateway": "198.51.100.1", "dns1": "198.51.100.53" }));
    l.press("Firewall as before...");
    l.write("The name", "Rack Router");
    l.press("Put it back");
    l.see("Done: network_back.");
}

#[test]
fn the_hub_and_what_it_looks_at() {
    let mut l = open();
    l.page("Network");
    l.see("Search for devices: once a day, from Rack Router");
    l.press("Take new devices into OvrC by itself");
    l.press("Change it");
    l.see("Done: auto_claim.");
    l.press("Add a port...");
    l.write("Name", "Recorder");
    l.write("Port", "8443");
    l.press("Save...");
    l.press("Change it");
    l.see("Done: hub_watch.");
    assert_eq!((calls(&mut l, "auto_claim"), calls(&mut l, "hub_watch")), (vec![json!({ "location": id(0x11), "on": false })], vec![json!({ "location": id(0x11), "name": "Recorder", "port": 8443, "protocol": "HTTP" })]));
}

#[test]
fn the_power_of_a_port_and_the_own_address_of_a_device() {
    let mut l = open();
    l.pick("Rack Switch");
    l.see("No power");
    l.press("Power off Port 3...");
    l.press("Switch it");
    l.see("Done: port_power.");
    l.press("Power off Uplink...");
    l.write("The name", "uplink");
    l.press("Do it");
    l.see("Done: port_network.");
    assert_eq!((calls(&mut l, "port_power"), calls(&mut l, "port_network")), (vec![json!({ "device": id(0x103), "port": "lan-3", "on": false })], vec![json!({ "device": id(0x103), "port": "lan-1", "do": "off" })]));
    assert!(calls(&mut l, "device_net").is_empty(), "the device is asked only when somebody wants to see it");
    l.press("Its own network settings");
    l.see("192.0.2.3, given by the router");
    l.press("Change its own address...");
    l.see("A fixed address in the router is safer, and does the same.");
    l.press("The router gives the address");
    l.press("Save...");
    l.write("The name", "Rack Switch");
    l.press("Change it");
    l.see("Done: address_change.");
    assert_eq!(calls(&mut l, "address_change")[0]["gateway"], "192.0.2.1");
}

/// Everything on the two new pages, and every form, can be read whole in a narrow window too.
#[test]
fn nothing_is_cut_off_in_a_narrow_window() {
    for (w, h) in [(808.0, 3200.0), (1008.0, 3200.0), (1600.0, 2400.0)] {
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
        l.page("Updates");
        l.see("Make a backup first.");
        whole(&l, "Updates");
        l.page("Network");
        l.see("Search for devices: once a day, from Rack Router");
        l.see("192.0.2.100 to 192.0.2.199");
        whole(&l, "Network");
        for b in ["Add a fixed address...", "Change the addresses of House (VLAN 1)...", "Change the DNS of House (VLAN 1)...", "Change VLAN 20...", "Open a port...", "Change the line to the internet...", "Add a port...", "Add a network...", "Change the search for devices...", "Change the content filter..."] {
            l.press(b);
            l.see("Save...");
            whole(&l, b);
            l.press("Cancel");
            l.not("Save...");
        }
    }
}
