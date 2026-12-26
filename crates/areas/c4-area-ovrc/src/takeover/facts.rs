//! What OvrC knows about the house of the open project, in one answer for every page of the program, and where the project says
//! something else. Only reads, and what was read a moment ago is not asked for again.

use super::details::{person_of, person_told};
use crate::way::Tries;
use crate::wire::{Call, Id};
use crate::{soft, Desk};
use c4_ctx::{json, AreaResult, Args, Value};

/// How long the record of a location is good for a page that only shows it.
const RECORD_TTL: u64 = 300;
/// The same house: a pin on the roof and one in the street are not two places.
const NEAR_KM: f64 = 1.0;

/// Kilometres between two places on the map.
fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la, lb) = (a.0.to_radians(), b.0.to_radians());
    let h = ((lb - la) / 2.0).sin().powi(2) + la.cos() * lb.cos() * ((b.1 - a.1).to_radians() / 2.0).sin().powi(2);
    12742.0 * h.sqrt().min(1.0).asin()
}
fn plain(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}
/// The part of a US postal code that names the town: 33556-1234 is 33556.
fn postal(s: &str) -> String {
    let p = plain(s);
    if p.len() == 9 && p.bytes().all(|b| b.is_ascii_digit()) { p[..5].into() } else { p }
}

/// The name of a time zone that is given by its number in the list; empty when the list does not have it.
fn named_zone(all: &Value, key: &str) -> String {
    all["timezones"].as_array().into_iter().flatten().find(|z| z["key"] == key).and_then(|z| z["id"].as_str()).filter(|n| n.contains('/')).unwrap_or("").to_string()
}

/// What both sides say. `same` is null when one of them says nothing.
fn facts(project: &Value, place: &Value) -> Vec<Value> {
    let t = |v: &Value, k: &str| match &v[k] { Value::String(s) => s.trim().to_string(), Value::Number(n) => n.to_string(), _ => String::new() };
    let mut out = Vec::new();
    for (key, name, mine, theirs, by) in [
        ("city", "City", "city_name", "city", plain as fn(&str) -> String),
        ("postal", "ZIP code", "zipcode", "postal", postal),
        ("country", "Country", "country_code", "country_code", plain),
        ("timezone", "Timezone", "timezone", "timezone", plain),
    ] {
        // OvrC writes a dash for "nothing".
        let (a, b) = (t(project, mine), Some(t(place, theirs)).filter(|s| s != "-").unwrap_or_default());
        let same = (!a.is_empty() && !b.is_empty()).then(|| by(&a) == by(&b));
        out.push(json!({ "key": key, "name": name, "project": a, "ovrc": b, "same": same }));
    }
    let at = |v: &Value, a: &str, b: &str| Some((t(v, a).parse::<f64>().ok()?, t(v, b).parse::<f64>().ok()?)).filter(|p| *p != (0.0, 0.0));
    let (a, b) = (at(project, "latitude", "longitude"), at(place, "lat", "lng"));
    let far = a.zip(b).map(|(a, b)| km(a, b));
    let show = |p: Option<(f64, f64)>| p.map(|p| format!("{:.6}, {:.6}", p.0, p.1)).unwrap_or_default();
    out.push(json!({ "key": "position", "name": "Latitude and longitude", "project": show(a), "ovrc": show(b), "same": far.map(|d| d <= NEAR_KM), "km": far.map(|d| (d * 10.0).round() / 10.0) }));
    out
}

/// The owner in the project beside the customer in OvrC, field by field. `same` is null when one of them says nothing.
fn owner(project: &Value, customer: &Value, address: &str) -> Vec<Value> {
    let t = |v: &Value, k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let whole = format!("{} {}", t(customer, "first"), t(customer, "last")).trim().to_string();
    [("name", "Name", if whole.is_empty() { t(customer, "display") } else { whole }), ("phone", "Phone", t(customer, "phone")), ("email", "Email", t(customer, "email")), ("address", "Address", address.to_string())]
        .into_iter()
        .map(|(key, name, theirs)| {
            let mine = t(project, key);
            let same = (!mine.is_empty() && !theirs.is_empty()).then(|| match key {
                "phone" => { let (a, b) = (digits(&mine), digits(&theirs)); a == b || a.len() >= 7 && b.len() >= 7 && (a.ends_with(&b) || b.ends_with(&a)) }
                // One is written with the state and the country, the other without: the street decides.
                "address" => { let (a, b) = (plain(&mine), plain(&theirs)); a.starts_with(&b) || b.starts_with(&a) || plain(mine.split(',').next().unwrap_or("")) == plain(theirs.split(',').next().unwrap_or("")) }
                "name" => plain(&mine) == plain(&theirs) || plain(&mine) == plain(&t(customer, "display")),
                _ => plain(&mine) == plain(&theirs),
            });
            json!({ "key": key, "name": name, "project": mine, "ovrc": theirs, "same": same })
        })
        .collect()
}

impl Desk {
    /// The op `house`. Signed out, no project, or a house OvrC does not have is an answer and no error: a page then
    /// shows what it has without it.
    pub(crate) async fn known_house(&self, a: &Args) -> AreaResult {
        let again = a.bool_or("again", false)?;
        let mut out = json!({ "signed_in": self.need_account().is_ok(), "project": false, "found": null, "several": [], "place": null, "customer": null, "facts": [], "owner": [], "devices": [], "seen": [] });
        if out["signed_in"] == false {
            return Ok(out);
        }
        let house = self.this_house(&Args::new(json!({}))).await?;
        for k in ["project", "found", "several"] {
            out[k] = house[k].clone();
        }
        let Some(l) = house["found"]["location"].as_str().and_then(|l| Id::new(l).ok()) else { return Ok(out) };
        let c = Id::new(house["found"]["customer"].as_str().unwrap_or_default())?;
        let record = soft(self.got(&format!("record:{l}"), RECORD_TTL, again, Call::Record { customer: c.clone(), location: l.clone() }, Tries::Patient).await)?;
        if let Some(p) = record.as_ref().and_then(|g| super::details::place_in(&g.v, &l)) {
            out["missing"] = json!(p.0.missing());
            out["address"] = json!(p.0.line());
            out["place"] = p.0.told();
            // A house can have its zone by the number of a list. The page needs its name; a number without one is nothing.
            let zone = out["place"]["timezone"].as_str().unwrap_or("").to_string();
            if !zone.is_empty() && !zone.contains('/') {
                let all = soft(self.timezones().await)?.unwrap_or_default();
                out["place"]["timezone"] = json!(named_zone(&all, &zone));
            }
            out["facts"] = json!(facts(&self.project_place().await, &out["place"]));
        }
        if let Some(c) = self.all_customers(again).await?.list.iter().find(|x| x.id == c.as_str()) {
            out["customer"] = person_told(&person_of(c));
            out["customer"]["id"] = json!(c.id);
            out["customer"]["shared"] = json!(c.shared);
            out["owner"] = json!(owner(&self.project_owner().await, &out["customer"], out["address"].as_str().unwrap_or("")));
        }
        if let Some(d) = soft(self.devices(&Args::new(json!({ "location": l.as_str(), "again": again }))).await)? {
            out["at"] = d["at"].clone();
            out["hub"] = d["hub"].clone();
            out["devices"] = d["devices"].clone();
            out["seen"] = d["found"].clone();
        }
        Ok(out)
    }

    /// Whom the project names as its owner: the tab System Owner of Composer's Project Properties.
    async fn project_owner(&self) -> Value {
        let mut out = json!({});
        let Ok(items) = self.ctx.items().await else { return out };
        let info = items.all().first().and_then(|p| items.element(p.id)).and_then(|e| e.child("itemdata")).and_then(|d| d.child("project_info"));
        let is = |e: &c4_ctx::c4_core::xml::Element, n: &str| e.attr("name").is_some_and(|x| x.eq_ignore_ascii_case(n));
        let Some(tab) = info.and_then(|i| i.children.iter().find(|c| c.name == "tab" && is(c, "System Owner"))) else { return out };
        for k in ["name", "address", "phone", "email"] {
            if let Some(e) = tab.children.iter().find(|c| c.name == "entry" && is(c, k)) {
                // Line ends stand in the project as words.
                out[k] = json!(e.text.replace("{CR}{LF}", ", ").replace("{LF}", ", ").replace("{CR}", ", ").trim());
            }
        }
        out
    }

    /// Where the project says the house is: the data of its first item.
    async fn project_place(&self) -> Value {
        let mut out = json!({});
        let Ok(items) = self.ctx.items().await else { return out };
        let data = items.all().first().and_then(|p| items.element(p.id)).and_then(|e| e.child("itemdata"));
        for k in ["city_name", "zipcode", "country_code", "timezone", "latitude", "longitude"] {
            if let Some(t) = data.and_then(|d| d.child_text(k)) {
                out[k] = json!(t.trim());
            }
        }
        out
    }
}

#[cfg(test)]
#[test]
fn the_owner_beside_the_customer() {
    let customer = json!({ "first": "Ann", "last": "Sample", "display": "The Lake", "phone": "555-0100", "email": "ann@example.com" });
    let by = |project: Value| owner(&project, &customer, "1 Example Street, Example, IL").into_iter().map(|f| (f["key"].as_str().unwrap().to_string(), f["same"].clone())).collect::<std::collections::HashMap<_, _>>();
    let f = by(json!({ "name": "ann sample", "phone": "+1 (312) 555-0100", "email": "ANN@example.com", "address": "1 Example Street, 00000 Example" }));
    assert!(f.values().all(|v| *v == json!(true)), "{f:?}");
    assert_eq!(by(json!({ "name": "The Lake" }))["name"], true, "the name he is shown with is his, too");
    let f = by(json!({ "name": "Ben Other", "phone": "555-0199" }));
    assert_eq!((&f["name"], &f["phone"], &f["email"], &f["address"]), (&json!(false), &json!(false), &Value::Null, &Value::Null));
}

#[cfg(test)]
#[test]
fn both_sides_beside_each_other() {
    let ovrc = json!({ "city": "Odessa", "postal": "33556-1234", "country_code": "US", "timezone": "America/New_York", "lat": 28.193912, "lng": -82.591934 });
    let by = |project: Value| facts(&project, &ovrc).into_iter().map(|f| (f["key"].as_str().unwrap().to_string(), f["same"].clone())).collect::<std::collections::HashMap<_, _>>();
    let f = by(json!({ "city_name": "odessa ", "zipcode": "33556", "country_code": "US", "timezone": "America/New_York", "latitude": "28.19", "longitude": "-82.59" }));
    assert!(f.values().all(|v| *v == json!(true)), "{f:?}");
    let f = by(json!({ "city_name": "Odessa", "zipcode": "84020", "timezone": "", "latitude": "40.52", "longitude": "-111.86" }));
    assert_eq!((&f["city"], &f["postal"], &f["timezone"], &f["position"]), (&json!(true), &json!(false), &Value::Null, &json!(false)));
    // A new project has 0 and 0: that is no place, and no disagreement.
    assert_eq!(by(json!({ "latitude": "0", "longitude": "0" }))["position"], Value::Null);
    assert_eq!(facts(&json!({}), &json!({ "city": "-" }))[0]["ovrc"], "");
}

#[cfg(test)]
mod zone_tests {
    use super::*;

    #[test]
    fn a_zone_given_by_its_number_gets_its_name() {
        let all = json!({ "timezones": [{ "id": "America/Denver", "key": "America/Denver" }, { "id": "America/Chicago", "key": "5a00aa" }, { "id": "5b11", "key": "5b11" }] });
        assert_eq!([named_zone(&all, "5a00aa"), named_zone(&all, "5b11"), named_zone(&all, "none")], ["America/Chicago", "", ""]);
    }
}
