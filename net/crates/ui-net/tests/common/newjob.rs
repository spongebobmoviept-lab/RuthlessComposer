//! The made-up part of OvrC for "New customer..." and the road back: what each change does to the customers and controllers of `ovrc.rs`.
//! The ops and shapes are those of engine-takeover.md and engine-newjob.md. Nobody is asked, and every name is made up.
use super::{id, now, question};
use area::{AreaError, AreaResult, Value, json};
use std::collections::{HashMap, HashSet};

/// The controllers that can be looked up. Each is another case.
#[allow(dead_code)]
pub mod mac {
    pub const FREE: &str = "00:0F:FF:10:00:10";
    pub const BUTTON: &str = "00:0F:FF:AA:00:01";
    pub const SOMEONE: &str = "00:0F:FF:AA:00:02";
    pub const INVENTORY: &str = "00:0F:FF:AA:00:03";
    pub const HUB: &str = "00:0F:FF:AA:00:05";
    pub const YOURS: &str = "00:0F:FF:AA:00:04";
}
const CUSTOMER: u32 = 5;
pub const PLACE: u32 = 0x51;
pub const BOX: u32 = 0x501;

#[derive(Default)]
pub struct Job { customer: String, places: Vec<(u32, u32, String, String)>, claimed: Option<String>, director: bool, registered: HashMap<String, bool>, sent: HashSet<String>, account: HashMap<String, String>, invited: Option<String>, gone: HashSet<String>, at: HashMap<String, Value>, moved: HashMap<String, String>, /** What was changed about the customers, by id. */ people: HashMap<String, Value>, deleted: HashSet<String> }

fn t<'a>(a: &'a Value, k: &str) -> &'a str { a[k].as_str().unwrap_or("") }
fn state(is: &str, says: &str) -> Value { json!({ "is": is, "says": says, "from": "OvrC", "at": now() - 4000 }) }
/// A question with what was asked in it, so that the yes knows what to do.
pub fn ask(n: &str, op: &str, a: &Value, name: &str, says: String, typed: bool, warnings: &[&str]) -> Value {
    let mut q = question(n, op, a, name, &says, typed);
    (q["warnings"], q["location"], q["args"]) = (json!(warnings), a["location"].clone(), a.clone());
    q
}
fn no(code: &str, text: &str) -> AreaResult { Err(AreaError::new(409, code, text)) }

impl Job {
    pub fn customers(&self, mut all: Value) -> Value {
        for c in all["customers"].as_array_mut().unwrap() {
            if let Some(n) = self.people.get(t(c, "id")).map(|p| t(p, "display")).filter(|n| !n.is_empty()) { c["name"] = json!(n) }
            c["shared"] = json!(c["id"] == id(4));
        }
        for (i, customer, name, address) in &self.places {
            let l = json!({ "id": id(*i), "name": name, "address": address, "offline": 0 });
            let list = all["customers"].as_array_mut().unwrap();
            match list.iter_mut().find(|c| c["id"] == id(*customer)) { Some(c) => c["locations"].as_array_mut().unwrap().push(l), None => list.push(json!({ "id": id(*customer), "name": self.customer, "online": 0, "offline": 0, "locations": [l] })) }
        }
        let list = all["customers"].as_array_mut().unwrap();
        for c in list.iter_mut() { for l in c["locations"].as_array_mut().unwrap() { if let Some(n) = self.at.get(t(l, "id")).map(|p| t(p, "name")).filter(|n| !n.is_empty()) { l["name"] = json!(n) } } c["locations"].as_array_mut().unwrap().retain(|l| !self.deleted.contains(t(l, "id"))) }
        list.retain(|c| !self.deleted.contains(t(c, "id")));
        all
    }
    /// The controllers of a location, after everything that was done here.
    pub fn controllers(&self, location: &str, mut all: Vec<Value>) -> Vec<Value> {
        if self.claimed.as_deref() == Some(location) {
            let up = self.director;
            all.push(json!({ "id": id(BOX), "name": "Hill Controller", "model": "CORE 1", "address": "192.0.2.51", "version": "3.4.3", "role": "primary", "online": state("yes", "Connected"), "director": state(if up { "yes" } else { "no" }, if up { "Running" } else { "Disabled" }),
                "project": if up { state("no", "No project") } else { state("unknown", "Director is off, so nobody can tell") }, "registered": state("no", "Not registered"), "believes": state("no", "No"), "disagree": Value::Null, "this_one": false }));
        }
        all.retain(|c| !self.gone.contains(t(c, "id")));
        for c in &mut all { if let Some(r) = self.registered.get(t(c, "id")) { c["registered"] = state(if *r { "yes" } else { "no" }, "") } }
        all
    }
    pub fn account(&self, device: &str) -> Option<String> { self.account.get(device).cloned() }
    pub fn state(&mut self, device: &str) -> Option<Value> {
        if self.sent.remove(device) { self.registered.insert(device.into(), true); }
        self.registered.get(device).map(|r| json!({ "sent_at": now(), "registered": state(if *r { "yes" } else { "no" }, ""), "done": r, "says": Value::Null }))
    }
    pub fn person(&self, a: &Value) -> Value {
        let mut p = json!({ "at": now(), "first": "Lake", "last": "House", "business": "", "display": "Lake House", "email": "lake@example.com", "phone": "555-0100", "customer": { "id": a["customer"] }, "locations": [], "shared": false });
        for (k, v) in self.people.get(t(a, "customer")).and_then(Value::as_object).into_iter().flatten() { p[k.as_str()] = v.clone() }
        p
    }
    /// The address of a location: whole, unless it was made here without a place on the map.
    pub fn details(&self, a: &Value) -> Value {
        let p = self.at.get(t(a, "location")).cloned().unwrap_or(json!({ "address1": "8 Birch Street", "city": "Exampleton", "state": "IL", "postal": "00000", "country": "United States", "country_code": "US", "timezone": "America/Chicago", "lat": 41.88, "lng": -87.63, "commercial": false, "notify": false }));
        let missing: Vec<&str> = if p["lat"].is_null() { vec!["map"] } else { vec![] };
        json!({ "at": now(), "location": { "id": a["location"] }, "place": p, "missing": missing, "whole": missing.is_empty() })
    }
    pub fn director(&mut self) -> Value { self.director = true; json!({ "at": now(), "on": true, "word": "connected", "says": "The Director is running." }) }
    pub fn hub_find(&self, a: &Value) -> AreaResult {
        let one = |whose: &str, ways: Value, says: &str| Ok(json!({ "mac": a["mac"], "device": id(BOX), "name": "", "model": "CORE 1", "kind": "CONTROL4", "controller": true, "can_move": null, "why_not": null, "pro": true, "whose": whose, "where": Value::Null, "ways": ways, "attempt": "try-1", "timeout": 300, "other": [], "says": says }));
        match t(a, "mac") {
            mac::HUB => one("free", json!(["number"]), "Nobody has claimed this device in OvrC.").map(|mut v| { (v["kind"], v["controller"], v["model"]) = (json!("HUB"), json!(false), json!("EX-300")); v }),
            mac::FREE => one("free", json!(["number"]), "Nobody has claimed this controller in OvrC."),
            mac::BUTTON => one("free", json!(["button"]), "Nobody has claimed this controller in OvrC."),
            mac::INVENTORY => one("inventory", json!([]), "This controller is in your own inventory."),
            mac::SOMEONE => one("someone_else", json!([]), "Another dealer has this controller in OvrC."),
            mac::YOURS => one("yours", json!([]), "This controller is in your location Maple Lane."),
            _ => Err(AreaError::new(404, "not_found", "OvrC does not know this MAC address. Look at the label again. A new controller shows up some minutes after it is on the internet.")),
        }
    }
    pub fn handoff(&self, a: &Value) -> Value {
        let (status, can) = if t(a, "location") == id(0x21) { ("COMPLETE", json!([])) } else if self.invited.is_some() { ("PENDING", json!(["cancel"])) } else { ("NOT_SENT", json!(["send"])) };
        json!({ "status": status, "kind": "OWNER", "ready": true, "can": can, "says": "", "reason": null, "email": self.invited, "customer_email": "owner@example.com", "fields": [], "location": { "id": a["location"] } })
    }
    /// What the op asks, or why it does not.
    pub fn asks(&self, op: &str, n: &str, a: &Value, name: &str) -> Result<Value, AreaError> {
        let p = &a["place"];
        Ok(match op {
            "customer_new" => {
                let mut w = vec![];
                if p["lat"].is_null() { w.push("Missing: the place on the map. Registering a Control4 controller there needs it.") }
                if !a["email"].is_null() { w.push("It is not known whether OvrC sends him a mail now.") }
                ask(n, op, a, "", format!("Make the customer \"{} {}\" with the location \"{}\", {}, {}?", t(a, "first"), t(a, "last"), t(p, "name"), t(p, "address1"), t(p, "city")), false, &w)
            }
            "location_new" => ask(n, op, a, "", format!("Make the location \"{}\", {}, {}?", t(p, "name"), t(p, "address1"), t(p, "city")), false, &[]),
            "location_change" => ask(n, op, a, "", format!("Change the location? Place on the map: {}, {}.", p["lat"], p["lng"]), false, &[]),
            "hub_claim" => ask(n, op, a, "", "Add the CORE 1 to this location? Then it is claimed by your company.".into(), false, &[]),
            "customer_change" => ask(n, op, a, "", format!("Change the customer? Phone: \"555-0100\" becomes \"{}\".", t(a, "phone")), false, &[]),
            "customer_delete" => { let _ = name; ask(n, op, a, "Birch Corner", "Delete the customer \"Birch Corner\"? It cannot be brought back.".into(), true, &[]) }
            "location_delete" => ask(n, op, a, "Barn", "Delete the location \"Barn\"? There is no device in it. It cannot be brought back.".into(), true, &[]),
            "director_on" => ask(n, op, a, name, format!("Switch the Director on, on \"{name}\"? The controller then works as the main one of this house. A project on it is not cleared by this."), false, &["Nobody has seen this work yet. An EA-1 with OS 3.4.3 refused it. If it is refused, nothing has changed."]),
            "register_new" => ask(n, op, a, name, format!("Create a new Control4 account in the name of \"{}\" and register \"{name}\" to it? You hold the account until you hand it over. The project on the controller is not touched.", self.customer), false, &["First time from this program. If this fails, nothing is lost: register it on OvrC's own page."]),
            "handoff_send" => ask(n, op, a, t(a, "email"), format!("Send the invitation to {}? The owner gets one mail, chooses a password, and then the Control4 account is his.", t(a, "email")), false, &[]),
            "handoff_cancel" => ask(n, op, a, "", "Withdraw the invitation? The link in the mail does not work any more after that.".into(), false, &[]),
            "unregister" if self.invited.is_some() && t(a, "location") == id(PLACE) => return no("invited", "The owner is invited and has not answered. Withdraw the invitation first, then unregister.").map(|_| Value::Null),
            "unregister" => ask(n, op, a, name, format!("Take \"{name}\" off its Control4 account? Remote access stops for everybody until it is registered again: for you, and for the customer's app when he is not at home. At home everything goes on working. The programming stays on the controller."), true, &["There is no backup of this controller from the last hour. You can make one first: Tools > Backup and Restore."]),
            "account_move" => ask(n, op, a, name, format!("Take \"{name}\" off the Control4 account \"Sample Family\" and at once register it to \"Lake House Holding\"? Remote access stops with the first step, for you and for the customer, and comes back when the second has worked. The project stays as it is."), true, &[]),
            "device_move" => ask(n, op, a, name, if a["location"].is_null() { format!("Take \"{name}\" out of its location?") } else { format!("Move \"{name}\" to the other location?") }, true, &[]),
            _ => unreachable!("{op}"),
        })
    }
    /// The person said yes.
    pub fn did(&mut self, q: &Value) -> Option<AreaResult> {
        let (a, device, location) = (&q["args"], t(&q["args"], "device").to_string(), t(&q["args"], "location").to_string());
        let mut out = json!({ "sent": true, "clear": true, "done": true, "note": Value::Null });
        let says = match t(q, "op") {
            op @ ("customer_new" | "location_new") => {
                let p = &a["place"];
                let customer = if op == "customer_new" { self.customer = format!("{} {}", t(a, "first"), t(a, "last")); CUSTOMER } else { (1..9).find(|n| id(*n) == t(a, "customer")).unwrap() };
                let i = PLACE + self.places.len() as u32;
                self.at.insert(id(i), p.clone());
                self.places.push((i, customer, t(p, "name").into(), format!("{}, {}", t(p, "address1"), t(p, "city"))));
                (out["customer"], out["location"]) = (json!({ "id": id(customer), "name": self.customer }), json!({ "id": id(i), "name": p["name"] }));
                "Done. OvrC shows it on your list."
            }
            "hub_claim" => { self.claimed = Some(location); "Done. The controller is in the location." }
            "customer_change" => { let p = self.people.entry(t(a, "customer").into()).or_insert(json!({})); for (k, v) in a.as_object().unwrap() { if k != "customer" { p[k.as_str()] = v.clone() } } "Done. OvrC shows it." }
            "customer_delete" => { self.deleted.insert(t(a, "customer").into()); "Done. It is not on your list any more." }
            "location_delete" => { self.deleted.insert(location); "Done. It is not on your list any more." }
            "location_change" => { let p = self.at.entry(location).or_insert(json!({})); for (k, v) in a["place"].as_object().unwrap() { p[k.as_str()] = v.clone() } "Done. OvrC shows the new address." }
            "director_on" => { out["done"] = Value::Null; "OvrC took it. The Director can take some minutes to start." }
            "register_new" => { self.sent.insert(device.clone()); self.account.insert(device, self.customer.clone()); out["done"] = Value::Null; "Sent." }
            "account_move" => { self.registered.insert(device.clone(), false); self.sent.insert(device.clone()); self.account.insert(device, "Lake House Holding".into()); out["done"] = Value::Null; "Sent." }
            "handoff_send" => { self.invited = Some(t(a, "email").into()); "The invitation is on its way. OvrC shows it as sent." }
            "handoff_cancel" => { self.invited = None; "Done. The invitation is withdrawn." }
            "unregister" => { self.registered.insert(device, false); "Done. The controller is not registered any more." }
            "device_move" => { self.gone.insert(device.clone()); self.moved.insert(device, location.clone()); if location.is_empty() { "Done. It is in your inventory now." } else { "Done. It is in the other location now." } }
            _ => return None,
        };
        out["says"] = json!(says);
        Some(Ok(out))
    }
}
