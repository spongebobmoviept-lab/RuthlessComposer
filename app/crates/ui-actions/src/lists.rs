//! Variables, timers, macros, scenes, schedules, messages and announcements, with how often each is used.
use crate::find::{list, s};
use crate::make::{Known, Make, What};
use crate::{count, remember};
use area::{Call, Cx, EventRef, Jobs, Msg, Value, json};
use egui::Ui;
use kit::{Ask, Column, Icon, Table, controls, menu, states};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Kind { #[default] Variables, Timers, Macros, Scenes, Schedules, Push, Emails, Announcements }
impl Kind {
    fn one(self) -> &'static str { match self { Kind::Variables => "variable", Kind::Timers => "timer", Kind::Macros => "macro", Kind::Scenes => "scene", Kind::Schedules => "schedule", Kind::Push => "push", Kind::Emails => "email", Kind::Announcements => "announcement" } }
    /// The page of the agent that keeps it: where it is made, changed and deleted.
    fn agent(self) -> &'static str { match self { Kind::Scenes => "scenes_agent", Kind::Schedules => "scheduler_agent", Kind::Timers => "timer_agent", Kind::Macros => "macros_agent", Kind::Push => "push_agent", Kind::Emails => "email_agent", Kind::Announcements => "announcement_agent", Kind::Variables => "" } }
    fn all(self) -> &'static str { match self { Kind::Variables => "variables", Kind::Timers => "timers", Kind::Macros => "macros", Kind::Scenes => "scenes", Kind::Schedules => "schedules", Kind::Push => "pushes", Kind::Emails => "emails", Kind::Announcements => "announcements" } }
    fn icon(self) -> Icon { match self { Kind::Variables => Icon::Variable, Kind::Timers => Icon::Timer, Kind::Macros => Icon::Macro, Kind::Scenes => Icon::Scene, Kind::Schedules => Icon::Scheduler, Kind::Push => Icon::Notification, Kind::Emails => Icon::Email, Kind::Announcements => Icon::Announcement } }
}
#[derive(Clone)]
enum Todo { Add(Kind, String), Rename(Kind, Value, String), Delete(Kind, Value), Set(Value, String), Run(String), /** Made in the same window as beside a script. */ Made(What, String, Value) }

#[derive(Default)]
pub struct Lists { kind: Kind, /** Of a new variable. */ new: Option<(String, i64)>, table: Table, /** What is used stands there too. */ used: bool, made: Option<(Arc<Value>, Kind, bool)>, rows: Vec<Value>, ask: Option<Ask<Todo>>, jobs: Jobs<Todo>, agent: bool, make: Option<Make>, /** A Boolean, and what it shall be. */ set: Option<(Value, bool)> }

fn type_word(t: i64) -> &'static str { match t { 4 => "Boolean", 2 => "Number", 1 => "String", 3 => "Float", _ => "" } }
/// Milliseconds as people say it.
fn long(ms: i64) -> String { let s = ms / 1000; match s { _ if ms < 1000 => format!("{ms} ms"), _ if s % 3600 == 0 => count((s / 3600) as usize, "hour", "hours"), _ if s % 60 == 0 => count((s / 60) as usize, "minute", "minutes"), _ if s < 60 => count(s as usize, "second", "seconds"), _ => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }
fn value(k: Kind, r: &Value) -> String {
    match k {
        Kind::Variables => { let v = s(r, "value"); if r["type"] == 4 { if matches!(v.as_str(), "1" | "true" | "True") { "True".into() } else { "False".into() } } else { v } }
        Kind::Timers => format!("{}{}", long(r["interval_ms"].as_i64().unwrap_or(0)), if r["repeating"] == true { ", again and again" } else { "" }),
        Kind::Macros => count(r["steps"].as_u64().unwrap_or(0) as usize, "line", "lines"),
        Kind::Scenes | Kind::Push | Kind::Emails | Kind::Announcements => String::new(),
        Kind::Schedules => if r["enabled"] == false { "No".into() } else { "Yes".into() },
    }
}

impl Lists {
    pub fn finish(&mut self, cx: &mut Cx) {
        for (t, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => {
                if matches!(t, Todo::Add(Kind::Macros, _)) && e.detail.as_ref().is_some_and(|d| d["add_agent"] == true) { self.agent = true; self.ask = Some(Ask::text("New macro", "The project has no Macros agent yet. It will be added. Name of the macro", "", "Add both", Todo::Add(Kind::Macros, String::new()))) } else { cx.error(&e) }
                continue
            } };
            match t {
                Todo::Add(k, n) => { cx.ok(format!("Added {} {n}", k.one())); remember(cx, format!("add {} {n}", k.one()), &v) }
                Todo::Rename(k, r, n) => {
                    cx.ok(v["note"].as_str().map(str::to_string).unwrap_or_else(|| format!("Renamed to {n}")));
                    let title = area::said("rename", &s(&r, "name"), "", &n);
                    match k { Kind::Macros => remember(cx, title, &v), _ => { let (a, b) = (rename(k, &r, &s(&r, "name")), rename(k, &r, &n)); if let (Some(a), Some(b)) = (a, b) { cx.did(title, Call::new("agents", a.0, a.1), Call::new("agents", b.0, b.1)) } } }
                }
                Todo::Delete(_, r) => { let n = s(&r, "name"); cx.ok(format!("Deleted {n}")); remember(cx, format!("delete {n}"), &v) }
                Todo::Set(r, new) => { cx.ok(format!("{} is {new} now", s(&r, "name"))); let c = |v: &str| Call::new("agents", "variable_set", json!({ "variable_id": r["id"], "value": v })); cx.did(area::said("change", &format!("the value of {}", s(&r, "name")), &s(&r, "value"), &new), c(&s(&r, "value")), c(&new)) }
                Todo::Run(n) => cx.ok(format!("Sent: execute macro {n}")),
                Todo::Made(what, n, a) => { cx.ok(format!("Added {n}")); crate::make::undoable(cx, what, &n, a, &v) }
            }
        }
        if let Some((t, text)) = Ask::show(&mut self.ask, cx.ctx) { self.start(t, text, cx) }
        let known = Known::read(self.make.as_ref(), cx);
        if let Some((what, name, (area, op, args), _)) = Make::show(&mut self.make, cx.ctx, &known) { let j = cx.run(area, op, args.clone()); self.jobs.start(Todo::Made(what, name, args), j) }
        self.true_or_false(cx);
    }
    /// The value of a Boolean is picked, not typed.
    fn true_or_false(&mut self, cx: &mut Cx) {
        let Some((r, on)) = &mut self.set else { return };
        let (mut yes, mut no) = (false, false);
        let open = kit::dialog::show(cx.ctx, &format!("Value of {}", s(r, "name")), 380.0, |ui| {
            controls::row(ui, "New value", |ui| controls::segments(ui, on, &[(true, "True"), (false, "False")]));
            controls::hint(ui, "Its own script runs when the value changes.");
        }, |ui| { yes = controls::button_with(ui, Icon::None, "Set", controls::Tone::Primary, true, "").clicked(); no = controls::button(ui, Icon::None, "Cancel").clicked(); });
        let (r, on) = (r.clone(), *on);
        if yes || no || !open { self.set = None }
        if yes { self.start(Todo::Set(r, String::new()), if on { "1" } else { "0" }.into(), cx) }
    }
    fn start(&mut self, t: Todo, text: String, cx: &mut Cx) {
        let (t, job) = match t {
            Todo::Add(k, _) => (Todo::Add(k, text.clone()), cx.run("find", "macro_add", json!({ "name": text, "add_agent": std::mem::take(&mut self.agent) }))),
            Todo::Rename(k, r, _) => { if text == s(&r, "name") { return } let Some((op, a)) = rename(k, &r, &text) else { return }; let area = if k == Kind::Macros { "find" } else { "agents" }; (Todo::Rename(k, r, text), cx.run(area, op, a)) }
            Todo::Delete(k, r) => { let (area, op, a) = match k { Kind::Variables => ("agents", "variable_remove", json!({ "variable_id": r["id"] })), Kind::Timers => ("agents", "timer_delete", json!({ "id": r["id"] })), _ => ("find", "macro_delete", json!({ "id": r["id"], "confirm": true })) }; let j = cx.run(area, op, a); (Todo::Delete(k, r), j) }
            Todo::Set(r, _) => { let j = cx.run("agents", "variable_set", json!({ "variable_id": r["id"], "value": text })); (Todo::Set(r, text), j) }
            Todo::Made(..) => return,
            Todo::Run(n) => { let j = cx.run("find", "macro_run", json!({ "name": n })); (Todo::Run(n), j) }
        };
        self.jobs.start(t, job);
    }

    /// Answers what to look for, when "where used" was asked.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Value> {
        let v = cx.ops.read::<Value>("find", "lists", json!({})).show(ui, cx.ops, "Reading the lists...")?;
        let kind = self.kind;
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.kind, &[(Kind::Variables, "Variables"), (Kind::Timers, "Timers"), (Kind::Macros, "Macros"), (Kind::Scenes, "Advanced Lighting Scenes"), (Kind::Schedules, "Scheduler"), (Kind::Push, "Push Notifications"), (Kind::Emails, "Emails"), (Kind::Announcements, "Announcements")]);
            { let mut only = !self.used; if controls::switch(ui, &mut only, "Only what nothing uses").changed() { self.used = !only } }
        });
        if kind != self.kind { self.table.selected.clear() }
        let k = self.kind;
        if !self.made.as_ref().is_some_and(|(a, b, u)| Arc::ptr_eq(a, &v) && *b == k && *u == self.used) {
            self.rows = list(&v, k.all()).into_iter().filter(|r| self.used || r["uses"] == 0 && r["steps"] == 0).cloned().collect();
            self.made = Some((v.clone(), k, self.used));
        }
        let row = self.table.one().and_then(|id| self.rows.iter().find(|r| r["id"].as_i64() == Some(id))).cloned();
        let mut press = None;
        controls::toolbar(ui, |ui| {
            controls::search(ui, &mut self.table.filter, "Find in this list", 200.0);
            let here = "This is made on its own page, in Agents";
            if controls::button_with(ui, Icon::Add, "Add...", controls::Tone::Normal, !matches!(k, Kind::Scenes | Kind::Schedules), here).clicked() { press = Some("new") }
            // What has its own page is made and changed there: the way leads to it.
            if !v[k.agent()].is_null() && controls::button_with(ui, Icon::AreaAgents, "Open in Agents", controls::Tone::Quiet, true, "").clicked() { press = Some("agents") }
            for (what, icon, text) in [("uses", Icon::AreaFind, "Where Used"), ("open", Icon::AreaProgramming, "Open in Programming"), ("rename", Icon::Rename, "Rename..."), ("delete", Icon::Delete, "Delete...")] {
                let off = off(k, what, row.as_ref());
                if controls::button_with(ui, icon, text, controls::Tone::Quiet, off.is_none(), off.unwrap_or("")).clicked() { press = Some(what) }
            }
        });
        if self.new.is_some() { self.new_variable(ui, cx) }
        if v["unknown"].as_array().is_some_and(|u| u.iter().any(|x| x == k.one())) {
            states::empty(ui, k.icon(), if k == Kind::Macros { "No macros yet" } else { "This list could not be read" }, if k == Kind::Macros { "A macro is a script with a name that other scripts run. New adds the Macros agent too." } else { "The controller did not answer. Nothing was changed." });
        } else {
            let cols = [Column::new("name", "Name", 220.0).grow(), Column::new("value", match k { Kind::Timers => "Interval", Kind::Macros => "Size", Kind::Schedules => "Enabled", _ => "Value" }, 160.0), Column::new("type", if k == Kind::Schedules { "Made by" } else { "Type" }, if k == Kind::Schedules { 130.0 } else { 90.0 }), Column::new("uses", "Used by", 80.0).right(), Column::new("steps", "Own lines", 90.0).right()];
            let rows = &self.rows;
            let out = self.table.view(&cols, rows.len(), |i| rows[i]["id"].as_i64().unwrap_or(0)).single().empty(if !self.used { "All of them are used" } else { "There are none" })
                .icon(|_| (k.icon(), None))
                .text(|i, c| Cow::Owned(match c { 0 => s(&rows[i], "name"), 1 => value(k, &rows[i]), 2 if k == Kind::Schedules => s(&rows[i], "creator"), 2 => type_word(rows[i]["type"].as_i64().unwrap_or(0)).into(), 3 => rows[i]["uses"].to_string(), _ => rows[i]["steps"].to_string() }))
                .show(ui);
            if out.activated.is_some() { press = Some("uses") }
            out.menu(|ui, id| {
                let r = rows.iter().find(|r| r["id"].as_i64() == Some(id));
                for (what, icon, text) in [("uses", Icon::AreaFind, "Where Used"), ("open", Icon::AreaProgramming, "Open in Programming"), ("set", Icon::Edit, "Set value..."), ("run", Icon::Play, "Execute..."), ("rename", Icon::Rename, "Rename...")] {
                    if what == "set" && k != Kind::Variables || what == "run" && k != Kind::Macros { continue }
                    if menu::item_with(ui, icon, text, "", None, off(k, what, r).unwrap_or("")).clicked() { press = Some(what) }
                }
                menu::separator(ui);
                if off(k, "delete", r).is_none() && menu::danger(ui, Icon::Delete, "Delete...", "").clicked() { press = Some("delete") }
            });
        }
        // A right click selects first, so look again.
        let row = self.table.one().and_then(|id| self.rows.iter().find(|r| r["id"].as_i64() == Some(id))).cloned();
        match (press?, row) {
            ("agents", _) => if let Some(id) = v[k.agent()].as_i64() { cx.publish(Msg::OpenItem { area: "agents", id }) },
            ("new", _) if ui_script::shared::look_only(cx.ops) => kit::toast::info(cx.ctx, ui_script::shared::LOOK),
            // The same window as beside a script: how long, and whether it repeats; to whom; in which rooms.
            ("new", _) if matches!(k, Kind::Timers | Kind::Push | Kind::Emails | Kind::Announcements) => self.make = Some(Make::new(match k { Kind::Timers => What::Timer, Kind::Push => What::Push, Kind::Emails => What::Email, _ => What::Announcement })),
            ("new", _) => if k == Kind::Variables { self.new = Some((String::new(), 4)) } else { self.ask = Some(Ask::text(format!("New {}", k.one()), "Name of the macro", "", "Add", Todo::Add(k, String::new()))) },
            ("uses", Some(r)) => return Some(if k == Kind::Variables { json!({ "device": r["device"], "variable": r["id"] }) } else { json!({ k.one(): r["id"] }) }),
            ("open", Some(r)) => if let Some(event) = script(k, &r, &v) { cx.publish(Msg::OpenScript { event, step: None }) },
            ("rename", Some(r)) => self.ask = Some(Ask::text(format!("Rename {}", k.one()), "New name", s(&r, "name"), "Rename", Todo::Rename(k, r, String::new()))),
            ("set", Some(r)) if r["type"] == 4 => { let on = matches!(s(&r, "value").as_str(), "1" | "true" | "True"); self.set = Some((r, !on)) }
            ("set", Some(r)) => self.ask = Some(Ask::text(format!("Value of {}", s(&r, "name")), "New value", s(&r, "value"), "Set", Todo::Set(r, String::new()))),
            ("run", Some(r)) => self.ask = Some(Ask::new("Execute Macro", format!("Execute \"{}\" now? It does what its script says, to the real devices.", s(&r, "name")), "Execute", Todo::Run(s(&r, "name")))),
            ("delete", Some(r)) => {
                let (u, n) = (r["uses"].as_u64().unwrap_or(0) as usize, r["steps"].as_u64().unwrap_or(0) as usize);
                let mut lost = Vec::new();
                if n > 0 { lost.push(format!("Its own {} lost.", if n == 1 { "line is".into() } else { format!("{n} lines are") })) }
                if u > 0 { lost.push(if k == Kind::Timers { format!("{} it and will do nothing there any more.", count(u, "line uses", "lines use")) } else { format!("The controller also takes out {} it.", count(u, "line that uses", "lines that use")) }) }
                if lost.is_empty() { lost.push("Nothing uses it.".into()) }
                if k == Kind::Variables { lost.push("This cannot be undone. Its script stays in Script Changes.".into()) }
                self.ask = Some(Ask::danger(format!("Delete {}", k.one()), format!("Delete \"{}\"? {}", s(&r, "name"), lost.join(" ")), "Delete", Todo::Delete(k, r)));
            }
            _ => {}
        }
        None
    }

    fn new_variable(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some((name, kind)) = &mut self.new else { return };
        let (mut add, mut stop) = (false, false);
        controls::padded(ui, |ui| ui.horizontal(|ui| {
            let r = controls::named(controls::field(ui, name, "Name of the variable", 240.0), "Name of the variable");
            add = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            controls::choice(ui, "Type of the variable", kind, &[(4, "Boolean"), (2, "Number"), (1, "String"), (3, "Float")], 120.0);
            add |= controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, !name.trim().is_empty(), "Type a name first").clicked();
            stop = controls::button(ui, Icon::None, "Cancel").clicked();
        }));
        if add && !name.trim().is_empty() {
            let n = name.trim().to_string();
            let job = cx.run("agents", "variable_add", json!({ "name": n, "type": *kind, "value": if *kind == 1 { "" } else { "0" } }));
            self.jobs.start(Todo::Add(Kind::Variables, n), job);
            stop = true;
        }
        if stop { self.new = None }
    }
}

fn rename(k: Kind, r: &Value, to: &str) -> Option<(&'static str, Value)> {
    Some(match k { Kind::Variables => ("variable_rename", json!({ "variable_id": r["id"], "name": to })), Kind::Timers => ("timer_modify", json!({ "id": r["id"], "name": to })), Kind::Scenes => ("scene_rename", json!({ "scene_id": r["id"], "name": to })), Kind::Push | Kind::Emails | Kind::Announcements => return None, Kind::Macros => ("macro_rename", json!({ "id": r["id"], "to": to })), Kind::Schedules => return None })
}
/// Why a button is off.
fn off(k: Kind, what: &str, r: Option<&Value>) -> Option<&'static str> {
    if r.is_none() { return Some("Select one in the list first") }
    match (what, k) {
        ("open", Kind::Scenes) => Some("A scene has several events. Look under Advanced Lighting in Programming"),
        ("open", Kind::Push | Kind::Emails | Kind::Announcements) => Some("It has no script of its own. Where Used shows the scripts that send or play it"),
        ("rename", Kind::Schedules | Kind::Push | Kind::Emails | Kind::Announcements) => Some("This is renamed on its own page, in Agents"),
        ("delete", Kind::Scenes | Kind::Schedules | Kind::Push | Kind::Emails | Kind::Announcements) => Some("This is deleted on its own page, in Agents"),
        _ => None,
    }
}
/// The script that belongs to a thing.
fn script(k: Kind, r: &Value, all: &Value) -> Option<EventRef> {
    let id = r["id"].as_i64()?;
    let name = s(r, "name");
    Some(match k {
        Kind::Variables => EventRef { device: crate::data::VARIABLES, event: id, variable: Some(id), title: format!("When Variables->{name} changes") },
        Kind::Timers => EventRef { device: all["timer_agent"].as_i64()?, event: 100_000 + id, variable: None, title: format!("When Timer '{name}' expires") },
        Kind::Macros => EventRef { device: all["macros_agent"].as_i64()?, event: id, variable: None, title: format!("When macro '{name}' is executed") },
        Kind::Schedules => EventRef { device: all["scheduler_agent"].as_i64()?, event: id, variable: None, title: format!("When scheduled event '{name}' executes") },
        Kind::Scenes | Kind::Push | Kind::Emails | Kind::Announcements => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_how_long_like_people_do() { assert_eq!([500, 1000, 300_000, 10_800_000, 90_000].map(super::long), ["500 ms", "1 second", "5 minutes", "3 hours", "0:01:30"]) }
}
