//! Where the house of a plan is. A plan often leaves it out, and a project without it goes by New York time and by a
//! sunset in the middle of the ocean. What the plan says always counts; what it leaves open comes from its own zip code
//! or town, and from the house it is loaded into.

use crate::writer::{or, st};
use c4_ctx::{json, Value};
use c4_place::Place;

/// The words of a plan for its place, the name each has in the settings of a project, and what a person calls it.
const PARTS: [(&str, &str, &str); 7] = [
    ("city", "city_name", "City"), ("zip", "zipcode", "Zip code"), ("country", "country_code", "Country"), ("latitude", "latitude", "Latitude"), ("longitude", "longitude", "Longitude"),
    ("timezone", "timezone", "Time zone"), ("scale", "scale", "Temperature scale"),
];
/// A zip code is not wider than this: farther away is another house.
const FAR_KM: f64 = 60.0;

/// What a controller says about the place of its house (`system/project`), in the words of a plan. A place that was never set is left out.
pub fn of_project(project: &Value) -> Value {
    let mut out = json!({});
    for (k, theirs, _) in PARTS { let v = st(&project["data"], theirs).trim().to_string(); if !v.is_empty() { out[k] = json!(v) } }
    if spot(&out).is_none() { for k in ["latitude", "longitude"] { out.as_object_mut().expect("made here").remove(k); } }
    out
}

/// The place on the map, when there is one: two zeros are nobody's house.
pub fn spot(p: &Value) -> Option<(f64, f64)> {
    let n = |k: &str| st(p, k).trim().parse::<f64>().ok();
    Some((n("latitude")?, n("longitude")?)).filter(|p| *p != (0.0, 0.0) && p.0.abs() <= 90.0 && p.1.abs() <= 180.0)
}
/// The town a plan means: by its zip code, or by its name when there is only one of that name in the country.
fn town(p: &Value) -> Option<(Place, String)> {
    let (country, zip, city) = (or(p, "country", "US"), st(p, "zip"), st(p, "city"));
    if let Some(t) = c4_place::postal(&country, &zip).into_iter().next() { return Some((t, format!("the zip code {}", zip.trim()))) }
    let same = |a: &str| a.trim().eq_ignore_ascii_case(city.split(',').next().unwrap_or("").trim());
    let mut all = c4_place::search(&country, &city, 5).into_iter().filter(|t| t.country.eq_ignore_ascii_case(&country) && same(&t.city));
    let one = all.next()?;
    all.next().is_none().then(|| (one, format!("the town {}", city.trim())))
}

/// One thing that was filled in: the word of the plan, what a person calls it, the value and where it is from.
fn row(k: &str, value: &str, from: &str) -> Value { json!({ "key": k, "what": PARTS.iter().find(|p| p.0 == k).map_or(k, |p| p.2), "value": value, "from": from }) }

/// Fills what a plan leaves open about its place, and says what it filled. `house`: what the house it goes to says ([`of_project`]).
/// A house that lies somewhere else than the plan says is another one: nothing about its place is taken then.
pub fn fill(plan: &mut Value, house: Option<&Value>) -> Vec<Value> {
    let mut out = vec![];
    let mut put = |plan: &mut Value, k: &str, v: String, from: &str| if st(plan, k).trim().is_empty() && !v.trim().is_empty() { out.push(row(k, v.trim(), from)); plan[k] = json!(v.trim()); };
    let own = town(plan);
    let there = house.and_then(spot);
    let mine = spot(plan).or(own.as_ref().map(|t| (t.0.lat, t.0.lng)));
    let zip = |v: &Value| st(v, "zip").chars().filter(char::is_ascii_alphanumeric).take(5).collect::<String>().to_lowercase();
    let differ = |a: String, b: String| !a.is_empty() && !b.is_empty() && !a.eq_ignore_ascii_case(&b);
    let elsewhere = |h: &Value| match (mine, there) {
        (Some(a), Some(b)) => c4_place::away(a, b) > FAR_KM,
        _ => differ(zip(plan), zip(h)) || differ(st(plan, "city").trim().into(), st(h, "city").trim().into()),
    };
    let house = house.filter(|h| !elsewhere(h));
    const HERE: &str = "the project on the controller";
    // Half a place on the map is none: both numbers come from one source.
    if spot(plan).is_none() {
        let to = match (house.filter(|h| spot(h).is_some()), &own) {
            (Some(h), _) => Some(((st(h, "latitude"), st(h, "longitude")), HERE.to_string())),
            (None, Some((t, from))) => Some((c4_place::position_text(t.lat, t.lng), from.clone())),
            _ => None,
        };
        if let Some(((lat, lng), from)) = to {
            for (k, v) in [("latitude", lat), ("longitude", lng)] { plan[k] = Value::Null; put(plan, k, v, &from) }
        }
    }
    if let Some((t, from)) = &own { put(plan, "city", t.city.clone(), from) }
    if let Some(h) = house { for k in ["city", "zip", "country", "scale"] { put(plan, k, st(h, k), HERE) } }
    // The place on the map says the time zone for certain. The house has it too, but there it is often left as it came.
    if let Some(z) = spot(plan).and_then(|p| c4_place::zone(p.0, p.1)) { put(plan, "timezone", z, "the place on the map") }
    if let Some(h) = house { put(plan, "timezone", st(h, "timezone"), HERE) }
    out
}

/// What is still open and cannot be found out here, for a person.
pub fn missing(plan: &Value) -> Vec<&'static str> {
    let mut v = vec![];
    if spot(plan).is_none() { v.push("The place on the map: sunrise and sunset would be wrong") }
    if st(plan, "timezone").trim().is_empty() { v.push("The time zone: the house would go by New York time") }
    v
}

/// The lines of [`fill`] the way "Filled in for you" says them.
pub fn said(rows: &[Value]) -> Vec<String> {
    let is = |k: &str| rows.iter().find(|r| r["key"] == k);
    let mut out = vec![];
    if let (Some(a), Some(b)) = (is("latitude"), is("longitude")) { out.push(format!("House: on the map at {}, {}, from {}", st(a, "value"), st(b, "value"), st(a, "from"))) }
    out.extend(rows.iter().filter(|r| r["key"] != "latitude" && r["key"] != "longitude").map(|r| format!("House: {} {}, from {}", st(r, "what").to_lowercase(), st(r, "value"), st(r, "from"))));
    out
}

/// The words of a plan for its place, the way `place/check` asks for them.
pub fn asked(p: &Value) -> Value {
    let s = |k: &str| st(p, k).trim().to_string();
    json!({ "city": s("city"), "postal": s("zip"), "country": s("country"), "timezone": s("timezone"), "lat": spot(p).map(|x| x.0), "lng": spot(p).map(|x| x.1) })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn house(zip: &str, lat: &str, lng: &str, zone: &str) -> Value { of_project(&json!({ "data": { "city_name": "Odessa", "zipcode": zip, "latitude": lat, "longitude": lng, "timezone": zone, "country_code": "US", "scale": "CELSIUS", "text_size": "1" } })) }
    fn got(plan: &Value) -> [String; 5] { ["zip", "latitude", "longitude", "timezone", "scale"].map(|k| st(plan, k)) }

    #[test]
    fn a_plan_without_a_place_keeps_the_one_of_the_house() {
        let mut p = json!({ "house": "X" });
        let rows = fill(&mut p, Some(&house("33556", "28.19", "-82.59", "America/New_York")));
        assert_eq!(got(&p), ["33556", "28.19", "-82.59", "America/New_York", "CELSIUS"]);
        assert!(missing(&p).is_empty() && said(&rows)[0] == "House: on the map at 28.19, -82.59, from the project on the controller", "{rows:?}");
        // A house whose time zone was never set right gets the one of its place.
        let mut p = json!({});
        fill(&mut p, Some(&house("", "39.74", "-104.99", "America/New_York")));
        assert_eq!(st(&p, "timezone"), "America/Denver");
    }

    #[test]
    fn what_the_plan_says_counts() {
        let mut p = json!({ "zip": "80202", "latitude": "39.75", "longitude": -104.99, "timezone": "America/Phoenix", "scale": "FAHRENHEIT" });
        let was = got(&p);
        let rows = fill(&mut p, Some(&house("33556", "28.19", "-82.59", "America/New_York")));
        assert_eq!(got(&p), was);
        assert!(rows.iter().all(|r| r["from"] != "the project on the controller"), "another house gives nothing: {rows:?}");
    }

    #[test]
    fn the_zip_code_of_the_plan_beats_another_house_and_two_zeros() {
        for (h, name) in [(house("33556", "28.19", "-82.59", "America/New_York"), "another house"), (house("", "0", "0", "America/New_York"), "never set")] {
            let mut p = json!({ "zip": "80202" });
            fill(&mut p, Some(&h));
            assert!(st(&p, "latitude").starts_with("39.7") && st(&p, "timezone") == "America/Denver" && st(&p, "city") == "Denver", "{name}: {p}");
        }
        // Half a place is filled from one source, and nothing is made up where nothing is known.
        let mut p = json!({ "latitude": 12.0 });
        fill(&mut p, Some(&house("", "28.19", "-82.59", "")));
        assert_eq!(st(&p, "latitude"), "28.19");
        let mut p = json!({ "city": "Springfield" });
        assert!(fill(&mut p, None).is_empty(), "there are many: {p}");
        assert_eq!(missing(&p).len(), 2);
    }
}
