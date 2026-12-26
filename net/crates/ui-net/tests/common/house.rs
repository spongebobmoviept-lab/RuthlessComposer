//! A made-up house on the screen, for the tests and for pictures (`c4-net --demo`). There is no
//! network behind it: what the devices say was written down by the real engine in the pretend
//! house (`house.json`, see `c4-area-net/tests/record.rs`). The device list, the jobs, the saved
//! scans and the comparisons are the real engine at work on that.
#[path = "ovrc.rs"]
pub mod ovrc;
use crate::demo;
use area::record::Recording;
use area::{AreaError, AreaResult, Ctx, LiveEvent, Value, json};
use c4_area_net::Device;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// The words that open the made-up devices.
pub const USER: &str = "viewer";
pub const PASSWORD: &str = "made-up-word";
pub const COMMUNITY: &str = "example-word";
/// The recorded project that the app tests its own pages with.
const PROJECT: &str = include_str!("../../../../../app/crates/ui-connections/tests/session.json");

const MINUTE: i64 = 60_000;
const DAY: i64 = 1440 * MINUTE;
pub fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64 }

/// Everything that was written down, as if it had happened just now.
static SAID: LazyLock<Value> = LazyLock::new(|| {
    fn later(v: &mut Value, at: i64, by: i64) {
        match v {
            Value::Number(n) if n.as_i64().is_some_and(|n| (n - at).abs() < DAY) => *v = json!(v.as_i64().unwrap() + by),
            Value::Array(a) => a.iter_mut().for_each(|v| later(v, at, by)),
            Value::Object(o) => o.values_mut().for_each(|v| later(v, at, by)),
            _ => {}
        }
    }
    let mut v: Value = serde_json::from_str(include_str!("../house.json")).unwrap();
    let at = v["at"].as_i64().unwrap();
    later(&mut v, at, now() - at);
    v
});
/// What the engine said to this op. `key`: which device, or which case.
pub fn said(op: &str, key: &str) -> AreaResult {
    let a = SAID["said"].as_array().unwrap().iter().find(|a| a["op"] == op && a["key"] == key).unwrap_or_else(|| panic!("{op} \"{key}\" was not written down"));
    match a["error"].as_array() {
        None => Ok(a["ok"].clone()),
        Some(e) => {
            let x = AreaError::new(e[0].as_u64().unwrap() as u16, e[1].as_str().unwrap(), e[2].as_str().unwrap());
            Err(if e[3].is_null() { x } else { x.with_detail(e[3].clone()) })
        }
    }
}
pub fn ok(op: &str, key: &str) -> Value { said(op, key).unwrap() }
/// A speed test like the recorded one, but this fast. Its line goes with it.
fn speed(down: f64, up: f64) -> Value {
    let mut v = ok("speed_test", "");
    for (way, to) in [("down", down), ("up", up)] {
        let by = to / v[way]["mbps"].as_f64().unwrap();
        for p in v[way]["points"].as_array_mut().unwrap() { p[1] = json!(p[1].as_f64().unwrap() * by) }
        v[way]["mbps"] = json!(to);
    }
    v
}
/// A watch of five minutes in place of the few seconds in the pretend house: the recorded answers
/// again and again. `broke`: they take longer, and there was a break that is over.
fn longer(w: &mut Value, broke: bool) {
    let some: Vec<f64> = w["points"].as_array().unwrap().iter().filter_map(|p| p[1].as_f64()).collect();
    if some.is_empty() { return }
    let end = now();
    let ago = |s: i64| (!broke || !(95..108).contains(&s)).then(|| some[s as usize % some.len()] * if broke { 12.0 + (s % 29) as f64 / 3.0 } else { 3.0 });
    let all: Vec<(i64, Option<f64>)> = (0..290).rev().map(|s| (end - s * 1000, ago(s))).collect();
    let got: Vec<f64> = all.iter().filter_map(|p| p.1).collect();
    let (sent, lost, n) = (all.len(), all.len() - got.len(), got.len() as f64);
    w["points"] = all.iter().map(|(at, ms)| json!([at, ms, ms.is_none() as u8, 1])).collect();
    w["stats"] = json!({ "sent": sent, "lost": lost, "percent": lost as f64 * 100.0 / sent as f64, "low": got.iter().copied().fold(f64::MAX, f64::min), "high": got.iter().copied().fold(0.0, f64::max), "middle": got.iter().sum::<f64>() / n, "jitter": got.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (n - 1.0) });
    (w["every"], w["started"], w["total"], w["lost"], w["last"]) = (json!(1000), json!(end - 290_000), json!(sent), json!(lost), json!({ "at": end, "ms": got.last() }));
    if broke { w["outages"] = json!([[end - 107_000, end - 95_000]]) }
}
/// The steps of the route, and of the speed test, as they came in.
#[allow(dead_code)]
pub fn steps(what: &str) -> Vec<Value> { SAID[what].as_array().unwrap().clone() }

/// What is there at the start.
#[derive(Clone, Copy)]
pub struct Start { pub scanned: bool, pub project: bool, /** The list was compared with another project before. */ pub other: bool, /** Somebody signed in to OvrC before. */ pub ovrc: bool, /** The controller believes that it is registered, and its account has none. */ pub believes: bool, /** The new job and the road back answer (`newjob.rs`), and not the taking over. */ pub newjob: bool, /** Customers wait who chose this dealer, and Control4 wants something. */ pub takeover: bool }
impl Default for Start { fn default() -> Self { Start { scanned: true, project: false, other: false, ovrc: false, believes: false, newjob: false, takeover: false } } }
#[allow(dead_code)]
impl Start {
    /// `empty`: nothing was scanned yet. `house`: scanned, no project. `project`: and a project is open. `other`: but the list is of another house. `ovrc`: `project`, and signed in to OvrC. `ovrc-again`: there the controller believes that it is registered. `takeover`: `ovrc`, and two customers wait who chose this dealer.
    pub fn named(name: &str) -> Option<Start> { Some(match name { "empty" => Start { scanned: false, ..Default::default() }, "house" => Start::default(), "project" => Start { project: true, ..Default::default() }, "other" => Start { project: true, other: true, ..Default::default() }, "ovrc" => Start { project: true, ovrc: true, ..Default::default() }, "ovrc-again" => Start { project: true, ovrc: true, believes: true, ..Default::default() }, "newjob" => Start { project: true, ovrc: true, newjob: true, ..Default::default() }, "takeover" => Start { project: true, ovrc: true, takeover: true, ..Default::default() }, _ => return None }) }
}

/// What changes while the screens are used.
#[derive(Default)]
pub struct State { nets: Value, way: Value, signed: BTreeSet<String>, /** The job that was opened last. */ job: String, outlets: Value, /** Outlet, and how often it is still seen without power. */ restarts: Vec<(i64, u32)>, leases: Value, watches: Vec<Value>, terms: Vec<Value>, services: Vec<Value>, trusted: BTreeSet<String>, files: Vec<String>, /** Files on their way, and those that ended when nobody waited. */ pub ways: (Vec<Value>, Vec<Value>), next: i64, heard: bool, /** The made-up UniFi console. */ #[allow(dead_code)] pub unifi: Option<c4_area_net::unifi_stand_in::Console> }

impl State {
    #[allow(dead_code)]
    pub fn open_terms(&self) -> &[Value] { &self.terms }
    /// The device ended this session.
    #[allow(dead_code)]
    pub fn end_term(&mut self, id: &Value, why: &str) { for t in &mut self.terms { if t["id"] == *id { t["ended"] = json!(why) } } }
}

/// Three scans of the house: three days ago, yesterday, and today. Between them devices came, went
/// away, got another address or were replaced. A second job is there too.
fn scans(ctx: &Ctx, rt: &tokio::runtime::Handle, start: Start) {
    let run = |op: &str, args: Value| rt.block_on(c4_area_net::dispatch(op, args, ctx)).unwrap();
    let all: Vec<Device> = serde_json::from_value(SAID["devices"].clone()).unwrap();
    let scan = |devices: Vec<Device>, ago: i64| {
        let mut s = SAID["scan"].clone();
        let (from, to) = (s["started"].as_i64().unwrap(), s["ended"].as_i64().unwrap());
        (s["started"], s["ended"]) = (json!(now() - ago - (to - from)), json!(now() - ago));
        c4_area_net::testing::scanned(ctx, "10.77.0.50".parse().unwrap(), devices, &s);
    };
    run("job_open", json!({ "name": "Lake House" }));
    scan(all.iter().filter(|d| d.ip.ends_with(".1") || d.ip.ends_with(".20") || d.ip.ends_with(".50")).cloned().collect(), 40 * DAY);
    run("job_open", json!({ "name": "Example House" }));
    // Before today the storage had another address, and a speaker stood where the Apple TV is now.
    let before = |d: &Device| {
        let mut d = d.clone();
        match d.ip.as_str() {
            "10.77.0.42" => d.ip = "10.77.0.142".into(),
            "10.77.0.31" => { (d.mac, d.key, d.name, d.kind, d.maker, d.model) = ("48:A6:B8:10:00:31".into(), "48:A6:B8:10:00:31".into(), "Patio".into(), "speaker".into(), "Sonos".into(), "Sonos One".into()); d.facts.clear(); d.facts.entry("name".into()).or_default().insert("upnp".into(), "Patio".into()); d.facts.entry("kind".into()).or_default().insert("upnp".into(), "speaker".into()); }
            _ => {}
        }
        d
    };
    scan(all.iter().filter(|d| d.ip != "10.77.0.32" && d.ip != "10.77.0.12").map(before).collect(), 3 * DAY);
    scan(all.iter().filter(|d| d.ip != "10.77.0.32").map(before).collect(), DAY);
    // The project was open yesterday: the engine remembers which device was behind an address.
    if start.project {
        let entries = json!([{ "name": "File Storage", "address": "10.77.0.142", "device_id": 106, "binding_id": 6001 }, { "name": "Patio Speaker", "address": "10.77.0.31", "device_id": 108, "binding_id": 6001 }]);
        run("project_check", json!({ "project": if start.other { "Another House" } else { "Demo Project" }, "entries": entries }));
    }
    scan(all.iter().filter(|d| d.ip != "10.77.0.41").cloned().collect(), 4 * MINUTE);
}

/// The recorded project with the addresses of the house, and some devices more.
fn project() -> Recording {
    let mut text = PROJECT.to_string();
    for (a, b) in [("192.0.2.21", "10.77.0.32"), ("192.0.2.43", "10.77.0.34"), ("192.0.2.60", "10.77.0.12"), ("192.0.2.", "10.77.0.")] { text = text.replace(a, b) }
    let mut rec: Recording = serde_json::from_str(&text).unwrap();
    fn answer<'a>(rec: &'a mut Recording, op: &str) -> &'a mut Value { rec.answers.iter_mut().find(|a| a.area == "connections" && a.op == op).and_then(|a| a.ok.as_mut()).expect("the project has this answer") }
    for f in answer(&mut rec, "available")["devices"].as_array_mut().unwrap() { if f["uuid"] == "example-amp" { (f["host"], f["driver"]) = (json!("amp-000FFF100012"), json!("amp_example.c4z")) } }
    let rows = answer(&mut rec, "network")["rows"].as_array_mut().unwrap();
    let mut add = |like: &str, id: i64, name: &str, room: &str, more: Value| {
        let mut r = rows.iter().find(|r| r["device_name"] == like).unwrap().clone();
        (r["device_id"], r["node_id"], r["key"], r["device_name"], r["room"]) = (json!(id), json!(id), json!(format!("{id}:6001")), json!(name), json!(room));
        for (k, v) in more.as_object().unwrap() { r[k.as_str()] = v.clone(); if k == "address" { (r["addr"], r["ip"]) = (v.clone(), v.clone()) } }
        rows.push(r);
    };
    add("Television", 101, "Front Gate Camera", "Outside", json!({ "driver": "camera.c4z", "model": "CAM-4K", "address": "10.77.0.20", "ssdp_type": "" }));
    add("Television", 102, "Kitchen Speaker", "Kitchen", json!({ "driver": "speaker.c4z", "model": "", "address": "10.77.0.30", "ssdp_type": "" }));
    add("Television", 103, "Pool Camera", "Outside", json!({ "driver": "camera.c4z", "model": "CAM-4K", "address": "10.77.0.88", "ssdp_type": "", "online": false, "status": "offline" }));
    add("Receiver", 104, "Garage Amplifier", "Garage", json!({ "driver": "amp_example.c4z", "model": "AMP-8", "ssdp_type": "example:amplifier", "address_type": 1 }));
    add("Television", 105, "Network Switch", "Equipment Rack", json!({ "driver": "switch.c4z", "model": "", "address": "10.77.0.2", "ssdp_type": "" }));
    add("Television", 106, "File Storage", "Equipment Rack", json!({ "driver": "storage.c4z", "model": "", "address": "10.77.0.142", "ssdp_type": "" }));
    add("Television", 108, "Patio Speaker", "Patio", json!({ "driver": "speaker.c4z", "model": "", "address": "10.77.0.31", "ssdp_type": "" }));
    add("Television", 107, "Office Printer", "Office", json!({ "driver": "printer.c4z", "model": "", "address": "10.77.0.41", "ssdp_type": "" }));
    rec
}

/// A device as it was written down.
#[allow(dead_code)]
pub fn device(ip: &str) -> Value { SAID["devices"].as_array().unwrap().iter().find(|d| d["ip"] == ip).unwrap().clone() }
/// The controller says that it does not reach this device of the project.
#[allow(dead_code)]
pub fn with_offline(rec: Recording, name: &str) -> Recording {
    let mut v = project().answers.into_iter().find(|a| a.area == "connections" && a.op == "network").and_then(|a| a.ok).unwrap();
    for r in v["rows"].as_array_mut().unwrap() { if r["device_name"] == name { r["online"] = json!(false) } }
    rec.on("connections", "network", move |_| Ok(v.clone()))
}
/// A recording that answers everything the Network pages ask.
pub fn recording(ctx: &Ctx, rt: &tokio::runtime::Handle, start: Start, state: &Arc<Mutex<State>>) -> Recording {
    if start.scanned { scans(ctx, rt, start) }
    let dir = ctx.data_dir("net").unwrap();
    logs(&dir);
    let mut rec = if start.project { demo::project(project()) } else { Recording::default() };
    rec.status = if start.project { json!({ "state": "connected", "host": "10.77.0.10", "director": { "name": "Demo Project", "version": "3.4.2" } }) } else { json!({ "state": "disconnected" }) };
    let rec = demo::engine(rec, ctx, rt, |op| demo::QUIET.contains(&op) && !matches!(op, "export" | "speeds"));
    {
        let mut s = state.lock().unwrap();
        (s.outlets, s.leases, s.next) = (ok("outlets", ""), ok("leases", "10.77.0.4"), 10);
        s.files = ["config.txt", "firmware.bin", "readme.txt"].map(String::from).to_vec();
    }
    let on = |rec: Recording, op: &'static str, f: fn(&Value, &mut State) -> AreaResult| { let s = state.clone(); rec.on("net", op, move |a| f(a, &mut s.lock().unwrap())) };
    fn t<'a>(a: &'a Value, k: &str) -> &'a str { a[k].as_str().unwrap_or("") }
    // The made-up house has no keychain.
    fn kept_for(a: &Value) -> &'static str { if a["remember"] == true { "until the program closes, because this computer has no keychain that answers" } else { "until the program closes" } }
    fn sign(a: &Value, s: &mut State, op: &str, key: &str, what: &str) -> Option<AreaError> { if (t(a, "user"), t(a, "password")) != (USER, PASSWORD) { return said(op, key).err() } s.signed.insert(format!("{what}{}", t(a, "address"))); None }

    // Before the first scan only the own network is known.
    let first = !start.scanned;
    let rec = { let s = state.clone(); s.lock().unwrap().nets = ok("networks", if first { "" } else { "scanned" }); rec.on("net", "networks", move |_| Ok(s.lock().unwrap().nets.clone())) };
    let rec = on(rec, "network_add", |a, s| { let r = t(a, "range"); s.nets["known"].as_array_mut().unwrap().push(json!({ "range": r, "name": "Another network", "why": "You added it. Behind the router", "from": "added", "near": false, "addresses": 254, "devices": 0, "scanned": false, "off": "" })); Ok(json!({ "known": s.nets["known"] })) });
    let rec = on(rec, "network_forget", |a, s| { s.nets["known"].as_array_mut().unwrap().retain(|k| k["range"] != a["range"]); Ok(json!({ "known": s.nets["known"] })) });
    let rec = on(rec, "networks_find", |_, s| { s.nets["known"].as_array_mut().unwrap().push(json!({ "range": "10.66.0.0/24", "name": "Another network", "why": "Your router has this network", "from": "found", "near": false, "addresses": 254, "devices": 0, "scanned": false, "off": "" })); Ok(json!({ "found": ["10.66.0.0/24"], "asked": 1300, "known": s.nets["known"] })) });
    let rec = on(rec, "port_check", |_, _| { let mut v = ok("port_check", ""); (v["running"], v["done"], v["open"]) = (json!(true), json!(20), json!([22])); Ok(v) });
    let rec = on(rec, "dhcp_check", |_, _| said("dhcp_check", ""));
    let rec = on(rec, "way_start", |_, s| { let mut v = ok("way", ""); v["running"] = json!(true); s.way = v.clone(); Ok(v) });
    let rec = on(rec, "way_stop", |_, s| { if s.way.is_object() { s.way["running"] = json!(false) } Ok(s.way.clone()) });
    let rec = on(rec, "way", |_, s| Ok(if s.way.is_object() { s.way.clone() } else { json!({ "target": "", "running": false, "steps": [] }) }));
    let rec = on(rec, "scan_start", |a, s| { let r = t(a, "ranges"); if a["ranges"].as_str().is_some_and(|r| r.split(", ").all(|r| r.starts_with("10.77.0.") || s.nets["known"].as_array().unwrap().iter().any(|k| k["range"] == r))) || a["allow_outside"] == true { Ok(json!({ "ranges": r, "addresses": 254 })) } else { said("scan_start", if r.starts_with("192.0.2.") { "public" } else { "outside" }) } });
    let rec = on(rec, "scan_stop", |_, _| Ok(json!({ "stopped": true })));
    let rec = { let (ctx, rt, to) = (ctx.clone(), rt.clone(), dir.clone()); rec.on("net", "export", move |a| rt.block_on(c4_area_net::dispatch("export", json!({ "format": a["format"], "path": to.join(format!("list.{}", t(a, "format"))) }), &ctx))) };

    let rec = on(rec, "camera", |a, s| { let ip = t(a, "address"); if s.signed.contains(ip) { Ok(ok("camera_sign_in", ip)["camera"].clone()) } else if ip == "10.77.0.3" { Err(AreaError::new(504, "no_answer", format!("{ip} did not answer in time."))) } else { said("camera", ip).map(|mut v| {
        if s.job == "Lake House" { v["note"] = json!(format!("This computer is on another network than when {ip} was found, so the kept sign-in was not sent. Type it again if this is the right device.")) }
        v
    }) } });
    // Another house has other devices, and nobody signed in there.
    let rec = { let (ctx, rt, s) = (ctx.clone(), rt.clone(), state.clone()); rec.on("net", "job_open", move |a| { { let mut s = s.lock().unwrap(); s.job = t(a, "name").into(); s.signed.clear() } rt.block_on(c4_area_net::dispatch("job_open", a.clone(), &ctx)) }) };
    let rec = on(rec, "camera_sign_in", |a, s| match sign(a, s, "camera_sign_in", "wrong", "") { None => said("camera_sign_in", t(a, "address")).map(|mut v| { v["kept"] = json!(kept_for(a)); v }), Some(mut e) => { e.message = e.message.replace("10.77.0.21", t(a, "address")); Err(e) } });
    let rec = on(rec, "camera_sign_out", |a, s| { s.signed.remove(t(a, "address")); Ok(json!({})) });
    let rec = on(rec, "camera_picture", |_, _| said("camera_picture", ""));
    // Nothing plays in this house, and that is no fault. A test with a video answers this itself.
    let rec = on(rec, "camera_live", |_, _| Ok(json!({ "state": "stopped", "code": "codec", "why": "The camera sends this video as H.265. Only H.264 plays here: choose that in the camera, or another stream." })));
    // The camera drivers of the project. Their passwords stay in the engine; the UniFi one stands behind its console.
    let rec = on(rec, "project_cameras", |_, _| Ok(json!({ "cameras": [
        { "id": 201, "name": "Front Gate Camera", "room": "Outside", "address": "10.77.0.20", "user": USER, "sign_in": true, "video": "rtsp://10.77.0.20:554/Streaming/Channels/101" },
        { "id": 202, "name": "Front Porch Camera", "room": "Outside", "address": "10.77.0.4", "user": "", "sign_in": false, "video": "rtsp://10.77.0.4:7447/made-up-stream" },
        { "id": 203, "name": "Barn Camera", "room": "Barn", "address": "10.77.0.77", "user": USER, "sign_in": true, "video": "" },
    ] })));
    let rec = on(rec, "project_camera_picture", |_, _| said("camera_picture", ""));
    let rec = on(rec, "project_camera_test", |_, _| said("stream_test", "good"));
    let rec = on(rec, "camera_sign_in_project", |a, s| { s.signed.insert(t(a, "address").into()); said("camera_sign_in", t(a, "address")).map(|mut v| { v["kept"] = json!(kept_for(a)); v }) });
    let rec = on(rec, "camera_move", |_, _| Ok(json!({})));
    let rec = on(rec, "stream_test", |a, _| said("stream_test", if t(a, "url").contains("10.77.0.21") { "bad" } else { "good" }));

    let rec = on(rec, "watch_start", |a, s| {
        for to in a["targets"].as_array().unwrap().iter().filter_map(Value::as_str) {
            if let Some(w) = s.watches.iter_mut().find(|w| w["target"] == to) { w["running"] = json!(true); continue }
            let all = ok("watches", "");
            // One that was watched in the house, or the first of them under another name.
            let mut w = all["watches"].as_array().unwrap().iter().find(|w| w["target"] == to).unwrap_or(&all["watches"][0]).clone();
            s.next += 1;
            (w["id"], w["target"], w["ip"], w["running"]) = (json!(s.next), json!(to), json!(to), json!(true));
            longer(&mut w, to == "10.77.0.20");
            s.watches.push(w);
        }
        Ok(json!({}))
    });
    let rec = on(rec, "watch_stop", |a, s| {
        let me = |w: &Value| a["id"].is_null() || w["id"] == a["id"];
        if a["forget"] == true { s.watches.retain(|w| !me(w)) } else { for w in s.watches.iter_mut().filter(|w| me(w)) { w["running"] = json!(false) } }
        Ok(json!({}))
    });
    let rec = on(rec, "watches", |a, s| Ok(json!({ "since": now() - a["minutes"].as_i64().unwrap_or(5) * MINUTE, "watches": s.watches })));
    let rec = on(rec, "trace", |a, _| said("trace", if t(a, "target") == "203.0.113.70" { "refused" } else { "" }));
    let rec = on(rec, "dns", |a, _| said("dns", if t(a, "name").starts_with("not-there") { "nobody" } else { "" }));
    let rec = on(rec, "wifi", |a, _| {
        let mut v = ok("wifi", "");
        // Somebody walks around with the computer for a minute: every second another strength.
        let near = v["networks"].as_array().unwrap().iter().find(|n| n["id"] == a["trace"]).and_then(|n| n["dbm"].as_i64());
        v["past"] = near.map_or(Value::Null, |near| (0..60).map(|i| json!([now() - (59 - i) * 1000, near - ((i as f64 / 7.0).sin().abs() * 14.0) as i64 - i % 3])).collect());
        Ok(v)
    });

    let rec = on(rec, "speed_test", |a, _| if t(a, "to") == "internet" { Ok(speed(200.0, 40.0)) } else if t(a, "to") == "10.77.0.40" { let mut v = speed(94.1, 93.8); (v["kind"], v["to"], v["link"], v["ping"]) = (json!("computer"), json!("RACK-PC"), json!(100), json!(0.4)); Ok(v) } else { said("speed_test", "guest") });
    let rec = on(rec, "speed_partners", |_, _| Ok(json!({ "ready": [{ "name": "RACK-PC", "address": "10.77.0.40" }], "not": [], "asked": 1, "at": now() })));
    let rec = on(rec, "speed_stop", |_, _| Ok(json!({ "stopped": true })));
    let rec = on(rec, "speeds", |_, _| { let one = |ago: i64, down: f64, up: f64| { let mut v = speed(down, up); v["at"] = json!(now() - ago); v }; Ok(json!({ "results": [one(DAY, 187.0, 21.0), one(9 * DAY, 42.0, 19.0)] })) });
    fn serve(s: &mut State, kind: &str, v: Value) -> AreaResult { s.next += 1; let mut v = v; (v["id"], v["kind"]) = (json!(s.next), json!(kind)); s.services.push(v); Ok(json!({ "id": s.next })) }
    fn kept(kind: &str) -> Value { ok("services", "")["services"].as_array().unwrap().iter().find(|s| s["kind"] == kind).unwrap().clone() }
    let rec = on(rec, "speed_serve", |_, s| serve(s, "speed", kept("speed")));
    let rec = on(rec, "listen", |a, s| { let mut v = kept("udp"); let up = t(a, "kind").to_uppercase(); (v["about"], v["addresses"]) = (json!(format!("{up} port {}", a["port"])), json!([format!("10.77.0.50:{}", a["port"])])); serve(s, t(a, "kind"), v) });
    let rec = on(rec, "share_folder", |a, s| if t(a, "folder") == "/no/such/folder" { Err(AreaError::not_found("This folder is not there.")) } else { let mut v = kept("web"); v["about"] = a["folder"].clone(); if a["kind"] == "tftp" { v["addresses"] = json!(["10.77.0.50:6969"]) } serve(s, t(a, "kind"), v) });
    let rec = on(rec, "services", |_, s| Ok(json!({ "services": s.services })));
    let rec = on(rec, "service_stop", |a, s| { s.services.retain(|x| !a["id"].is_null() && x["id"] != a["id"]); Ok(json!({})) });

    let rec = on(rec, "announcements", |a, s| { if let Some(on) = a["on"].as_bool() { s.heard = on } let mut v = ok("announcements", ""); v["on"] = json!(s.heard); Ok(v) });
    let rec = on(rec, "controller_check", |a, _| said("controller_check", match t(a, "address") { ip @ ("10.77.0.10" | "10.77.0.13") => ip, _ => "10.77.0.99" }));

    let rec = on(rec, "outlets", |a, s| {
        if t(a, "address") != "10.77.0.60" { return Err(AreaError::new(502, "closed", format!("{} has no Telnet port open. A WattBox needs \"Telnet\" switched on in its settings, and older models do not have it.", t(a, "address")))) }
        if !s.signed.contains("outlet 10.77.0.60") { return said("outlets", "sign in") }
        let mut v = s.outlets.clone();
        for (n, left) in &mut s.restarts { if *left > 0 { *left -= 1; v["outlets"][*n as usize - 1]["on"] = json!(false) } }
        v["at"] = json!(now());
        Ok(v)
    });
    let rec = on(rec, "outlet_sign_in", |a, s| match sign(a, s, "outlet_sign_in", "wrong", "outlet ") { None => Ok(json!({ "kept": kept_for(a) })), Some(e) => Err(e) });
    let rec = on(rec, "outlet_set", |a, s| {
        let n = a["outlet"].as_i64().unwrap();
        // The fake outlet 3 is set to "restart only", like in the house.
        if n == 3 && t(a, "do") == "off" { return Err(AreaError::new(502, "refused", "The WattBox did not do it. \"Controller\" may be set to \"always on\" or \"restart only\" in its settings.")) }
        match t(a, "do") { "restart" => { s.restarts.retain(|r| r.0 != n); s.restarts.push((n, 1)) } to => { let on = to == "on"; let o = &mut s.outlets["outlets"][n as usize - 1]; o["on"] = json!(on); if !on { o["watts"] = json!(0.0) } } }
        Ok(json!({}))
    });

    let rec = on(rec, "leases", |a, s| match t(a, "router") {
        "10.77.0.4" if s.signed.contains("router 10.77.0.4") => { let mut v = s.leases.clone(); v["at"] = json!(now()); Ok(v) }
        "10.77.0.4" => said("leases", "sign in"),
        "10.77.0.2" if a["plain"] != true => said("leases", "plain"),
        "10.77.0.2" => Err(AreaError::new(401, "sign_in_needed", "10.77.0.2 wants a user name and a password.")),
        "10.77.0.1" => said("leases", "10.77.0.1"),
        ip => Err(AreaError::new(502, "no_answer", format!("No web page answers at {ip}. Is this the address of the router?"))),
    });
    let rec = on(rec, "router_sign_in", |a, s| match sign(a, s, "router_sign_in", "wrong", "router ") { None => Ok(json!({ "kept": kept_for(a) })), Some(e) => Err(e) });
    let rec = on(rec, "lease_fix", |a, s| {
        let all = s.leases["leases"].as_array_mut().unwrap();
        if let Some(o) = all.iter().find(|l| l["fixed"] == true && l["ip"] == a["address"] && l["mac"] != a["mac"]) { return Err(AreaError::conflict(format!("{} is reserved for another device: {}.", t(a, "address"), t(o, "note")))) }
        let i = all.iter().position(|l| l["mac"] == a["mac"]).unwrap_or_else(|| { all.push(json!({ "active": true, "id": format!("*{}", all.len() + 1), "mac": a["mac"], "server": "dhcp1", "left": null })); all.len() - 1 });
        (all[i]["fixed"], all[i]["ip"], all[i]["note"]) = (json!(true), a["address"].clone(), a["name"].clone());
        Ok(json!({ "lease": all[i] }))
    });
    let rec = on(rec, "lease_free", |a, s| { for l in s.leases["leases"].as_array_mut().unwrap() { if l["id"] == a["id"] { (l["fixed"], l["left"]) = (json!(false), json!(600)) } } Ok(json!({})) });
    let rec = on(rec, "sip_test", |a, _| if t(a, "server") != "10.77.0.61" { Err(AreaError::new(502, "closed", format!("Nothing answers on port 5060 (UDP) of {}.", t(a, "server")))) } else if t(a, "password") != PASSWORD { said("sip_test", "wrong") } else { said("sip_test", t(a, "user")) });
    let rec = on(rec, "sip_call_test", |_, _| said("sip_call_test", ""));

    // The port checker is an op of the Tools page.
    let rec = rec.on("tools", "computer_ports", |_| Ok(json!({ "count": 2, "ports": [{ "port": 5201, "kind": "tcp", "program": "iperf3", "pid": 4711, "address": "0.0.0.0", "only_here": false }, { "port": 631, "kind": "tcp", "program": "cupsd", "pid": 99, "address": "127.0.0.1", "only_here": true }], "needs": [{ "port": 5201, "kind": "tcp", "what": "Speed test for other computers", "free": false, "mine": false, "program": "iperf3" }], "toolbox": [] })));
    let rec = on(rec, "wake", |_, _| Ok(json!({})));
    let rec = on(rec, "web_request", |_, _| said("web_request", ""));
    let rec = on(rec, "snmp_walk", |a, _| said("snmp_walk", if t(a, "community_secret") == COMMUNITY { "" } else { "wrong" }));
    let rec = on(rec, "switch_ports", |a, _| if t(a, "community_secret") == COMMUNITY { said("switch_ports", "") } else { said("snmp_walk", "wrong") });

    let rec = on(rec, "term_open", |a, s| {
        let host = if t(a, "kind") == "serial" { t(a, "path").rsplit('/').next().unwrap() } else { t(a, "host") }.to_string();
        if t(a, "kind") == "ssh" && !s.trusted.contains(&host) {
            let print = "SHA256:Zm9yIHRoZSBwcmV0ZW5kIGhvdXNlIG9ubHk";
            if t(a, "trust") == print { s.trusted.insert(host.clone()); } else {
                let changed = host == "10.77.0.3";
                let text = if changed { format!("{host} shows another key than last time. That is normal after a reset or a replacement. If nobody did that, another device may be pretending to be it: do not sign in.") } else { format!("First time at {host}. Its key is {print}. Is this the right device?") };
                return Err(AreaError::new(409, if changed { "device_changed" } else { "new_device" }, text).with_detail(json!({ "fingerprint": print })));
            }
        }
        let title = match t(a, "kind") { "ssh" => format!("{}@{host}", t(a, "user")), "serial" => format!("{host} at {}", a["baud"]), k => format!("{host}:{}{}", a["port"].as_i64().unwrap_or(23), if k == "udp" { " UDP" } else { "" }) };
        // Like the engine: a second one at the same device has a number.
        let taken = |n: &str| s.terms.iter().any(|x| x["title"] == n);
        let title = if taken(&title) { (2..).map(|n| format!("{title} ({n})")).find(|n| !taken(n)).unwrap() } else { title };
        s.next += 1;
        s.terms.push(json!({ "id": s.next, "kind": a["kind"], "model": a["model"], "title": title, "ended": "", "started": now(), "files": a["kind"] == "ssh" }));
        Ok(json!({ "id": s.next, "title": title }))
    });
    let rec = on(rec, "terms", |_, s| Ok(json!({ "terminals": s.terms, "ways": s.ways.0, "late": s.ways.1 })));
    let rec = on(rec, "term_screen", |_, _| said("term_screen", ""));
    let rec = on(rec, "term_send", |_, _| Ok(json!({})));
    let rec = on(rec, "term_size", |_, _| Ok(json!({})));
    let rec = on(rec, "term_close", |a, s| { s.terms.retain(|x| x["id"] != a["id"]); Ok(json!({})) });
    let rec = on(rec, "serial_ports", |_, _| Ok(json!({ "ports": [{ "path": "/dev/ttyUSB0", "name": "ttyUSB0", "usb": true }, { "path": "/dev/ttyS0", "name": "ttyS0", "usb": false }] })));
    let rec = on(rec, "files", |a, s| match match t(a, "path") { "" => "/home/admin", p => p.trim_end_matches('/') } {
        "/home/admin" => Ok(json!({ "path": "/home/admin", "files": std::iter::once(json!({ "name": "logs", "folder": true })).chain(s.files.iter().map(|f| json!({ "name": f, "folder": false, "size": f.len() * 4711 }))).collect::<Vec<_>>() })),
        "/home/admin/logs" => Ok(json!({ "path": "/home/admin/logs", "files": [{ "name": "today.log", "folder": false, "size": 2048 }] })),
        "/home" => Ok(json!({ "path": "/home", "files": [{ "name": "admin", "folder": true }] })),
        p => Err(AreaError::new(502, "files", format!("{p}/: Permission denied"))),
    });
    let rec = { let (ctx, s) = (ctx.clone(), state.clone()); rec.on("net", "file_get", move |a| {
        let name = t(a, "from").rsplit('/').next().unwrap();
        let path = format!("{}/{name}", t(a, "to"));
        if name != "firmware.bin" { return Ok(json!({ "id": 1, "path": path, "bytes": 2048 })) }
        // The big one is on its way for a while.
        ctx.emit("net", "file", json!({ "id": 2, "terminal": s.lock().unwrap().terms.last().map(|t| t["id"].clone()), "name": name, "put": false, "size": 48_000_000, "done": 20_000_000 }));
        Ok(json!({ "id": 2, "path": path, "running": true }))
    }) };
    let rec = on(rec, "file_put", |a, s| {
        let name = t(a, "from").rsplit('/').next().unwrap().to_string();
        let to = format!("{}{name}", t(a, "to"));
        if s.files.contains(&name) && a["replace"] != true { return Err(AreaError::new(409, "exists", format!("{to} is on the device already.")).with_detail(json!({ "confirm": "replace" }))) }
        if !s.files.contains(&name) { s.files.push(name) }
        Ok(json!({ "path": to }))
    });
    let rec = on(rec, "file_stop", |_, _| Ok(json!({ "stopped": true })));
    // UniFi: the real engine against a made-up console. Its key goes to no keychain.
    state.lock().unwrap().unifi = Some(rt.block_on(c4_area_net::unifi_stand_in::start(ctx)));
    let rec = demo::engine(rec, ctx, rt, |op| op.starts_with("unifi_") && op != "unifi_sign_in");
    let rec = { let (ctx, rt) = (ctx.clone(), rt.clone()); rec.on("net", "unifi_sign_in", move |a| { let mut v = rt.block_on(c4_area_net::dispatch("unifi_sign_in", json!({ "key_secret": a["key_secret"] }), &ctx))?; v["kept"] = json!(kept_for(a)); Ok(v) }) };
    let rec = ovrc::answers(rec, start.ovrc, start.project, start.believes, start.takeover, start.newjob);
    // The Drivers page knows a driver for the touch screen, and for nothing else.
    rec.on("drivers", "match_driver", |a| Ok(json!({ "file": if a["manufacturer"] == "Control4" { json!("touch_example.c4z") } else { Value::Null } })))
}

/// Two kept sessions of terminals, and commands for a model.
fn logs(dir: &Path) {
    let d = dir.join("logs");
    std::fs::create_dir_all(&d).unwrap();
    for (name, text) in [("2026-12-21 16-40-12 rack-switch", "rack-switch# show ports\nPort 3  100 Mb\n"), ("2026-12-19 09-05-44 AMP-8", "AMP-8> status\n")] { std::fs::write(d.join(format!("{name}.txt")), text).unwrap() }
    let _ = std::fs::write(dir.join("commands.json"), json!({ "": [{ "name": "Who are you", "text": "version" }], "AMP-8": [{ "name": "Status", "text": "status" }, { "name": "Restart", "text": "reboot" }] }).to_string());
}

/// An event of the engine, for the screens.
#[allow(dead_code)]
pub fn event(name: &str, data: &Value) -> LiveEvent { LiveEvent { kind: "area", name: name.into(), data: data.clone() } }
