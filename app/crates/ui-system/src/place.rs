//! Where the house stands: what the zip code, the numbers and OvrC each say about it, beside the settings of the project.
//! A new zip code takes the city and both numbers along; whatever does not fit together is said, with one click to put it right.
use crate::data::Project;
use crate::detail::{Edit, Want, text, two_numbers};
use area::{Cx, Value, json};
use egui::{RichText, Ui};
use kit::theme::small;
use kit::{Icon, colors, controls, states};
use serde::Deserialize;

/// A place as the area `place` tells it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Spot { name: String, city: String, postal: String, country: String, lat_text: String, lng_text: String, timezone: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Spots { places: Vec<Spot> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Checked { wrong: Vec<Wrong> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Wrong { what: String, should: Value, why: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Zones { pub timezones: Vec<String> }

/// The open project beside OvrC (`ovrc/house`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct House { found: Option<At>, address: String, facts: Vec<Fact>, owner: Vec<Fact> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct At { customer: String, location: String }
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Fact { key: String, name: String, project: String, ovrc: String, /** Nothing: one of them says nothing. */ same: Option<bool>, km: Option<f64> }
impl Fact { fn apart(&self) -> bool { self.same == Some(false) || self.same.is_none() && self.project != self.ovrc } }

#[derive(Default)]
pub struct Placing {
    /// A zip code that was just typed, until it is known where that is.
    zip: Option<String>,
    find: String,
}

/// Both numbers with as many decimals as the longer one has, four at least: 40.0 and -90.123 read 40.000 and -90.123 otherwise.
pub fn even(lat: &str, lng: &str) -> (String, String) {
    let n = |t: &str| t.trim().split_once('.').map_or(0, |p| p.1.len());
    let many = n(lat).max(n(lng)).clamp(4, 6);
    let one = |t: &str| t.trim().parse::<f64>().map_or_else(|_| t.to_string(), |v| format!("{v:.many$}"));
    (one(lat), one(lng))
}
fn edit(op: &'static str, key: &str, label: impl Into<String>, args: Value) -> Want { Want::Edit(Edit { op, key: key.into(), label: label.into(), args }) }
/// Everything a found place says, in one change. The time zone is not in it: that restarts the controller, so it asks for itself.
fn take(s: &Spot, now: &impl Fn(&str) -> String) -> Want {
    let mut a = json!({ "lat": s.lat_text, "lng": s.lng_text });
    if !s.city.is_empty() { a["city"] = json!(s.city) }
    if !s.postal.is_empty() { a["postal"] = json!(s.postal) }
    if !s.country.is_empty() && !s.country.eq_ignore_ascii_case(&now("country_code")) { a["country"] = json!(s.country) }
    edit("set_place", "zipcode", format!("Location ({})", s.name), a)
}
/// Opens a map at the numbers, or at the zip code: a town by its name can be another one.
fn map(now: &impl Fn(&str) -> String) -> Option<String> {
    let (lat, lng) = (now("latitude"), now("longitude"));
    if let (Ok(a), Ok(b)) = (lat.parse::<f64>(), lng.parse::<f64>()) && (a, b) != (0.0, 0.0) { return Some(format!("https://www.openstreetmap.org/?mlat={a}&mlon={b}#map=17/{a}/{b}")) }
    let zip = now("zipcode");
    (!zip.trim().is_empty()).then(|| look_up(&format!("{} {}", zip.trim(), now("country_code"))))
}
fn look_up(what: &str) -> String { format!("https://www.openstreetmap.org/search?query={}", what.trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>()) }

impl Placing {
    /// A zip code was typed: where that is comes with it, in one change. What is not known here is written alone.
    pub fn typed(&mut self, want: &mut Option<Want>) {
        if let Some(Want::Edit(e)) = want && e.op == "set_project" && e.key == "zipcode" && let Some(zip) = e.args["value"].as_str().map(str::trim).filter(|z| !z.is_empty()) {
            self.zip = Some(zip.to_string());
            *want = None;
        }
        // Two numbers copied together, as maps and phones give them, fill both fields.
        if let Some(Want::Edit(e)) = want && e.op == "set_project" && matches!(e.key.as_str(), "latitude" | "longitude") && let Some((a, b)) = two_numbers(e.args["value"].as_str().unwrap_or_default()) {
            (e.args, e.label) = (json!({ "field": "position", "value": format!("{a}, {b}") }), "Latitude and longitude".into());
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Project, busy: bool, want: &mut Option<Want>) {
        let now = |k: &str| p.data.get(k).map(text).unwrap_or_default().trim().to_string();
        let country = Some(now("country_code")).filter(|c| c.len() == 2).unwrap_or_else(|| "US".into());
        if let Some(zip) = self.zip.clone() {
            let r = cx.ops.read::<Spots>("place", "find", json!({ "text": zip, "country": country }));
            let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
            // 33556-1234 is a part of 33556.
            let same = |s: &Spot| !s.postal.is_empty() && plain(&zip).starts_with(&plain(&s.postal));
            if let Some(v) = &r.value {
                self.zip = None;
                *want = Some(match v.places.iter().find(|s| same(s)) {
                    Some(s) => take(&Spot { postal: zip, ..s.clone() }, &now),
                    None => { kit::toast::info(cx.ctx, format!("{zip} is not in the list of zip codes here: the city and the two numbers stay as they are.")); edit("set_project", "zipcode", "ZIP code", json!({ "field": "zipcode", "value": zip })) }
                });
            } else if r.error.is_some() { self.zip = None; *want = Some(edit("set_project", "zipcode", "ZIP code", json!({ "field": "zipcode", "value": zip }))) } else { states::busy(ui) }
        }
        // What cannot be right, each with its way out.
        let here = json!({ "city": now("city_name"), "postal": now("zipcode"), "country": now("country_code"), "lat": now("latitude"), "lng": now("longitude"), "timezone": now("timezone") });
        if let Some(c) = cx.ops.read::<Checked>("place", "check", json!({ "here": here })).value {
            for w in &c.wrong {
                states::note(ui, Icon::Warning, &w.why);
                ui.horizontal_wrapped(|ui| match w.what.as_str() {
                    "position" => {
                        let to = w.should["text"].as_str().unwrap_or_default();
                        if controls::button_with(ui, Icon::Target, &format!("Use {to}"), controls::Tone::Normal, !busy, "One moment...").on_hover_text("The middle of the zip code").clicked() { *want = Some(edit("set_project", "latitude", "Latitude and longitude", json!({ "field": "position", "value": to }))) }
                        // Or it is the code that is wrong.
                        if let (Ok(a), Ok(b)) = (now("latitude").parse::<f64>(), now("longitude").parse::<f64>()) && let Some(s) = cx.ops.read::<Spot>("place", "near", json!({ "lat": a, "lng": b })).value && !s.name.is_empty() {
                            let mut at = Spot::clone(&s); (at.lat_text, at.lng_text) = (now("latitude"), now("longitude"));
                            if controls::button_with(ui, Icon::Target, &format!("The numbers are right: use {}", s.name), controls::Tone::Normal, !busy, "One moment...").on_hover_text("Changes the city and the zip code. Near a border it can be the neighbour's code").clicked() { *want = Some(take(&at, &now)) }
                        }
                    }
                    "city" => { let to = w.should.as_str().unwrap_or_default(); if controls::button_with(ui, Icon::Edit, &format!("Use {to}"), controls::Tone::Normal, !busy, "One moment...").clicked() { *want = Some(edit("set_project", "city_name", "City", json!({ "field": "city_name", "value": to }))) } }
                    // It asks: the controller restarts.
                    "timezone" => { let to = w.should.as_str().unwrap_or_default(); if controls::button_with(ui, Icon::Clock, &format!("Change it to {}...", to.replace('_', " ")), controls::Tone::Normal, !busy, "One moment...").on_hover_text("Asks first: the controller restarts").clicked() { *want = Some(edit("set_project", "timezone", "Timezone", json!({ "field": "timezone", "value": to }))) } }
                    _ => {}
                });
            }
        }
        self.search(ui, cx, &country, busy, &now, want);
        beside(ui, cx, busy, want, false);
    }
    fn search(&mut self, ui: &mut Ui, cx: &Cx, country: &str, busy: bool, now: &impl Fn(&str) -> String, want: &mut Option<Want>) {
        let map = |ui: &mut Ui| if let Some(url) = map(now) && controls::link(ui, "Show it on a map").on_hover_text("Opens the two numbers, or the zip code, on OpenStreetMap in the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(url)) };
        // In a narrow window the link goes under the field.
        let under = crate::detail::beside(ui, "Find the place", |ui| {
            let room = ui.available_width();
            controls::named(controls::field(ui, &mut self.find, "Zip code, town, or two numbers", room.min(300.0)), "Find the place").on_hover_text("A zip code, a town, or the two numbers from a map");
            if room >= 430.0 { map(ui); false } else { true }
        });
        if under { crate::detail::beside(ui, "", map) }
        let what = self.find.trim().to_string();
        if what.chars().count() < 3 { return }
        let r = cx.ops.read::<Spots>("place", "find", json!({ "text": what, "country": country, "limit": 6 }));
        let Some(v) = &r.value else { return };
        for s in &v.places {
            let mut at = s.clone();
            // Numbers that were typed are the house; the town around them has its own middle.
            if let Some((a, b)) = two_numbers(&what) { (at.lat_text, at.lng_text) = even(&a.to_string(), &b.to_string()) }
            ui.horizontal_wrapped(|ui| {
                if controls::button_with(ui, Icon::Target, &format!("Use {}", s.name), controls::Tone::Normal, !busy, "One moment...").on_hover_text("Fills the city, the zip code and both numbers").clicked() { *want = Some(take(&at, now)); self.find.clear() }
                controls::hint(ui, &format!("{}, {}  {}", at.lat_text, at.lng_text, s.timezone.replace('_', " ")));
            });
        }
        // A street is in no list of this program: the map knows it, and gives the two numbers.
        if v.places.is_empty() || what.chars().any(|c| c.is_ascii_digit()) && what.contains(' ') && two_numbers(&what).is_none() {
            ui.horizontal_wrapped(|ui| {
                if controls::button(ui, Icon::Jump, "Look this address up on a map").on_hover_text("Opens OpenStreetMap in the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(look_up(&what))) }
                controls::hint(ui, "Then copy the two numbers from there into this field.");
            });
        }
    }
}

/// What OvrC has where the project has something else, line beside line. `owner`: the person, else the place.
pub fn beside(ui: &mut Ui, cx: &mut Cx, busy: bool, want: &mut Option<Want>, owner: bool) {
    if !cx.ops.has("ovrc") { return }
    let Some(h) = cx.ops.read::<House>("ovrc", "house", json!({})).value else { return };
    let Some(at) = &h.found else { return };
    let all: Vec<&Fact> = if owner { &h.owner } else { &h.facts }.iter().filter(|f| !f.project.is_empty() || !f.ovrc.is_empty()).collect();
    if all.is_empty() { return }
    let c = colors();
    controls::card(ui, if owner { "What OvrC has about the owner" } else { "What OvrC has about the place" }, |ui| {
        if !owner && !h.address.is_empty() { ui.horizontal_wrapped(|ui| {
            controls::hint(ui, "Address in OvrC:");
            ui.label(&h.address);
            if controls::link(ui, "Show it on a map").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(look_up(&h.address))) }
        }); }
        if all.iter().all(|f| f.same == Some(true)) { return states::note(ui, Icon::Ok, "Both say the same.") }
        let from: Vec<&&Fact> = all.iter().filter(|f| f.apart() && !f.ovrc.is_empty() && f.key != "timezone").collect();
        if from.len() > 1 && controls::button_with(ui, Icon::Cloud, "Use all of OvrC's", controls::Tone::Normal, !busy, "One moment...").on_hover_text("Writes every line that is different into the project. One undo takes it back").clicked() { *want = all_in(&from, owner) }
        // The two buttons at the end of a line stay in sight.
        let each = ((ui.available_width() - 390.0) / 2.0).clamp(80.0, 210.0);
        egui::Grid::new(("ovrc beside", owner)).num_columns(4).spacing([14.0, 5.0]).show(ui, |ui| {
            for t in ["", "Project", "OvrC", ""] { ui.label(RichText::new(t).font(small()).color(c.muted)); }
            ui.end_row();
            for f in &all {
                ui.horizontal(|ui| { match f.same { Some(true) => Icon::Ok, Some(false) => Icon::Warning, None => Icon::Info }.show(ui); ui.label(&f.name); });
                for v in [&f.project, &f.ovrc] { ui.scope(|ui| { ui.set_max_width(each); ui.add(egui::Label::new(if v.is_empty() { RichText::new("Nothing").color(c.faint) } else { RichText::new(said(f, v)) }).wrap()) }); }
                ui.horizontal(|ui| {
                    if !f.apart() { return }
                    if !f.ovrc.is_empty() && let Some(w) = into_project(f) { let r = controls::button_with(ui, Icon::None, "Use OvrC's", controls::Tone::Normal, !busy, "One moment..."); if controls::named(r, &format!("Use OvrC's {}", f.name)).clicked() { *want = Some(w) } }
                    if let Some((op, mut a)) = into_ovrc(f) {
                        let r = controls::button_with(ui, Icon::None, "Send to OvrC", controls::Tone::Quiet, !busy, "One moment...").on_hover_text("OvrC asks once more before it changes this");
                        if controls::named(r, &format!("Send {} to OvrC", f.name)).clicked() { if op == "customer_change" { a["customer"] = json!(at.customer) } else { a["location"] = json!(at.location) } *want = Some(Want::Ovrc(op, a)) }
                    }
                    if let Some(km) = f.km.filter(|k| *k > 0.0) { controls::hint(ui, &format!("{km} km apart")); }
                });
                ui.end_row();
            }
        });
    });
    ui.add_space(8.0);
}
fn said(f: &Fact, v: &str) -> String { match (f.key.as_str(), v.split_once(',')) { ("timezone", _) => v.replace('_', " "), ("position", Some((a, b))) => { let (a, b) = even(a, b); format!("{a}, {b}") } _ => v.to_string() } }
/// For this line to say in the project what OvrC says.
fn into_project(f: &Fact) -> Option<Want> {
    let v = &f.ovrc;
    // The controller restarts for a time zone: only for one that has a name.
    if f.key == "timezone" && !v.contains('/') { return None }
    let set = |field: &str, label: &str| Some(edit("set_project", field, label, json!({ "field": field, "value": v })));
    match f.key.as_str() {
        "city" => set("city_name", "City"), "postal" => set("zipcode", "ZIP code"),
        "country" => set("country", "Country"), "timezone" => set("timezone", "Timezone"),
        "position" => Some(edit("set_project", "latitude", "Latitude and longitude", json!({ "field": "position", "value": v }))),
        "name" | "phone" | "email" | "address" => Some(edit("set_information", &format!("info.owner.{}", f.key), format!("System Owner, {}", f.name), json!({ "tab": "owner", "field": f.key, "value": v }))),
        _ => None,
    }
}
/// All lines that differ in one change. The time zone stays out of it: that restarts the controller.
fn all_in(from: &[&&Fact], owner: bool) -> Option<Want> {
    if owner {
        let values: serde_json::Map<String, Value> = from.iter().map(|f| (f.key.clone(), json!(f.ovrc))).collect();
        return Some(edit("set_information", "info.owner", "System Owner", json!({ "tab": "owner", "values": values })));
    }
    let mut a = json!({});
    for f in from { match f.key.as_str() {
        "city" | "postal" | "country" => a[&f.key] = json!(f.ovrc),
        "position" => { let (x, y) = f.ovrc.split_once(',')?; (a["lat"], a["lng"]) = (json!(x.trim()), json!(y.trim())) }
        _ => {}
    } }
    Some(edit("set_place", "zipcode", "Location from OvrC", a))
}
/// What has to be asked of OvrC for it to say what the project says. The country needs its name there, and the address its
/// parts: both are changed on the page of OvrC itself.
fn into_ovrc(f: &Fact) -> Option<(&'static str, Value)> {
    let v = f.project.trim();
    if v.is_empty() { return None }
    match f.key.as_str() {
        "city" | "postal" | "timezone" => Some(("location_change", json!({ "place": { (f.key.as_str()): v } }))),
        "position" => { let (a, b) = v.split_once(',')?; Some(("location_change", json!({ "place": { "lat": a.trim().parse::<f64>().ok()?, "lng": b.trim().parse::<f64>().ok()? } }))) }
        "phone" | "email" => Some(("customer_change", json!({ (f.key.as_str()): v }))),
        "name" => Some(("customer_change", match v.rsplit_once(' ') { Some((a, b)) => json!({ "first": a, "last": b }), None => json!({ "display": v }) })),
        _ => None,
    }
}

/// What a socket in this country gives, where one number is certain.
pub fn volts(country: &str) -> Option<&'static str> {
    match country.to_ascii_uppercase().as_str() { "US" | "CA" => Some("120"), "JP" => Some("100"), "GB" | "IE" | "DE" | "FR" | "IT" | "ES" | "PT" | "NL" | "BE" | "LU" | "AT" | "CH" | "DK" | "SE" | "NO" | "FI" | "PL" | "CZ" | "GR" | "AU" | "NZ" => Some("230"), _ => None }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_numbers_show_as_many_decimals() {
        assert_eq!(even("28.1939", "-82.59"), ("28.1939".into(), "-82.5900".into()));
        assert_eq!(even("40", "-90.12345678"), ("40.000000".into(), "-90.123457".into()));
        assert_eq!(even("", "x"), ("".into(), "x".into()));
    }
}
