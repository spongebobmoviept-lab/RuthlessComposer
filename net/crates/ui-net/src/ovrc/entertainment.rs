//! The part Entertainment of a location: amplifiers, music mixers, MoIP systems and SunBrite TVs, each with its pages, and what a Lynk speaker or a
//! Lutron bridge says at the device itself. The pages are drawn from what the engine says about each setting (`av_page`), so this file knows no make.
//! One setting is changed at a time: each has its own question, and the last one can be put back. A picture, a sign-in and a key are shown to the
//! person who asked, and are gone when he goes on.
use super::cameras::unpack;
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::power::waiting;
use super::shapes::{Kept, Row, read, trouble};
use crate::list::ago;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{ColorImage, RichText, TextureHandle, Ui};
use kit::files::Files;
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);
const SAME: &str = "Nothing is different yet";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct List { pub devices: Vec<Unit>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Unit { pub device: String, pub name: String, pub is: String, pub line: String, pub line_says: String, pub address: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct One { pub name: String, pub is: String, pub pages: Vec<Tab>, pub back: Option<Before>, pub secrets: bool, pub walls: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Before { pub at: i64, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Tab { pub page: String, pub title: String, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Page { pub says: String, pub known: bool, pub items: Vec<Item> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Item { pub item: String, pub title: String, pub closed: bool, pub fields: Vec<Field>, pub acts: Vec<Deed>, pub info: Vec<Fact> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Field { pub key: String, pub label: String, pub kind: String, pub value: Value, pub words: String, pub from: Option<f64>, pub to: Option<f64>, pub choices: Vec<Choice>, pub person: bool }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Choice { pub value: Value, pub label: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Deed { #[serde(rename = "do")] pub what: String, pub label: String, pub person: bool }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Fact { pub label: String, pub value: Value }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Secrets { pub user: String, pub password: String, pub key: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Shot { pub data: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Lynk { pub called: String, pub port: Option<i64>, pub about: Option<Vec<Fact>>, pub net: Option<Vec<Fact>>, pub services: Option<Vec<Fact>>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Lutron { pub paired: Option<Vec<Fact>>, pub ovrc_says: String }

/// Names and values that are only shown.
pub fn facts(ui: &mut Ui, all: &[Fact]) { for f in all { let v = text(&f.value); if f.label.is_empty() { controls::value(ui, &v); } else { super::fact(ui, &f.label, &v) } } }
pub fn help(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
pub fn strong(ui: &mut Ui, t: &str) { ui.label(RichText::new(t).font(body_medium()).color(colors().strong)); }
/// A field with its name, as every form here has it.
pub fn line(ui: &mut Ui, label: &str, t: &mut String, tip: &str, width: f32) { controls::row(ui, label, |ui| controls::named(controls::field(ui, t, tip, width), label)); }
pub fn secret(ui: &mut Ui, label: &str, t: &mut String) { controls::row(ui, label, |ui| controls::named(controls::password(ui, t, "", 220.0), label)); }
fn text(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), Value::Number(n) => n.as_f64().map_or(n.to_string(), |f| f.to_string()), v => v.to_string() } }

// ------------------------------------------------------------------- what is filled in

#[derive(Clone, PartialEq)]
pub struct Form { /** The device: what became of it stands there. */ pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    /// `wide` times `high` TVs show one picture. In the order in which they were clicked.
    Wall { name: String, wide: i64, high: i64, tvs: Vec<(i64, String)>, chosen: Vec<i64> },
    Profile { name: String, from: String, all: Vec<(String, String)> },
    /// Of a sound file that is on the mixer.
    Message { name: String, file: i64, files: Vec<(i64, String)>, zones: Vec<(i64, String, bool)> },
    SignIn { user: String, password: String },
    Key { secret: String, house: bool },
    Lynk { was: (String, String), name: String, port: String },
}
impl Form {
    pub fn title(&self) -> &'static str { match &self.what { What::Wall { .. } => "A new video wall", What::Profile { .. } => "A new sound profile", What::Message { .. } => "A new announcement", What::SignIn { .. } => "Another sign-in for the mixer", What::Key { .. } => "Another network key", What::Lynk { .. } => "The speaker" } }
    pub fn why_not(&self) -> Option<String> {
        let name = |t: &str| t.trim().is_empty().then(|| "It needs a name".to_string());
        match &self.what {
            What::Wall { name: n, wide, high, chosen, .. } => name(n).or_else(|| (wide * high < 2).then(|| "A wall has at least 2 TVs".into())).or_else(|| (chosen.len() as i64 != wide * high).then(|| format!("Choose {} TVs, from left to right and then down", wide * high))),
            What::Profile { name: n, from, .. } => name(n).or_else(|| from.is_empty().then(|| "Choose the one it starts from".into())),
            What::Message { name: n, zones, .. } => name(n).or_else(|| (!zones.iter().any(|z| z.2)).then(|| "Choose at least one zone that plays it".into())),
            What::SignIn { user, password } => (user.trim().is_empty() || password.is_empty()).then(|| "Fill in both".into()),
            What::Key { secret, .. } => secret.is_empty().then(|| "Type the new key".into()),
            What::Lynk { was, name: n, port } => name(n).or_else(|| port.trim().parse::<u16>().ok().filter(|p| *p > 0).is_none().then(|| "A port is a number from 1 to 65535".into())).or_else(|| (was.0 == n.trim() && was.1 == port.trim()).then(|| SAME.into())),
        }
    }
    pub fn call(&self) -> (&'static str, Value) {
        let d = &self.key;
        match &self.what {
            What::Wall { name, wide, high, chosen, .. } => ("av_wall_new", json!({ "device": d, "name": name.trim(), "tvs": chosen, "wide": wide, "high": high })),
            What::Profile { name, from, .. } => ("av_profile_new", json!({ "device": d, "name": name.trim(), "from": from })),
            What::Message { name, file, zones, .. } => ("av_message_new", json!({ "device": d, "name": name.trim(), "file": file, "zones": zones.iter().filter(|z| z.2).map(|z| z.0).collect::<Vec<_>>() })),
            What::SignIn { user, password } => ("av_sign_in_set", json!({ "device": d, "user": user.trim(), "password_secret": password })),
            What::Key { secret, house } => ("av_key_set", json!({ "device": d, "key_secret": secret, "house": house })),
            What::Lynk { was, name, port } => {
                let mut a = json!({ "device": d });
                if was.0 != name.trim() { a["name"] = json!(name.trim()) }
                if was.1 != port.trim() { a["port"] = json!(port.trim().parse::<i64>().unwrap_or(0)) }
                ("lynk_set", a)
            }
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        let name = |ui: &mut Ui, t: &mut String| { ui.label("Name"); controls::named(controls::start_here(controls::field(ui, t, "", 0.0)), "Name"); };
        match &mut self.what {
            What::Wall { name: n, wide, high, tvs, chosen } => {
                help(ui, "Several TVs show one large picture together.");
                name(ui, n);
                let up: Vec<(i64, String)> = (1..=8).map(|i| (i, i.to_string())).collect();
                let all: Vec<(i64, &str)> = up.iter().map(|a| (a.0, a.1.as_str())).collect();
                controls::row(ui, "TVs beside each other", |ui| controls::choice(ui, "TVs beside each other", wide, &all, 90.0));
                controls::row(ui, "Rows", |ui| controls::choice(ui, "Rows", high, &all, 90.0));
                controls::hint(ui, "Click them in this order: from left to right, then the next row.");
                ui.horizontal_wrapped(|ui| for (id, n) in tvs.iter() {
                    let at = chosen.iter().position(|c| c == id);
                    if controls::named(controls::chip(ui, &at.map_or(n.clone(), |i| format!("{}. {n}", i + 1)), at.is_some()), n).clicked() { match at { Some(i) => { chosen.remove(i); } None => chosen.push(*id) } }
                });
            }
            What::Profile { name: n, from, all } => {
                help(ui, "It starts as a copy. Then you change it on this page, and every zone that uses it changes with it.");
                name(ui, n);
                let all: Vec<(String, &str)> = all.iter().map(|a| (a.0.clone(), a.1.as_str())).collect();
                controls::row(ui, "A copy of", |ui| controls::choice(ui, "A copy of", from, &all, 220.0));
            }
            What::Message { name: n, file, files, zones } => {
                help(ui, "The mixer plays it over the music when you press \"Play it now\", or when a wall remote is set to it.");
                name(ui, n);
                let all: Vec<(i64, &str)> = files.iter().map(|a| (a.0, a.1.as_str())).collect();
                controls::row(ui, "Sound file", |ui| controls::choice(ui, "Sound file", file, &all, 220.0));
                ui.label("Zones that play it");
                ui.horizontal_wrapped(|ui| for (_, z, on) in zones.iter_mut() { if controls::chip(ui, z, *on).clicked() { *on = !*on } });
            }
            What::SignIn { user, password } => {
                help(ui, "What somebody types on the web page of the mixer itself. Whatever else signs in there needs the new one too.");
                line(ui, "User", user, "", 220.0);
                secret(ui, "New password", password);
            }
            What::Key { secret: s, house } => {
                help(ui, "Whatever finds the mixer by this key needs the new one.");
                secret(ui, "New key", s);
                controls::switch(ui, house, "Keep it for the whole house");
            }
            What::Lynk { name: n, port, .. } => { name(ui, n); line(ui, "Port of its web page", port, "80", 90.0); }
        }
    }
}

// ------------------------------------------------------------------- one setting

/// What somebody did with a setting.
enum Did { /** Not sent yet: it waits for its button. */ Draft(Value), AsBefore, Send(Value) }
impl Field {
    fn slides(&self) -> bool { self.from.zip(self.to).is_some_and(|(a, b)| b - a <= 255.0) }
    fn wrong(&self, v: &Value) -> Option<String> {
        let t = v.as_str().unwrap_or("").trim();
        match self.kind.as_str() {
            "number" => { let (a, b) = (self.from.unwrap_or(f64::MIN), self.to.unwrap_or(f64::MAX)); (!v.as_f64().or_else(|| t.parse().ok()).is_some_and(|n| (a..=b).contains(&n))).then(|| format!("A number from {a} to {b}")) }
            _ => if t.is_empty() { Some("It cannot be empty".into()) } else { self.to.filter(|m| t.chars().count() as f64 > *m).map(|m| format!("At most {m} characters")) },
        }
    }
    fn sent(&self, v: &Value) -> Value { if self.kind == "number" { json!(v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())) } else { json!(v.as_str().unwrap_or("").trim()) } }
    /// A switch and a choice are asked about at once. What is typed or pulled waits for "Set...".
    fn ui(&self, ui: &mut Ui, of: &str, draft: Option<&Value>, on: bool, wait: &str) -> Option<Did> {
        let name = format!("{} of {of}", self.label);
        let mut did = None;
        match self.kind.as_str() {
            "switch" => { let mut b = self.value.as_bool().unwrap_or(false); ui.add_enabled_ui(on, |ui| if controls::switch_named(ui, &mut b, &self.label, &name).changed() { did = Some(Did::Send(json!(b))) }); }
            "choice" => { controls::row(ui, &self.label, |ui| ui.add_enabled_ui(on, |ui| {
                let was = self.choices.iter().position(|c| text(&c.value) == text(&self.value));
                let (mut at, mut all): (_, Vec<(Option<usize>, &str)>) = (was, self.choices.iter().enumerate().map(|(i, c)| (Some(i), c.label.as_str())).collect());
                if was.is_none() { all.push((None, &self.words)) }
                if controls::choice(ui, &name, &mut at, &all, 230.0) && at != was && let Some(i) = at { did = Some(Did::Send(self.choices[i].value.clone())) }
            })); }
            "number" | "text" => { controls::row(ui, &self.label, |ui| ui.horizontal_wrapped(|ui| {
                let now = draft.unwrap_or(&self.value);
                ui.add_enabled_ui(on, |ui| if self.kind == "number" && self.slides() {
                    let mut n = now.as_f64().unwrap_or(0.0);
                    if controls::named(controls::slider(ui, egui::Slider::new(&mut n, self.from.unwrap_or(0.0)..=self.to.unwrap_or(0.0)).max_decimals(if self.to.unwrap_or(0.0) - self.from.unwrap_or(0.0) <= 30.0 { 1 } else { 0 })), &name).changed() { did = Some(Did::Draft(json!(n))) }
                } else {
                    let mut t = text(now);
                    if controls::named(controls::field(ui, &mut t, "", if self.kind == "text" { 220.0 } else { 100.0 }), &name).changed() { did = Some(Did::Draft(json!(t))) }
                });
                if let Some(d) = draft {
                    let bad = self.wrong(d);
                    if controls::named(controls::button_with(ui, Icon::None, "Set...", controls::Tone::Primary, on && bad.is_none(), if on { bad.as_deref().unwrap_or("") } else { wait }), &format!("Set {name}")).on_hover_text("It asks before it is sent").clicked() { did = Some(Did::Send(self.sent(d))) }
                    if controls::named(controls::icon_button(ui, Icon::Undo, "Leave it as it was"), &format!("Leave {name}")).clicked() { did = Some(Did::AsBefore) }
                } else if self.kind == "number" && !self.slides() && let (Some(a), Some(b)) = (self.from, self.to) { controls::hint(ui, &format!("{a} to {b}")); }
            })); }
            _ => { controls::row(ui, &self.label, |ui| controls::value(ui, &self.words)); }
        }
        did
    }
}

// ------------------------------------------------------------------- what is read

/// What a Lynk speaker or a Lutron bridge says, at the device itself.
#[derive(Clone, PartialEq)]
pub enum Do { Lynk(String), Lutron(String), Again, Close }
enum Todo { List(String), One(String), Page(String, String, String), Secrets(String), Picture(String, String), /** The TVs of a wall that is made. */ Tvs(String), /** The zones of an announcement that is made, and the sound files there are. */ Zones(String, Vec<(i64, String)>), Lynk(String), Lutron(String) }
/// Where this part leads.
pub enum To { Act(Act), /** The device in the list of all devices. */ Device(String), /** The list of devices. */ Devices }

/// One still picture of a source. It lies in no file.
#[derive(Default)]
struct Picture { of: String, texture: Option<TextureHandle>, decoding: Option<mpsc::Receiver<Option<ColorImage>>>, error: String }
#[derive(Default)]
struct Open { device: String, one: Kept<One>, page: String, item: String, items: Kept<Page>, /** What was typed or pulled and not sent, by item and setting. */ draft: BTreeMap<(String, String), Value>, secrets: Option<Result<Secrets, AreaError>>, picture: Picture }
#[derive(Default)]
pub struct Entertainment { jobs: Jobs<Todo>, location: String, list: Kept<List>, open: Option<Open>, /** To be filled in, once what it needs was read. */ pub form: Option<Form>, /** Which sound file goes on the mixer that is open. */ sound: Option<Files<String>>, near: Option<Do>, lynk: Kept<Lynk>, lutron: Kept<Lutron> }

/// These kinds have a page here, by OvrC's word for them.
pub fn has_page(d: &Row) -> bool { ["RYFF", "AMPLIFIER", "MOIP", "MATRIX", "AUDIO TRANSMITTER", "AUDIO RECEIVER", "VIDEO TRANSMITTER", "VIDEO RECEIVER", "TELEVISION"].contains(&d.kind.to_ascii_uppercase().replace(['_', '-'], " ").as_str()) }

impl Entertainment {
    pub fn again(&mut self) { (self.list.again(), self.lynk.again(), self.lutron.again()); if let Some(o) = &mut self.open { (o.one.again(), o.items.again()); } }
    /// It was sent: what was filled in is what stands there now.
    pub fn saved(&mut self) { if let Some(o) = &mut self.open { o.draft.clear(); o.secrets = None } }
    pub fn show(&mut self, l: &str, device: &str) { self.at(l); if self.open.as_ref().is_none_or(|o| o.device != device) { self.open = Some(Open { device: device.into(), ..Default::default() }) } }
    fn at(&mut self, l: &str) { if self.location != l { *self = Entertainment { location: l.into(), ..Default::default() } } }
    pub fn work(&mut self, ctx: &egui::Context) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            let open = self.open.as_mut();
            match todo {
                Todo::List(l) => if self.location == l { self.list.take(r) },
                Todo::Lynk(d) => if self.near == Some(Do::Lynk(d)) { self.lynk.take(r) },
                Todo::Lutron(d) => if self.near == Some(Do::Lutron(d)) { self.lutron.take(r) },
                Todo::One(d) => if let Some(o) = open.filter(|o| o.device == d) { o.one.take(r) },
                Todo::Page(d, p, i) => if let Some(o) = open.filter(|o| o.device == d && o.page == p && o.item == i) { o.items.take(r) },
                Todo::Secrets(d) => if let Some(o) = open.filter(|o| o.device == d) { o.secrets = Some(r.and_then(read)) },
                Todo::Picture(d, of) => if let Some(o) = open.filter(|o| o.device == d) { match r.and_then(read::<Shot>) { Ok(s) => o.picture = Picture { of, decoding: Some(unpack(s.data, ctx.clone())), ..Default::default() }, Err(e) => o.picture = Picture { of, error: trouble(&e).1, ..Default::default() } } },
                Todo::Tvs(d) => if open.is_some_and(|o| o.device == d) { match r.and_then(read::<Page>) {
                    Ok(p) => { let tvs = p.items.into_iter().filter_map(|i| Some((i.item.parse().ok()?, i.title))).collect(); self.form = Some(Form { key: d, what: What::Wall { name: String::new(), wide: 2, high: 1, tvs, chosen: vec![] } }) }
                    Err(e) => kit::toast::error(ctx, trouble(&e).1),
                } },
                Todo::Zones(d, files) => if open.is_some_and(|o| o.device == d) { match r.and_then(read::<Page>) {
                    Ok(p) => { let zones = p.items.into_iter().filter_map(|i| Some((i.item.parse().ok()?, i.title, true))).collect(); self.form = files.first().map(|f| f.0).map(|file| Form { key: d, what: What::Message { name: String::new(), file, files, zones } }) }
                    Err(e) => kit::toast::error(ctx, trouble(&e).1),
                } },
            }
        }
        if let Some(p) = self.open.as_mut().map(|o| &mut o.picture) && let Some(i) = p.decoding.as_ref().and_then(|d| match d.try_recv() { Ok(i) => Some(i), Err(mpsc::TryRecvError::Empty) => None, Err(_) => Some(None) }) {
            p.decoding = None;
            match i { Some(i) => p.texture = Some(ctx.load_texture("ovrc source", i, Default::default())), None => p.error = "It sent something that is no picture.".into() }
        }
        None
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<To> {
        self.at(l);
        if self.open.is_some() { return self.one_ui(ui, cx, on, wait, said) }
        if let Some(a) = self.list.due(OLD) { self.jobs.start(Todo::List(l.into()), cx.run("ovrc", "av", super::args(json!({ "location": l }), a))) }
        let (mut to, mut open, mut again) = (None, None, false);
        scroll(ui, "ovrc entertainment", |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            let Some(k) = &self.list.now else { again = waiting(ui, &self.list, "Looking for amplifiers and TVs..."); return };
            if let Some(e) = &self.list.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            help(ui, "Sound and pictures of this house, from anywhere: how loud, what plays where, and how it is tuned. A change is heard in the house at once.");
            controls::hint(ui, &k.says);
            for d in &k.devices {
                controls::card(ui, "", |ui| ui.horizontal_wrapped(|ui| {
                    let icon = match d.is.as_str() { "Outdoor TV" => Icon::Tv, "Pictures over the network" => Icon::VideoSwitch, _ => Icon::Amplifier };
                    icon.show_with(ui, 18.0, icon.hue());
                    strong(ui, &d.name);
                    controls::hint(ui, &[d.is.as_str(), &d.address].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                    if d.line != "online" { controls::badge(ui, if d.line == "offline" { "No answer" } else { "Limited" }, colors().warn).on_hover_text(&d.line_says); }
                    if controls::named(controls::button(ui, Icon::Right, "Open"), &format!("Open {}", d.name)).clicked() { open = Some(d.device.clone()) }
                }));
            }
            if k.devices.is_empty() { controls::hint(ui, "OvrC shows here what it can set itself: a home amplifier, a music mixer, a MoIP system or a SunBrite TV."); }
            ui.horizontal_wrapped(|ui| { controls::hint(ui, "A Lynk speaker and a Lutron bridge have their part at the device itself."); if controls::link(ui, "Show all devices").clicked() { to = Some(To::Devices) } });
        }));
        if again { self.list.again() }
        if let Some(d) = open { let l = l.to_string(); self.show(&l, &d) }
        to
    }

    // --------------------------------------------------------------- one of them

    fn one_ui(&mut self, ui: &mut Ui, cx: &Cx, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<To> {
        let sent = Files::show(&mut self.sound, ui.ctx()).and_then(|(d, f)| Some((d, f.first()?.to_string_lossy().into_owned())));
        let (jobs, sound) = (&mut self.jobs, &mut self.sound);
        let o = self.open.as_mut()?;
        let id = o.device.clone();
        if o.one.due(OLD).is_some() { jobs.start(Todo::One(id.clone()), cx.run("ovrc", "av_device", json!({ "device": id }))) }
        if o.page.is_empty() && let Some(p) = o.one.now.as_ref().and_then(|k| k.pages.first()) { o.page = p.page.clone() }
        if !o.page.is_empty() && let Some(a) = o.items.due(OLD) {
            let mut v = super::args(json!({ "device": id, "page": o.page }), a);
            if !o.item.is_empty() { v["item"] = json!(o.item) }
            jobs.start(Todo::Page(id.clone(), o.page.clone(), o.item.clone()), cx.run("ovrc", "av_page", v));
        }
        let (mut to, mut back, mut page, mut item, mut again) = (None, false, None, None, (false, false));
        controls::toolbar(ui, |ui| {
            back = controls::button(ui, Icon::Left, "All of them").clicked();
            if controls::button(ui, Icon::Device, "Show it under Devices").on_hover_text("Its address, its restart, and the same device in the project").clicked() { to = Some(To::Device(id.clone())) }
        });
        if let Some((d, f)) = sent.filter(|s| s.0 == id) { to = Some(To::Act(ask(&d, "av_sound_new", json!({ "device": d, "file": f })))) }
        let Open { one, items, draft, secrets, picture, page: at, .. } = o;
        scroll(ui, &format!("ovrc av {id}"), |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some((_, s)) = said.filter(|s| s.0 == id) { s.ui(ui); ui.add_space(4.0); }
            let Some(k) = &one.now else { again.0 = waiting(ui, one, "Asking about it..."); return };
            ui.horizontal_wrapped(|ui| { strong(ui, &k.name); controls::hint(ui, &k.is); });
            ui.horizontal_wrapped(|ui| for p in &k.pages { if controls::chip(ui, &p.title, *at == p.page).on_hover_text(&p.says).clicked() { page = Some(p.page.clone()) } });
            ui.horizontal_wrapped(|ui| {
                if let Some(b) = &k.back && controls::button_with(ui, Icon::Undo, "As before the last change...", controls::Tone::Normal, on, wait).on_hover_text(format!("{} ({})", b.says, ago(b.at))).clicked() { to = Some(To::Act(ask(&id, "av_back", json!({ "device": id })))) }
                if k.secrets {
                    if controls::button_with(ui, Icon::Key, "Show its sign-in", controls::Tone::Normal, !jobs.running(|t| matches!(t, Todo::Secrets(_))), "One moment...").on_hover_text("The user, the password and the network key of the mixer itself. Shown to you, and kept nowhere").clicked() { *secrets = None; jobs.start(Todo::Secrets(id.clone()), cx.run("ovrc", "av_secrets", json!({ "device": id }))) }
                    if controls::button_with(ui, Icon::Edit, "Another sign-in...", controls::Tone::Normal, on, wait).clicked() { to = Some(To::Act(Act::Edit(Edit::Av(Form { key: id.clone(), what: What::SignIn { user: String::new(), password: String::new() } })))) }
                    if controls::button_with(ui, Icon::Edit, "Another key...", controls::Tone::Normal, on, wait).clicked() { to = Some(To::Act(Act::Edit(Edit::Av(Form { key: id.clone(), what: What::Key { secret: String::new(), house: false } })))) }
                }
            });
            match secrets {
                None => {}
                Some(Err(e)) => states::note(ui, Icon::Warning, &trouble(e).1),
                Some(Ok(s)) => { let mut gone = false; controls::card(ui, "The sign-in of the mixer", |ui| { for (l, v) in [("User", &s.user), ("Password", &s.password), ("Network key", &s.key)] { super::fact(ui, l, if v.is_empty() { "It says none" } else { v }) } gone = controls::button(ui, Icon::Hidden, "Hide it").clicked() }); if gone { *secrets = None } }
            }
            let title = k.pages.iter().find(|p| p.page == *at);
            ui.add_space(4.0);
            if let Some(p) = title { controls::heading(ui, &p.title); help(ui, &p.says) }
            let Some(p) = &items.now else { again.1 = waiting(ui, items, "Reading the settings..."); return };
            if let Some(e) = &items.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            if title.is_none_or(|t| t.says != p.says) { controls::hint(ui, &p.says); }
            if at == "walls" && p.known && controls::button_with(ui, Icon::Add, "New video wall...", controls::Tone::Normal, on && !jobs.running(|t| matches!(t, Todo::Tvs(_))), wait).clicked() { jobs.start(Todo::Tvs(id.clone()), cx.run("ovrc", "av_page", json!({ "device": id, "page": "tvs" }))) }
            if at == "profiles" && p.known {
                let all: Vec<(String, String)> = p.items.iter().filter(|i| i.item != "ready").map(|i| (i.item.clone(), i.title.clone())).collect();
                if controls::button_with(ui, Icon::Add, "New sound profile...", controls::Tone::Normal, on && !all.is_empty(), if all.is_empty() { "There is none to copy" } else { wait }).clicked() { to = Some(To::Act(Act::Edit(Edit::Av(Form { key: id.clone(), what: What::Profile { name: String::new(), from: all[0].0.clone(), all } })))) }
            }
            if at == "messages" && p.known {
                let files: Vec<(i64, String)> = p.items.iter().filter_map(|i| Some((i.item.strip_prefix("file:")?.parse().ok()?, i.title.trim_start_matches("Sound file: ").to_string()))).collect();
                ui.horizontal_wrapped(|ui| {
                    if controls::button_with(ui, Icon::Add, "New announcement...", controls::Tone::Normal, on && !files.is_empty() && !jobs.running(|t| matches!(t, Todo::Zones(..))), if files.is_empty() { "First put a sound file on the mixer" } else { wait }).clicked() { jobs.start(Todo::Zones(id.clone(), files.clone()), cx.run("ovrc", "av_page", json!({ "device": id, "page": "zones" }))) }
                    if controls::button_with(ui, Icon::Open, "Put a sound file on it...", controls::Tone::Normal, on, wait).on_hover_text("A WAV file of 1 MB at most: 48 or 96 kHz, 16, 24 or 32 bit").clicked() { *sound = Some(Files::open("A sound file for announcements", "Put it on the mixer", id.clone()).kind("Sound files", &["wav"]).help("It asks before it goes to the mixer.")) }
                });
            }
            for i in &p.items {
                controls::card(ui, "", |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &i.title);
                        if i.closed && controls::named(controls::button_with(ui, Icon::Right, "Open", controls::Tone::Normal, !items.busy(), "One moment..."), &format!("Open {}", i.title)).clicked() { item = Some(i.item.clone()) }
                    });
                    for f in &i.fields {
                        let key = (i.item.clone(), f.key.clone());
                        match f.ui(ui, &i.title, draft.get(&key), on, wait) {
                            Some(Did::Draft(v)) => { if text(&v) == text(&f.value) { draft.remove(&key); } else { draft.insert(key, v); } }
                            Some(Did::AsBefore) => { draft.remove(&key); }
                            Some(Did::Send(v)) => to = Some(To::Act(ask(&id, if f.person { "av_set_own" } else { "av_set" }, json!({ "device": id, "page": at, "item": i.item, "key": f.key, "value": v })))),
                            None => {}
                        }
                    }
                    facts(ui, &i.info);
                    let shows = i.info.iter().find(|f| f.label == "Picture number").and_then(|f| text(&f.value).parse::<i64>().ok()).filter(|_| at == "sources");
                    if !i.acts.is_empty() || shows.is_some() { ui.horizontal_wrapped(|ui| {
                        for a in &i.acts { if controls::named(controls::button_with(ui, if a.person { Icon::Delete } else { Icon::Play }, &format!("{}...", a.label), controls::Tone::Normal, on, wait), &format!("{}: {}...", i.title, a.label)).clicked() { to = Some(To::Act(ask(&id, if a.person { "av_delete" } else { "av_do" }, json!({ "device": id, "page": at, "item": i.item, "do": a.what })))) } }
                        if let Some(n) = shows && controls::named(controls::button_with(ui, Icon::Eye, "Show what it shows now", controls::Tone::Normal, !jobs.running(|t| matches!(t, Todo::Picture(..))), "One moment..."), &format!("Show what {} shows", i.title)).on_hover_text("One still picture. It is what runs in the house at this moment").clicked() { *picture = Picture::default(); jobs.start(Todo::Picture(id.clone(), i.item.clone()), cx.run("ovrc", "av_picture", json!({ "device": id, "source": n }))) }
                    }); }
                    if picture.of == i.item && at == "sources" {
                        if !picture.error.is_empty() { states::note(ui, Icon::Warning, &picture.error) }
                        if let Some(t) = &picture.texture { let s = t.resolution_vec2(); let w = ui.available_width().min(s.x * 4.0).min(crate::room::scaled(420.0)); ui.add(egui::Image::new((t.id(), egui::vec2(w, w * s.y / s.x.max(1.0)))).alt_text("What the source shows now")); }
                    }
                });
            }
        }));
        if again.0 { o.one.again() }
        if again.1 { o.items.again() }
        if let Some(p) = page && p != o.page { (o.page, o.item, o.items, o.draft, o.picture) = (p, String::new(), Kept::default(), BTreeMap::new(), Picture::default()) }
        if let Some(i) = item { (o.item, o.draft) = (i, BTreeMap::new()); o.items.again() }
        // What was shown to him is gone with it.
        if back || matches!(to, Some(To::Device(_))) { self.open = None }
        to
    }

    // --------------------------------------------------------------- at the device itself

    /// Read what is open at the device on the right.
    pub fn want_device(&mut self, cx: &Cx, device: &str) {
        let mine = match &self.near { Some(Do::Lynk(d) | Do::Lutron(d)) => d == device, _ => false };
        if !mine { (self.near, self.lynk, self.lutron) = (None, Kept::default(), Kept::default()); return }
        let of = |a| super::args(json!({ "device": device }), a);
        if matches!(self.near, Some(Do::Lynk(_))) { if let Some(a) = self.lynk.due(OLD) { self.jobs.start(Todo::Lynk(device.into()), cx.run("ovrc", "lynk", of(a))) } }
        else if let Some(a) = self.lutron.due(OLD) { self.jobs.start(Todo::Lutron(device.into()), cx.run("ovrc", "lutron", of(a))) }
    }
    pub fn do_(&mut self, d: Do) { match d { Do::Again => (self.lynk.again(), self.lutron.again()).0, Do::Close => self.near = None, d => (self.near, self.lynk, self.lutron) = (Some(d), Kept::default(), Kept::default()) } }
    /// A Lynk speaker is told by its name or its make: OvrC has no kind for it.
    pub fn device_part(&self, ui: &mut Ui, d: &Row, on: bool, wait: &str) -> Option<Act> {
        let lutron = d.kind.to_ascii_uppercase().contains("LUTRON");
        let lynk = !lutron && [&d.brand, &d.model, &d.name].iter().any(|t| t.to_ascii_lowercase().contains("lynk"));
        if !lutron && !lynk { return None }
        ui.add_space(8.0);
        controls::heading(ui, if lutron { "Lutron bridge" } else { "Lynk speaker" });
        let mut act = None;
        let open = match &self.near { Some(Do::Lutron(x)) => lutron && *x == d.id, Some(Do::Lynk(x)) => lynk && *x == d.id, _ => false };
        if !open {
            if controls::link(ui, if lutron { "Is it paired, and open it for the Lutron app" } else { "What it says about itself, its network and its music services" }).clicked() { act = Some(Act::Av(if lutron { Do::Lutron(d.id.clone()) } else { Do::Lynk(d.id.clone()) })) }
            return act;
        }
        if controls::link(ui, "Hide it").clicked() { act = Some(Act::Av(Do::Close)) }
        if lutron {
            match &self.lutron.now {
                Some(k) => {
                    match &k.paired { Some(p) if !p.is_empty() => facts(ui, p), _ => { controls::hint(ui, "OvrC does not say whether it is paired."); } }
                    if !k.ovrc_says.is_empty() { controls::hint(ui, &format!("OvrC says: \"{}\"", k.ovrc_says)); }
                }
                None => if waiting(ui, &self.lutron, "Asking the bridge...") { act = Some(Act::Av(Do::Again)) },
            }
            help(ui, "You can open it for the Lutron app on your phone, from anywhere. OvrC gives a code for Contractor Mode, once.");
            if controls::button_with(ui, Icon::Key, "Open it for the Lutron app...", controls::Tone::Normal, on, wait).clicked() { act = Some(ask(&d.id, "lutron_remote", json!({ "device": d.id }))) }
            return act;
        }
        let Some(k) = &self.lynk.now else { if waiting(ui, &self.lynk, "Asking the speaker...") { act = Some(Act::Av(Do::Again)) } return act };
        controls::hint(ui, &k.says);
        for (t, all) in [("", &k.about), ("Its network", &k.net), ("Its music services", &k.services)] { if let Some(l) = all.as_ref().filter(|l| !l.is_empty()) { if !t.is_empty() { strong(ui, t) } facts(ui, l) } }
        if k.net.is_some() && controls::button_with(ui, Icon::Edit, "Name and port...", controls::Tone::Normal, on, wait).on_hover_text("The name the speaker gives itself, and the port of its web page").clicked() {
            let was = (k.called.clone(), k.port.map_or(String::new(), |p| p.to_string()));
            act = Some(Act::Edit(Edit::Av(Form { key: d.id.clone(), what: What::Lynk { name: was.0.clone(), port: was.1.clone(), was } })));
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn field(kind: &str, value: Value, from: f64, to: f64) -> Field { Field { label: "Volume".into(), kind: kind.into(), value, from: Some(from), to: Some(to), ..Default::default() } }
    #[test]
    fn half_a_number_is_not_sent() {
        let f = field("number", json!(20), 1.0, 20000.0);
        assert!(f.wrong(&json!("")).is_some() && f.wrong(&json!("-")).is_some() && f.wrong(&json!("20001")).is_some());
        assert!(f.wrong(&json!("80.5")).is_none());
        assert_eq!(f.sent(&json!(" 80.5 ")), json!(80.5));
        assert!(field("text", json!("x"), 0.0, 3.0).wrong(&json!("four")).is_some());
    }
    #[test]
    fn a_wall_wants_exactly_its_tvs() {
        let mut f = Form { key: "a".into(), what: What::Wall { name: "Bar".into(), wide: 2, high: 1, tvs: vec![(1, "A".into()), (2, "B".into())], chosen: vec![2] } };
        assert!(f.why_not().unwrap().contains("2 TVs"));
        if let What::Wall { chosen, .. } = &mut f.what { chosen.push(1) }
        assert!(f.why_not().is_none());
        assert_eq!(f.call().1["tvs"], json!([2, 1]), "in the order in which they were clicked");
    }
    #[test]
    fn a_speaker_gets_only_what_is_different() {
        let f = Form { key: "a".into(), what: What::Lynk { was: ("Den".into(), "80".into()), name: "Den".into(), port: "8080".into() } };
        assert_eq!(f.call().1, json!({ "device": "a", "port": 8080 }));
    }
}
