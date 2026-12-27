//! Putting a plan on the controller: the question, how far it is, and what the controller says it has.
use crate::data::{Load, Place};
use area::{Cx, Job, Value, json};
use egui::{Align, Layout, ProgressBar, Ui};
use kit::{Icon, colors, controls, dialog, states};
use std::time::Duration;

/// What is on the controller now.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct There { devices: usize, agents: usize }

/// Where somebody goes from here.
pub enum Go { Act(crate::Act), /** The place of the house. */ Where, /** Only the differences. */ Sides, /** These rooms and devices of the project go into the plan. */ Add(Vec<i64>) }
/// Something of the project, by its number.
#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
struct Item { id: Value, name: String }
impl Item { fn id(&self) -> i64 { self.id.as_i64().or_else(|| self.id.as_str()?.parse().ok()).unwrap_or(0) } }
fn items(v: &Value) -> Vec<Item> { v["items"].as_array().into_iter().flatten().filter_map(|i| serde_json::from_value(i.clone()).ok()).collect() }

/// What is said of a plan with made-up devices.
pub const PRETEND: &str = "These devices only pretend. Load this on a test controller, never on a real house.";

#[derive(Default)]
pub struct Send {
    /// The plan it is about, as long as the dialog is open.
    plan: Option<String>,
    size: String,
    /// How many of its devices have no driver yet.
    waiting: usize,
    typed: String,
    job: Option<Job>,
    /// The table of what was checked is open.
    table: bool,
    /// It has devices that only pretend.
    pretend: bool,
    /// What stopped it before it began.
    error: Option<String>,
    /// The run before this one: its end is no news.
    before: u64,
    asked: bool,
    /// It was loaded before, so what was added on the controller since then has a name.
    known: bool,
    looks: Option<Job>,
    lost: Option<Result<(Vec<String>, Vec<Item>), String>>,
    /// It was made from the house that is connected, and so many scripts of it are not in the plan.
    made: Option<usize>,
    /// The owner, the dealer and the notes of the project do not come back.
    forget: bool,
}

impl Send {
    pub fn begin(&mut self, plan: &str, size: String, waiting: usize, pretend: bool, known: bool) { *self = Send { plan: Some(plan.into()), size, waiting, pretend, known, ..Default::default() } }
    /// It was made from the house on this controller: loading it takes away what a plan cannot hold.
    pub fn made(&mut self, scripts: usize) { self.made = Some(scripts) }
    /// Something of the project came into the plan: what would be lost is asked again.
    pub fn again(&mut self) { (self.looks, self.lost) = (None, None) }
    /// It runs, and the dialog was put away.
    pub fn runs(&self) -> bool { self.job.is_some() && self.plan.is_none() }
    pub fn back(&mut self, plan: &str) { self.plan = Some(plan.into()) }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Go> {
        let load = cx.ops.read::<Load>("plan", "load_status", json!({})).value;
        if let Some(r) = self.job.as_mut().and_then(Job::take) { self.job = None; cx.ops.refresh("plan/load_status"); cx.ops.refresh("plan/open"); if let Err(e) = r && e.code != "timeout" { self.error = Some(e.message) } }
        let running = self.job.is_some() || load.as_ref().is_some_and(|l| l.state == "running");
        if running { ui.ctx().request_repaint_after(Duration::from_millis(700)); cx.ops.refresh("plan/load_status") }
        let name = self.plan.clone()?;
        if !self.asked { return self.question(ui, cx, &name, load.as_deref()) }
        let done = load.as_ref().filter(|l| l.id != self.before && l.state == "done").filter(|_| !running);
        let title = if running { format!("Loading {name}") } else if done.is_some_and(|l| all_right(&l.result)) { format!("{name} is loaded") } else if done.is_some() { "Not everything arrived".into() } else { format!("{name} was not loaded") };
        let (mut go, mut act, mut close) = (None, None, false);
        let open = dialog::show(ui.ctx(), &title, 560.0, |ui| {
            if running { return progress(ui, load.as_deref().filter(|l| l.state == "running")) }
            match done { Some(l) => if let Some(a) = arrived(ui, &l.result, &self.size, &mut self.table) { act = Some(a) }, None => states::note(ui, Icon::Error, self.error.as_deref().or(load.as_ref().and_then(|l| l.error.as_deref())).unwrap_or("It stopped, and nobody knows why. The log has more.")) }
        }, |ui| {
            if running { close = controls::button(ui, Icon::None, "Hide").on_hover_text("It goes on").clicked(); return }
            if done.is_some() && controls::primary(ui, Icon::AreaSystem, "Go to System Design").clicked() { go = Some(Go::Act(crate::Act::Open(vec![area::Msg::Show("system")]))) }
            close = controls::button(ui, Icon::None, "Close").clicked();
        });
        if let Some(a) = act { go = Some(Go::Act(a)) }
        if go.is_some() || close || !open { self.plan = None; if !running { self.error = None } }
        go
    }

    fn question(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, load: Option<&Load>) -> Option<Go> {
        let mut go = None;
        let there = cx.shared.project.trim().to_string();
        let empty = cx.ops.read::<There>("system", "tree", json!({})).value.is_some_and(|t| t.devices == 0 && t.agents == 0);
        // Somebody's house is not replaced by one click too many. A new controller has nothing to lose.
        let sure = there.is_empty() || empty || self.typed.trim().eq_ignore_ascii_case(&there);
        if self.known && self.lost.is_none() && self.looks.is_none() { self.looks = Some(cx.run("plan", "lost", json!({ "name": name }))) }
        if let Some(r) = self.looks.as_mut().and_then(Job::take) { (self.looks, self.lost) = (None, Some(r.map(|v| (names(&v), items(&v))).map_err(|e| e.message))) }
        let (known, lost, made) = (self.known, &self.lost, self.made);
        // Where the house is, and whose it is: what the plan leaves out is taken from the project that is there.
        let place = cx.ops.read::<Place>("plan", "place", json!({ "name": name })).value;
        let forget = &mut self.forget;
        let (mut yes, mut no) = (false, false);
        let typed = &mut self.typed;
        let (size, waiting, pretend) = (&self.size, self.waiting, self.pretend);
        let open = dialog::show(ui.ctx(), &format!("Load {name} onto the controller?"), 520.0, |ui| {
            ui.label(format!("It gets {size}, with all connections and everything that happens by itself."));
            if waiting > 0 { ui.add_space(4.0); controls::hint(ui, &format!("{} without a driver {} left out for now. {} under To do.", crate::data::many(waiting, "device"), if waiting == 1 { "is" } else { "are" }, if waiting == 1 { "It is" } else { "They are" })); }
            if pretend { ui.add_space(4.0); states::note(ui, Icon::Warning, PRETEND) }
            if let Some(p) = &place {
                if !p.fill.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Edit, &format!("Filled in for you: {}.", filled(p))) }
                for m in &p.missing { ui.add_space(4.0); states::note(ui, Icon::Warning, &format!("Nobody knows it: {}.", m.trim_end_matches('.'))) }
                if !p.missing.is_empty() && controls::button(ui, Icon::Target, "Set the place...").clicked() { go = Some(Go::Where) }
            }
            ui.add_space(6.0);
            if empty { states::note(ui, Icon::Ok, "The controller is still empty, so nothing is lost."); return }
            if there.is_empty() { states::note(ui, Icon::Info, "Whatever is on the controller now is replaced. A full backup of it is made first."); return }
            states::note(ui, Icon::Warning, &format!("The controller holds {there} now. All of it is replaced: rooms, devices, connections, programming and settings. A full backup is made first; Tools, Backup brings it back."));
            ui.add_space(4.0);
            controls::hint(ui, "Programming and settings you changed in the project go too.");
            if let Some(p) = place.as_ref().filter(|p| !p.information.is_empty()) {
                let mut keep = !*forget;
                if controls::switch(ui, &mut keep, &format!("Put back the Information of this project: {}", p.information.join(", "))).on_hover_text("Off when this is another house with another owner").changed() { *forget = !keep }
            }
            if let Some(n) = made {
                states::note(ui, Icon::Warning, &if n > 0 { format!("This plan was made from this house, and {} of it {} not in the plan. Loading takes them away.", crate::data::many(n, "script"), if n == 1 { "is" } else { "are" }) } else { "This plan was made from this house. Loading writes the whole house new, though only a few things may differ.".into() });
                if controls::button(ui, Icon::AreaConnections, "Send only the differences").on_hover_text("Shows the plan and the house side by side. The rest of the house stays as it is").clicked() { go = Some(Go::Sides) }
            }
            if known { match lost {
                None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking at what would be lost..."); }); }
                Some(Err(e)) => { controls::hint(ui, &format!("What would be lost could not be looked up: {e}")); }
                Some(Ok((v, items))) => if !v.is_empty() {
                    states::note(ui, Icon::Warning, &format!("On the controller but not in this plan, so {}: {}.", if v.len() == 1 { "it goes" } else { "they go" }, some(v)));
                    if !items.is_empty() && controls::button(ui, Icon::Download, if items.len() == 1 { "Add it to the plan" } else { "Add them to the plan" }).on_hover_text("Then loading brings it back").clicked() { go = Some(Go::Add(items.iter().map(Item::id).collect())) }
                },
            } }
            ui.add_space(4.0);
            controls::hint(ui, &format!("Type {there} to go on"));
            let r = controls::named(controls::field(ui, typed, "", 0.0), "Name of the project that is replaced");
            controls::start_here(r);
        }, |ui| {
            yes = controls::button_with(ui, Icon::Upload, "Load Project", if empty { controls::Tone::Primary } else { controls::Tone::Danger }, sure, "Type the name of the project first").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if yes {
            self.before = load.map_or(0, |l| l.id);
            self.asked = true;
            self.job = Some(cx.run("plan", "load", if self.forget { json!({ "name": name, "keep_information": false, "confirm": true }) } else { json!({ "name": name, "confirm": true }) }));
            cx.ops.refresh("plan/load_status");
        }
        if no || !open || matches!(go, Some(Go::Where | Go::Sides)) { self.plan = None }
        go
    }
}
/// "zip code 80202 (from the project on the controller), time zone ...".
fn filled(p: &Place) -> String {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for f in &p.fill {
        let v = match &f.value { Value::String(s) => s.replace('_', " "), v => v.to_string() };
        let one = format!("{} {v}", f.what.to_lowercase());
        match out.iter_mut().find(|x| x.0 == f.from) { Some(x) => x.1.push(one), None => out.push((f.from.clone(), vec![one])) }
    }
    out.into_iter().map(|(from, all)| format!("{} from {from}", all.join(", "))).collect::<Vec<_>>().join("; ")
}

/// The names in an answer of `lost`.
fn names(v: &Value) -> Vec<String> { v["names"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() }
/// "Den Fan, Office Thermostat and 3 more".
fn some(v: &[String]) -> String { if v.len() > 6 { format!("{} and {} more", v[..5].join(", "), v.len() - 5) } else { v.join(", ") } }

/// The controller held against the plan, whenever somebody asks.
#[derive(Default)]
pub struct Compare { plan: Option<String>, table: Option<Job>, more: Option<Job>, found: Option<Result<Value, String>>, lost: Vec<String>, items: Vec<Item> }
impl Compare {
    pub fn begin(&mut self, cx: &mut Cx, plan: &str) { *self = Compare { plan: Some(plan.into()), table: Some(cx.run("plan", "compare", json!({ "name": plan }))), more: Some(cx.run("plan", "lost", json!({ "name": plan }))), ..Default::default() } }
    /// Something of the project came into the plan: it is no longer missing there.
    pub fn again(&mut self, cx: &mut Cx) { if let Some(p) = self.plan.clone() { self.begin(cx, &p) } }
    pub fn show(&mut self, ui: &mut Ui, busy: bool) -> Option<Go> {
        let plan = self.plan.clone()?;
        let mut go = None;
        if let Some(r) = self.table.as_mut().and_then(Job::take) { (self.table, self.found) = (None, Some(r.map_err(|e| e.message))) }
        if let Some(r) = self.more.as_mut().and_then(Job::take) { self.more = None; if let Ok(v) = r { (self.lost, self.items) = (names(&v), items(&v)) } }
        let mut close = false;
        let open = dialog::show(ui.ctx(), &format!("{plan} and the controller"), 560.0, |ui| match &self.found {
            None => { ui.horizontal(|ui| { states::busy(ui); ui.label("Asking the controller..."); }); }
            Some(Err(e)) => states::note(ui, Icon::Error, e),
            Some(Ok(v)) => {
                if all_right(v) { states::note(ui, Icon::Ok, "Everything in this plan is on the controller.") } else { states::note(ui, Icon::Warning, "Not everything in this plan is on the controller any more.") }
                if self.more.is_some() { states::busy(ui) }
                if !self.lost.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Info, &format!("On the controller but not in this plan: {}.", some(&self.lost))) }
                for i in self.items.iter().take(12) { ui.horizontal(|ui| {
                    ui.label(&i.name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if controls::named(controls::button(ui, Icon::Eye, "Show"), &format!("Show {}", i.name)).on_hover_text("In System Design").clicked() { go = Some(Go::Act(crate::Act::Open(vec![area::Msg::OpenItem { area: "system", id: i.id() }]))) }
                        if controls::named(controls::button_with(ui, Icon::Download, "Add to the plan", controls::Tone::Normal, !busy, "One moment"), &format!("Add {} to the plan", i.name)).clicked() { go = Some(Go::Add(vec![i.id()])) }
                    });
                }); }
                if self.items.len() > 12 { controls::hint(ui, &format!("{} more. The view side by side has all of them.", self.items.len() - 12)); }
                if controls::link(ui, "Plan and house side by side").clicked() { go = Some(Go::Sides) }
                ui.add_space(6.0);
                checked(ui, v);
                ui.add_space(4.0);
                controls::hint(ui, "Scripts are compared by their number of lines, not line by line.");
            }
        }, |ui| close = controls::button(ui, Icon::None, "Close").clicked());
        if close || !open || go.as_ref().is_some_and(|g| !matches!(g, Go::Add(_))) { *self = Compare::default() }
        go
    }
}

fn progress(ui: &mut Ui, l: Option<&Load>) {
    let (stage, done, total) = l.map_or(("Writing the project", 0.0, 0.0), |l| (l.stage.as_str(), l.done, l.total));
    ui.horizontal(|ui| {
        states::busy(ui);
        ui.label(if stage.is_empty() { "Getting ready" } else { stage });
        if total > 0.0 { ui.with_layout(Layout::right_to_left(Align::Center), |ui| controls::hint(ui, &format!("{done:.0} of {total:.0}"))); }
    });
    ui.add_space(4.0);
    ui.add(ProgressBar::new(if total > 0.0 { done / total } else { 0.0 }).desired_height(6.0));
    ui.add_space(4.0);
    controls::hint(ui, "Leave the controller and this program on until this is finished.");
}

/// The rows of what was checked: the key of the answer, and what it is called here.
const NAMES: [(&str, &str); 15] = [("items", "Items in the project"), ("place", "Where the house is"), ("keys", "Keys of keypads"), ("schedules", "Schedules"), ("rooms", "Rooms that answer"), ("connections", "Connections"), ("connected_to_what_was_meant", "Connected to the wrong place"), ("connection_names", "Connections with another name"), ("scenes", "Scenes"), ("variables", "Variables"), ("scripts", "Scripts"), ("agents", "Timers, macros, messages and the like"), ("addresses", "Network addresses"), ("properties", "Properties of drivers"), ("more_parts", "Extra parts of devices")];
/// Everything is there, and it says so itself.
fn all_right(v: &Value) -> bool { v["right"].as_bool() == Some(true) }

/// What came of it. `size`: what the plan has, in the words of its page. `open`: the table of what was checked is shown.
fn arrived(ui: &mut Ui, v: &Value, size: &str, open: &mut bool) -> Option<crate::Act> {
    let mut act = None;
    let good = all_right(v);
    if good {
        states::note(ui, Icon::Ok, &format!("Everything arrived: {size}."));
        ui.add_space(4.0);
        if controls::link(ui, if *open { "Hide what was checked" } else { "What was checked" }).clicked() { *open = !*open }
    }
    if *open || !good { checked(ui, v) }
    let left: Vec<crate::data::Todo> = serde_json::from_value(v["left_to_do_in_the_house"].clone()).unwrap_or_default();
    if !left.is_empty() {
        ui.add_space(8.0);
        controls::heading(ui, "On site, after loading");
        for t in &left { crate::points::onsite(ui, t, crate::data::said, true, &mut act) }
    }
    // What was put back beside the house, only when it did not work.
    for (k, what) in [("information", "The owner, the dealer and the notes were not put back"), ("labels", "The drawings, racks and labels are not on the system")] {
        let b = &v["beside"][k];
        if b["kept"].as_bool() == Some(false) {
            ui.add_space(4.0);
            states::note(ui, Icon::Warning, &match b["why"].as_str() { Some(w) => format!("{what}: {w}"), None => format!("{what}.") });
            if k == "information" && controls::button(ui, Icon::AreaSystem, "Open Information").clicked() { act = Some(crate::Act::Open(vec![area::Msg::Show("system"), area::Msg::Other { to: "system", what: "tab", data: json!("information") }])) }
        }
    }
    if v["was_there"].is_string() { ui.add_space(6.0); controls::hint(ui, "What was on the controller before is under Tools, Backup."); }
    act
}
/// The table of what the controller was asked for.
pub fn checked(ui: &mut Ui, v: &Value) {
    let c = colors();
    let named = v["by"] == "name";
    controls::hint(ui, if named { "This plan was not loaded onto this controller, so everything is compared by its name." } else { "Counted in the project file, which has more entries than the plan." });
    ui.add_space(4.0);
    for (k, name) in NAMES {
        let r = &v["compare"][k];
        let (Some(want), Some(right)) = (r["want"].as_u64(), r["right"].as_u64()) else { continue };
        let ok = want == right;
        // These two are only worth a line when something is wrong with them.
        let fault = matches!(k, "connected_to_what_was_meant" | "connection_names");
        if want == 0 || fault && ok { continue }
        ui.horizontal(|ui| {
            (if ok { Icon::Ok } else { Icon::Warning }).show_with(ui, kit::sizes().icon, if ok { c.ok } else { c.warn });
            ui.label(name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(if fault { (want - right).to_string() } else if ok { format!("all {want}") } else { format!("{right} of {want}") }));
        });
        let wrong: Vec<&str> = r["wrong"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let more = r["more"].as_u64().unwrap_or(0);
        // A load says these below, with the reason.
        let told = k == "more_parts" || k == "properties" && !v["properties"].is_null();
        if !wrong.is_empty() && !told { controls::hint(ui, &format!("{}{}{}", if fault { "" } else if named || matches!(k, "keys" | "properties") { "Different: " } else if k == "rooms" { "No answer from: " } else { "Missing: " }, wrong.join("; "), if more > 0 { format!(" and {more} more") } else { String::new() })); }
    }
    for l in not_set(&v["settings_refused"], &v["properties"], &v["not_put_on_the_controller"]) { states::note(ui, Icon::Warning, &l) }
}
/// Everything a load did not give the drivers, in a line each. The answer of a load and what is kept of it have the same parts.
pub fn not_set(settings: &Value, properties: &Value, left_out: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut all: Vec<String> = settings.as_array().into_iter().flatten().map(|s| format!("{}: the setting {} was not taken. {}", text(&s["device"]), text(&s["setting"]), text(&s["why"]))).collect();
    all.extend(properties_left(properties));
    let out = |k: &str| left_out.as_array().into_iter().flatten().flat_map(|d| d[k].as_array().into_iter().flatten().map(|n| format!("{} ({})", text(&d["device"]), text(n))).collect::<Vec<_>>()).collect::<Vec<_>>();
    let (props, parts) = (out("properties"), out("parts"));
    if !props.is_empty() { all.push(format!("Left out of this load: {}.", some(&props))) }
    if !parts.is_empty() { all.push(format!("Extra parts a load does not put on, add them in System Design: {}.", some(&parts))) }
    all
}
/// What the drivers did not take of the properties of the plan, in a line each: the ones with the same reason together.
fn properties_left(p: &Value) -> Vec<String> {
    let mut by: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    let name = |r: &Value| format!("{} ({})", r["device"].as_str().unwrap_or(""), r["property"].as_str().unwrap_or(""));
    for r in p["refused"].as_array().into_iter().flatten() { by.entry(r["why"].as_str().unwrap_or("").trim_end_matches('.')).or_default().push(name(r)) }
    let mut all: Vec<String> = by.iter().map(|(why, l)| format!("Not set: {}. Reason: {why}.", some(l))).collect();
    let again: Vec<String> = p["changed_again"].as_array().into_iter().flatten().map(name).collect();
    if !again.is_empty() { all.push(format!("Set, but the driver shows something else now: {}.", some(&again))) }
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_list_is_cut() {
        let v: Vec<String> = (1..=8).map(|i| format!("F{i}")).collect();
        assert_eq!((super::some(&v), super::some(&v[..2])), ("F1, F2, F3, F4, F5 and 3 more".into(), "F1, F2".into()));
    }
    #[test]
    fn a_property_that_was_not_set_is_named_with_its_reason() {
        let one = |n: &str, why: &str| area::json!({ "device": "Den/TV", "property": n, "why": why });
        let v = area::json!({ "refused": [one("Mode", "it is a number"), one("Range", "it is a number"), one("Nope", "no such property.")], "changed_again": [one("Note", "")] });
        assert_eq!(super::properties_left(&v), ["Not set: Den/TV (Mode), Den/TV (Range). Reason: it is a number.", "Not set: Den/TV (Nope). Reason: no such property.", "Set, but the driver shows something else now: Den/TV (Note)."]);
        assert!(super::properties_left(&area::json!({ "refused": [], "changed_again": [] })).is_empty() && super::properties_left(&area::Value::Null).is_empty());
    }
    #[test]
    fn what_was_left_out_is_named_too() {
        let v = super::not_set(&area::json!([{ "device": "Den/TV", "setting": "Zone", "why": "No." }]), &area::Value::Null, &area::json!([{ "device": "Den/Pad", "properties": ["Mode"], "parts": ["Second Screen"] }]));
        assert_eq!(v, ["Den/TV: the setting Zone was not taken. No.", "Left out of this load: Den/Pad (Mode).", "Extra parts a load does not put on, add them in System Design: Den/Pad (Second Screen)."]);
        assert!(super::not_set(&area::Value::Null, &area::Value::Null, &area::Value::Null).is_empty());
    }
    #[test]
    fn only_the_whole_truth_is_green() {
        let v = area::json!({ "right": false, "compare": { "items": { "want": 5, "right": 5 }, "connection_names": { "want": 3, "right": 2 } } });
        assert!(!super::all_right(&v) && !super::all_right(&area::json!({})) && super::all_right(&area::json!({ "right": true })));
    }
}
