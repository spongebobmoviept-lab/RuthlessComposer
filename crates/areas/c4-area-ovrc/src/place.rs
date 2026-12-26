//! Where a house is, worked out inside the program: the time zone and the place on the map out of what is known of an address.
//! One rule for every form, so that two of them never say two things. Nobody is asked, and no address leaves the program.

use c4_ctx::{json, AreaError, AreaResult, Args, Value};

/// The op `place_find`: the time zone, and for a postal code or a town also its middle on the map. What names the house most closely
/// wins: the place on the map, then the postal code, then the town with its state, then the state alone. `sure`: only one time zone
/// is possible for what was given.
pub fn place_find(a: &Args) -> AreaResult {
    let t = |k: &str| a.opt_str(k).map(|s| s.map(str::trim).filter(|s| !s.is_empty() && *s != "-").unwrap_or("").to_string());
    let (country, city, region, postal) = (t("country")?, t("city")?, t("state")?, t("postal")?);
    let country = if country.is_empty() { "US".to_string() } else { country.to_uppercase() };
    if country.len() != 2 {
        return Err(AreaError::bad_request("\"country\" has two letters, like US."));
    }
    let deg = |k: &str| a.raw().get(k).and_then(Value::as_f64);
    let near = deg("lat").zip(deg("lng")).and_then(|(la, ln)| c4_place::zone(la, ln).map(|z| (z, c4_place::near(la, ln))));
    let out = |zone: &str, sure: bool, from: &str, p: Option<&c4_place::Place>, says: String| {
        json!({
            "timezone": zone, "sure": sure, "from": from, "says": says,
            "city": p.map(|p| &p.city), "state": p.map(|p| if p.state_code.is_empty() { &p.state } else { &p.state_code }), "postal": p.map(|p| &p.postal).filter(|x| !x.is_empty()),
            "lat": p.map(|p| p.lat), "lng": p.map(|p| p.lng), "exact": from == "map",
        })
    };
    let named = |p: &c4_place::Place| [p.city.as_str(), if p.state_code.is_empty() { &p.state } else { &p.state_code }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    if let Some((zone, p)) = near {
        return Ok(out(&zone, true, "map", p.as_ref(), "From the place on the map.".into()));
    }
    if let Some(p) = c4_place::postal(&country, &postal).first().filter(|p| !p.timezone.is_empty()) {
        return Ok(out(&p.timezone, true, "postal", Some(p), format!("The middle of {} {postal}. The house itself is somewhere near it.", named(p))));
    }
    if !city.is_empty() {
        // A state by its name or its letters, whatever was typed.
        let short = c4_place::state_code(&region);
        let words = if short.is_empty() { city.clone() } else { format!("{city}, {short}") };
        let same = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let hits: Vec<_> = c4_place::search(&country, &words, 12).into_iter().filter(|p| (p.country == country || country == "US" && p.country == "PR") && same(&p.city) == same(&city) && !p.timezone.is_empty()).collect();
        if let Some(p) = hits.first() {
            // Two towns of this name: the time zone only when both have the same, and no place on the map.
            if !short.is_empty() || hits.len() == 1 {
                return Ok(out(&p.timezone, true, "city", Some(p), format!("The middle of {}. The house itself is somewhere near it.", named(p))));
            }
            if hits.iter().all(|h| h.timezone == p.timezone) {
                return Ok(out(&p.timezone, true, "city", None, "There is more than one town with this name, all with this time zone.".into()));
            }
        }
    }
    let zones = if region.is_empty() { vec![] } else { c4_place::zones(&country, &region) };
    if let Some(first) = zones.first() {
        let says = if zones.len() == 1 { format!("{region} has one time zone.") } else { format!("Most of {region} has this time zone, a part has another. The postal code decides it.") };
        return Ok(out(first, zones.len() == 1, "state", None, says));
    }
    Ok(json!({ "timezone": null, "sure": false, "from": null, "says": "Give the postal code, or the town with its state.", "city": null, "state": null, "postal": null, "lat": null, "lng": null, "exact": false }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn find(v: Value) -> Value {
        place_find(&Args::new(v)).unwrap()
    }
    #[test]
    fn what_names_the_house_most_closely_wins() {
        let zone = |v: Value| { let f = find(v); (f["timezone"].as_str().unwrap_or("").to_string(), f["sure"] == true, f["from"].as_str().unwrap_or("").to_string()) };
        let is = |z: &str, sure: bool, from: &str| (z.to_string(), sure, from.to_string());
        // Pensacola is in Florida and has Chicago's time: the state alone would be wrong.
        assert_eq!(zone(json!({ "state": "FL" })), is("America/New_York", false, "state"));
        assert_eq!(zone(json!({ "state": "FL", "postal": "32501" })), is("America/Chicago", true, "postal"));
        assert_eq!(zone(json!({ "state": "Florida", "city": "Pensacola" })), is("America/Chicago", true, "city"));
        assert_eq!(zone(json!({ "state": "FL", "postal": "32501", "lat": 28.19, "lng": -82.59 })), is("America/New_York", true, "map"));
        for s in ["il", "Illinois", " IL. "] { assert_eq!(zone(json!({ "state": s })), is("America/Chicago", true, "state"), "{s}") }
        assert_eq!(zone(json!({ "city": "Boise", "state": "Idaho" })).0, "America/Boise");
        assert_eq!(zone(json!({ "country": "GB", "postal": "SW1A 1AA" })).0, "Europe/London");
        for none in [json!({}), json!({ "state": "Bavaria" }), json!({ "postal": "x" }), json!({ "lat": 0, "lng": 0 }), json!({ "country": "GB", "state": "IL" })] { assert_eq!(find(none.clone())["timezone"], Value::Null, "{none}") }
        assert!(place_find(&Args::new(json!({ "country": "Germany" }))).is_err());
    }
    #[test]
    fn a_town_that_is_there_twice_has_no_place() {
        let f = find(json!({ "city": "Odessa" }));
        assert!(f["lat"].is_null() && f["from"] != "city", "one is in Texas and one in Florida: {f}");
        let f = find(json!({ "city": "Odessa", "state": "FL" }));
        assert!((f["lat"].as_f64().unwrap() - 28.2).abs() < 0.2 && f["exact"] == false && f["postal"] == "33556", "{f}");
    }
}
