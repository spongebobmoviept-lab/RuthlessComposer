//! The menu of the program, and what other areas ask of this one.
use crate::{Look, house};
use area::json;
use house::Start;

fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l }
/// Why a command is off now.
fn off(l: &mut Look, id: &str) -> Option<String> { l.commands().into_iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no command {id}")).off }

#[test]
fn scan_stop_and_export_from_the_menu() {
    let mut l = open();
    l.page("Speed");
    assert_eq!((off(&mut l, "net.scan"), off(&mut l, "net.stop").as_deref()), (None, Some("No scan is running")));
    l.command("net.scan");
    assert_eq!(l.last("scan_start")["ranges"], "10.77.0.0/24");
    l.see("Front Gate");
    let seq = 1 + l.numbers;
    l.tell("net.devices", json!({ "seq": seq, "changed": [], "removed": [], "status": { "running": true, "started": house::now(), "total": 254, "sources": [] } }));
    assert_eq!((off(&mut l, "net.scan").as_deref(), off(&mut l, "net.stop")), (Some("A scan is running"), None));
    l.command("net.stop");
    assert_eq!(l.times("scan_stop"), 1);
    l.command("net.export");
    assert_eq!(l.last("export")["format"], "xlsx");
    l.see("Saved as ");
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    l.see("Find everything on the network");
    assert_eq!(off(&mut l, "net.export").as_deref(), Some("There is nothing to export yet"));
}

#[test]
fn every_page_from_every_screen() {
    let mut l = open();
    let all = l.with_area(|a, _| a.anywhere());
    // What stands only on that page.
    let only = ["Range, like 192.168.1.0/24", "Project addresses", "Camera Front Gate", "Names (DNS)", "Start the test", "Example Home", "Connect", "Power outlets"];
    let (pages, tools) = all.split_at(only.len());
    for (c, only) in pages.iter().zip(only) {
        assert_eq!((c.menu, c.off.is_none()), ("Tools/Network tools", true));
        l.command(c.id);
        // The open one has the tick, and its name stands over the page.
        assert_eq!(l.commands().into_iter().filter(|x| x.checked == Some(true)).map(|x| x.id).collect::<Vec<_>>(), [c.id]);
        l.see(only);
    }
    let only = ["Address of the WattBox", "Address of the router", "Look for address servers", "Address of the switch", "Sign in to UniFi", "What this program needs", "Test the sign-in", "MAC address or name of a maker", "Address and size", "http://192.168.1.20/", "Under (1.3.6.1.2.1.1)", "Port", "Folder, or drop one here"];
    assert_eq!(tools.len(), only.len());
    for (c, only) in tools.iter().zip(only) {
        assert_eq!((c.menu, c.off.is_none()), ("", true), "a menu with all of them would be a wall");
        l.command("net.devices");
        l.see("Range, like 192.168.1.0/24");
        l.command(c.id);
        l.see(only);
    }
}
#[test]
fn the_search_for_commands_finds_them() {
    let mut l = open();
    let all = l.commands();
    // What a person types, and what the program then offers.
    for (typed, id) in [("ip scan", "net.devices"), ("network devices", "net.devices"), ("sddp", "net.control4"), ("onvif", "net.cameras"), ("cameras", "net.cameras"), ("dns", "net.ping"), ("trace", "net.ping"), ("speed", "net.speed"), ("wifi", "net.wifi"), ("wi-fi", "net.wifi"),
        ("ssh", "net.terminal"), ("telnet", "net.terminal"), ("serial", "net.terminal"), ("wattbox", "net.outlets"), ("outlet", "net.outlets"), ("dhcp", "net.leases"), ("reservation", "net.leases"), ("switch", "net.ports"), ("unifi", "net.unifi"), ("sip", "net.sip"), ("wake", "net.mac"), ("subnet", "net.subnet"), ("http", "net.web"), ("snmp", "net.snmp"), ("tftp", "net.share")] {
        let hits: Vec<&str> = all.iter().filter(|c| { let t = c.title.to_lowercase(); typed.split(' ').all(|w| t.contains(w)) }).map(|c| c.id).collect();
        assert!(hits.contains(&id), "\"{typed}\" finds {hits:?}");
    }
    let mut ids: Vec<&str> = all.iter().map(|c| c.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "every command has its own name");
}

#[test]
fn other_areas_ask_for_something() {
    let mut l = Look::new(Start::default());
    // Also before the list was read once.
    l.mail("device", json!({ "address": "10.77.0.20" }));
    l.see("Your name for it");
    l.see("BC:AD:28:10:00:20");
    l.mail("device", json!({ "address": "10.77.0.99" }));
    l.see("10.77.0.99 is not in this list. A scan looks for it");
    l.mail("camera", json!({ "address": "10.77.0.21" }));
    l.see("Sign in to the camera");
    l.mail("ping", json!({ "address": "10.77.0.10" }));
    assert_eq!(l.last("watch_start")["targets"], json!(["10.77.0.10"]));
    l.mail("route", json!({ "address": "203.0.113.9" }));
    assert_eq!(l.last("trace")["target"], "203.0.113.9");
    l.mail("terminal", json!({ "address": "10.77.0.12", "model": "AMP-8" }));
    assert_eq!(l.find("Address")[0].value, "10.77.0.12");
    assert_eq!(l.times("term_open"), 0, "a person connects");
    l.mail("open", json!("net.wifi"));
    l.until("the Wi-Fi page", |l| l.times("wifi") > 0);
    l.mail("open", json!("net.outlets"));
    l.see("Address of the WattBox");
    // Only pages: a message never starts a scan.
    l.mail("open", json!("net.scan"));
    assert_eq!(l.times("scan_start"), 0);
}
