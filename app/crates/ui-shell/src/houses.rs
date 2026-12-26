//! What OvrC knows about the dealer's houses, for the start page, the status bar, Find Anything and the settings. The tab
//! OvrC reads far more, for itself; here it is only: whose house is this. OvrC is asked seldom, and the answers lie where every
//! page finds them (`ovrc/this_house`, `ovrc/customers`). Nothing here changes anything there.
use crate::{Parts, desk};
use area::{Cx, Msg, Value, json};
use kit::{Icon, colors};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// So long an answer of OvrC is good here, and so long nothing is asked again after it gave none.
const GOOD: Duration = Duration::from_secs(30 * 60);
const REST: Duration = Duration::from_secs(5 * 60);

/// A location of a customer.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct House { pub customer_id: String, pub location_id: String, pub customer: String, pub place: String, pub address: String, /** The id of its registered controller, like `control4_ea1_000FFF000000`. Empty: OvrC names none. */ pub controller: String }
impl House {
    pub fn called(&self) -> String { both(&self.customer, &self.place) }
}
/// "Smith, Main House"; one of them when the other says the same or nothing.
fn both(customer: &str, place: &str) -> String {
    match (customer.trim(), place.trim()) { (c, "") => c.into(), ("", p) => p.into(), (c, p) if kit::same_name(c, p) => p.into(), (c, p) => format!("{c}, {p}") }
}
/// The MAC address at the end of a controller's id or of the name it has on the network: `control4_ea1_000FFF000000`.
pub(crate) fn mac_in(name: &str) -> Option<String> {
    let m = name.trim().rsplit(['_', '-']).next()?.split('.').next()?;
    (m.len() == 12 && m.bytes().all(|b| b.is_ascii_hexdigit())).then(|| m.to_ascii_uppercase())
}
/// An id that a remote connection takes, as `Add one by its id` shows it.
pub(crate) fn is_id(id: &str) -> bool { id.to_ascii_lowercase().starts_with("control4_") && mac_in(id).is_some() }

/// Where the house of the open system stands in OvrC.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Here { /** Nobody is signed in to OvrC. */ Out, /** Signed in, and no system is open. */ Closed, Asking, /** Customer and location. */ Found(String), /** In more than one place. */ Several, /** Every location was looked through: it is not there. */ Missing, /** Not found among those with a name like the project's. */ Unsure, /** OvrC did not answer. */ Silent }

#[derive(Default)]
pub(crate) struct Ovrc { no: HashMap<&'static str, Instant>, made: Option<(usize, usize)>, list: Arc<Vec<House>> }

impl Parts {
    /// Does this program have the tab OvrC?
    pub(crate) fn has_ovrc(cx: &Cx) -> bool { cx.shared.pages.iter().any(|p| p.key == "ovrc") && cx.ops.has("ovrc") }
    /// Read once and kept, not read again after every change of anything. After an answer that did not come it is left
    /// alone for a while.
    fn ask_ovrc(&mut self, cx: &Cx, op: &'static str) -> Result<Option<Arc<Value>>, ()> {
        if let Some((v, age)) = cx.ops.known::<Value>("ovrc", op, &json!({})) && age.is_some_and(|a| a < GOOD) { return Ok(Some(v)) }
        if self.ovrc.no.get(op).is_some_and(|t| t.elapsed() < REST) { return Err(()) }
        let r = cx.read("ovrc", op, json!({}));
        if r.error.is_some() && !r.busy { self.ovrc.no.insert(op, Instant::now()); return Err(()) }
        Ok(r.value)
    }
    /// Is somebody signed in to OvrC? `None`: not known yet, or there is no OvrC here.
    pub(crate) fn ovrc_user(&mut self, cx: &Cx) -> Option<Option<String>> {
        if !Self::has_ovrc(cx) { return None }
        let v = cx.read("ovrc", "status", json!({})).value?;
        let on = v["signed_in"] == true;
        if !on { self.ovrc.no.clear() }
        Some(on.then(|| v["user"].as_str().unwrap_or("").to_string()))
    }
    /// Every house OvrC shows this dealer. Empty when nobody is signed in, and in Demo Mode, which would not know the names.
    pub(crate) fn houses(&mut self, cx: &Cx) -> Arc<Vec<House>> {
        if self.desk.get().keep.demo || !matches!(self.ovrc_user(cx), Some(Some(_))) { return Arc::default() }
        let (c, a) = (self.ask_ovrc(cx, "customers").ok().flatten(), self.ask_ovrc(cx, "account_list").ok().flatten());
        let key = (c.as_ref().map_or(0, |v| Arc::as_ptr(v) as usize), a.as_ref().map_or(0, |v| Arc::as_ptr(v) as usize));
        if self.ovrc.made != Some(key) { self.ovrc.made = Some(key); self.ovrc.list = Arc::new(listed(c.as_deref().unwrap_or(&Value::Null), a.as_deref().unwrap_or(&Value::Null))) }
        self.ovrc.list.clone()
    }
    /// The house of the open system. Asked once when it opens, as soon as its project has a name.
    pub(crate) fn here(&mut self, cx: &Cx) -> Option<Here> {
        if self.ovrc_user(cx)?.is_none() { return Some(Here::Out) }
        if !Self::connected(cx) { return Some(Here::Closed) }
        if cx.shared.project.is_empty() { return Some(Here::Asking) }
        let v = match self.ask_ovrc(cx, "this_house") { Err(()) => return Some(Here::Silent), Ok(None) => return Some(Here::Asking), Ok(Some(v)) => v };
        let n = &v["found"]["names"];
        let name = both(n["customer"].as_str().unwrap_or(""), n["location"].as_str().unwrap_or(""));
        Some(if !v["found"].is_null() { Here::Found(if name.is_empty() || self.desk.get().keep.demo { "In OvrC".into() } else { name }) }
            else if v["several"].as_array().is_some_and(|s| !s.is_empty()) { Here::Several }
            else if v["of"].as_u64().is_some_and(|of| v["looked"].as_u64().unwrap_or(0) >= of) { Here::Missing } else { Here::Unsure })
    }
    /// The id of the controller that is open, when OvrC's part of the program read it.
    pub(crate) fn open_id(&self, cx: &Cx) -> Option<String> {
        if !Self::connected(cx) || !Self::has_ovrc(cx) { return None }
        let v = cx.ops.known::<Value>("ovrc", "this_house", &json!({}))?.0;
        v["controller"]["name"].as_str().filter(|n| is_id(n)).map(str::to_string)
    }
    /// The chip of the status bar: whose house this is, and one click to it.
    pub(crate) fn house_chip(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let c = colors();
        let Some(h) = self.here(cx) else { return };
        let (text, ink, tip) = match &h {
            Here::Out => ("OvrC: not signed in".to_string(), c.muted, "OvrC knows your customers, their addresses and their devices. Click to sign in".to_string()),
            Here::Closed => ("OvrC".into(), c.muted, "Signed in to OvrC. Click for your customers".into()),
            Here::Asking => ("OvrC".into(), c.muted, "Asking OvrC whose house this is".into()),
            Here::Found(n) => (crate::start::short(n), c.text, format!("OvrC has this house as: {n}\nFound by its controller. Click to see it there")),
            Here::Several => ("OvrC: more than one".into(), c.warn, "OvrC has this controller in more than one location. Click to look".into()),
            Here::Missing => ("Not in OvrC".into(), c.muted, "OvrC does not have the controller of this system in any of your locations. Click to add it there".into()),
            Here::Unsure => ("OvrC: not found yet".into(), c.muted, "None of the locations with a name like this project has its controller. Click to look through all of them".into()),
            Here::Silent => ("OvrC".into(), c.muted, "OvrC did not answer. Click to try there".into()),
        };
        if crate::chip(ui, Icon::Site, &text, ink, &tip).clicked() {
            self.window = None;
            cx.publish(Msg::Show("ovrc"));
            if !matches!(h, Here::Out | Here::Closed) { cx.publish(Msg::Other { to: "ovrc", what: "this_house", data: json!({}) }) }
        }
    }
    /// Show a house in the tab OvrC.
    pub(crate) fn show_house(&mut self, h: &House, cx: &mut Cx) {
        self.window = None;
        cx.publish(Msg::Show("ovrc"));
        cx.publish(Msg::Other { to: "ovrc", what: "open", data: json!({ "customer": h.customer_id, "location": h.location_id }) });
    }
    /// A remote system that has no name yet gets the one OvrC has, until it is opened and says its own.
    pub(crate) fn name_remotes(&mut self, houses: &[House]) {
        let mut d = self.desk.get();
        let new: Vec<(String, String)> = d.keep.remote.iter().filter(|r| r.name.is_empty()).filter_map(|r| houses.iter().find(|h| h.controller.eq_ignore_ascii_case(&r.id)).map(|h| (r.id.clone(), h.called()))).collect();
        for (id, name) in new { d.name_remote(&id, &name) }
    }
}
/// The customers' locations, each with the controller that the list of Control4 accounts names for it.
fn listed(customers: &Value, accounts: &Value) -> Vec<House> {
    let s = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let rows = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out: Vec<House> = rows(&customers["customers"]).iter().flat_map(|c| rows(&c["locations"]).into_iter().map(|l| House { customer_id: s(&c["id"]), location_id: s(&l["id"]), customer: s(&c["name"]), place: s(&l["name"]), address: s(&l["address"]), controller: String::new() }).collect::<Vec<_>>()).collect();
    for a in rows(&accounts["accounts"]) {
        let (id, place) = (s(&a["controller"]), s(&a["location"]["id"]));
        if !is_id(&id) || place.is_empty() { continue }
        match out.iter_mut().find(|h| h.location_id == place) { Some(h) => h.controller = id, None => out.push(House { customer_id: s(&a["customer"]), location_id: place, customer: s(&a["name"]), place: s(&a["location"]["name"]), address: String::new(), controller: id }) }
    }
    out.sort_by_key(|h| h.called().to_lowercase());
    out
}
/// Whose controller this is, by the MAC address in its name.
pub(crate) fn whose<'a>(houses: &'a [House], name: &str) -> Option<&'a House> { let m = mac_in(name)?; houses.iter().find(|h| mac_in(&h.controller).as_deref() == Some(&m)) }
/// The house OvrC has under the name of a system of the list. Only when exactly one fits: two of one name are no answer.
pub(crate) fn named<'a>(houses: &'a [House], s: &desk::System) -> Option<&'a House> {
    let mut all = houses.iter().filter(|h| [&h.place, &h.customer, &h.called()].into_iter().any(|n| kit::same_name(n, &s.name)));
    let one = all.next()?;
    all.next().is_none().then_some(one)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_controller_is_known_by_the_end_of_its_name() {
        assert_eq!(mac_in("control4_ea1_000fff000000").as_deref(), Some("000FFF000000"));
        assert_eq!(mac_in("ea1-000FFF000000.local").as_deref(), Some("000FFF000000"));
        assert!(mac_in("shop.local").is_none() && mac_in("192.0.2.10").is_none() && !is_id("ea1-000FFF000000") && is_id("control4_ea1_000FFF000000"));
    }
    #[test]
    fn a_house_has_its_customer_and_its_controller() {
        let c = json!({ "customers": [{ "id": "c1", "name": "Miller", "locations": [{ "id": "l1", "name": "Lake Cabin", "address": "1 Shore Rd" }, { "id": "l2", "name": "Miller", "address": "" }] }] });
        let a = json!({ "accounts": [{ "name": "Lake", "customer": "c1", "location": { "id": "l1", "name": "Lake Cabin" }, "controller": "control4_ea1_000FFF000000" }, { "name": "No box", "location": { "id": "l2" }, "controller": null }] });
        let v = listed(&c, &a);
        assert_eq!(v.iter().map(House::called).collect::<Vec<_>>(), ["Miller", "Miller, Lake Cabin"]);
        assert_eq!(whose(&v, "ea1-000fff000000").unwrap().place, "Lake Cabin");
        let s = |n: &str| desk::System { name: n.into(), ..Default::default() };
        assert_eq!(named(&v, &s("lake cabin")).unwrap().location_id, "l1");
        // "Miller" is the name of both.
        assert!(named(&v, &s("Miller")).is_none() && named(&v, &s("")).is_none());
    }
}
