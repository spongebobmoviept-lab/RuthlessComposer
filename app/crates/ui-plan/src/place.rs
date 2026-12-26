//! Where the house of a plan is: its town, zip code, time zone and place on the map, beside what the connected project and
//! OvrC say. Sunrise, sunset and the clock of the house come from it, so a wrong one makes every light go on at the wrong time.
use crate::data::Place;
use area::{Cx, Value, json};
use egui::{RichText, Ui};
use kit::theme::{colors, small};
use kit::{Icon, controls, dialog, states};
use serde::Deserialize;

/// A town as `place/find` has it.
#[derive(Debug, Clone, Default, Deserialize)]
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
struct Wrong { what: String, why: String }
/// The words of [`c4_area_plan::place::asked`]: how the plan, the project and OvrC say the same.
const LINES: [(&str, &str); 5] = [("city", "City"), ("postal", "Zip code"), ("country", "Country"), ("timezone", "Time zone"), ("at", "On the map")];

#[derive(Default)]
pub struct Where { plan: Option<String>, find: String }

fn text(v: &Value, k: &str) -> String { match &v[k] { Value::String(s) => s.trim().into(), Value::Number(n) => n.to_string(), _ => String::new() } }
/// One line of one of the three, as it is shown.
fn line(v: &Value, k: &str) -> String {
    if k != "at" { return text(v, k).replace('_', " ") }
    match (v["lat"].as_f64().or_else(|| text(v, "lat").parse().ok()), v["lng"].as_f64().or_else(|| text(v, "lng").parse().ok())) { (Some(a), Some(b)) if (a, b) != (0.0, 0.0) => format!("{a:.4}, {b:.4}"), _ => String::new() }
}
/// The same place, though one was measured at the door and the other at the street.
fn same(k: &str, a: &str, b: &str) -> bool {
    let two = |t: &str| t.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?)));
    match (k, two(a), two(b)) { ("at", Some(a), Some(b)) => (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, ("postal", ..) => a.chars().take(5).eq(b.chars().take(5)), _ => a.eq_ignore_ascii_case(b) }
}
/// What goes into the plan so that it says the same as the project or OvrC.
fn taken(v: &Value) -> Vec<(&'static str, Value)> {
    let mut out: Vec<(&str, Value)> = [("city", "city"), ("zip", "postal"), ("country", "country"), ("timezone", "timezone")].into_iter().map(|(p, k)| (p, text(v, k))).filter(|x| !x.1.is_empty()).map(|(p, t)| (p, json!(t))).collect();
    if let Some((a, b)) = line(v, "at").split_once(',').map(|_| (text(v, "lat"), text(v, "lng"))) { out.extend([("latitude", json!(a)), ("longitude", json!(b))]) }
    out
}
/// Writes them into a plan.
pub fn change(plan: &mut Value, all: &[(&'static str, Value)]) -> bool { let was = plan.clone(); for (k, v) in all { plan[*k] = v.clone() } *plan != was }

/// What OvrC has for the house that is open, in the words of the others. Nothing when it does not know it.
fn ovrc(cx: &Cx) -> Option<Value> {
    if !cx.ops.has("ovrc") || !cx.ops.is_connected() { return None }
    let h = cx.ops.read::<Value>("ovrc", "house", json!({})).value?;
    let p = h["place"].as_object()?;
    Some(json!({ "city": p.get("city"), "postal": p.get("postal"), "country": p.get("country_code"), "timezone": p.get("timezone"), "lat": p.get("lat"), "lng": p.get("lng") }))
}

impl Where {
    pub fn begin(&mut self, plan: &str) { *self = Where { plan: Some(plan.into()), ..Default::default() } }
    /// What somebody chose: the plan, and what goes into it.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<(String, Vec<(&'static str, Value)>)> {
        let plan = self.plan.clone()?;
        let read = cx.ops.read::<Place>("plan", "place", json!({ "name": plan }));
        let theirs = ovrc(cx);
        let there = cx.shared.project.trim().to_string();
        let (mut take, mut close) = (None, false);
        let find = &mut self.find;
        let open = dialog::show(ui.ctx(), &format!("Where is {plan}?"), 640.0, |ui| {
            controls::hint(ui, "Sunrise, sunset and the clock of the house come from its place. When it is wrong, every light that goes by the sun goes at the wrong time.");
            ui.add_space(6.0);
            let Some(v) = read.show(ui, cx.ops, "Looking it up...") else { return };
            let sides: Vec<(&str, String, &Value)> = [Some(("Plan", "Plan".to_string(), &v.plan)), v.house.as_ref().map(|h| ("the project", if there.is_empty() { "Project".into() } else { there.clone() }, h)), theirs.as_ref().map(|o| ("OvrC", "OvrC".to_string(), o))].into_iter().flatten().collect();
            let c = colors();
            egui::Grid::new("plan place").num_columns(5).spacing([18.0, 6.0]).show(ui, |ui| {
                for t in ["", ""].into_iter().chain(sides.iter().map(|s| s.1.as_str())) { ui.label(RichText::new(t).font(small()).color(c.muted)); }
                ui.end_row();
                for (k, name) in LINES {
                    let all: Vec<String> = sides.iter().map(|s| line(s.2, k)).collect();
                    let said: Vec<&String> = all.iter().filter(|t| !t.is_empty()).collect();
                    let agree = said.windows(2).all(|w| same(k, w[0], w[1]));
                    if all[0].is_empty() || !agree { Icon::Warning } else { Icon::Ok }.show(ui);
                    ui.label(name);
                    for t in &all { ui.label(if t.is_empty() { RichText::new("Nothing").color(c.faint) } else { RichText::new(t) }); }
                    ui.end_row();
                }
            });
            // Whether the plan fits together by itself: a zip code of Florida with the clock of Denver.
            if cx.ops.has("place") && let Some(w) = cx.ops.read::<Checked>("place", "check", json!({ "here": v.plan })).value { for w in &w.wrong { ui.add_space(4.0); states::note(ui, Icon::Warning, &format!("{}: {}", w.what, w.why)) } }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (key, _, x) in sides.iter().skip(1) {
                    let new = taken(x);
                    let differs = LINES.iter().any(|(k, _)| { let (a, b) = (line(&v.plan, k), line(x, k)); !b.is_empty() && (a.is_empty() || !same(k, &a, &b)) });
                    if controls::button_with(ui, Icon::Download, &format!("Take it from {key}"), if v.missing.is_empty() { controls::Tone::Normal } else { controls::Tone::Primary }, differs, "The plan says the same already").clicked() { take = Some(new) }
                }
            });
            ui.add_space(8.0);
            controls::named(controls::field(ui, find, "A zip code, a town, or the two numbers from a map", 0.0), "Find the place");
            let what = find.trim().to_string();
            if what.chars().count() > 2 {
                let r = cx.ops.read::<Spots>("place", "find", json!({ "text": what, "limit": 5 }));
                match &r.value {
                    Some(f) => { for s in &f.places { ui.horizontal(|ui| {
                        if controls::button(ui, Icon::Target, &format!("Use {}", s.name)).clicked() { take = Some(taken(&json!({ "city": s.city, "postal": s.postal, "country": s.country, "timezone": s.timezone, "lat": s.lat_text, "lng": s.lng_text }))) }
                        controls::hint(ui, &s.timezone.replace('_', " "));
                    }); } if f.places.is_empty() { controls::hint(ui, "No place of this name. The zip code finds it as a rule."); } }
                    None => if r.busy { states::busy(ui) } else if let Some(e) = &r.error { states::note(ui, Icon::Warning, &e.message) },
                }
            }
        }, |ui| close = controls::button(ui, Icon::None, "Close").clicked());
        if take.is_some() { self.find.clear() }
        if close || !open { self.plan = None }
        take.map(|t| (plan, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_zeros_are_no_place() {
        assert_eq!((line(&json!({ "lat": 0.0, "lng": 0.0 }), "at"), line(&json!({ "lat": "28.19", "lng": -82.59 }), "at")), (String::new(), "28.1900, -82.5900".into()));
        assert!(same("at", "28.1900, -82.5900", "28.1921, -82.5870") && !same("at", "28.1900, -82.5900", "39.7500, -104.9900") && same("postal", "33556", "33556-1234"));
        let mut p = json!({ "house": "X" });
        assert!(change(&mut p, &taken(&json!({ "city": "Odessa", "postal": "33556", "country": "", "lat": 0, "lng": 0 }))) && p == json!({ "house": "X", "city": "Odessa", "zip": "33556" }));
    }
}
