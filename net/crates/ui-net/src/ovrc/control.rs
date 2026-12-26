//! The part Control beside the list of controllers: what OvrC knows about one, its routines, the programs that run on it with their logs and a
//! few commands that only look, the cloud backups of the house, and its rooms beside those of the open project. What stands here is read; each
//! change is a question of the engine. What OvrC cannot do from here has a button to the page that can.
use super::draw;
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::power::{theirs, waiting};
use super::shapes::{Controller, Kept, trouble};
use crate::list::ago;
use crate::room::scaled;
use area::{AreaError, Cx, Jobs, Msg, Value, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);
const SAME: &str = "Nothing is different yet";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Config { pub version: String, /** It is the one the program is connected to. */ pub connected: bool, pub says: String, pub why_not: String, pub director: Director, pub zigbee: Option<i64>, pub zwave: Option<i64>, pub cec: Cec, pub waits_for_sync: Option<bool>, pub commands: Vec<Command> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Director { pub state: String, pub role: String, pub version: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Cec { pub supported: Option<bool>, pub on: Option<bool> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Command { pub command: String, pub says: String, /** "address", "folder", "log" or "program": what else it wants to know. */ pub needs: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Routines { pub known: bool, pub says: String, pub routines: Vec<Routine>, pub gallery: Vec<Ready>, pub history: Vec<Past> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Routine { pub routine: String, pub name: String, /** The name it has in the gallery. */ pub of: String, pub on: Option<bool>, pub category: String, pub starts: String, pub devices: String, /** Nothing is missing in its settings. */ pub complete: Option<bool> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Ready { pub file: String, pub name: String, pub says: String, pub category: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Past { pub at: i64, pub what: String, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Inside { pub name: String, pub of: String, pub about: String, pub on: Option<bool>, pub says: String, pub settings: Vec<Setting> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Setting { pub section: String, pub object: String, pub kind: String, pub label: String, pub value: Value, pub secret: bool, pub missing: bool, pub from: Option<i64>, pub to: Option<i64>, pub step: Option<f64>, pub choices: Vec<Pick>, pub least: Option<i64>, pub most: Option<i64>, pub can_change: bool }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Pick { pub value: String, pub label: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Programs { pub known: bool, pub says: String, pub levels: Vec<String>, pub programs: Vec<Program> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Program { pub program: String, pub on: Option<bool>, pub level: String, pub has_log: bool, pub director: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Log { pub log: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Backups { pub known: bool, pub says: String, pub backups: Vec<Backup>, pub can_now: bool, pub why_not: String, pub last: Last, /** There is room for one more. */ pub room: Option<bool>, pub clock: Option<Clock>, pub with: Vec<With> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Backup { pub backup: String, pub at: i64, pub made: String, pub kind: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Last { pub at: i64, pub good: Option<bool> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Clock { pub on: bool, pub days: Vec<String>, pub hour: i64, pub with: Vec<String>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct With { pub with: String, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Rooms { pub rooms: Vec<Room>, /** The rooms of the open project, when it is the one of this house. */ pub project: Option<Vec<String>>, pub missing: Option<Vec<String>>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Room { pub room: String, pub name: String, pub devices: Vec<String>, pub tied: bool, pub in_project: Option<bool>, pub can_change: bool, pub why_not: String }

// ------------------------------------------------------------------- what is filled in

/// The word for the engine, the short one for the button.
const DAYS: [(&str, &str); 7] = [("monday", "Mon"), ("tuesday", "Tue"), ("wednesday", "Wed"), ("thursday", "Thu"), ("friday", "Fri"), ("saturday", "Sat"), ("sunday", "Sun")];
#[derive(Clone, PartialEq)]
pub struct Form { /** The location: what became of it stands there. */ pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    Routine { device: String, routine: String, was: String, name: String },
    Setting(Box<Fill>),
    Now { with: Vec<(String, String, bool)> },
    Clock { was: When, now: When },
    /// `room` empty: a new one.
    Room { room: String, was: String, name: String },
}
/// A setting of a routine while it is filled in.
#[derive(Clone, PartialEq)]
pub struct Fill { device: String, routine: String, object: String, label: String, kind: String, secret: bool, from: Option<i64>, to: Option<i64>, least: i64, most: i64, was: String, text: String, picks: Vec<(String, String, bool)> }
#[derive(Clone, PartialEq)]
pub struct When { on: bool, days: [bool; 7], hour: i64, with: Vec<(String, String, bool)> }
fn chosen(l: &[(String, String, bool)]) -> Vec<&str> { l.iter().filter(|p| p.2).map(|p| p.0.as_str()).collect() }

impl Fill {
    fn new(device: &str, routine: &str, s: &Setting) -> Fill {
        let was = s.parts().join(",");
        Fill { device: device.into(), routine: routine.into(), object: s.object.clone(), label: s.label.clone(), kind: s.kind.clone(), secret: s.secret, from: s.from, to: s.to, least: s.least.unwrap_or(1), most: s.most.unwrap_or(1).max(1), text: if matches!(s.kind.as_str(), "time" | "date" | "datetime") && !was.is_empty() { s.words() } else { was.clone() }, picks: s.choices.iter().map(|c| (c.value.clone(), c.label.clone(), s.parts().contains(&c.value))).collect(), was }
    }
    fn why_not(&self) -> Option<String> {
        let t = self.text.trim();
        match self.kind.as_str() {
            "list" => {
                let n = chosen(&self.picks).len() as i64;
                if n < self.least || n > self.most { return Some(if self.least == self.most { format!("Choose {}", self.least) } else { format!("Choose {} to {}", self.least, self.most) }) }
                (chosen(&self.picks).join(",") == self.was).then(|| SAME.into())
            }
            "number" | "slider" => match t.parse::<f64>() {
                Err(_) => Some("It has to be a number".into()),
                Ok(n) if self.from.is_some_and(|a| n < a as f64) || self.to.is_some_and(|b| n > b as f64) => Some(format!("It is a number from {} to {}", self.from.unwrap_or(0), self.to.unwrap_or(0))),
                Ok(_) => (t == self.was).then(|| SAME.into()),
            },
            "time" if draw::typed(t).is_none() => Some("A time looks like 6:30 PM".into()),
            "date" if self.plain().len() != 8 => Some("A day looks like 2026-12-24".into()),
            "datetime" if self.plain().len() != 12 => Some("Day and time look like 2026-12-24 18:30".into()),
            "time" | "date" | "datetime" => (self.plain() == self.was).then(|| SAME.into()),
            _ if self.secret => t.is_empty().then(|| "Type the new password".into()),
            _ => (t == self.was).then(|| SAME.into()),
        }
    }
    /// A time or a day as the routine keeps it: digits alone.
    fn plain(&self) -> String { let t = if self.kind == "time" { draw::typed(&self.text).unwrap_or_default() } else { self.text.clone() }; t.chars().filter(char::is_ascii_digit).collect() }
    fn value(&self) -> Value {
        match self.kind.as_str() {
            "time" | "date" | "datetime" => json!(self.plain()),
            "list" => json!(chosen(&self.picks)),
            "number" | "slider" => self.text.trim().parse::<i64>().map(|n| json!(n)).unwrap_or_else(|_| json!(self.text.trim().parse::<f64>().unwrap_or(0.0))),
            _ => json!(self.text.trim()),
        }
    }
}
impl Setting {
    /// The value as words of the engine: one, or the chosen ones of a list.
    fn parts(&self) -> Vec<String> {
        let one = |v: &Value| match v { Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() };
        let all = match &self.value { Value::Array(l) => l.iter().map(one).collect(), v if self.kind == "list" => one(v).split(',').map(str::to_string).collect(), v => vec![one(v)] };
        all.into_iter().filter(|s| !s.is_empty()).collect()
    }
    fn on(&self) -> bool { self.parts().first().is_some_and(|s| s == "true" || s == "1") }
    fn words(&self) -> String {
        if self.secret { return "A password. It is not shown".into() }
        let p: Vec<String> = self.parts().iter().map(|v| self.choices.iter().find(|c| c.value == *v).map_or(v.clone(), |c| c.label.clone())).collect();
        let t = p.join(", ");
        match (self.kind.as_str(), t.is_ascii(), t.len()) { (_, _, 0) => "Nothing yet".into(), ("time", true, 4) => draw::shown(&t), ("date", true, 8) => format!("{}-{}-{}", &t[..4], &t[4..6], &t[6..]), ("datetime", true, 12) => format!("{}-{}-{} {}:{}", &t[..4], &t[4..6], &t[6..8], &t[8..10], &t[10..]), _ => t }
    }
}

impl Form {
    pub fn title(&self) -> &'static str { match &self.what { What::Routine { .. } => "Rename the routine", What::Setting(_) => "Change the setting", What::Now { .. } => "Back up to the cloud", What::Clock { .. } => "When it backs up by itself", What::Room { room, .. } if room.is_empty() => "A new room in OvrC", What::Room { .. } => "Rename the room" } }
    pub fn why_not(&self) -> Option<String> {
        match &self.what {
            What::Routine { was, name, .. } | What::Room { was, name, .. } => if name.trim().is_empty() { Some("It needs a name".into()) } else { (name.trim() == was).then(|| SAME.into()) },
            What::Setting(f) => f.why_not(),
            What::Now { .. } => None,
            What::Clock { was, now } => if now.on && !now.days.contains(&true) { Some("Choose a day".into()) } else { (was == now).then(|| SAME.into()) },
        }
    }
    /// Only what is different.
    pub fn call(&self) -> (&'static str, Value) {
        let l = &self.key;
        match &self.what {
            What::Routine { device, routine, name, .. } => ("routine_change", json!({ "device": device, "routine": routine, "name": name.trim() })),
            What::Setting(f) => ("routine_set", json!({ "device": f.device, "routine": f.routine, "object": f.object, "value": f.value() })),
            What::Now { with } => ("cloud_backup_now", json!({ "location": l, "with": chosen(with) })),
            What::Clock { was, now } => {
                let mut a = json!({ "location": l });
                if was.on != now.on { a["on"] = json!(now.on) }
                if was.days != now.days { a["days"] = json!(DAYS.iter().zip(now.days).filter(|d| d.1).map(|d| d.0.0).collect::<Vec<_>>()) }
                if was.hour != now.hour { a["hour"] = json!(now.hour) }
                if was.with != now.with { a["with"] = json!(chosen(&now.with)) }
                ("cloud_backup_clock", a)
            }
            What::Room { room, name, .. } if room.is_empty() => ("room_add", json!({ "location": l, "name": name.trim() })),
            What::Room { room, name, .. } => ("room_rename", json!({ "location": l, "room": room, "name": name.trim() })),
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        let name = |ui: &mut Ui, was: &str, t: &mut String| { if !was.is_empty() { controls::hint(ui, &format!("Now: {was}")); } ui.label("Name"); controls::named(controls::start_here(controls::field(ui, t, "", 0.0)), "Name"); };
        let picks = |ui: &mut Ui, l: &mut Vec<(String, String, bool)>, one: bool| ui.horizontal_wrapped(|ui| {
            let mut hit = None;
            for (i, p) in l.iter().enumerate() { if controls::chip(ui, &p.1, p.2).clicked() { hit = Some(i) } }
            if let Some(i) = hit { if one { for (k, p) in l.iter_mut().enumerate() { p.2 = k == i } } else { l[i].2 ^= true } }
        });
        match &mut self.what {
            What::Routine { was, name: n, .. } => name(ui, was, n),
            What::Room { was, name: n, .. } => { help(ui, "The rooms of OvrC say where a device stands. They are not the rooms of the project."); name(ui, was, n) }
            What::Setting(f) => {
                controls::hint(ui, &f.label);
                if f.kind == "list" { picks(ui, &mut f.picks, f.most == 1); return }
                let tip = match f.kind.as_str() { "time" => "6:30 PM", "date" => "2026-12-24", "datetime" => "2026-12-24 18:30", _ => "" };
                if f.secret { controls::named(controls::password(ui, &mut f.text, "", 0.0), "New value"); } else { controls::named(controls::start_here(controls::field(ui, &mut f.text, tip, 0.0)), "New value"); }
                if let (Some(a), Some(b)) = (f.from, f.to) { controls::hint(ui, &format!("{a} to {b}")); }
                if f.kind == "time" { controls::hint(ui, "the clock of the house"); }
            }
            What::Now { with } => { help(ui, "OvrC keeps the whole project of this controller, from anywhere. Choose what goes along with it."); picks(ui, with, false); controls::hint(ui, "The drivers are always in it."); }
            What::Clock { now, .. } => {
                controls::switch(ui, &mut now.on, "Back up by itself");
                if now.on {
                    controls::hint(ui, "On these days");
                    ui.horizontal_wrapped(|ui| for (i, d) in DAYS.iter().enumerate() { if controls::chip(ui, d.1, now.days[i]).clicked() { now.days[i] ^= true } });
                    let all: Vec<(i64, String)> = (0..24).map(|h| (h, kit::pickers::show_time(h as u32 * 60))).collect();
                    let all: Vec<(i64, &str)> = all.iter().map(|(h, t)| (*h, t.as_str())).collect();
                    controls::row(ui, "At", |ui| { controls::choice(ui, "At", &mut now.hour, &all, 100.0); controls::hint(ui, "the clock of the house"); });
                }
                controls::hint(ui, "What goes along");
                picks(ui, &mut now.with, false);
            }
        }
    }
}
fn help(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
fn edit(l: &str, what: What) -> Act { Act::Edit(Edit::Control(Form { key: l.into(), what })) }
fn strong(ui: &mut Ui, t: &str) { ui.label(RichText::new(t).font(body_medium()).color(colors().strong)); }

// ------------------------------------------------------------------- what is read

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Part { #[default] Controllers, Configuration, Routines, Programs, Backups, Rooms }
const PARTS: [(Part, &str); 6] = [(Part::Controllers, "Controllers"), (Part::Configuration, "Configuration"), (Part::Routines, "Routines"), (Part::Programs, "Programs and logs"), (Part::Backups, "Cloud backups"), (Part::Rooms, "Rooms")];
enum Todo { Config(String), Routines(String), Inside(String, String), Programs(String), Log(String, String), Backups(String), Rooms(String) }
/// Another page of the program that can do it.
enum Go { Tool(&'static str), Area(&'static str), Connect }

#[derive(Default)]
pub struct Control {
    pub part: Part, jobs: Jobs<Todo>, location: String, device: String,
    config: Kept<Config>, routines: Kept<Routines>, /** The routine whose settings are open. */ open: Option<String>, inside: Kept<Inside>,
    programs: Kept<Programs>, log: Option<(String, Kept<Log>)>, command: String, about: String, /** What the controller said to the last command. */ pub output: Option<String>,
    backups: Kept<Backups>, rooms: Kept<Rooms>,
}

impl Control {
    pub fn again(&mut self) { (self.config.again(), self.routines.again(), self.inside.again(), self.programs.again(), self.backups.again(), self.rooms.again()); if let Some(l) = &mut self.log { l.1.again() } }
    pub fn work(&mut self) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            let (d, l) = (self.device.clone(), self.location.clone());
            match todo {
                Todo::Config(x) => if x == d { self.config.take(r) },
                Todo::Routines(x) => if x == d { self.routines.take(r) },
                Todo::Inside(x, n) => if x == d && self.open.as_ref() == Some(&n) { self.inside.take(r) },
                Todo::Programs(x) => if x == d { self.programs.take(r) },
                Todo::Log(x, p) => if x == d && let Some(k) = self.log.as_mut().filter(|k| k.0 == p) { k.1.take(r) },
                Todo::Backups(x) => if x == l { self.backups.take(r) },
                Todo::Rooms(x) => if x == l { self.rooms.take(r) },
            }
        }
        None
    }
    fn device_is(&mut self, d: &str) { if self.device != d { *self = Control { part: self.part, location: std::mem::take(&mut self.location), device: d.into(), backups: std::mem::take(&mut self.backups), rooms: std::mem::take(&mut self.rooms), ..Default::default() } } }
    /// The row of its parts. Without a controller there are only the rooms.
    pub fn parts(&mut self, ui: &mut Ui, l: &str, some: bool) -> Part {
        if self.location != l { *self = Control { part: self.part, location: l.into(), ..Default::default() }; if !some { self.part = Part::Controllers } }
        controls::padded(ui, |ui| ui.horizontal_wrapped(|ui| for (p, t) in PARTS { if (some || matches!(p, Part::Controllers | Part::Rooms)) && controls::chip(ui, t, self.part == p).clicked() { self.part = p } }));
        if !some && self.part != Part::Rooms { self.part = Part::Controllers }
        self.part
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, l: &str, all: &[Controller], on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<Act> {
        let (mut act, mut go) = (None, None);
        let house = matches!(self.part, Part::Backups | Part::Rooms);
        if !house {
            let first = all.iter().find(|c| c.id == self.device).or_else(|| all.iter().find(|c| c.this_one)).or_else(|| all.iter().find(|c| c.role == "primary")).or(all.first());
            let mut d = first.map_or(String::new(), |c| c.id.clone());
            if all.len() > 1 {
                let names: Vec<(String, &str)> = all.iter().map(|c| (c.id.clone(), c.label())).collect();
                controls::padded(ui, |ui| controls::row(ui, "Controller", |ui| controls::choice(ui, "Controller", &mut d, &names, 220.0)));
            }
            self.device_is(&d);
        }
        self.read(cx, l);
        let here = all.iter().any(|c| c.this_one && (house || c.id == self.device));
        let part = self.part;
        scroll(ui, &format!("ovrc control {part:?} {}", self.open.is_some()), |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some((_, s)) = said.filter(|s| s.0 == l) {
                s.ui(ui);
                // What was missing for it, with the way there.
                match s.code.as_str() {
                    "not_connected" => if controls::button(ui, Icon::Controller, "Connect...").on_hover_text("The list of controllers. Choose the one of this house").clicked() { go = Some(Go::Connect) },
                    "needs_backup" => if controls::button(ui, Icon::Backup, "Make the backup...").on_hover_text("Tools > Backup and Restore. It lies on this computer then").clicked() { go = Some(Go::Tool("tools.backup")) },
                    _ => {}
                }
                ui.add_space(4.0);
            }
            act = match part { Part::Controllers => None, Part::Configuration => self.configuration(ui, l, here, on, wait, &mut go), Part::Routines => self.routines_ui(ui, l, here, on, wait, &mut go), Part::Programs => self.programs_ui(ui, l, here, on, wait, &mut go), Part::Backups => self.backups_ui(ui, l, here, on, wait, &mut go), Part::Rooms => self.rooms_ui(ui, l, here, on, wait, &mut go) };
        }));
        match go {
            Some(Go::Tool(t)) => { cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!(t) }) }
            Some(Go::Area(a)) => cx.publish(Msg::Show(a)),
            Some(Go::Connect) => cx.publish(Msg::Run("shell.connect".into())),
            None => {}
        }
        act
    }
    /// Only what is on screen is read.
    fn read(&mut self, cx: &Cx, l: &str) {
        let d = self.device.clone();
        let of = |a| super::args(json!({ "device": d }), a);
        let house = |a| super::args(json!({ "location": l }), a);
        match self.part {
            Part::Controllers => {}
            Part::Configuration => if let Some(a) = self.config.due(OLD) { self.jobs.start(Todo::Config(d.clone()), cx.run("ovrc", "control", of(a))) },
            Part::Routines => {
                if let Some(a) = self.routines.due(OLD) { self.jobs.start(Todo::Routines(d.clone()), cx.run("ovrc", "routines", of(a))) }
                if let Some(n) = self.open.clone() && self.inside.due(OLD).is_some() { self.jobs.start(Todo::Inside(d.clone(), n.clone()), cx.run("ovrc", "routine", json!({ "device": d, "routine": n }))) }
            }
            Part::Programs => {
                if let Some(a) = self.programs.due(OLD) { self.jobs.start(Todo::Programs(d.clone()), cx.run("ovrc", "programs", of(a))) }
                // The commands stand in the same answer as the configuration.
                if let Some(a) = self.config.due(OLD) { self.jobs.start(Todo::Config(d.clone()), cx.run("ovrc", "control", of(a))) }
                if let Some((p, k)) = &mut self.log && k.due(Duration::MAX).is_some() { self.jobs.start(Todo::Log(d.clone(), p.clone()), cx.run("ovrc", "program_log", json!({ "device": d, "program": p }))) }
            }
            Part::Backups => if let Some(a) = self.backups.due(OLD) { self.jobs.start(Todo::Backups(l.into()), cx.run("ovrc", "cloud_backups", house(a))) },
            Part::Rooms => if let Some(a) = self.rooms.due(OLD) { self.jobs.start(Todo::Rooms(l.into()), cx.run("ovrc", "room_setup", house(a))) },
        }
    }

    // --------------------------------------------------------------- one controller

    fn configuration(&mut self, ui: &mut Ui, l: &str, here: bool, on: bool, wait: &str, go: &mut Option<Go>) -> Option<Act> {
        let (mut act, id) = (None, self.device.clone());
        let Some(k) = &self.config.now else { if waiting(ui, &self.config, "Asking about the controller...") { self.config.again() } return None };
        if let Some(e) = &self.config.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let (on, wait) = if on && !k.why_not.is_empty() { (false, k.why_not.as_str()) } else { (on, wait) };
        let button = |ui: &mut Ui, icon, t: &str, tip: &str| controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait).on_hover_text(tip).clicked();
        controls::card(ui, "What OvrC knows about it", |ui| {
            help(ui, &k.says);
            let mut fact = |t: &str, v: String| if !v.is_empty() { controls::row(ui, t, |ui| controls::value(ui, &v)); };
            fact("Version", k.version.clone());
            fact("Director", [&k.director.state, &k.director.version].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", "));
            fact("Its place in the house", match k.director.role.to_lowercase().as_str() { "primary" => "The main controller".into(), "secondary" => "A second controller".into(), _ => k.director.role.clone() });
            fact("Zigbee devices", k.zigbee.map_or(String::new(), |n| n.to_string()));
            fact("Z-Wave devices", k.zwave.map_or(String::new(), |n| n.to_string()));
            if here { ui.horizontal_wrapped(|ui| {
                if controls::button(ui, Icon::Controller, "Open System Manager").on_hover_text("Tools > System Manager: the same controller, asked directly").clicked() { *go = Some(Go::Tool("tools.system")) }
                if k.zigbee.is_some_and(|n| n > 0) && controls::button(ui, Icon::Zigbee, "Zigbee devices of this project").clicked() { *go = Some(Go::Tool("tools.zigbee")) }
            }); }
        });
        ui.add_space(6.0);
        controls::card(ui, "HDMI control", |ui| {
            help(ui, "With HDMI control (CEC) the controller and the television on its HDMI output can switch each other on and off over the cable. Switch it off when a television comes on by itself.");
            match (k.cec.supported, k.cec.on) {
                (Some(false), _) => { controls::hint(ui, "This controller cannot do that."); }
                (_, None) => { controls::hint(ui, "OvrC does not say whether it is on."); }
                (_, Some(was)) => { let mut now = was; ui.add_enabled_ui(on, |ui| controls::switch(ui, &mut now, "HDMI control")); if now != was { act = Some(ask(l, "cec_set", json!({ "device": id, "on": now }))) } }
            }
        });
        ui.add_space(6.0);
        controls::card(ui, "When OvrC shows something old", |ui| {
            if k.waits_for_sync == Some(true) { states::note(ui, Icon::Info, "The project was changed since OvrC read it last.") }
            help(ui, "Report in: the controller tells OvrC now how it is. Read the project again: OvrC fetches rooms and devices anew. Neither changes anything in the house.");
            ui.horizontal_wrapped(|ui| {
                if button(ui, Icon::Upload, "Report in now...", "The controller tells OvrC now how it is") { act = Some(ask(l, "controller_check_in", json!({ "device": id }))) }
                if button(ui, Icon::Sync, "Read the project again...", "OvrC fetches the rooms and devices of the project anew") { act = Some(ask(l, "controller_sync", json!({ "device": id }))) }
            });
        });
        ui.add_space(6.0);
        controls::card(ui, "Drivers", |ui| {
            help(ui, "A driver goes into the project, and that needs the connection to this controller. OvrC's own way to put one on from anywhere is not in the program yet.");
            if here { if controls::button(ui, Icon::Driver, "Open Drivers").on_hover_text("Find a driver and add it to the project").clicked() { *go = Some(Go::Area("drivers")) } }
            else if controls::button(ui, Icon::Controller, "Connect...").on_hover_text("The list of controllers. Choose the one of this house").clicked() { *go = Some(Go::Connect) }
        });
        ui.add_space(6.0);
        controls::card(ui, "All logs", |ui| {
            help(ui, "For Control4 support, when they look into a fault. OvrC collects every log of the controller and mails you a link.");
            ui.horizontal_wrapped(|ui| {
                if button(ui, Icon::Email, "Collect the logs...", "It mails you a link when they are ready") { act = Some(ask(l, "controller_logs", json!({ "device": id }))) }
                if controls::button(ui, Icon::Log, "Look at one log here").clicked() { self.part = Part::Programs }
            });
        });
        act
    }

    fn routines_ui(&mut self, ui: &mut Ui, l: &str, here: bool, on: bool, wait: &str, go: &mut Option<Go>) -> Option<Act> {
        if self.open.is_some() { return self.routine_ui(ui, l, on, wait) }
        let (mut act, mut open, id) = (None, None, self.device.clone());
        let Some(k) = &self.routines.now else { if waiting(ui, &self.routines, "Reading the routines...") { self.routines.again() } return None };
        if let Some(e) = &self.routines.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        help(ui, "A routine is a small program somebody only has to fill in, like \"everything off at 10:30 PM\". It runs on the controller, also without the internet.");
        if !k.known {
            states::note(ui, Icon::Info, &k.says);
            if here { if controls::button(ui, Icon::Agent, "Open Agents").on_hover_text("Add the agent Routines there, then come back").clicked() { *go = Some(Go::Area("agents")) } }
            else if controls::button(ui, Icon::Controller, "Connect...").on_hover_text("The list of controllers. Choose the one of this house, then add the agent Routines in Agents").clicked() { *go = Some(Go::Connect) }
            return None;
        }
        controls::card(ui, "On this controller", |ui| {
            help(ui, &k.says);
            for r in &k.routines {
                ui.horizontal_wrapped(|ui| {
                    if let Some(was) = r.on {
                        let mut now = was;
                        ui.add_enabled_ui(on && (was || r.complete != Some(false)), |ui| controls::switch_named(ui, &mut now, "", &format!("{} is on", r.name)));
                        if now != was { act = Some(ask(l, "routine_change", json!({ "device": id, "routine": r.routine, "on": now }))) }
                    }
                    strong(ui, &r.name);
                    if r.complete == Some(false) { controls::badge(ui, "Not filled in yet", colors().warn).on_hover_text("Open its settings and fill in what is missing. Then it can be switched on"); }
                });
                let facts: Vec<&str> = [r.category.as_str(), r.starts.as_str(), r.devices.as_str(), if r.of == r.name { "" } else { r.of.as_str() }].into_iter().filter(|t| !t.is_empty()).collect();
                if !facts.is_empty() { controls::hint(ui, &facts.join(", ")); }
                ui.horizontal_wrapped(|ui| {
                    if controls::named(controls::button(ui, Icon::Settings, "Settings"), &format!("Settings of {}", r.name)).clicked() { open = Some(r.routine.clone()) }
                    if controls::named(controls::button_with(ui, Icon::Edit, "Rename...", controls::Tone::Normal, on, wait), &format!("Rename {}...", r.name)).clicked() { act = Some(edit(l, What::Routine { device: id.clone(), routine: r.routine.clone(), was: r.name.clone(), name: r.name.clone() })) }
                    if controls::named(controls::button_with(ui, Icon::Delete, "Delete...", controls::Tone::Normal, on, wait), &format!("Delete {}...", r.name)).clicked() { act = Some(ask(l, "routine_delete", json!({ "device": id, "routine": r.routine }))) }
                });
            }
        });
        ui.add_space(6.0);
        controls::card(ui, "Ready ones to add", |ui| {
            if k.gallery.is_empty() { controls::hint(ui, "OvrC offers none for this controller."); }
            for g in &k.gallery {
                ui.horizontal_wrapped(|ui| {
                    strong(ui, &g.name);
                    if !g.category.is_empty() { controls::hint(ui, &g.category); }
                    if controls::named(controls::button_with(ui, Icon::Add, "Add...", controls::Tone::Normal, on, wait), &format!("Add {}...", g.name)).on_hover_text("It comes switched off. Fill in its settings, then switch it on").clicked() { act = Some(ask(l, "routine_add", json!({ "device": id, "file": g.file }))) }
                });
                if !g.says.is_empty() { controls::hint(ui, &g.says); }
            }
        });
        if !k.history.is_empty() {
            ui.add_space(6.0);
            controls::card(ui, "What ran lately", |ui| for h in k.history.iter().take(40) { ui.horizontal_wrapped(|ui| { if h.at > 0 { controls::hint(ui, &ago(h.at)); } ui.add(egui::Label::new(if h.says.is_empty() { &h.what } else { &h.says }).wrap()); }); });
        }
        if open.is_some() { (self.open, self.inside) = (open, Kept::default()) }
        act
    }
    fn routine_ui(&mut self, ui: &mut Ui, l: &str, on: bool, wait: &str) -> Option<Act> {
        let (id, n) = (self.device.clone(), self.open.clone()?);
        if controls::button(ui, Icon::Left, "All routines").clicked() { self.open = None; return None }
        let mut act = None;
        let Some(k) = &self.inside.now else { if waiting(ui, &self.inside, "Reading its settings...") { self.inside.again() } return None };
        if let Some(e) = &self.inside.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        controls::heading(ui, &k.name);
        if k.on == Some(false) { controls::badge(ui, "Off", colors().grey); }
        if !k.about.is_empty() { help(ui, &k.about) }
        controls::hint(ui, &k.says);
        let mut section = None;
        for s in &k.settings {
            if section != Some(&s.section) { section = Some(&s.section); if !s.section.is_empty() { controls::heading(ui, &s.section) } }
            let set = |v: Option<Value>| { let mut a = json!({ "device": id, "routine": n, "object": s.object }); if let Some(v) = v { a["value"] = v } ask(l, "routine_set", a) };
            match s.kind.as_str() {
                "button" => if controls::button_with(ui, Icon::Play, &format!("{}...", s.label), controls::Tone::Normal, on && s.can_change, wait).clicked() { act = Some(set(None)) },
                "checkbox" | "switch" => { let was = s.on(); let mut now = was; ui.add_enabled_ui(on && s.can_change, |ui| controls::switch(ui, &mut now, &s.label)); if now != was { act = Some(set(Some(json!(now)))) } }
                // Words between the settings.
                "text" | "url" | "icon" => { let t = [s.label.as_str(), &s.parts().join(" ")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": "); if s.kind != "icon" && !t.is_empty() { controls::hint(ui, &t); } }
                _ => { ui.horizontal_wrapped(|ui| {
                    controls::hint(ui, &format!("{}:", s.label));
                    ui.add(egui::Label::new(s.words()).wrap());
                    if s.missing { controls::badge(ui, "Missing", colors().warn); }
                    if s.can_change && controls::named(controls::button_with(ui, Icon::Edit, "Change...", controls::Tone::Normal, on, wait), &format!("Change {}...", s.label)).clicked() { act = Some(edit(l, What::Setting(Box::new(Fill::new(&id, &n, s))))) }
                }); }
            }
        }
        act
    }

    fn programs_ui(&mut self, ui: &mut Ui, l: &str, here: bool, on: bool, wait: &str, go: &mut Option<Go>) -> Option<Act> {
        let (mut act, id, mut read, mut shut) = (None, self.device.clone(), None, false);
        controls::card(ui, "Programs", |ui| {
            help(ui, "What runs on the controller. A program that hangs can be stopped here and started again. How much it writes down matters only while somebody looks for a fault: set it back to default after that.");
            let Some(k) = &self.programs.now else { if waiting(ui, &self.programs, "Reading the programs...") { self.programs.again() } return };
            if let Some(e) = &self.programs.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            controls::hint(ui, &k.says);
            let levels: Vec<(String, &str)> = k.levels.iter().map(|x| (x.clone(), x.as_str())).collect();
            for p in &k.programs {
                ui.horizontal_wrapped(|ui| {
                    strong(ui, &p.program);
                    match p.on { Some(true) => { controls::badge(ui, "Runs", colors().ok); } Some(false) => { controls::badge(ui, "Stopped", colors().warn); } None => { controls::badge(ui, "Not known", colors().grey); } }
                    if p.has_log && controls::named(controls::button(ui, Icon::Log, "Read its log"), &format!("Read the log of {}", p.program)).clicked() { read = Some(p.program.clone()) }
                    let (t, icon) = if p.on == Some(false) { ("Start...", Icon::Play) } else { ("Stop...", Icon::Stop) };
                    if controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait), &format!("{} {}...", t.trim_end_matches("..."), p.program)).clicked() {
                        act = Some(if p.director && p.on != Some(false) { ask(l, "director_stop", json!({ "device": id, "program": p.program })) } else { ask(l, "program_set", json!({ "device": id, "program": p.program, "on": p.on == Some(false) })) });
                    }
                    if !p.level.is_empty() {
                        controls::hint(ui, "writes down");
                        let mut now = p.level.clone();
                        let mut all = levels.clone();
                        if !all.iter().any(|x| x.0 == p.level) { all.push((p.level.clone(), p.level.as_str())) }
                        ui.add_enabled_ui(on, |ui| controls::choice(ui, &format!("How much {} writes down", p.program), &mut now, &all, 100.0));
                        if now != p.level { act = Some(ask(l, "program_log_level", json!({ "device": id, "program": p.program, "level": now }))) }
                    }
                });
                if let Some((_, k)) = self.log.as_mut().filter(|x| x.0 == p.program) {
                    ui.horizontal_wrapped(|ui| { if controls::button(ui, Icon::Close, "Close the log").clicked() { shut = true } if controls::button(ui, Icon::Refresh, "Read it again").clicked() { k.again() } });
                    match &k.now { None => if waiting(ui, k, "Reading the log...") { k.again() }, Some(x) => { controls::code(ui, if x.log.is_empty() { "It wrote nothing down." } else { &x.log }); } }
                }
            }
            if here && controls::button(ui, Icon::Controller, "Open System Manager").on_hover_text("Tools > System Manager: the same controller, asked directly").clicked() { *go = Some(Go::Tool("tools.system")) }
        });
        ui.add_space(6.0);
        controls::card(ui, "Ask the controller something", |ui| {
            help(ui, "A few commands that only look and change nothing, for a controller you are not near. What it says stands below.");
            let Some(k) = &self.config.now else { if waiting(ui, &self.config, "Reading what can be asked...") { self.config.again() } return };
            let all: Vec<(String, &str)> = k.commands.iter().map(|c| (c.command.clone(), c.says.as_str())).collect();
            if self.command.is_empty() { self.command = k.commands.first().map_or(String::new(), |c| c.command.clone()) }
            if controls::choice(ui, "What to ask", &mut self.command, &all, scaled(340.0)) { self.about.clear() }
            let c = k.commands.iter().find(|c| c.command == self.command).cloned().unwrap_or_default();
            let (label, tip) = match c.needs.as_str() { "address" => ("Address or name", "example.com"), "folder" => ("Folder", "/mnt"), "log" => ("Log file", "/var/log/messages"), "program" => ("Program", "director"), _ => ("", "") };
            if !label.is_empty() { controls::row(ui, label, |ui| controls::named(controls::field(ui, &mut self.about, tip, 240.0), label)); }
            let empty = !label.is_empty() && self.about.trim().is_empty();
            if controls::button_with(ui, Icon::Play, "Ask it...", controls::Tone::Normal, on && !empty, if on { "Fill in what it is about first" } else { wait }).clicked() {
                let mut a = json!({ "device": id, "command": c.command });
                if !label.is_empty() { a["about"] = json!(self.about.trim()) }
                act = Some(ask(l, "controller_command", a));
            }
            if let Some(t) = &self.output { controls::code(ui, if t.is_empty() { "It said nothing." } else { t }); }
        });
        if let Some(p) = read { self.log = Some((p, Kept::default())) } else if shut { self.log = None }
        act
    }

    // --------------------------------------------------------------- the house

    fn backups_ui(&mut self, ui: &mut Ui, l: &str, here: bool, on: bool, wait: &str, go: &mut Option<Go>) -> Option<Act> {
        let mut act = None;
        let Some(k) = &self.backups.now else { if waiting(ui, &self.backups, "Reading the cloud backups...") { self.backups.again() } return None };
        if let Some(e) = &self.backups.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let with = |on: &[String]| k.with.iter().map(|w| (w.with.clone(), w.says.clone(), on.contains(&w.with))).collect::<Vec<_>>();
        help(ui, "OvrC keeps copies of the project on the internet. They are there when the controller breaks and nobody has a file.");
        controls::card(ui, "Copies in the cloud", |ui| {
            help(ui, &k.says);
            if k.last.at > 0 { ui.horizontal_wrapped(|ui| { ui.label(format!("The last one was made {}.", ago(k.last.at))); if k.last.good == Some(false) { controls::badge(ui, "It failed", colors().warn); } }); }
            if k.room == Some(false) { states::note(ui, Icon::Warning, "OvrC has no room for another backup of this house.") }
            for b in &k.backups {
                let when = if b.at > 0 { ago(b.at) } else { b.made.clone() };
                ui.horizontal_wrapped(|ui| {
                    strong(ui, &when);
                    if !b.kind.is_empty() { controls::hint(ui, &b.kind); }
                    if controls::named(controls::button_with(ui, Icon::Restore, "Bring it back...", controls::Tone::Normal, on, wait), &format!("Bring back the one of {when}...")).on_hover_text("It takes the place of the project that runs there now. You have to be connected to that controller, with a backup of today on this computer").clicked() { act = Some(ask(l, "cloud_backup_restore", json!({ "location": l, "backup": b.backup }))) }
                });
            }
            let free = on && k.can_now;
            if controls::button_with(ui, Icon::Backup, "Back up now...", controls::Tone::Normal, free, if on { &k.why_not } else { wait }).clicked() { act = Some(edit(l, What::Now { with: with(k.clock.as_ref().map_or(&[], |c| &c.with)) })) }
            if !k.can_now && !k.why_not.is_empty() { controls::hint(ui, &k.why_not); }
            if !k.backups.is_empty() { theirs(ui, "Deleting one works only on OvrC's own page.", "Delete one in OvrC") }
        });
        ui.add_space(6.0);
        controls::card(ui, "By itself", |ui| match &k.clock {
            None => { controls::hint(ui, "OvrC says nothing about a clock for the backups of this house."); }
            Some(c) => {
                help(ui, &if c.on { format!("{}.", c.says) } else { format!("Switched off. It would be: {}.", c.says) });
                if controls::button_with(ui, Icon::Clock, "Change when...", controls::Tone::Normal, on, wait).clicked() {
                    let was = When { on: c.on, days: DAYS.map(|d| c.days.iter().any(|x| x == d.0)), hour: c.hour, with: with(&c.with) };
                    act = Some(edit(l, What::Clock { now: was.clone(), was }));
                }
            }
        });
        ui.add_space(6.0);
        controls::card(ui, "A copy on this computer", |ui| {
            help(ui, "The program makes its own backups too. They have the whole project in one file, and they work without the internet.");
            if here { if controls::button(ui, Icon::Backup, "Open Backup and Restore").on_hover_text("Tools > Backup and Restore").clicked() { *go = Some(Go::Tool("tools.backup")) } }
            else if controls::button(ui, Icon::Controller, "Connect...").on_hover_text("The list of controllers. Choose the one of this house").clicked() { *go = Some(Go::Connect) }
        });
        act
    }

    fn rooms_ui(&mut self, ui: &mut Ui, l: &str, here: bool, on: bool, wait: &str, go: &mut Option<Go>) -> Option<Act> {
        let mut act = None;
        let Some(k) = &self.rooms.now else { if waiting(ui, &self.rooms, "Reading the rooms...") { self.rooms.again() } return None };
        if let Some(e) = &self.rooms.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        help(ui, "The rooms OvrC has of this house, beside those of the project. In OvrC they only say where a device stands: changing them here changes nothing in the project.");
        controls::hint(ui, &k.says);
        if k.project.is_none() && !here && controls::button(ui, Icon::Controller, "Connect...").on_hover_text("With the project open, its rooms stand beside these, and what is missing is taken over with one click").clicked() { *go = Some(Go::Connect) }
        let button = |ui: &mut Ui, icon, t: &str, name: &str, tip: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait), name).on_hover_text(tip).clicked();
        if let Some(m) = k.missing.as_ref().filter(|m| !m.is_empty()) {
            controls::card(ui, "Only in the project", |ui| {
                for n in m { ui.horizontal_wrapped(|ui| { strong(ui, n); if button(ui, Icon::Add, "Take over...", &format!("Take over {n}..."), "Makes this room in OvrC") { act = Some(ask(l, "rooms_take", json!({ "location": l, "rooms": [n] }))) } }); }
                if m.len() > 1 && button(ui, Icon::Add, &format!("Take over all {}...", m.len()), &format!("Take over all {}...", m.len()), "Makes all of them in OvrC") { act = Some(ask(l, "rooms_take", json!({ "location": l }))) }
            });
            ui.add_space(6.0);
        }
        controls::card(ui, "In OvrC", |ui| {
            for r in &k.rooms {
                ui.horizontal_wrapped(|ui| {
                    strong(ui, &r.name);
                    if let Some(p) = r.in_project { controls::badge(ui, if p { "Also in the project" } else { "Not in the project" }, if p { colors().ok } else { colors().info }); }
                    if r.tied { controls::badge(ui, "Follows the project", colors().info).on_hover_text("OvrC took it from the project and keeps it the same"); }
                    if r.can_change && button(ui, Icon::Edit, "Rename...", &format!("Rename {}...", r.name), "Its name in OvrC") { act = Some(edit(l, What::Room { room: r.room.clone(), was: r.name.clone(), name: r.name.clone() })) }
                    if r.can_change && button(ui, Icon::Delete, "Delete...", &format!("Delete {}...", r.name), "Only in OvrC. The project stays as it is") { act = Some(ask(l, "room_delete", json!({ "location": l, "room": r.room }))) }
                });
                controls::hint(ui, &if r.devices.is_empty() { "Nothing in it".to_string() } else { r.devices.join(", ") });
                if !r.can_change && !r.why_not.is_empty() { controls::hint(ui, &r.why_not); }
            }
            ui.horizontal_wrapped(|ui| {
                if button(ui, Icon::Add, "Add a room...", "Add a room...", "A room in OvrC only") { act = Some(edit(l, What::Room { room: String::new(), was: String::new(), name: String::new() })) }
                if here && controls::button(ui, Icon::Project, "Rooms of the project").on_hover_text("System Design").clicked() { *go = Some(Go::Area("system")) }
            });
        });
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setting(v: Value) -> Setting { super::super::shapes::read(v).unwrap() }
    #[test]
    fn a_setting_goes_out_in_its_own_shape() {
        let list = setting(json!({ "object": "12", "kind": "list", "label": "Lights", "value": "101,102", "least": 1, "most": 2, "can_change": true, "choices": [{ "value": "101", "label": "Hall" }, { "value": "102", "label": "Kitchen" }, { "value": "103", "label": "Porch" }] }));
        assert_eq!(list.words(), "Hall, Kitchen");
        let mut f = Fill::new("d", "4", &list);
        assert_eq!(f.why_not().unwrap(), SAME);
        f.picks[2].2 = true;
        assert_eq!(f.why_not().unwrap(), "Choose 1 to 2");
        (f.picks[0].2, f.picks[1].2) = (false, false);
        assert_eq!((f.why_not(), f.value()), (None, json!(["103"])));
        let time = setting(json!({ "object": "11", "kind": "time", "value": "2230" }));
        let mut f = Fill::new("d", "4", &time);
        assert_eq!((time.words(), f.why_not()), ("10:30 PM".into(), Some(SAME.into())));
        for (t, bad) in [("2460", true), ("22:30", true), ("6:15 am", false)] { f.text = t.into(); assert_eq!(f.why_not().is_some(), bad, "{t}") }
        assert_eq!(f.value(), "0615");
        let mut f = Fill::new("d", "4", &setting(json!({ "object": "12", "kind": "date", "value": "20261224" })));
        f.text = "2026-12-31".into();
        assert_eq!((f.why_not(), f.value()), (None, json!("20261231")));
        let level = setting(json!({ "object": "13", "kind": "slider", "value": 60, "from": 0, "to": 100 }));
        let mut f = Fill::new("d", "4", &level);
        f.text = "101".into();
        assert!(f.why_not().unwrap().contains("0 to 100"));
        f.text = "70".into();
        assert_eq!(f.value(), json!(70));
        // The old password is nowhere to be seen, and nothing is sent for it by itself.
        let secret = setting(json!({ "object": "15", "kind": "textfield", "value": null, "secret": true }));
        assert!(secret.words().contains("not shown") && Fill::new("d", "4", &secret).why_not().is_some());
    }
    #[test]
    fn the_clock_sends_only_what_is_different() {
        let was = When { on: true, days: [true, false, false, false, false, false, false], hour: 2, with: vec![("media".into(), "Media".into(), true)] };
        let form = |now: When| Form { key: "l".into(), what: What::Clock { was: was.clone(), now } };
        assert_eq!(form(was.clone()).why_not().unwrap(), SAME);
        assert_eq!(form(When { hour: 4, ..was.clone() }).call().1, json!({ "location": "l", "hour": 4 }));
        assert_eq!(form(When { days: [false; 7], ..was.clone() }).why_not().unwrap(), "Choose a day");
    }
}
