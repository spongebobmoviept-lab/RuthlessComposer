//! Scenes, schedules, scripts, timers, macros, messages and variables, made and changed by hand: the pane at the right of
//! the tabs Scenes and Programming. What is clicked at the left is open here, and every change goes into the plan at once.
//!
//! The changes themselves are in `c4_area_plan::hand`; this file only asks.
use crate::data::{Can, Device, Line, Look, many};
use crate::levels;
use area::{Cx, Value, json};
use c4_area_plan::hand::{self, Do, free};
use egui::{CornerRadius, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use kit::pickers::{Item, pick};
use kit::theme::{colors, sizes};
use kit::{Icon, controls, menu};

/// A change: what Undo calls it, and what goes into the plan.
pub type Did = (String, Vec<Do>);

/// What was clicked in the list at the left.
#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    Change(levels::Change),
    /// A scene, a script: "/scenes/1", "/scripts/2".
    Open(String),
    /// A line of a script: the script, and the line.
    Step(String, String),
    Copy(String),
    Delete(String),
}

/// What can be added, in the order of the menu.
pub const KINDS: [(&str, &str, Icon); 6] = [("scripts", "Script...", Icon::Event), ("schedules", "Schedule", Icon::Scheduler), ("timers", "Timer", Icon::Timer), ("macros", "Macro", Icon::Macro), ("messages", "Message", Icon::Notification), ("variables", "Variable", Icon::Variable)];

#[derive(Default)]
pub struct Hand {
    /// What is open: "/scripts/2".
    pub open: Option<String>,
    /// The line of it that is open: "/scripts/2/do/1".
    pub step: Option<String>,
    /// A script that starts with something else as soon as all of it was said. Of a new script there is only this.
    when: Option<Value>,
    /// A command for a device, until it is known which.
    draft: Option<(String, usize, Value)>,
    /// What is searched among the lights.
    find: String,
}

fn t(v: &Value, k: &str) -> String { match &v[k] { Value::String(s) => s.clone(), Value::Null => String::new(), Value::Bool(b) => if *b { "yes" } else { "no" }.into(), v => v.to_string() } }
fn all<'a>(p: &'a Value, part: &str) -> &'a [Value] { p[part].as_array().map_or(&[], Vec::as_slice) }
fn names(p: &Value, part: &str) -> Vec<String> { all(p, part).iter().map(|x| t(x, "name")).collect() }
/// "/scripts/2/do/1" is in the part "scripts", number 2.
pub fn spot(at: &str) -> Option<(&str, usize)> { let mut s = at.split('/').skip(1); Some((s.next()?, s.next()?.parse().ok()?)) }
fn set(at: &str, key: &str, to: Value) -> Do { Do::Set { at: at.into(), key: key.into(), to } }

/// One line of a list with a search: what it stands for, how it is called, and a quiet word.
struct Choice { is: String, item: Item }
fn choice(is: impl Into<String>, label: impl Into<String>, detail: impl Into<String>, icon: Icon) -> Choice { Choice { is: is.into(), item: Item::new(0, label, detail, icon) } }
/// Pick one of many. Something that is not in the list any more is shown all the same.
fn one_of(ui: &mut Ui, id: &str, now: &str, mut all: Vec<Choice>, hint: &str) -> Option<String> {
    if !now.is_empty() && !all.iter().any(|c| c.is.eq_ignore_ascii_case(now)) { all.insert(0, choice(now, now, "not in the plan", Icon::Warning)) }
    for (i, c) in all.iter_mut().enumerate() { c.item.id = i as i64 }
    let was = all.iter().position(|c| c.is.eq_ignore_ascii_case(now)).map(|i| i as i64);
    let mut v = was;
    let items: Vec<Item> = all.iter().map(|c| c.item.clone()).collect();
    (pick(ui, id, &mut v, &items, hint, 0.0) && v != was).then(|| v.and_then(|i| all.get(i as usize)).map(|c| c.is.clone())).flatten()
}
/// One of a few words.
fn way(ui: &mut Ui, name: &str, now: &str, all: &[(&str, &str)]) -> Option<String> {
    let mut v = now.to_string();
    let mut all: Vec<(String, &str)> = all.iter().map(|a| (a.0.to_string(), a.1)).collect();
    if !all.iter().any(|a| a.0 == now) { all.insert(0, (now.into(), now)) }
    controls::choice(ui, name, &mut v, &all, 0.0).then_some(v)
}
/// A device that is known by a name of a plan: "Kitchen/Cans", or "Cans" when only one is called that, or one in this room.
fn device<'a>(look: &'a Look, name: &str, room: &str) -> Option<&'a Device> {
    let same = |a: &str| a.eq_ignore_ascii_case(name.trim());
    look.devices().find(|d| d.full.eq_ignore_ascii_case(&format!("{room}/{name}"))).or_else(|| look.devices().find(|d| same(&d.full))).or_else(|| { let mut v = look.devices().filter(|d| same(&d.name) || !d.key.is_empty() && same(&d.key)); v.next().filter(|_| v.next().is_none()) })
}
fn full(look: &Look, name: &str, room: &str) -> String { device(look, name, room).map_or(name.to_string(), |d| d.full.clone()) }
fn some(look: &Look, which: impl Fn(&Device) -> bool) -> Vec<Choice> { look.devices().filter(|d| which(d)).map(|d| choice(&d.full, d.said(), &d.what, Icon::named(&d.icon))).collect() }
fn rooms(look: &Look) -> Vec<Choice> { look.floors.iter().flat_map(|f| f.rooms.iter().map(|r| choice(&r.name, &r.name, &f.name, Icon::Room))).collect() }
fn part(p: &Value, part: &str, icon: Icon) -> Vec<Choice> { names(p, part).into_iter().map(|n| choice(&n, &n, "", icon)).collect() }
/// Players, receivers and TVs: what a room can watch or listen to.
fn plays(d: &Device) -> bool { !d.plain && !d.driver.is_empty() && matches!(Icon::named(&d.icon), Icon::Tv | Icon::Music | Icon::Disc | Icon::Tuner | Icon::Satellite | Icon::Receiver | Icon::Controller | Icon::Play | Icon::Projector) }

/// "5", "2 minutes", "1 min 30 s": in seconds.
pub fn span(text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase();
    // "30s" is "30 s".
    let mut spaced = String::new();
    for c in text.chars() { if c.is_alphabetic() && spaced.ends_with(|p: char| p.is_ascii_digit()) { spaced.push(' ') } spaced.push(c) }
    let (mut sum, mut had, mut any) = (0.0, None, false);
    for w in spaced.split_whitespace().filter(|w| *w != "and") {
        if let Ok(n) = w.parse::<f64>() { if had.is_some() || !n.is_finite() { return None } had = Some(n); continue }
        let of = match w { _ if w.starts_with('h') => 3600.0, "m" => 60.0, _ if w.starts_with("min") => 60.0, _ if w.starts_with('s') => 1.0, _ if w.starts_with("ms") || w.starts_with("mill") => 0.001, _ => return None };
        sum += of * had.take()?;
        any = true;
    }
    match had { Some(n) if !any => sum = n, Some(_) => return None, None if !any => return None, _ => {} }
    (0.0..=86400.0).contains(&sum).then_some(sum)
}
/// 150 seconds as "2 minutes 30 seconds".
pub fn long(s: f64) -> String {
    let (h, m, rest) = ((s / 3600.0).floor(), (s % 3600.0 / 60.0).floor(), (s % 60.0 * 1000.0).round() / 1000.0);
    let v: Vec<String> = [(h, "hour"), (m, "minute"), (rest, "second")].iter().filter(|x| x.0 > 0.0).map(|(n, w)| format!("{n} {w}{}", if *n == 1.0 { "" } else { "s" })).collect();
    if v.is_empty() { "0 seconds".into() } else { v.join(" ") }
}
fn number(n: f64) -> Value { if n.fract() == 0.0 { json!(n as i64) } else { json!(n) } }
fn seconds(v: &Value) -> f64 { [("hours", 3600.0), ("minutes", 60.0), ("seconds", 1.0)].iter().map(|(k, n)| n * v[*k].as_f64().unwrap_or(0.0)).sum() }

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
fn days(v: &Value) -> [bool; 7] {
    let on = |f: &dyn Fn(usize) -> bool| std::array::from_fn(f);
    match v {
        Value::Array(a) => on(&|i| a.iter().filter_map(Value::as_str).any(|d| d.to_lowercase().starts_with(&DAYS[i].to_lowercase()))),
        v => match v.as_str().unwrap_or("every day").to_lowercase().as_str() { "every day" => [true; 7], "weekdays" => on(&|i| i < 5), "weekends" => on(&|i| i > 4), d => on(&|i| d.starts_with(&DAYS[i].to_lowercase())) },
    }
}
fn said_days(on: [bool; 7]) -> Value {
    match on { [true, true, true, true, true, true, true] => json!("every day"), [true, true, true, true, true, false, false] => json!("weekdays"), [false, false, false, false, false, true, true] => json!("weekends"), _ => (0..7).filter(|i| on[*i]).map(|i| DAYS[i]).collect() }
}

/// A new entry of a part, with a name that is free.
pub fn new(p: &Value, part: &str) -> Value {
    let name = |n: &str| free(p, part, n);
    match part {
        "scenes" => json!({ "name": name("New Scene"), "lights": {} }), "schedules" => json!({ "name": name("New Schedule"), "at": "07:00", "days": "every day", "do": [] }),
        "timers" => json!({ "name": name("New Timer"), "minutes": 5, "do": [] }), "macros" => json!({ "name": name("New Macro"), "do": [] }),
        "messages" => json!({ "name": name("New Message"), "subject": "", "text": "" }), "variables" => json!({ "name": name("New Variable"), "kind": "yes/no", "value": "no" }), _ => json!({ "do": [] }),
    }
}
/// What starts a script, when all of it was said.
fn whole(w: &Value) -> bool { if !w["key"].is_null() || !w["on"].is_null() { !t(w, "key").is_empty() && !t(w, "on").is_empty() } else if !w["device"].is_null() || !w["room"].is_null() { !t(w, "event").is_empty() } else { w.as_object().is_some_and(|o| !o.is_empty()) } }

impl Hand {
    /// A click at the left.
    pub fn hit(&mut self, at: String, step: Option<String>) { let same = self.open.as_ref() == Some(&at); (self.when, self.draft) = (None, None); if !same { self.find.clear() } (self.open, self.step) = (Some(at), step) }
    pub fn close(&mut self) { *self = Hand::default() }
    /// "Add" was chosen for this part. A script is asked first what starts it.
    pub fn add(&mut self, plan: &Value, part: &str) -> Option<Did> {
        self.close();
        if part == "scripts" { self.open = Some("/scripts/new".into()); self.when = Some(json!({})); return None }
        let entry = new(plan, part);
        self.open = Some(format!("/{part}/{}", all(plan, part).len()));
        Some((format!("new {} {}", hand::word(part), t(&entry, "name")), vec![Do::New { part: part.into(), entry }]))
    }
    /// It is about the tab that is shown, and the plan has it.
    pub fn shown(&self, plan: &Value, scenes: bool) -> bool {
        self.open.as_ref().is_some_and(|o| o.starts_with("/scenes/") == scenes && (o == "/scripts/new" || plan.pointer(o).is_some()))
    }

    /// The pane. `plan`: the newest there is, also when it is not read back yet.
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx, name: &str, plan: &Value, look: &Look) -> Option<Did> {
        let at = self.open.clone()?;
        let mut out: Option<Did> = None;
        let mut close = false;
        if at == "/scripts/new" {
            controls::pane_title(ui, "New script", |ui| close = controls::icon_button(ui, Icon::Close, "Do not make it").clicked());
            kit::scroll(ui, "plan.hand", |ui| controls::padded(ui, |ui| {
                controls::hint(ui, "What starts it?");
                let mut w = self.when.clone().unwrap_or(json!({}));
                if let Some(new) = when(ui, cx, name, plan, look, &w) { w = new; self.when = Some(w.clone()) }
                if whole(&w) {
                    let n = all(plan, "scripts").len();
                    self.hit(format!("/scripts/{n}"), None);
                    out = Some(("new script".into(), vec![Do::New { part: "scripts".into(), entry: json!({ "when": w, "do": [] }) }]));
                }
            }));
            if close { self.close() }
            return out;
        }
        let (part, n) = spot(&at)?;
        let x = plan.pointer(&at)?.clone();
        let word = hand::word(part);
        let title = [t(&x, "name"), t(&x, "note")].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| look.scripts.get(n).filter(|s| part == "scripts" && !s.when.is_empty()).map_or("Script".into(), |s| s.when.clone()));
        controls::pane_title(ui, &title, |ui| {
            close = controls::icon_button(ui, Icon::Close, "Close").clicked();
            if controls::icon_button(ui, Icon::Delete, &format!("Delete this {word}")).clicked() { out = Some((format!("delete {title}"), vec![Do::Delete { part: part.into(), n }])) }
        });
        ui.push_id(&at, |ui| kit::scroll(ui, "plan.hand", |ui| controls::padded(ui, |ui| {
            let did = if part == "scenes" { self.scene(ui, plan, look, &at, n, &x) } else { self.entry(ui, cx, name, plan, look, &at, part, n, &x) };
            if did.is_some() { out = did }
        })));
        if close { self.close() }
        out
    }

    // ------------------------------------------------------------ a scene
    fn scene(&mut self, ui: &mut Ui, plan: &Value, look: &Look, at: &str, n: usize, x: &Value) -> Option<Did> {
        let mut out = None;
        let name = t(x, "name");
        controls::hint(ui, "Name");
        if let Some(to) = controls::typed(ui, "Name of the scene", &name, "", 0.0) { out = Some((format!("rename {name} to {}", to.trim()), vec![Do::Name { part: "scenes".into(), n, to }])) }
        ui.add_space(3.0);
        controls::hint(ui, "How long the lights take");
        if let Some(s) = controls::typed(ui, "How long the lights take", &long(x["seconds"].as_f64().unwrap_or(0.75)), "", 0.0) {
            match span(&s) { Some(s) => out = Some((format!("seconds of {name}"), std::iter::once(set(at, "seconds", number(s))).chain((!x["light seconds"].is_null()).then(|| set(at, "light seconds", Value::Null))).collect())), None => kit::toast::info(ui.ctx(), "Not changed. Type a time like 3 seconds") }
        }
        let others: Vec<String> = names(plan, "scenes").into_iter().filter(|s| !s.eq_ignore_ascii_case(&name)).collect();
        if !others.is_empty() {
            ui.add_space(3.0);
            controls::hint(ui, "When its key is pressed again, go on to");
            let ways: Vec<(&str, &str)> = std::iter::once(("", "Nothing")).chain(others.iter().map(|o| (o.as_str(), o.as_str()))).collect();
            if let Some(to) = way(ui, "The next scene", &t(x, "then"), &ways) { out = Some((format!("next scene of {name}"), vec![set(at, "then", if to.is_empty() { Value::Null } else { json!(to) })])) }
        }
        ui.add_space(6.0);
        controls::heading(ui, "Its lights");
        let lights = format!("{at}/lights");
        let none = serde_json::Map::new();
        let has = x["lights"].as_object().unwrap_or(&none);
        for (key, to) in has {
            let said = device(look, key, "").map_or_else(|| key.clone(), Device::said);
            ui.push_id(key, |ui| ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if controls::icon_button(ui, Icon::Delete, &format!("Take {said} out of the scene")).clicked() { out = Some((format!("take {said} out of {name}"), vec![set(&lights, key, Value::Null)])) }
                    let now = match to.as_f64() { Some(0.0) => "Off".to_string(), Some(n) => format!("{n}%"), None => t(x, "to") };
                    if let Some(v) = controls::typed(ui, &format!("{said} in this scene"), &now, "0 to 100", 62.0) {
                        match levels::level(&v) { Some(v) => out = Some((format!("level of {said} in {name}"), vec![set(&lights, key, json!(v))])), None => kit::toast::info(ui.ctx(), "Not changed. 0 to 100") }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&said).truncate()));
                });
            }));
        }
        if has.is_empty() { controls::hint(ui, "None yet. Click a light below to put it in."); }
        ui.add_space(8.0);
        controls::heading(ui, "Add lights");
        let used: Vec<&str> = has.keys().filter_map(|k| device(look, k, "")).map(|d| d.full.as_str()).collect();
        let free = |d: &&Device| crate::keys::light(d) && !used.contains(&d.full.as_str());
        if look.devices().filter(|d| crate::keys::light(d)).count() > 12 { controls::search(ui, &mut self.find, "Find a light", 0.0); ui.add_space(4.0); }
        let words: Vec<String> = self.find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut any = false;
        for r in look.floors.iter().flat_map(|f| &f.rooms) {
            let here: Vec<&Device> = r.devices.iter().filter(free).filter(|d| words.iter().all(|w| d.said().to_lowercase().contains(w))).collect();
            if here.is_empty() { continue }
            any = true;
            controls::hint(ui, &r.name);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.horizontal_wrapped(|ui| {
                    for d in &here { if controls::named(controls::chip(ui, &d.name, false), &format!("Add {}", d.said())).on_hover_text("Goes in at 100%").clicked() { out = Some((format!("put {} into {name}", d.said()), vec![set(&lights, &d.full, json!(100))])) } }
                    if here.len() > 1 && controls::named(controls::chip(ui, "All of them", false), &format!("Add all lights of {}", r.name)).clicked() { out = Some((format!("put {} of {} into {name}", many(here.len(), "light"), r.name), here.iter().map(|d| set(&lights, &d.full, json!(100))).collect())) }
                });
            });
            ui.add_space(3.0);
        }
        if !any { controls::hint(ui, if !words.is_empty() { "No light is called that." } else if used.is_empty() { "This plan has no lights yet. Add them on the tab House." } else { "Every light of the plan is in it." }); }
        out
    }

    // ------------------------------------------------------------ everything with steps
    #[allow(clippy::too_many_arguments)]
    fn entry(&mut self, ui: &mut Ui, cx: &Cx, name: &str, plan: &Value, look: &Look, at: &str, part: &str, n: usize, x: &Value) -> Option<Did> {
        let mut out = None;
        let called = [t(x, "name"), t(x, "note")].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| "a script".into());
        if part == "scripts" {
            controls::hint(ui, "Starts with");
            let now = self.when.clone().unwrap_or_else(|| x["when"].clone());
            if let Some(w) = when(ui, cx, name, plan, look, &now) { if whole(&w) { self.when = None; if w != x["when"] { out = Some((format!("what starts {called}"), vec![set(at, "when", w)])) } } else { self.when = Some(w) } }
            ui.add_space(3.0);
            controls::hint(ui, "Note");
            if let Some(v) = controls::typed(ui, "Note", &t(x, "note"), "What it is for", 0.0) { out = Some((format!("note of {called}"), vec![set(at, "note", if v.trim().is_empty() { Value::Null } else { json!(v.trim()) })])) }
        } else {
            controls::hint(ui, "Name");
            if let Some(to) = controls::typed(ui, &format!("Name of the {}", hand::word(part)), &t(x, "name"), "", 0.0) { out = Some((format!("rename {called} to {}", to.trim()), vec![Do::Name { part: part.into(), n, to }])) }
        }
        ui.add_space(3.0);
        let bad = |ui: &Ui, t: &str| kit::toast::info(ui.ctx(), format!("Not changed. {t}"));
        match part {
            "schedules" => {
                controls::hint(ui, "Time");
                let now = levels::said(&{ let a = t(x, "at").to_lowercase(); if a.is_empty() { "07:00".into() } else { a } }, x["minutes"].as_i64().unwrap_or(0));
                if let Some(v) = controls::typed(ui, "Time of the schedule", &now, "7:30 PM, or 10 minutes after sunset", 0.0) {
                    match levels::time(&v) { Some((a, m)) => out = Some((format!("time of {called}"), vec![set(at, "at", json!(a)), set(at, "minutes", if m == 0 { Value::Null } else { json!(m) })])), None => bad(ui, "A time like 6:45 AM, or 10 minutes after sunset") }
                }
                ui.add_space(3.0);
                controls::hint(ui, "Days");
                let now = days(&x["days"]);
                ui.scope(|ui| { ui.spacing_mut().item_spacing = vec2(3.0, 4.0); ui.horizontal_wrapped(|ui| for (i, d) in DAYS.iter().enumerate() {
                    if controls::chip(ui, d, now[i]).clicked() { let mut v = now; v[i] = !v[i]; if v == [false; 7] { bad(ui, "It needs one day at least") } else { out = Some((format!("days of {called}"), vec![set(at, "days", said_days(v))])) } }
                }) });
            }
            "timers" => {
                controls::hint(ui, "How long");
                if let Some(v) = controls::typed(ui, "How long the timer runs", &long(seconds(x)), "5 minutes", 0.0) {
                    match span(&v).filter(|s| *s > 0.0) { Some(s) => { let (m, rest) = ((s / 60.0).floor(), s % 60.0); let one = |v: f64| if v == 0.0 { Value::Null } else { number(v) }; out = Some((format!("length of {called}"), vec![set(at, "hours", Value::Null), set(at, "minutes", one(m)), set(at, "seconds", one(rest))])) } None => bad(ui, "A time like 5 minutes, or 1 minute 30 seconds") }
                }
                let mut on = x["repeats"] == true;
                if controls::switch(ui, &mut on, "Starts again each time").clicked() { out = Some((format!("repeating of {called}"), vec![set(at, "repeats", if on { json!(true) } else { Value::Null })])) }
            }
            "messages" => {
                for (k, title, hint, rows) in [("subject", "Subject", "", 1), ("text", "Text", "What the message says", 3)] {
                    controls::hint(ui, title);
                    let v = if rows > 1 { controls::typed_lines(ui, title, &t(x, k), hint, rows) } else { controls::typed(ui, title, &t(x, k), hint, 0.0) };
                    if let Some(v) = v { out = Some((format!("{} of {called}", title.to_lowercase()), vec![set(at, k, json!(v.trim()))])) }
                    ui.add_space(3.0);
                }
                controls::hint(ui, "To");
                if let Some(v) = controls::typed(ui, "Email address", &t(x, "to"), "The phones. Or an email address", 0.0) { out = Some((format!("who gets {called}"), vec![set(at, "to", if v.trim().is_empty() { Value::Null } else { json!(v.trim()) })])) }
                controls::hint(ui, "A script sends it: add the step \"Send a message\" there.");
                return out;
            }
            "variables" => {
                controls::hint(ui, "Type");
                let kind = { let k = t(x, "kind"); if k.is_empty() { "number".into() } else { k } };
                if let Some(k) = way(ui, "Type of the variable", &kind, &[("yes/no", "Boolean"), ("number", "Number"), ("text", "String"), ("decimal", "Float")]) { let v = match k.as_str() { "yes/no" => json!("no"), "text" => json!(""), _ => json!(0) }; out = Some((format!("type of {called}"), vec![set(at, "kind", json!(k)), set(at, "value", v)])) }
                ui.add_space(3.0);
                controls::hint(ui, "Starts with");
                if let Some(v) = value(ui, "Value at the start", &kind, &t(x, "value"), false) { out = Some((format!("value of {called}"), vec![set(at, "value", v)])) }
                ui.add_space(3.0);
                controls::hint(ui, "Note");
                if let Some(v) = controls::typed(ui, "Note", &t(x, "note"), "What it remembers", 0.0) { out = Some((format!("note of {called}"), vec![set(at, "note", if v.trim().is_empty() { Value::Null } else { json!(v.trim()) })])) }
                return out;
            }
            _ => {}
        }
        ui.add_space(8.0);
        let title = match part { "timers" => "When it has run out", "macros" => "What it does", _ => "Then" };
        self.steps(ui, cx, name, plan, look, &format!("{at}/do"), &t(x, "room"), title, &called).or(out)
    }

    /// A list of steps with the open one, and what can be added. Also for a button of a keypad (`keys.rs`).
    #[allow(clippy::too_many_arguments)]
    pub fn steps(&mut self, ui: &mut Ui, cx: &Cx, name: &str, plan: &Value, look: &Look, list: &str, room: &str, title: &str, called: &str) -> Option<Did> {
        let mut out: Option<Did> = None;
        let lines: Vec<Line> = c4_area_plan::look::told(plan, list, room).into_iter().filter_map(|l| serde_json::from_value(l).ok()).collect();
        if self.step.as_ref().is_some_and(|s| !lines.iter().any(|l| l.at == *s)) { self.step = None }
        controls::heading(ui, title);
        for l in &lines {
            let on = self.step.as_ref() == Some(&l.at);
            if line(ui, l, on).clicked() { self.draft = None; self.step = (!on).then(|| l.at.clone()) }
            if on && let Some(d) = self.body(ui, cx, name, plan, look, l, room, called) { out = Some(d) }
        }
        if lines.is_empty() { controls::hint(ui, "Nothing happens yet."); }
        if let Some((to, n, d)) = self.draft.clone().filter(|d| d.0.starts_with(list)) {
            let mut stop = false;
            frame(ui, |ui| {
                if let Some(s) = step(ui, cx, name, plan, look, &d, room) { if t(&s, "command").is_empty() { self.draft = Some((to.clone(), n, s)) } else { self.draft = None; self.step = Some(format!("{to}/{n}")); out = Some((format!("a line in {called}"), vec![Do::Add { list: to.clone(), n, step: s }])) } }
                stop = controls::button_with(ui, Icon::None, "Cancel", controls::Tone::Quiet, true, "").clicked();
            });
            if stop { self.draft = None }
            return out;
        }
        ui.add_space(5.0);
        // Where the next one goes: into the open "If", behind the open line, or to the end.
        let count = |at: &str| plan.pointer(at).and_then(Value::as_array).map_or(0, Vec::len);
        let (to, n, says) = match &self.step {
            Some(s) if s.ends_with("/else") => (s.clone(), count(s), "Goes inside the Else."),
            Some(s) if plan.pointer(s).is_some_and(|x| !x["if"].is_null() || !x["while"].is_null()) => { let l = format!("{s}/{}", if plan.pointer(s).is_some_and(|x| x["if"].is_null()) { "do" } else { "then" }); let n = count(&l); let says = if l.ends_with("/then") { "Goes inside the If." } else { "Goes inside the While." }; (l, n, says) }
            Some(s) => s.rsplit_once('/').and_then(|(l, i)| Some((l.to_string(), i.parse::<usize>().ok()? + 1, "Goes below the open line."))).unwrap_or((list.into(), count(list), "")),
            None => (list.to_string(), count(list), ""),
        };
        ui.horizontal(|ui| {
            menu::button(ui, Icon::Add, "Add a line", |ui| for (icon, text, step, why) in offers(plan, look) {
                if menu::item_with(ui, icon, text, "", None, why).clicked() && why.is_empty() {
                    if step["device"].is_string() { self.draft = Some((to.clone(), n, step)) } else { self.step = Some(format!("{to}/{n}")); out = Some((format!("a line in {called}"), vec![Do::Add { list: to.clone(), n, step }])) }
                }
            });
            controls::hint(ui, says);
        });
        out
    }

    /// The open line: what can be changed of it, and where it stands.
    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, ui: &mut Ui, cx: &Cx, name: &str, plan: &Value, look: &Look, l: &Line, room: &str, called: &str) -> Option<Did> {
        let mut out = None;
        let is_else = l.at.ends_with("/else");
        let s = plan.pointer(&l.at)?.clone();
        frame(ui, |ui| { ui.push_id(&l.at, |ui| {
            if !is_else && let Some(new) = step(ui, cx, name, plan, look, &s, room) && new != s { out = Some((format!("a line in {called}"), vec![Do::Put { at: l.at.clone(), step: new }])) }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if !s["if"].is_null() && s["else"].is_null() && controls::button_with(ui, Icon::Else, "Add Else", controls::Tone::Quiet, true, "").clicked() { out = Some((format!("an Else in {called}"), vec![set(&l.at, "else", json!([]))])); self.step = Some(format!("{}/else", l.at)) }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if controls::icon_button(ui, Icon::Delete, "Delete this line").clicked() { out = Some((format!("delete a line in {called}"), vec![Do::Take { at: l.at.clone() }])); self.step = None }
                    if is_else { return }
                    let (list, i) = l.at.rsplit_once('/').and_then(|(a, i)| Some((a.to_string(), i.parse::<usize>().ok()?))).unwrap_or_default();
                    let n = plan.pointer(&list).and_then(Value::as_array).map_or(0, Vec::len);
                    for (down, icon, tip) in [(true, Icon::Down, "One line down"), (false, Icon::Up, "One line up")] {
                        if if down { i + 1 < n } else { i > 0 } && controls::icon_button(ui, icon, tip).clicked() { out = Some((format!("move a line in {called}"), vec![Do::Move { at: l.at.clone(), down }])); self.step = Some(format!("{list}/{}", if down { i + 1 } else { i - 1 })) }
                    }
                });
            });
        }); });
        out
    }
}

fn frame(ui: &mut Ui, add: impl FnOnce(&mut Ui)) { egui::Frame::new().fill(colors().window).corner_radius(CornerRadius::same(7)).inner_margin(9.0).show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) }); ui.add_space(4.0); }

/// One line of a script. A click opens it.
fn line(ui: &mut Ui, l: &Line, on: bool) -> egui::Response {
    let c = colors();
    let left = 6.0 + 16.0 * l.depth as f32;
    let icon = Icon::named(&l.icon);
    let ink = if on { c.select_text } else if l.icon == "comment" { c.muted } else { c.text };
    let g = ui.painter().layout(l.text.clone(), kit::theme::body(), ink, (ui.available_width() - left - 30.0).max(60.0));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 9.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &l.text));
    if on || resp.hovered() { ui.painter().rect_filled(r, CornerRadius::same(5), if on { c.select } else { c.row_hover }); }
    if resp.has_focus() { ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
    icon.paint(ui.painter(), r.left_top() + vec2(left + 8.0, 13.0), sizes().icon - 2.0, if on { ink } else { icon.hue() });
    ui.painter().galley(r.left_top() + vec2(left + 22.0, 4.5), g, ink);
    resp.on_hover_text("Click to change it").on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What can be added as a line, each with what it starts out as. The last word: why it cannot be had.
fn offers(p: &Value, look: &Look) -> Vec<(Icon, &'static str, Value, &'static str)> {
    let first = |part: &str| names(p, part).into_iter().next().unwrap_or_default();
    let light = look.devices().find(|d| crate::keys::light(d)).map(|d| d.full.clone()).unwrap_or_default();
    let room = look.floors.iter().flat_map(|f| &f.rooms).next().map(|r| r.name.clone()).unwrap_or_default();
    let var = all(p, "variables").first();
    let has = |x: &str, why: &'static str| if x.is_empty() { why } else { "" };
    let (scene, timer, mac, send, say, together) = (first("scenes"), first("timers"), first("macros"), first("messages"), first("announcements"), first("media scenes"));
    let ask = var.map_or(json!({ "time": "night" }), |v| json!({ t(v, "name"): start(v) }));
    let mut v = vec![
        (Icon::Light, "Set a light", json!({ "light": light, "to": "on" }), has(&light, "The plan has no lights yet")),
        (Icon::Scene, "Activate a lighting scene", json!({ "scene": scene }), has(&scene, "Add a scene on the tab Scenes first")),
        (Icon::Room, "Turn a room off, watch or listen", json!({ "room off": room }), has(&room, "The plan has no rooms yet")),
        (Icon::Command, "Tell another device something", json!({ "device": "" }), if look.devices().any(|d| !d.plain && !d.driver.is_empty()) { "" } else { "No device of the plan has a driver yet" }),
        (Icon::Variable, "Set a variable", json!({ "set": var.map_or(String::new(), |v| t(v, "name")), "to": var.map_or(json!(""), start) }), if var.is_some() { "" } else { "Add a variable first" }),
        (Icon::Timer, "Start or stop a timer", json!({ "timer": timer }), has(&timer, "Add a timer first")),
        (Icon::Macro, "Run a macro", json!({ "macro": mac }), has(&mac, "Add a macro first")),
        (Icon::Notification, "Send a message", json!({ "send": send }), has(&send, "Add a message first")),
    ];
    if !say.is_empty() { v.push((Icon::Notification, "Make an announcement", json!({ "announce": say }), "")) }
    if !together.is_empty() { v.push((Icon::Music, "Start a media scene", json!({ "media scene": together }), "")) }
    v.extend([
        (Icon::Timer, "Delay", json!({ "wait": 5 }), ""), (Icon::Conditional, "If", json!({ "if": ask.clone(), "then": [] }), ""), (Icon::Sync, "While", json!({ "while": ask, "do": [{ "wait": 1 }] }), ""),
        (Icon::Edit, "Comment", json!({ "note": "What the next lines do" }), ""), (Icon::Stop, "Stop", json!({ "stop": true }), ""),
    ]);
    v
}
/// What a variable is asked for at first.
fn start(v: &Value) -> Value { match t(v, "kind").as_str() { "yes/no" => json!("yes"), "text" => json!(""), _ => json!(1) } }

/// A value for a variable of this kind. `toggle`: it can also be switched over.
fn value(ui: &mut Ui, name: &str, kind: &str, now: &str, toggle: bool) -> Option<Value> {
    if kind == "yes/no" {
        let is = match now.to_lowercase().as_str() { "yes" | "true" | "1" | "on" => "yes", "toggle" => "toggle", _ => "no" };
        let all = [("yes", "True"), ("no", "False"), ("toggle", "Toggle")];
        return way(ui, name, is, if toggle { &all } else { &all[..2] }).map(|v| json!(v));
    }
    let v = controls::typed(ui, name, now, if kind == "text" { "Text" } else { "A number" }, 0.0)?;
    if kind == "text" { return Some(json!(v)) }
    match v.trim().parse::<f64>() { Ok(n) if n.is_finite() && (kind == "decimal" || n.fract() == 0.0) => Some(number(n)), _ => { kit::toast::info(ui.ctx(), if kind == "decimal" { "Not changed. Type a number" } else { "Not changed. Type a whole number" }); None } }
}
fn kind(p: &Value, name: &str) -> String { all(p, "variables").iter().find(|v| t(v, "name").eq_ignore_ascii_case(name)).map_or(String::new(), |v| { let k = t(v, "kind"); if k.is_empty() { "number".into() } else { k } }) }

/// What a device or a room can do, asked once for each.
fn can(cx: &Cx, name: &str, of: &str, room: bool) -> Option<std::sync::Arc<Can>> { cx.ops.read::<Can>("plan", "can", json!({ "name": name, "of": of, "room": room })).value }
fn words(all: &[String], icon: Icon) -> Vec<Choice> { all.iter().map(|w| choice(w, crate::house::kit_word(w), "", icon)).collect() }

/// What starts a script: the thing, and what it does. Answers the new one, also when something of it is still open.
fn when(ui: &mut Ui, cx: &Cx, name: &str, plan: &Value, look: &Look, w: &Value) -> Option<Value> {
    let mut out = None;
    // "device:Hall/Motion": what it is, and which.
    let mut list: Vec<Choice> = vec![];
    let mut more = |key: &str, detail: &str, v: Vec<Choice>| list.extend(v.into_iter().map(|c| choice(format!("{key}:{}", c.is), c.item.label, if c.item.detail.is_empty() { detail.to_string() } else { format!("{detail}, {}", c.item.detail) }, c.item.icon)));
    more("device", "Device", some(look, |d| !d.plain && !d.driver.is_empty() && d.icon != "keypad"));
    // The buttons of a keypad are those of the plan. A keypad with no button yet is listed too, so it is not silently
    // missing: it says why it cannot start a script, instead of just being absent.
    let mut pads: Vec<(String, String)> = plan["keypads"].as_object().into_iter().flatten().map(|(k, _)| (k.clone(), full(look, k, ""))).collect();
    for d in look.devices().filter(|d| crate::keys::ours(d, look)) { if !pads.iter().any(|p| p.1.eq_ignore_ascii_case(&d.full)) { pads.push((d.full.clone(), d.full.clone())) } }
    let empty = |k: &str| !plan["keypads"][k].as_array().is_some_and(|a| !a.is_empty());
    more("on", "Keypad", pads.iter().map(|(k, f)| choice(f, look.said(f), if empty(k) { "no buttons yet" } else { "" }, Icon::Keypad)).collect());
    more("room", "Room", rooms(look));
    for (p, key, detail, icon) in [("variables", "variable", "Variable", Icon::Variable), ("schedules", "schedule", "Schedule", Icon::Scheduler), ("timers", "timer", "Timer", Icon::Timer), ("scenes", "scene", "Lighting scene", Icon::Scene), ("macros", "macro", "Macro", Icon::Macro)] { more(key, detail, part(plan, p, icon)) }
    let (key, of) = ["on", "device", "room", "variable", "schedule", "timer", "scene", "macro"].iter().find(|k| !w[**k].is_null()).map_or(("", String::new()), |k| (*k, if matches!(*k, "on" | "device") { full(look, &t(w, k), "") } else { t(w, k) }));
    if key.is_empty() && w.as_object().is_some_and(|o| !o.is_empty()) { controls::hint(ui, "It starts with something that is changed after loading, in Programming."); return None }
    if let Some(p) = one_of(ui, "What starts it", &if key.is_empty() { String::new() } else { format!("{key}:{of}") }, list, "A device, a room, a variable...") && let Some((k, v)) = p.split_once(':') { out = Some(json!({ k: v })) }
    let said = |ui: &mut Ui, all: &[(&str, &str)], first: &str| way(ui, "What happens to it", &{ let i = t(w, "is"); if i.is_empty() { first.to_string() } else { i } }, all);
    let is = match key {
        "variable" => { controls::hint(ui, "Starts whenever its value changes."); None }
        "schedule" => { controls::hint(ui, "Starts at the time of the schedule."); None }
        "timer" => said(ui, &["runs out", "starts", "stops", "is reset", "is paused", "goes on"].map(|s| (s, s)), "runs out"),
        "scene" => said(ui, &[("active", "Becomes active"), ("inactive", "Becomes inactive")], "active"),
        "on" => {
            let keys: Vec<String> = pads.iter().find(|p| p.1 == of).map(|p| plan["keypads"][&p.0].as_array().into_iter().flatten().map(|b| t(b, "name")).collect()).unwrap_or_default();
            if keys.is_empty() { controls::hint(ui, "This keypad has no buttons yet. Add one on the Keypads tab first."); None }
            else {
                if let Some(b) = one_of(ui, "Button", &t(w, "key"), keys.iter().map(|k| choice(k, k, "", Icon::Target)).collect(), "Which button") { let mut n = w.clone(); n["key"] = json!(b); out = Some(n) }
                said(ui, &[("pressed", "Pressed"), ("released", "Released"), ("tapped", "Tapped"), ("tapped twice", "Tapped twice"), ("tapped three times", "Tapped three times")], "pressed")
            }
        }
        "device" | "room" => {
            let room = key == "room";
            match can(cx, name, &of, room) {
                Some(c) if c.events.is_empty() => { controls::hint(ui, "Its driver has no events: it cannot start a script."); }
                Some(c) => if let Some(e) = one_of(ui, "Event", &event(&t(w, "event"), &c.events), words(&c.events, Icon::Event), "What happens to it") { out = Some(json!({ key: of, "event": e })) },
                None => { controls::hint(ui, "One moment..."); }
            }
            None
        }
        _ => None,
    };
    if let Some(i) = is { let mut n = w.clone(); n["is"] = json!(i); out = Some(n) }
    out
}
/// The event of the list that is meant by the words of the plan: "Opened" stands there as "opened".
fn event(now: &str, all: &[String]) -> String { let low = now.to_lowercase().replace('_', " "); all.iter().find(|e| **e == low || format!("when {e}") == low || low.strip_prefix("the ").is_some_and(|l| l == e.as_str())).cloned().unwrap_or_else(|| now.into()) }

/// One value of a command, as its driver asks for it: a list, a number between two others, or words.
fn field(ui: &mut Ui, f: &Value, now: &Value) -> Option<Value> {
    let (name, label, unit) = (t(f, "name"), t(f, "label"), t(f, "unit"));
    let label = if label.is_empty() { crate::house::kit_word(&name) } else { label };
    ui.add_space(3.0);
    controls::hint(ui, &if unit.is_empty() { label.clone() } else { format!("{label} ({unit})") });
    let text = match now { Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() };
    if let Some(all) = f["options"].as_array() {
        let all: Vec<(String, String)> = all.iter().map(|o| if o.is_object() { let v = t(o, "value"); let l = t(o, "label"); (v.clone(), if l.is_empty() { v } else { l }) } else { let v = t(&json!({ "v": o }), "v"); (v.clone(), v) }).collect();
        return way(ui, &label, &text, &all.iter().map(|a| (a.0.as_str(), a.1.as_str())).collect::<Vec<_>>()).map(|v| json!(v));
    }
    let (min, max) = (f["min"].as_f64(), f["max"].as_f64());
    let hint = match (min, max) { (Some(a), Some(b)) => format!("{a} to {b}"), _ if f["type"] == "color" => "A colour as six letters and digits, like FF8000".into(), _ => String::new() };
    let v = controls::typed(ui, &label, &text, &hint, 0.0)?;
    let v = v.trim();
    if min.is_none() && max.is_none() { return Some(json!(v)) }
    match v.parse::<f64>() { Ok(x) if min.is_none_or(|m| x >= m) && max.is_none_or(|m| x <= m) => Some(number(x)), _ => { kit::toast::info(ui.ctx(), format!("Not changed. {label} is a number, {hint}")); None } }
}

/// The fields of one step. Answers the step as it is then.
fn step(ui: &mut Ui, cx: &Cx, name: &str, p: &Value, look: &Look, s: &Value, room: &str) -> Option<Value> {
    let mut n = s.clone();
    let has = |k: &str| !s[k].is_null();
    let put = |n: &mut Value, k: &str, v: Value| if v.is_null() { if let Some(o) = n.as_object_mut() { o.remove(k); } } else { n[k] = v };
    let what = |ui: &mut Ui, t: &str| { ui.add_space(3.0); controls::hint(ui, t); };
    // A thing with a name, and what it is told: the first is meant when nothing is said.
    let told = |ui: &mut Ui, n: &mut Value, key: &str, title: &str, part_: &str, icon: Icon, ways: &[(&str, &str)]| {
        controls::hint(ui, title);
        if let Some(v) = one_of(ui, title, &t(s, key), part(p, part_, icon), "") { n[key] = json!(v) }
        if ways.is_empty() { return }
        what(ui, "What to do");
        let now = t(s, "to");
        if let Some(v) = way(ui, "What to do", if now.is_empty() { ways[0].0 } else { &now }, ways) { put(n, "to", if v == ways[0].0 { Value::Null } else { json!(v) }) }
    };
    if has("if") { conditions(ui, cx, name, p, look, s, "if", room, &mut n) }
    else if has("while") { conditions(ui, cx, name, p, look, s, "while", room, &mut n) }
    else if has("note") { controls::hint(ui, "Comment"); if let Some(v) = controls::typed_lines(ui, "Comment", &t(s, "note"), "", 2) { n["note"] = json!(v.trim()) } }
    else if has("stop") { controls::hint(ui, "The script ends here. Nothing below it runs."); }
    else if has("leave loop") { controls::hint(ui, "Goes on below the While."); }
    else if has("wait") {
        controls::hint(ui, "How long");
        if let Some(v) = controls::typed(ui, "How long", &long(s["wait"].as_f64().unwrap_or(0.0)), "5 seconds", 0.0) { match span(&v) { Some(v) => n["wait"] = number(v), None => kit::toast::info(ui.ctx(), "Not changed. Type a time like 5 seconds, or 2 minutes") } }
    } else if has("light") {
        controls::hint(ui, "Light");
        if let Some(v) = one_of(ui, "Light", &full(look, &t(s, "light"), room), some(look, crate::keys::light), "Which light") { n["light"] = json!(v) }
        if has("warmth") { controls::hint(ui, &format!("White of {} K", t(s, "warmth"))); return (n != *s).then_some(n) }
        what(ui, "What to do");
        let to = { let v = t(s, "to"); if v.is_empty() { "on".into() } else { v } };
        let level = to.trim_end_matches('%').parse::<i64>().ok();
        if let Some(v) = way(ui, "What to do", if level.is_some() { "level" } else { &to }, &[("on", "On"), ("off", "Off"), ("toggle", "Toggle"), ("level", "Set level")]) { if v == "level" { n["to"] = json!(50) } else { n["to"] = json!(v); put(&mut n, "seconds", Value::Null) } }
        if let Some(l) = level {
            what(ui, "Level");
            if let Some(v) = controls::typed(ui, "Level", &format!("{l}%"), "0 to 100", 0.0) { match levels::level(&v) { Some(v) => n["to"] = json!(v), None => kit::toast::info(ui.ctx(), "Not changed. 0 to 100") } }
            what(ui, "Over");
            let now = s["seconds"].as_f64().map_or(String::new(), long);
            if let Some(v) = controls::typed(ui, "Over", &now, "As fast as the light always goes", 0.0) { if v.trim().is_empty() { put(&mut n, "seconds", Value::Null) } else { match span(&v) { Some(v) => n["seconds"] = number(v), None => kit::toast::info(ui.ctx(), "Not changed. Type a time like 3 seconds") } } }
        }
    } else if has("scene") { told(ui, &mut n, "scene", "Lighting scene", "scenes", Icon::Scene, &[("on", "Activate"), ("off", "Deactivate"), ("toggle", "Toggle")]) }
    else if has("timer") { told(ui, &mut n, "timer", "Timer", "timers", Icon::Timer, &[("restart", "Start from the beginning"), ("start", "Start"), ("stop", "Stop"), ("pause", "Pause"), ("resume", "Resume"), ("reset", "Reset")]) }
    else if has("macro") { told(ui, &mut n, "macro", "Macro", "macros", Icon::Macro, &[]) }
    else if has("send") { told(ui, &mut n, "send", "Message", "messages", Icon::Notification, &[]) }
    else if has("announce") { told(ui, &mut n, "announce", "Announcement", "announcements", Icon::Notification, &[]) }
    else if has("media scene") { told(ui, &mut n, "media scene", "Media scene", "media scenes", Icon::Music, &[("on", "Start"), ("off", "Stop"), ("toggle", "Toggle")]) }
    else if has("set") {
        controls::hint(ui, "Variable");
        let var = t(s, "set");
        if let Some(v) = one_of(ui, "Variable", &var, part(p, "variables", Icon::Variable), "") { let k = kind(p, &v); n = if k == kind(p, &var) { let mut n = n; n["set"] = json!(v); n } else { json!({ "set": v, "to": all(p, "variables").iter().find(|x| t(x, "name") == v).map_or(json!(""), start) }) } }
        const WAYS: [(&str, &str); 5] = [("to", "Set to"), ("add", "Add"), ("take away", "Take away"), ("times", "Multiply by"), ("divided by", "Divide by")];
        let k = kind(p, &var);
        match WAYS.iter().find(|w| has(w.0)) {
            Some((how, _)) if !s[*how].is_object() => {
                if k != "yes/no" {
                    what(ui, "What to do");
                    if let Some(v) = way(ui, "What to do", how, if k == "text" { &WAYS[..2] } else { &WAYS }) { let was = s[*how].clone(); put(&mut n, how, Value::Null); n[v.as_str()] = was }
                }
                what(ui, "Value");
                if let Some(v) = value(ui, "Value", &k, &t(s, how), true) { n[*how] = v }
            }
            _ => { controls::hint(ui, "It takes its value from somewhere else. Delete the line and add a new one to give it another."); }
        }
    } else if has("room off") || has("room") {
        let (key, r) = if has("room") { ("room", t(s, "room")) } else { ("room off", t(s, "room off")) };
        controls::hint(ui, "Room");
        if let Some(v) = one_of(ui, "Room", &r, rooms(look), "Which room") { n[key] = json!(v) }
        what(ui, "What to do");
        let how = ["watch", "listen", "press"].into_iter().find(|k| has(k)).unwrap_or("off");
        if let Some(v) = way(ui, "What to do", how, &[("off", "Turn off"), ("watch", "Watch"), ("listen", "Listen"), ("press", "Press a key of the remote")]) {
            let source = look.devices().filter(|d| plays(d)).max_by_key(|d| d.room == r && Icon::named(&d.icon) != Icon::Tv).map(|d| d.full.clone());
            match (v.as_str(), source) { ("off", _) => n = json!({ "room off": r }), ("press", _) => n = json!({ "room": r, "press": "volume up" }), (_, Some(d)) => n = json!({ "room": r, v.as_str(): d }), _ => kit::toast::info(ui.ctx(), "The plan has nothing to watch or listen to yet") }
        }
        if how == "press" { what(ui, "Key"); if let Some(v) = controls::typed(ui, "Key", &t(s, "press"), "volume up, mute toggle, menu...", 0.0) { n["press"] = json!(v.trim()) } }
        else if how != "off" { what(ui, "Source"); if let Some(v) = one_of(ui, "Source", &full(look, &t(s, how), &r), some(look, plays), "Which device") { n[how] = json!(v) } }
    } else if has("device") {
        controls::hint(ui, "Device");
        let of = full(look, &t(s, "device"), room);
        if let Some(v) = one_of(ui, "Device", &of, some(look, |d| !d.plain && !d.driver.is_empty()), "Which device") { n = json!({ "device": v, "command": "" }); return Some(n) }
        if !of.is_empty() {
            what(ui, "What to do");
            match can(cx, name, &of, false) {
                Some(c) if c.commands.is_empty() && c.needs.is_empty() => { controls::hint(ui, "Its driver takes no commands."); }
                Some(c) => {
                    let every: Vec<String> = c.commands.iter().chain(&c.needs).cloned().collect();
                    let now = event(&t(s, "command"), &every);
                    if let Some(v) = one_of(ui, "Command", &now, words(&every, Icon::Command), "What it should do") {
                        n = json!({ "device": t(s, "device"), "command": v });
                        // One that needs values begins with those its driver would take.
                        let fields = c.fields.get(&v).map_or(&[][..], Vec::as_slice);
                        if !fields.is_empty() { n["with"] = fields.iter().map(|f| (t(f, "name"), if f["default"].is_null() { json!("") } else { f["default"].clone() })).collect::<serde_json::Map<_, _>>().into() }
                    } else { for f in c.fields.get(&now).into_iter().flatten() { if let Some(v) = field(ui, f, &s["with"][t(f, "name").as_str()]) { if !n["with"].is_object() { n["with"] = json!({}) } n["with"][t(f, "name").as_str()] = v } } }
                }
                None => { controls::hint(ui, "One moment..."); }
            }
        }
    } else { controls::hint(ui, "This line can only be moved or deleted here. After loading it is changed in Programming."); }
    (n != *s).then_some(n)
}

/// What an "If" looks at: And inside a group, Or between them.
#[allow(clippy::too_many_arguments)]
fn conditions(ui: &mut Ui, cx: &Cx, name: &str, p: &Value, look: &Look, s: &Value, key: &str, room: &str, n: &mut Value) {
    let groups: Vec<serde_json::Map<String, Value>> = match &s[key] { Value::Array(a) => a.iter().filter_map(|g| g.as_object().cloned()).collect(), Value::Object(o) => vec![o.clone()], _ => vec![] };
    let mut new = groups.clone();
    let total: usize = groups.iter().map(|g| g.len()).sum();
    // The first variable that is not asked for yet.
    let another = |g: &serde_json::Map<String, Value>| all(p, "variables").iter().find(|v| !g.keys().any(|k| k.eq_ignore_ascii_case(&t(v, "name")))).map(|v| (t(v, "name"), start(v))).or_else(|| (!g.contains_key("time")).then(|| ("time".to_string(), json!("night")))).or_else(|| (!g.contains_key("day")).then(|| ("day".to_string(), json!("weekdays"))));
    for (gi, g) in groups.iter().enumerate() {
        for (i, (what, v)) in g.iter().enumerate() {
            if i > 0 { controls::hint(ui, "and"); } else if gi > 0 { controls::hint(ui, "or"); }
            ui.push_id((gi, i), |ui| {
                let turned = |new: &mut Vec<serde_json::Map<String, Value>>, k: String, to: Value| new[gi] = g.iter().enumerate().map(|(j, (a, b))| if i == j { (k.clone(), to.clone()) } else { (a.clone(), b.clone()) }).collect();
                let mut list = part(p, "variables", Icon::Variable);
                for c in &mut list { c.item.detail = "Variable".into() }
                list.extend([choice("time", "Time of day", "", Icon::Timer), choice("day", "Day of the week", "", Icon::Scheduler)]);
                list.extend(some(look, |d| !d.plain && !d.driver.is_empty() && d.icon != "keypad"));
                list.extend(rooms(look));
                for (x, d, icon) in [("timers", "Timer", Icon::Timer), ("scenes", "Lighting scene", Icon::Scene)] { list.extend(part(p, x, icon).into_iter().map(|c| choice(c.is, c.item.label, d, icon))) }
                let var = kind(p, what);
                let is_device = var.is_empty() && !["time", "day", "month", "date"].iter().any(|k| k.eq_ignore_ascii_case(what)) && device(look, what, room).is_some();
                let is_room = !is_device && look.floors.iter().flat_map(|f| &f.rooms).any(|r| r.name.eq_ignore_ascii_case(what));
                ui.horizontal(|ui| {
                    let w = ui.available_width() - if total > 1 { 32.0 } else { 0.0 };
                    ui.scope(|ui| { ui.set_max_width(w); if let Some(k) = one_of(ui, "What is looked at", &if is_device { full(look, what, room) } else { what.clone() }, list, "") {
                        let to = if let Some(v) = all(p, "variables").iter().find(|v| t(v, "name") == k) { start(v) } else if k == "time" { json!("night") } else if k == "day" { json!("weekdays") } else if names(p, "timers").contains(&k) { json!("running") } else if names(p, "scenes").contains(&k) { json!("active") } else { json!("on") };
                        if g.keys().any(|x| x.eq_ignore_ascii_case(&k)) { kit::toast::info(ui.ctx(), "That is asked for here already") } else { turned(&mut new, k, to) }
                    } });
                    if total > 1 && controls::icon_button(ui, Icon::Delete, "Take this condition away").clicked() { new[gi].remove(what); }
                });
                let now = match v { Value::Bool(b) => if *b { "yes" } else { "no" }.to_string(), Value::String(s) => s.clone(), v => v.to_string() };
                let low = what.to_lowercase();
                if v.is_object() || v.is_array() && low != "day" { controls::hint(ui, "It compares with something else. Choose above what to look at instead."); }
                else if var == "yes/no" { if let Some(v) = value(ui, "Is", &var, &now, false) { turned(&mut new, what.clone(), v) } }
                else if !var.is_empty() {
                    let (sign, rest) = [">=", "<=", "!=", ">", "<", "="].iter().find_map(|o| now.trim().strip_prefix(o).map(|r| (*o, r.trim().to_string()))).unwrap_or(("=", now.trim().to_string()));
                    let join = |sign: &str, v: &str| if sign == "=" { v.parse::<i64>().map(|n| json!(n)).unwrap_or_else(|_| json!(v)) } else { json!(format!("{sign} {v}")) };
                    let ways = [("=", "is"), ("!=", "is not"), (">", "is above"), (">=", "is at least"), ("<", "is below"), ("<=", "is at most")];
                    if let Some(o) = way(ui, "How it is compared", sign, if var == "text" { &ways[..2] } else { &ways }) { turned(&mut new, what.clone(), join(&o, &rest)) }
                    if let Some(v) = value(ui, "Is", &var, &rest, false) { turned(&mut new, what.clone(), join(sign, &match &v { Value::String(s) => s.clone(), v => v.to_string() })) }
                }
                else if low == "time" {
                    let (how, at) = if let Some(a) = now.strip_prefix("after ") { ("after", a) } else if let Some(a) = now.strip_prefix("before ") { ("before", a) } else { (now.as_str(), "") };
                    if let Some(h) = way(ui, "Is", how, &[("day", "Between sunrise and sunset"), ("night", "Between sunset and sunrise"), ("after", "After a time"), ("before", "Before a time")]) { turned(&mut new, what.clone(), json!(if h == "after" || h == "before" { format!("{h} {}", if at.is_empty() { "18:00" } else { at }) } else { h })) }
                    if !at.is_empty() && let Some(v) = controls::typed(ui, "Time", &levels::said(at, 0), "6:00 PM", 0.0) { match levels::time(&v).filter(|x| x.0.contains(':')) { Some((a, _)) => turned(&mut new, what.clone(), json!(format!("{how} {a}"))), None => kit::toast::info(ui.ctx(), "Not changed. A time like 6:45 AM") } }
                }
                else if low == "day" { if v.is_array() { controls::hint(ui, "On several days"); } else if let Some(d) = way(ui, "Is", &now, &[("weekdays", "A weekday"), ("weekend", "The weekend"), ("Monday", "Monday"), ("Tuesday", "Tuesday"), ("Wednesday", "Wednesday"), ("Thursday", "Thursday"), ("Friday", "Friday"), ("Saturday", "Saturday"), ("Sunday", "Sunday")]) { turned(&mut new, what.clone(), json!(d)) } }
                else if is_device || is_room {
                    let of = if is_device { full(look, what, room) } else { what.clone() };
                    match can(cx, name, &of, is_room) {
                        Some(c) if c.conditions.is_empty() => { controls::hint(ui, "Its driver has nothing that can be looked at."); }
                        Some(c) => { let bare = now.strip_prefix("is ").unwrap_or(&now); if let Some(v) = one_of(ui, "Is", bare, words(&c.conditions, Icon::Conditional), "How it is") { turned(&mut new, what.clone(), json!(v)) } }
                        None => { controls::hint(ui, "One moment..."); }
                    }
                }
                else if names(p, "timers").iter().any(|x| x.eq_ignore_ascii_case(what)) { if let Some(v) = way(ui, "Is", &now, &["running", "stopped", "paused", "run out"].map(|s| (s, s))) { turned(&mut new, what.clone(), json!(v)) } }
                else if names(p, "scenes").iter().any(|x| x.eq_ignore_ascii_case(what)) { if let Some(v) = way(ui, "Is", &now, &["active", "not active"].map(|s| (s, s))) { turned(&mut new, what.clone(), json!(v)) } }
                else { controls::hint(ui, &format!("is {now}")); }
            });
            ui.add_space(4.0);
        }
    }
    // A While can only look at one thing.
    if key == "if" { ui.horizontal(|ui| {
        if let Some(g) = groups.last() && let Some((k, v)) = another(g) && controls::button_with(ui, Icon::Add, "And", controls::Tone::Quiet, true, "").on_hover_text("One more condition that has to be true as well").clicked() && let Some(l) = new.last_mut() { l.insert(k, v); }
        if let Some((k, v)) = another(&Default::default()) && controls::button_with(ui, Icon::Add, "Or", controls::Tone::Quiet, true, "").on_hover_text("Another way for it to be true").clicked() { new.push([(k, v)].into_iter().collect()) }
    }); }
    new.retain(|g| !g.is_empty());
    if new != groups && !new.is_empty() { n[key] = if let [one] = &new[..] { Value::Object(one.clone()) } else { Value::Array(new.into_iter().map(Value::Object).collect()) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_and_days() {
        for (s, n) in [("5", Some(5.0)), ("30s", Some(30.0)), ("2 minutes", Some(120.0)), ("1 min 30 s", Some(90.0)), ("1 hour and 5 minutes", Some(3900.0)), ("0.75 seconds", Some(0.75)), ("soon", None), ("5 5", None), ("", None), ("1 minute 5", None)] { assert_eq!(span(s), n, "{s}") }
        for n in [0.0, 0.75, 5.0, 90.0, 3900.0] { assert_eq!(span(&long(n)), Some(n)) }
        for d in [json!("every day"), json!("weekdays"), json!("weekends"), json!(["Mon", "Sat"])] { assert_eq!(said_days(days(&d)), d) }
        assert_eq!(said_days(days(&Value::Null)), "every day");
    }
    #[test]
    fn a_script_waits_until_all_was_said() {
        for (w, ok) in [(json!({}), false), (json!({ "variable": "Away" }), true), (json!({ "device": "Hall/Motion" }), false), (json!({ "device": "Hall/Motion", "event": "senses motion" }), true), (json!({ "on": "Hall/Keypad" }), false), (json!({ "on": "Hall/Keypad", "key": "Away" }), true), (json!({ "timer": "T" }), true)] { assert_eq!(whole(&w), ok, "{w}") }
    }
}
