//! What somebody types goes on into the same field, whatever the network does in the meantime.
//!
//! egui knows a field by its place on the page. With one line more above it, it is another field,
//! and the keyboard goes nowhere. So the parts of a page with fields need a name of their own.
use crate::{Look, house};
use area::json;
use house::Start;

/// The scan goes on: this device says more about itself, there is a new one of a new kind, and
/// something could not be looked at.
fn more(l: &mut Look, ip: &str) {
    let mut d = l.devices().into_iter().find(|d| d["ip"] == ip).unwrap_or_else(|| panic!("there is no {ip}"));
    let mut new = d.clone();
    for (k, v) in [("serial", "EXAMPLE-77"), ("firmware", "9.9.9"), ("driver", "example.c4z"), ("web", "http://10.77.0.99/")] { d[k] = json!(v) }
    (d["also"], d["problems"], d["changes"]) = (json!(["10.77.0.98"]), json!(["Two devices use this address"]), json!(["Its firmware was another one"]));
    (new["id"], new["ip"], new["kind"], new["mark"], new["name"], new["mac"]) = (json!(9999), json!("10.77.0.3"), json!("thermostat"), json!("new"), json!("Hall"), json!("02:00:00:00:99:99"));
    let source = |label: &str| json!({ "key": label, "label": label, "state": "done", "found": 1, "note": format!("{label} could not be looked at") });
    let seq = 1 + l.numbers;
    l.tell("net.devices", json!({ "seq": seq, "changed": [d, new], "removed": [], "status": { "running": true, "started": house::now(), "sources": [source("One thing"), source("Another thing")] } }));
}
/// Type into the field, let the scan go on, and type the rest.
#[track_caller]
fn stays(l: &mut Look, field: &str, ip: &str) {
    l.write(field, "one ");
    let focus = |l: &Look| l.t.h.ctx.memory(|m| m.focused());
    let was = focus(l);
    assert!(was.is_some(), "\"{field}\" does not take the keyboard");
    more(l, ip);
    assert_eq!(focus(l), was, "\"{field}\" lost the keyboard when the list changed");
    l.types("two");
    let f = l.find(field).remove(0);
    if f.role != egui::accesskit::Role::PasswordInput { assert_eq!(f.value, "one two", "{field}") }
}

#[test]
fn devices() {
    for (field, project) in [("Range, like 192.168.1.0/24", false), ("Search name, address, service", false), ("Your name for it", false), ("Note", false), ("Your name for it", true), ("Note", true)] {
        let mut l = Look::new(Start { project, ..Default::default() });
        l.see("Front Gate");
        l.pick("Front Gate");
        stays(&mut l, field, "10.77.0.20");
    }
}

#[test]
fn dialogs_over_the_list() {
    let mut l = Look::new(Start { project: true, ..Default::default() });
    l.see("Outside › Front Gate Camera");
    l.pick("Bedroom TV");
    l.press("Use it for...");
    stays(&mut l, "Search name or room", "10.77.0.34");
    l.press("Cancel");
    l.press("more");
    l.press("Compare with a list of addresses...");
    stays(&mut l, "Addresses to compare with", "10.77.0.34");
}

#[test]
fn control4_and_cameras() {
    let mut l = Look::new(Start { project: true, ..Default::default() });
    l.see("Front Gate");
    l.page("Control4");
    stays(&mut l, "Address of a controller", "10.77.0.10");
    for field in ["User name", "Password"] {
        let mut l = Look::new(Start::default());
        l.see("Front Gate");
        l.page("Cameras");
        l.press("Camera Front Gate");
        stays(&mut l, field, "10.77.0.20");
    }
}

#[test]
fn ping_and_speed() {
    let mut l = Look::new(Start::default());
    l.see("Front Gate");
    l.page("Ping");
    stays(&mut l, "Address or name", "10.77.0.20");
    l.page("Route");
    stays(&mut l, "Address or name", "10.77.0.20");
    l.page("Names (DNS)");
    stays(&mut l, "Name or address", "10.77.0.20");
    stays(&mut l, "Server (this computer's)", "10.77.0.20");
    l.page("Speed");
    l.press("Another computer");
    stays(&mut l, "Address of the other computer", "10.77.0.20");
}

#[test]
fn terminal() {
    for field in ["Address", "Port", "User name", "Password"] {
        let mut l = Look::new(Start::default());
        l.see("Front Gate");
        l.page("Terminal");
        stays(&mut l, field, "10.77.0.10");
    }
}

#[test]
fn tools() {
    let pages: &[(&str, &[&str])] = &[
        ("Power outlets", &["Address of the WattBox"]), ("Fixed addresses", &["Address of the router"]), ("Switch ports", &["Address of the switch", "Community word"]),
        ("Phone sign-in", &["Server", "User name", "Password"]), ("MAC and wake", &["MAC address or name of a maker"]), ("Subnet", &["192.168.1.20/24 or 192.168.1.20 255.255.255.0"]),
        ("Web request", &["http://192.168.1.20/"]), ("SNMP", &["Address", "Community word", "Under (1.3.6.1.2.1.1)"]), ("Listen", &["Port"]), ("Share a folder", &["Folder, or drop one here"]),
    ];
    for (page, fields) in pages {
        for field in *fields {
            let mut l = Look::new(Start::default());
            l.see("Front Gate");
            l.page("Tools");
            l.page(page);
            stays(&mut l, field, "10.77.0.2");
        }
    }
}

/// Nobody has to click into a field first where the page begins with typing.
#[test]
fn the_cursor_waits_in_the_first_field() {
    // Nothing was found yet. Otherwise the address of the WattBox, for example, is filled in.
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    for (page, field) in [("net.ping", "Address or name"), ("net.terminal", "Address"), ("net.outlets", "Address of the WattBox"), ("net.leases", "Address of the router"), ("net.ports", "Address of the switch"),
        ("net.sip", "Server"), ("net.mac", "MAC address or name of a maker"), ("net.web", "http://192.168.1.20/"), ("net.snmp", "Address")] {
        l.command(page);
        l.types("10.77.");
        assert_eq!(l.find(field)[0].value, "10.77.", "{page}");
    }
    // Also after a click, which itself takes the keyboard away from every field.
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    for (page, field) in [("Ping", "Address or name"), ("Terminal", "Address"), ("Tools", "Address of the WattBox")] {
        l.press(page);
        l.types("10.77.");
        assert_eq!(l.find(field)[0].value, "10.77.", "{page}");
    }
    l.press("Ping");
    for (tab, field) in [("Route", "Address or name"), ("Names (DNS)", "Name or address")] {
        l.press(tab);
        l.types("10.77.");
        assert_eq!(l.find(field)[0].value, "10.77.", "{tab}");
    }
}
#[test]
fn one_address_after_the_other() {
    let mut l = Look::new(Start::default());
    l.command("net.ping");
    for ip in ["10.77.0.98", "10.77.0.99"] {
        l.types(ip);
        l.key(egui::Key::Enter);
        assert_eq!(l.last("watch_start"), json!({ "targets": [ip] }));
    }
}
#[test]
fn what_is_filled_in_does_not_take_the_cursor() {
    let mut l = Look::new(Start::default());
    l.see("rack-switch");
    l.choose("rack-switch", "Terminal (SSH)");
    assert_eq!(l.find("Address")[0].value, "10.77.0.2");
    l.types("x");
    assert_eq!(l.find("Address")[0].value, "10.77.0.2");
}
