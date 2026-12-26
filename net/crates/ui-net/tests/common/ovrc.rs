//! Made-up answers of the OvrC engine, in the shapes of section 7.2 of OVRC.md. Nobody is asked:
//! the customers, the devices and the codes exist only here.
use super::now;
use area::record::Recording;
use area::{AreaError, AreaResult, Value, json};
use std::sync::{Arc, Mutex};
#[path = "takeover.rs"]
pub mod takeover;
#[path = "newjob.rs"]
pub mod newjob;
// Only the tests have the real engine beside them; c4-net draws its pictures without it.
#[cfg(test)]
#[path = "ovrc_real.rs"]
pub mod real;

pub const EMAIL: &str = "dealer@example.com";
pub const PASSWORD: &str = "made-up-word";
pub const CODE: &str = "246810";
/// The word that the engine gives with a look before a registration. It works once.
pub const YES: &str = "k3f9";
pub const DEALER: &str = "MADEUP1";
const MIN: i64 = 60_000;

struct World { note: String, bell: bool, gear_changed: bool, seen: bool, believes: bool, signed: bool, half: bool, keep: bool, dealer: bool, modem: bool, tv: bool, registered: bool, sent: bool, looked: usize, words: Vec<String>, asked: usize, questions: Vec<Value>, /** The new job and the road back. */ job: newjob::Job, /** Taking a system over. */ take: takeover::World }

pub fn id(n: u32) -> String { format!("{n:024x}") }
fn state(is: &str, says: &str) -> Value { json!({ "is": is, "says": says, "from": "OvrC", "at": now() - 4000 }) }
#[allow(clippy::too_many_arguments)]
fn row(n: u32, name: &str, kind: (&str, &str), brand: &str, model: &str, room: &str, state: &str, says: &str) -> Value {
    let seen = match state { "offline" => now() - 26 * 60 * MIN, "unknown" => 0, _ => now() - MIN };
    json!({ "id": id(n), "name": name, "kind": kind.0, "kind_name": kind.1, "brand": brand, "model": model, "room": room, "address": format!("192.0.2.{}", n % 256),
        // The switch and the WattBox are those of the made-up network, too. OvrC writes one of them its own way.
        "mac": match n { 0x103 => "D4:6A:91:20:00:02".into(), 0x104 => "d46a91200060".into(), _ => format!("00:0F:FF:00:00:{:02X}", n % 256) },
        "firmware": if kind.0.is_empty() { Value::Null } else { json!("2.4.1") }, "update": n % 256 == 2, "state": state, "state_says": says, "last_seen": if seen > 0 { json!(seen) } else { Value::Null }, "mine": !kind.0.is_empty() })
}
/// The devices of a location: OvrC's own, and what the hub only saw.
fn devices(location: &str) -> (Vec<Value>, Vec<Value>) {
    const C4: (&str, &str) = ("CONTROL4", "Control4");
    const SWITCH: (&str, &str) = ("SWITCH", "Switch");
    const WAP: (&str, &str) = ("WAP", "Access point");
    if location == id(0x11) { return (vec![
        row(0x101, "Main Controller", C4, "Control4", "EA-1", "Rack", "online", "Connected"),
        row(0x102, "Rack Router", ("ROUTER_HUB", "Router"), "Araknis", "AN-310", "Rack", "online", "Connected"),
        row(0x103, "Rack Switch", SWITCH, "Araknis", "AN-210", "Rack", "online", "Connected"),
        row(0x104, "Rack WattBox", ("WATTBOX", "WattBox"), "WattBox", "WB-800", "Rack", "online", "Connected"),
        row(0x105, "Porch Access Point", WAP, "Araknis", "AN-510", "Porch", "limited", "The hub in the house does not see it, but OvrC does."),
        row(0x106, "Dock Camera", ("CAMERA", "Camera"), "Luma", "310", "Outside", "limited", "The hub sees it, but it has no line to OvrC."),
        row(0x107, "Gym Amplifier", ("AMPLIFIER", "Amplifier"), "Episode", "EA-70", "Gym", "offline", "Not connected"),
    ], vec![row(0x108, "Office Printer", ("", "Other"), "Example", "", "", "online", ""), row(0x109, "Tablet", ("", "Other"), "", "", "", "online", ""), row(0x10a, "Kitchen Speaker", ("", "Other"), "Example", "S-1", "", "online", "")]) }
    if location == id(0x12) { return (vec![row(0x121, "Boat Controller", C4, "Control4", "EA-1", "Boat House", "online", "Connected"), row(0x122, "Boat Switch", SWITCH, "Araknis", "AN-110", "Boat House", "online", "Connected")], vec![]) }
    if location == id(0x21) { return (vec![row(0x201, "Maple Controller", C4, "Control4", "CORE 3", "Office", "online", "Connected"), row(0x202, "Den Controller", C4, "Control4", "EA-1", "Den", "online", "Connected"), row(0x203, "Hall Access Point", WAP, "Araknis", "AN-510", "Hall", "online", "Connected")], vec![]) }
    (vec![], vec![])
}
fn controllers(location: &str, w: &World) -> Vec<Value> {
    let one = |n: u32, name: &str, model: &str, version: &str, role: &str, director: Value, project: Value, registered: Value| json!({ "id": id(n), "name": name, "model": model, "address": format!("192.0.2.{}", n % 256), "version": version, "role": role, "online": state("yes", "Connected"), "director": director, "project": project, "registered": registered, "believes": if n == 0x101 && w.believes { state("yes", "Yes") } else { registered.clone() }, "disagree": if n == 0x101 && w.believes && !w.registered { json!("The controller believes it is registered, but its Control4 account has no controller. Remote access does not work like this.") } else { Value::Null }, "this_one": n == 0x101 });
    let (up, yes, no) = (state("yes", "Running"), state("yes", "Yes"), state("no", "No"));
    if location == id(0x11) { return vec![one(0x101, "Main Controller", "EA-1", "3.4.3", "primary", up, yes.clone(), if w.registered { yes } else { no })] }
    if location == id(0x12) { return vec![one(0x121, "Boat Controller", "EA-1", "3.4.2", "primary", state("no", "Disabled"), state("unknown", "Director is off, so nobody can tell"), no)] }
    if location == id(0x21) { return vec![one(0x201, "Maple Controller", "CORE 3", "3.4.3", "primary", up.clone(), yes.clone(), yes.clone()), one(0x202, "Den Controller", "EA-1", "3.4.3", "secondary", up, yes, no)] }
    vec![]
}
fn customers() -> Value {
    let place = |n: u32, name: &str, address: &str, offline: Value| json!({ "id": id(n), "name": name, "address": address, "offline": offline });
    let one = |n: u32, name: &str, locations: Vec<Value>| json!({ "id": id(n), "name": name, "online": 9, "offline": locations.iter().filter_map(|l| l["offline"].as_i64()).sum::<i64>(), "locations": locations });
    json!({ "at": now() - 2 * MIN, "customers": [
        one(2, "Maple Lane", vec![place(0x21, "Maple Lane", "3 Maple Lane, Exampleton", json!(0))]),
        one(1, "Lake House", vec![place(0x11, "Main House", "12 Shore Road, Exampleton", json!(1)), place(0x12, "Boat House", "14 Shore Road, Exampleton", json!(0))]),
        one(3, "Birch Corner", vec![place(0x31, "Birch Corner", "8 Birch Street, Exampleton", Value::Null)]),
        one(4, "Harbor Loft", vec![place(0x41, "Harbor Loft", "1 Quay, Sampleville", json!(4))]),
    ] })
}
fn t<'a>(a: &'a Value, k: &str) -> &'a str { a[k].as_str().unwrap_or("") }
fn no(status: u16, code: &str, text: &str) -> AreaResult { Err(AreaError::new(status, code, text)) }
/// A question of the engine. `typed`: the name that has to be typed.
pub fn question(ask: &str, op: &str, a: &Value, name: &str, says: &str, typed: bool) -> Value {
    json!({ "ask": ask, "op": op, "device": a["device"], "outlet": a["outlet"], "do": a["do"], "name": name, "says": says, "warnings": [], "type": if typed { json!(name) } else { Value::Null } })
}
/// The same for the job of `takeover.rs`, with its warnings.
fn asked_as(ask: &str, op: &str, name: &str, says: &str, warnings: Vec<&str>, typed: Option<String>) -> Value {
    json!({ "ask": ask, "op": op, "device": Value::Null, "outlet": Value::Null, "do": Value::Null, "name": name, "says": says, "warnings": warnings, "type": typed })
}
/// It stays open until a person answers.
fn asked(w: &mut World, q: impl FnOnce(&str) -> Value) -> AreaResult {
    w.asked += 1;
    let q = q(&format!("q{}", w.asked));
    w.questions.push(q.clone());
    Err(AreaError::new(409, "needs_yes", "Nothing was sent. A person has to say yes to this first.").with_detail(q))
}
/// Two of the customer, one of them with a controller, and one of somebody else.
pub const WIFI_PASSWORD: &str = "MADE-UP-WIFI";
pub fn account(n: u32) -> String { format!("90000000000{n:05}") }
fn accounts() -> Value {
    let one = |n: u32, name: &str, taken: bool, of_house: bool| json!({ "id": account(n), "name": name, "common_name": if taken { json!("control4_core3_000FFF000001") } else { Value::Null }, "taken": taken, "of_house": of_house });
    json!([one(1, "Lake House", false, true), one(2, "Lake House", true, false), one(3, "Lake House Holding", false, false), one(4, "Maple Lane", true, false)])
}
pub fn status_of(signed: bool, more: Value) -> Value {
    let mut s = json!({ "signed_in": signed, "user": if signed { json!(EMAIL) } else { Value::Null }, "since": if signed { json!(now() - 3 * MIN) } else { Value::Null }, "step": Value::Null, "why": Value::Null, "keep": true, "kept_in": if signed { json!("keyring") } else { Value::Null }, "store": true, "dealer_code": false, "unfinished": Value::Null, "password_way": true, "second_step": false });
    for (k, v) in more.as_object().unwrap() { s[k.as_str()] = v.clone() }
    s
}
fn status(w: &World) -> Value { status_of(w.signed, json!({ "step": if w.half { json!("code") } else { Value::Null }, "second_step": w.half, "questions": w.questions, "keep": w.keep, "dealer_code": w.dealer })) }
/// "OvrC wants something from the person", as every op says it.
#[allow(dead_code)]
pub fn wants(step: &str, why: &str) -> AreaError { AreaError::new(401, "not_signed_in", why).with_detail(json!({ "step": step })) }

/// The ops of the new job and the road back, with what `newjob.rs` makes of them.
fn new_job(on: impl Fn(Recording, &'static str, fn(&Value, &mut World) -> AreaResult) -> Recording, rec: Recording, w: Arc<Mutex<World>>) -> Recording {
    let rec = on(rec, "hub_find", |a, w| w.job.hub_find(a));
    let rec = on(rec, "hub_button", |_, _| Ok(json!({ "ready": true, "status": "FOUND", "says": "" })));
    let rec = on(rec, "handoff_state", |a, w| Ok(w.job.handoff(a)));
    let rec = on(rec, "location_details", |a, w| Ok(w.job.details(a)));
    let rec = on(rec, "customer_details", |a, w| Ok(w.job.person(a)));
    let rec = on(rec, "map_find", |a, _| Ok(if a["pasted"].is_null() { json!({ "link": "https://maps.example/hill", "lat": null, "lng": null, "says": "" }) } else if t(a, "pasted").contains("@41.9,-87.7") { json!({ "link": null, "lat": 41.9, "lng": -87.7, "says": "" }) } else { json!({ "link": null, "lat": null, "lng": null, "says": "There is no place in this link." }) }));
    let rec = on(rec, "director_state", |_, w| Ok(w.job.director()));
    // The rule itself is in the engine. Here one state is known.
    let rec = on(rec, "place_find", |a, _| Ok(json!({ "timezone": if t(a, "state") == "IL" { json!("America/Chicago") } else { Value::Null }, "sure": t(a, "state") == "IL", "from": "state", "says": "", "exact": false })));
    ["customer_new", "location_new", "location_change", "hub_claim", "director_on", "register_new", "handoff_send", "handoff_cancel", "unregister", "account_move", "device_move", "customer_change", "customer_delete", "location_delete"].into_iter().fold(rec, |rec, op| {
        let w = w.clone();
        rec.on("ovrc", op, move |a| {
            let w = &mut w.lock().unwrap();
            if !w.signed { return no(401, "not_signed_in", "OvrC wants you to sign in again.") }
            let all = [0x11, 0x12, 0x21, newjob::PLACE].map(|l| w.job.controllers(&id(l), controllers(&id(l), w))).concat();
            let name = all.iter().find(|c| c["id"] == a["device"]).map_or(String::new(), |c| t(c, "name").into());
            let q = w.job.asks(op, &format!("q{}", w.asked + 1), a, &name)?;
            asked(w, |_| q)
        })
    })
}
/// `believes`: also an AI has asked for a restart. `signed`: somebody signed in before. `project`: the project that is open is that of Lake House.
pub fn answers(rec: Recording, signed: bool, project: bool, believes: bool, takeover: bool, newjob: bool) -> Recording {
    let w = Arc::new(Mutex::new(World { note: String::new(), bell: true, gear_changed: false, seen: false, believes, signed, half: false, keep: true, dealer: false, modem: true, tv: false, registered: false, sent: false, looked: 0, words: vec![], job: Default::default(), asked: 0, questions: if believes { vec![question("ai1", "restart", &json!({ "device": id(0x103) }), "Rack Switch", "Restart the switch \"Rack Switch\" at Lake House, Main House? It is off for some minutes, and everything that is plugged into it too.", false)] } else { vec![] }, take: takeover::World::new(takeover) }));
    let free = |rec: Recording, op: &'static str, f: fn(&Value, &mut World) -> AreaResult| { let w = w.clone(); rec.on("ovrc", op, move |a| f(a, &mut w.lock().unwrap())) };
    let on = |rec: Recording, op: &'static str, f: fn(&Value, &mut World) -> AreaResult| { let w = w.clone(); rec.on("ovrc", op, move |a| { let mut w = w.lock().unwrap(); if w.signed { f(a, &mut w) } else { no(401, "not_signed_in", "OvrC wants you to sign in again.") } }) };
    let rec = free(rec, "status", |_, w| Ok(status(w)));
    let rec = free(rec, "sign_in", |a, w| {
        if (t(a, "email"), t(a, "password")) != (EMAIL, PASSWORD) { return Err(AreaError::new(401, "sign_in_refused", "OvrC did not accept this email and password.").with_detail(json!({ "ovrc_says": "Wrong email or password." }))) }
        (w.signed, w.half, w.keep) = (false, true, a["keep"] != false);
        let mut s = status(w);
        (s["user"], s["how"]) = (json!(EMAIL), json!("OvrC sent a code to the phone that ends in 12."));
        Ok(s)
    });
    let rec = free(rec, "sign_in_code", |a, w| {
        if a["again"] == true { return Ok(status(w)) }
        if t(a, "code_secret") != CODE { return no(401, "sign_in_refused", "This is not the right code. Look at the newest message.") }
        (w.signed, w.half) = (true, false);
        Ok(status(w))
    });
    let rec = free(rec, "sign_out", |_, w| { (w.signed, w.half) = (false, false); Ok(json!({ "signed_in": false })) });
    let rec = on(rec, "customers", |_, w| { let mut all = customers(); w.take.customers(&mut all); Ok(w.job.customers(all)) });
    let rec = on(rec, "devices", |a, w| { let (devices, found) = devices(t(a, "location")); let devices = w.take.devices(t(a, "location"), devices); Ok(json!({ "at": now(), "location": { "id": a["location"] }, "hub": state("yes", "Connected"), "devices": devices, "found": found })) });
    let rec = on(rec, "device", |a, w| {
        let all = [0x11, 0x12, 0x21].map(|l| devices(&id(l)));
        let Some(d) = all.iter().flat_map(|(a, b)| a.iter().chain(b)).find(|d| d["id"] == a["id"]).cloned() else { return no(404, "not_found", "OvrC does not have this device any more.") };
        let why = match (t(&d, "state"), d["mine"] == true) { ("offline", _) => "It does not answer, so OvrC cannot restart it. Try its outlet.", (_, false) => "OvrC only sees this device and cannot restart it.", _ if t(&d, "name") == "Dock Camera" => "It has no line to OvrC, so it cannot be restarted from here.", _ => "" };
        Ok(json!({ "device": d, "serial": "SAMPLE-0001", "first_seen": now() - 400 * 24 * 60 * MIN, "macs": [], "hub": { "id": id(0x101), "name": "Main Controller" }, "location": id(0x11), "note": w.note, "bell": w.bell, "room_id": "room-1", "rooms": [{ "id": "room-1", "name": "Rack" }, { "id": "room-2", "name": "Hall" }], "web": if d["kind"] == "SWITCH" { json!([{ "port": 80, "protocol": "HTTP" }]) } else { json!([]) }, "unit": false, "can": { "restart": why.is_empty(), "outlets": false, "register": false }, "why_not": { "restart": if why.is_empty() { Value::Null } else { json!(why) } }, "controller": Value::Null }))
    });
    let rec = on(rec, "notifications", |a, _| {
        if t(a, "location") != id(0x11) { return Ok(json!({ "at": now(), "days": 14, "items": [] })) }
        let one = |n: u32, name: &str, down: i64, up: Value, times: i64| json!({ "device": id(n), "device_name": name, "location": id(0x11), "location_name": "Main House", "customer_name": "Lake House", "down_at": now() - down, "up_at": up, "times": times, "message": "Device is offline" });
        Ok(json!({ "at": now(), "days": 14, "items": [one(0x103, "Rack Switch", 50 * MIN, json!(now() - 45 * MIN), 2), one(0x107, "Gym Amplifier", 26 * 60 * MIN, Value::Null, 1), one(0x105, "Porch Access Point", 20 * MIN, json!(now() - 12 * MIN), 5)] }))
    });
    let rec = on(rec, "outlets", |_, w| {
        let one = |n: u32, name: &str, on: bool, watts: f64| json!({ "outlet": n, "name": name, "on": on, "can_switch": true, "why_not": Value::Null, "can_restart": on, "why_not_restart": if on { Value::Null } else { json!("It is off.") }, "tripped": false, "watts": watts, "amps": watts / 120.0, "network": n == 1, "plugged": if n == 2 { json!([{ "id": id(0x1ff), "name": "Television" }]) } else { json!([]) }, "mode": "NORMAL", "modes": ["NORMAL", "RESET_ONLY", "DISABLED"], "delay": n * 2 });
        let mut all = vec![one(1, "Modem", w.modem, 9.0), one(2, "Rack TV", w.tv, if w.tv { 84.0 } else { 0.0 }), one(3, "", true, 12.0), one(4, "Rack Switch", true, 31.0), one(5, "Subwoofer", true, 0.0)];
        for k in ["why_not", "why_not_restart"] { all[2][k] = json!("This outlet has no name, so nobody can tell what hangs on it. Name it first.") }
        (all[2]["name"], all[2]["can_switch"], all[2]["can_restart"]) = (Value::Null, json!(false), json!(false));
        (all[3]["network"], all[3]["can_switch"], all[3]["why_not"]) = (json!(true), json!(false), json!("This outlet can only be restarted."));
        (all[4]["tripped"], all[4]["can_restart"], all[4]["why_not_restart"]) = (json!(true), json!(false), json!("It has tripped. Look at what hangs on it before it gets power again."));
        Ok(json!({ "at": now(), "known": true, "says": Value::Null, "can_go_back": w.gear_changed, "outlets": all }))
    });
    // The gear itself: what is read, and the questions, each with the words of its op. What was asked is kept in `gear`.
    let rec = on(rec, "ports", |_, w| {
        let one = |n: u32, name: &str, on: Value, network: bool, by_name: bool| json!({ "port": format!("lan-{n}"), "number": n, "wan": false, "name": if name.is_empty() { Value::Null } else { json!(name) }, "label": if name.is_empty() { format!("Port {n}") } else { name.into() }, "speed": if n == 4 { Value::Null } else { json!("1000") }, "up": n != 4, "watts": if n == 3 { 6.5 } else { 0.0 }, "on": on, "network": network, "why_network": if network { json!("it is this device's own line to the network") } else { Value::Null }, "can_restart": n != 2, "restart_by_name": by_name, "why_not_restart": Value::Null, "can_power": n != 2, "powered": if n == 2 { Value::Null } else { json!(n != 4) } });
        Ok(json!({ "at": now(), "device": { "id": id(0x103), "name": "Rack Switch" }, "known": true, "can_go_back": w.gear_changed, "says": "4 ports", "ports": [one(1, "Uplink", json!([]), true, true), one(2, "", json!([]), false, true), one(3, "", json!([{ "id": id(0x105), "name": "Porch Access Point" }]), false, false), one(4, "", json!([]), false, true)] }))
    });
    // Updates, and the network of the house.
    let rec = on(rec, "updates", |a, _| {
        let one = |n: u32, name: &str, kind: &str, now: &str, os: bool, last: bool, answers: bool| json!({ "device": id(n), "name": name, "kind_name": kind, "now": now, "os": os, "last": last, "state": "ready", "answers": answers, "why_not": if answers { Value::Null } else { json!("OvrC gets no answer from it.") } });
        let all = if t(a, "location") == id(0x11) { vec![one(0x107, "Gym Amplifier", "Amplifier", "2.4.1", false, false, false), one(0x103, "Rack Switch", "Switch", "2.4.1", false, true, true), one(0x101, "Main Controller", "Control4", "3.4.3", true, false, true)] } else { vec![] };
        Ok(json!({ "at": now(), "says": if all.is_empty() { "Everything here has the newest version OvrC knows." } else { "One after the other, from the top down." }, "updates": all }))
    });
    let rec = on(rec, "update", |_, _| Ok(json!({ "now": "2.4.1", "new": "2.5.0", "notes": "Fixes the made-up fault.", "notes_link": Value::Null, "can": true, "why_not": Value::Null })));
    let rec = on(rec, "os_state", |_, _| Ok(json!({ "at": now(), "now": "3.4.3", "new": "4.0.0", "notes": Value::Null, "notes_link": "https://made-up.example.invalid/notes", "only_others": false, "others": [{ "name": "Kitchen Screen", "room": "Kitchen" }], "in_the_way": [], "warning": Value::Null, "can": false, "why": "needs_backup", "why_not": "Make a backup first.", "run": Value::Null })));
    let rec = on(rec, "reservations", |a, _| {
        if t(a, "location") != id(0x11) { return Ok(json!({ "router": Value::Null, "known": false, "reservations": [], "networks": [], "can_go_back": false, "says": "OvrC has no router of its own in this house. The router of this house has its own page for fixed addresses." })) }
        Ok(json!({ "at": now(), "router": { "id": id(0x102), "name": "Rack Router" }, "known": true, "can_go_back": true, "says": "1 device always gets the same address.", "networks": [], "reservations": [{ "name": "Main Controller", "address": "192.0.2.40", "mac": "00:0F:FF:00:00:01", "on": true, "device": id(0x101), "device_name": "Main Controller", "has_now": "192.0.2.1" }] }))
    });
    let rec = on(rec, "router", |_, _| Ok(json!({ "at": now(), "device": { "id": id(0x102), "name": "Rack Router" },
        "networks": [{ "network": "1", "name": "House (VLAN 1)", "router": "192.0.2.1", "mask": "255.255.255.0", "hands_out": true, "from": "192.0.2.100", "to": "192.0.2.199", "own_dns": true, "dns": [] }],
        "vlans": [{ "vlan": 20, "name": "Guests", "routing": false, "manage": false }], "firewall": [{ "what": "enableFirewall", "name": "The firewall itself", "on": true }, { "what": "remoteManagement", "name": "The router's own page can be opened from the internet", "on": false }], "open_to_one": Value::Null,
        "forwards": [{ "name": "Game", "on": true, "address": "192.0.2.60", "port": 3074, "port_to": Value::Null, "inside": 3074, "protocol": "both", "by_itself": true }], "protocols": ["tcp", "both"],
        "internet": [{ "how": "DHCP", "address": "198.51.100.7", "mask": "255.255.255.0", "gateway": "198.51.100.1", "dns": [], "can_change": true }], "auto_restart": { "on": false, "time": "03:00", "days": ["Sun"] }, "can_go_back": ["firewall"] })));
    let rec = on(rec, "hub_care", |_, _| Ok(json!({ "at": now(), "hub": { "id": id(0x102), "name": "Rack Router", "online": true }, "load": 12.5, "memory": 25.0, "searched": now() - 5 * MIN, "tested": now() - 60 * MIN, "ports": [{ "name": "Web", "port": 80, "protocol": "HTTP" }], "vlans": [], "filter": { "on": false, "level": "BASIC" },
        "clocks": [{ "what": "search", "name": "the search for devices", "every": 86400, "every_says": "once a day", "by": id(0x102), "can_by": true, "by_name": "Rack Router", "may": [3600, 28800, 86400], "hosts": Value::Null }], "auto_claim": true, "can_go_back": [] })));
    let rec = on(rec, "device_net", |_, _| Ok(json!({ "at": now(), "known": true, "networks": [{ "dhcp": true, "address": "192.0.2.3", "mask": "255.255.255.0", "gateway": "192.0.2.1", "dns": ["192.0.2.1", ""], "mac": "D4:6A:91:20:00:02" }], "clock": { "zone": "America/Chicago", "notes": Value::Null, "time": "2026-01-02T03:04:05" }, "can_go_back": false, "says": "" })));
    // What a WattBox does by itself, every outlet of a house, and its Wi-Fi.
    let rec = on(rec, "watt_care", |a, w| {
        let one = |n: u32, name: &str, network: bool, when: &str, hosts: Value, rule: Value| json!({ "outlet": n, "name": if name.is_empty() { Value::Null } else { json!(name) }, "network": network, "plugged": [], "when": when, "hosts": hosts, "battery": "never", "rule": rule });
        Ok(json!({ "at": now(), "device": { "id": a["device"], "name": "Rack WattBox" }, "known": true, "missing": ["its alarms"], "says": "", "outlets": [one(1, "Modem", true, "any", json!(["Internet"]), json!("When \"Internet\" does not answer.")), one(2, "Rack TV", false, "never", json!([]), Value::Null)],
            "self_restart": false, "hosts": [{ "name": "Internet", "host": "example.com", "protocol": "TCP", "outlets": [1] }], "hosts_most": 5, "times": { "wait": 10, "misses": 3, "every": 5, "tries": 2, "says": "It pings every 5 minutes, waits 10 seconds, and restarts after 3 misses, at most 2 times." },
            "timers": [{ "timer": 1, "name": "Night", "do": "off", "outlets": [2], "time": "23:30", "days": [1, 7], "date": Value::Null, "on": true, "says": "every Sunday and Saturday at 23:30 it switches off outlet 2, \"Rack TV\"", "network": false }], "timers_most": 16, "today": "2026-01-02",
            "battery": { "test": true, "alarm": { "on": true, "muted": false } }, "has_battery": true, "voltage": "normal", "telnet": true, "sensors": { "units": "F", "list": [{ "sensor": 1, "name": "Rack top", "celsius": 24.5 }, { "sensor": 2, "name": Value::Null, "celsius": Value::Null }] }, "alarms": Value::Null,
            "buttons": [{ "button": "button1", "name": "Movie", "does": "Switch on: outlet 2, \"Rack TV\"", "set": true, "network": false }, { "button": "button2", "name": Value::Null, "does": "nothing", "set": false, "network": false }], "can_go_back": if w.gear_changed { json!(["timers"]) } else { json!([]) } }))
    });
    let rec = on(rec, "hosts_try", |_, _| Ok(json!({ "at": now(), "hosts": [{ "name": "Internet", "host": "example.com", "answers": true, "ms": 12.0 }], "says": "All of them answer." })));
    let rec = on(rec, "sockets", |a, _| {
        if t(a, "location") != id(0x11) { return Ok(json!({ "at": now(), "sockets": [], "silent": [], "says": "OvrC knows nothing here that gives power." })) }
        let one = |d: u32, box_: &str, kind: &str, at: Value, name: &str, named: bool, watts: f64, on: Value, network: bool| json!({ "device": id(d), "device_name": box_, "kind": kind, "at": at, "name": name, "named": named, "on": true, "watts": watts, "plugged": on, "network": network, "why_network": if network { json!("its name says so") } else { Value::Null }, "can_switch": true, "why_not": Value::Null, "can_restart": true, "why_not_restart": Value::Null, "by_name": network });
        Ok(json!({ "at": now(), "says": "3 outlets and 2 powered ports.", "silent": [{ "device": id(0x1f0), "name": "Attic WattBox", "says": "It does not answer." }], "sockets": [one(0x104, "Rack WattBox", "outlet", json!(1), "Modem", true, 9.0, json!([]), true), one(0x104, "Rack WattBox", "outlet", json!(2), "Rack TV", true, 84.0, json!([]), false), one(0x104, "Rack WattBox", "outlet", json!(5), "Subwoofer", true, 0.0, json!([]), false),
            one(0x103, "Rack Switch", "port", json!("lan-3"), "Port 3", false, 6.5, json!([{ "id": id(0x105), "name": "Porch Access Point" }]), false), one(0x103, "Rack Switch", "port", json!("lan-7"), "Port 7", false, 0.0, json!([]), false)] }))
    });
    let rec = on(rec, "wifi", |a, w| {
        if t(a, "location") != id(0x11) { return Ok(json!({ "at": now(), "points": [], "networks": [], "waiting": [], "says": "OvrC has no access point of its own in this house, so it knows nothing about the Wi-Fi here." })) }
        let c = |v: &str, l: &str| json!({ "value": v, "label": l, "password": v != "OPEN" });
        let net = |n: &str, name: &str, primary: bool| json!({ "network": n, "name": name, "family": "Araknis", "on": true, "security": "WPA2-PSK", "bands": ["2.4", "5"], "points": 1, "clients": 4, "vlan": Value::Null, "guest": false, "primary": primary, "shared": primary, "state": "on", "waits": false, "goes": false, "failed": false, "can_change": true, "why_not": Value::Null, "can_delete": !primary });
        let radio = |band: &str, ch: &str, now: &str| json!({ "band": band, "channel": ch, "auto": ch == "0", "now": now, "width": "20", "width_name": "20 MHz", "power": "17", "power_name": "Medium", "widths": [{ "value": "20", "label": "20 MHz", "channels": [c("0", "Auto"), c("1", "1"), c("6", "6"), c("11", "11")] }, { "value": "40", "label": "40 MHz", "channels": [c("3", "3")] }], "powers": [c("23", "High"), c("17", "Medium")], "power_from": Value::Null, "power_to": Value::Null, "can_change": true });
        Ok(json!({ "at": now(), "points": [{ "device": id(0x105), "name": "Porch Access Point", "family": "Araknis", "online": true, "failed": false, "waits": false, "bridge": false, "radios": [radio("2.4", "6", "6"), radio("5", "0", "44")], "securities": [c("OPEN", "Open"), c("WPA2-PSK", "WPA2")], "guest_securities": [c("OPEN", "Open"), c("WPA2-PSK", "WPA2")], "six": false, "can_change": true, "why_not": Value::Null, "can_go_back": false }],
            "networks": [net("net-lake", "Lake", true), net("net-garage", "Garage", false)], "waiting": if w.gear_changed { json!(["the network \"Lake\" changes"]) } else { json!([]) }, "waits": w.gear_changed, "applying": false, "picking": false, "can_go_back": w.gear_changed, "why_not": Value::Null, "says": "2 networks, 1 access point." }))
    });
    let rec = on(rec, "wifi_net", |a, _| {
        if a["network"].is_null() { return Ok(json!({ "at": now(), "guests": [{ "network": "net-guests", "name": "Visitors", "security": "OPEN", "bands": ["2.4"], "guest": true, "state": "on", "can_change": true, "can_delete": true }], "kept": Value::Null, "says": "1 guest network." })) }
        Ok(json!({ "at": now(), "network": a["network"], "name": "Lake", "password_secret": WIFI_PASSWORD, "security": "WPA2-PSK", "on": true, "shown": true, "apart": false, "vlan": 0, "bands": ["2.4", "5"], "on_points": [{ "device": id(0x105), "name": "Porch Access Point" }], "guest": false }))
    });
    let rec = on(rec, "wifi_groups", |_, _| Ok(json!({ "at": now(), "groups": [{ "group": "group-1", "name": "Tablets", "paused": false, "devices": 2 }], "says": "1 group." })));
    let rec = on(rec, "activities", |a, _| Ok(json!({ "at": now(), "says": "Newest first.", "items": [{ "at": now() - 5 * MIN, "says": if a["of"] == "power" { "outlet 2 went on" } else { "went offline" }, "device": id(0x103), "name": if a["device"].is_null() { json!("Rack Switch") } else { Value::Null }, "by_person": a["of"] == "power" }] })));
    let rec = on(rec, "overview", |_, _| Ok(json!({ "at": now(), "online": 5, "limited": 2, "offline": 1, "devices": 8, "updates": 1, "public_address": "198.51.100.7", "speed": { "down": 410.0, "up": 22.0, "at": now() - 60 * MIN }, "ping_house": Value::Null, "ping_internet": { "ms": 18.0, "host": "example.com", "at": now() - 60 * MIN }, "can_speed": true, "can_ping": false })));
    let rec = on(rec, "clients", |_, _| Ok(json!({ "at": now(), "known": true, "says": "1 on the network", "clients": [{ "name": "Kitchen Phone", "maker": "Example", "mac": "00:0F:FF:00:00:0A", "address": Value::Null, "wifi": true, "through": "Porch Access Point", "network": "Lake", "band": "5GHZ", "signal": -55 }] })));
    let rec = on(rec, "links", |_, _| Ok(json!({ "known": true, "says": Value::Null, "links": [{ "device": id(0x103), "name": "Rack Switch", "says": "Rack Switch is plugged into Rack Router, port 2" }] })));
    let rec = on(rec, "totals", |_, w| Ok(json!({ "customers": 4, "attention": 2, "updates": 1, "unseen": if w.seen { 0 } else { 3 } })));
    let rec = on(rec, "reach", |a, _| Ok(if a["trace"] == true { json!({ "host": a["host"], "says": "The way:", "lines": ["1  192.0.2.1  1 ms"] }) } else { json!({ "host": a["host"], "there": true, "ms": 1.0, "says": format!("{} answers Rack Router: 4 of 4 came back, 1 ms.", t(a, "host")) }) }));
    let rec = ["device_change", "device_room", "device_bell", "house_bell", "device_web", "outlet_change", "outlets_back", "names_write", "names_network", "ports_back", "location_scan", "port_change", "port_restart", "port_network", "line_test", "device_forget", "hub_log", "map_look", "notices_seen",
        "port_power", "update_start", "update_stop", "os_update", "os_stop", "reserve", "reservations_back", "range_change", "vlan_change", "firewall_change", "forward_change", "internet_change", "auto_restart", "network_back", "address_change", "hub_watch", "auto_claim", "filter_change", "hub_clock",
        "outlets_restart", "self_restart", "self_restart_host", "self_restart_rule", "self_restart_times", "timer_set", "battery_change", "battery_alarm", "voltage_range", "local_control", "sensor_change", "button_name", "button_empty", "button_press", "power_back",
        "wifi_radio", "wifi_radio_back", "wifi_net_change", "wifi_net_new", "wifi_net_delete", "wifi_net_back", "wifi_apply", "wifi_best", "wifi_share", "wifi_group_pause"].into_iter().fold(rec, |rec, op| {
        let w = w.clone();
        rec.on("ovrc", op, move |a| {
            let w = &mut w.lock().unwrap();
            if !w.signed { return no(401, "not_signed_in", "OvrC wants you to sign in again.") }
            // The questions of the engine name the network. The password stands in none of them.
            let (net, watt) = (["wifi_net_change", "wifi_net_delete"].contains(&op), ["self_restart", "self_restart_rule", "self_restart_times", "timer_set", "button_empty", "power_back"].contains(&op));
            let house = ["internet_change", "hub_clock", "wifi_apply"].contains(&op);
            let router = ["range_change", "vlan_change", "firewall_change", "forward_change", "auto_restart", "network_back"].contains(&op);
            let name = if op == "port_network" { "Uplink" } else if net { "Lake" } else if watt { "Rack WattBox" } else if op == "button_press" { "Movie" } else if house { "Main House" } else if router { "Rack Router" } else if op.starts_with("os_") { "Main Controller" } else { "Rack Switch" };
            let typed = house || router || net || watt || op == "button_press" || op.starts_with("os_") || ["port_network", "update_start", "update_stop", "address_change"].contains(&op);
            asked(w, |n| { let mut q = question(n, op, a, name, &format!("Really {op}?"), typed); q["location"] = a["location"].clone(); q["args"] = a.clone(); q })
        })
    });
    let rec = on(rec, "controllers", |a, w| {
        // The new owner gets the ones of the old location.
        let l = if t(a, "location") == id(takeover::NEW.1) { id(0x21) } else { t(a, "location").into() };
        let all = w.job.controllers(&l, controllers(&l, w));
        Ok(json!({ "at": now(), "controllers": if l == t(a, "location") { w.take.controllers(&l, all, state) } else { w.take.new_controllers(all, state) } }))
    });
    let rec = on(rec, "controller", |a, w| {
        let Some(mut c) = w.job.controllers(t(a, "location"), controllers(t(a, "location"), w)).into_iter().find(|c| c["id"] == a["device"]) else { return no(404, "not_found", "OvrC does not have this controller in this location.") };
        let account = if c["registered"]["is"] == "yes" { json!(w.job.account(t(a, "device")).unwrap_or("Sample Family".into())) } else { Value::Null };
        c["registration"] = json!({ "account_name": account, "common_name": "control4_sample_000FFF000001", "invite": Value::Null, "status": Value::Null, "certificate": state("yes", "Yes") });
        Ok(c)
    });
    let rec = on(rec, "accounts", |_, w| Ok(json!({ "at": now(), "dealer_code": w.dealer, "accounts": if w.dealer { accounts() } else { json!([]) } })));
    let rec = on(rec, "dealer_code", |a, w| {
        if t(a, "code_secret") != DEALER { return no(400, "wrong_dealer_code", "OvrC does not know this dealer code.") }
        w.dealer = true;
        Ok(json!({ "dealer_code": true, "accounts": 4 }))
    });
    let rec = on(rec, "register_check", |a, w| {
        let Some(c) = w.job.controllers(t(a, "location"), controllers(t(a, "location"), w)).into_iter().find(|c| c["id"] == a["device"]) else { return no(404, "not_found", "OvrC does not have this controller in this location. Add it there in OvrC first.") };
        let fits = c["director"]["is"] == "yes" && c["registered"]["is"] == "no" && c["role"] == "primary";
        let picked = accounts().as_array().unwrap().iter().find(|x| x["id"] == a["account"]).cloned();
        let can = fits && w.dealer && picked.as_ref().is_some_and(|p| p["taken"] == false);
        if can { w.words.push(YES.into()) }
        let needs = if !fits { Value::Null } else if !w.dealer { json!("dealer_code") } else if picked.is_none() { json!("account") } else { Value::Null };
        Ok(json!({ "can": can, "why_not": if can { Value::Null } else if fits { json!("Pick the Control4 account first.") } else { json!("Director is not running.") }, "needs": needs, "warnings": [], "controller": c, "account": picked, "again": false, "yes": if can { json!(YES) } else { Value::Null } }))
    });
    let rec = on(rec, "register", |a, w| {
        let Some(i) = w.words.iter().position(|x| x == t(a, "yes")) else { return no(409, "needs_yes", "Look again, then press Register.") };
        w.words.remove(i);
        if w.believes { return Err(AreaError::new(409, "already_registered", "The controller believes it is registered already, but its account has no controller. \"Register again\" puts that right.").with_detail(json!({ "again": true }))) }
        w.sent = true;
        Ok(json!({ "sent": true, "sent_at": now() }))
    });
    let rec = on(rec, "register_again_check", |a, w| {
        let c = controllers(t(a, "location"), w).into_iter().find(|c| c["id"] == a["device"]);
        w.words.push(YES.into());
        Ok(json!({ "can": true, "why_not": Value::Null, "warnings": ["Remote access ends with the first step and comes back when the second has worked."], "controller": c, "account": accounts()[0], "backup": { "name": "Lake House", "made": now() - 5 * MIN }, "type": "Main Controller", "yes": YES }))
    });
    let rec = on(rec, "register_again", |a, w| {
        let Some(i) = w.words.iter().position(|x| x == t(a, "yes")).filter(|_| t(a, "typed").eq_ignore_ascii_case("Main Controller")) else { return no(409, "needs_yes", "Look again, then type the name of the controller.") };
        w.words.remove(i);
        w.sent = true;
        Ok(json!({ "sent": true, "sent_at": now() }))
    });
    let rec = on(rec, "register_state", |a, w| {
        if let Some(s) = w.job.state(t(a, "device")) { return Ok(s) }
        if a["location"] == id(takeover::NEW.1) { return Ok(json!({ "sent_at": now(), "registered": state("yes", ""), "done": true, "says": Value::Null })) }
        w.registered |= w.sent; Ok(json!({ "sent_at": now(), "registered": state(if w.registered { "yes" } else { "no" }, ""), "done": w.registered, "says": Value::Null })) });
    let rec = on(rec, "restart", |a, w| {
        let all = [0x11, 0x12, 0x21].map(|l| devices(&id(l)).0).concat();
        let name = all.iter().find(|d| d["id"] == a["device"]).map_or("", |d| t(d, "name")).to_string();
        asked(w, |n| question(n, "restart", a, &name, &format!("Restart the device \"{name}\" at Lake House, Main House? It is off for some minutes, and everything that is plugged into it too."), false))
    });
    fn outlet(op: &'static str, a: &Value, w: &mut World) -> AreaResult {
        let name = if a["outlet"] == 1 { "Modem" } else { "Rack TV" };
        let what = match t(a, "do") { "on" => "Switch on", "off" => "Switch off", _ => "Restart" };
        // What feeds the network has an op for a person only, and wants its name typed.
        let feeds = a["outlet"] == 1 && a["do"] != "on";
        if feeds && op == "outlet_set" { return no(403, "person_only", "Outlet 1, \"Modem\", looks like the way to this house. Nothing was sent.") }
        let says = format!("{what} outlet {}, \"{name}\", at Lake House, Main House?{}", a["outlet"], if feeds { " It looks like the way to this house. After that nobody can switch it on again from here. Type its name to go on." } else { "" });
        asked(w, |n| question(n, op, a, name, &says, feeds))
    }
    let rec = on(rec, "outlet_set", |a, w| outlet("outlet_set", a, w));
    let rec = on(rec, "outlet_network", |a, w| outlet("outlet_network", a, w));
    let rec = on(rec, "answer", |a, w| {
        if let Some(r) = takeover::answer(&mut w.take, a) { return r }
        let Some(i) = w.questions.iter().position(|q| q["ask"] == a["ask"]) else { return no(409, "question_over", "This question is not open any more. Nothing was sent.") };
        if a["yes"] == true && !w.questions[i]["type"].is_null() && !t(a, "typed").eq_ignore_ascii_case(t(&w.questions[i], "type")) { return no(409, "wrong_name", "The name that was typed is not the name of this outlet. Nothing was sent.") }
        let q = w.questions.remove(i);
        if a["yes"] != true { return Ok(json!({ "sent": false })) }
        if let Some(r) = w.job.did(&q) { return r }
        match t(&q, "op") {
            "restart" | "outlet_set" | "outlet_network" => {}
            op => {
                let a = &q["args"];
                if a["note"].is_string() { w.note = t(a, "note").into() }
                if op == "device_bell" { w.bell = a["on"] == true }
                w.gear_changed |= ["outlet_change", "names_write", "timer_set", "wifi_net_change"].contains(&op);
                if op == "wifi_apply" { w.gear_changed = false }
                w.seen |= op == "notices_seen";
                return Ok(json!({ "sent": true, "clear": true, "done": if op == "port_restart" { Value::Null } else { json!(true) }, "says": match op { "line_test" => "412 Mbps down, 22 Mbps up.".to_string(), "port_restart" => "Sent. It should be back in a minute or two.".into(), _ => format!("Done: {op}.") }, "link": if op == "device_web" { json!("https://made-up.example.invalid:1234") } else { Value::Null } }))
            }
        }
        if q["op"] == "restart" { return Ok(json!({ "sent": true, "device": q["device"], "name": q["name"], "was": "online" })) }
        let on = q["do"] != "off";
        if q["outlet"] == 1 { w.modem = on } else { w.tv = on }
        Ok(json!({ "sent": true, "done": true, "outlet": q["outlet"], "name": q["name"], "on": on }))
    });
    let rec = takeover::ops(rec, &w, |w| &mut w.take);
    let rec = if newjob { new_job(on, rec, w.clone()) } else { rec };
    let w = w.clone();
    rec.on("ovrc", "this_house", move |a| {
        let mut w = w.lock().unwrap();
        let found = json!({ "customer": id(1), "location": id(0x11), "device": id(0x101), "names": Value::Null });
        if a["look"] == true { w.looked += 2 }
        Ok(json!({ "controller": Value::Null, "project": project, "found": if project || w.looked >= 4 { found } else { Value::Null }, "how": if project { json!("remembered") } else { Value::Null }, "several": [], "looked": w.looked, "of": 5 }))
    })
}
