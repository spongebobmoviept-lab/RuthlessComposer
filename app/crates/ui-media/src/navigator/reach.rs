//! What the rest of the program knows about a thing in a room: whether it answers on the network, by the list of the last
//! scan and by OvrC, and which found device it could be. The project is asked in the Connections page's own words
//! (`connections/network`), so nothing is asked of any device here.
use area::{Ops, Value, json};
use std::sync::Arc;

/// The three lists, as far as they are read already. What is missing says nothing.
#[derive(Default)]
pub struct Reach { rows: Option<Arc<Value>>, found: Option<Arc<Value>>, cloud: Option<Arc<Value>> }
fn list<'a>(v: &'a Option<Arc<Value>>, k: &str) -> &'a [Value] { v.as_ref().and_then(|v| v[k].as_array()).map_or(&[], |a| a) }
fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("").trim() }
/// "00:0f:ff:01:02:03", "000FFF010203": the same.
fn bare(mac: &str) -> String { mac.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase() }

/// How a device was last seen. `here`: it answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen { pub here: bool, pub text: String, pub why: String }

impl Reach {
    pub fn read(ops: &Ops) -> Reach {
        let get = |area: &str, op: &str| if ops.has(area) { ops.read::<Value>(area, op, json!({})).value } else { None };
        Reach { rows: get("connections", "network"), found: get("net", "devices"), cloud: get("ovrc", "house") }
    }
    #[cfg(test)]
    pub fn of(rows: Value, found: Value, cloud: Value) -> Reach { Reach { rows: Some(Arc::new(rows)), found: Some(Arc::new(found)), cloud: Some(Arc::new(cloud)) } }
    fn row(&self, ids: [i64; 2]) -> Option<&Value> { list(&self.rows, "rows").iter().find(|r| r["device_id"].as_i64().is_some_and(|d| d > 0 && ids.contains(&d))) }
    /// It has an entry for an address and nothing in it.
    pub fn never(&self, ids: [i64; 2]) -> bool { list(&self.rows, "rows").iter().any(|r| r["device_id"].as_i64().is_some_and(|d| d > 0 && ids.contains(&d)) && r["identified"] == false) }
    /// Whether it answers, and who says so. The scan of this computer first: it stands in the house.
    pub fn seen(&self, ids: [i64; 2]) -> Option<Seen> {
        let row = self.row(ids).filter(|r| r["identified"] != false)?;
        let ip = [s(row, "ip"), s(row, "address")].into_iter().find(|a| a.parse::<std::net::Ipv4Addr>().is_ok()).unwrap_or("");
        if ip.is_empty() { return None }
        let scan = list(&self.found, "devices").iter().find(|d| s(d, "ip") == ip || d["also"].as_array().is_some_and(|a| a.iter().any(|x| x == ip)));
        let mac = scan.map(|d| bare(s(d, "mac"))).unwrap_or_default();
        if let Some(d) = scan {
            match s(d, "mark") {
                "gone" => return Some(Seen { here: false, text: "Offline".into(), why: format!("It did not answer the last scan of the network at {ip}") }),
                // Not asked in the last scan: that says nothing.
                "unchecked" => {}
                _ => return Some(Seen { here: true, text: "Answers on the network".into(), why: format!("The last scan found it at {ip}. The controller has no state of it: its driver may have no connection or a wrong sign-in") }),
            }
        }
        let d = list(&self.cloud, "devices").iter().find(|d| s(d, "address") == ip || !mac.is_empty() && bare(s(d, "mac")) == mac)?;
        match s(d, "state") {
            "online" => Some(Seen { here: true, text: "Online in OvrC".into(), why: format!("OvrC sees it at {ip}. The controller has no state of it") }),
            "offline" => Some(Seen { here: false, text: "Offline in OvrC".into(), why: format!("OvrC does not reach it at {ip}") }),
            _ => None,
        }
    }
}

/// A camera that could be the one of the project: where it is, and what it calls itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Could { pub ip: String, pub words: String, /** It is the same one, at another address. */ pub same: bool }
/// Where a camera of the project may be: what `net/project_check` thinks, then every camera of the last scan that the
/// project does not have.
#[derive(Debug, Default, PartialEq)]
pub struct Places { pub list: Vec<Could>, /** Why nothing can be said. */ pub why: String, pub busy: bool, pub scanned: bool }
impl Places {
    /// `address`: what the project has now, or nothing.
    pub fn read(ops: &Ops, id: i64, name: &str, address: &str) -> Places {
        if !ops.has("net") { return Places { why: "This build has no network tools.".into(), ..Places::default() } }
        let found = ops.read::<Value>("net", "devices", json!({}));
        let rows = ops.read::<Value>("connections", "network", json!({}));
        let (Some(devices), Some(rows)) = (found.value.clone(), rows.value.clone().or_else(|| rows.error.as_ref().map(|_| Arc::new(json!({}))))) else { return Places { busy: found.busy || rows.busy, why: found.error.map(|e| e.message).unwrap_or_default(), ..Places::default() } };
        // All of the project, or a camera would be offered the device of another line.
        let mut entries: Vec<Value> = rows["rows"].as_array().into_iter().flatten().filter(|r| r["network"] == "ip" && r["device_id"] != id).map(|r| {
            let own = r["address_type"] == 1;
            json!({ "name": s(r, "device_name"), "address": if own { s(r, "ip") } else { s(r, "address") }, "uuid": if own { s(r, "uuid") } else { "" }, "model": s(r, "model"), "driver": s(r, "driver"), "device_id": r["device_id"], "binding_id": r["binding_id"] })
        }).collect();
        // Its address is a setting of its own, so it is no line of the Connections page.
        entries.push(json!({ "name": name, "address": address, "uuid": "", "model": "", "driver": "camera", "device_id": id, "binding_id": 0 }));
        let status = ops.status();
        let project = status["director"]["name"].as_str().unwrap_or("");
        let check = ops.read::<Value>("net", "project_check", json!({ "project": project, "entries": entries }));
        let scanned = devices["devices"].as_array().is_some_and(|d| !d.is_empty());
        if let Some(e) = check.error.as_ref().filter(|_| check.value.is_none() && !check.busy) { return Places { why: e.message.clone(), scanned, ..Places::default() } }
        let Some(v) = check.value else { return Places { busy: true, scanned, ..Places::default() } };
        Places { scanned, ..Places::of(&v, &devices, id, address) }
    }
    fn of(check: &Value, devices: &Value, id: i64, address: &str) -> Places {
        let all: Vec<&Value> = devices["devices"].as_array().into_iter().flatten().collect();
        let words = |d: &Value| { let w: Vec<&str> = [s(d, "name"), s(d, "maker"), s(d, "model")].into_iter().filter(|t| !t.is_empty()).collect(); if w.is_empty() { "Camera".into() } else { w.join(", ") } };
        let by = |id: &Value| all.iter().find(|d| d["id"] == *id).copied();
        let mut out: Vec<Could> = Vec::new();
        let mut add = |ip: &str, words: String, same: bool| if !ip.is_empty() && ip != address && !out.iter().any(|c| c.ip == ip) { out.push(Could { ip: ip.into(), words, same }) };
        let line = check["lines"].as_array().into_iter().flatten().find(|l| l["device_id"] == id);
        if let Some(l) = line {
            if l["result"] == "moved" { let d = by(&l["row"]); add(s(l, "now"), d.map(words).unwrap_or_default(), true) }
            for m in l["maybe"].as_array().into_iter().flatten() { if let Some(d) = by(m) { add(s(d, "ip"), words(d), false) } }
        }
        let free = check["extra"].as_array();
        for d in all.iter().filter(|d| matches!(s(d, "kind"), "camera" | "doorstation") && s(d, "mark") != "gone" && free.is_some_and(|f| f.contains(&d["id"]))) { add(s(d, "ip"), words(d), false) }
        Places { list: out, ..Places::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_silent_thing_says_whether_it_answers_on_the_network() {
        let rows = json!({ "rows": [{ "device_id": 85, "identified": true, "address": "192.0.2.5" }, { "device_id": 87, "identified": true, "address": "192.0.2.7" }, { "device_id": 89, "identified": true, "address": "192.0.2.9" }, { "device_id": 91, "identified": false, "address": "" }, { "device_id": 93, "identified": true, "address": "000fff0001000203" }] });
        let found = json!({ "devices": [{ "ip": "192.0.2.5", "mark": "gone" }, { "ip": "192.0.2.7", "mark": "" }, { "ip": "192.0.2.9", "mac": "00:0F:FF:01:02:03", "mark": "unchecked" }] });
        let cloud = json!({ "devices": [{ "address": "192.0.2.77", "mac": "000fff010203", "state": "offline" }] });
        let r = Reach::of(rows, found, cloud);
        let of = |id: i64| r.seen([id, id + 1]).map(|s| (s.here, s.text));
        assert_eq!(of(85), Some((false, "Offline".into())));
        assert_eq!(of(87), Some((true, "Answers on the network".into())));
        assert_eq!(of(89), Some((false, "Offline in OvrC".into())), "the same MAC address, written another way");
        assert_eq!(of(91), None);
        assert_eq!(of(93), None, "a Zigbee device is on no network list");
        assert!(r.never([91, 92]) && !r.never([85, 86]));
    }
    #[test]
    fn a_camera_that_moved_comes_first_and_then_what_could_be_it() {
        let devices = json!({ "devices": [{ "id": 1, "ip": "192.0.2.30", "name": "Gate", "maker": "Luma", "model": "LUM-1", "kind": "camera" }, { "id": 2, "ip": "192.0.2.31", "name": "", "maker": "Axis", "kind": "camera" }, { "id": 3, "ip": "192.0.2.32", "kind": "camera" }, { "id": 4, "ip": "192.0.2.33", "kind": "tv" }] });
        let check = json!({ "lines": [{ "device_id": 105, "result": "moved", "now": "192.0.2.30", "row": 1, "maybe": [] }], "extra": [2, 4] });
        let p = Places::of(&check, &devices, 105, "192.0.2.20");
        assert_eq!(p.list, [Could { ip: "192.0.2.30".into(), words: "Gate, Luma, LUM-1".into(), same: true }, Could { ip: "192.0.2.31".into(), words: "Axis".into(), same: false }], "3 belongs to another line, 4 is a TV");
    }
}
