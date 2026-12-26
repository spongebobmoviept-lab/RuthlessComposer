//! What the open project and OvrC each say about the same house, line beside line: city, postal code, time zone, place on the map, and the owner. Where
//! they differ, one click takes the one side over into the other. Into OvrC it goes by the question of the engine (`care.rs` puts it); into the project it
//! goes like a change in System Design, and can be undone.
use super::fits::first_last;
use super::newjob_form::{country_name, spot, zone_name};
use super::shapes::{Kept, State};
use area::{Call, Cx, Jobs, Step, Value, json};
use egui::{RichText, Ui};
use kit::theme::{body_medium, small};
use kit::{Icon, colors, controls, states};
use serde::Deserialize;
use std::collections::VecDeque;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Default, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Fact { pub key: String, pub name: String, pub project: String, pub ovrc: String, /** Nothing: one of them says nothing. */ pub same: Option<bool>, pub km: Option<f64> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Found { customer: String, location: String }
/// The answer of `ovrc/house`.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct House { found: Option<Found>, pub facts: Vec<Fact>, pub owner: Vec<Fact>, #[allow(dead_code)] hub: State }

/// One line to take over.
#[derive(Clone, Debug, PartialEq)]
pub struct Take { pub fact: Fact, /** Into the project. Else into OvrC. */ pub project: bool }

/// Changes for the project that wait for a yes, or go out one after the other.
#[derive(Clone)]
struct Change { key: String, title: String, op: &'static str, args: Value }
enum Todo { House, Set(Change) }

#[derive(Default)]
pub struct Beside {
    house: Kept<House>, jobs: Jobs<Todo>, queue: VecDeque<Change>, ask: Option<kit::Ask<Vec<Fact>>>,
    /// A change of this location in OvrC was read back: the project is asked about the same, once the two were compared again.
    offer: bool,
    /// What became of the last change of the project.
    said: Option<(bool, String)>,
}
impl Beside {
    pub fn again(&mut self) { self.house.again() }
    pub fn signed_out(&mut self) { (self.house, self.offer) = Default::default() }
    pub fn open(&self) -> bool { self.ask.is_some() }
    pub fn busy(&self) -> bool { self.jobs.running(|t| matches!(t, Todo::Set(_))) }
    /// OvrC has something new about this house.
    pub fn changed(&mut self) { self.offer = true; self.house.again() }
    /// Read it. `house`: the location of the open project, empty when it is not known.
    pub fn want(&mut self, cx: &Cx, house: &str) {
        if !house.is_empty() && cx.ops.is_connected() && self.house.due(OLD).is_some() { self.jobs.start(Todo::House, cx.run("ovrc", "house", json!({}))) }
    }
    fn of(&self, location: &str) -> Option<&House> { self.house.now.as_ref().filter(|h| h.found.as_ref().is_some_and(|f| !location.is_empty() && f.location == location)) }
    fn for_customer(&self, customer: &str) -> Option<&House> { self.house.now.as_ref().filter(|h| h.found.as_ref().is_some_and(|f| !customer.is_empty() && f.customer == customer)) }

    /// Call it in every frame.
    pub fn ui(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::House, r) => self.house.take(r),
                (Todo::Set(c), Ok(v)) => {
                    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|u| Some(Call::new(u["area"].as_str().unwrap_or("system"), u["op"].as_str()?, u["args"].clone()))).collect();
                    if !back.is_empty() { cx.undo.push(Step { title: c.title.clone(), back, again: vec![Call::new("system", c.op, c.args.clone())] }) }
                    if self.queue.is_empty() { self.said = Some((true, "Done. The project has it now.".into())) }
                    cx.ops.refresh("system/project");
                    // The controller confirmed it, so the line is right without asking everybody again.
                    let key = c.key.as_str();
                    if let Some(f) = self.house.now.iter_mut().flat_map(|h| h.facts.iter_mut().chain(&mut h.owner)).find(|f| f.key == key) { (f.project, f.same, f.km) = (f.ovrc.clone(), Some(true), None) }
                }
                (Todo::Set(c), Err(e)) => {
                    // What did not go stops the rest: nobody should have to guess which half is new.
                    let left = self.queue.len();
                    self.queue.clear();
                    self.said = Some((false, format!("The project did not take this: {}. {}{}", c.title, e.message, if left > 0 { " What came after it was not sent." } else { "" })));
                    self.house.again();
                }
            }
        }
        if !self.busy() && let Some(c) = self.queue.pop_front() { self.jobs.start(Todo::Set(c.clone()), cx.run("system", c.op, c.args)) }
        if self.offer && self.house.fresh() {
            self.offer = false;
            let all: Vec<Fact> = self.house.now.iter().flat_map(|h| &h.facts).filter(|f| f.same != Some(true) && !f.ovrc.is_empty()).cloned().collect();
            if !all.is_empty() { self.ask = Some(question("Change the open project, too?", all)) }
        }
        if let Some((all, _)) = kit::Ask::show(&mut self.ask, cx.ctx) { self.said = None; self.queue.extend(all.iter().filter_map(|f| into_project(f))) }
    }
    /// Into the project: the time zone restarts the controller, so that one asks. The rest can be undone.
    pub fn put(&mut self, fact: Fact) {
        self.said = None;
        if fact.key == "timezone" { self.ask = Some(question("Change the time zone of the project?", vec![fact])) } else { self.queue.extend(into_project(&fact)) }
    }

    /// The card "The open project and OvrC" on the page of the location.
    pub fn location_card(&mut self, ui: &mut Ui, location: &str, theirs: bool) -> Option<Take> {
        let h = self.of(location)?;
        if h.facts.iter().all(|f| f.project.is_empty() && f.ovrc.is_empty()) { return None }
        let (facts, busy) = (h.facts.clone(), self.busy() || self.house.busy());
        let mut take = None;
        controls::card(ui, "The open project and OvrC", |ui| {
            let apart = facts.iter().filter(|f| f.same == Some(false)).count();
            let half = facts.iter().filter(|f| f.same.is_none() && f.project != f.ovrc).count();
            if apart > 0 { states::note(ui, Icon::Warning, &format!("They do not agree in {}. The project decides sunrise, the weather and every schedule in the house; OvrC decides what stands on its map and in its mails.", if apart == 1 { "one line".into() } else { format!("{apart} lines") })) }
            else if half > 0 { states::note(ui, Icon::Info, "One of them has nothing where the other one knows it. Take it over with one click.") }
            else { states::note(ui, Icon::Ok, "Both say the same about this house.") }
            self.told(ui);
            take = table(ui, &facts, theirs, busy);
        });
        ui.add_space(8.0);
        take
    }
    /// The owner in the project beside the customer in OvrC, inside the card of the customer.
    pub fn owner_part(&mut self, ui: &mut Ui, customer: &str, theirs: bool) -> Option<Take> {
        let facts: Vec<Fact> = self.for_customer(customer)?.owner.iter().filter(|f| !f.project.is_empty() || !f.ovrc.is_empty()).cloned().collect();
        // Nothing in the project at all is most projects: one line, and no table full of holes.
        if facts.is_empty() || facts.iter().all(|f| f.same == Some(true)) { if !facts.is_empty() { controls::hint(ui, "The open project names the same owner."); } return None }
        ui.add_space(4.0);
        controls::heading(ui, "The owner in the open project");
        let busy = self.busy() || self.house.busy();
        table(ui, &facts, theirs, busy)
    }
    pub fn told(&self, ui: &mut Ui) { if let Some((good, t)) = &self.said { states::note(ui, if *good { Icon::Ok } else { Icon::Error }, t) } }
}
fn question(title: &str, all: Vec<Fact>) -> kit::Ask<Vec<Fact>> {
    let lines: Vec<String> = all.iter().map(|f| format!("{}: {} becomes {}.", label(f), if f.project.is_empty() { "nothing".into() } else { shown(f, &f.project) }, shown(f, &f.ovrc))).collect();
    let zone = all.iter().any(|f| f.key == "timezone");
    let text = format!("OvrC and the open project are about the same house. In the project:\n\n{}{}", lines.join("\n"), if zone { "\n\nThe controller restarts when its time zone changes. Until it is back, after a few minutes, nothing in the house can be controlled." } else { "" });
    if zone { kit::Ask::danger(title, text, "Change and restart", all) } else { kit::Ask::new(title, text, "Change the project", all) }
}
fn label(f: &Fact) -> &str { match f.key.as_str() { "postal" => "Postal code", "timezone" => "Time zone", "position" => "Place on the map", _ => &f.name } }
/// A value as people say it.
fn shown(f: &Fact, v: &str) -> String { match f.key.as_str() { "timezone" => zone_name("", v), "country" => country_name(v).unwrap_or(v).to_string(), _ => v.to_string() } }
/// What has to be sent to the project for this line to say what OvrC says.
fn into_project(f: &Fact) -> Option<Change> {
    let title = format!("change {} of the project to {}", label(f).to_lowercase(), shown(f, &f.ovrc));
    let set = |field: &str, more: Value| { let mut a = json!({ "field": field, "value": f.ovrc }); if let Value::Object(m) = more { for (k, v) in m { a[k] = v } } Some(Change { key: f.key.clone(), title: title.clone(), op: "set_project", args: a }) };
    if f.ovrc.is_empty() { return None }
    match f.key.as_str() {
        "city" => set("city_name", Value::Null),
        "postal" => set("zipcode", Value::Null),
        "position" => set("position", Value::Null),
        "timezone" => set("timezone", json!({ "confirm": true })),
        "country" => set("country", json!({ "value2": country_name(&f.ovrc).unwrap_or(&f.ovrc) })),
        "name" | "phone" | "email" | "address" => Some(Change { key: f.key.clone(), title: title.replace("of the project", "of the owner in the project"), op: "set_information", args: json!({ "tab": "owner", "field": f.key, "value": f.ovrc }) }),
        _ => None,
    }
}
/// What has to be asked of OvrC for this line to say what the project says: the op, and what goes into it besides the id.
pub fn into_ovrc(f: &Fact) -> Option<(&'static str, Value)> {
    let v = f.project.trim();
    if v.is_empty() { return None }
    let place = |p: Value| Some(("location_change", json!({ "place": p })));
    match f.key.as_str() {
        "city" | "postal" | "timezone" => place(json!({ (f.key.as_str()): v })),
        "country" => place(json!({ "country_code": v.to_uppercase(), "country": country_name(v)? })),
        "position" => { let (a, b) = spot(v)?; place(json!({ "lat": a, "lng": b })) }
        // The street is the first part of what stands there, if it looks like one.
        "address" => { let s = v.split(',').next()?.trim(); s.contains(|c: char| c.is_ascii_digit()).then(|| ("location_change", json!({ "place": { "address1": s } }))) }
        "name" => Some(("customer_change", match first_last(v) { Some((a, b)) => json!({ "first": a, "last": b }), None => json!({ "display": v }) })),
        "phone" | "email" => Some(("customer_change", json!({ (f.key.as_str()): v }))),
        _ => None,
    }
}
fn table(ui: &mut Ui, facts: &[Fact], theirs: bool, busy: bool) -> Option<Take> {
    let c = colors();
    let mut take = None;
    let w = ((ui.available_width() - 150.0) / 2.0).max(90.0);
    egui::Grid::new(("beside", facts.first().map(|f| f.key.clone()))).num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.label("");
        for t in ["The open project", "OvrC"] { ui.label(RichText::new(t).font(small()).color(c.muted)); }
        ui.end_row();
        for f in facts {
            let apart = f.same == Some(false) || f.same.is_none() && f.project != f.ovrc;
            ui.horizontal(|ui| { match f.same { Some(false) => Icon::Warning, Some(true) => Icon::Ok, None => Icon::Info }.show(ui); ui.label(RichText::new(label(f)).font(small()).color(c.muted)); });
            for (mine, v) in [(true, &f.project), (false, &f.ovrc)] {
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.add(egui::Label::new(RichText::new(if v.is_empty() { "Nothing".into() } else { shown(f, v) }).font(body_medium()).color(if v.is_empty() { c.muted } else { c.strong })).wrap());
                    // "Use this one": it goes into the other one.
                    if !apart || v.is_empty() { return }
                    let can = if mine { into_ovrc(f).is_some() } else { into_project(f).is_some() };
                    if !can { return }
                    let why = if busy { "One moment..." } else if mine && theirs { "This customer belongs to another dealer, who only lets you in. OvrC is changed there" } else { "" };
                    let r = controls::button_with(ui, Icon::None, "Use this one", controls::Tone::Normal, why.is_empty(), why);
                    let (of, to) = if mine { ("the project", "OvrC. It asks first") } else { ("OvrC", "the open project") };
                    if controls::named(r, &format!("Use {of}'s {}", label(f).to_lowercase())).on_hover_text(format!("Writes it into {to}")).clicked() { take = Some(Take { fact: f.clone(), project: !mine }) }
                });
            }
            ui.end_row();
            if let (Some(km), Some(false)) = (f.km, f.same) { ui.label(""); controls::hint(ui, &format!("{km} km apart")); ui.end_row() }
        }
    });
    take
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fact(key: &str, project: &str, ovrc: &str) -> Fact { Fact { key: key.into(), name: key.into(), project: project.into(), ovrc: ovrc.into(), same: Some(false), km: None } }
    /// Each line goes with its own words, and never more than the one that was clicked.
    #[test]
    fn a_line_goes_into_the_other_one() {
        let p = |k: &str, v: &str| into_project(&fact(k, "", v)).map(|c| (c.op, c.args));
        assert_eq!(p("postal", "33556"), Some(("set_project", json!({ "field": "zipcode", "value": "33556" }))));
        assert_eq!(p("timezone", "America/New_York"), Some(("set_project", json!({ "field": "timezone", "value": "America/New_York", "confirm": true }))));
        assert_eq!(p("country", "US").unwrap().1["value2"], "United States");
        assert_eq!(p("email", "a@example.com"), Some(("set_information", json!({ "tab": "owner", "field": "email", "value": "a@example.com" }))));
        assert_eq!(p("city", ""), None, "nothing is never written over something");
        let o = |k: &str, v: &str| into_ovrc(&fact(k, v, ""));
        assert_eq!(o("position", "28.19, -82.59"), Some(("location_change", json!({ "place": { "lat": 28.19, "lng": -82.59 } }))));
        assert_eq!(o("name", "Ann Sample"), Some(("customer_change", json!({ "first": "Ann", "last": "Sample" }))));
        assert_eq!(o("name", "The Samples"), Some(("customer_change", json!({ "display": "The Samples" }))));
        assert_eq!(o("address", "1 Example Way, Exampleton"), Some(("location_change", json!({ "place": { "address1": "1 Example Way" } }))));
        assert_eq!((o("address", "Exampleton"), o("timezone", "")), (None, None));
    }
}
