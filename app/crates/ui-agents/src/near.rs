//! What the last scan of the network and OvrC know about the intercom: whether a device answers, where a door station of
//! another maker is, and that it got another address. Nothing here asks a device; the scan and the list are there already.
use crate::work::{i, list, s};
use area::{Cx, Value, json};
use std::sync::Arc;

#[derive(Default)]
pub struct Near { rows: Option<Arc<Value>>, found: Option<Arc<Value>>, cloud: Option<Arc<Value>> }
fn of<'a>(v: &'a Option<Arc<Value>>, k: &str) -> &'a [Value] { v.as_deref().map_or(&[], |v| list(v, k)) }
fn address(t: &str) -> Option<&str> { let t = t.trim(); t.parse::<std::net::Ipv4Addr>().is_ok().then_some(t) }
/// "gate@192.168.1.20": the user name and the address, without a port.
pub fn parts(sip: &str) -> (&str, &str) { let (n, a) = sip.trim().trim_start_matches("sip:").split_once('@').unwrap_or(("", sip.trim())); (n, a.split(':').next().unwrap_or(a)) }

impl Near {
    pub fn read(cx: &Cx) -> Near {
        let get = |area: &str, op: &str| if cx.ops.has(area) { cx.ops.read::<Value>(area, op, json!({})).value } else { None };
        Near { rows: get("connections", "network"), found: get("net", "devices"), cloud: get("ovrc", "house") }
    }
    /// The address of a device of the project, as Connections has it.
    pub fn ip(&self, device: i64) -> Option<&str> { of(&self.rows, "rows").iter().filter(|r| i(r, "device_id") == device && r["identified"] != false).find_map(|r| address(s(r, "ip")).or_else(|| address(s(r, "address")))) }
    /// Who says whether it answers, in words: the scan of this computer first.
    pub fn says(&self, ip: &str) -> Option<(bool, &'static str)> {
        let scan = of(&self.found, "devices").iter().find(|d| s(d, "ip") == ip || list(d, "also").iter().any(|a| a == ip)).map(|d| s(d, "mark"));
        match scan { Some("gone") => return Some((false, "did not answer the last scan")), Some("unchecked") | None => {} Some(_) => return Some((true, "answers on the network")) }
        match of(&self.cloud, "devices").iter().find(|d| s(d, "address") == ip).map(|d| s(d, "state"))? { "online" => Some((true, "online in OvrC")), "offline" => Some((false, "offline in OvrC")), _ => None }
    }
    /// The devices of the last scan that a call could go to: door stations, phones and cameras first, then the others.
    pub fn found(&self) -> Vec<(&str, String)> {
        let mut all: Vec<&Value> = of(&self.found, "devices").iter().filter(|d| address(s(d, "ip")).is_some() && s(d, "mark") != "gone").collect();
        all.sort_by_key(|d| match s(d, "kind") { "doorstation" => 0, "phone" => 1, "camera" => 2, _ => 3 });
        all.into_iter().map(|d| { let w: Vec<&str> = [s(d, "name"), s(d, "maker"), s(d, "model")].into_iter().filter(|t| !t.is_empty()).collect(); (s(d, "ip"), if w.is_empty() { "No name".into() } else { w.join(", ") }) }).collect()
    }
}
/// Where the device is now, when the scan found it at another address than `ip`.
pub fn moved(cx: &Cx, id: i64, name: &str, ip: &str) -> Option<String> {
    if !cx.ops.has("net") || address(ip).is_none() { return None }
    let status = cx.ops.status();
    let v = cx.ops.read::<Value>("net", "project_check", json!({ "project": s(&status["director"], "name"), "entries": [{ "name": name, "address": ip, "uuid": "", "model": "", "driver": "", "device_id": id, "binding_id": 0 }] })).value?;
    list(&v, "lines").iter().find(|l| i(l, "device_id") == id && s(l, "result") == "moved").map(|l| s(l, "now").to_string()).filter(|n| !n.is_empty() && n != ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_scan_is_asked_before_ovrc() {
        let n = Near {
            rows: Some(Arc::new(json!({ "rows": [{ "device_id": 70, "address": "192.0.2.7" }, { "device_id": 71, "identified": false, "address": "" }] }))),
            found: Some(Arc::new(json!({ "devices": [{ "ip": "192.0.2.7", "mark": "gone" }, { "ip": "192.0.2.8", "mark": "", "name": "Switch" }, { "ip": "192.0.2.9", "mark": "", "kind": "doorstation", "maker": "2N" }] }))),
            cloud: Some(Arc::new(json!({ "devices": [{ "address": "192.0.2.7", "state": "online" }, { "address": "192.0.2.5", "state": "offline" }] }))),
        };
        assert_eq!((n.ip(70), n.ip(71)), (Some("192.0.2.7"), None));
        assert_eq!((n.says("192.0.2.7"), n.says("192.0.2.5"), n.says("192.0.2.6")), (Some((false, "did not answer the last scan")), Some((false, "offline in OvrC")), None));
        assert_eq!(n.found(), [("192.0.2.9", "2N".to_string()), ("192.0.2.8", "Switch".to_string())]);
        assert_eq!((parts("gate@192.0.2.9:5060"), parts("192.0.2.9")), (("gate", "192.0.2.9"), ("", "192.0.2.9")));
    }
}
