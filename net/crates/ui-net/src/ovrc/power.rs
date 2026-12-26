//! Power: everything in a house that gives power and can be switched through OvrC, in one list; and what a WattBox does by itself: restart
//! an outlet when nothing answers, switch by the clock, its battery, sensors, alarms and buttons. What stands here is read; each change is
//! a window with what is filled in (`gear::Edit`), then a question of the engine, which names the outlets and what hangs on them.
use super::gear::{Act, Edit, ask, things};
use super::newjob_ask::Said;
use super::shapes::{Kept, Row, Thing, trouble};
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);
/// OvrC's own web site, for the few things that are only there.
pub const PAGE: &str = "https://app.ovrc.com/";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Care {
    pub missing: Vec<String>, pub says: String, pub outlets: Vec<Plug>, pub self_restart: Option<bool>, pub hosts: Option<Vec<Host>>, pub hosts_most: usize, pub times: Option<Times>, pub timers: Option<Vec<Timer>>, pub timers_most: usize, pub today: String,
    pub battery: Option<Battery>, pub has_battery: bool, pub voltage: String, pub telnet: Option<bool>, pub sensors: Option<Sensors>, pub alarms: Option<Vec<Alarm>>, pub buttons: Option<Vec<Button>>, pub can_go_back: Vec<String>,
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Plug { pub outlet: i64, pub name: String, pub network: bool, pub plugged: Vec<Thing>, pub when: String, pub hosts: Vec<String>, pub battery: String, /** In words, when it is restarted by itself. */ pub rule: String }
impl Plug { fn label(&self) -> String { if self.name.is_empty() { format!("Outlet {}", self.outlet) } else { format!("{} {}", self.outlet, self.name) } } }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Host { pub name: String, pub host: String, pub protocol: String, pub outlets: Vec<i64>, pub answers: Option<bool>, pub ms: Option<f64> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Times { pub wait: i64, pub misses: i64, pub every: i64, pub tries: i64, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Timer { pub timer: i64, pub name: String, #[serde(rename = "do")] pub what: String, pub outlets: Vec<i64>, pub time: String, pub days: Vec<usize>, pub date: String, pub on: bool, pub says: String, pub network: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Battery { pub test: Option<bool>, pub alarm: Option<Sound> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Sound { pub on: Option<bool>, pub muted: Option<bool> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Sensors { pub units: String, pub list: Vec<Sensor> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Sensor { pub sensor: i64, pub name: String, pub celsius: Option<f64> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Alarm { pub alarm: i64, pub name: String, pub sensor: String, pub celsius: Option<f64>, pub on: Option<bool>, pub does: String, pub network: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Button { pub button: String, pub name: String, /** Nothing: the program cannot tell. */ pub does: Option<String>, pub set: bool, pub network: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Tried { hosts: Vec<Host>, says: String }

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Sockets { pub sockets: Vec<Socket>, /** What did not answer. */ pub silent: Vec<Silent>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Socket { pub device: String, pub device_name: String, pub kind: String, pub at: Value, pub name: String, pub named: bool, pub on: Option<bool>, pub watts: Option<f64>, pub plugged: Vec<Thing>, pub network: bool, pub why_network: String, pub can_switch: bool, pub why_not: String, pub can_restart: bool, pub why_not_restart: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Silent { pub device: String, pub name: String, pub says: String }

// ------------------------------------------------------------------- what is filled in

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
#[derive(Clone, PartialEq)]
pub struct Form { pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    Host { set: bool, was: (String, String), name: String, host: String, protocol: String },
    Rule { outlet: i64, label: String, was: (String, Vec<(String, bool)>), when: String, hosts: Vec<(String, bool)> },
    Times { was: [String; 4], now: [String; 4] },
    Timer { timer: Option<i64>, was: Clock, now: Clock },
    Battery { outlet: i64, label: String, was: String, at: String },
    Sensor { sensor: i64, was: String, name: String },
    Alarm { alarm: i64, name: String, was: String, degrees: String, fahrenheit: bool },
    Button { button: String, was: String, name: String },
}
/// What a timer does, and when.
#[derive(Clone, PartialEq)]
pub struct Clock { name: String, what: String, outlets: Vec<(i64, String, bool)>, time: String, once: bool, days: [bool; 7], date: String }
impl Clock {
    fn on(&self) -> Vec<i64> { self.outlets.iter().filter(|o| o.2).map(|o| o.0).collect() }
    fn days(&self) -> Vec<usize> { (1..=7).filter(|d| self.days[d - 1]).collect() }
}
const SAME: &str = "Nothing is different yet";
fn between(t: &str, a: i64, b: i64, what: &str) -> Option<String> { (!t.trim().parse::<i64>().is_ok_and(|n| (a..=b).contains(&n))).then(|| format!("{what} is a number from {a} to {b}")) }
fn name_of(t: &str, most: usize) -> Option<String> { if t.trim().is_empty() { Some("It needs a name".into()) } else { (t.trim().chars().count() > most).then(|| format!("A name has at most {most} characters")) } }
fn clock(t: &str) -> bool { t.trim().split_once(':').is_some_and(|(h, m)| h.parse::<u8>().is_ok_and(|h| h < 24) && m.len() == 2 && m.parse::<u8>().is_ok_and(|m| m < 60)) }
fn day(t: &str) -> bool { let p: Vec<&str> = t.trim().split('-').collect(); p.len() == 3 && p[0].len() == 4 && p[0].parse::<u16>().is_ok() && p[1].parse::<u8>().is_ok_and(|m| (1..=12).contains(&m)) && p[2].parse::<u8>().is_ok_and(|d| (1..=31).contains(&d)) }
fn shown(celsius: f64, fahrenheit: bool) -> f64 { if fahrenheit { celsius * 1.8 + 32.0 } else { celsius } }
/// As the WattBox takes it: tenths of a degree Celsius.
fn celsius(t: &str, fahrenheit: bool) -> Option<f64> { let n: f64 = t.trim().parse().ok()?; n.is_finite().then(|| ((if fahrenheit { (n - 32.0) / 1.8 } else { n }) * 10.0).round() / 10.0) }
fn degrees(c: f64, fahrenheit: bool) -> String { format!("{:.1} °{}", shown(c, fahrenheit), if fahrenheit { "F" } else { "C" }) }

impl Form {
    pub fn title(&self) -> &'static str {
        match &self.what { What::Host { set: false, .. } => "One more address to look at", What::Host { .. } => "Change the address", What::Rule { .. } => "When it restarts this outlet by itself", What::Times { .. } => "How it looks whether they answer", What::Timer { timer: None, .. } => "A new timer", What::Timer { .. } => "Change the timer", What::Battery { .. } => "On battery", What::Sensor { .. } => "Name the sensor", What::Alarm { .. } => "When it warns", What::Button { .. } => "Name the button" }
    }
    pub fn why_not(&self) -> Option<String> {
        let same = |s: bool| s.then(|| SAME.to_string());
        match &self.what {
            What::Host { was, name, host, protocol, .. } => name_of(name, 31).or_else(|| (host.trim().is_empty() || host.trim().contains([' ', '/'])).then(|| "The address looks like 8.8.8.8 or google.com".into())).or_else(|| same(was.0 == host.trim() && was.1 == *protocol)),
            What::Rule { was, when, hosts, .. } => if when != "never" && hosts.iter().all(|h| !h.1) { Some("Choose what it looks at".into()) } else { same(was.0 == *when && (when == "never" || was.1 == *hosts)) },
            What::Times { was, now } => between(&now[0], 1, 30, "How often").or_else(|| between(&now[1], 1, 60, "The wait")).or_else(|| between(&now[2], 1, 10, "The misses")).or_else(|| between(&now[3], 0, 10, "The tries")).or_else(|| same(was == now)),
            What::Timer { was, now, .. } => name_of(&now.name, 31).or_else(|| now.on().is_empty().then(|| "Choose an outlet".into())).or_else(|| (!clock(&now.time)).then(|| "The time looks like 05:30 or 17:30".into()))
                .or_else(|| if now.once { (!day(&now.date)).then(|| "The day looks like 2026-01-31".into()) } else { now.days().is_empty().then(|| "Choose a day".into()) }).or_else(|| same(was == now)),
            What::Battery { was, at, .. } => same(was == at),
            What::Sensor { was, name, .. } | What::Button { was, name, .. } => name_of(name, 31).or_else(|| same(was == name.trim())),
            What::Alarm { was, degrees, fahrenheit, .. } => celsius(degrees, *fahrenheit).is_none().then(|| "The degrees are a number".into()).or_else(|| same(was == degrees.trim())),
        }
    }
    /// Only what is different.
    pub fn call(&self) -> (&'static str, Value) {
        let (d, n) = (&self.key, |t: &str| t.trim().parse::<i64>().unwrap_or(0));
        match &self.what {
            What::Host { name, host, protocol, .. } => ("self_restart_host", json!({ "device": d, "name": name.trim(), "host": host.trim(), "protocol": protocol })),
            What::Rule { outlet, when, hosts, .. } => { let mut a = json!({ "device": d, "outlet": outlet, "when": when }); if when != "never" { a["hosts"] = json!(hosts.iter().filter(|h| h.1).map(|h| &h.0).collect::<Vec<_>>()) } ("self_restart_rule", a) }
            What::Times { was, now } => { let mut a = json!({ "device": d }); for (i, k) in ["every", "wait", "misses", "tries"].into_iter().enumerate() { if was[i] != now[i] { a[k] = json!(n(&now[i])) } } ("self_restart_times", a) }
            What::Timer { timer, was, now } => {
                let new = timer.is_none();
                let mut a = json!({ "device": d });
                if let Some(t) = timer { a["timer"] = json!(t) }
                if new || was.name != now.name.trim() { a["name"] = json!(now.name.trim()) }
                if new || was.what != now.what { a["do"] = json!(now.what) }
                if new || was.on() != now.on() { a["outlets"] = json!(now.on()) }
                if new || was.time != now.time.trim() { a["time"] = json!(now.time.trim()) }
                if new || (was.once, was.days, &was.date) != (now.once, now.days, &now.date) { if now.once { a["date"] = json!(now.date.trim()) } else { a["days"] = json!(now.days()) } }
                ("timer_set", a)
            }
            What::Battery { outlet, at, .. } => ("battery_change", json!({ "device": d, "outlet": outlet, "at": at })),
            What::Sensor { sensor, name, .. } => ("sensor_change", json!({ "device": d, "sensor": sensor, "name": name.trim() })),
            What::Alarm { alarm, degrees, fahrenheit, .. } => ("alarm_change", json!({ "device": d, "alarm": alarm, "degrees": celsius(degrees, *fahrenheit) })),
            What::Button { button, name, .. } => ("button_name", json!({ "device": d, "button": button, "name": name.trim() })),
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        let help = |ui: &mut Ui, t: &str| { ui.add(egui::Label::new(t).wrap()); };
        match &mut self.what {
            What::Host { set, name, host, protocol, .. } => {
                help(ui, "The WattBox asks it again and again whether it is there. Take something on the internet that is always there, or the device itself that hangs now and then.");
                if *set { controls::hint(ui, name); } else { line(ui, "New name", name, "Internet") }
                line(ui, "Address or name", host, "8.8.8.8");
                let all = [("TCP".to_string(), "TCP"), ("UDP".to_string(), "UDP")];
                controls::row(ui, "How it asks", |ui| controls::choice(ui, "How it asks", protocol, &all, 120.0));
                controls::hint(ui, "It is tried once before anything is changed, and the answer stands in the question.");
            }
            What::Rule { label, when, hosts, .. } => {
                controls::hint(ui, label);
                help(ui, "For a modem or a box that hangs: the power goes off for a moment, and it starts again without anybody driving there.");
                let all = [("never", "Never"), ("any", "When one of them does not answer"), ("all", "When none of them answers")].map(|(k, t)| (k.to_string(), t));
                controls::choice(ui, "When", when, &all, 0.0);
                if when == "never" { return }
                if hosts.is_empty() { controls::hint(ui, "It looks at no address yet. Add one first."); }
                ui.horizontal_wrapped(|ui| for (n, on) in hosts.iter_mut() { if controls::chip(ui, n, *on).clicked() { *on ^= true } });
                controls::hint(ui, "With two or more addresses \"none of them\" is the safer one: one silent web site then restarts nothing.");
            }
            What::Times { now, .. } => {
                for (i, (t, u)) in [("It asks every", "minutes"), ("It waits for an answer", "seconds"), ("Missed answers before a restart", ""), ("Restarts one after the other, at most", "")].into_iter().enumerate() { controls::row(ui, t, |ui| { controls::named(controls::field(ui, &mut now[i], "", 60.0), t); ui.label(u); }); }
                if now[3].trim() == "0" { states::note(ui, Icon::Warning, "0 is without end: while the internet is down, the outlet goes off again and again.") }
            }
            What::Timer { now, .. } => {
                line(ui, "New name", &mut now.name, "Modem on Sunday");
                let all = [("on", "Switch on"), ("off", "Switch off"), ("restart", "Restart")].map(|(k, t)| (k.to_string(), t));
                controls::row(ui, "What it does", |ui| controls::choice(ui, "What it does", &mut now.what, &all, 160.0));
                controls::hint(ui, "Which outlets");
                ui.horizontal_wrapped(|ui| for (_, n, on) in &mut now.outlets { if controls::chip(ui, n, *on).clicked() { *on ^= true } });
                controls::row(ui, "At", |ui| { controls::named(controls::field(ui, &mut now.time, "05:30", 80.0), "At"); controls::hint(ui, "24 hours, the clock of the house"); });
                controls::switch(ui, &mut now.once, "Only once");
                if now.once { line(ui, "Day", &mut now.date, "2026-01-31") } else { ui.horizontal_wrapped(|ui| for (i, d) in DAYS.iter().enumerate() { if controls::chip(ui, d, now.days[i]).clicked() { now.days[i] ^= true } }); }
                if now.what == "off" { controls::hint(ui, "It stays off until something switches it on: a second timer, or somebody here."); }
            }
            What::Battery { label, at, .. } => {
                controls::hint(ui, label);
                help(ui, "After a power cut the battery lasts longer for what matters, when the rest goes off early.");
                let all = BATTERY.map(|(k, t)| (k.to_string(), t));
                controls::choice(ui, "On battery", at, &all, 0.0);
            }
            What::Sensor { sensor, name, .. } => { controls::hint(ui, &format!("Sensor {sensor}")); line(ui, "New name", name, "Top of the rack") }
            What::Alarm { name, degrees, fahrenheit, .. } => { controls::hint(ui, name); controls::row(ui, "At", |ui| { controls::named(controls::field(ui, degrees, "", 80.0), "At"); ui.label(if *fahrenheit { "°F" } else { "°C" }); }); }
            What::Button { name, .. } => { help(ui, "What the button does stays as it is."); line(ui, "New name", name, "Movie night") }
        }
    }
}
const BATTERY: [(&str, &str); 5] = [("never", "Stays on until the battery is empty"), ("75", "Goes off at 75%"), ("50", "Goes off at 50%"), ("25", "Goes off at 25%"), ("none", "Goes off at once")];
fn line(ui: &mut Ui, label: &str, t: &mut String, hint: &str) { ui.label(label); controls::named(controls::field(ui, t, hint, 0.0), label); }
fn edit(key: &str, what: What) -> Act { Act::Edit(Edit::Power(Form { key: key.into(), what })) }

// ------------------------------------------------------------------- what is read

enum Todo { Care(String), Try(String), Sockets(String) }
/// What is not a change.
pub enum Do { Toggle, Again, Try }
/// Where the page Power leads.
pub enum To { Act(Act), /** What this WattBox does by itself. */ Care(String), /** Tools > Power outlets, for the other makes. */ Tools }
#[derive(Default)]
pub struct Power { jobs: Jobs<Todo>, device: String, open: bool, care: Kept<Care>, tried: Option<Result<Tried, AreaError>>, location: String, sockets: Kept<Sockets>, /** Marked for one restart after the other. */ marked: BTreeSet<(String, i64)>, /** Also the ports that feed nothing. */ all: bool }

impl Power {
    pub fn again(&mut self) { (self.care.again(), self.sockets.again()); self.tried = None }
    pub fn work(&mut self) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            match todo {
                Todo::Care(d) => if self.device == d { self.care.take(r) },
                Todo::Try(d) => if self.device == d { self.tried = Some(r.and_then(super::shapes::read)) },
                Todo::Sockets(l) => if self.location == l { self.sockets.take(r) },
            }
        }
        None
    }
    /// Show the device with this part open.
    pub fn show(&mut self, d: &str) { self.device_is(d); self.open = true }
    fn device_is(&mut self, d: &str) { if self.device != d { (self.device, self.open, self.care, self.tried) = (d.into(), false, Kept::default(), None) } }
    /// Read when somebody opens it: the WattBox is asked for ten things.
    pub fn want_device(&mut self, cx: &Cx, d: &str) {
        self.device_is(d);
        if self.open && let Some(a) = self.care.due(OLD) { self.jobs.start(Todo::Care(d.into()), cx.run("ovrc", "watt_care", super::args(json!({ "device": d }), a))) }
    }
    pub fn act(&mut self, cx: &Cx, what: Do) {
        match what {
            Do::Toggle => self.open ^= true,
            Do::Again => self.care.again(),
            Do::Try => { self.tried = None; self.jobs.start(Todo::Try(self.device.clone()), cx.run("ovrc", "hosts_try", json!({ "device": self.device }))) }
        }
    }

    // --------------------------------------------------------------- one WattBox

    pub fn care_part(&self, ui: &mut Ui, d: &Row, on: bool, wait: &str) -> Option<Act> {
        let mut act = None;
        ui.add_space(6.0);
        if controls::link(ui, if self.open { "Hide what it does by itself" } else { "What it does by itself" }).on_hover_text("Restarts when nothing answers, switching by the clock, its battery, sensors and buttons").clicked() { act = Some(Act::Power(Do::Toggle)) }
        if !self.open { return act }
        let Some(k) = &self.care.now else { if waiting(ui, &self.care, "Asking the WattBox...") { act = Some(Act::Power(Do::Again)) } return act };
        if let Some(e) = &self.care.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let id = &d.id;
        let button = |ui: &mut Ui, icon, t: &str, name: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait), if name.is_empty() { t } else { name }).clicked();
        let back = |ui: &mut Ui, what: &[&str], name: &str| what.iter().find(|w| k.can_go_back.iter().any(|x| x == *w)).filter(|_| button(ui, Icon::Undo, "As before...", &format!("{name} as before..."))).map(|w| ask(id, "power_back", json!({ "device": id, "what": w })));
        let switch = |ui: &mut Ui, was: bool, t: &str| { let mut now = was; ui.add_enabled_ui(on, |ui| controls::switch(ui, &mut now, t)); (now != was).then_some(now) };
        let strong = |ui: &mut Ui, t: &str| { ui.label(RichText::new(t).font(body_medium()).color(colors().strong)); };
        let mut got = |a: Option<Act>| if a.is_some() { act = a };

        if let (Some(hosts), Some(runs)) = (&k.hosts, k.self_restart) {
            ui.add_space(6.0);
            controls::card(ui, "Restarts by itself", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                help(ui, "The WattBox looks whether some addresses answer. When they do not, it takes the power off an outlet for a moment. A hung modem comes back without anybody driving there.");
                if let Some(now) = switch(ui, runs, "Restart outlets by itself") { got(Some(ask(id, "self_restart", json!({ "device": id, "on": now })))) }
                if !runs && k.outlets.iter().any(|o| o.when != "never") { states::note(ui, Icon::Info, "It is off for the whole WattBox, so the rules below do nothing yet.") }
                controls::hint(ui, "What it looks at");
                if hosts.is_empty() { ui.label("No address yet. Add one, then choose the outlet."); }
                for h in hosts {
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &h.name);
                        ui.label(&h.host);
                        if let Some(Ok(t)) = &self.tried && let Some(x) = t.hosts.iter().find(|x| x.name == h.name) { controls::badge(ui, &match (x.answers, x.ms) { (Some(true), Some(ms)) => format!("Answers, {ms:.0} ms"), (Some(true), None) => "Answers".into(), (Some(false), _) => "No answer".into(), _ => "Not known".into() }, if x.answers == Some(true) { colors().ok } else { colors().warn }); }
                        if button(ui, Icon::Edit, "Change...", &format!("Change the address {}...", h.name)) { got(Some(edit(id, What::Host { set: true, was: (h.host.clone(), h.protocol.clone()), name: h.name.clone(), host: h.host.clone(), protocol: h.protocol.clone() }))) }
                        if button(ui, Icon::Remove, "Remove...", &format!("Remove the address {}...", h.name)) { got(Some(ask(id, "self_restart_host", json!({ "device": id, "name": h.name, "remove": true })))) }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    let room = hosts.len() < k.hosts_most;
                    if controls::button_with(ui, Icon::Add, "Add an address...", controls::Tone::Normal, on && room, if on { "The WattBox has no room for more. Remove one first" } else { wait }).clicked() { got(Some(edit(id, What::Host { set: false, was: Default::default(), name: String::new(), host: String::new(), protocol: "TCP".into() }))) }
                    let busy = self.jobs.running(|t| matches!(t, Todo::Try(_)));
                    if !hosts.is_empty() && controls::button_with(ui, Icon::Play, "Do they answer now?", controls::Tone::Normal, !busy, "One moment...").on_hover_text("The WattBox asks each of them once. Nothing is changed").clicked() { got(Some(Act::Power(Do::Try))) }
                    if busy { states::busy(ui) }
                    got(back(ui, &["hosts"], "Addresses"));
                });
                match &self.tried { Some(Ok(t)) => { ui.add(egui::Label::new(&t.says).wrap()); } Some(Err(e)) => states::note(ui, Icon::Warning, &trouble(e).1), None => {} }
                controls::hint(ui, "Which outlet it restarts");
                for o in &k.outlets {
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &o.label());
                        ui.add(egui::Label::new(if o.when == "never" || o.rule.is_empty() { "Never" } else { &o.rule }).wrap());
                        if button(ui, Icon::Edit, "Change...", &format!("When it restarts {}...", o.label())) {
                            let hosts: Vec<(String, bool)> = hosts.iter().map(|h| (h.name.clone(), o.hosts.contains(&h.name))).collect();
                            got(Some(edit(id, What::Rule { outlet: o.outlet, label: o.label(), was: (o.when.clone(), hosts.clone()), when: o.when.clone(), hosts })));
                        }
                    });
                }
                if let Some(t) = &k.times {
                    controls::hint(ui, "How it looks");
                    ui.add(egui::Label::new(&t.says).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, Icon::Edit, "Change how often...", "") { let was = [t.every, t.wait, t.misses, t.tries].map(|n| n.to_string()); got(Some(edit(id, What::Times { now: was.clone(), was }))) }
                        got(back(ui, &["host_times"], "How often"));
                    });
                }
            });
        }
        if let Some(all) = &k.timers {
            ui.add_space(6.0);
            controls::card(ui, "By the clock", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                help(ui, "The WattBox switches at a set time, also when Control4 or the internet is down.");
                let form = |t: Option<&Timer>| Clock {
                    name: t.map_or(String::new(), |t| t.name.clone()), what: t.map_or("restart".into(), |t| t.what.clone()), time: t.map_or(String::new(), |t| t.time.clone()), once: t.is_some_and(|t| t.days.is_empty()),
                    outlets: k.outlets.iter().map(|o| (o.outlet, o.label(), t.is_some_and(|t| t.outlets.contains(&o.outlet)))).collect(), days: std::array::from_fn(|i| t.is_some_and(|t| t.days.contains(&(i + 1)))), date: t.map_or(String::new(), |t| t.date.replace('/', "-")),
                };
                if all.is_empty() { ui.label("No timer yet."); }
                for t in all {
                    ui.horizontal_wrapped(|ui| {
                        let mut now = t.on;
                        ui.add_enabled_ui(on, |ui| controls::switch_named(ui, &mut now, "", &format!("Timer {}", t.name)));
                        if now != t.on { got(Some(ask(id, "timer_set", json!({ "device": id, "timer": t.timer, "on": now })))) }
                        strong(ui, &t.name);
                        if t.network { controls::badge(ui, "The house needs it", colors().info).on_hover_text("It switches something the house needs to stay online"); }
                    });
                    ui.add(egui::Label::new(&t.says).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, Icon::Edit, "Change...", &format!("Change the timer {}...", t.name)) { let was = form(Some(t)); got(Some(edit(id, What::Timer { timer: Some(t.timer), now: was.clone(), was }))) }
                        if button(ui, Icon::Remove, "Remove...", &format!("Remove the timer {}...", t.name)) { got(Some(ask(id, "timer_set", json!({ "device": id, "timer": t.timer, "remove": true })))) }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if controls::button_with(ui, Icon::Add, "Add a timer...", controls::Tone::Normal, on && all.len() < k.timers_most, if on { "The WattBox has no room for more. Remove one first" } else { wait }).clicked() { let was = form(None); got(Some(edit(id, What::Timer { timer: None, now: was.clone(), was }))) }
                    got(back(ui, &["timers"], "Timers"));
                });
            });
        }
        if let Some(b) = &k.battery {
            ui.add_space(6.0);
            controls::card(ui, "On battery", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                help(ui, "What happens to each outlet after a power cut. What goes off early leaves more for the modem and the controller.");
                for o in k.outlets.iter().filter(|o| !o.battery.is_empty()) {
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &o.label());
                        ui.label(BATTERY.iter().find(|b| b.0 == o.battery).map_or(o.battery.as_str(), |b| b.1));
                        if button(ui, Icon::Edit, "Change...", &format!("{} on battery...", o.label())) { got(Some(edit(id, What::Battery { outlet: o.outlet, label: o.label(), was: o.battery.clone(), at: o.battery.clone() }))) }
                    });
                }
                if let Some(t) = b.test && let Some(now) = switch(ui, t, "It tests its battery by itself") { got(Some(ask(id, "battery_change", json!({ "device": id, "test": now })))) }
                if let Some(a) = &b.alarm {
                    if let Some(x) = a.on && let Some(now) = switch(ui, x, "It warns when it runs on battery") { got(Some(ask(id, "battery_alarm", json!({ "device": id, "on": now })))) }
                    if let Some(x) = a.muted && let Some(now) = switch(ui, !x, "The warning makes a sound") { got(Some(ask(id, "battery_alarm", json!({ "device": id, "muted": !now })))) }
                }
                got(back(ui, &["battery", "battery_alarm"], "Battery"));
            });
        }
        if let Some(all) = &k.buttons {
            ui.add_space(6.0);
            controls::card(ui, "Its buttons", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                help(ui, "What the buttons on the WattBox do, for the owner who stands in front of it. You can press them from here too.");
                for b in all {
                    let name = if b.name.is_empty() { &b.button } else { &b.name };
                    ui.horizontal_wrapped(|ui| { strong(ui, name); if b.set && b.network { controls::badge(ui, "The house needs it", colors().info).on_hover_text("It touches something the house needs to stay online"); } });
                    if !b.set { controls::hint(ui, "Does nothing"); continue }
                    ui.add(egui::Label::new(b.does.as_deref().unwrap_or("The program cannot read what it does. Look at OvrC's own page before you press it.")).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, Icon::Play, "Press it...", &format!("Press {name}...")) { got(Some(ask(id, "button_press", json!({ "device": id, "button": b.button })))) }
                        if button(ui, Icon::Edit, "Rename...", &format!("Rename the button {name}...")) { got(Some(edit(id, What::Button { button: b.button.clone(), was: b.name.clone(), name: b.name.clone() }))) }
                        if button(ui, Icon::Remove, "Let it do nothing...", &format!("Let {name} do nothing...")) { got(Some(ask(id, "button_empty", json!({ "device": id, "button": b.button })))) }
                    });
                }
                got(back(ui, &["buttons"], "Buttons"));
                theirs(ui, "What a button does is set on OvrC's own page.", "Set the buttons in OvrC");
            });
        }
        if k.sensors.is_some() || k.alarms.is_some() {
            let f = k.sensors.as_ref().is_some_and(|s| s.units == "F");
            ui.add_space(6.0);
            controls::card(ui, "How warm it is", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                if let Some(s) = &k.sensors {
                    for x in &s.list {
                        ui.horizontal_wrapped(|ui| {
                            strong(ui, &if x.name.is_empty() { format!("Sensor {}", x.sensor) } else { x.name.clone() });
                            ui.label(x.celsius.map_or("Nothing plugged in".into(), |c| degrees(c, f)));
                            if button(ui, Icon::Edit, "Rename...", &format!("Rename sensor {}...", x.sensor)) { got(Some(edit(id, What::Sensor { sensor: x.sensor, was: x.name.clone(), name: x.name.clone() }))) }
                        });
                    }
                    if button(ui, Icon::None, if f { "Show Celsius..." } else { "Show Fahrenheit..." }, "") { got(Some(ask(id, "sensor_change", json!({ "device": id, "units": if f { "C" } else { "F" } })))) }
                }
                if let Some(all) = &k.alarms {
                    controls::hint(ui, "Alarms");
                    if all.is_empty() { ui.label("No alarm yet."); }
                    for a in all {
                        if let Some(was) = a.on && let Some(now) = switch(ui, was, &a.name) { got(Some(ask(id, "alarm_change", json!({ "device": id, "alarm": a.alarm, "on": now })))) }
                        ui.add(egui::Label::new(format!("{}{}", a.celsius.map_or(String::new(), |c| format!("At {}. ", degrees(c, f))), a.does)).wrap());
                        ui.horizontal_wrapped(|ui| {
                            if let Some(c) = a.celsius && button(ui, Icon::Edit, "Degrees...", &format!("The degrees of {}...", a.name)) { let was = format!("{:.1}", shown(c, f)); got(Some(edit(id, What::Alarm { alarm: a.alarm, name: a.name.clone(), degrees: was.clone(), was, fahrenheit: f }))) }
                            if button(ui, Icon::Remove, "Remove...", &format!("Remove the alarm {}...", a.name)) { got(Some(ask(id, "alarm_change", json!({ "device": id, "alarm": a.alarm, "remove": true })))) }
                        });
                    }
                    theirs(ui, "A new alarm is made on OvrC's own page.", "Make an alarm in OvrC");
                }
                ui.horizontal_wrapped(|ui| { got(back(ui, &["sensors"], "Sensors")); got(back(ui, &["alarms"], "Alarms")) });
            });
        }
        ui.add_space(6.0);
        controls::card(ui, "The WattBox itself", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if !k.voltage.is_empty() {
                let all = [("normal", "Normal"), ("wide", "Wide"), ("generator", "For a generator")].map(|(v, t)| (v.to_string(), t));
                let mut now = k.voltage.clone();
                ui.add_enabled_ui(on, |ui| controls::row(ui, "Voltage it lets through", |ui| { let w = ui.available_width().min(160.0); controls::choice(ui, "Voltage it lets through", &mut now, &all, w) }));
                if now != k.voltage { got(Some(ask(id, "voltage_range", json!({ "device": id, "range": now })))) }
                controls::hint(ui, "Outside of it, it protects what is plugged in and can take the power away. A house on a generator needs the last one.");
            }
            if let Some(t) = k.telnet {
                if let Some(now) = switch(ui, t, "Drivers may talk to it in the house (telnet)") { got(Some(ask(id, "local_control", json!({ "device": id, "what": "telnet", "on": now })))) }
                controls::hint(ui, "Leave it on when a Control4 driver switches this WattBox.");
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Its own web page in the house:");
                for (t, x) in [("Open it...", true), ("Close it...", false)] { if button(ui, Icon::None, t, &format!("{} its web page...", if x { "Open" } else { "Close" })) { got(Some(ask(id, "local_control", json!({ "device": id, "what": "page", "on": x })))) } }
            });
            ui.horizontal_wrapped(|ui| { got(back(ui, &["voltage"], "Voltage")); got(back(ui, &["telnet"], "Telnet")) });
        });
        if !k.missing.is_empty() { ui.add_space(4.0); theirs(ui, &format!("OvrC does not show this for this model: {}.", k.missing.join(", ")), "Look in OvrC") }
        act
    }

    // --------------------------------------------------------------- every outlet of the house

    pub fn page_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<To> {
        if self.location != l { (self.location, self.sockets, self.marked, self.all) = (l.into(), Kept::default(), BTreeSet::new(), false) }
        if let Some(a) = self.sockets.due(OLD) { self.jobs.start(Todo::Sockets(l.into()), cx.run("ovrc", "sockets", super::args(json!({ "location": l }), a))) }
        let (mut to, mut again) = (None, false);
        scroll(ui, "ovrc power", |ui| controls::padded(ui, |ui| {
            if let Some((_, s)) = said.filter(|s| s.0 == l) { s.ui(ui); ui.add_space(4.0); }
            help(ui, "Everything here that gives power and can be switched from afar: the outlets of a WattBox, and the ports of a switch or router that feed a camera or an access point.");
            match &self.sockets.now {
                None => again = waiting(ui, &self.sockets, "Asking everything that gives power..."),
                Some(k) => {
                    controls::hint(ui, &k.says);
                    for x in &k.silent { states::note(ui, Icon::Warning, &format!("{}: {}", x.name, x.says)) }
                    let mut boxes: Vec<&str> = vec![];
                    for s in &k.sockets { if !boxes.contains(&s.device.as_str()) { boxes.push(&s.device) } }
                    let quiet = |s: &&Socket| s.kind == "port" && s.on != Some(false) && !s.named && s.plugged.is_empty() && s.watts.unwrap_or(0.0) <= 0.0;
                    let hidden = k.sockets.iter().filter(quiet).count();
                    for b in boxes {
                        let rows: Vec<&Socket> = k.sockets.iter().filter(|s| s.device == b && (self.all || !quiet(s))).collect();
                        let Some(first) = k.sockets.iter().find(|s| s.device == b) else { continue };
                        ui.add_space(8.0);
                        controls::card(ui, &first.device_name, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            if rows.is_empty() { controls::hint(ui, "None of its ports feeds anything right now."); }
                            for s in rows { if let Some(a) = s.ui(ui, l, on, wait, &mut self.marked) { to = Some(To::Act(a)) } }
                            if first.kind != "outlet" { return }
                            let marked: Vec<i64> = self.marked.iter().filter(|m| m.0 == b).map(|m| m.1).collect();
                            ui.horizontal_wrapped(|ui| {
                                if !marked.is_empty() && controls::button_with(ui, Icon::Restart, &format!("Restart the {} marked...", marked.len()), controls::Tone::Normal, on, wait).on_hover_text("One after the other. It stops when one gives no clear answer").clicked() { to = Some(To::Act(ask(l, "outlets_restart", json!({ "device": b, "outlets": marked })))) }
                                if controls::named(controls::button(ui, Icon::Clock, "What it does by itself"), &format!("What {} does by itself", first.device_name)).on_hover_text("Restarts when nothing answers, switching by the clock, and its battery").clicked() { to = Some(To::Care(b.into())) }
                            });
                        });
                    }
                    if hidden > 0 { ui.add_space(4.0); if controls::link(ui, &if self.all { "Hide the ports that feed nothing".to_string() } else { format!("Also the ports that feed nothing ({hidden})") }).clicked() { self.all ^= true } }
                }
            }
            ui.add_space(8.0);
            controls::card(ui, "Outlets of other makes", |ui| {
                help(ui, "OvrC only switches what it knows. The outlets of UniFi, and a WattBox that is not in OvrC, stand under Network, Tools, Power outlets.");
                if controls::button(ui, Icon::Outlet, "Power outlets in Tools").clicked() { to = Some(To::Tools) }
            });
        }));
        if again { self.sockets.again() }
        if matches!(&to, Some(To::Act(Act::Ask { op: "outlets_restart", .. }))) { self.marked.clear() }
        to
    }
}
impl Socket {
    /// It is asked for in the plain way. What the house needs the engine hands to the op that wants its name typed (`gear`).
    fn ui(&self, ui: &mut Ui, l: &str, on: bool, wait: &str, marked: &mut BTreeSet<(String, i64)>) -> Option<Act> {
        let (c, mut act, outlet) = (colors(), None, self.kind == "outlet");
        ui.horizontal_wrapped(|ui| {
            if outlet { Icon::Outlet } else { Icon::Ethernet }.show(ui);
            ui.label(RichText::new(&self.name).font(body_medium()).color(c.strong));
            match self.on { Some(true) => controls::badge(ui, "On", c.ok), Some(false) => controls::badge(ui, if outlet { "Off" } else { "No power" }, c.warn), None => controls::badge(ui, "Not known", c.grey) };
            if let Some(w) = self.watts.filter(|w| *w > 0.0) { controls::hint(ui, &format!("{w:.1} W")); }
            if self.network { controls::badge(ui, "Keeps the house online", c.info).on_hover_text(&self.why_network); }
            if !self.plugged.is_empty() { ui.add(egui::Label::new(things(&self.plugged)).wrap()); }
        });
        ui.horizontal_wrapped(|ui| {
            let name = format!("{} of {}", self.name, self.device_name);
            let b = |ui: &mut Ui, icon, t: &str, can: bool, why: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on && can, if on { why } else { wait }), &format!("{} {name}...", t.trim_end_matches("..."))).clicked();
            if b(ui, Icon::Restart, "Restart...", self.can_restart, &self.why_not_restart) { act = Some(if outlet { ask(l, "outlet_set", json!({ "device": self.device, "outlet": self.at, "do": "restart" })) } else { ask(l, "port_restart", json!({ "device": self.device, "port": self.at })) }) }
            if let Some(was) = self.on && b(ui, Icon::Power, if was { "Power off..." } else { "Power on..." }, self.can_switch, &self.why_not) { act = Some(if outlet { ask(l, "outlet_set", json!({ "device": self.device, "outlet": self.at, "do": if was { "off" } else { "on" } })) } else { ask(l, "port_power", json!({ "device": self.device, "port": self.at, "on": !was })) }) }
            if outlet && self.can_restart && !self.network && let Some(n) = self.at.as_i64() {
                let k = (self.device.clone(), n);
                let mut m = marked.contains(&k);
                if controls::named(ui.checkbox(&mut m, "Mark"), &format!("Mark {name}")).on_hover_text("Mark several, then restart them one after the other").changed() { if m { marked.insert(k); } else { marked.remove(&k); } }
            }
        });
        let why = if !self.why_not.is_empty() { &self.why_not } else { &self.why_not_restart };
        if !why.is_empty() { controls::hint(ui, why); }
        act
    }
}
fn help(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
/// What is only on OvrC's own page, with the way there.
pub fn theirs(ui: &mut Ui, text: &str, button: &str) { controls::hint(ui, text); if controls::link(ui, button).on_hover_text("Opens OvrC in the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE)) } }
/// Nothing is there yet: still reading, or why not. True: try again.
pub fn waiting<T: serde::de::DeserializeOwned>(ui: &mut Ui, k: &Kept<T>, text: &str) -> bool {
    match &k.error {
        Some(e) if !k.busy() => { let (t, x) = trouble(e); states::note(ui, Icon::Warning, &format!("{t}. {x}")); controls::button(ui, Icon::Refresh, "Try again").clicked() }
        _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, text); }); false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn timer(was: &Clock, now: Clock) -> Form { Form { key: "a".into(), what: What::Timer { timer: Some(2), was: was.clone(), now } } }
    #[test]
    fn a_timer_sends_only_what_is_different() {
        let was = Clock { name: "Night".into(), what: "off".into(), outlets: vec![(1, "1 TV".into(), true), (2, "2 Fan".into(), false)], time: "23:30".into(), once: true, days: [false; 7], date: "2025-01-01".into() };
        assert_eq!(timer(&was, was.clone()).why_not().unwrap(), SAME);
        // The day of a timer that ran is over: a new name must not send it again.
        assert_eq!(timer(&was, Clock { name: "Late".into(), ..was.clone() }).call().1, json!({ "device": "a", "timer": 2, "name": "Late" }));
        let mut now = Clock { once: false, ..was.clone() };
        assert_eq!(timer(&was, now.clone()).why_not().unwrap(), "Choose a day");
        now.days[0] = true;
        assert_eq!(timer(&was, now.clone()).call().1, json!({ "device": "a", "timer": 2, "days": [1] }));
        assert!(timer(&was, Clock { time: "24:00".into(), ..now }).why_not().unwrap().contains("05:30"));
    }
    #[test]
    fn degrees_go_out_in_celsius() {
        assert_eq!((celsius("104", true), celsius("40.5", false), celsius("warm", true)), (Some(40.0), Some(40.5), None));
        assert_eq!(degrees(24.5, true), "76.1 °F");
    }
}
