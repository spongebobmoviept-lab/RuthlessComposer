//! The part "Client Services" of a location: who of the customer has the OvrC app and what he sees in it, the buttons with which he restarts things
//! himself, the paid plan of the system, the links kept with the house, and the lights that OvrC can let blink. Whatever mails him, costs money or
//! takes something away wants a name or an address typed: that is the engine's rule, and its words.
use super::entertainment::{Fact, facts, help, strong};
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::newjob_form::is_mail;
use super::power::waiting;
use super::shapes::{Customer, Kept, trouble};
use area::{AreaError, Cx, Jobs, Value, json};
use egui::Ui;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);
const SAME: &str = "Nothing is different yet";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct App { pub known: bool, pub people: Vec<Person>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Person { pub person: String, pub name: String, pub email: String, pub status: String, pub all: Option<bool>, pub cameras: Option<bool>, pub locations: Vec<Named> }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Named { pub id: String, pub name: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Buttons { pub known: bool, pub says: String, pub buttons: Vec<Button>, pub devices: Vec<Able>, pub history: Option<Vec<Pressed>>, pub icons: Vec<String>, pub rests: Vec<i64> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Button { pub button: String, pub name: String, pub icon: String, pub rest: Option<i64>, pub place: Option<i64>, pub steps: Vec<Step> }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Step { pub device: String, pub name: String, #[serde(rename = "do")] pub what: String, pub wait: Option<i64>, pub outlets: Option<Vec<Value>>, pub ports: Option<Vec<Value>> }
/// What a device can do for a button.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Able { pub device: String, pub name: String, pub can: Vec<String> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Pressed { pub at: String, pub says: String, pub who: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Plan { pub plan: Option<Vec<Vec<Fact>>>, pub all: Option<Vec<Vec<Fact>>>, pub old: Option<Vec<Vec<Fact>>>, pub newer: Option<Vec<Vec<Fact>>>, pub plans: Vec<Ready>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Ready { pub plan: String, pub name: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Links { pub links: Vec<Link>, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Link { pub link: String, pub name: String, pub url: String, pub kind: String, pub favorite: bool, pub changed: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Lights { pub known: bool, pub says: String, pub groups: Vec<Group>, pub ready: Option<Vec<Fact>> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Group { pub group: String, pub name: String }

/// OvrC's word for what a button does, in words.
fn word(k: &str) -> String { let t = k.replace('_', " ").to_lowercase().replace("reboot", "restart"); let mut c = t.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()) }
fn icon_word(k: &str) -> &str { match k { "reset" => "Restart", "tv" => "TV", "accesspoint" => "Wi-Fi", k => k } }
fn rest_word(s: i64) -> String { if s == 60 { "1 minute".into() } else { format!("{} minutes", s / 60) } }
/// Which outlets or ports a step needs, by the name of what it does.
fn needs(what: &str) -> Option<&'static str> { let w = what.to_ascii_uppercase(); if w.contains("OUTLET") { Some("outlets") } else if w.contains("PORT") { Some("ports") } else { None } }
fn joined(l: &[Value]) -> String { l.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect::<Vec<_>>().join(", ") }

// ------------------------------------------------------------------- what is filled in

/// What somebody sees in his app: all locations, or only these.
#[derive(Clone, PartialEq)]
pub struct Sees { pub all: bool, pub some: Vec<String>, pub cameras: bool, pub places: Vec<Named> }
impl Sees {
    fn why_not(&self) -> Option<String> { (!self.all && self.some.is_empty()).then(|| "Choose what he sees".into()) }
    fn put(&self, a: &mut Value) { (a["all"], a["cameras"]) = (json!(self.all), json!(self.cameras)); if !self.all { a["locations"] = json!(self.some) } }
    fn ui(&mut self, ui: &mut Ui) {
        controls::switch(ui, &mut self.all, "He sees all locations");
        if !self.all { ui.horizontal_wrapped(|ui| for p in &self.places { let on = self.some.contains(&p.id); if controls::chip(ui, &p.name, on).clicked() { if on { self.some.retain(|s| *s != p.id) } else { self.some.push(p.id.clone()) } } }); }
        controls::switch(ui, &mut self.cameras, "He sees the cameras too");
    }
}
/// One step of a button: what is typed stays text until it goes out.
#[derive(Clone, PartialEq)]
pub struct Do { pub device: String, pub what: String, pub wait: String, pub which: String, /** The outlets or ports as OvrC had them: they go back as they were, and in the same writing. */ pub had: Vec<Value> }
impl Do {
    fn new() -> Do { Do { device: String::new(), what: String::new(), wait: "0".into(), which: String::new(), had: vec![] } }
    fn numbers(&self) -> Option<Vec<Value>> {
        if !self.had.is_empty() && joined(&self.had) == self.which.trim() { return Some(self.had.clone()) }
        let words = self.had.iter().any(Value::is_string);
        let l: Vec<Value> = self.which.split([',', ' ', ';']).filter(|p| !p.is_empty()).map(|p| p.parse::<i64>().ok().map(|n| if words { json!(n.to_string()) } else { json!(n) })).collect::<Option<_>>()?;
        (!l.is_empty()).then_some(l)
    }
}
#[derive(Clone, PartialEq)]
pub struct Form { /** The location or the customer: what became of it stands there. */ pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    Invite { email: String, sees: Sees },
    Reach { person: String, name: String, was: Sees, now: Sees },
    Rename { person: String, was: String, name: String },
    Button { button: String, was: Option<Box<What>>, name: String, icon: String, rest: i64, steps: Vec<Do>, devices: Vec<Able>, icons: Vec<String>, rests: Vec<i64> },
    /// `four`: the plan for Control4 X4.
    Plan { four: bool, plan: String, plans: Vec<(String, String)>, no_assist: bool },
    Link { link: String, was: (String, String), name: String, url: String },
}
impl Form {
    pub fn title(&self) -> &'static str { match &self.what { What::Invite { .. } => "Invite somebody to the OvrC app", What::Reach { .. } => "What he sees in the app", What::Rename { .. } => "His name in the app", What::Button { button, .. } => if button.is_empty() { "A new button for the customer" } else { "Change the button" }, What::Plan { four: true, .. } => "The plan for Control4 X4", What::Plan { .. } => "Move to a newer plan", What::Link { link, .. } => if link.is_empty() { "A new link" } else { "Change the link" } } }
    pub fn why_not(&self) -> Option<String> {
        let name = |t: &str, most: usize| if t.trim().is_empty() { Some("It needs a name".to_string()) } else { (t.trim().chars().count() > most).then(|| format!("A name has at most {most} characters here")) };
        let same = |b: bool| b.then(|| SAME.to_string());
        match &self.what {
            What::Invite { email, sees } => (!is_mail(email)).then(|| "Type his email address".into()).or_else(|| sees.why_not()),
            What::Reach { was, now, .. } => now.why_not().or_else(|| same(was == now)),
            What::Rename { was, name: n, .. } => name(n, 64).or_else(|| same(was == n.trim())),
            What::Button { name: n, steps, was, .. } => name(n, 32)
                .or_else(|| steps.is_empty().then(|| "Add a step: what it restarts".into()))
                .or_else(|| steps.iter().enumerate().find_map(|(i, s)| {
                    if s.device.is_empty() || s.what.is_empty() { return Some(format!("Step {}: choose a device and what it does", i + 1)) }
                    if !s.wait.trim().parse::<i64>().is_ok_and(|w| (0..=600).contains(&w)) { return Some(format!("Step {}: it waits 0 to 600 seconds", i + 1)) }
                    needs(&s.what).filter(|_| s.numbers().is_none()).map(|w| format!("Step {}: which {w}, like 1, 2", i + 1))
                }))
                .or_else(|| same(was.as_deref() == Some(&self.now()))),
            What::Plan { .. } => None,
            What::Link { was, name: n, url, .. } => name(n, 64).or_else(|| { let u = url.trim(); (!(u.starts_with("https://") || u.starts_with("http://")) || u.contains(' ') || u.len() < 12).then(|| "A link starts with https:// and has no spaces".into()) }).or_else(|| same(was.0 == n.trim() && was.1 == url.trim())),
        }
    }
    /// The button as it is filled in, without what it was: to see whether something is different.
    fn now(&self) -> What { let mut w = self.what.clone(); if let What::Button { was, .. } = &mut w { *was = None } w }
    pub fn call(&self) -> (&'static str, Value) {
        let k = &self.key;
        match &self.what {
            What::Invite { email, sees } => { let mut a = json!({ "customer": k, "email": email.trim() }); sees.put(&mut a); ("client_invite", a) }
            What::Reach { person, now, .. } => { let mut a = json!({ "customer": k, "person": person }); now.put(&mut a); ("client_reach", a) }
            What::Rename { person, name, .. } => ("client_change", json!({ "customer": k, "person": person, "name": name.trim() })),
            What::Button { button, name, icon, rest, steps, .. } => {
                let steps: Vec<Value> = steps.iter().map(|s| { let mut a = json!({ "device": s.device, "do": s.what, "wait": s.wait.trim().parse::<i64>().unwrap_or(0) }); if let (Some(w), Some(l)) = (needs(&s.what), s.numbers()) { a[w] = json!(l) } a }).collect();
                let mut a = json!({ "location": k, "name": name.trim(), "icon": icon, "rest": rest, "steps": steps });
                if button.is_empty() { ("button_new", a) } else { a["button"] = json!(button); ("button_change", a) }
            }
            What::Plan { four, plan, no_assist, .. } => { let mut a = json!({ "location": k }); if !plan.is_empty() { a["plan"] = json!(plan) } if !four && *no_assist { a["no_assist"] = json!(true) } (if *four { "plan_four" } else { "plan_new" }, a) }
            What::Link { link, was, name, url } => {
                let mut a = json!({ "location": k });
                if !link.is_empty() { a["link"] = json!(link) }
                if link.is_empty() || was.0 != name.trim() { a["name"] = json!(name.trim()) }
                if link.is_empty() || was.1 != url.trim() { a["url"] = json!(url.trim()) }
                ("house_link_set", a)
            }
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        let name = |ui: &mut Ui, t: &mut String| { ui.label("Name"); controls::named(controls::start_here(controls::field(ui, t, "", 0.0)), "Name"); };
        match &mut self.what {
            What::Invite { email, sees } => {
                help(ui, "OvrC mails him how to get the app. In it he sees whether his house is online, and the buttons you give him.");
                ui.label("His email");
                controls::named(controls::start_here(controls::field(ui, email, "name@example.com", 0.0)), "His email");
                sees.ui(ui);
            }
            What::Reach { name, now, .. } => { strong(ui, name); now.ui(ui) }
            What::Rename { name: n, .. } => name(ui, n),
            What::Button { name: n, icon, rest, steps, devices, icons, rests, .. } => {
                help(ui, "The customer presses it in his OvrC app, and the steps happen one after the other. Like: \"TV is stuck\" restarts the outlet of the TV.");
                name(ui, n);
                let mut all: Vec<(String, &str)> = icons.iter().map(|i| (i.clone(), icon_word(i))).collect();
                let own = icon.clone();
                if !icons.contains(icon) { all.push((own.clone(), "As it is")) }
                controls::row(ui, "Picture", |ui| controls::choice(ui, "Picture", icon, &all, 140.0));
                let all: Vec<(i64, String)> = rests.iter().map(|r| (*r, rest_word(*r))).collect();
                let all: Vec<(i64, &str)> = all.iter().map(|r| (r.0, r.1.as_str())).collect();
                controls::row(ui, "He can press it again after", |ui| controls::choice(ui, "He can press it again after", rest, &all, 140.0));
                let mut gone = None;
                for (i, s) in steps.iter_mut().enumerate() {
                    let i = i + 1;
                    controls::card(ui, "", |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal_wrapped(|ui| { strong(ui, &format!("Step {i}")); if controls::icon_button(ui, Icon::Delete, &format!("Take away step {i}")).clicked() { gone = Some(i - 1) } });
                        let mut all: Vec<(String, &str)> = devices.iter().map(|d| (d.device.clone(), if d.name.is_empty() { "A device without a name" } else { &d.name })).collect();
                        if !devices.iter().any(|d| d.device == s.device) { all.push((s.device.clone(), if s.device.is_empty() { "Choose" } else { "A device that is not here now" })) }
                        if controls::row(ui, "Device", |ui| controls::choice(ui, &format!("Device of step {i}"), &mut s.device, &all, 220.0)) { s.what = devices.iter().find(|d| d.device == s.device).and_then(|d| d.can.first()).cloned().unwrap_or_default(); s.which.clear(); s.had.clear() }
                        let mut can: Vec<(String, String)> = devices.iter().find(|d| d.device == s.device).into_iter().flat_map(|d| &d.can).map(|c| (c.clone(), word(c))).collect();
                        if !can.iter().any(|c| c.0 == s.what) { can.push((s.what.clone(), if s.what.is_empty() { "Choose".into() } else { word(&s.what) })) }
                        let can: Vec<(String, &str)> = can.iter().map(|c| (c.0.clone(), c.1.as_str())).collect();
                        controls::row(ui, "What it does", |ui| controls::choice(ui, &format!("What step {i} does"), &mut s.what, &can, 220.0));
                        if let Some(w) = needs(&s.what) { let label = if w == "outlets" { "Outlets" } else { "Ports" }; controls::row(ui, label, |ui| controls::named(controls::field(ui, &mut s.which, "1, 2", 110.0), &format!("{label} of step {i}"))); }
                        controls::row(ui, "Seconds to wait", |ui| controls::named(controls::field(ui, &mut s.wait, "0", 70.0), &format!("Seconds to wait at step {i}")));
                    });
                }
                if let Some(i) = gone { steps.remove(i); }
                if controls::button_with(ui, Icon::Add, "Add a step", controls::Tone::Normal, steps.len() < 5 && !devices.is_empty(), if devices.is_empty() { "OvrC names no device here that a button can restart" } else { "A button has at most 5 steps" }).clicked() { steps.push(Do::new()) }
            }
            What::Plan { four, plan, plans, no_assist } => {
                states::note(ui, Icon::Warning, "It can cost the customer or you money, every month. OvrC does not say here how much.");
                help(ui, "OvrC writes to the customer, and he chooses. What you choose here is already ticked for him.");
                let all: Vec<(String, &str)> = [(String::new(), "Nothing")].into_iter().chain(plans.iter().map(|p| (p.0.clone(), p.1.as_str()))).collect();
                controls::row(ui, "Already ticked", |ui| controls::choice(ui, "Already ticked", plan, &all, 180.0));
                if !*four { controls::switch(ui, no_assist, "Do not offer him Assist"); }
            }
            What::Link { name: n, url, .. } => {
                help(ui, "It leads to something that lies somewhere else: a drawing, a folder with photos, a manual. OvrC keeps only the link.");
                name(ui, n);
                ui.label("Address");
                controls::named(controls::field(ui, url, "https://", 0.0), "Address of the link");
            }
        }
    }
}

// ------------------------------------------------------------------- what is read

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Part { #[default] App, Buttons, Plan, Links, Lights }
const PARTS: [(Part, &str); 5] = [(Part::App, "His app"), (Part::Buttons, "Buttons"), (Part::Plan, "Plan"), (Part::Links, "Links"), (Part::Lights, "Lights")];
enum Todo { App(String), Buttons(String), Plan(String), Links(String), Lights(String) }
#[derive(Default)]
pub struct Services { jobs: Jobs<Todo>, location: String, customer: String, part: Part, app: Kept<App>, buttons: Kept<Buttons>, plan: Kept<Plan>, links: Kept<Links>, lights: Kept<Lights> }

impl Services {
    pub fn again(&mut self) { (self.app.again(), self.buttons.again(), self.plan.again(), self.links.again(), self.lights.again()); }
    pub fn work(&mut self) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            match todo {
                Todo::App(c) => if self.customer == c { self.app.take(r) },
                Todo::Buttons(l) => if self.location == l { self.buttons.take(r) },
                Todo::Plan(l) => if self.location == l { self.plan.take(r) },
                Todo::Links(l) => if self.location == l { self.links.take(r) },
                Todo::Lights(l) => if self.location == l { self.lights.take(r) },
            }
        }
        None
    }
    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, c: &Customer, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<Act> {
        if self.location != l { *self = Services { location: l.into(), customer: c.id.clone(), part: self.part, ..Default::default() } }
        let of = |a| super::args(json!({ "location": l }), a);
        match self.part {
            Part::App => if let Some(a) = self.app.due(OLD) { self.jobs.start(Todo::App(c.id.clone()), cx.run("ovrc", "client", super::args(json!({ "customer": c.id }), a))) },
            Part::Buttons => if let Some(a) = self.buttons.due(OLD) { self.jobs.start(Todo::Buttons(l.into()), cx.run("ovrc", "client_page", of(a))) },
            Part::Plan => if let Some(a) = self.plan.due(OLD) { self.jobs.start(Todo::Plan(l.into()), cx.run("ovrc", "plan", of(a))) },
            Part::Links => if let Some(a) = self.links.due(OLD) { self.jobs.start(Todo::Links(l.into()), cx.run("ovrc", "house_links", of(a))) },
            Part::Lights => if let Some(a) = self.lights.due(OLD) { self.jobs.start(Todo::Lights(l.into()), cx.run("ovrc", "bulbs", of(a))) },
        }
        let (mut act, part) = (None, self.part);
        let mut show = part;
        scroll(ui, &format!("ovrc client {part:?}"), |ui| controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal_wrapped(|ui| for (p, t) in PARTS { if controls::chip(ui, t, p == part).clicked() { show = p } });
            if let Some((_, s)) = said.filter(|s| s.0 == l || s.0 == c.id) { s.ui(ui); ui.add_space(4.0); }
            let b = Bar { l, c: &c.id, on, wait };
            act = match part { Part::App => self.app_ui(ui, c, b), Part::Buttons => self.buttons_ui(ui, b), Part::Plan => self.plan_ui(ui, b), Part::Links => self.links_ui(ui, b), Part::Lights => self.lights_ui(ui, b) };
        }));
        self.part = show;
        act
    }

    fn app_ui(&mut self, ui: &mut Ui, c: &Customer, b: Bar) -> Option<Act> {
        help(ui, "With the OvrC app the customer sees whether his house is online, and restarts what is stuck with the buttons you give him.");
        let Some(k) = &self.app.now else { if waiting(ui, &self.app, "Asking who has the app...") { self.app.again() } return None };
        if let Some(e) = &self.app.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let mut act = None;
        let places: Vec<Named> = c.locations.iter().map(|l| Named { id: l.id.clone(), name: l.name.clone() }).collect();
        controls::hint(ui, &k.says);
        ui.horizontal_wrapped(|ui| {
            if b.button(ui, Icon::Email, "Invite somebody...", "", "OvrC mails him. You type the address once more before it goes out") { act = b.edit(b.c, What::Invite { email: String::new(), sees: Sees { all: true, some: vec![], cameras: false, places: places.clone() } }) }
            if b.button(ui, Icon::Eye, "Show the buttons...", "", "He sees the buttons you made for him") { act = Some(ask(b.c, "client_buttons", json!({ "customer": b.c, "on": true }))) }
            if b.button(ui, Icon::Hidden, "Hide the buttons...", "", "They are kept, he only does not see them") { act = Some(ask(b.c, "client_buttons", json!({ "customer": b.c, "on": false }))) }
        });
        for p in &k.people {
            let who = if p.name.is_empty() { &p.email } else { &p.name };
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let closed = p.status.eq_ignore_ascii_case("DISABLED");
                ui.horizontal_wrapped(|ui| {
                    strong(ui, who);
                    if *who != p.email { controls::hint(ui, &p.email); }
                    if p.status.eq_ignore_ascii_case("INVITED") { controls::badge(ui, "Invited, not in yet", colors().info); } else if closed { controls::badge(ui, "Closed", colors().grey); }
                });
                let sees = if p.all == Some(true) { "Sees all locations".to_string() } else if p.locations.is_empty() { "OvrC does not say what he sees".into() } else { format!("Sees {}", p.locations.iter().map(|l| if l.name.is_empty() { "a location that is gone" } else { &l.name }).collect::<Vec<_>>().join(", ")) };
                controls::hint(ui, &format!("{sees}{}", match p.cameras { Some(true) => ", with the cameras", Some(false) => ", without the cameras", None => "" }));
                ui.horizontal_wrapped(|ui| {
                    let him = || json!({ "customer": b.c, "person": p.person });
                    if b.button(ui, Icon::Eye, "What he sees...", who, "") { let was = Sees { all: p.all == Some(true), some: p.locations.iter().map(|l| l.id.clone()).collect(), cameras: p.cameras == Some(true), places: places.clone() }; act = b.edit(b.c, What::Reach { person: p.person.clone(), name: who.clone(), now: was.clone(), was }) }
                    if b.button(ui, Icon::Edit, "Rename...", who, "") { act = b.edit(b.c, What::Rename { person: p.person.clone(), was: p.name.clone(), name: p.name.clone() }) }
                    if b.button(ui, if closed { Icon::Unlock } else { Icon::Lock }, if closed { "Open it again..." } else { "Close it for now..." }, who, "He stays on the list, and his app does not open the house") { let mut a = him(); a["on"] = json!(closed); act = Some(ask(b.c, "client_change", a)) }
                    if p.status.eq_ignore_ascii_case("INVITED") && b.button(ui, Icon::Email, "Send the mail again...", who, "") { act = Some(ask(b.c, "client_invite_again", him())) }
                    if b.button(ui, Icon::Delete, "Take it away...", who, "He is out at once") { act = Some(ask(b.c, "client_delete", him())) }
                });
            });
        }
        ui.add_space(6.0);
        controls::hint(ui, "He may ask you what OvrC keeps about him.");
        if b.button(ui, Icon::Export, "Ask OvrC for all his data...", "", "It wants his name typed") { act = Some(ask(b.c, "customer_data", json!({ "customer": b.c }))) }
        act
    }

    fn buttons_ui(&mut self, ui: &mut Ui, b: Bar) -> Option<Act> {
        help(ui, "Buttons in the customer's OvrC app. When something is stuck he presses one, and does not have to call you.");
        let Some(k) = &self.buttons.now else { if waiting(ui, &self.buttons, "Reading the buttons...") { self.buttons.again() } return None };
        if let Some(e) = &self.buttons.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let mut act = None;
        controls::hint(ui, &k.says);
        let form = |button: String, name: String, icon: String, rest: i64, steps: Vec<Do>| What::Button { button, was: None, name, icon, rest, steps, devices: k.devices.clone(), icons: k.icons.clone(), rests: k.rests.clone() };
        if k.known && b.button(ui, Icon::Add, "New button...", "", "") { act = b.edit(b.l, form(String::new(), String::new(), k.icons.first().cloned().unwrap_or_default(), k.rests.first().copied().unwrap_or(60), vec![Do::new()])) }
        for (i, x) in k.buttons.iter().enumerate() {
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                strong(ui, &x.name);
                for (n, s) in x.steps.iter().enumerate() {
                    let which = [("outlets", &s.outlets), ("ports", &s.ports)].iter().filter_map(|(w, l)| l.as_ref().filter(|l| !l.is_empty()).map(|l| format!(" ({} {})", if l.len() == 1 { w.trim_end_matches('s') } else { w }, joined(l)))).collect::<String>();
                    controls::hint(ui, &format!("{}. {}{}{which}{}", n + 1, if s.name.is_empty() { String::new() } else { format!("{}: ", s.name) }, word(&s.what), s.wait.filter(|w| *w > 0).map_or(String::new(), |w| format!(", then {w} seconds of waiting"))));
                }
                if let Some(r) = x.rest { controls::hint(ui, &format!("He can press it again after {}.", rest_word(r))); }
                ui.horizontal_wrapped(|ui| {
                    let it = || json!({ "location": b.l, "button": x.button });
                    if b.button(ui, Icon::Edit, "Change...", &x.name, "") {
                        let steps = x.steps.iter().map(|s| { let had = s.outlets.clone().or(s.ports.clone()).unwrap_or_default(); Do { device: s.device.clone(), what: s.what.clone(), wait: s.wait.unwrap_or(0).to_string(), which: joined(&had), had } }).collect();
                        let mut w = form(x.button.clone(), x.name.clone(), x.icon.clone(), x.rest.unwrap_or(60), steps);
                        let same = Box::new(w.clone());
                        if let What::Button { was, .. } = &mut w { *was = Some(same) }
                        act = b.edit(b.l, w);
                    }
                    if b.button(ui, Icon::Play, "Press it now...", &x.name, "It restarts things for real") { act = Some(ask(b.l, "button_run", it())) }
                    if i > 0 && b.button(ui, Icon::Up, "Further up...", &x.name, "") { let mut a = it(); a["place"] = json!(i - 1); act = Some(ask(b.l, "button_place", a)) }
                    if b.button(ui, Icon::Delete, "Delete...", &x.name, "") { act = Some(ask(b.l, "button_delete", it())) }
                });
            });
        }
        if let Some(h) = &k.history {
            ui.add_space(6.0);
            controls::heading(ui, "What was pressed");
            if h.is_empty() { controls::hint(ui, "Nothing yet."); }
            for x in h { controls::hint(ui, &[moment(&x.at).as_str(), &x.who, &x.says].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")); }
        }
        act
    }

    fn plan_ui(&mut self, ui: &mut Ui, b: Bar) -> Option<Act> {
        help(ui, "What the customer pays for with this system: Connect, Assist or Premium.");
        let Some(k) = &self.plan.now else { if waiting(ui, &self.plan, "Reading the plan...") { self.plan.again() } return None };
        if let Some(e) = &self.plan.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        controls::hint(ui, &k.says);
        for (t, all) in [("The plan now", &k.plan), ("All plans of this house", &k.all), ("An old plan", &k.old), ("The move to a newer plan", &k.newer)] {
            for r in all.iter().flatten().filter(|r| !r.is_empty()) { controls::card(ui, t, |ui| facts(ui, r)); }
        }
        let mut act = None;
        let plans: Vec<(String, String)> = k.plans.iter().map(|p| (p.plan.clone(), p.name.clone())).collect();
        ui.horizontal_wrapped(|ui| {
            for (four, t) in [(false, "Move to a newer plan..."), (true, "The plan for Control4 X4...")] { if b.button(ui, Icon::Up, t, "", "It can cost money, and it wants the name of the house typed") { act = b.edit(b.l, What::Plan { four, plan: String::new(), plans: plans.clone(), no_assist: false }) } }
            if k.newer.as_ref().is_some_and(|n| n.iter().any(|r| !r.is_empty())) && b.button(ui, Icon::Email, "Send him the mail again...", "", "") { act = Some(ask(b.l, "plan_mail_again", json!({ "location": b.l }))) }
        });
        super::power::theirs(ui, "What a plan costs, and buying one, is on OvrC's own page: the house, its plan.", "Open OvrC");
        act
    }

    fn links_ui(&mut self, ui: &mut Ui, b: Bar) -> Option<Act> {
        help(ui, "Links that everybody of your company finds at this house: drawings, photos, manuals.");
        let Some(k) = &self.links.now else { if waiting(ui, &self.links, "Reading the links...") { self.links.again() } return None };
        if let Some(e) = &self.links.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let mut act = None;
        controls::hint(ui, &k.says);
        if b.button(ui, Icon::Add, "New link...", "", "") { act = b.edit(b.l, What::Link { link: String::new(), was: Default::default(), name: String::new(), url: "https://".into() }) }
        for x in &k.links {
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                strong(ui, &x.name);
                controls::hint(ui, &x.url);
                ui.horizontal_wrapped(|ui| {
                    let good = x.url.starts_with("https://") || x.url.starts_with("http://");
                    if controls::named(controls::button_with(ui, Icon::Jump, "Open", controls::Tone::Normal, good, "This is no web address"), &format!("Open {}", x.name)).on_hover_text("In the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&x.url)) }
                    if controls::named(controls::button(ui, Icon::Copy, "Copy"), &format!("Copy {}", x.name)).clicked() { super::copy(ui, &x.url) }
                    let it = || json!({ "location": b.l, "link": x.link });
                    if b.button(ui, Icon::Star, if x.favorite { "Not at the top..." } else { "To the top..." }, &x.name, "OvrC shows its favorites first") { let mut a = it(); a["favorite"] = json!(!x.favorite); act = Some(ask(b.l, "house_link_set", a)) }
                    if b.button(ui, Icon::Edit, "Change...", &x.name, "") { act = b.edit(b.l, What::Link { link: x.link.clone(), was: (x.name.clone(), x.url.clone()), name: x.name.clone(), url: x.url.clone() }) }
                    if b.button(ui, Icon::Delete, "Delete...", &x.name, "What it leads to stays where it is") { act = Some(ask(b.l, "house_link_delete", it())) }
                });
            });
        }
        act
    }

    fn lights_ui(&mut self, ui: &mut Ui, b: Bar) -> Option<Act> {
        help(ui, "Light bulbs that OvrC knows here. Let a group blink to see which room it is.");
        let Some(k) = &self.lights.now else { if waiting(ui, &self.lights, "Looking for light bulbs...") { self.lights.again() } return None };
        if let Some(e) = &self.lights.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let mut act = None;
        controls::hint(ui, &k.says);
        for g in &k.groups { ui.horizontal_wrapped(|ui| { Icon::Light.show_with(ui, 16.0, Icon::Light.hue()); strong(ui, if g.name.is_empty() { "A group without a name" } else { &g.name }); if b.button(ui, Icon::Light, "Blink...", &g.name, "For 40 seconds") { act = Some(ask(b.l, "bulb_flash", json!({ "location": b.l, "group": g.group }))) } }); }
        if let Some(r) = k.ready.as_ref().filter(|r| !r.is_empty()) { controls::card(ui, "What OvrC says about them", |ui| facts(ui, r)); }
        super::power::theirs(ui, "Adding bulbs, making groups and rooms for them is on OvrC's own page.", "Open OvrC");
        act
    }
}
fn moment(t: &str) -> String { chrono::DateTime::parse_from_rfc3339(t).map_or_else(|_| t.to_string(), |d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()) }

/// What every button of this part needs to know.
#[derive(Clone, Copy)]
struct Bar<'a> { l: &'a str, c: &'a str, on: bool, wait: &'a str }
impl Bar<'_> {
    /// `of`: what it is about, for the ones there are several of.
    fn button(&self, ui: &mut Ui, icon: Icon, text: &str, of: &str, tip: &str) -> bool {
        let r = controls::button_with(ui, icon, text, controls::Tone::Normal, self.on, self.wait);
        let r = if of.is_empty() { r } else { controls::named(r, &format!("{} {of}...", text.trim_end_matches("..."))) };
        if tip.is_empty() { r } else { r.on_hover_text(tip) }.clicked()
    }
    fn edit(&self, key: &str, what: What) -> Option<Act> { Some(Act::Edit(Edit::Client(Form { key: key.into(), what }))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn step(what: &str, which: &str) -> Do { Do { device: "d".into(), what: what.into(), wait: "0".into(), which: which.into(), had: vec![] } }
    fn button(steps: Vec<Do>) -> Form { Form { key: "l".into(), what: What::Button { button: String::new(), was: None, name: "TV is stuck".into(), icon: "tv".into(), rest: 60, steps, devices: vec![], icons: vec![], rests: vec![] } } }
    #[test]
    fn a_step_says_which_outlets_it_means() {
        assert!(button(vec![step("REBOOT_OUTLET", "")]).why_not().unwrap().contains("which outlets"));
        assert!(button(vec![step("REBOOT_OUTLET", "one")]).why_not().is_some());
        assert_eq!(button(vec![step("REBOOT_OUTLET", "1, 3")]).call().1["steps"], json!([{ "device": "d", "do": "REBOOT_OUTLET", "wait": 0, "outlets": [1, 3] }]));
        assert!(button(vec![step("REBOOT", "")]).why_not().is_none(), "a whole device has no numbers");
        let had = |which: &str| button(vec![Do { had: vec![json!("1"), json!("2")], ..step("REBOOT_OUTLET", which) }]).call().1["steps"][0]["outlets"].clone();
        assert_eq!((had("1, 2"), had("1, 4")), (json!(["1", "2"]), json!(["1", "4"])), "in OvrC's own writing");
    }
    #[test]
    fn whoever_sees_nothing_is_not_invited() {
        let mut f = Form { key: "c".into(), what: What::Invite { email: "reed@example.invalid".into(), sees: Sees { all: false, some: vec![], cameras: false, places: vec![] } } };
        assert_eq!(f.why_not().as_deref(), Some("Choose what he sees"));
        if let What::Invite { sees, .. } = &mut f.what { sees.some.push("aa01".into()) }
        assert_eq!(f.call().1, json!({ "customer": "c", "email": "reed@example.invalid", "all": false, "cameras": false, "locations": ["aa01"] }));
    }
    #[test]
    fn a_link_is_an_address() {
        let f = |url: &str| Form { key: "l".into(), what: What::Link { link: "1".into(), was: ("Rack".into(), "https://a.invalid/x".into()), name: "Rack".into(), url: url.into() } }.why_not();
        assert!(f("a.invalid/x").is_some() && f("https://a.invalid/x").is_some_and(|t| t == SAME) && f("https://a.invalid/y").is_none());
    }
}
