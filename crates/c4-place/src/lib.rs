//! Where a place is. A postal code or a town gives the town, the place on the map and the time zone; a place on the map
//! gives the town, the postal code and the time zone. Everything lies inside the program: no internet is needed, and nobody
//! learns where a customer lives. The places are from geonames.org (CC BY 4.0, `pack.py`), the borders of the time zones
//! from timezone-boundary-builder (ODbL) as `tzf-rs` brings them.

mod ops;
pub use ops::{dispatch, position_text, KEY, OPS};

use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Place {
    /// Two letters: US.
    pub country: String,
    /// Empty for a town that was found by its name outside the countries whose codes are known here.
    pub postal: String,
    pub city: String,
    pub state: String,
    /// FL. Empty outside the US and Canada.
    pub state_code: String,
    pub lat: f64,
    pub lng: f64,
    /// America/New_York
    pub timezone: String,
}

struct Row {
    country: &'static str,
    postal: &'static str,
    city: &'static str,
    state: &'static str,
    code: &'static str,
    at: (f64, f64),
    people: u32,
}

fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(&include_bytes!("../data/places.tsv.gz")[..]).read_to_string(&mut text).expect("the places in the program are whole");
        let text: &'static str = Box::leak(text.into_boxed_str());
        text.lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let mut n = || f.next();
                Some(Row { country: n()?, postal: n()?, city: n()?, state: n()?, code: n()?, at: (n()?.parse().ok()?, n()?.parse().ok()?), people: n()?.parse().unwrap_or(0) })
            })
            .collect()
    })
}

/// The time zone at a place on the map. `None` for what is no place.
pub fn zone(lat: f64, lng: f64) -> Option<String> {
    static ZONES: OnceLock<tzf_rs::DefaultFinder> = OnceLock::new();
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) || (lat, lng) == (0.0, 0.0) {
        return None;
    }
    let z = ZONES.get_or_init(tzf_rs::DefaultFinder::new).get_tz_name(lng, lat);
    // At sea it answers Etc/GMT+5: that is no house.
    (z.contains('/') && !z.starts_with("Etc/")).then(|| z.to_string())
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
fn told(r: &Row) -> Place {
    Place { country: r.country.into(), postal: r.postal.into(), city: r.city.into(), state: r.state.into(), state_code: r.code.into(), lat: r.at.0, lng: r.at.1, timezone: zone(r.at.0, r.at.1).unwrap_or_default() }
}

/// How a code is written in the list of its country: a US one without its last four digits, a Canadian one by its first
/// three letters, a British one by the part before the space.
fn codes(country: &str, code: &str) -> Vec<String> {
    let p = plain(code);
    let mut out = vec![p.clone()];
    match country {
        "CA" if p.len() == 6 => out.push(p[..3].into()),
        "GB" if p.len() > 4 => out.push(p[..p.len() - 3].into()),
        "IE" if p.len() == 7 => out.push(p[..3].into()),
        _ if p.len() == 9 && p.bytes().all(|b| b.is_ascii_digit()) => out.push(p[..5].into()),
        _ => {}
    }
    out
}

/// The places with this postal code in a country, the first is the one the post office means.
pub fn postal(country: &str, code: &str) -> Vec<Place> {
    let country = country.trim().to_uppercase();
    if plain(code).is_empty() || !plain(code).is_ascii() {
        return Vec::new();
    }
    // The islands have codes of the same kind and are countries of their own in the list.
    let of = |c: &str| if country == "US" { ["US", "PR", "VI", "GU", "AS", "MP"].contains(&c) } else { c == country };
    codes(&country, code).iter().map(|w| rows().iter().filter(|r| of(r.country) && !r.postal.is_empty() && plain(r.postal) == *w).map(told).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default()
}

/// What a person typed: a postal code, or a town with or without its state ("Odessa, FL"). The country comes first in the
/// list, then the bigger town.
pub fn search(country: &str, text: &str, most: usize) -> Vec<Place> {
    if text.chars().any(|c| c.is_ascii_digit()) {
        // "Odessa FL 33556": the code is the part with the digits.
        let whole = postal(country, text);
        let mut found = if whole.is_empty() { text.split([' ', ',']).filter(|w| w.chars().any(|c| c.is_ascii_digit())).find_map(|w| Some(postal(country, w)).filter(|v| !v.is_empty())).unwrap_or_default() } else { whole };
        found.truncate(most);
        return found;
    }
    let mut parts = text.split(',').map(str::trim);
    let (mut town, mut state) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
    if state.is_empty() {
        // "Odessa FL", without the comma.
        if let Some((a, b)) = town.clone().rsplit_once(' ').filter(|(_, b)| b.len() == 2 && rows().iter().any(|r| r.code.eq_ignore_ascii_case(b))) {
            (town, state) = (a.into(), b.into());
        }
    }
    let (town, state) = (plain(&town), plain(&state));
    if town.len() < 2 {
        return Vec::new();
    }
    let here = country.trim().to_uppercase();
    let mut hits: Vec<(bool, bool, std::cmp::Reverse<u32>, usize)> = Vec::new();
    for (i, r) in rows().iter().enumerate() {
        let c = plain(r.city);
        if c.starts_with(&town) && (state.is_empty() || plain(r.code) == state || !r.state.is_empty() && plain(r.state).starts_with(&state)) {
            hits.push((r.country != here, c != town, std::cmp::Reverse(r.people), i));
        }
    }
    hits.sort();
    let mut out: Vec<Place> = Vec::new();
    for (.., i) in hits {
        let r = &rows()[i];
        // A big town stands there once by its name and once for each of its codes.
        if out.iter().any(|p| p.country == r.country && plain(&p.city) == plain(r.city) && (p.state_code == r.code || r.code.is_empty() || p.state_code.is_empty()) && away((p.lat, p.lng), r.at) < 60.0) {
            continue;
        }
        let mut p = told(r);
        if p.postal.is_empty() && let_code(&p) {
            if let Some(n) = near(p.lat, p.lng) {
                (p.postal, p.state, p.state_code) = (n.postal, n.state, n.state_code);
            }
        }
        out.push(p);
        if out.len() == most {
            break;
        }
    }
    out
}
/// Is this a country whose postal codes are known here?
fn let_code(p: &Place) -> bool {
    ["US", "PR", "VI", "GU", "AS", "MP", "CA", "GB", "IE", "AU", "NZ", "MX"].contains(&p.country.as_str())
}

/// The letters of a state, from its letters or its whole name. What is no state stays as it is.
pub fn state_code(name: &str) -> String {
    let n = plain(name);
    rows().iter().find(|r| !r.code.is_empty() && !r.state.is_empty() && plain(r.state) == n).map_or(n, |r| plain(r.code))
}

/// The time zones of a state (its letters or its whole name) or of a whole country, the one with the most places first. A
/// zone that hardly anybody there has is left out: the middle of a code can lie on the other side of a border.
pub fn zones(country: &str, state: &str) -> Vec<String> {
    let (country, code) = (country.trim().to_uppercase(), if state.trim().is_empty() { String::new() } else { state_code(state) });
    let mut all: HashMap<String, usize> = HashMap::new();
    let mut whole = 0;
    for r in rows().iter().filter(|r| r.country == country && (code.is_empty() || plain(r.code) == code)) {
        if let Some(z) = zone(r.at.0, r.at.1) {
            *all.entry(z).or_default() += 1;
            whole += 1;
        }
    }
    let mut v: Vec<(String, usize)> = all.into_iter().filter(|x| x.1 * 500 >= whole).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().map(|x| x.0).collect()
}

/// Kilometres between two places on the map.
pub fn away(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la, lb) = (a.0.to_radians(), b.0.to_radians());
    let h = ((lb - la) / 2.0).sin().powi(2) + la.cos() * lb.cos() * ((b.1 - a.1).to_radians() / 2.0).sin().powi(2);
    12742.0 * h.sqrt().min(1.0).asin()
}

/// The town and postal code whose middle lies nearest. It can be the neighbour's, near a border: a suggestion, no proof.
/// `None` when nothing is known within 60 km. The place is the one that was asked for, not the middle of the town.
pub fn near(lat: f64, lng: f64) -> Option<Place> {
    let zone = zone(lat, lng)?;
    let best = |codes: bool| rows().iter().filter(|r| r.postal.is_empty() != codes && (r.at.0 - lat).abs() < 1.0).map(|r| (away((lat, lng), r.at), r)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|x| x.0 < 60.0);
    let (_, r) = match (best(true), best(false)) {
        // In a country without codes here, a code over the border must not win.
        (Some(a), Some(b)) if a.1.country != b.1.country && b.0 < a.0 => b,
        (Some(a), _) => a,
        (None, b) => b?,
    };
    Some(Place { lat, lng, timezone: zone, ..told(r) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_code_gives_the_rest() {
        let p = &postal("US", "33556")[0];
        assert_eq!((p.city.as_str(), p.state_code.as_str(), p.timezone.as_str()), ("Odessa", "FL", "America/New_York"));
        assert_eq!(postal("us", " 33556-1234 ")[0], *p);
        assert_eq!(postal("US", "84020")[0].timezone, "America/Denver");
        assert_eq!(postal("US", "85001")[0].timezone, "America/Phoenix");
        // Two zones in one state.
        assert_eq!((postal("US", "32501")[0].timezone.as_str(), postal("US", "32301")[0].timezone.as_str()), ("America/Chicago", "America/New_York"));
        assert_eq!(postal("US", "00901")[0].timezone, "America/Puerto_Rico");
        assert_eq!(postal("CA", "M5V 3L9")[0].timezone, "America/Toronto");
        assert_eq!(postal("GB", "SW1A 1AA")[0].timezone, "Europe/London");
        for none in ["", "99999", "x", "é1"] { assert!(postal("US", none).is_empty(), "{none}") }
    }
    #[test]
    fn a_town_and_a_place_on_the_map() {
        let v = search("US", "Odessa, FL", 5);
        assert_eq!((v[0].city.as_str(), v[0].state_code.as_str()), ("Odessa", "FL"), "{v:?}");
        assert_eq!(search("US", "Odessa", 5)[0].state_code, "TX", "the bigger one first");
        assert!(search("US", "odessa", 8).iter().any(|p| p.state_code == "FL"));
        assert_eq!(search("US", "odessa fl 33556", 5)[0].postal, "33556");
        assert_eq!(search("US", "odessa fl", 5)[0].postal, "33556");
        assert_eq!(search("DE", "Berlin", 3)[0].timezone, "Europe/Berlin");
        let p = near(28.1939, -82.5919).unwrap();
        assert_eq!((p.country.as_str(), p.state_code.as_str(), p.timezone.as_str(), p.lat), ("US", "FL", "America/New_York", 28.1939));
        assert_eq!(near(48.137, 11.575).unwrap().timezone, "Europe/Berlin");
        assert!(near(0.0, 0.0).is_none() && near(95.0, 1.0).is_none() && near(30.0, -45.0).is_none());
    }
}
