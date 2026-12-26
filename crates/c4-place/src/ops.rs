//! The same for the pages and for an AI: every form that asks where a house is takes it from here, so that no time zone has
//! to be typed. Nothing leaves the program.

use crate::{away, near, postal, search, zone, zones, Place};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

/// Key of this area.
pub const KEY: &str = "place";

/// Its ops.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("find", "Where a postal code, a town (\"Odessa, FL\") or two numbers (\"28.19, -82.59\") is: city, state, postal code, place on the map and time zone, the best one first. Works without internet and tells nobody. The place is the middle of the town or code, not the house")
        .args("{ text: string, country?: \"US\" | two letters, limit?: number }").example(r#"{"text":"33556"}"#).local().quiet(),
    OpInfo::read("near", "The town, postal code and time zone at a place on the map. The code can be the neighbour's near a border, the time zone is exact")
        .args("{ lat: number, lng: number }").example(r#"{"lat":28.1939,"lng":-82.5919}"#).local().quiet(),
    OpInfo::read("zones", "The time zones of a state or a country, the one most people have first. sure: there is only one")
        .args("{ country?: \"US\" | two letters, state?: string }").example(r#"{"state":"Florida"}"#).local().quiet(),
    OpInfo::read("check", "Does the location of a house fit together, and do two places that know it (the project and OvrC) say the same? For every line both values and whether they agree; wrong names what cannot be right, with the value it should be")
        .args("{ here: { city?, state?, postal?, country?, lat?, lng?, timezone? }, there?: the same }")
        .example(r#"{"here":{"postal":"33556","city":"Odessa","lat":28.1939,"lng":-82.5919,"timezone":"America/New_York"}}"#).local().quiet(),
];

/// Runs one op.
pub async fn dispatch(op: &str, args: Value, _ctx: &Ctx) -> AreaResult {
    if !OPS.iter().any(|o| o.name == op) {
        return Err(AreaError::unknown_op(KEY, op));
    }
    let op = op.to_string();
    // The first one opens the lists, which takes a moment.
    tokio::task::spawn_blocking(move || run(&op, &Args::new(args))).await.map_err(|e| AreaError::internal(e.to_string()))?
}

fn run(op: &str, a: &Args) -> AreaResult {
    let country = match a.opt_str("country")?.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) if c.len() == 2 && c.is_ascii() => c.to_uppercase(),
        Some(_) => return Err(AreaError::bad_request("A country has two letters here, for example US.")),
        None => "US".into(),
    };
    match op {
        "find" => {
            let text = a.str("text")?.trim();
            let most = a.i64_or("limit", 8)?.clamp(1, 50) as usize;
            let (how, found) = match position(text) {
                Some((lat, lng)) => ("map", at(lat, lng).into_iter().collect()),
                None if text.chars().any(|c| c.is_ascii_digit()) => ("postal", search(&country, text, most)),
                None => ("town", search(&country, text, most)),
            };
            Ok(json!({ "from": how, "places": found.iter().map(told).collect::<Vec<_>>() }))
        }
        "near" => {
            let (lat, lng) = (a.f64("lat")?, a.f64("lng")?);
            at(lat, lng).map(|p| told(&p)).ok_or_else(|| AreaError::not_found("There is no land with a time zone at this place on the map. Latitude comes first; longitude is negative in America."))
        }
        "zones" => {
            let state = a.opt_str("state")?.unwrap_or("").trim();
            let all = zones(&country, state);
            if all.is_empty() {
                return Err(AreaError::not_found(format!("\"{}\" is not known here.", if state.is_empty() { &country } else { state })));
            }
            Ok(json!({ "timezone": all[0], "sure": all.len() == 1, "timezones": all }))
        }
        _ => check(a.get("here").unwrap_or(&Value::Null), a.get("there").filter(|v| v.is_object())),
    }
}

/// "28.19, -82.59", the way a map gives it.
fn position(text: &str) -> Option<(f64, f64)> {
    let (a, b) = text.trim_matches(['(', ')', ' ']).split_once(',')?;
    let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a.abs() <= 90.0 && b.abs() <= 180.0).then_some((a, b))
}
fn at(lat: f64, lng: f64) -> Option<Place> {
    near(lat, lng).or_else(|| Some(Place { country: String::new(), postal: String::new(), city: String::new(), state: String::new(), state_code: String::new(), lat, lng, timezone: zone(lat, lng)? }))
}
/// Both numbers with the same number of decimals, at least four (some ten meters) and at most six.
pub fn position_text(lat: f64, lng: f64) -> (String, String) {
    let long = |x: f64| format!("{x:.6}").trim_end_matches('0').rsplit('.').next().map_or(0, str::len);
    let n = long(lat).max(long(lng)).max(4);
    (format!("{lat:.n$}"), format!("{lng:.n$}"))
}
fn told(p: &Place) -> Value {
    let mut v = json!(p);
    let (lat, lng) = position_text(p.lat, p.lng);
    (v["lat_text"], v["lng_text"]) = (json!(lat), json!(lng));
    v["name"] = json!([p.city.as_str(), if p.state_code.is_empty() { &p.state } else { &p.state_code }, &p.postal].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
    v
}

/// Nearer than this is the same house: the two were measured in different ways.
const SAME_KM: f64 = 0.2;
/// A postal code or a town is not wider than this in most of the country.
const FAR_KM: f64 = 60.0;

fn check(here: &Value, there: Option<&Value>) -> AreaResult {
    let word = |v: &Value, k: &str| match &v[k] { Value::String(s) => s.trim().to_string(), Value::Number(n) => n.to_string(), _ => String::new() };
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let spot = |v: &Value| Some((word(v, "lat").parse::<f64>().ok()?, word(v, "lng").parse::<f64>().ok()?)).filter(|p| *p != (0.0, 0.0) && p.0.abs() <= 90.0 && p.1.abs() <= 180.0);
    if !here.is_object() {
        return Err(AreaError::bad_request("Say what is known in \"here\"."));
    }
    let country = |v: &Value| Some(word(v, "country")).filter(|c| c.len() == 2).unwrap_or_else(|| "US".into());
    // What cannot be right in one of them.
    let wrong = |v: &Value| {
        let mut out: Vec<Value> = vec![];
        let mut add = |what: &str, is: String, should: Value, why: String| out.push(json!({ "what": what, "is": is, "should": should, "why": why }));
        let (code, place) = (postal(&country(v), &word(v, "postal")), spot(v));
        if let (Some(c), Some(p)) = (code.first(), place) {
            let km = away((c.lat, c.lng), p);
            if km > FAR_KM {
                let (lat, lng) = position_text(c.lat, c.lng);
                add("position", format!("{}, {}", p.0, p.1), json!({ "lat": c.lat, "lng": c.lng, "text": format!("{lat}, {lng}") }), format!("The place on the map is {km:.0} km away from {} {}.", c.city, c.postal));
            }
        }
        let city = word(v, "city");
        if !city.is_empty() && !code.is_empty() && !code.iter().any(|c| plain(&c.city) == plain(&city)) {
            // Neighbouring towns share a code: only a town that is far away is wrong.
            let near_by = search(&country(v), &city, 20).iter().any(|t| plain(&t.city) == plain(&city) && away((t.lat, t.lng), (code[0].lat, code[0].lng)) < FAR_KM);
            if !near_by {
                add("city", city, json!(code[0].city), format!("{} belongs to {}.", word(v, "postal"), code[0].city));
            }
        }
        let is = word(v, "timezone");
        let should = place.and_then(|p| zone(p.0, p.1)).or_else(|| code.first().map(|c| c.timezone.clone())).filter(|z| !z.is_empty());
        if let Some(z) = should.filter(|z| *z != is) {
            let why = if is.is_empty() { "No time zone is set.".into() } else { format!("The place lies in the time zone {z}.") };
            add("timezone", is, json!(z), why);
        }
        out
    };
    let mut out = json!({ "wrong": wrong(here) });
    if let Some(there) = there {
        let digits = |v: &Value| { let p = plain(&word(v, "postal")); if p.len() == 9 && p.bytes().all(|b| b.is_ascii_digit()) { p[..5].to_string() } else { p } };
        let mut lines = vec![];
        for k in ["city", "state", "postal", "country", "timezone"] {
            let (a, b) = (word(here, k), word(there, k));
            let same = match k {
                "postal" => digits(here) == digits(there),
                "state" => plain(&a) == plain(&b) || !a.is_empty() && !b.is_empty() && crate::state_code(&a) == crate::state_code(&b),
                _ => plain(&a) == plain(&b),
            };
            if !a.is_empty() || !b.is_empty() { lines.push(json!({ "what": k, "here": a, "there": b, "same": same })) }
        }
        let text = |p: Option<(f64, f64)>| p.map(|p| position_text(p.0, p.1)).map(|t| format!("{}, {}", t.0, t.1)).unwrap_or_default();
        let (a, b) = (spot(here), spot(there));
        if a.is_some() || b.is_some() {
            let km = a.zip(b).map(|(a, b)| away(a, b));
            lines.push(json!({ "what": "position", "here": text(a), "there": text(b), "same": km.is_some_and(|k| k < SAME_KM), "km": km.map(|k| (k * 10.0).round() / 10.0) }));
        }
        out["agree"] = json!(lines.iter().all(|l| l["same"] == true));
        out["lines"] = json!(lines);
        out["wrong_there"] = json!(wrong(there));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn ask(op: &str, a: Value) -> AreaResult {
        dispatch(op, a, &Ctx::new(c4_ctx::CtxConfig { auto_connect: false, ..Default::default() })).await
    }

    #[tokio::test]
    async fn a_zip_a_town_or_two_numbers_give_the_rest() {
        let v = ask("find", json!({ "text": "33556" })).await.unwrap();
        let p = &v["places"][0];
        assert_eq!((&v["from"], &p["city"], &p["timezone"], &p["name"]), (&json!("postal"), &json!("Odessa"), &json!("America/New_York"), &json!("Odessa, FL, 33556")));
        assert_eq!((&p["lat_text"], &p["lng_text"]), (&json!("28.1421"), &json!("-82.5905")));
        let v = ask("find", json!({ "text": "28.1939, -82.59" })).await.unwrap();
        // Both numbers as long as the longer one.
        assert_eq!((&v["from"], &v["places"][0]["lng_text"], &v["places"][0]["state_code"]), (&json!("map"), &json!("-82.5900"), &json!("FL")));
        assert_eq!(ask("find", json!({ "text": "Odessa, FL" })).await.unwrap()["places"][0]["postal"], "33556");
        assert_eq!(ask("find", json!({ "text": "99999" })).await.unwrap()["places"], json!([]));
        assert_eq!(ask("near", json!({ "lat": 0.0, "lng": 0.0 })).await.unwrap_err().code, "not_found");
        assert!(ask("find", json!({ "text": "x", "country": "Texas" })).await.is_err() && ask("x", json!({})).await.is_err());
    }

    #[tokio::test]
    async fn the_time_zone_follows_from_the_state() {
        for s in ["Illinois", "il"] {
            let v = ask("zones", json!({ "state": s })).await.unwrap();
            assert_eq!((&v["timezone"], &v["sure"]), (&json!("America/Chicago"), &json!(true)), "{s}");
        }
        let v = ask("zones", json!({ "state": "FL" })).await.unwrap();
        assert_eq!((&v["timezone"], &v["sure"], &v["timezones"]), (&json!("America/New_York"), &json!(false), &json!(["America/New_York", "America/Chicago"])));
        assert_eq!(ask("zones", json!({ "country": "DE" })).await.unwrap()["timezone"], "Europe/Berlin");
        assert!(ask("zones", json!({ "state": "Nowhere" })).await.is_err());
    }

    #[tokio::test]
    async fn what_does_not_fit_is_named() {
        let good = json!({ "city": "Odessa", "state": "FL", "postal": "33556", "country": "US", "lat": 28.1939, "lng": -82.5919, "timezone": "America/New_York" });
        assert_eq!(ask("check", json!({ "here": good })).await.unwrap(), json!({ "wrong": [] }));
        // A new zip, and everything else left as it was.
        let mut moved = good.clone();
        moved["postal"] = json!("84020");
        let v = ask("check", json!({ "here": moved })).await.unwrap();
        let what: Vec<&str> = v["wrong"].as_array().unwrap().iter().map(|w| w["what"].as_str().unwrap()).collect();
        assert_eq!(what, ["position", "city"], "{v}");
        assert_eq!(v["wrong"][1]["should"], "Draper");
        // OvrC writes the same house in another way.
        let ovrc = json!({ "city": "ODESSA", "state": "Florida", "postal": "33556-1234", "country": "US", "lat": "28.193912", "lng": "-82.591934", "timezone": "America/New_York" });
        let v = ask("check", json!({ "here": good, "there": ovrc })).await.unwrap();
        assert_eq!((&v["agree"], &v["wrong_there"]), (&json!(true), &json!([])), "{v}");
        let mut other = ovrc.clone();
        other["timezone"] = json!("America/Chicago");
        let v = ask("check", json!({ "here": good, "there": other })).await.unwrap();
        assert_eq!((&v["agree"], &v["wrong_there"][0]["should"]), (&json!(false), &json!("America/New_York")));
        // Nothing known is no fault.
        assert_eq!(ask("check", json!({ "here": {} })).await.unwrap()["wrong"], json!([]));
    }
}
