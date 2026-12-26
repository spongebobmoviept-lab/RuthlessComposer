//! What OvrC knows about the house of the open project, for the device list: which of the found devices it has, and what
//! it calls them. The MAC address says which one is which. Signed out, or without a project: nothing is known, and then
//! nothing is said, also not "no".
use area::{Cx, Value, json};
use std::sync::Arc;

/// One device in OvrC.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct There { pub id: String, pub name: String, pub kind: String, pub mac: String, pub address: String, /** One of OvrC's own, and not something its hub only saw. */ pub own: bool }
#[derive(Default)]
pub struct Known { all: Vec<There>, /** The customer, or else the location. */ pub house: String, /** Its number there. */ pub location: String, /** OvrC has this house, so "not in OvrC" means something. */ pub ready: bool, from: Option<Arc<Value>> }

impl Known {
    /// Call it in every frame.
    pub fn poll(&mut self, cx: &Cx) {
        if !cx.ops.is_connected() || !cx.ops.has("ovrc") { if self.ready { *self = Known::default() } return }
        let Some(v) = cx.ops.read::<Value>("ovrc", "house", json!({})).value else { return };
        if self.from.as_ref().is_some_and(|f| Arc::ptr_eq(f, &v)) { return }
        *self = Known { from: Some(v.clone()), ..Known::read(&v) };
    }
    fn read(v: &Value) -> Known {
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let ready = v["signed_in"] != false && v["found"].is_object();
        let rows = |k: &str, own: bool| v[k].as_array().into_iter().flatten().map(|d| There { id: s(d, "id"), name: s(d, "name"), kind: s(d, "kind"), mac: s(d, "mac"), address: s(d, "address"), own }).collect::<Vec<_>>();
        let house = [s(&v["customer"], "name"), s(&v["place"], "name")].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
        Known { all: if ready { [rows("devices", true), rows("seen", false)].concat() } else { vec![] }, house, location: s(&v["found"], "location"), ready, from: None }
    }
    /// This one, when OvrC has it as its own.
    pub fn of(&self, mac: &str) -> Option<&There> { self.any(mac).filter(|t| t.own) }
    fn any(&self, mac: &str) -> Option<&There> { self.all.iter().filter(|_| !mac.is_empty()).find(|t| same_mac(&t.mac, mac)) }
    /// What OvrC calls it, also when its hub only saw it.
    pub fn name(&self, mac: &str) -> &str { self.any(mac).map_or("", |t| &t.name) }
    /// Its own gear of this kind: `SWITCH`, `WATTBOX`, `ROUTER_HUB`.
    pub fn gear<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a There> { self.all.iter().filter(move |t| t.own && t.kind == kind) }
}

/// The same address, however it is written.
pub fn same_mac(a: &str, b: &str) -> bool {
    let bare = |s: &str| s.chars().filter(char::is_ascii_hexdigit).map(|c| c.to_ascii_lowercase()).collect::<String>();
    let a = bare(a);
    a.len() == 12 && a == bare(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_device_is_known_by_its_mac_address() {
        let v = json!({ "signed_in": true, "found": { "location": "l" }, "customer": { "name": "Example House" }, "devices": [{ "id": "a", "name": "Rack Switch", "kind": "SWITCH", "mac": "d46a91000001", "address": "10.77.0.2" }], "seen": [{ "id": "b", "name": "tv-1", "kind": "OTHER", "mac": "D4:6A:91:00:00:02" }] });
        let k = Known::read(&v);
        assert_eq!((k.of("D4:6A:91:00:00:01").map(|t| t.name.as_str()), k.of("D4:6A:91:00:00:02"), k.of("")), (Some("Rack Switch"), None, None));
        assert_eq!((k.name("d4:6a:91:00:00:02"), k.house.as_str(), k.gear("SWITCH").count()), ("tv-1", "Example House", 1));
        // Signed out: it is not known, which is not the same as "not there".
        assert!(!Known::read(&json!({ "signed_in": false, "found": null })).ready);
    }
}
