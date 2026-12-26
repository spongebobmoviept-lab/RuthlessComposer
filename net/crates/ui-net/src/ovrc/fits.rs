//! The time zone and the place on the map that fit an address. The rule is the engine's (`ovrc/place_find`), one for every form, and nobody is asked for it.
//! And what the open project knows about its house, which every form can take over.
use area::{Cx, Value, json};
use serde::Deserialize;

/// What fits what stands in the form now.
#[derive(Clone, Default, Deserialize, Debug)]
#[serde(default)]
pub struct Found { pub timezone: Option<String>, /** Only this one is possible. */ pub sure: bool, pub from: Option<String>, pub city: Option<String>, pub state: Option<String>, pub postal: Option<String>, pub lat: Option<f64>, pub lng: Option<f64>, /** The place is the house itself, and not the middle of a town. */ pub exact: bool, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Zone { pub id: String, pub name: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Zones { timezones: Vec<Zone> }

#[derive(Default)]
pub struct Fits { key: String, pub now: Option<Found>, pub zones: Vec<Zone>, asked: bool }
impl Fits {
    /// Call it in every frame with what stands in the form. True: this is a new answer.
    pub fn look(&mut self, cx: &Cx, country: &str, city: &str, state: &str, postal: &str, at: Option<(f64, f64)>) -> bool {
        let t = |s: &str| s.trim().to_string();
        let mut a = json!({ "country": country, "city": t(city), "state": t(state), "postal": t(postal) });
        if let Some((lat, lng)) = at { (a["lat"], a["lng"]) = (json!(lat), json!(lng)) }
        let key = a.to_string();
        if key == self.key { return false }
        if [city, state, postal].iter().all(|s| s.trim().is_empty()) && at.is_none() { (self.key, self.now) = (key, None); return false }
        let r = cx.ops.read::<Found>("ovrc", "place_find", a);
        match (r.value, r.error) { (Some(v), _) => { self.now = Some((*v).clone()); self.key = key; true } (_, Some(_)) => { (self.key, self.now) = (key, None); false } _ => false }
    }
    /// Every time zone OvrC knows, once somebody wants to choose one.
    pub fn want_zones(&mut self, cx: &Cx) {
        if self.asked { return }
        let r = cx.ops.read::<Zones>("ovrc", "timezones", json!({}));
        if let Some(v) = r.value { self.zones = v.timezones.clone() }
        self.asked = !self.zones.is_empty() || r.error.is_some();
    }
}

/// The open project, as far as a form needs it before it takes anything out of it.
#[derive(Clone, Default)]
pub struct Open { /** None is open: there is nothing to take. */ pub on: bool, pub name: String, /** It is this house in OvrC, and that is another one than the form is about. */ pub other: String }
impl Open {
    pub fn of(cx: &Cx, other: String) -> Open {
        let name = cx.ops.status()["director"]["name"].as_str().unwrap_or("").trim().to_string();
        Open { on: cx.ops.is_connected(), name: if name == "Unknown" { String::new() } else { name }, other }
    }
}

/// A value of the system page's answer: it is a plain one, or stands with its own list of choices.
pub fn data(v: &Value, k: &str) -> String {
    let x = &v["data"][k];
    let x = if x.is_object() { ["value", "text"].iter().map(|k| &x[*k]).find(|v| !v.is_null()).unwrap_or(x) } else { x };
    x.as_str().map(str::trim).map(str::to_string).or_else(|| x.as_f64().map(|n| n.to_string())).unwrap_or_default()
}
/// Whom the project names as its owner: name, address, phone, email.
pub fn owner(v: &Value, k: &str) -> String { v["information"]["owner"][k].as_str().unwrap_or("").replace("\r\n", "\n").trim().to_string() }
/// "Ann Maria Sample": the last word is the family name. A family or a company has no first name, so that one is left to the person.
pub fn first_last(name: &str) -> Option<(String, String)> {
    let n = name.trim();
    let word = |w: &str| n.split_whitespace().any(|x| x.trim_matches(['.', ',']).eq_ignore_ascii_case(w));
    if n.contains(['&', ',', '/']) || ["and", "family", "residence", "llc", "inc", "the", "house"].iter().any(|w| word(w)) { return None }
    let (a, b) = n.rsplit_once(char::is_whitespace)?;
    Some((a.trim().into(), b.trim().into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_name_is_taken_apart_only_when_it_is_a_persons() {
        let is = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(first_last("Ann Sample"), is("Ann", "Sample"));
        assert_eq!(first_last("Ann Maria  Sample "), is("Ann Maria", "Sample"));
        for n in ["Sample", "", "The Samples", "Ann & Ben Sample", "Sample Family", "Sample, Ann", "Example Sound LLC"] { assert_eq!(first_last(n), None, "{n}") }
    }
}
