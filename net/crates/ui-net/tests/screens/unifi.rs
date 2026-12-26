//! UniFi on the screens: the real engine behind them, and a made-up console (`c4-area-net/src/unifi_stand_in.rs`).
use crate::Look;
use crate::house::Start;
use area::{Value, json};
use c4_area_net::unifi_stand_in::{KEY, State};

fn sign_in(l: &mut Look) { l.write("UniFi key", KEY); l.press("Sign in"); }
fn open() -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l.command("net.unifi"); sign_in(&mut l); l.see("Hall Wi-Fi"); l }
fn console<R>(l: &Look, f: impl FnOnce(&mut State) -> R) -> R { let c = l.state.lock().unwrap().unifi.clone().unwrap(); let mut s = c.0.lock().unwrap(); f(&mut s) }
/// The changes that arrived at the console: the end of the path, and what was sent.
fn sent(l: &Look) -> Vec<(String, Value)> { console(l, |s| s.asked.iter().filter(|a| a.0 != "GET").map(|a| (a.1.split("/proxy/network/").nth(1).unwrap().to_string(), a.2.clone())).collect()) }

#[test]
fn signed_out_nothing_is_claimed() {
    let mut l = Look::new(Start::default());
    l.pick("Front Gate");
    l.see("Your name for it");
    assert!(!l.has("Plugged into") && !l.has("UniFi"));
    for (id, only) in [("net.leases", "Address of the router"), ("net.outlets", "Address of the WattBox")] { l.command(id); l.see(only); assert_eq!(l.find("UniFi").len(), 1, "only the page itself in the list of tools") }
    assert!(console(&l, |s| s.asked.is_empty()), "nobody was asked");
}

#[test]
fn sign_in_and_out() {
    let mut l = Look::new(Start::default());
    l.command("net.unifi");
    l.see("Sign in to UniFi");
    assert!(l.find("Sign in")[0].off, "not without a key");
    l.press("Make a key on the UniFi page");
    assert_eq!(l.opened, ["https://unifi.ui.com/settings/api-keys"]);
    l.write("UniFi key", "wrong-key");
    l.press("Sign in");
    l.see("UniFi did not accept this key");
    assert_eq!(l.find("UniFi key")[0].value, "", "the key does not stay in the field");
    sign_in(&mut l);
    l.see("Rack Pro 8");
    l.see("Example House");
    assert_eq!(l.last("unifi_sign_in")["remember"], true, "kept, unless somebody does not want that");
    // The device list says where a device is plugged in, by its MAC address.
    l.page("Devices");
    l.pick("Front Gate");
    l.see("Plugged into");
    l.see("Rack Pro 8, port 1");
    l.command("net.unifi");
    l.press("Sign out");
    l.see("Sign in to UniFi");
    l.page("Devices");
    l.not("Plugged into");
}

#[test]
fn a_key_with_two_houses() {
    let mut l = Look::new(Start::default());
    console(&l, |s| s.hosts.insert(0, json!({ "id": "BBBB0002:2", "reportedState": { "name": "Another House" } })));
    l.command("net.unifi");
    sign_in(&mut l);
    l.see("Choose above which one you work on");
    l.page("Devices");
    l.pick("Front Gate");
    l.see("Your name for it");
    assert!(!l.has("Plugged into"), "nobody said which house this is");
    l.command("net.unifi");
    l.take("House", "Example House");
    l.see("Rack Pro 8");
    l.page("Devices");
    l.see("Rack Pro 8, port 1");
}

#[test]
fn restart_a_port_and_a_device() {
    let mut l = open();
    l.press("Ports of Rack Pro 8");
    l.see("From UniFi");
    l.see("Port 4 only runs at 100 Mb");
    l.press("Port 1 1 Gb");
    l.see("loses its power and starts again");
    assert!(sent(&l).is_empty(), "it asks first");
    l.press("Restart");
    l.see("should be back in a minute or two");
    assert_eq!(sent(&l), [("integration/v1/sites/s1/devices/d-sw/interfaces/ports/1/actions".to_string(), json!({ "action": "POWER_CYCLE" }))]);
    // The controller hangs on it: the name has to be typed.
    l.press("Port 3 1 Gb");
    l.see("Careful");
    assert!(l.find("Restart")[0].off);
    l.write("Its name", "port 3");
    l.press("Restart");
    l.until("the second one is sent", |l| sent(l).len() == 2);
    // One without power does nothing.
    assert!(l.find("Port 7 1 Gb").is_empty());
    l.command("net.unifi");
    l.press("Restart Hall Wi-Fi");
    l.see("Phone of Sam");
    l.press("Cancel");
    assert_eq!(sent(&l).len(), 2);
}

#[test]
fn a_fixed_address_and_back() {
    let mut l = open();
    l.command("net.leases");
    l.until("UniFi can be chosen", |l| l.things().iter().any(|t| t.name == "Router"));
    l.press_nth("UniFi", 0);
    l.see("UniFi shows no router of its own");
    l.pick("Front Gate");
    l.press("Always give it 10.77.0.20");
    l.see("always gets 10.77.0.20 from now on");
    assert_eq!(sent(&l)[0], ("api/s/default/rest/user/u1".to_string(), json!({ "use_fixedip": true, "fixed_ip": "10.77.0.20", "network_id": "net1" })));
    l.undo();
    l.until("it is free again", |l| console(l, |s| s.users[0]["use_fixedip"] == false));
}

#[test]
fn outlets_to_look_at() {
    let mut l = open();
    l.press("Outlets of Rack Power");
    l.see("Address of the WattBox");
    l.press_nth("UniFi", 0);
    for t in ["This program can only look at these outlets", "Rack Power", "Modem", "9.5 W", "Fan"] { l.see(t) }
}
