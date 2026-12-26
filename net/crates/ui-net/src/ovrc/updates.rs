//! The page Updates of a location: what is out of date, one after the other, with the gear the house is online with last and the controller at the
//! very end. Each start and stop is a question of the engine first, which wants the name typed: an older version may not go back on.
use super::gear::{Act, ask};
use super::newjob_ask::Said;
use super::saving::{self, Saving};
use super::shapes::{Kept, trouble};
use area::{AreaError, Cx, Jobs, Msg, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(60);
/// So often it is asked how far an update of a controller is: as OvrC's own page does.
const RUNS: Duration = Duration::from_secs(5);
const WAIT: &str = "Another one runs in this house. One after the other";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct List { pub updates: Vec<Item>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Item { pub device: String, pub name: String, pub kind_name: String, pub now: String, /** A controller: its Control4 OS. */ pub os: bool, /** The house is online with it. */ pub last: bool, /** `ready`, `waiting` or `running`. */ pub state: String, pub answers: bool, pub why_not: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Firmware { pub new: String, pub notes: String, pub notes_link: String, pub can: bool, pub why_not: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Os { pub now: String, pub new: String, pub notes: String, pub notes_link: String, pub others: Vec<Other>, pub in_the_way: Vec<String>, pub warning: String, pub can: bool, pub why: String, pub why_not: String, pub run: Option<Run> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Other { pub name: String, pub room: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Run { pub over: bool, pub to: String, pub says: String, pub good: Option<bool>, pub can_stop: bool, pub devices: Vec<Part> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Part { pub name: String, pub state: String, pub percent: Option<i64>, pub version: String }

enum Todo { List(String), One(String), Os(String) }
/// What was clicked.
pub enum Click { Act(Act), /** Registering is on the page Control. */ Control }

#[derive(Default)]
pub struct Updates { jobs: Jobs<Todo>, location: String, list: Kept<List>, one: HashMap<String, Kept<Firmware>>, os: HashMap<String, Kept<Os>>, /** "What is new" of these is open. */ open: Vec<String>, saving: Saving, saved: bool }
impl Updates {
    pub fn again(&mut self) { self.list.again(); self.one.values_mut().for_each(Kept::again); self.os.values_mut().for_each(Kept::again) }
    /// Call it in every frame. An error that says that somebody has to sign in.
    pub fn work(&mut self) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            match todo {
                Todo::List(l) => if self.location == l { self.list.take(r) },
                Todo::One(d) => if let Some(k) = self.one.get_mut(&d) { k.take(r) },
                Todo::Os(d) => if let Some(k) = self.os.get_mut(&d) {
                    let ran = k.now.as_ref().is_some_and(Os::runs);
                    k.take(r);
                    // It is over: the versions in the list are others now.
                    if ran && !k.now.as_ref().is_some_and(Os::runs) { self.list.again() }
                },
            }
        }
        None
    }
    fn want(&mut self, cx: &Cx, l: &str) {
        if self.location != l { let saving = std::mem::take(&mut self.saving); *self = Updates { location: l.into(), saving, ..Default::default() } }
        let busy = self.list.now.as_ref().is_some_and(|k| k.updates.iter().any(|x| x.state != "ready"));
        if let Some(a) = self.list.due(if busy { OLD / 4 } else { OLD }) { self.jobs.start(Todo::List(l.into()), cx.run("ovrc", "updates", super::args(json!({ "location": l }), a || busy))) }
        for x in self.list.now.iter().flat_map(|k| &k.updates) {
            let of = json!({ "device": x.device });
            if x.os {
                let k = self.os.entry(x.device.clone()).or_default();
                if let Some(a) = k.due(if k.now.as_ref().is_some_and(Os::runs) { RUNS } else { OLD }) { self.jobs.start(Todo::Os(x.device.clone()), cx.run("ovrc", "os_state", super::args(of, a))) }
            } else if self.open.contains(&x.device) && let Some(a) = self.one.entry(x.device.clone()).or_default().due(OLD * 5) { self.jobs.start(Todo::One(x.device.clone()), cx.run("ovrc", "update", super::args(of, a))) }
        }
        self.saving.work(cx);
        // The backup that was missing is there: what stands in the way is another thing now.
        if self.saving.done() != self.saved { self.saved = self.saving.done(); if self.saved { self.os.values_mut().for_each(Kept::again) } }
    }

    /// `on`: something can be sent now, else `wait` says why not.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, l: &str, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<Click> {
        self.want(cx, l);
        let mut out = None;
        let Some(k) = &self.list.now else {
            match &self.list.error { Some(e) if !self.list.busy() => { let (t, x) = trouble(e); if states::error(ui, t, &x) { self.list.again() } } _ => states::loading(ui, "Looking what is out of date...") }
            return None;
        };
        if k.updates.is_empty() { states::empty(ui, Icon::Ok, "Nothing is out of date", &k.says); return None }
        let busy = k.updates.iter().any(|x| x.state != "ready") || self.os.values().any(|o| o.now.as_ref().is_some_and(Os::runs));
        let (on, wait) = if busy { (false, WAIT) } else { (on, wait) };
        let mut toggle = None;
        scroll(ui, "ovrc updates", |ui| controls::padded(ui, |ui| {
            ui.add(egui::Label::new(&k.says).wrap());
            if let Some(e) = &self.list.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            for x in &k.updates {
                ui.add_space(8.0);
                controls::card(ui, "", |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    head(ui, x);
                    if let Some((_, s)) = said.filter(|s| s.0 == x.device) { s.ui(ui) }
                    if x.os {
                        match self.os.get(&x.device) {
                            Some(Kept { now: Some(o), .. }) => if let Some(c) = o.ui(ui, cx, x, on, wait, &self.saving) { match c { Do::Click(c) => out = Some(c), Do::Save => self.saving.start(cx) } },
                            Some(Kept { error: Some(e), .. }) => states::note(ui, Icon::Warning, &trouble(e).1),
                            _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the controller..."); }); }
                        }
                        return;
                    }
                    let open = self.open.contains(&x.device);
                    ui.horizontal_wrapped(|ui| {
                        match x.state.as_str() {
                            "running" => controls::hint(ui, "It starts again by itself, and is away for up to ten minutes. Do not cut its power."),
                            "waiting" => { if controls::named(controls::button(ui, Icon::Stop, "Stop it..."), &format!("Stop {}...", x.name)).clicked() { out = Some(Click::Act(ask(&x.device, "update_stop", json!({ "device": x.device })))) } return }
                            _ => { if start(ui, &x.name, on && x.answers, if x.answers { wait } else { &x.why_not }) { out = Some(Click::Act(ask(&x.device, "update_start", json!({ "device": x.device })))) } if x.answers { return } controls::hint(ui, &x.why_not) }
                        };
                    });
                    if controls::named(controls::link(ui, if open { "Hide what is new" } else { "What is new" }), &format!("What is new for {}", x.name)).clicked() { toggle = Some(x.device.clone()) }
                    if open {
                        match self.one.get(&x.device) {
                            Some(Kept { now: Some(f), .. }) => { controls::hint(ui, &if f.new.is_empty() { f.why_not.clone() } else { format!("{} becomes {}", or(&x.now, "The version it has"), f.new) }); notes(ui, &f.notes, &f.notes_link) }
                            Some(Kept { error: Some(e), .. }) => states::note(ui, Icon::Warning, &trouble(e).1),
                            _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading..."); }); }
                        }
                    }
                });
            }
        }));
        if let Some(d) = toggle { if self.open.contains(&d) { self.open.retain(|o| *o != d) } else { self.open.push(d) } }
        out
    }
}
enum Do { Click(Click), Save }

impl Os {
    fn runs(&self) -> bool { self.run.as_ref().is_some_and(|r| !r.over) }
    fn ui(&self, ui: &mut Ui, cx: &mut Cx, x: &Item, on: bool, wait: &str, saving: &Saving) -> Option<Do> {
        let mut out = None;
        if let Some(r) = &self.run {
            states::note(ui, if r.over { if r.good == Some(true) { Icon::Ok } else { Icon::Warning } } else { Icon::Info }, &r.says);
            for d in &r.devices { ui.horizontal_wrapped(|ui| { ui.label(&d.name); controls::hint(ui, &[d.state.clone(), d.percent.filter(|_| !r.over).map_or(String::new(), |p| format!("{p}%")), d.version.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")); }); }
            if !r.over {
                controls::hint(ui, "Leave the controller its power and its network. This page looks every few seconds; the update goes on without it.");
                if r.can_stop && controls::named(controls::button(ui, Icon::Stop, "Stop it..."), &format!("Stop {}...", x.name)).clicked() { out = Some(Do::Click(Click::Act(ask(&x.device, "os_stop", json!({ "device": x.device }))))) }
                return out
            }
        }
        if !self.new.is_empty() { ui.label(format!("Control4 OS {} becomes {}", or(&self.now, "it has now"), self.new)); }
        if !self.others.is_empty() { ui.add(egui::Label::new(format!("With it: {}", self.others.iter().map(|o| if o.room.is_empty() { o.name.clone() } else { format!("{} ({})", o.name, o.room) }).collect::<Vec<_>>().join(", "))).wrap()); }
        for t in &self.in_the_way { states::note(ui, Icon::Warning, t) }
        if !self.warning.is_empty() { states::note(ui, Icon::Warning, &self.warning) }
        if !self.can { ui.add(egui::Label::new(&self.why_not).wrap()); }
        ui.horizontal_wrapped(|ui| {
            // What is missing has its button right here.
            match self.why.as_str() {
                "needs_backup" => if saving.button(ui, "Back up first") { out = Some(Do::Save) },
                "not_registered" => if controls::button(ui, Icon::Key, "Register it under Control").clicked() { out = Some(Do::Click(Click::Control)) },
                "not_connected" => if controls::button(ui, Icon::Controller, "Connect...").on_hover_text("The list of controllers. Choose the one of this house").clicked() { cx.publish(Msg::Run("shell.connect".into())) },
                _ => {}
            }
            if start(ui, &x.name, on && self.can, if self.can { wait } else { &self.why_not }) { out = Some(Do::Click(Click::Act(ask(&x.device, "os_update", json!({ "device": x.device }))))) }
        });
        if saving.line(ui) { saving::page(cx) }
        notes(ui, &self.notes, &self.notes_link);
        out
    }
}
fn or<'a>(t: &'a str, no: &'a str) -> &'a str { if t.is_empty() { no } else { t } }
fn head(ui: &mut Ui, x: &Item) {
    let c = colors();
    ui.horizontal_wrapped(|ui| {
        if x.os { Icon::Controller } else { Icon::Device }.show(ui);
        ui.label(RichText::new(or(&x.name, "No name")).font(body_medium()).color(c.strong));
        controls::hint(ui, &[x.kind_name.as_str(), &if x.now.is_empty() { String::new() } else { format!("has {}", x.now) }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
        let (word, ink) = match x.state.as_str() { "running" => ("Is being updated", c.info), "waiting" => ("Waits to begin", c.info), _ => ("Newer version", c.accent) };
        controls::badge(ui, word, ink);
        if x.last && !x.os { controls::badge(ui, "Last, and alone", c.warn).on_hover_text("The house is online with it. It is cut off while this one starts again"); }
    });
}
fn start(ui: &mut Ui, name: &str, on: bool, why: &str) -> bool { controls::named(controls::button_with(ui, Icon::Download, "Update it...", controls::Tone::Normal, on, why), &format!("Update {name}...")).on_hover_text("It asks first, and wants the name typed").clicked() }
fn notes(ui: &mut Ui, text: &str, link: &str) {
    if !text.is_empty() { ui.add(egui::Label::new(text).wrap()); }
    if !link.is_empty() && controls::link(ui, "Read what is new").on_hover_text(link).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(link)) }
}
