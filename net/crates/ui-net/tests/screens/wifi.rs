//! Wi-Fi: networks, channels, one network over time.
use crate::{Look, house};
use area::{AreaError, json};
use house::Start;

fn open() -> Look { let mut l = Look::new(Start::default()); l.page("Wi-Fi"); l.see("Example Home"); l }
fn tab(l: &Look, band: &str) -> String { l.things().into_iter().find(|t| t.name.starts_with(band) && t.name.ends_with(')')).unwrap_or_else(|| panic!("{band}")).name }

#[test]
fn what_is_in_the_air() {
    let mut l = open();
    assert_eq!(l.t.calls("net", "wifi")[0]["again"], false, "first what the computer has heard already");
    l.until("then it listens itself", |l| l.last("wifi")["again"] == true);
    let n = l.rows().len();
    assert!(n > 3);
    l.see("Zigbee");
    let five = tab(&l, "5 GHz");
    l.press(&five);
    assert_ne!(l.rows().len(), n);
    l.see("Joined");
    let six = tab(&l, "6 GHz");
    l.press(&six);
    assert_eq!(l.rows(), ["Example Home"]);
    let two = tab(&l, "2.4 GHz");
    l.press(&two);
    l.write("Search name, maker, address", "Devices");
    assert_eq!(l.rows(), ["Example Devices"]);
}

#[test]
fn one_network() {
    let mut l = open();
    l.pick("Example Devices");
    for t in ["dBm", "Walk around with this computer", "Channel is busy", "Devices on it", "26:5A:4C:20:00:01", "WPA2"] { l.see(t) }
    l.press("Stop listening");
    l.see("Stopped. Heard");
    // It then asks about this one, for its line over time.
    l.press("Go on listening");
    assert_eq!(l.last("wifi")["trace"], "26:5A:4C:20:00:01");
    l.press("Close the details");
    l.not("Walk around with this computer");
}

/// The line of the last minutes is there at once, not after the next round of listening.
#[test]
fn a_picked_network_shows_its_last_minutes() {
    let mut l = open();
    let before = l.times("wifi");
    l.pick("Example Devices");
    assert_eq!(l.times("wifi"), before + 1);
    assert_eq!(l.last("wifi")["trace"], "26:5A:4C:20:00:01");
}

/// The details belong to a network in the list.
#[test]
fn another_band_closes_the_details() {
    let mut l = open();
    l.pick("Example Devices");
    l.see("Walk around with this computer");
    let five = tab(&l, "5 GHz");
    l.press(&five);
    l.not("Walk around with this computer");
}

#[test]
fn the_order_stays_when_the_details_open() {
    let mut l = open();
    let strongest = l.rows();
    l.head("Security");
    let by_security = l.rows();
    assert_ne!(by_security, strongest);
    l.pick("Example Devices");
    l.see("Close the details");
    assert_eq!(l.rows(), by_security);
    l.write("Search name, maker, address", "wpa2"); assert!(!l.rows().is_empty(), "how it is locked has no column now, but it is still searched");
}

#[test]
fn an_open_network_is_named() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "wifi", |_| { let mut v = house::ok("wifi", ""); v["networks"][0]["security"] = json!("Open"); v["networks"][0]["ssid"] = json!("Guest"); v["networks"][1]["security"] = json!("WEP"); v["networks"][1]["there"] = json!(false); v["networks"][1]["load"] = json!(null); Ok(v) }));
    l.page("Wi-Fi");
    l.pick("Guest");
    l.see("Anybody can join this network");
    l.pick("Example Devices");
    l.see("This protection is broken");
    l.see("Not heard any more");
    l.see("Not told by the access point");
}

#[test]
fn what_is_not_known_is_said() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "wifi", |_| Ok(json!({ "adapters": [], "adapter": "", "at": 0, "exact": false, "note": "This computer has no Wi-Fi radio.", "networks": [], "zigbee": [], "cleanest": [] }))));
    l.page("Wi-Fi");
    l.see("Wi-Fi is not known here");
    l.see("This computer has no Wi-Fi radio.");
    assert!(!l.has("No Wi-Fi network was heard"), "not known is not none");
    let mut l = Look::with(Start::default(), |r| r.on("net", "wifi", |_| Err(AreaError::new(502, "wifi", "The Wi-Fi service does not answer"))));
    l.page("Wi-Fi");
    l.see("Wi-Fi could not be read");
    let n = l.times("wifi");
    l.press("Try again");
    l.until("it tries again", |l| l.times("wifi") > n);
}

#[test]
fn two_radios() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "wifi", |_| { let mut v = house::ok("wifi", ""); v["adapters"] = json!(["wlan0", "wlan1"]); Ok(v) }));
    l.page("Wi-Fi");
    l.take("Wi-Fi radio of this computer", "wlan1");
    assert_eq!(l.last("wifi")["adapter"], "wlan1");
}

/// The channel of the house is marked among the others, and stays with the job.
#[test]
fn the_zigbee_channel_of_the_house() {
    let mut l = open();
    let busy = house::ok("wifi", "")["zigbee"].as_array().unwrap().iter().find(|z| z["level"] == "busy").unwrap()["channel"].to_string();
    l.press("Look it up");
    assert!(l.sent().iter().any(|m| m.contains("tools.zigbee")));
    l.take("Zigbee channel of this house", &busy);
    l.see(&format!("Zigbee {busy} busy, this house"));
    l.see(&format!("Much Wi-Fi falls into channel {busy} of this house."));
    l.page("Ping");
    l.page("Wi-Fi");
    l.see(&format!("Zigbee {busy} busy, this house"));
    l.page("Devices");
    l.press("Example House");
    l.press("Lake House");
    l.until("the other list", |l| l.rows().len() < 5);
    l.page("Wi-Fi");
    l.see("Zigbee channel of this house");
    assert!(!l.has(", this house"), "another house has another channel");
}
