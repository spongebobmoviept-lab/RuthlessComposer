//! What OvrC has about a customer and about a location, and changing it. A change sends the **whole** record back: it is read,
//! kept on the disk, changed in the places the person named, sent, read again and compared.

use super::change::What;
use super::tidy::{NewPlace, Person};
use super::{layer, told, top_names, Todo};
use crate::house::{rows, text, Customer};
use crate::way::Tries;
use crate::wire::{Call, Id, Kind, Trouble};
use crate::{now, write_private, Desk, KEY};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

/// The fields of a customer, with the words for them.
const WHO: [(&str, &str); 6] = [("first", "First name"), ("last", "Last name"), ("business", "Business"), ("display", "Shown as"), ("email", "Email"), ("phone", "Phone")];
/// And of a location. The place on the map is one thing.
const WHERE: [(&str, &str); 14] = [
    ("name", "Name"),
    ("address1", "Street"),
    ("address2", "Second line"),
    ("city", "City"),
    ("state", "State"),
    ("postal", "Postal code"),
    ("country", "Country"),
    ("country_code", "Country code"),
    ("timezone", "Time zone"),
    ("map", "Place on the map"),
    ("commercial", "Business"),
    ("isp", "Internet provider"),
    ("job_code", "Job number"),
    ("notify", "Notifications"),
];
/// So many records from before a change are kept.
const KEEP: usize = 50;

/// One location out of the answer to [`Call::Record`], with the record as OvrC has it.
pub(super) fn place_in(v: &Value, l: &Id) -> Option<(NewPlace, Value)> {
    let mine = |x: &&Value| text(x, "locationId").as_deref() == Some(l.as_str());
    let row = rows(v, &["items", "locations", "data"]).ok().and_then(|r| r.iter().find(mine)).or(Some(layer(v)).filter(mine))?;
    Some((NewPlace::of_record(row)?, row.clone()))
}

/// What a caller wants changed. A field that is not there stays, an empty one is emptied.
pub fn customer_from(a: &Args) -> AreaResult<Value> {
    let mut out = json!({});
    for (k, _) in WHO {
        if let Some(s) = a.opt_str(k)? {
            out[k] = json!(s.trim());
        }
    }
    if out.as_object().is_some_and(|m| m.is_empty()) {
        return Err(AreaError::bad_request("Nothing to change was given."));
    }
    Ok(out)
}

pub(super) fn person_told(p: &Person) -> Value {
    json!({ "first": p.first, "last": p.last, "business": p.business, "display": p.display, "email": p.email.as_deref().unwrap_or(""), "phone": p.phone })
}
pub(super) fn person_of(c: &Customer) -> Person {
    let t = |k: &str| text(&c.card, k).unwrap_or_default();
    Person { first: t("firstName"), last: t("lastName"), business: t("businessName"), display: Some(t("displayAs")).filter(|d| !d.is_empty()).unwrap_or_else(|| c.name.clone()), email: text(&c.card, "email"), phone: t("phone") }
}
/// The person with the changes in him. Only what is new is checked.
fn person_with(old: &Person, to: &Value) -> AreaResult<Person> {
    let mut trial = json!({ "first": "x", "last": "x" });
    for (k, v) in to.as_object().into_iter().flatten() {
        trial[k] = v.clone();
    }
    let new = Person::from(&Args::new(trial)).map_err(|e| if e.message.contains("is missing") { AreaError::bad_request("OvrC wants a first and a last name for every customer. They cannot be empty.") } else { e })?;
    let has = |k: &str| to.get(k).is_some();
    let mut p = old.clone();
    for (k, a, b) in [("first", &mut p.first, &new.first), ("last", &mut p.last, &new.last), ("business", &mut p.business, &new.business), ("phone", &mut p.phone, &new.phone)] {
        if has(k) {
            a.clone_from(b);
        }
    }
    if has("email") {
        p.email = new.email;
    }
    let whole = |p: &Person| format!("{} {}", p.first, p.last).trim().to_string();
    if to["display"].as_str().is_some_and(|d| !d.is_empty()) {
        p.display = new.display;
    } else if has("display") || old.display == whole(old) {
        // As OvrC's page does it: the name he is shown with follows his name, until somebody gave him another one.
        p.display = whole(&p);
    }
    if p.first.is_empty() || p.last.is_empty() {
        return Err(AreaError::new(409, "needs_name", "OvrC keeps a customer only with a first and a last name, and this one does not have both. Type both. Nothing was sent."));
    }
    Ok(p)
}

/// One field in words.
fn word(v: &Value, k: &str) -> String {
    match (k, &v[k]) {
        ("map", _) => match (v["lat"].as_f64(), v["lng"].as_f64()) {
            (Some(a), Some(b)) => format!("{a}, {b}"),
            _ => String::new(),
        },
        ("commercial" | "notify", b) => b.as_bool().map_or("", |b| if b { "yes" } else { "no" }).into(),
        (_, Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}
/// The same for a person: a number written another way, or a name in capitals, is no other one.
fn same(k: &str, a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    match k {
        "phone" => {
            let (a, b) = (digits(a), digits(b));
            a == b || (a.len() >= 7 && b.len() >= 7 && (a.ends_with(&b) || b.ends_with(&a)))
        }
        "map" => {
            let p = |s: &str| s.split(", ").filter_map(|x| x.parse::<f64>().ok()).collect::<Vec<_>>();
            let (a, b) = (p(a), p(b));
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
        }
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}
/// What is different: the field, its word, before and after.
fn differences<'a>(fields: &'a [(&'a str, &'a str)], old: &Value, new: &Value) -> Vec<(&'a str, &'a str, String, String)> {
    fields.iter().filter_map(|(k, w)| { let (a, b) = (word(old, k), word(new, k)); (a.trim() != b.trim()).then_some((*k, *w, a, b)) }).collect()
}
fn in_words(d: &[(&str, &str, String, String)]) -> String {
    let one = |w: &str, a: &str, b: &str| match (a.is_empty(), b.is_empty()) {
        (true, _) => format!("{w}: \"{b}\"."),
        (_, true) => format!("{w}: \"{a}\" is taken away."),
        _ => format!("{w}: \"{a}\" becomes \"{b}\"."),
    };
    d.iter().map(|(_, w, a, b)| one(w, a, b)).collect::<Vec<_>>().join(" ")
}

/// What a read afterwards says. `Some(true)`: every change is there.
fn proof(fields: &[(&str, &str)], changed: &[(&str, &str, String, String)], wanted: &Value, after: Option<&Value>, clear: bool) -> (Option<bool>, String, Vec<String>) {
    let Some(after) = after else { return (None, "It is not known whether it took: OvrC did not show the record afterwards. Look at it before you repeat it.".into(), Vec::new()) };
    let off: Vec<String> = fields.iter().filter(|(k, _)| !same(k, &word(wanted, k), &word(after, k))).map(|(k, _)| k.to_string()).collect();
    let words = |mine: bool| fields.iter().filter(|(k, _)| off.iter().any(|o| o == k) && changed.iter().any(|c| c.0 == *k) == mine).map(|x| x.1).collect::<Vec<_>>().join(", ");
    let (not, other) = (words(true), words(false));
    let more = if other.is_empty() { String::new() } else { format!(" Something else is different now too: {other}. Look at it.") };
    let says = match (not.is_empty(), clear) {
        (true, _) => format!("Done. OvrC shows it.{more}"),
        (false, true) => format!("OvrC said yes, but shows this differently: {not}. Look again in a minute.{more}"),
        (false, false) => format!("OvrC did not answer clearly, and does not show this: {not}. Look again in a minute.{more}"),
    };
    (Some(not.is_empty()), says, off)
}

impl Desk {
    /// The record from before a change, in a file only its owner can read. Written before the change goes out.
    pub(super) fn keep_record(&self, what: &str, id: &Id, record: Value) -> AreaResult<()> {
        let _one = self.engine.takeover.lock().unwrap();
        let file = self.ctx.data_dir(KEY)?.join("before-changes.json");
        let mut all: Vec<Value> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        all.push(json!({ "at": now(), "what": what, "id": id.as_str(), "record": record }));
        let from = all.len().saturating_sub(KEEP);
        Ok(write_private(&file, serde_json::to_string(&all[from..])?.as_bytes())?)
    }

    pub(super) async fn customer_details(&self, id: &Id) -> AreaResult {
        let all = self.all_customers(true).await?;
        let c = all.list.iter().find(|c| c.id == id.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
        let mut v = person_told(&person_of(c));
        v["at"] = json!(all.at);
        v["customer"] = json!({ "id": c.id, "name": c.name });
        v["locations"] = c.locations.iter().map(|l| json!({ "id": l.id, "name": l.name })).collect();
        v["shared"] = json!(c.shared);
        Ok(v)
    }

    pub(super) async fn change_customer(&self, t: &Todo, id: &Id, to: &Value, said: Option<String>) -> AreaResult {
        let all = self.all_customers(true).await?;
        let c = all.list.iter().find(|c| c.id == id.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
        // Without his names in the answer the record would go back half empty.
        if c.card.get("firstName").is_none() && c.card.get("lastName").is_none() {
            return Err(Trouble::new(Kind::Strange).into());
        }
        let old = person_of(c);
        let new = person_with(&old, to)?;
        let (a, b) = (person_told(&old), person_told(&new));
        let d = differences(&WHO, &a, &b);
        let who = json!({ "id": c.id, "name": c.name });
        if d.is_empty() {
            return Ok(json!({ "sent": false, "done": true, "says": "OvrC has it like this already.", "customer": who, "changed": [] }));
        }
        let mut warnings = Vec::new();
        if new.email.is_some() && d.iter().any(|x| x.0 == "email") {
            warnings.push(format!("OvrC may send a mail to the new address, {}.", new.email.as_deref().unwrap_or("")));
        }
        if d.iter().any(|x| x.0 == "display") && all.list.iter().any(|x| x.id != c.id && x.name.trim().eq_ignore_ascii_case(new.display.trim())) {
            warnings.push("You have another customer with this name.".into());
        }
        let says = format!("Change the customer \"{}\"? {}", c.name, in_words(&d));
        self.asked(t, &said, &c.name, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let r = self.prepared(What::ChangeCustomer { customer: id.clone(), who: Box::new(new) })?;
        self.keep_record("customer", id, c.card.clone())?;
        let went = self.send(r).await?;
        let after = self.all_customers(true).await.ok();
        let now = after.as_ref().and_then(|x| x.list.iter().find(|x| x.id == id.as_str())).map(|c| person_told(&person_of(c)));
        let (done, says, off) = proof(&WHO, &d, &b, now.as_ref(), went.clear());
        Ok(told(&went, done, says, json!({ "customer": who, "changed": d.iter().map(|x| x.0).collect::<Vec<_>>(), "different": off, "now": now })))
    }

    // --------------------------------------------------------------- a location

    /// The whole record of a location, read now, with what OvrC sent.
    async fn whole_place(&self, l: &Id) -> AreaResult<(NewPlace, Value)> {
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).ok_or_else(|| AreaError::not_found("OvrC does not show this location in your account."))?;
        // The read that OvrC's own form begins with. `v2/locations` leaves out fields that the change has to send back.
        let v = self.ask(Call::Record { customer: Id::new(&c.id)?, location: l.clone() }, Tries::Patient).await?;
        let whole = place_in(&v, l);
        whole.ok_or_else(|| AreaError::new(502, "strange_answer", "OvrC did not show the whole record of this location, so the program does not change it.").with_detail(json!({ "answer": top_names(&v) })))
    }
    /// The same for registering, which needs the address.
    pub async fn place_record(&self, l: &Id) -> AreaResult<NewPlace> {
        Ok(self.whole_place(l).await?.0)
    }

    pub(super) async fn location_details(&self, l: &Id) -> AreaResult {
        let p = self.place(l).await?;
        let r = self.place_record(l).await?;
        let missing = r.missing();
        Ok(json!({ "at": now(), "location": { "id": p.id, "name": p.name, "customer": p.customer }, "place": r.told(), "missing": missing, "whole": missing.is_empty(), "map_link": map_link(&r.line()) }))
    }

    pub(super) async fn change_place(&self, t: &Todo, l: &Id, to: &Value, said: Option<String>) -> AreaResult {
        let p = self.place(l).await?;
        let (old, record) = self.whole_place(l).await?;
        let new = old.with(to)?;
        let (a, b) = (old.told(), new.told());
        let d = differences(&WHERE, &a, &b);
        let place = json!({ "id": p.id, "name": p.name, "customer": p.customer });
        if d.is_empty() {
            return Ok(json!({ "sent": false, "done": true, "says": "OvrC has it like this already.", "location": place, "changed": [] }));
        }
        for (k, w) in [("country", "country"), ("country_code", "country code"), ("timezone", "time zone")] {
            if word(&b, k).is_empty() {
                return Err(AreaError::new(409, "needs_more", format!("OvrC has no {w} for this location. Give it too. Nothing was sent.")).with_detail(json!({ "missing": k })));
            }
        }
        // What OvrC's record does not say is not made up: sent back as a "no" it could switch something off.
        for (k, w) in [("notify", "whether its notifications to you are on for this location"), ("commercial", "whether this is a home or a business")] {
            if b[k].is_null() {
                return Err(AreaError::new(409, "needs_more", format!("OvrC does not say {w}, and a change has to say it. Choose that too. Nothing was sent.")).with_detail(json!({ "missing": k })));
            }
        }
        let mut warnings = new.warnings();
        let moved = d.iter().any(|x| ["address1", "city", "state", "postal", "country"].contains(&x.0));
        if moved && !d.iter().any(|x| x.0 == "map") && !word(&b, "map").is_empty() {
            warnings.push("The place on the map stays the old one. Give the new one too, when the house is somewhere else.".into());
        }
        if d.iter().any(|x| x.0 == "timezone") {
            warnings.push("What goes by the clock in OvrC for this location then follows the new time zone.".into());
        }
        let says = format!("Change the location {p}? {}", in_words(&d));
        self.asked(t, &said, &p.name, &says, warnings, None)?;
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(What::ChangePlace { location: l.clone(), place: Box::new(new) })?;
        self.keep_record("location", l, record)?;
        let went = self.send(r).await?;
        self.stale(&[&format!("record:{l}")]);
        // Its name stands in the list too.
        let _ = self.all_customers(true).await;
        let now = self.place_record(l).await.ok().map(|r| r.told());
        let (done, says, off) = proof(&WHERE, &d, &b, now.as_ref(), went.clear());
        Ok(told(&went, done, says, json!({ "location": place, "changed": d.iter().map(|x| x.0).collect::<Vec<_>>(), "different": off, "now": now })))
    }

    // --------------------------------------------------------------- what can be picked

    pub(super) async fn timezones(&self) -> AreaResult {
        let g = self.got("timezones", 24 * 3600, false, Call::TimeZones, Tries::Patient).await?;
        let mut list: Vec<(f64, Value)> = rows(&g.v, &["items", "data"])?
            .iter()
            .filter_map(|z| {
                let id = text(z, "timezoneId").or_else(|| text(z, "_id"))?;
                // OvrC counts in minutes and towards the west, as a browser does: 420 is seven hours behind.
                let off = z.get("offset").and_then(Value::as_f64).map(|m| if m == 0.0 { 0.0 } else { -m / 60.0 });
                Some((off.unwrap_or(0.0), json!({ "id": id, "key": text(z, "_id"), "name": text(z, "notes"), "offset": off })))
            })
            .collect();
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(json!({ "at": g.at, "timezones": list.into_iter().map(|z| z.1).collect::<Vec<_>>() }))
    }

    /// The internet providers OvrC knows. Any other text can be typed as well.
    pub(super) async fn providers(&self, a: &Args) -> AreaResult {
        let search = a.str_or("search", "")?.trim().to_lowercase();
        let g = self.got("providers", 24 * 3600, false, Call::Providers, Tries::Patient).await?;
        let all: Vec<String> = rows(&g.v, &["items", "isps", "data"])?.iter().filter_map(|p| p.as_str().map(str::to_string).or_else(|| ["name", "ispName", "isp"].iter().find_map(|k| text(p, k)))).collect();
        let some: Vec<&String> = all.iter().filter(|p| p.to_lowercase().contains(&search)).collect();
        Ok(json!({ "at": g.at, "providers": some, "of": all.len() }))
    }
}

/// A map in the browser at this address.
pub fn map_link(address: &str) -> String {
    format!("https://www.google.com/maps/search/?api=1&query={}", c4_ctx::c4_core::http::quote_plus(address))
}

/// The place in what somebody copied out of a map: "41.88, -87.63", or the whole address of the page.
fn pasted_place(s: &str) -> Option<(f64, f64)> {
    let s = s.trim().replace("%2C", ",").replace("%2c", ",").replace("%20", " ").replace('+', " ");
    const N: &str = r"(-?\d{1,3}(?:\.\d+)?)";
    // The pin first, then what the page looks at, then a question for a place.
    let found = [format!("!3d{N}!4d{N}"), format!("@{N},{N}"), format!("[?&](?:q|query|ll|destination)={N}, *{N}"), format!(r"^\(?{N}\s*,\s*{N}\)?$")].iter().find_map(|r| {
        let c = regex::Regex::new(r).ok()?.captures(&s)?;
        Some((c[1].parse::<f64>().ok()?, c[2].parse::<f64>().ok()?))
    })?;
    (found.0.abs() <= 90.0 && found.1.abs() <= 180.0 && found != (0.0, 0.0)).then_some(found)
}

/// The op `map_find`: a map at an address, and the two numbers out of what was copied there. Asks nobody. Looking the
/// address up by itself would send a customer's address to a service that nobody here chose; OvrC has no such call, its page asks Google.
pub fn map_find(a: &Args) -> AreaResult {
    let mut parts = Vec::new();
    for k in ["address1", "city", "state", "postal", "country"] {
        parts.extend(a.opt_str(k)?.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string));
    }
    let pasted = a.opt_str("pasted")?.map(str::trim).filter(|s| !s.is_empty());
    let at = pasted.and_then(pasted_place);
    let says = match (pasted, at) {
        (_, Some((a, b))) => format!("The place on the map is {a}, {b}."),
        (Some(_), None) => "There is no place on the map in this. Click the house on the map with the right button, then click the two numbers: that copies them.".into(),
        (None, None) => "Open the map, click the house with the right button, and click the two numbers at the top: that copies them. Or copy the address of the whole page.".into(),
    };
    Ok(json!({ "link": (!parts.is_empty()).then(|| map_link(&parts.join(", "))), "lat": at.map(|p| p.0), "lng": at.map(|p| p.1), "says": says }))
}

#[cfg(test)]
#[test]
fn a_place_out_of_a_map() {
    for good in ["41.88, -87.63", "(41.88,-87.63)", "https://www.google.com/maps/place/X/@40.1,-80.2,17z/data=!3d41.88!4d-87.63", "https://www.google.com/maps/@41.88,-87.63,15z", "https://maps.google.com/?q=41.88%2C-87.63"] {
        assert_eq!(pasted_place(good), Some((41.88, -87.63)), "{good}");
    }
    for bad in ["", "9 Example Street, 12", "0, 0", "95.0, 10.0", "https://www.google.com/maps/place/Example"] {
        assert_eq!(pasted_place(bad), None, "{bad}");
    }
    let v = map_find(&Args::new(json!({ "address1": "9 Example & Street", "city": "Example" }))).unwrap();
    assert_eq!((v["link"].as_str().unwrap(), &v["lat"]), ("https://www.google.com/maps/search/?api=1&query=9+Example+%26+Street%2C+Example", &Value::Null));
}

/// So that the check of an email stays the one of a new customer.
#[cfg(test)]
#[test]
fn an_email_is_checked_the_same_way() {
    let old = Person { first: "A".into(), last: "B".into(), business: String::new(), display: "A B".into(), email: None, phone: String::new() };
    assert!(super::tidy::email("nobody").is_err() && person_with(&old, &json!({ "email": "nobody" })).is_err());
    assert_eq!(person_with(&old, &json!({ "last": "C" })).unwrap().display, "A C", "the name he is shown with follows");
    let shown = Person { display: "The Lake".into(), ..old };
    assert_eq!(person_with(&shown, &json!({ "last": "C" })).unwrap().display, "The Lake");
    assert!(same("phone", "+1 555-010-0199", "5550100199") && !same("phone", "555-0100", "555-0199") && same("map", "1.5, 2.5", "1.500000001, 2.5") && !same("map", "", "1.5, 2.5"));
}
