//! The part Cameras of a location: its cameras, recorders and bridges, each with a still picture on a click, its settings page by page, turning,
//! disks and RAID, and who may see them. The pages are drawn from what the engine says about each field (`camera_page`), so this file knows no
//! camera. A picture and a sign-in are shown to the person who asked, and are gone when he goes on. What is drawn on a picture is `draw.rs`.
use super::draw;
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::power::waiting;
use super::shapes::{Kept, trouble};
use crate::list::ago;
use area::{AreaError, Cx, Jobs, Msg, Value, json};
use egui::{ColorImage, RichText, TextureHandle, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const OLD: Duration = Duration::from_secs(5 * 60);
const SAME: &str = "Nothing is different yet";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct List { pub devices: Vec<Cam>, /** They belong to the owner alone now. */ pub given: Option<bool>, pub given_at: String, pub access: String, pub how_long: Vec<How>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Cam { pub device: String, pub name: String, pub is: String, pub model: String, pub room: String, pub address: String, pub state: String, pub state_says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct How { pub how_long: String, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct One { pub name: String, pub is: String, pub model: String, pub pages: Vec<Tab>, pub can_change: bool, pub why_not: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Tab { pub page: String, pub title: String, pub says: String, pub person: bool, pub back: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Page { pub title: String, pub about: String, pub person: bool, pub back: bool, pub known: bool, pub says: String, pub fields: Vec<Field> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Field { pub key: String, pub label: String, pub kind: String, pub value: Value, pub words: String, pub from: Option<i64>, pub to: Option<i64>, pub choices: Vec<Choice> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Choice { pub value: Value, pub label: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Shot { pub data: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Turn { pub turns: bool, pub moves: Vec<Move>, pub spots: Vec<Spot>, pub paths: Vec<Path>, pub row: Vec<Stop>, pub tours: Vec<Spot>, pub tasks: Vec<Task>, pub tasks_on: Option<bool>, pub follow_home: Option<bool>, pub seconds: Vec<i64>, pub task_kinds: Vec<String>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Move { pub to: String, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Spot { pub number: i64, pub name: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Path { pub number: i64, pub name: String, pub stops: Vec<Hold> }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Hold { pub spot: i64, pub seconds: i64 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Stop { pub place: i64, pub path: i64, pub name: String }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Task { pub from: String, pub to: String, #[serde(rename = "do")] pub what: String, pub number: i64 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Recorder { pub is: String, pub channels: Option<Vec<Channel>>, pub can_name: bool, pub connected: Option<bool>, pub disks: Vec<Disk>, pub ports: Vec<Port>, pub ports_says: String, pub raid: Option<Raid>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Channel { pub channel: i64, pub name: String, pub about: String, pub online: Option<bool> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Disk { pub disk: String, pub name: String, pub status: String, /** In GB. */ pub free: Option<f64>, pub size: Option<f64>, pub from: String, pub to: String, pub model: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Port { pub name: String, pub port: i64 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Raid { pub on: bool, pub sets: Vec<Set>, pub disks: Vec<Slot> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Set { pub raid: String, pub name: String, pub kind: String, pub size: Option<f64>, pub status: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Slot { pub place: i64, pub size: Option<f64>, pub status: String, pub model: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Areas { pub known: bool, pub areas: Vec<Place>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Place { pub area: i64, pub name: String, pub points: Vec<Corner> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct OneArea { pub area: Watched }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Watched { pub area: i64, pub name: String, pub points: Vec<Corner>, pub people: Option<bool>, pub cars: Option<bool>, pub animals: Option<bool>, pub package_came: Option<bool>, pub package_went: Option<bool> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Corner { pub x: f32, pub y: f32 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SignIns { pub sign_ins: Vec<SignIn>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SignIn { pub which: String, pub says: String, pub user: String, pub password: String }

// ------------------------------------------------------------------- what is filled in

#[derive(Clone, PartialEq)]
pub struct Form { /** The camera: what became of it stands there. */ pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    /// `save`: also where it looks now is kept under this number.
    Spot { save: bool, number: i64, was: String, name: String },
    Path { new: bool, number: i64, was: (String, Vec<Hold>), name: String, stops: Vec<Hold>, spots: Vec<(i64, String)>, seconds: Vec<i64> },
    Row { place: i64, was: i64, path: i64, paths: Vec<(i64, String)> },
    Tasks { was: Vec<Task>, now: Vec<Task>, kinds: Vec<String> },
    Channel { channel: i64, was: String, name: String },
    Raid { name: String, kind: String, disks: Vec<(i64, String, bool)> },
}
/// The kind of a RAID, what it means, and how many disks it wants.
const RAIDS: [(&str, &str, usize); 5] = [("1", "1: everything twice", 2), ("5", "5: one disk may die", 3), ("6", "6: two disks may die", 4), ("10", "10: twice and fast", 4), ("0", "0: no safety, one dead disk loses all", 2)];
fn task_word(k: &str) -> &str { match k { "Preset" => "Look at a place", "Trace" => "Go along a path", "Patrol" => "Do a tour", "Random Scanning" => "Look around without order", "Boundary Scanning" => "Look from side to side", k => k } }
fn numbered(k: &str) -> bool { matches!(k, "Preset" | "Trace" | "Patrol") }
fn moment(t: &str) -> bool { chrono::NaiveDateTime::parse_from_str(t.trim(), "%Y-%m-%d %H:%M").is_ok() }
fn name_of(t: &str, most: usize) -> Option<String> { if t.trim().is_empty() { Some("It needs a name".into()) } else { (t.trim().chars().count() > most).then(|| format!("A name has at most {most} characters here")) } }

impl Form {
    pub fn title(&self) -> &'static str { match &self.what { What::Spot { save: true, .. } => "Keep where it looks now", What::Spot { .. } => "Rename the place", What::Path { new: true, .. } => "A new path", What::Path { .. } => "Change the path", What::Row { .. } => "Paths one after the other", What::Tasks { .. } => "What it does by the clock", What::Channel { .. } => "Rename the camera", What::Raid { .. } => "Make a RAID" } }
    pub fn why_not(&self) -> Option<String> {
        let same = |s: bool| s.then(|| SAME.to_string());
        match &self.what {
            What::Spot { save, was, name, .. } => name_of(name, 12).or_else(|| same(!save && was == name.trim())),
            What::Path { was, name, stops, .. } => name_of(name, 10).or_else(|| stops.is_empty().then(|| "Add a stop".into())).or_else(|| (stops.len() > 8).then(|| "A path has at most 8 stops".into())).or_else(|| same(was.0 == name.trim() && was.1 == *stops)),
            What::Row { was, path, .. } => same(was == path),
            What::Tasks { was, now, .. } => if now.is_empty() { Some("Add a time. To have none, use Delete".into()) } else { now.iter().any(|t| draw::typed(&t.from).zip(draw::typed(&t.to)).is_none_or(|(a, b)| a >= b)).then(|| "A time looks like 8:30 AM, and it ends after it begins".into()).or_else(|| same(was == now)) },
            What::Channel { was, name, .. } => name_of(name, 32).or_else(|| same(was == name.trim())),
            What::Raid { name, kind, disks } => { let (n, least) = (disks.iter().filter(|d| d.2).count(), RAIDS.iter().find(|r| r.0 == kind).map_or(2, |r| r.2)); name_of(name, 32).or_else(|| (n < least).then(|| format!("This kind needs at least {least} disks"))) }
        }
    }
    pub fn call(&self) -> (&'static str, Value) {
        let d = &self.key;
        match &self.what {
            What::Spot { save, number, name, .. } => ("camera_do", json!({ "device": d, "what": if *save { "spot_save" } else { "spot_name" }, "number": number, "name": name.trim() })),
            What::Path { number, name, stops, .. } => ("camera_do", json!({ "device": d, "what": "path_set", "number": number, "name": name.trim(), "stops": stops.iter().map(|s| json!({ "spot": s.spot, "seconds": s.seconds })).collect::<Vec<_>>() })),
            What::Row { place, path, .. } => ("camera_do", json!({ "device": d, "what": "row_put", "place": place, "path": path })),
            What::Tasks { now, .. } => ("camera_do", json!({ "device": d, "what": "tasks_set", "tasks": now.iter().map(|t| { let mut a = json!({ "from": draw::typed(&t.from), "to": draw::typed(&t.to), "do": t.what }); if numbered(&t.what) { a["number"] = json!(t.number) } a }).collect::<Vec<_>>() })),
            What::Channel { channel, name, .. } => ("camera_name", json!({ "device": d, "channel": channel, "name": name.trim() })),
            What::Raid { name, kind, disks } => ("recorder_raid_new", json!({ "device": d, "name": name.trim(), "kind": kind, "disks": disks.iter().filter(|x| x.2).map(|x| x.0).collect::<Vec<_>>() })),
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        let name = |ui: &mut Ui, t: &mut String| { ui.label("Name"); controls::named(controls::start_here(controls::field(ui, t, "", 0.0)), "Name"); };
        match &mut self.what {
            What::Spot { save, number, name: n, .. } => { help(ui, if *save { "Turn the camera to where it should look first. Then it can go back there with one click." } else { "Where it looks stays as it is." }); controls::hint(ui, &format!("Place {number}")); name(ui, n) }
            What::Path { name: n, stops, spots, seconds, .. } => {
                help(ui, "The camera goes from place to place and stays at each for a while.");
                name(ui, n);
                let (all, long): (Vec<(i64, &str)>, Vec<(i64, String)>) = (spots.iter().map(|s| (s.0, s.1.as_str())).collect(), seconds.iter().map(|s| (*s, format!("{s} seconds"))).collect());
                let long: Vec<(i64, &str)> = long.iter().map(|s| (s.0, s.1.as_str())).collect();
                let mut gone = None;
                for (i, s) in stops.iter_mut().enumerate() { ui.horizontal_wrapped(|ui| { controls::choice(ui, &format!("Stop {}", i + 1), &mut s.spot, &all, 150.0); controls::choice(ui, &format!("Stays at stop {}", i + 1), &mut s.seconds, &long, 120.0); if controls::icon_button(ui, Icon::Delete, &format!("Take away stop {}", i + 1)).clicked() { gone = Some(i) } }); }
                if let Some(i) = gone { stops.remove(i); }
                if controls::button_with(ui, Icon::Add, "Add a stop", controls::Tone::Normal, stops.len() < 8 && !spots.is_empty(), if spots.is_empty() { "Keep a place first" } else { "A path has at most 8 stops" }).clicked() { stops.push(Hold { spot: spots[0].0, seconds: seconds.first().copied().unwrap_or(15) }) }
            }
            What::Row { place, path, paths, .. } => {
                help(ui, "The camera does several paths, one after the other.");
                controls::hint(ui, &format!("Place {place} in the row"));
                let all: Vec<(i64, &str)> = [(0, "Nothing")].into_iter().chain(paths.iter().map(|p| (p.0, p.1.as_str()))).collect();
                controls::row(ui, "Path", |ui| controls::choice(ui, "Path", path, &all, 200.0));
            }
            What::Tasks { now, kinds, .. } => {
                help(ui, "What it does from when to when. In between it stays where it was turned to.");
                let all: Vec<(String, &str)> = kinds.iter().map(|k| (k.clone(), task_word(k))).collect();
                let mut gone = None;
                for (i, t) in now.iter_mut().enumerate() {
                    let n = i + 1;
                    ui.horizontal_wrapped(|ui| {
                        controls::named(controls::field(ui, &mut t.from, "8:00 PM", 82.0), &format!("From {n}"));
                        controls::named(controls::field(ui, &mut t.to, "9:00 PM", 82.0), &format!("To {n}"));
                        controls::choice(ui, &format!("What it does {n}"), &mut t.what, &all, 170.0);
                        if numbered(&t.what) { let nums: Vec<(i64, String)> = (0..=255).map(|n| (n, format!("number {n}"))).collect(); let nums: Vec<(i64, &str)> = nums.iter().map(|p| (p.0, p.1.as_str())).collect(); controls::choice(ui, &format!("Which one {n}"), &mut t.number, &nums, 100.0); }
                        if controls::icon_button(ui, Icon::Delete, &format!("Take away line {n}")).clicked() { gone = Some(i) }
                    });
                }
                if let Some(i) = gone { now.remove(i); }
                if controls::button(ui, Icon::Add, "Add a time").clicked() { now.push(Task { from: "8:00 PM".into(), to: "9:00 PM".into(), what: kinds.first().cloned().unwrap_or_default(), number: 1 }) }
            }
            What::Channel { channel, name: n, .. } => { controls::hint(ui, &format!("Camera {channel} of the recorder")); name(ui, n) }
            What::Raid { name: n, kind, disks } => {
                states::note(ui, Icon::Warning, "Everything that was recorded on these disks is lost.");
                name(ui, n);
                let all = RAIDS.map(|r| (r.0.to_string(), r.1));
                controls::row(ui, "Kind", |ui| controls::choice(ui, "Kind", kind, &all, 260.0));
                controls::hint(ui, "Which disks");
                ui.horizontal_wrapped(|ui| for d in disks { if controls::chip(ui, &d.1, d.2).clicked() { d.2 ^= true } });
            }
        }
    }
}
fn help(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
fn strong(ui: &mut Ui, t: &str) { ui.label(RichText::new(t).font(body_medium()).color(colors().strong)); }
fn size(gb: Option<f64>) -> String { gb.map_or(String::new(), |g| if g >= 1000.0 { format!("{:.1} TB", g / 1000.0) } else { format!("{g:.0} GB") }) }
fn word(is: &str) -> &'static str { match is { "recorder" => "Recorder", "bridge" => "Bridge", _ => "Camera" } }

// ------------------------------------------------------------------- one field of a page

impl Field {
    /// What stands in the window for it: numbers and times as text, so that half a number can stand there too.
    fn start(&self) -> Value { match self.kind.as_str() { "clock" => json!(draw::shown(self.value.as_str().unwrap_or(""))), "text" | "moment" => json!(self.value.as_str().unwrap_or("")), "number" if !self.slides() => json!(text(&self.value)), _ => self.value.clone() } }
    fn slides(&self) -> bool { self.from.zip(self.to).is_some_and(|(a, b)| b - a <= 255) }
    fn wrong(&self, v: &Value) -> Option<String> {
        let t = v.as_str().unwrap_or("").trim();
        let bad = match self.kind.as_str() {
            "number" => { let n = v.as_i64().or_else(|| t.parse().ok()); (!n.is_some_and(|n| self.from.is_none_or(|a| n >= a) && self.to.is_none_or(|b| n <= b))).then(|| format!("a number from {} to {}", self.from.unwrap_or(0), self.to.unwrap_or(0))) }
            "text" => if t.is_empty() { Some("it cannot be empty".into()) } else { self.to.filter(|m| t.chars().count() as i64 > *m).map(|m| format!("at most {m} characters")) },
            "clock" => draw::typed(t).is_none().then(|| "a time looks like 7:30 AM".into()),
            "moment" => (!moment(t)).then(|| "day and time look like 2026-12-24 18:30".into()),
            "area" => draw::wrong_area(v).then(|| "the sides of the area cross each other".into()),
            "times" => draw::wrong_times(v),
            _ => None,
        };
        bad.map(|b| format!("{}: {b}", self.label))
    }
    /// As the engine wants it.
    fn sent(&self, v: &Value) -> Value { match self.kind.as_str() { "number" => v.as_str().and_then(|t| t.trim().parse::<i64>().ok()).map_or(v.clone(), |n| json!(n)), "clock" => json!(draw::typed(v.as_str().unwrap_or(""))), "text" | "moment" => json!(v.as_str().unwrap_or("").trim()), _ => v.clone() } }
    fn ui(&self, ui: &mut Ui, now: &Value, picture: Option<&TextureHandle>, level: &mut i64, on: bool) -> Option<Value> {
        let mut new = None;
        match self.kind.as_str() {
            "flag" => { let mut b = now.as_bool().unwrap_or(false); ui.add_enabled_ui(on, |ui| if controls::switch(ui, &mut b, &self.label).changed() { new = Some(json!(b)) }); }
            "choice" => { controls::row(ui, &self.label, |ui| ui.add_enabled_ui(on, |ui| {
                let mut at = self.choices.iter().position(|c| c.value == *now || text(&c.value) == text(now));
                let mut all: Vec<(Option<usize>, &str)> = self.choices.iter().enumerate().map(|(i, c)| (Some(i), c.label.as_str())).collect();
                if at.is_none() { all.push((None, &self.words)) }
                if controls::choice(ui, &self.label, &mut at, &all, 230.0) && let Some(i) = at { new = Some(self.choices[i].value.clone()) }
            })); }
            "number" if self.slides() => { let mut n = now.as_i64().or_else(|| now.as_str()?.parse().ok()).unwrap_or(0); let was = n; controls::row(ui, &self.label, |ui| ui.add_enabled_ui(on, |ui| controls::named(controls::slider(ui, egui::Slider::new(&mut n, self.from.unwrap_or(0)..=self.to.unwrap_or(0))), &self.label))); if n != was { new = Some(json!(n)) } }
            "number" | "text" | "clock" | "moment" => { controls::row(ui, &self.label, |ui| ui.add_enabled_ui(on, |ui| {
                let mut t = now.as_str().map_or_else(|| text(now), str::to_string);
                let tip = match self.kind.as_str() { "clock" => "7:30 AM", "moment" => "2026-12-24 18:30", _ => "" };
                if controls::named(controls::field(ui, &mut t, tip, if self.kind == "text" { 260.0 } else { 150.0 }), &self.label).changed() { new = Some(json!(t)) }
                if self.kind == "number" && let (Some(a), Some(b)) = (self.from, self.to) { controls::hint(ui, &format!("{a} to {b}")); }
            })); }
            k @ ("area" | "line" | "piece" | "grid" | "times") => {
                controls::heading(ui, &self.label);
                new = match k { "area" => draw::camera_area(ui, &self.label, now, picture, on), "line" => draw::tripwire(ui, &self.label, now, picture, on), "piece" => draw::piece(ui, &self.label, now, picture, on), "grid" => draw::grid(ui, &self.label, now, picture, level, on), _ => draw::times(ui, now, on) };
            }
            _ => { controls::row(ui, &self.label, |ui| controls::value(ui, &self.words)); }
        }
        new
    }
}
fn text(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() } }

// ------------------------------------------------------------------- what is read

#[derive(Clone, PartialEq)]
enum Show { Page(String), Turn, Disks, Areas }
enum Todo { List(String), One(String), Page(String, String), Turn(String), Disks(String), Areas(String, i64), Area(String, i64, i64), Picture(String, Option<i64>), SignIns(String) }
/// Where this part leads.
pub enum To { Act(Act), /** The device in the list of all devices. */ Device(String), /** Its live picture, for who is in the house. */ Live }

/// One still picture. It lies in no file.
#[derive(Default)]
struct Picture { of: Option<i64>, texture: Option<TextureHandle>, decoding: Option<mpsc::Receiver<Option<ColorImage>>>, at: Option<Instant>, error: String }
#[derive(Default)]
struct Open {
    device: String, one: Kept<One>, show: Option<Show>, page: Kept<Page>, /** What was changed on the page and not saved, by its field. */ draft: BTreeMap<String, Value>, level: i64,
    turn: Kept<Turn>, ms: i64, speed: i64, disks: Kept<Recorder>, stream: i64, areas: Kept<Areas>, area: Option<i64>, one_area: Kept<OneArea>, area_draft: Option<Watched>,
    picture: Picture, sign_ins: Option<Result<SignIns, AreaError>>,
}
#[derive(Default)]
pub struct Cameras { jobs: Jobs<Todo>, location: String, list: Kept<List>, open: Option<Open>, how_long: String }

impl Cameras {
    pub fn again(&mut self) { self.list.again(); if let Some(o) = &mut self.open { (o.one.again(), o.page.again(), o.turn.again(), o.disks.again(), o.areas.again(), o.one_area.again()); } }
    /// Saved: what was filled in is what stands there now.
    pub fn saved(&mut self) { if let Some(o) = &mut self.open { (o.draft.clear(), o.area_draft = None); } }
    pub fn show(&mut self, l: &str, device: &str) { self.at(l); if self.open.as_ref().is_none_or(|o| o.device != device) { self.open = Some(Open { device: device.into(), level: 6, ms: 1000, speed: 4, ..Default::default() }) } }
    fn at(&mut self, l: &str) { if self.location != l { *self = Cameras { location: l.into(), ..Default::default() } } }
    pub fn work(&mut self, ctx: &egui::Context) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            if let Todo::List(l) = &todo { if self.location == *l { self.list.take(r) } continue }
            let Some(o) = &mut self.open else { continue };
            let here = |d: &String| o.device == *d;
            match todo {
                Todo::List(_) => {}
                Todo::One(d) => if here(&d) { o.one.take(r) },
                Todo::Page(d, p) => if here(&d) && o.show == Some(Show::Page(p)) { o.page.take(r) },
                Todo::Turn(d) => if here(&d) { o.turn.take(r) },
                Todo::Disks(d) => if here(&d) { o.disks.take(r) },
                Todo::Areas(d, s) => if here(&d) && o.stream == s { o.areas.take(r) },
                Todo::Area(d, s, a) => if here(&d) && o.stream == s && o.area == Some(a) { o.one_area.take(r) },
                Todo::SignIns(d) => if here(&d) { o.sign_ins = Some(r.and_then(super::shapes::read)) },
                Todo::Picture(d, of) => if here(&d) { match r.and_then(super::shapes::read::<Shot>) { Ok(s) => { o.picture.of = of; o.picture.decoding = Some(unpack(s.data, ctx.clone())) } Err(e) => o.picture.error = trouble(&e).1 } },
            }
        }
        if let Some(p) = self.open.as_mut().map(|o| &mut o.picture) && let Some(i) = p.decoding.as_ref().and_then(|d| match d.try_recv() { Ok(i) => Some(i), Err(mpsc::TryRecvError::Empty) => None, Err(_) => Some(None) }) {
            p.decoding = None;
            match i { Some(i) => { (p.error, p.at) = (String::new(), Some(Instant::now())); p.texture = Some(ctx.load_texture("ovrc camera", i, Default::default())) } None => p.error = "The camera sent something that is no picture.".into() }
        }
        None
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, l: &str, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<To> {
        self.at(l);
        if self.open.is_some() { return self.one_ui(ui, cx, on, wait, said) }
        if let Some(a) = self.list.due(OLD) { self.jobs.start(Todo::List(l.into()), cx.run("ovrc", "cameras", super::args(json!({ "location": l }), a))) }
        let (mut to, mut open, c) = (None, None, colors());
        let mut how = std::mem::take(&mut self.how_long);
        let mut again = false;
        scroll(ui, "ovrc cameras", |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some((_, s)) = said.filter(|s| s.0 == l) { s.ui(ui); ui.add_space(4.0); }
            let Some(k) = &self.list.now else { again = waiting(ui, &self.list, "Looking for cameras..."); return };
            if let Some(e) = &self.list.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            help(ui, "The cameras and recorders of this house, from anywhere: one still picture, their settings, and what they record. No video.");
            ui.horizontal_wrapped(|ui| { controls::hint(ui, &k.says); if controls::link(ui, "In the house? See them live under Network").on_hover_text("Network > Cameras asks the cameras on this network directly, once a second").clicked() { to = Some(To::Live) } });
            for d in &k.devices {
                controls::card(ui, "", |ui| ui.horizontal_wrapped(|ui| {
                    let icon = match d.is.as_str() { "recorder" => Icon::Recorder, "bridge" => Icon::Hub, _ => Icon::Camera };
                    icon.show_with(ui, 18.0, icon.hue());
                    strong(ui, &d.name);
                    controls::hint(ui, &[word(&d.is), &d.model, &d.room, &d.address].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                    if d.state != "online" { controls::badge(ui, if d.state == "offline" { "No answer" } else { "Limited" }, c.warn).on_hover_text(&d.state_says); }
                    if controls::named(controls::button(ui, Icon::Right, "Open"), &format!("Open {}", d.name)).clicked() { open = Some(d.device.clone()) }
                }));
            }
            ui.add_space(6.0);
            controls::card(ui, "Who may see them", |ui| {
                if k.given == Some(true) {
                    help(ui, &format!("They belong to the owner alone{}. You see that they are there, and nothing more, until he lets you in.", if k.given_at.is_empty() { String::new() } else { format!(" since {}", k.given_at) }));
                    if !k.access.is_empty() { controls::hint(ui, &format!("Access he was asked for last: {}", k.access)); }
                    if how.is_empty() { how = k.how_long.first().map_or(String::new(), |h| h.how_long.clone()) }
                    let all: Vec<(String, &str)> = k.how_long.iter().map(|h| (h.how_long.clone(), h.says.as_str())).collect();
                    controls::row(ui, "How long", |ui| controls::choice(ui, "How long", &mut how, &all, 160.0));
                    if controls::button_with(ui, Icon::Email, "Ask the owner...", controls::Tone::Normal, on, wait).on_hover_text("OvrC mails him. He says yes or no").clicked() { to = Some(To::Act(ask(l, "cameras_ask_access", json!({ "location": l, "how_long": how })))) }
                } else {
                    help(ui, "You and your company can open the pictures now. When the job is done you can hand the cameras over: then only the owner sees them, and you ask him when you need to work on them.");
                    if controls::button_with(ui, Icon::Users, "Hand them over to the owner...", controls::Tone::Normal, on && k.given == Some(false) && !k.devices.is_empty(), if !on { wait } else if k.devices.is_empty() { "There are none" } else { "OvrC does not say whose they are now" }).clicked() { to = Some(To::Act(ask(l, "cameras_hand_over", json!({ "location": l })))) }
                }
            });
        }));
        self.how_long = how;
        if again { self.list.again() }
        if let Some(d) = open { let l = l.to_string(); self.show(&l, &d) }
        to
    }

    // --------------------------------------------------------------- one camera

    fn one_ui(&mut self, ui: &mut Ui, cx: &mut Cx, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<To> {
        let o = self.open.as_mut()?;
        let id = o.device.clone();
        let of = |a| super::args(json!({ "device": id }), a);
        if let Some(a) = o.one.due(OLD) { self.jobs.start(Todo::One(id.clone()), cx.run("ovrc", "camera", { let mut v = of(a); if a { v.as_object_mut().map(|m| m.remove("again")); } v })) }
        match &o.show {
            Some(Show::Page(p)) => if let Some(a) = o.page.due(OLD) { let mut v = of(a); v["page"] = json!(p); self.jobs.start(Todo::Page(id.clone(), p.clone()), cx.run("ovrc", "camera_page", v)) },
            Some(Show::Turn) => if let Some(a) = o.turn.due(OLD) { self.jobs.start(Todo::Turn(id.clone()), cx.run("ovrc", "camera_ptz", of(a))) },
            Some(Show::Disks) => if let Some(a) = o.disks.due(OLD) { self.jobs.start(Todo::Disks(id.clone()), cx.run("ovrc", "recorder", of(a))) },
            Some(Show::Areas) => {
                if let Some(a) = o.areas.due(OLD) { let mut v = of(a); v["stream"] = json!(o.stream); self.jobs.start(Todo::Areas(id.clone(), o.stream), cx.run("ovrc", "bridge_areas", v)) }
                if let Some(n) = o.area && let Some(a) = o.one_area.due(OLD) { let mut v = of(a); (v["stream"], v["area"]) = (json!(o.stream), json!(n)); self.jobs.start(Todo::Area(id.clone(), o.stream, n), cx.run("ovrc", "bridge_areas", v)) }
            }
            None => {}
        }
        let taking = self.jobs.running(|t| matches!(t, Todo::Picture(..))) || o.picture.decoding.is_some();
        let signing = self.jobs.running(|t| matches!(t, Todo::SignIns(_)));
        let (mut to, mut back, mut picture, mut sign, mut show) = (None, false, None, false, None);
        controls::toolbar(ui, |ui| {
            back = controls::button(ui, Icon::Left, "All cameras").clicked();
            if controls::button(ui, Icon::Device, "Show it under Devices").on_hover_text("Its address, its restart, what is plugged in, and the same camera in the project").clicked() { to = Some(To::Device(id.clone())) }
        });
        let mut one = std::mem::take(&mut o.one);
        scroll(ui, &format!("ovrc camera {id}"), |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some((_, s)) = said.filter(|s| s.0 == id) { s.ui(ui); ui.add_space(4.0); }
            let Some(k) = &one.now else { if waiting(ui, &one, "Asking about it...") { one.again() } return };
            if let Some(e) = &one.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            controls::heading(ui, &k.name);
            controls::hint(ui, &[word(&k.is), &k.model].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
            if !k.can_change && !k.why_not.is_empty() { states::note(ui, Icon::Warning, &k.why_not) }
            let (on, wait) = if on && !k.can_change { (false, k.why_not.as_str()) } else { (on, wait) };
            if k.is == "camera" { controls::card(ui, "", |ui| {
                ui.horizontal_wrapped(|ui| {
                    if controls::button_with(ui, Icon::Image, if o.picture.texture.is_some() { "Another picture" } else { "Show a picture" }, controls::Tone::Primary, k.can_change && !taking, if taking { "The picture is on its way" } else { &k.why_not }).on_hover_text("One still picture. The program does not keep it").clicked() { picture = Some(None) }
                    if taking { states::busy(ui) }
                    if let Some(t) = o.picture.at { controls::hint(ui, &format!("Taken {}", ago(chrono::Utc::now().timestamp_millis() - t.elapsed().as_millis() as i64))); }
                });
                o.picture.ui(ui, matches!(o.show, None | Some(Show::Turn)) || matches!(&o.show, Some(Show::Page(p)) if !drawn(p)));
            }); }
            // Its parts, all in one place.
            ui.horizontal_wrapped(|ui| {
                let mut chip = |ui: &mut Ui, s: Show, t: &str, tip: &str| if controls::chip(ui, t, o.show.as_ref() == Some(&s)).on_hover_text(tip).clicked() { show = Some(s) };
                if k.is == "recorder" { chip(ui, Show::Disks, "Cameras and disks", "Its cameras with their names, its disks and RAID, its ports") }
                if k.is == "camera" { chip(ui, Show::Turn, "Turn and zoom", "Places, paths and tours of a camera that turns") }
                if k.is == "bridge" { chip(ui, Show::Areas, "Areas", "Where in each picture the bridge looks") }
                for p in &k.pages { chip(ui, Show::Page(p.page.clone()), &p.title, &p.says) }
                if k.is == "camera" { chip(ui, Show::Disks, "What is on the card", "How full its card is, and preparing it") }
            });
            ui.add_space(4.0);
            let draws = o.show.clone();
            let mut act = None;
            match draws {
                None => { controls::hint(ui, "Choose above what you want to see or change."); }
                Some(Show::Page(p)) => act = o.page_ui(ui, &p, on, wait),
                Some(Show::Turn) => act = o.turn_ui(ui, on, wait),
                Some(Show::Disks) => act = o.disks_ui(ui, on, wait, k.can_change && !taking, &mut picture),
                Some(Show::Areas) => act = o.areas_ui(ui, on, wait, k.can_change && !taking, &mut picture),
            }
            if let Some(a) = act { to = Some(To::Act(a)) }
            if k.is != "bridge" {
                ui.add_space(8.0);
                controls::card(ui, "Its users", |ui| {
                    help(ui, "OvrC made a sign-in for support on it. With that its own page opens, when nobody knows the password any more. The program shows it once and does not keep it.");
                    ui.horizontal_wrapped(|ui| {
                        if controls::button_with(ui, Icon::Key, "Show the support sign-in", controls::Tone::Normal, !signing && k.can_change, if signing { "One moment..." } else { &k.why_not }).clicked() { sign = true }
                        if signing { states::busy(ui) }
                        if controls::button_with(ui, Icon::Users, "Make the first users...", controls::Tone::Normal, on, wait).on_hover_text("For a new one that never had a password").clicked() { to = Some(To::Act(ask(&id, "recorder_users", json!({ "device": id })))) }
                    });
                    match &o.sign_ins {
                        None => {}
                        Some(Err(e)) => states::note(ui, Icon::Warning, &trouble(e).1),
                        Some(Ok(s)) => {
                            help(ui, &s.says);
                            for x in &s.sign_ins { ui.horizontal_wrapped(|ui| {
                                strong(ui, &x.says);
                                controls::code(ui, &x.user);
                                controls::code(ui, if x.password.is_empty() { "no password" } else { &x.password });
                                if controls::named(controls::button_with(ui, Icon::Restart, "Set it again...", controls::Tone::Normal, on, wait), &format!("Set again: {}...", x.says)).on_hover_text("When this sign-in does not work any more").clicked() { to = Some(To::Act(ask(&id, "recorder_users", json!({ "device": id, "again": x.which })))) }
                            }); }
                        }
                    }
                    if o.sign_ins.is_some() && controls::link(ui, "Hide it").clicked() { o.sign_ins = None }
                });
            }
        }));
        o.one = one;
        if let Some(s) = show { if o.show.as_ref() != Some(&s) { (o.show, o.page, o.draft, o.area, o.area_draft) = (Some(s), Kept::default(), BTreeMap::new(), None, None) } }
        if let Some(of) = picture {
            o.picture.error.clear();
            let mut v = json!({ "device": id });
            if let Some(n) = of { v["channel"] = json!(n) }
            self.jobs.start(Todo::Picture(id.clone(), of), cx.run("ovrc", "camera_picture", v));
        }
        if sign { o.sign_ins = None; self.jobs.start(Todo::SignIns(id.clone()), cx.run("ovrc", "recorder_sign_in", json!({ "device": id }))) }
        // The picture and the sign-in go with it.
        if back { self.open = None }
        to
    }
}
/// On these pages the picture stands where something is drawn on it.
fn drawn(page: &str) -> bool { matches!(page, "covered" | "motion" | "area" | "line") }

impl Picture {
    fn ui(&self, ui: &mut Ui, large: bool) {
        if !self.error.is_empty() { states::note(ui, Icon::Warning, &self.error) }
        let Some(t) = self.texture.as_ref().filter(|_| large) else { return };
        let (_, r) = draw::canvas(ui, Some(t), egui::Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "The picture of the camera"));
    }
}

impl Open {
    fn page_ui(&mut self, ui: &mut Ui, page: &str, on: bool, wait: &str) -> Option<Act> {
        let (id, mut act, mut again) = (self.device.clone(), None, false);
        let Some(k) = &self.page.now else { if waiting(ui, &self.page, "Asking the camera...") { self.page.again() } return None };
        if let Some(e) = &self.page.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        controls::card(ui, &k.title, |ui| {
            help(ui, &k.about);
            if !k.known { states::note(ui, Icon::Info, &k.says); if controls::button(ui, Icon::Refresh, "Ask it again").clicked() { again = true } return }
            if drawn(page) && self.picture.texture.is_none() { controls::hint(ui, "Press \"Show a picture\" above, then you see where you draw."); }
            for f in &k.fields {
                let start = f.start();
                let now = self.draft.get(&f.key).unwrap_or(&start).clone();
                if let Some(v) = f.ui(ui, &now, self.picture.texture.as_ref(), &mut self.level, on) { if v == start { self.draft.remove(&f.key); } else { self.draft.insert(f.key.clone(), v); } }
            }
            let wrong = k.fields.iter().find_map(|f| f.wrong(self.draft.get(&f.key)?));
            let set: serde_json::Map<String, Value> = k.fields.iter().filter_map(|f| Some((f.key.clone(), f.sent(self.draft.get(&f.key)?)))).collect();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let why = if !on { wait.to_string() } else if set.is_empty() { SAME.into() } else { wrong.clone().unwrap_or_default() };
                if controls::button_with(ui, Icon::Save, "Save...", controls::Tone::Primary, why.is_empty(), &why).on_hover_text("It says what changes before it is sent").clicked() {
                    act = Some(if k.person { ask(&id, "camera_messages", json!({ "device": id, "set": set })) } else { ask(&id, "camera_set", json!({ "device": id, "page": page, "set": set })) });
                }
                if !self.draft.is_empty() && controls::button(ui, Icon::Undo, "Leave it as it was").clicked() { self.draft.clear() }
                if k.back && controls::button_with(ui, Icon::Undo, "As before the last change...", controls::Tone::Normal, on, wait).on_hover_text("What stood here before the last change from this computer").clicked() { act = Some(ask(&id, "camera_back", json!({ "device": id, "page": page }))) }
                if page == "picture" && controls::button_with(ui, Icon::Restore, "As it came from the factory...", controls::Tone::Normal, on, wait).clicked() { act = Some(ask(&id, "camera_picture_reset", json!({ "device": id }))) }
                if page == "siren" { for (t, icon, b) in [("Try it once...", Icon::Play, true), ("Stop it...", Icon::Stop, false)] { if controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait).on_hover_text(if b { "It is loud in the house" } else { "" }).clicked() { act = Some(ask(&id, "camera_siren", json!({ "device": id, "on": b }))) } } }
            });
            if let Some(w) = wrong { controls::hint(ui, &w); }
        });
        if again { self.page.again() }
        act
    }

    fn turn_ui(&mut self, ui: &mut Ui, on: bool, wait: &str) -> Option<Act> {
        let (id, mut act) = (self.device.clone(), None);
        let Some(k) = &self.turn.now else { if waiting(ui, &self.turn, "Asking the camera...") { self.turn.again() } return None };
        if let Some(e) = &self.turn.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let button = |ui: &mut Ui, icon, t: &str, name: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait), name).clicked();
        let to_do = |what: &str, number: Option<i64>| { let mut a = json!({ "device": id, "what": what }); if let Some(n) = number { a["number"] = json!(n) } ask(&id, "camera_do", a) };
        let gone = |what: &str, number: Option<i64>| { let mut a = json!({ "device": id, "what": what }); if let Some(n) = number { a["number"] = json!(n) } ask(&id, "camera_delete", a) };
        let edit = |what: What| Act::Edit(Edit::Camera(Form { key: id.clone(), what }));
        help(ui, &k.says);
        if !k.moves.is_empty() { controls::card(ui, "Move it", |ui| {
            help(ui, "It moves for as long as you choose, and then the program always stops it.");
            ui.horizontal_wrapped(|ui| {
                let long = [(300, "a touch"), (1000, "1 second"), (2000, "2 seconds"), (5000, "5 seconds")];
                controls::hint(ui, "How long");
                controls::choice(ui, "How long it moves", &mut self.ms, &long, 110.0);
                controls::hint(ui, "how fast");
                controls::choice(ui, "How fast", &mut self.speed, &[(2, "slowly"), (4, "normal"), (7, "fast")], 100.0);
            });
            ui.horizontal_wrapped(|ui| for m in &k.moves {
                let (icon, t) = match m.to.as_str() { "Up" => (Icon::Up, "Up"), "Down" => (Icon::Down, "Down"), "Left" => (Icon::Left, "Left"), "Right" => (Icon::Right, "Right"), "ZoomIn" => (Icon::Add, "Nearer"), "ZoomOut" => (Icon::Remove, "Farther"), "Near" => (Icon::Target, "Focus near"), "Far" => (Icon::Target, "Focus far"), "OneKeyFocus" => (Icon::Target, "Make it sharp"), t => (Icon::None, t) };
                if button(ui, icon, &format!("{t}..."), &format!("{t}...")) { act = Some(ask(&id, "camera_move", json!({ "device": id, "to": m.to, "ms": self.ms, "speed": self.speed }))) }
            });
        }); }
        if !k.turns { return act }
        ui.add_space(6.0);
        controls::card(ui, "Places", |ui| {
            help(ui, "Where it can look again with one click.");
            for s in &k.spots { ui.horizontal_wrapped(|ui| {
                strong(ui, &format!("{} {}", s.number, s.name));
                if button(ui, Icon::Play, "Go there...", &format!("Go to {}...", s.name)) { act = Some(to_do("spot_go", Some(s.number))) }
                if button(ui, Icon::Pin, "Put it here...", &format!("Put {} here...", s.name)) { act = Some(to_do("spot_here", Some(s.number))) }
                if button(ui, Icon::Edit, "Rename...", &format!("Rename {}...", s.name)) { act = Some(edit(What::Spot { save: false, number: s.number, was: s.name.clone(), name: s.name.clone() })) }
                if button(ui, Icon::Delete, "Delete...", &format!("Delete the place {}...", s.name)) { act = Some(gone("spot", Some(s.number))) }
            }); }
            let free = (1..=255).find(|n| !k.spots.iter().any(|s| s.number == *n));
            if let Some(n) = free && button(ui, Icon::Add, "Keep where it looks now...", "Keep where it looks now...") { act = Some(edit(What::Spot { save: true, number: n, was: String::new(), name: String::new() })) }
        });
        ui.add_space(6.0);
        controls::card(ui, "Paths", |ui| {
            help(ui, "From place to place, with a stop at each. At most 8 paths.");
            let spots: Vec<(i64, String)> = k.spots.iter().map(|s| (s.number, s.name.clone())).collect();
            let form = |p: Option<&Path>, n: i64| What::Path { new: p.is_none(), number: n, was: p.map_or(Default::default(), |p| (p.name.clone(), p.stops.clone())), name: p.map_or(String::new(), |p| p.name.clone()), stops: p.map_or(vec![], |p| p.stops.clone()), spots: spots.clone(), seconds: k.seconds.clone() };
            for p in &k.paths {
                ui.horizontal_wrapped(|ui| {
                    strong(ui, &format!("{} {}", p.number, p.name));
                    controls::hint(ui, &p.stops.iter().map(|s| format!("{} {} s", spots.iter().find(|x| x.0 == s.spot).map_or("?", |x| x.1.as_str()), s.seconds)).collect::<Vec<_>>().join(", "));
                    if button(ui, Icon::Play, "Start...", &format!("Start {}...", p.name)) { act = Some(to_do("path_go", Some(p.number))) }
                    if button(ui, Icon::Stop, "Stop...", &format!("Stop {}...", p.name)) { act = Some(to_do("path_stop", Some(p.number))) }
                    if button(ui, Icon::Edit, "Change...", &format!("Change {}...", p.name)) { act = Some(edit(form(Some(p), p.number))) }
                    if button(ui, Icon::Delete, "Delete...", &format!("Delete the path {}...", p.name)) { act = Some(gone("path", Some(p.number))) }
                });
            }
            if let Some(n) = (1..=8).find(|n| !k.paths.iter().any(|p| p.number == *n)) && button(ui, Icon::Add, "Make a path...", "Make a path...") { act = Some(edit(form(None, n))) }
            if !k.row.is_empty() {
                ui.add_space(4.0);
                controls::hint(ui, "Several in a row");
                for r in &k.row { ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}. {}", r.place, match (r.path, r.name.as_str()) { (0, _) => "nothing".into(), (n, "") => format!("path {n}"), (_, t) => t.to_string() }));
                    if button(ui, Icon::Edit, "Change...", &format!("Change place {} of the row...", r.place)) { act = Some(edit(What::Row { place: r.place, was: r.path, path: r.path, paths: k.paths.iter().map(|p| (p.number, p.name.clone())).collect() })) }
                }); }
                ui.horizontal_wrapped(|ui| {
                    if button(ui, Icon::Play, "Start the row...", "Start the row...") { act = Some(to_do("row_go", None)) }
                    if button(ui, Icon::Stop, "Stop the row...", "Stop the row...") { act = Some(to_do("row_stop", None)) }
                    if button(ui, Icon::Delete, "Delete the row...", "Delete the row...") { act = Some(gone("row", None)) }
                });
            }
        });
        ui.add_space(6.0);
        controls::card(ui, "Tours", |ui| {
            help(ui, "It learns a tour from you: start to teach, move it as it should go, then keep it.");
            for t in &k.tours { ui.horizontal_wrapped(|ui| {
                strong(ui, &format!("{} {}", t.number, t.name));
                for (icon, w, name, what) in [(Icon::Play, "Start...", "Start", "tour_go"), (Icon::Stop, "Stop...", "Stop", "tour_stop"), (Icon::Record, "Teach it...", "Teach", "tour_start"), (Icon::Save, "Keep it...", "Keep", "tour_save"), (Icon::Close, "Do not keep it...", "Do not keep", "tour_cancel")] { if button(ui, icon, w, &format!("{name} the tour {}...", t.name)) { act = Some(to_do(what, Some(t.number))) } }
                if button(ui, Icon::Delete, "Delete...", &format!("Delete the tour {}...", t.name)) { act = Some(gone("tour", Some(t.number))) }
            }); }
            if k.tours.is_empty() { if button(ui, Icon::Record, "Teach it the first one...", "Teach it the first one...") { act = Some(to_do("tour_start", Some(1))) } }
        });
        ui.add_space(6.0);
        controls::card(ui, "By itself", |ui| {
            if let Some(was) = k.tasks_on { let mut now = was; ui.add_enabled_ui(on, |ui| controls::switch(ui, &mut now, "Follow the clock below")); if now != was { act = Some(ask(&id, "camera_do", json!({ "device": id, "what": "tasks_on", "on": now }))) } }
            if k.tasks.is_empty() { controls::hint(ui, "It does nothing by the clock."); }
            for t in &k.tasks { ui.label(format!("{} to {}: {}{}", draw::shown(&t.from), draw::shown(&t.to), task_word(&t.what), if numbered(&t.what) { format!(" {}", t.number) } else { String::new() })); }
            ui.horizontal_wrapped(|ui| {
                if button(ui, Icon::Clock, "Change the times...", "Change the times...") { let l: Vec<Task> = k.tasks.iter().map(|t| Task { from: draw::shown(&t.from), to: draw::shown(&t.to), ..t.clone() }).collect(); act = Some(edit(What::Tasks { was: l.clone(), now: l, kinds: k.task_kinds.clone() })) }
                if !k.tasks.is_empty() && button(ui, Icon::Delete, "Delete the times...", "Delete the times...") { act = Some(gone("tasks", None)) }
            });
            if let Some(was) = k.follow_home { let mut now = was; ui.add_enabled_ui(on, |ui| controls::switch(ui, &mut now, "Follow from where it looks now, and come back there")); if now != was { act = Some(ask(&id, "camera_do", json!({ "device": id, "what": "follow_home", "on": now }))) } }
        });
        act
    }

    fn disks_ui(&mut self, ui: &mut Ui, on: bool, wait: &str, can: bool, picture: &mut Option<Option<i64>>) -> Option<Act> {
        let (id, mut act, c) = (self.device.clone(), None, colors());
        let Some(k) = &self.disks.now else { if waiting(ui, &self.disks, "Asking about its disks...") { self.disks.again() } return None };
        if let Some(e) = &self.disks.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let edit = |what: What| Act::Edit(Edit::Camera(Form { key: id.clone(), what }));
        controls::hint(ui, &k.says);
        if k.connected == Some(false) { states::note(ui, Icon::Warning, "The recorder has no line to OvrC now, so what stands here may be old.") }
        if let Some(all) = &k.channels {
            controls::card(ui, "Its cameras", |ui| {
                for x in all {
                    let label = if x.name.is_empty() { format!("Camera {}", x.channel) } else { x.name.clone() };
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &format!("{} {label}", x.channel));
                        if !x.about.is_empty() { controls::hint(ui, &x.about); }
                        if x.online == Some(false) { controls::badge(ui, "No answer", c.warn); }
                        if controls::named(controls::button_with(ui, Icon::Image, "Picture", controls::Tone::Normal, can && x.online != Some(false), if can { "It does not answer" } else { "One moment..." }), &format!("Picture of {label}")).clicked() { *picture = Some(Some(x.channel)) }
                        if k.can_name && controls::named(controls::button_with(ui, Icon::Edit, "Rename...", controls::Tone::Normal, on && x.online != Some(false), if on { "It does not answer" } else { wait }), &format!("Rename {label}...")).clicked() { act = Some(edit(What::Channel { channel: x.channel, was: x.name.clone(), name: x.name.clone() })) }
                    });
                    if self.picture.of == Some(x.channel) { self.picture.ui(ui, true) }
                }
                if self.picture.texture.is_none() && !self.picture.error.is_empty() { states::note(ui, Icon::Warning, &self.picture.error) }
            });
            ui.add_space(6.0);
        }
        let camera = k.is != "recorder";
        controls::card(ui, if camera { "Its card" } else { "Disks" }, |ui| {
            help(ui, if camera { "The card in the camera keeps what it saw when the recorder or the network is down. A new card has to be prepared once." } else { "What it records on. A new disk has to be prepared once. That erases it." });
            if k.disks.is_empty() { controls::hint(ui, if camera { "OvrC says nothing about a card in it." } else { "OvrC says nothing about its disks." }); }
            for d in &k.disks {
                let label = [&d.name, &d.model].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| format!("Disk {}", d.disk));
                ui.horizontal_wrapped(|ui| {
                    strong(ui, &label);
                    if !d.status.is_empty() { controls::badge(ui, &d.status, c.info); }
                    let facts = [match (size(d.free), size(d.size)) { (f, s) if !f.is_empty() && !s.is_empty() => format!("{f} of {s} free"), (f, _) if !f.is_empty() => format!("{f} free"), (_, s) => s }, if d.from.is_empty() || d.to.is_empty() { String::new() } else { format!("recordings from {} to {}", d.from, d.to) }];
                    controls::hint(ui, &facts.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
                    if controls::named(controls::button_with(ui, Icon::Delete, "Prepare it...", controls::Tone::Danger, on, wait), &format!("Prepare {label}...")).on_hover_text("Erases every recording on it. It wants the name typed").clicked() { let mut a = json!({ "device": id }); if !camera { a["disk"] = json!(d.disk) } act = Some(ask(&id, "recorder_erase", a)) }
                });
            }
            if camera && k.disks.is_empty() && controls::button_with(ui, Icon::Delete, "Prepare the card...", controls::Tone::Danger, on, wait).on_hover_text("Erases everything on it. It wants the name typed").clicked() { act = Some(ask(&id, "recorder_erase", json!({ "device": id }))) }
        });
        if let Some(r) = &k.raid {
            ui.add_space(6.0);
            controls::card(ui, "RAID", |ui| {
                help(ui, "Several disks as one, so that a dead disk does not lose the recordings. Switching it on or off restarts the recorder.");
                let mut now = r.on;
                ui.add_enabled_ui(on, |ui| controls::switch(ui, &mut now, "RAID"));
                if now != r.on { act = Some(ask(&id, "recorder_raid", json!({ "device": id, "on": now }))) }
                if !r.on { return }
                for s in &r.sets { ui.horizontal_wrapped(|ui| {
                    strong(ui, &s.name);
                    controls::hint(ui, &[s.kind.replace("RAID_TYPE_", "RAID "), size(s.size), s.status.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
                    if controls::named(controls::button_with(ui, Icon::Delete, "Delete...", controls::Tone::Danger, on, wait), &format!("Delete the RAID {}...", s.name)).on_hover_text("With every recording on it").clicked() { act = Some(ask(&id, "recorder_raid_delete", json!({ "device": id, "raid": s.raid }))) }
                }); }
                for d in &r.disks { controls::hint(ui, &[format!("Slot {}", d.place), d.model.clone(), size(d.size), d.status.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")); }
                if r.disks.len() > 1 && controls::button_with(ui, Icon::Add, "Make a RAID...", controls::Tone::Normal, on, wait).clicked() { act = Some(edit(What::Raid { name: String::new(), kind: "1".into(), disks: r.disks.iter().map(|d| (d.place, format!("Slot {} {}", d.place, size(d.size)).trim().to_string(), false)).collect() })) }
            });
        }
        if !k.ports.is_empty() {
            ui.add_space(6.0);
            controls::card(ui, "Its ports", |ui| {
                for p in &k.ports { controls::row(ui, &p.name, |ui| controls::value(ui, &p.port.to_string())); }
                controls::hint(ui, &k.ports_says);
                if controls::button_with(ui, Icon::Jump, "Its own page...", controls::Tone::Normal, on, wait).on_hover_text("Opens it in the browser, from anywhere. The support sign-in below gets you in").clicked() { act = Some(ask(&id, "device_web", json!({ "device": id }))) }
            });
        }
        act
    }

    fn areas_ui(&mut self, ui: &mut Ui, on: bool, wait: &str, can: bool, picture: &mut Option<Option<i64>>) -> Option<Act> {
        let (id, mut act) = (self.device.clone(), None);
        help(ui, "The bridge gives cameras of other makes to Control4, and looks in their pictures for people, cars and packages. Each camera has up to four areas.");
        let streams: Vec<(i64, String)> = (0..16).map(|n| (n, format!("Camera {}", n + 1))).collect();
        let streams: Vec<(i64, &str)> = streams.iter().map(|s| (s.0, s.1.as_str())).collect();
        let mut stream = self.stream;
        ui.horizontal_wrapped(|ui| {
            controls::choice(ui, "Camera of the bridge", &mut stream, &streams, 140.0);
            if controls::button_with(ui, Icon::Image, "Show a picture", controls::Tone::Normal, can, "One moment...").clicked() { *picture = Some(Some(stream)) }
        });
        if stream != self.stream { (self.stream, self.areas, self.area, self.one_area, self.area_draft, self.picture) = (stream, Kept::default(), None, Kept::default(), None, Picture::default()) }
        if !self.picture.error.is_empty() { states::note(ui, Icon::Warning, &self.picture.error) }
        let texture = self.picture.texture.as_ref().filter(|_| self.picture.of == Some(self.stream));
        let Some(k) = &self.areas.now else { if waiting(ui, &self.areas, "Asking the bridge...") { self.areas.again() } return None };
        controls::hint(ui, &k.says);
        if !k.known { if controls::button(ui, Icon::Refresh, "Ask it again").clicked() { self.areas.again() } return None }
        let mut pick = self.area;
        ui.horizontal_wrapped(|ui| for n in 0..4 {
            let a = k.areas.iter().find(|a| a.area == n);
            let t = match a.filter(|a| !a.name.is_empty()) { Some(a) => a.name.clone(), None if a.is_some_and(|a| !a.points.is_empty()) => format!("Area {}", n + 1), None => format!("Area {} (empty)", n + 1) };
            if controls::chip(ui, &t, self.area == Some(n)).clicked() { pick = Some(n) }
        });
        if pick != self.area { (self.area, self.one_area, self.area_draft) = (pick, Kept::default(), None) }
        let n = self.area?;
        let Some(was) = &self.one_area.now else { if waiting(ui, &self.one_area, "Reading the area...") { self.one_area.again() } return None };
        let was = was.area.clone();
        let mut now = self.area_draft.clone().unwrap_or_else(|| was.clone());
        let corners = |w: &Watched| w.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>();
        controls::card(ui, "", |ui| {
            controls::row(ui, "Name", |ui| controls::named(controls::field(ui, &mut now.name, "Driveway", 220.0), "Name of the area"));
            if let Some(p) = draw::area(ui, "the area", &corners(&now), texture, (3, 8), on) { now.points = p.into_iter().map(|(x, y)| Corner { x, y }).collect() }
            controls::hint(ui, "What it looks for in there");
            ui.add_enabled_ui(on, |ui| for (t, x) in [("People", &mut now.people), ("Cars", &mut now.cars), ("Animals", &mut now.animals), ("A package came", &mut now.package_came), ("A package was taken", &mut now.package_went)] { if let Some(b) = x { controls::switch(ui, b, t); } });
            let mut set = json!({});
            if now.name.trim() != was.name && !now.name.trim().is_empty() { set["name"] = json!(now.name.trim()) }
            if corners(&now) != corners(&was) { set["points"] = json!(now.points.iter().map(|p| json!({ "x": round(p.x), "y": round(p.y) })).collect::<Vec<_>>()) }
            for (key, a, b) in [("people", now.people, was.people), ("cars", now.cars, was.cars), ("animals", now.animals, was.animals), ("package_came", now.package_came, was.package_came), ("package_went", now.package_went, was.package_went)] { if a != b { set[key] = json!(a) } }
            let why = if !on { wait } else if set == json!({}) { SAME } else if !now.points.is_empty() && draw::crosses(&corners(&now)) { "The sides of the area cross each other" } else { "" };
            ui.horizontal_wrapped(|ui| {
                if controls::button_with(ui, Icon::Save, "Save...", controls::Tone::Primary, why.is_empty(), why).on_hover_text("It says what changes before it is sent").clicked() { act = Some(ask(&id, "bridge_area", json!({ "device": id, "stream": self.stream, "area": n, "set": set }))) }
                if set != json!({}) && controls::button(ui, Icon::Undo, "Leave it as it was").clicked() { now = was.clone() }
            });
        });
        self.area_draft = Some(now);
        act
    }
}
fn round(x: f32) -> f64 { (x as f64 * 10000.0).round() / 10000.0 }

/// Where [`To`] leads outside of the tab OvrC.
pub fn live(cx: &mut Cx) { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.cameras") }) }

/// Beside the screen, so that it does not stand still meanwhile.
pub fn unpack(data: String, ctx: egui::Context) -> mpsc::Receiver<Option<ColorImage>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(decode(&data)); ctx.request_repaint() });
    rx
}
fn decode(data: &str) -> Option<ColorImage> {
    use base64::Engine as _;
    let b = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?;
    let mut l = image::Limits::default();
    (l.max_image_width, l.max_image_height, l.max_alloc) = (Some(10_000), Some(10_000), Some(300 << 20));
    reader.limits(l);
    let i = reader.decode().ok()?;
    let i = if i.width() > 1280 { i.thumbnail(1280, 1280) } else { i }.to_rgb8();
    Some(ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn field(kind: &str, value: Value, from: i64, to: i64) -> Field { Field { key: "k".into(), label: "Bit rate".into(), kind: kind.into(), value, from: Some(from), to: Some(to), ..Default::default() } }
    #[test]
    fn a_field_goes_out_as_what_it_is() {
        let f = field("number", json!(2048), 256, 8192);
        assert_eq!((f.start(), f.sent(&json!(" 1024 "))), (json!("2048"), json!(1024)));
        assert!(f.wrong(&json!("99999")).unwrap().contains("256 to 8192") && f.wrong(&json!("12a")).is_some() && f.wrong(&json!("300")).is_none());
        let f = field("clock", json!("08:00"), 0, 0);
        assert_eq!((f.start(), f.sent(&json!("7:30 pm"))), (json!("8:00 AM"), json!("19:30")));
        assert!(f.wrong(&json!("later")).is_some() && f.wrong(&json!("24:00")).is_some() && f.wrong(&json!("07:30")).is_none());
    }
    #[test]
    fn a_raid_needs_its_disks() {
        let form = |kind: &str, n: usize| Form { key: "r".into(), what: What::Raid { name: "Big".into(), kind: kind.into(), disks: (1..=4).map(|i| (i, i.to_string(), i as usize <= n)).collect() } };
        assert_eq!(form("5", 2).why_not().unwrap(), "This kind needs at least 3 disks");
        assert_eq!(form("5", 3).call(), ("recorder_raid_new", json!({ "device": "r", "name": "Big", "kind": "5", "disks": [1, 2, 3] })));
    }
    #[test]
    fn times_of_a_turning_camera() {
        let t = |from: &str, to: &str, what: &str| Task { from: from.into(), to: to.into(), what: what.into(), number: 2 };
        let form = |now: Vec<Task>| Form { key: "c".into(), what: What::Tasks { was: vec![], now, kinds: vec![] } };
        assert!(form(vec![]).why_not().is_some() && form(vec![t("21:00", "20:00", "Trace")]).why_not().is_some());
        assert_eq!(form(vec![t("8:00 PM", "9:00 PM", "Trace"), t("21:00", "10 pm", "Random Scanning")]).call().1["tasks"], json!([{ "from": "20:00", "to": "21:00", "do": "Trace", "number": 2 }, { "from": "21:00", "to": "22:00", "do": "Random Scanning" }]));
    }
}
