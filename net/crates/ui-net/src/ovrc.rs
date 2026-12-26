//! What the tab OvrC shows (`ovrc_tab.rs` puts it into the program): the customers of the dealer, their locations and the devices in them, from anywhere. It
//! restarts a device, switches an outlet and registers a controller, each after a question that the
//! engine writes, and to which only a click here says yes: an AI can ask, and never answer. The plan is
//! OVRC.md, section 8.
//!
//! `shapes.rs` has the answers of the engine, `sign.rs` the sign-in, `register.rs` the window
//! "Register this controller", `takeover.rs` the job "Take over a system", `newjob.rs` the guided job "New customer...", `back.rs` the road back on the card of a
//! controller, `entertainment.rs`, `client.rs` and `own.rs` sound and pictures, what the customer has in his app, and "You and your company", `care.rs` what a customer and a location are: the page of a customer, "Location Settings", changing and deleting. `newjob_ask.rs` the questions of those three, `sure.rs` the question that wants a name typed.
mod back;
mod beside;
mod cameras;
mod care;
mod client;
mod control;
mod draw;
mod entertainment;
#[cfg(any(test, feature = "ovrc-stand-in"))]
mod fit;
mod fits;
mod gear;
mod known;
mod network;
mod newjob;
pub(crate) mod newjob_ask;
mod newjob_form;
mod own;
mod power;
mod register;
mod saving;
mod shapes;
mod sign;
mod sure;
mod takeover;
mod updates;
mod wifi;

use crate::Go;
use crate::list::ago;
use crate::room::{self, Chip, chips, line, scaled};
use crate::rows::Rows;
use area::{AreaError, Cx, Jobs, Msg, Value, json};
use egui::{Align, Layout, RichText, Stroke, Ui, vec2};
use kit::theme::{body, body_medium, mono, semibold, small};
use kit::{Ask, Column, Icon, Node, Size, Table, Tree, colors, controls, menu, pane, scroll, sizes, split, states, tabs, tree};
use register::{Out, Register};
use shapes::*;
use std::collections::HashMap;
use sure::Sure;
use std::time::{Duration, Instant};

/// How old an answer may be before it is read again, and only while it is on screen.
const CUSTOMERS: Duration = Duration::from_secs(30 * 60);
const LIST: Duration = Duration::from_secs(60);
const ONE: Duration = Duration::from_secs(20);
const OUTLETS: Duration = Duration::from_secs(30);
/// How the sign-in is, and what an AI asks. The engine knows it: OvrC is not asked.
const STATE: Duration = Duration::from_secs(2);
/// So long a restart is followed.
const BACK: Duration = Duration::from_secs(5 * 60);

const NAME: Column = Column::new("name", "Name", 170.0).grow();
const KIND: Column = Column::new("kind", "Kind", 104.0);
const ADDRESS: Column = Column::new("address", "Address", 112.0);
const STATUS: Column = Column::new("status", "Status", 100.0);
const COLUMNS: &[&[Column]] = &[
    &[NAME, KIND, Column::new("model", "Model", 130.0), ADDRESS, Column::new("firmware", "Firmware", 110.0), STATUS, Column::new("room", "Room", 120.0), Column::new("project", "In the project", 170.0)],
    &[NAME, KIND, Column::new("model", "Model", 130.0), ADDRESS, Column::new("firmware", "Firmware", 110.0), STATUS, Column::new("room", "Room", 120.0)],
    &[NAME, KIND, Column::new("model", "Model", 130.0), ADDRESS, STATUS], &[NAME, KIND, ADDRESS, STATUS], &[NAME, KIND, STATUS], &[Column::new("name", "Name", 130.0).grow(), STATUS],
];
/// Everything that is searched, also without a column.
const FACTS: &[&str] = &["name", "kind", "model", "brand", "address", "firmware", "status", "room", "mac", "project"];
const NOTES: &[&[Column]] = {
    const WHO: Column = Column::new("name", "Device", 150.0).grow().unsorted();
    const DOWN: Column = Column::new("down", "No answer since", 134.0).unsorted();
    const UP: Column = Column::new("up", "Back", 134.0).unsorted();
    &[&[WHO, DOWN, UP, Column::new("times", "Times", 56.0).right().unsorted(), Column::new("message", "What OvrC says", 200.0).grow().unsorted()], &[WHO, DOWN, UP], &[WHO, UP]]
};

/// Something that is sent only after a question.
#[derive(Clone)]
enum Change { Restart { device: String, name: String }, Outlet { device: String, outlet: Value, name: String, what: &'static str, /** Keeps the house online: the op for a person only. */ network: bool } }
impl Change {
    fn call(&self) -> (&'static str, Value) { match self { Change::Restart { device, .. } => ("restart", json!({ "device": device })), Change::Outlet { device, outlet, what, network, .. } => (if *network && *what != "on" { "outlet_network" } else { "outlet_set" }, json!({ "device": device, "outlet": outlet, "do": what })) } }
    fn device(&self) -> &str { match self { Change::Restart { device, .. } | Change::Outlet { device, .. } => device } }
    /// What a question of the engine is about, whoever asked it.
    fn of(q: &Value) -> Option<Change> {
        let (device, name) = (s(q, "device").to_string(), s(q, "name").to_string());
        let what = match s(q, "do") { "on" => "on", "off" => "off", _ => "restart" };
        match s(q, "op") { "restart" => Some(Change::Restart { device, name }), "outlet_set" | "outlet_network" => Some(Change::Outlet { device, outlet: q["outlet"].clone(), name, what, network: s(q, "op") == "outlet_network" }), _ => None }
    }
    /// The question, with the sentence and the warnings of the engine as they are.
    fn ask(self, d: &Value) -> (String, Question) {
        let mut text = s(d, "says").to_string();
        for w in d["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str) { if !text.contains(w) { text += &format!("\n\n{w}") } }
        let (title, does, danger) = match &self {
            Change::Restart { name, .. } => { text += "\n\nOvrC calls this a reset. It is only a restart: nothing on the device is erased."; (format!("Restart {name}?"), "Restart", true) }
            Change::Outlet { name, what: "on", .. } => (format!("Switch on {name}?"), "Switch on", false),
            Change::Outlet { name, what: "off", .. } => (format!("Switch off {name}?"), "Switch off", true),
            Change::Outlet { name, .. } => (format!("Restart {name}?"), "Restart", true),
        };
        let ask = s(d, "ask").to_string();
        let about = (self, ask.clone());
        (ask, match s(d, "type") {
            "" => Question::Ask(if danger { Ask::danger(title, text, does, about) } else { Ask::new(title, text, does, about) }),
            name => Question::Type(Sure { title, text, yes: does, name: name.into(), typed: String::new(), about }),
        })
    }
}
/// One device with what is read about it alone.
#[derive(Default)]
struct Sheet { device: Option<String>, one: Kept<One>, outlets: Kept<Outlets> }
impl Sheet {
    fn show(&mut self, device: Option<String>) { if self.device != device { *self = Sheet { device, ..Default::default() } } }
    fn anew(&mut self) { (self.one.anew(), self.outlets.anew()); }
    fn again(&mut self) { (self.one.again(), self.outlets.again()); }
}
/// For the device that is open on the Network page: the devices of the house of the open project, and the one of them that it is.
#[derive(Default)]
struct Near { location: String, devices: Kept<Devices>, sheet: Sheet }
enum Question { Ask(Ask<(Change, String)>), Type(Sure<(Change, String)>) }
enum Todo { /** With the number of `signed`: an answer from before is of no use. */ Status(u32), SignOut, Customers, House, Devices(String), Controllers(String), Account(String), Handing(String), Notes(String), One(String), Outlets(String), /** The devices of the house, for the Network page. */ Near(String), Follow(String), /** Asks what would happen. Nothing is sent by it. */ Ask(Change), /** The person said yes. */ Do(Change), /** The person said no: the question is over. */ No }

/// The location on screen.
#[derive(Clone, Default, PartialEq)]
struct Place { customer: String, id: String, name: String, address: String }
/// The parts of a location, in OvrC's order and with its words. Only what holds something: a part that comes later gets its place here.
#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { #[default] Devices, Overview, Updates, Network, Wifi, Power, Cameras, Entertainment, Control, Client, Notes, Settings }
#[derive(Clone, Copy, PartialEq, Default)]
enum Show { #[default] All, Gone, Limited }
/// A device that was told to restart.
struct Follow { id: String, name: String, since: Instant, next: Instant, gone: bool }
#[derive(PartialEq, Debug)]
enum Seen { Wait, Back, Late }
impl Follow {
    /// It counts as back when it was gone and answers again.
    fn see(&mut self, state: &str, waited: Duration) -> Seen {
        self.gone |= state == "offline";
        if self.gone && state == "online" { Seen::Back } else if waited >= BACK { Seen::Late } else { Seen::Wait }
    }
}

/// What the section wants to do with the house of the open project, once it was found.
#[derive(Clone, Copy, PartialEq)]
enum Wish { Open, Register, TakeOver, /** Its part Control. */ Control }

/// The tab OvrC and the Network page have one between them, so that they never say two things.
pub type Shared = std::rc::Rc<std::cell::RefCell<Ovrc>>;
#[derive(Default)]
pub struct Ovrc {
    jobs: Jobs<Todo>,
    status: Kept<Status>,
    /// Whose customers these are. Another account has others.
    who: String,
    sign: sign::Sign,
    customers: Kept<Customers>,
    find: String,
    tree: Tree,
    nodes: Vec<Node>,
    /// Which customer, and which of its locations, a row stands for.
    at: HashMap<i64, (usize, Option<usize>)>,
    /// The project that is open, and where OvrC has it.
    project: String,
    house: Kept<House>,
    /// "Find this house" goes through all locations, until it is found or stopped.
    looking: bool,
    /// It went through all of them, and none has it.
    nowhere: bool,
    /// Its devices in the open project and in the scan.
    beside: known::Beside,
    wish: Option<Wish>,
    place: Option<Place>,
    /// A customer with several locations, or with none: his own page is open, and no location.
    customer: Option<String>,
    /// The program opened it and not the person.
    by_itself: bool,
    /// It did that for this project already: who goes back to the customers stays there.
    shown: bool,
    tab: Tab,
    /// "You and your company" is open in place of the customers.
    mine: bool,
    devices: Kept<Devices>,
    rows: Vec<Row>,
    controllers: Kept<Controllers>,
    /// To which account a controller is registered.
    accounts: HashMap<String, Kept<Controller>>,
    notes: Kept<Notes>,
    table: Table,
    order: Rows,
    show: Show,
    kind: Option<String>,
    /// With what the hub only saw.
    seen: bool,
    notes_table: Table,
    /// The device at the right.
    sheet: Sheet,
    /// What the Network page shows of the same thing.
    near: Near,
    ask: Option<Ask<(Change, String)>>,
    sure: Option<Sure<(Change, String)>>,
    /// Goes up when an answer says that somebody has to sign in.
    signed: u32,
    /// The question on screen, by its number, and those that were answered here.
    asked: Option<String>,
    over: Vec<String>,
    follow: Vec<Follow>,
    /// The device, and why its last change did not work.
    failed: Option<(String, String)>,
    register: Option<Register>,
    /// The guided job for a new customer, and the ways back on the cards.
    job: Option<newjob::NewJob>,
    back: back::Back,
    care: care::Care,
    /// Names, rooms, ports, the page Overview.
    gear: gear::Gear,
    /// How far the account of the location on screen is with its owner. For the card of its controller.
    handing: Kept<newjob::HandOff>,
    /// This location was just made, or a job for it ended: show it as soon as it is on the list.
    made: Option<String>,
    /// "Take over a system", and the customers who chose him.
    takeover: takeover::Takeover,
    /// A location that is opened as soon as it stands on the list.
    go_to: Option<String>,
    /// The controller that somebody wants to take over.
    about: Option<takeover::About>,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn says<'r>(d: &'r Row, key: &str) -> &'r str { match key { "name" => d.label(), "kind" => &d.kind_name, "model" => &d.model, "brand" => &d.brand, "address" => &d.address, "firmware" => &d.firmware, "status" => d.mark().map_or(if d.seen { "Only seen" } else { "" }, |m| m.0), "room" => &d.room, _ => &d.mac } }
/// The rest of an error that an older answer survives.
fn old(ui: &mut Ui, e: &Option<AreaError>, at: i64) { if let Some(e) = e { let (title, text) = trouble(e); line(ui, Some((Icon::Warning, colors().warn)), &format!("{title}. {text}{}", if at > 0 { format!(" What stands here was read {}.", ago(at)) } else { String::new() })) } }
/// The page of an answer that never came. True: try again.
fn missing(ui: &mut Ui, e: &AreaError) -> bool { let (title, text) = trouble(e); states::error(ui, title, &text) }

impl Ovrc {
    /// Show the house of the open project.
    pub fn this_house(&mut self) { self.wish = Some(Wish::Open) }
    /// Composer's Tools > Account Services: register the controller that is connected.
    pub fn account_services(&mut self) { self.wish = Some(Wish::Register) }
    /// The guided job that makes a system his that another dealer had.
    pub fn take_over(&mut self) { (self.wish, self.about) = (Some(Wish::TakeOver), None) }
    /// The same for a controller that somebody chose on another page.
    pub fn take_over_known(&mut self, data: &Value) { (self.wish, self.about) = (Some(Wish::TakeOver), takeover::About::of(data)) }
    /// Show this location, as soon as the customers are read.
    pub fn open_house(&mut self, location: &str) { if !location.is_empty() { (self.go_to, self.wish) = (Some(location.into()), None) } }
    /// The part Control of the house of the open project: registering, unregistering, moving.
    pub fn control_part(&mut self) { self.wish = Some(Wish::Control) }
    /// The guided job for a new customer. One that was begun and closed is there again.
    pub fn new_customer(&mut self) { match &mut self.job { Some(j) => j.hidden = false, None => self.job = Some(newjob::NewJob::new()) } }
    /// Show this device with all that OvrC has about it.
    fn open_device(&mut self, location: &str, device: &str) {
        let Some(p) = self.find_place(location) else { return };
        self.open(p, false);
        // Nothing may hide its row.
        (self.tab, self.show, self.kind) = (Tab::Devices, Show::All, None);
        self.order.find.clear();
        self.choose(Some(device.into()));
    }

    // ------------------------------------------------------------ answers

    fn finish(&mut self, cx: &mut Cx) {
        match self.sign.done(cx) {
            Some(Ok(v)) => { let signed = v["signed_in"] == true; self.status.take(Ok(v)); if signed { self.signed_in() } }
            // Perhaps something else is wanted now: a kept password that was refused is not kept any more.
            Some(Err(())) => self.status.again(),
            None => {}
        }
        for (todo, r) in self.jobs.done() {
            if matches!(todo, Todo::No) { continue }
            if let Err(e) = r.as_ref() && (e.code == "not_signed_in" || e.status == 401) {
                if let Todo::Do(c) = &todo { self.failed = Some((c.device().into(), "It was not sent, because OvrC wanted the sign-in first. Press it again.".into())) }
                self.signed_out(e);
                continue
            }
            // An answer about a house or a device that is not on screen any more is of no use.
            let here = |l: &String| self.place.as_ref().is_some_and(|p| p.id == *l);
            match todo {
                Todo::No => {}
                Todo::Status(n) => if n == self.signed { self.status.take(r) } else { self.status.drop() },
                Todo::SignOut => { match &r { Ok(_) => cx.ok("Signed out. The password is forgotten on this computer."), Err(e) => cx.error(e) } *self = Ovrc::default(); return }
                Todo::Customers => {
                    self.customers.take(r);
                    self.list();
                    // The location on screen was deleted, here or on OvrC's page.
                    if self.customers.error.is_none() && self.place.as_ref().is_some_and(|p| self.find_place(&p.id).is_none()) { self.place = None; self.choose(None) }
                    // The name of a location may be another one now.
                    if let Some(p) = self.place.as_ref().and_then(|p| self.find_place(&p.id)) { self.place = Some(p) }
                    if self.customers.error.is_none() && self.customer.as_ref().is_some_and(|c| self.find_customer(c).is_none()) { self.customer = None }
                    // One location is left: he and it are one row, and one page.
                    if let Some(l) = self.customer.as_ref().and_then(|c| self.find_customer(c)).and_then(|c| match &c.locations[..] { [l] => Some(l.id.clone()), _ => None }) && let Some(p) = self.find_place(&l) { self.open(p, false); self.tab = Tab::Settings }
                }
                Todo::House => { self.found(cx, r); self.list() }
                Todo::Devices(l) => if here(&l) { self.devices.take(r); if let Some(d) = &self.devices.now { self.rows = d.devices.iter().cloned().chain(d.found.iter().cloned().map(|r| Row { seen: true, ..r })).collect() } },
                Todo::Controllers(l) => if here(&l) { self.controllers.take(r) },
                Todo::Notes(l) => if here(&l) { self.notes.take(r) },
                Todo::Handing(l) => if here(&l) { self.handing.take(r) },
                Todo::Account(d) => if let Some(a) = self.accounts.get_mut(&d) { a.take(r) },
                Todo::One(d) => for s in self.sheets().filter(|s| s.device.as_ref() == Some(&d)) { s.one.take(r.clone()) },
                Todo::Outlets(d) => for s in self.sheets().filter(|s| s.device.as_ref() == Some(&d)) { s.outlets.take(r.clone()) },
                Todo::Near(l) => if self.near.location == l { self.near.devices.take(r) },
                Todo::Follow(d) => self.followed(cx, &d, r),
                Todo::Ask(change) => match r {
                    Err(e) if wants_yes(&e) => self.question(change, &e),
                    // OvrC knew only now that the house hangs on it: the same through the op that wants its name typed.
                    Err(e) if e.code == "person_only" && let Change::Outlet { device, outlet, name, what, network: false } = &change => self.want(cx, Change::Outlet { device: device.clone(), outlet: outlet.clone(), name: name.clone(), what, network: true }),
                    Err(e) => self.fails(cx, &change, e),
                    // It should have asked. If it did send, say what is so.
                    Ok(v) => self.did(cx, change, &v),
                },
                // It was open too long, or something changed since: the question once more.
                Todo::Do(change) => match r { Err(e) if wants_yes(&e) => self.question(change, &e), Err(e) if e.code == "question_over" => self.want(cx, change), Ok(v) => self.did(cx, change, &v), Err(e) => self.fails(cx, &change, e) },
            }
        }
    }
    fn sheets(&mut self) -> impl Iterator<Item = &mut Sheet> { [&mut self.sheet, &mut self.near.sheet].into_iter() }
    fn question(&mut self, change: Change, e: &AreaError) { self.show(change.ask(e.detail.as_ref().unwrap_or(&Value::Null))) }
    fn show(&mut self, (ask, q): (String, Question)) {
        (self.asked, self.ask, self.sure) = (Some(ask), None, None);
        match q { Question::Ask(q) => self.ask = Some(q), Question::Type(q) => self.sure = Some(q) }
    }
    /// A question that nobody asked here: an AI did. It never opens by itself, so that no click meant for
    /// something else is a yes.
    fn strange(&self) -> Option<Value> {
        if self.ask.is_some() || self.sure.is_some() || self.back.busy() || self.care.busy() || self.gear.busy() || self.job.as_ref().is_some_and(|j| j.busy()) || self.jobs.running(|t| matches!(t, Todo::Ask(_) | Todo::Do(_))) { return None }
        self.status.now.as_ref()?.questions.iter().find(|q| !s(q, "ask").is_empty() && !self.over.iter().any(|o| o == s(q, "ask")) && !self.takeover.mine(s(q, "ask")) && (Change::of(q).is_some() || takeover::Takeover::knows(q) || newjob_ask::knows(q) || gear::knows(q))).cloned()
    }
    fn asks(&mut self, ui: &mut Ui, cx: &Cx) {
        let Some(q) = self.strange() else { return };
        let change = Change::of(&q);
        line(ui, Some((Icon::Warning, colors().warn)), &format!("An AI asks: {}", s(&q, "says")));
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::None, "Answer...").clicked() { match change { Some(c) => self.show(c.ask(&q)), None if takeover::Takeover::knows(&q) => self.takeover.show_strange(&q), None if gear::knows(&q) => self.gear.asked(&q), None => self.back.asked(&q) } }
            if controls::button(ui, Icon::None, "No").clicked() { self.no(cx, s(&q, "ask").into()) }
        });
    }
    fn no(&mut self, cx: &Cx, ask: String) {
        self.jobs.start(Todo::No, cx.run("ovrc", "answer", json!({ "ask": ask, "yes": false })));
        self.over.push(ask);
    }
    /// OvrC wants something from the person. The house and what was read stay; what waited for an
    /// answer is over: nothing goes out later by itself.
    fn signed_out(&mut self, e: &AreaError) {
        (self.ask, self.sure, self.asked, self.looking) = (None, None, None, false);
        self.signed += 1;
        // One that was sent is looked after when somebody is signed in again.
        self.register.take_if(|r| !r.waits());
        self.back.signed_out();
        self.care.signed_out();
        self.gear.signed_out();
        if let Some(j) = &mut self.job { j.signed_out() }
        self.takeover.signed_out();
        if let Some(s) = self.status.now.as_mut().filter(|s| s.signed_in) {
            s.signed_in = false;
            s.step = e.detail.as_ref().map_or("", |d| d["step"].as_str().unwrap_or("")).into();
            s.why = e.message.clone();
        }
    }
    fn signed_in(&mut self) {
        // What was asked before is of no use, except a change that is still on its way.
        if !self.jobs.running(|t| matches!(t, Todo::Do(_))) { self.jobs = Jobs::default() }
        let who = self.status.now.as_ref().map_or(String::new(), |s| s.user.clone());
        if self.who != who {
            let (status, jobs) = (std::mem::take(&mut self.status), std::mem::take(&mut self.jobs));
            *self = Ovrc { status, jobs, who, project: std::mem::take(&mut self.project), wish: self.wish, ..Default::default() };
        }
        (self.customers.anew(), self.house.anew(), self.devices.anew(), self.controllers.anew(), self.handing.anew(), self.notes.anew(), self.near.devices.anew());
        self.sheets().for_each(Sheet::anew);
        self.accounts.clear();
        self.takeover.signed_in();
    }
    fn did(&mut self, cx: &Cx, change: Change, v: &Value) {
        self.failed = None;
        self.sheets().for_each(|s| s.one.again());
        match change {
            Change::Restart { device, name } => {
                cx.ok(format!("{name} is restarting"));
                self.follow.retain(|f| f.id != device);
                self.follow.push(Follow { id: device, name, since: Instant::now(), next: Instant::now() + Duration::from_secs(3), gone: false });
            }
            Change::Outlet { device, name, what, .. } => {
                self.sheets().for_each(|s| s.outlets.again());
                let now = match what { "on" => "is on", "off" => "is off", _ => "was restarted" };
                // Only what was read back counts.
                if v["done"] == true { cx.ok(format!("{name} {now}")) } else { self.failed = Some((device, format!("It was sent, but the WattBox does not say yet that {name} {now}. Look again in a minute before you repeat it."))) }
            }
        }
    }
    fn fails(&mut self, cx: &Cx, change: &Change, e: AreaError) {
        cx.error(&e);
        self.failed = Some((change.device().into(), e.message));
        self.sheets().for_each(Sheet::again);
    }
    fn followed(&mut self, cx: &Cx, id: &str, r: area::AreaResult) {
        let Some(i) = self.follow.iter().position(|f| f.id == id) else { return };
        let f = &mut self.follow[i];
        let state = r.and_then(read::<One>).map_or(String::new(), |o| o.device.state);
        match f.see(&state, f.since.elapsed()) {
            Seen::Wait => return,
            Seen::Back => cx.ok(format!("{} is back", f.name)),
            Seen::Late => { let t = if f.gone { format!("{} did not come back in 5 minutes. Try its outlet, or look at it on site.", f.name) } else { format!("OvrC did not see {} go away. Look whether it did restart before you repeat it.", f.name) }; self.failed = Some((id.into(), t)) }
        }
        self.follow.remove(i);
        (self.devices.again(), self.near.devices.again(), self.controllers.again());
        self.sheets().for_each(|s| s.one.again());
    }

    /// The rows at the left. A customer with one location is one row.
    fn list(&mut self) {
        let Some(c) = &self.customers.now else { return };
        (self.nodes, self.at) = Default::default();
        let mut order: Vec<usize> = (0..c.customers.len()).collect();
        order.sort_by(|a, b| kit::table::natural(&c.customers[*a].name, &c.customers[*b].name));
        let down = |n: i64| if n > 0 { n.to_string() } else { String::new() };
        let house = self.house.now.as_ref().and_then(|h| h.found.as_ref()).map(|f| f.location.clone()).unwrap_or_default();
        // The house of the controller that is connected has an icon of its own, and says so.
        let look = |l: Option<&Location>, icon: Icon| if l.is_some_and(|l| l.id == house) { Icon::Site } else { icon };
        let also = |l: Option<&Location>, t: String| if l.is_some_and(|l| l.id == house) { format!("The house of the controller you are connected to{}{t}", if t.is_empty() { "" } else { "\n" }) } else { t };
        let tip = |n: i64| match n { ..=0 => String::new(), 1 => "1 device does not answer".into(), n => format!("{n} devices do not answer") };
        for i in order {
            let x = &c.customers[i];
            let id = tree::key(&("customer", &x.id));
            let only = match &x.locations[..] { [l] => Some(l), _ => None };
            // The page itself says it of the one that is open.
            let count = |l: &Location| if self.place.as_ref().is_some_and(|p| p.id == l.id) { 0 } else { l.offline };
            let n = only.map_or(x.offline, count).max(0);
            self.at.insert(id, (i, only.map(|_| 0)));
            self.nodes.push(Node::new(id, 0, &x.name, look(only, Icon::Users)).detail(down(n)).tip(also(only, tip(n))).also(only.map_or(String::new(), |l| format!("{} {}", l.name, l.address))));
            if only.is_some() { continue }
            // Nothing below it: still a customer, with a page of his own.
            for (k, l) in x.locations.iter().enumerate() {
                let id = tree::key(&("location", &l.id));
                self.at.insert(id, (i, Some(k)));
                // With the customer's name, or a search for it would hide them.
                self.nodes.push(Node::new(id, 1, &l.name, look(Some(l), Icon::Building)).detail(down(count(l))).tip(also(Some(l), tip(l.offline))).also(format!("{} {}", l.address, x.name)));
            }
        }
        self.mark();
    }
    /// The row of the location on screen is the selected one.
    fn mark(&mut self) {
        if let Some(c) = &self.customer { let id = tree::key(&("customer", c)); if self.tree.one() != Some(id) { self.tree.select(id) } return }
        let Some(p) = &self.place else { return };
        let Some((id, parent)) = self.nodes.iter().find_map(|n| { let (c, l) = self.at.get(&n.id)?; let c = &self.customers.now.as_ref()?.customers[*c]; (c.locations.get((*l)?)?.id == p.id).then(|| (n.id, tree::key(&("customer", &c.id)))) }) else { return };
        self.tree.open.insert(parent);
        if self.tree.one() != Some(id) { self.tree.select(id) }
    }
    fn place_of(&self, customer: usize, location: usize) -> Option<Place> {
        let c = self.customers.now.as_ref()?.customers.get(customer)?;
        let l = c.locations.get(location)?;
        Some(Place { customer: c.name.clone(), id: l.id.clone(), name: l.name.clone(), address: l.address.clone() })
    }
    fn find_place(&self, location: &str) -> Option<Place> {
        let c = &self.customers.now.as_ref()?.customers;
        c.iter().enumerate().find_map(|(i, c)| self.place_of(i, c.locations.iter().position(|l| l.id == location)?))
    }
    fn find_customer(&self, id: &str) -> Option<&Customer> { self.customers.now.as_ref()?.customers.iter().find(|c| c.id == id) }
    /// Whose location this is.
    fn whose(&self, location: &str) -> Option<&Customer> { self.customers.now.as_ref()?.customers.iter().find(|c| c.locations.iter().any(|l| l.id == location)) }
    /// The page of a customer. What stood there before goes: nobody should work in the house of somebody else.
    fn open_customer(&mut self, id: &str) {
        (self.place, self.customer, self.by_itself) = (None, Some(id.into()), false);
        self.mine = false;
        self.choose(None);
        self.list();
        self.tree.open.insert(tree::key(&("customer", id)));
    }
    /// What was clicked on the page of a customer, under Location Settings, or in the menu of a row.
    fn care_for(&mut self, cx: &Cx, go: care::Go) {
        use care::Go;
        // The answer stands on the page of what it is about.
        match &go {
            Go::Open(l) => { if let Some(p) = self.find_place(l) { self.open(p, false) } return }
            Go::Location(l) | Go::DeleteLocation(l) => if let Some(p) = self.find_place(l) { self.open(p, false); self.tab = Tab::Settings },
            Go::Customer(c) | Go::New(c) | Go::DeleteCustomer(c) => {
                let only = self.find_customer(c).and_then(|c| match &c.locations[..] { [l] => Some(l.id.clone()), _ => None });
                let here = self.place.as_ref().is_some_and(|p| self.whose(&p.id).is_some_and(|w| w.id == *c));
                if here { self.tab = Tab::Settings } else if let Some(p) = only.and_then(|l| self.find_place(&l)) { self.open(p, false); self.tab = Tab::Settings } else { self.open_customer(c) }
            }
        }
        let (customer, place) = match &go { Go::Location(l) | Go::DeleteLocation(l) => (self.whose(l).cloned(), self.find_place(l)), Go::Customer(c) | Go::New(c) | Go::DeleteCustomer(c) => (self.find_customer(c).cloned(), None), Go::Open(_) => (None, None) };
        self.care.go(cx, go, customer.as_ref(), place);
    }
    fn open(&mut self, p: Place, by_itself: bool) {
        self.customer = None;
        if !by_itself { self.mine = false }
        let same = self.place.as_ref().is_some_and(|x| x.id == p.id);
        (self.place, self.by_itself) = (Some(p), by_itself);
        if !same {
            (self.devices, self.rows, self.controllers, self.accounts, self.notes, self.handing) = Default::default();
            (self.table, self.order, self.show, self.kind, self.seen, self.notes_table) = Default::default();
            self.choose(None);
            self.list();
        }
        self.mark();
    }
    fn choose(&mut self, device: Option<String>) {
        if self.sheet.device == device { return }
        self.sheet.show(device);
        match &self.sheet.device { Some(d) => { let k = tree::key(d); if self.table.one() != Some(k) { self.table.select(k) } } None => { self.table.selected.clear(); self.notes_table.selected.clear() } }
    }

    // ------------------------------------------------------------ this house

    fn found(&mut self, cx: &Cx, r: area::AreaResult) {
        let before = self.house.now.as_ref().map_or(0, |h| h.looked);
        self.house.take(r);
        let Some(h) = self.house.now.as_ref().filter(|_| self.house.error.is_none()) else { self.looking = false; return };
        // The engine may look at some locations at a time: go on while it gets further.
        if self.looking && (h.found.is_some() || !h.several.is_empty() || h.looked >= h.of || h.looked <= before) {
            self.looking = false;
            self.nowhere = h.found.is_none() && h.several.is_empty();
            if self.nowhere { cx.ok("No location in OvrC has this controller") }
        }
    }
    /// Which house in OvrC is the one of the open project.
    fn project(&mut self, cx: &mut Cx) {
        let st = cx.ops.status();
        let now = if cx.ops.is_connected() { format!("{} {}", s(&st, "host"), s(&st["director"], "name")) } else { String::new() };
        if now != self.project { (self.project, self.house, self.looking, self.nowhere, self.shown) = (now, Kept::default(), false, false, false) }
        if self.project.is_empty() {
            match self.wish.take() {
                Some(Wish::Register) => { self.tab = Tab::Control; kit::toast::info(cx.ctx, "No system is connected. Choose the customer here, then press \"Register this controller...\" under Control") }
                Some(w @ Wish::TakeOver) => self.wish = Some(w),
                Some(Wish::Open | Wish::Control) => kit::toast::info(cx.ctx, "No system is connected, so there is no \"this house\". Choose the customer here"),
                None => {}
            }
            return;
        }
        if self.customers.now.is_none() { return }
        let age = if self.looking { Duration::ZERO } else { Duration::MAX };
        if self.house.due(age).is_some() { self.jobs.start(Todo::House, cx.run("ovrc", "this_house", if self.looking { json!({ "look": true }) } else { json!({}) })) }
        if self.house.busy() { return }
        let found = self.house.now.as_ref().and_then(|h| h.found.clone());
        match found {
            Some(f) => {
                let Some(p) = self.find_place(&f.location) else { return };
                let wish = self.wish.take_if(|w| *w != Wish::TakeOver);
                // By itself only once, and never away from what somebody chose.
                if wish.is_some() || !self.shown && (self.place.is_none() && self.customer.is_none() || self.by_itself) { if self.place.as_ref() != Some(&p) { self.open(p.clone(), true) } }
                self.shown = true;
                if wish == Some(Wish::Control) { self.tab = Tab::Control; self.gear.controllers_first() }
                if wish == Some(Wish::Register) { self.tab = Tab::Control; self.start_register(cx, &f.device, &p) }
            }
            // Somebody wants this house, so it is looked for right away, and what he wanted goes on when it is there.
            None if self.wish.is_some_and(|w| w != Wish::TakeOver) && !self.looking => {
                let choose = self.house.now.as_ref().is_some_and(|h| !h.several.is_empty());
                if choose || self.nowhere || self.house.error.is_some() {
                    let wish = self.wish.take();
                    if choose { kit::toast::info(cx.ctx, "OvrC has this controller in more than one location. Choose the right one at the left") }
                    // The next step is to put it in, and that window does all of it.
                    else if self.nowhere && wish == Some(Wish::Register) { self.new_customer(); kit::toast::info(cx.ctx, "OvrC does not have this controller yet. Choose its customer or make him: then it is put in and registered") }
                } else { self.looking = true; self.house.again() }
            }
            None => {}
        }
    }
    fn start_register(&mut self, cx: &Cx, device: &str, p: &Place) {
        // One that was sent is still being watched: show that, and never begin a second one.
        if let Some(r) = &mut self.register && r.waits() { r.hidden = false; if r.device != device { kit::toast::info(cx.ctx, "Wait for this one first") } return }
        self.register = Some(Register::new(cx, device, &p.id, title(p)));
    }

    // ------------------------------------------------------------ the page

    /// What came in, and how the sign-in is. OvrC is not asked by this.
    fn news(&mut self, cx: &mut Cx) {
        self.finish(cx);
        // While somebody is signed in: does it sign in again by itself, does an AI ask something?
        let often = if self.status.now.as_ref().is_some_and(|s| s.signed_in) { STATE } else { Duration::MAX };
        if self.status.due(often).is_some() { self.jobs.start(Todo::Status(self.signed), cx.run("ovrc", "status", json!({}))) }
    }
    /// The same for the tab and for a device on the Network page: who the customers are, where the house of the open
    /// project is, the windows, and the devices that restart.
    fn signed_in_part(&mut self, cx: &mut Cx, status: &Status) {
        if self.who.is_empty() { self.who = status.user.clone() }
        if let Some(a) = self.customers.due(CUSTOMERS) { self.jobs.start(Todo::Customers, cx.run("ovrc", "customers", args(json!({}), a))) }
        if self.wish == Some(Wish::TakeOver) && self.takeover.known() {
            self.wish = None;
            if self.takeover.there() { self.takeover.start(self.about.take()) } else { kit::toast::info(cx.ctx, "This build of the program cannot take over a system yet. It comes with an update") }
        }
        self.project(cx);
        if let Some(p) = self.made.as_ref().and_then(|l| self.find_place(l)) { self.made = None; self.open(p, false); self.tab = Tab::Control }
        self.follows(cx);
        self.windows(cx);
        // The ages count while it is on screen.
        cx.ctx.request_repaint_after(Duration::from_secs(if self.looking || !self.follow.is_empty() || self.jobs.any() { 1 } else { 2 }));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, go: &mut Option<Go>) {
        self.news(cx);
        let Some(status) = self.status.now.clone() else {
            controls::pane_title(ui, "OvrC", |_| {});
            match &self.status.error { Some(e) => if missing(ui, e) { self.status.again() }, None => states::loading(ui, "One moment...") }
            return;
        };
        if !status.signed_in { controls::pane_title(ui, "OvrC", |_| {}); return self.sign.ui(ui, cx, &status) }
        if let Some(j) = &mut self.job { j.away = false }
        self.signed_in_part(cx, &status);
        self.wanted(cx);

        self.top(ui, cx, &status);
        self.asks(ui, cx);
        self.takeover.strip(ui, cx);

        if self.mine {
            let r = ui.available_rect_before_wrap();
            return pane(ui, r, |ui| {
                let (mut back, mut again) = (false, false);
                controls::pane_title(ui, "You and your company", |ui| again = controls::icon_button(ui, Icon::Refresh, "Refresh").clicked());
                controls::toolbar(ui, |ui| back = controls::button(ui, Icon::Left, "Back to the customers").clicked());
                if again { self.gear.again() }
                if back { self.mine = false }
                self.gear.own_ui(ui, cx, &status.user, self.customers.now.as_ref().map_or(&[], |c| &c.customers));
            });
        }
        let w = ui.available_width();
        // Little room: first the customers go, then the list behind the details. A way back stands above.
        let shown = self.place.is_some() || self.customer.is_some();
        let left = !shown || w >= scaled(if self.sheet.device.is_some() { 900.0 } else { 660.0 });
        let middle = self.sheet.device.is_none() || w >= scaled(640.0);
        let list = Size::Fixed(scaled(216.0), 170.0);
        let side = Size::Fixed(scaled(330.0), 280.0);
        let (mut l, mut m, mut r) = (None, None, None);
        if left && !shown && w < scaled(560.0) { l = Some(ui.available_rect_before_wrap()) }
        else { match (left, middle, self.sheet.device.is_some()) {
            (true, _, true) => { let [a, b, c] = split::columns(ui, "net.ovrc", [list, Size::Rest(300.0), side]); (l, m, r) = (Some(a), Some(b), Some(c)) }
            (true, _, false) => { let [a, b] = split::columns(ui, "net.ovrc", [list, Size::Rest(300.0)]); (l, m) = (Some(a), Some(b)) }
            (false, true, true) => { let [b, c] = split::columns(ui, "net.ovrc.side", [Size::Rest(300.0), side]); (m, r) = (Some(b), Some(c)) }
            (false, true, false) => m = Some(ui.available_rect_before_wrap()),
            (false, false, _) => r = Some(ui.available_rect_before_wrap()),
        } }
        if let Some(x) = l { pane(ui, x, |ui| self.left(ui, cx)) }
        if let Some(x) = m { pane(ui, x, |ui| self.middle(ui, cx, !left)) }
        if let Some(x) = r { pane(ui, x, |ui| self.details(ui, cx, go)) }
    }
    /// The strip at the top of the tab: who is signed in, at the right as on OvrC's own page. A job that is no part of a
    /// customer ("Take over a system...", and one day "New customer...") gets its button here, before the name, once its window exists.
    fn top(&mut self, ui: &mut Ui, cx: &mut Cx, status: &Status) {
        let who = if status.user.is_empty() { "Signed in".to_string() } else { format!("Signed in as {}", status.user) };
        let more = format!("{who}{}{}", if status.since > 0 { format!(", since {}", ago(status.since)) } else { String::new() }, if status.kept_in == "memory" { "\nOnly until the program closes" } else { "" });
        let out = self.jobs.running(|t| matches!(t, Todo::SignOut));
        let (mut leave, mut new, mut mine) = (false, false, false);
        controls::pane_title(ui, "OvrC", |ui| {
            leave = controls::button_with(ui, Icon::None, "Sign out", controls::Tone::Quiet, !out, "").clicked();
            mine = controls::button_with(ui, Icon::Account, "You and your company", if self.mine { controls::Tone::Primary } else { controls::Tone::Normal }, true, "").on_hover_text("What OvrC tells you, your password, your company as customers see it, who works with you, and reports").clicked();
            new = controls::button(ui, Icon::Add, "New customer...").on_hover_text("One job, step by step: the customer, his location, the controller, his Control4 account").clicked();
            if self.takeover.there() && controls::button(ui, Icon::Key, TAKE_OVER).on_hover_text("Makes a system yours that another dealer looked after. It asks what the case is, and shows one step at a time.").clicked() { self.takeover.start(None) }
            // It says what it waits for: the reading takes some seconds longer then.
            if status.signing { controls::hint(ui, AGAIN); states::busy(ui); return }
            let room = ui.available_width() - 60.0;
            let shown = room::fits(ui, &[&who, &status.user], small(), room).to_string();
            ui.add(egui::Label::new(RichText::new(shown).font(small())).truncate()).on_hover_text(more);
        });
        if mine { self.mine ^= true }
        if new { self.new_customer() }
        if leave { self.jobs.start(Todo::SignOut, cx.run("ovrc", "sign_out", json!({}))) }
    }
    /// Ask for what is on screen and too old.
    fn wanted(&mut self, cx: &mut Cx) {
        if let Some(p) = &self.place {
            let id = p.id.clone();
            let of = json!({ "location": id });
            if let Some(a) = self.devices.due(LIST) { self.jobs.start(Todo::Devices(id.clone()), cx.run("ovrc", "devices", args(of.clone(), a))) }
            if self.tab == Tab::Control && self.controllers.due(LIST).is_some() { self.jobs.start(Todo::Controllers(id.clone()), cx.run("ovrc", "controllers", of.clone())) }
            if self.tab == Tab::Notes && self.notes.due(LIST).is_some() { self.jobs.start(Todo::Notes(id.clone()), cx.run("ovrc", "notifications", of)) }
            let registered = self.controllers.now.iter().flat_map(|c| &c.controllers).any(|c| c.registered.yes());
            if self.tab == Tab::Control && registered && self.handing.due(LIST).is_some() { self.jobs.start(Todo::Handing(id.clone()), cx.run("ovrc", "handoff_state", json!({ "location": id }))) }
            for c in self.controllers.now.iter().flat_map(|c| &c.controllers).filter(|c| c.registered.yes()) {
                if self.accounts.entry(c.id.clone()).or_default().due(CUSTOMERS).is_some() { self.jobs.start(Todo::Account(c.id.clone()), cx.run("ovrc", "controller", json!({ "device": c.id, "location": id }))) }
            }
        }
        self.gear.want_totals(cx);
        if let Some((id, ports)) = self.row().map(|r| (r.id.clone(), r.is("SWITCH") || r.is("ROUTER_HUB"))) { self.gear.want_device(cx, &id, ports) }
        let box_ = self.row().is_some_and(|r| r.is("WATTBOX"));
        read_sheet(&mut self.sheet, &mut self.jobs, cx, box_);
    }
    fn follows(&mut self, cx: &mut Cx) {
        for f in &mut self.follow {
            if Instant::now() < f.next || self.jobs.running(|t| matches!(t, Todo::Follow(d) if *d == f.id)) { continue }
            f.next = Instant::now() + Duration::from_secs(10);
            self.jobs.start(Todo::Follow(f.id.clone()), cx.run("ovrc", "device", json!({ "id": f.id })));
        }
    }
    fn windows(&mut self, cx: &mut Cx) {
        if let Some(((change, ask), typed)) = Ask::show(&mut self.ask, cx.ctx).or_else(|| Sure::show(&mut self.sure, cx.ctx)) {
            let mut a = json!({ "ask": ask, "yes": true });
            if !typed.is_empty() { a["typed"] = json!(typed) }
            self.over.push(ask);
            self.asked = None;
            self.jobs.start(Todo::Do(change), cx.run("ovrc", "answer", a));
        }
        // Closed without a yes: that is a no, and nobody finds it open later.
        if self.ask.is_none() && self.sure.is_none() && let Some(ask) = self.asked.take() { self.no(cx, ask) }
        self.takeover.covered = self.care.open();
        let house = self.house.now.as_ref().and_then(|h| h.found.as_ref()).map(|f| f.location.clone()).unwrap_or_default();
        self.takeover.house = (house.clone(), self.find_place(&house).map(|p| title(&p)).unwrap_or_default());
        self.takeover.tells = self.takeover.left_in().and_then(|l| self.care.tells(cx, &l));
        let out = self.takeover.frame(cx, self.customers.now.as_ref());
        if out.customers { self.customers.again(); self.care.again() }
        if let Some(l) = out.settings { match self.find_place(&l) { Some(_) => self.care_for(cx, care::Go::Location(l)), None => self.customers.again() } }
        if let Some(l) = out.place { self.go_to = Some(l); self.customers.again() }
        // Once the list has it: a house that was taken over is new there.
        if let Some(p) = self.go_to.as_ref().and_then(|l| self.find_place(l)) { self.go_to = None; self.open(p, false) }
        if let Some(e) = out.signed_out { return self.signed_out(&e) }
        match self.register.as_mut().map(|r| r.ui(cx)) {
            None | Some(Out::Stay) => {}
            Some(Out::Close) => self.register = None,
            Some(Out::SignedOut(e)) => self.signed_out(&e),
            // Read it again, also what was left unfinished.
            Some(Out::Changed) => self.changed(),
            Some(Out::NewAccount(l)) => { self.register = None; if let Some(p) = self.find_place(&l) { self.job = Some(newjob::NewJob::new_account(p)) } }
        }
        self.job_windows(cx);
    }
    /// What stands about the controllers is old now.
    fn changed(&mut self) {
        self.accounts.clear();
        (self.controllers.again(), self.devices.again(), self.handing.again(), self.status.again());
        self.sheets().for_each(|s| s.one.again());
        if let Some(j) = &mut self.job { j.again() }
    }
    /// The new job and the ways back. Both wait while the window that registers is open.
    fn job_windows(&mut self, cx: &mut Cx) {
        if self.register.as_ref().is_some_and(|r| !r.hidden) { return }
        self.care.house = self.house.now.as_ref().and_then(|h| h.found.as_ref()).map(|f| f.location.clone()).unwrap_or_default();
        self.care.house_name = self.find_place(&self.care.house).map(|p| title(&p)).unwrap_or_default();
        let out = self.care.ui(cx);
        self.over.append(&mut self.care.over());
        match out {
            care::Out::Stay => {}
            care::Out::SignedOut(e) => return self.signed_out(&e),
            care::Out::Changed => { self.customers.again(); self.takeover.renamed(); if let Some(j) = &mut self.job { j.again() } }
            care::Out::Made(l, carry) => { self.customers.again(); match carry { Some(c) => self.back.go_on(c, l), None => self.made = Some(l) } }
            care::Out::Gone(c) => { self.customers.again(); self.open_customer(&c) }
            care::Out::NoCustomer => { self.customers.again(); (self.customer, self.place) = (None, None); self.choose(None); self.tree.selected.clear() }
        }
        // One window at a time.
        if self.care.open() { return }
        let out = self.gear.ui(cx);
        self.over.append(&mut self.gear.over());
        match out {
            gear::Out::Stay => {}
            gear::Out::SignedOut(e) => return self.signed_out(&e),
            gear::Out::Changed => { (self.devices.again(), self.near.devices.again(), self.notes.again(), self.care.again()); self.sheets().for_each(Sheet::again) }
        }
        if self.gear.open() { return }
        let out = self.back.ui(cx, self.customers.now.as_ref());
        self.over.append(&mut self.back.over());
        match out {
            back::Out::Stay => {}
            back::Out::SignedOut(e) => self.signed_out(&e),
            back::Out::Changed => self.changed(),
            back::Out::Watch(d, p) => self.watch(cx, &d, &p),
            back::Out::NewPlace(carry) => if let Some(c) = self.whose(&carry.from.id).cloned() { self.care.make(&c, Some(carry)) },
        }
        let Some(mut j) = self.job.take() else { return };
        j.here = self.house.now.as_ref().and_then(|h| h.controller.as_ref()).map(|c| (c.mac.clone(), c.name.clone()));
        j.house = (self.care.house.clone(), self.care.house_name.clone());
        let out = j.ui(cx, self.customers.now.as_ref(), &|l| self.find_place(l));
        self.over.append(&mut j.over());
        let mut keep = true;
        match out {
            newjob::Out::Stay => {}
            newjob::Out::Close => (keep, j.hidden) = (j.draft(), true),
            newjob::Out::SignedOut(e) => { j.signed_out(); self.signed_out(&e) }
            newjob::Out::Customers => { self.back.settled(); self.customers.again() }
            newjob::Out::Made(l) => { self.customers.again(); self.made = Some(l) }
            newjob::Out::Register(d, p) => { j.again(); self.start_register(cx, &d, &p) }
            newjob::Out::Watch(d, p) => self.watch(cx, &d, &p),
            newjob::Out::Changed => { self.back.settled(); self.changed() }
            newjob::Out::Unregister(d, p) => { keep = false; let here = self.controllers.now.iter().flat_map(|c| &c.controllers).any(|c| c.id == d && c.this_one); self.back.unregister(cx, &d, &p, here); self.changed() }
            newjob::Out::Finish(l) => { self.made = Some(l); keep = false; self.changed() }
        }
        if keep { self.job = Some(j) }
    }
    /// A registration went out: look whether it took, and never send a second one meanwhile.
    fn watch(&mut self, cx: &Cx, device: &str, p: &Place) { self.register = Some(Register::sent(cx, device, &p.id, title(p))); self.changed() }
    /// First the question. Nothing is sent by this.
    fn want(&mut self, cx: &Cx, change: Change) {
        if self.changing(change.device()) { return }
        self.failed = None;
        let (op, a) = change.call();
        self.jobs.start(Todo::Ask(change), cx.run("ovrc", op, a));
    }
    fn changing(&self, device: &str) -> bool { self.jobs.running(|t| matches!(t, Todo::Ask(c) | Todo::Do(c) if c.device() == device)) }

    // ------------------------------------------------------------ customers

    fn left(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let busy = self.customers.busy();
        controls::pane_title(ui, "Customers", |ui| if busy { states::busy(ui) } else if controls::icon_button(ui, Icon::Refresh, "Read the customers again").clicked() { self.customers.again() });
        controls::toolbar(ui, |ui| { room::search(ui, &mut self.find, "Customer, location or street", 0.0); });
        self.house_line(ui);
        // Little room belongs to the customers.
        if ui.available_height() > scaled(560.0) { self.gear.totals_line(ui) }
        self.takeover.waiting_list(ui, cx);
        let Some(c) = &self.customers.now else {
            match &self.customers.error { Some(e) if !busy => if missing(ui, e) { self.customers.again() }, _ => states::loading(ui, "Reading the customers...") }
            return;
        };
        old(ui, &self.customers.error, c.at);
        self.tree.filter = self.find.clone();
        let out = self.tree.view(&self.nodes).single().empty("This OvrC account has no customers yet.").show(ui);
        if out.changed && let Some((i, l)) = self.tree.one().and_then(|id| self.at.get(&id).copied()) {
            match l.and_then(|l| self.place_of(i, l)) { Some(p) => self.open(p, false), None => if let Some(c) = self.customers.now.as_ref().and_then(|c| c.customers.get(i)).map(|c| c.id.clone()) { self.open_customer(&c) } }
        }
        let mut go = None;
        out.menu(|ui, id| if let Some((c, l)) = self.at.get(&id).and_then(|(i, l)| Some((self.customers.now.as_ref()?.customers.get(*i)?, *l))) { go = care::menu(ui, c, l.and_then(|l| c.locations.get(l)).map(|l| l.id.as_str())) });
        if let Some(g) = go { self.care_for(cx, g) }
    }
    /// The house of the open project, on top of the customers.
    fn house_line(&mut self, ui: &mut Ui) {
        if self.project.is_empty() || self.customers.now.is_none() { return }
        let h = self.house.now.as_ref();
        let (looked, of) = h.map_or((0, 0), |h| (h.looked, h.of));
        let found = h.and_then(|h| h.found.as_ref()).and_then(|f| self.find_place(&f.location));
        let several: Vec<Place> = h.map_or(vec![], |h| h.several.iter().filter_map(|f| self.find_place(&f.location)).collect());
        let (mut go, mut add) = (None, false);
        controls::padded(ui, |ui| {
            if let Some(p) = found {
                let on = self.place.as_ref() == Some(&p);
                if controls::button_with(ui, Icon::Site, "This house", if on { controls::Tone::Quiet } else { controls::Tone::Normal }, true, "").on_hover_text(format!("{}: the house of the project that is open", title(&p))).clicked() { go = Some(p) }
            } else if !several.is_empty() {
                ui.add(egui::Label::new("OvrC has this controller in more than one location. Choose the right one:").wrap());
                for p in several { if controls::link(ui, &title(&p)).clicked() { go = Some(p) } }
            } else if self.looking {
                ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, &if of > 0 { format!("{looked} of {of} locations") } else { "Looking...".into() }); if controls::button(ui, Icon::Stop, "Stop").clicked() { self.looking = false } });
            } else if self.house.busy() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for this house..."); }); }
            else {
                if let Some(e) = &self.house.error { ui.add(egui::Label::new(RichText::new(trouble(e).0).font(small()).color(colors().warn)).wrap()); }
                if self.nowhere {
                    ui.add(egui::Label::new("OvrC does not have the controller you are connected to.").wrap());
                    if controls::button(ui, Icon::Add, "Add it to OvrC...").on_hover_text("Its customer, his location, the controller and its account, one step after the other").clicked() { add = true }
                }
                if controls::button(ui, Icon::Search, "Find this house").on_hover_text("Looks through the devices of all locations for the controller that is connected. Only reads.").clicked() { (self.looking, self.nowhere) = (true, false); self.house.again() }
            }
        });
        if add { self.new_customer() }
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top() - ui.spacing().item_spacing.y / 2.0, Stroke::new(1.0, colors().line));
        if let Some(p) = go { self.open(p, false) }
    }

    // ------------------------------------------------------------ one location

    fn middle(&mut self, ui: &mut Ui, cx: &mut Cx, back: bool) {
        if let Some(c) = self.customer.as_ref().and_then(|c| self.find_customer(c)).cloned() { return self.customer_page(ui, cx, &c, back) }
        let Some(p) = self.place.clone() else { controls::pane_title(ui, "Location", |_| {}); return states::empty(ui, Icon::Cloud, "No location is open", "Choose a customer at the left.") };
        let busy = self.devices.busy() || self.controllers.busy() || self.notes.busy();
        let at = self.devices.now.as_ref().map_or(0, |d| d.at);
        let name = title(&p);
        controls::pane_title(ui, &name, |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { self.refresh() }
            if busy { states::busy(ui) }
            let t = format!("Read {}", ago(at));
            let free = ui.available_width() - room::wide(ui, &name, egui::FontId::new(sizes().font + 0.5, semibold())) - 24.0;
            if at > 0 && !busy && room::wide(ui, &t, small()) < free { controls::hint(ui, &t); }
        });
        if back { controls::toolbar(ui, |ui| { if controls::button(ui, Icon::Left, "Customers").clicked() { self.place = None; self.choose(None); self.tree.selected.clear(); self.list() } room::help(ui, &p.address); }) }
        if self.place.is_none() { return }
        self.takeover.banner(ui, cx, &p.id);
        const PAGES: [(Tab, &str); 12] = [(Tab::Devices, "Devices"), (Tab::Overview, "Overview"), (Tab::Updates, "Updates"), (Tab::Network, "Network"), (Tab::Wifi, "Wi-Fi"), (Tab::Power, "Power"), (Tab::Cameras, "Cameras"), (Tab::Entertainment, "Entertainment"), (Tab::Control, "Control"), (Tab::Client, "Client Services"), (Tab::Notes, "Notifications"), (Tab::Settings, "Location Settings")];
        // In a small window the names stand in as many rows as they need, so that each can be read whole.
        let (all, mut from) = (ui.available_width() - 8.0, 0);
        for name in ["net.ovrc.place", "net.ovrc.place more", "net.ovrc.place rest", "net.ovrc.place last"] {
            let mut w = 0.0;
            let n = PAGES[from..].iter().take_while(|p| { w += room::wide(ui, p.1, body_medium()) + 24.0; w <= all }).count().max(1);
            // The last row takes what is left, however narrow it is.
            let to = if name.ends_with("last") { PAGES.len() } else { (from + n).min(PAGES.len()) };
            tabs(ui, name, &mut self.tab, &PAGES[from..to]);
            from = to;
            if from == PAGES.len() { break }
        }
        match self.tab { Tab::Settings => self.settings(ui, cx, &p), Tab::Devices => self.house_devices(ui, cx), Tab::Overview => { let theirs = self.theirs(); self.gear.overview_ui(ui, cx, &p.id, theirs) } Tab::Updates => { let theirs = self.theirs(); if self.gear.updates_ui(ui, cx, &p.id, theirs) { self.tab = Tab::Control; self.gear.controllers_first() } } Tab::Network => { let theirs = self.theirs(); self.gear.network_ui(ui, cx, &p.id, theirs) } Tab::Wifi => { let theirs = self.theirs(); self.gear.wifi_ui(ui, cx, &p.id, theirs) } Tab::Power => { let theirs = self.theirs(); match self.gear.power_ui(ui, cx, &p.id, theirs) {
            Some(power::To::Care(d)) => { self.open_device(&p.id, &d); self.gear.show_care(&d) }
            // The other makes are switched in the house itself, by the page that knows them.
            Some(power::To::Tools) => { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "outlets", data: json!({ "address": "" }) }) }
            _ => {}
        } } Tab::Cameras => { let theirs = self.theirs(); if let Some(d) = self.gear.cameras_ui(ui, cx, &p.id, theirs) { self.open_device(&p.id, &d) } } Tab::Entertainment => { let theirs = self.theirs(); match self.gear.av_ui(ui, cx, &p.id, theirs) { Some(Some(d)) => self.open_device(&p.id, &d), Some(None) => self.tab = Tab::Devices, None => {} } } Tab::Client => if let Some(c) = self.whose(&p.id).cloned() { self.gear.client_ui(ui, cx, &p.id, &c) } Tab::Control => self.control(ui, cx, &p), Tab::Notes => self.notifications(ui, cx) }
    }
    /// Beside the list: a customer with several locations, or without one.
    fn customer_page(&mut self, ui: &mut Ui, cx: &mut Cx, c: &Customer, back: bool) {
        controls::pane_title(ui, &c.name, |_| {});
        if back { controls::toolbar(ui, |ui| if controls::button(ui, Icon::Left, "Customers").clicked() { self.customer = None; self.tree.selected.clear() }) }
        self.gear.customer_bell(ui, cx, &c.id, c.shared);
        // Who has the app is the same for all his locations: it stands at each of them.
        if !c.shared && let Some(l) = c.locations.first() && let Some(p) = self.find_place(&l.id) { let mut go = false; controls::toolbar(ui, |ui| go = controls::button(ui, Icon::Users, "His app and its buttons").on_hover_text("Client Services: who may open the OvrC app of this customer, and what he can restart himself").clicked()); if go { self.open(p, false); self.tab = Tab::Client; return } }
        if let Some(g) = self.care.customer_page(ui, cx, c) { self.care_for(cx, g) }
    }
    fn settings(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Place) {
        let Some(c) = self.whose(&p.id).cloned() else { return };
        let n = self.devices.now.as_ref().map(|d| d.devices.len());
        if let Some(g) = self.care.settings_page(ui, cx, p, &c, n) { self.care_for(cx, g) }
    }
    /// The location on screen is another dealer's, who lets you in.
    fn theirs(&self) -> bool { self.place.as_ref().and_then(|p| self.whose(&p.id)).is_some_and(|c| c.shared) }
    fn refresh(&mut self) {
        self.care.again();
        self.gear.again();
        self.handing.again();
        (self.devices.again(), self.controllers.again(), self.notes.again());
        self.sheet.again();
    }
    fn house_devices(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(d) = &self.devices.now else {
            match &self.devices.error { Some(e) if !self.devices.busy() => if missing(ui, e) { self.devices.again() }, _ => states::loading(ui, "Reading the devices...") }
            return;
        };
        old(ui, &self.devices.error, d.at);
        if d.hub.no() && d.devices.len() + d.found.len() > 0 { line(ui, Some((Icon::Warning, colors().warn)), "The hub of this house does not answer, so OvrC knows nothing new about its devices.") }
        let own = self.rows.iter().filter(|r| !r.seen).count();
        let seen = self.rows.len() - own;
        if self.rows.is_empty() { return states::empty(ui, Icon::Device, "No devices here", "OvrC has no devices in this location.") }
        self.filters(ui);
        let all = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(all);
        let foot = if seen > 0 { sizes().control + 6.0 } else { 0.0 };
        self.devices_table(&mut ui.new_child(egui::UiBuilder::new().scope_id(egui::Id::unique("net.ovrc.devices")).max_rect(all.with_max_y(all.bottom() - foot))), cx);
        if seen == 0 { return }
        let r = all.with_min_y(all.bottom() - foot);
        ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, colors().line));
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt("seen").max_rect(r.shrink2(vec2(8.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        if controls::link(&mut u, &if self.seen { "Hide what was only seen on the network".to_string() } else { format!("Also seen on the network ({seen})") }).clicked() { self.seen ^= true }
    }
    /// The part Control: a card for each Control4 controller of the location, and registering.
    fn control(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Place) {
        let Some(k) = &self.controllers.now else {
            match &self.controllers.error { Some(e) => { let (title, text) = trouble(e); line(ui, Some((Icon::Warning, colors().warn)), &format!("The Control4 controllers could not be read. {title}. {text}")) } None => states::loading(ui, "Asking about the Control4 controllers...") }
            return;
        };
        if let Some(l) = self.back.gone(ui, p, &k.controllers) && let Some(p) = self.find_place(&l) { return self.open(p, false) }
        if !self.theirs() && !self.gear.control_ui(ui, cx, &p.id, &k.controllers) { return }
        if k.controllers.is_empty() {
            if states::offer(ui, Icon::Controller, "No controller here", "OvrC has no Control4 controller in this location.", &[(Icon::Add, "Add a controller...")]).is_some() { self.job = Some(newjob::NewJob::at(p.clone(), Some(newjob::Step::Controller))) }
            return;
        }
        old(ui, &self.controllers.error, 0);
        let (mut register, mut hand) = (None, None);
        // A job for this location that was begun and left.
        let begun = newjob::open_jobs(cx).contains(&p.id);
        let mut on = false;
        if begun { controls::toolbar(ui, |ui| { on = controls::primary(ui, Icon::Right, "Go on with the new customer").clicked(); }) }
        let unfinished = self.status.now.as_ref().and_then(|s| s.unfinished.as_ref()).map_or("", |u| u.device.as_str());
        scroll(ui, "ovrc controllers", |ui| controls::padded(ui, |ui| for c in &k.controllers {
            let cl = colors();
            let account = self.accounts.get(&c.id).and_then(|a| a.now.as_ref()).map(|a| a.registration.account_name.clone()).unwrap_or_default();
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal_wrapped(|ui| {
                    Icon::Controller.show_with(ui, 18.0, Icon::Controller.hue());
                    ui.label(RichText::new(c.label()).font(body_medium()).color(cl.strong));
                    if c.this_one { controls::badge(ui, "Connected now", cl.ok); }
                    controls::hint(ui, &c.facts());
                });
                state_badges(ui, c);
                if !c.disagree.is_empty() { states::note(ui, Icon::Warning, &c.disagree) }
                if !c.id.is_empty() && c.id == unfinished { states::note(ui, Icon::Warning, "Registering was not finished. Remote access may be off.") }
                if c.registered.yes() { if !account.is_empty() { controls::hint(ui, &format!("Registered to {account}")); } hand = self.back.card(ui, cx, c, p, self.handing.now.as_ref()).or(hand); return }
                let (can, why) = if c.role == "secondary" { (false, "Only the main controller of a house is registered, and this is not it.") }
                    else if !c.online.yes() { (false, if c.online.no() { "It is not online, so OvrC cannot reach it now." } else { "OvrC does not say whether it is online." }) }
                    else if c.director.no() { (true, "Director is not running. The window says what to do first.") }
                    else if !c.director.yes() { (true, "OvrC does not say whether Director is running.") } else { (true, "") };
                ui.horizontal_wrapped(|ui| {
                    if controls::button_with(ui, Icon::Key, "Register this controller...", controls::Tone::Normal, can, why).clicked() { register = Some(c.id.clone()) }
                    if !why.is_empty() { ui.add(egui::Label::new(RichText::new(why).font(small()).color(cl.muted)).wrap()); }
                });
                hand = self.back.card(ui, cx, c, p, None).or(hand);
            });
        }));
        if on { self.job = Some(newjob::NewJob::at(p.clone(), None)) }
        if let Some(s) = hand { self.job = Some(newjob::NewJob::at(p.clone(), Some(s)).then_unregister(self.back.blocked())) }
        if let Some(d) = register { self.start_register(cx, &d, p) }
    }

    fn wants(&self, d: &Row) -> bool { (self.seen || !d.seen) && self.kind.as_ref().is_none_or(|k| *k == d.kind_name) && match self.show { Show::All => true, Show::Gone => d.state == "offline", Show::Limited => d.state == "limited" } }
    fn filters(&mut self, ui: &mut Ui) {
        let there: Vec<&Row> = self.rows.iter().filter(|r| self.seen || !r.seen).collect();
        let n = |s: &str| there.iter().filter(|r| r.state == s).count();
        let shows: Vec<(Show, &str, usize, egui::Color32)> = [(Show::All, "All", there.len(), colors().accent), (Show::Gone, "No answer", n("offline"), colors().warn), (Show::Limited, "Limited", n("limited"), colors().info)].into_iter().filter(|(s, _, n, _)| *s == Show::All || *n > 0 || self.show == *s).collect();
        let mut kinds: Vec<(String, Icon, usize)> = vec![];
        for r in &there { if r.kind_name.is_empty() { continue } match kinds.iter_mut().find(|k| k.0 == r.kind_name) { Some(k) => k.2 += 1, None => kinds.push((r.kind_name.clone(), r.icon(), 1)) } }
        kinds.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        // The last one of its kind is gone: without its button nobody could take the filter away.
        if self.kind.as_ref().is_some_and(|k| !kinds.iter().any(|x| x.0 == *k)) { self.kind = None }
        let mut all: Vec<Chip> = shows.iter().map(|(s, name, count, ink)| Chip { icon: Icon::None, text: name.to_string(), count: *count, on: self.show == *s, ink: *ink, hint: String::new() }).collect();
        all.extend(kinds.iter().map(|(k, icon, n)| Chip { icon: *icon, text: k.clone(), count: *n, on: self.kind.as_ref() == Some(k), ink: colors().accent, hint: String::new() }));
        let search = if ui.available_width() > scaled(600.0) { scaled(190.0) } else { 0.0 };
        if search == 0.0 { self.order.find.clear() }
        controls::toolbar(ui, |ui| {
            match chips(ui, &all, shows.len(), search) {
                None => {}
                Some(i) if i < shows.len() => self.show = if all[i].on { Show::All } else { shows[i].0 },
                Some(i) => self.kind = if all[i].on { None } else { Some(kinds[i - shows.len()].0.clone()) },
            }
            if search > 0.0 { ui.with_layout(Layout::right_to_left(Align::Center), |ui| room::search(ui, &mut self.order.find, "Search the devices", search - 10.0)); }
        });
    }
    fn devices_table(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let c = colors();
        let ok: Vec<usize> = (0..self.rows.len()).filter(|i| self.wants(&self.rows[*i])).collect();
        let rows = &self.rows;
        let cols = Rows::fit(ui.available_width(), COLUMNS);
        // Only the house of the open project can be compared with it.
        let here = self.house.now.as_ref().and_then(|h| h.found.as_ref()).is_some_and(|f| self.place.as_ref().is_some_and(|p| p.id == f.location));
        self.beside = if here { known::read(cx, rows) } else { Default::default() };
        let beside = &self.beside;
        let says = |d: &'_ Row, k: &str| -> String { if k == "project" { beside.of.get(&d.id).and_then(|k| k.item.as_ref()).map_or(String::new(), |i| i.1.clone()) } else { says(d, k).to_string() } };
        self.order.arrange(&mut self.table, &cols, ok, FACTS, |i, k| says(&rows[i], k).into());
        let (at, lit) = (&self.order.order, &self.order.lit);
        let gone = |d: &Row| d.state == "offline";
        let out = self.table.view(&cols, at.len(), |r| tree::key(&rows[at[r]].id))
            .icon(|r| { let d = &rows[at[r]]; (d.icon(), Some(if gone(d) || d.seen { c.faint } else { d.icon().hue() })) })
            .tone(|r| gone(&rows[at[r]]).then_some(c.muted))
            .text(|r, k| says(&rows[at[r]], cols[k].key).into())
            .cell(|ui, r, k| {
                let d = &rows[at[r]];
                if cols[k].key != "status" { return false }
                // One of the hub's own finds says so; the others only when something is to be said.
                let Some((word, ink)) = d.mark().filter(|_| !d.seen || gone(d)).or(d.seen.then_some(("Only seen", c.grey))) else { return true };
                let b = controls::badge(ui, word, if lit.contains(&tree::key(&d.id)) { c.select_text } else { ink });
                let more = [d.state_says.clone(), if d.last_seen > 0 { format!("Last seen {}", ago(d.last_seen)) } else { String::new() }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
                if !more.is_empty() { b.on_hover_text(more); }
                true
            })
            .single().empty("Nothing here with this filter").show(ui);
        self.order.after(&self.table, &out);
        let mut restart = None;
        out.menu(|ui, id| if let Some(d) = rows.iter().find(|d| tree::key(&d.id) == id) {
            if menu::item_with(ui, Icon::Restart, "Restart...", "", None, if d.seen { "OvrC only sees this device and cannot restart it" } else if d.state == "offline" { "It does not answer" } else { "" }).clicked() { restart = Some(Change::Restart { device: d.id.clone(), name: d.label().into() }) }
            menu::separator(ui);
            if !d.address.is_empty() && menu::item(ui, Icon::Copy, "Copy the address", &d.address).clicked() { copy(ui, &d.address) }
            if !d.mac.is_empty() && menu::item(ui, Icon::Copy, "Copy the MAC address", "").clicked() { copy(ui, &d.mac) }
        });
        let one = self.table.one().and_then(|id| rows.iter().find(|d| tree::key(&d.id) == id)).map(|d| d.id.clone());
        if out.changed { self.choose(one) }
        if let Some(r) = restart { self.want(cx, r) }
    }

    fn notifications(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(n) = &self.notes.now else {
            match &self.notes.error { Some(e) if !self.notes.busy() => if missing(ui, e) { self.notes.again() }, _ => states::loading(ui, "Reading the notifications...") }
            return;
        };
        old(ui, &self.notes.error, 0);
        let mut items: Vec<&Note> = n.items.iter().collect();
        // What is down now, then what came back last.
        items.sort_by_key(|n| (n.up_at.is_some(), std::cmp::Reverse(n.up_at.unwrap_or(n.down_at))));
        let down = items.iter().filter(|n| n.up_at.is_none()).count();
        line(ui, None, &format!("{} OvrC keeps about 14 days.", match down { 0 => "Nothing is down now.".into(), 1 => "1 device is down now.".into(), n => format!("{n} devices are down now.") }));
        let theirs = self.theirs();
        if let Some(l) = self.place.as_ref().map(|p| p.id.clone()) { self.gear.notices_part(ui, cx, &l, theirs) }
        let mut set = false;
        controls::toolbar(ui, |ui| set = controls::link(ui, "Choose whether OvrC tells you...").on_hover_text("In the settings of this location. Who else in your company is told, you choose on OvrC's own page").clicked());
        let c = colors();
        let cols = Rows::fit(ui.available_width(), NOTES);
        let out = self.notes_table.view(&cols, items.len(), |r| r as i64)
            .icon(|r| if items[r].up_at.is_none() { (Icon::Offline, Some(c.warn)) } else { (Icon::Ok, Some(c.ok)) })
            .text(|r, k| { let n = items[r]; match cols[k].key { "name" => n.device_name.as_str().into(), "down" => if n.down_at > 0 { ago(n.down_at) } else { "Not known".into() }.into(), "up" => n.up_at.map_or("Still down".into(), ago).into(), "times" => n.times.max(1).to_string().into(), _ => n.message.as_str().into() } })
            .single().empty("Nothing went down in the last 14 days.").show(ui);
        let pick = self.notes_table.one().and_then(|i| items.get(i as usize)).map(|n| n.device.clone()).filter(|d| !d.is_empty());
        if out.changed { self.choose(pick) }
        if set && let Some(l) = self.place.as_ref().map(|p| p.id.clone()) { self.care_for(cx, care::Go::Location(l)) }
    }

    // ------------------------------------------------------------ one device

    fn row(&self) -> Option<&Row> {
        let id = self.sheet.device.as_ref()?;
        self.sheet.one.now.as_ref().map(|o| &o.device).filter(|d| d.id == *id).or_else(|| self.rows.iter().find(|r| r.id == *id))
    }
    fn details(&mut self, ui: &mut Ui, cx: &mut Cx, go: &mut Option<Go>) {
        let Some(d) = self.row().cloned() else {
            let mut close = false;
            controls::pane_title(ui, "Device", |ui| close = controls::icon_button(ui, Icon::Close, "Close the details").clicked());
            match &self.sheet.one.error { Some(e) if !self.sheet.one.busy() => if missing(ui, e) { self.sheet.one.again() }, _ => states::loading(ui, "Reading the device...") }
            if close { self.choose(None) }
            return;
        };
        let (mut close, mut again, mut want, mut control, mut updates, mut act, mut camera, mut sound) = (false, false, None, false, false, None, false, false);
        let place = self.place.clone();
        // Its windows are drawn elsewhere: here only its buttons, beside what is only read.
        let mut back = std::mem::take(&mut self.back);
        let (theirs, found) = (self.theirs(), self.rows.iter().any(|r| r.id == d.id && r.seen));
        let c = colors();
        controls::pane_title(ui, d.label(), |ui| close = controls::icon_button(ui, Icon::Close, "Close the details").clicked());
        let more = self.sheet.one.now.as_ref();
        scroll(ui, &format!("ovrc {}", d.id), |ui| controls::padded(ui, |ui| {
            ui.horizontal(|ui| {
                d.icon().show_with(ui, 34.0, d.icon().hue());
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let what = [d.brand.as_str(), d.model.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                    ui.add(egui::Label::new(RichText::new(if what.is_empty() { &d.kind_name } else { &what }).font(egui::FontId::new(sizes().font + 1.0, semibold())).color(c.strong)).truncate());
                    controls::hint(ui, &match d.state.as_str() { "offline" => format!("No answer. Last seen {}", ago(d.last_seen)), "online" => format!("{}, answers", if d.kind_name.is_empty() { "Device" } else { &d.kind_name }), "limited" => "Limited".into(), _ => "Not checked".into() });
                });
            });
            if d.state == "limited" && !d.state_says.is_empty() { ui.add_space(2.0); states::note(ui, Icon::Info, &d.state_says) }
            want = self.restart_part(ui, &d, &self.sheet);
            if let Some(m) = more.filter(|m| m.device.id == d.id) { act = self.gear.device_part(ui, &d, m, found, theirs) }
            if (d.is("CAMERA") || d.is("NVR")) && !found && !theirs { camera = controls::button(ui, Icon::Camera, if d.is("NVR") { "Its cameras, disks and settings" } else { "Its picture and settings" }).on_hover_text("Under Cameras").clicked() }
            if entertainment::has_page(&d) && !found && !theirs { sound = controls::button(ui, if d.is("TELEVISION") { Icon::Tv } else { Icon::Amplifier }, "Its sound and pictures").on_hover_text("Under Entertainment").clicked() }
            if d.is("CONTROL4") && controls::link(ui, "Registering and Director are under Control").clicked() { control = true }
            ui.add_space(6.0);
            let high = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 18.0);
            fact(ui, "Address", &d.address);
            fact(ui, "MAC address", &d.mac);
            fact(ui, "Serial number", more.map_or("", |m| &m.serial));
            fact(ui, "Firmware", &d.firmware);
            if d.update {
                fact(ui, "", "A newer firmware is there");
                // The connected controller has the whole way in the program itself. The rest is done by OvrC.
                if d.is("CONTROL4") { if self.beside.ready { if controls::button(ui, Icon::Download, "Open Update Manager").on_hover_text("Tools > Update Manager: the versions of the controller you are connected to, and its update").clicked() { cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.update") }) } } else if controls::button(ui, Icon::Download, "Update it under Updates").on_hover_text("What the update needs, and the update itself").clicked() { updates = true } }
                else if controls::button_with(ui, Icon::Download, "Update it...", controls::Tone::Normal, !theirs && d.state == "online" && !self.gear.busy(), if theirs { gear::THEIRS } else { "It has to be fully online for that" }).on_hover_text("It says which version comes, and wants its name typed").clicked() { act = Some(gear::ask(&d.id, "update_start", json!({ "device": d.id }))) }
            }
            fact(ui, "Room", &d.room);
            fact(ui, "Reached over", more.map_or("", |m| &m.hub.name));
            if d.last_seen > 0 { fact(ui, "Last seen", &ago(d.last_seen)) }
            if let Some(at) = more.map(|m| m.first_seen).filter(|t| *t > 0) { fact(ui, "First seen", &ago(at)) }
            ui.spacing_mut().interact_size.y = high;
            if self.beside.ready && let Some(k) = self.beside.of.get(&d.id) { known::part(ui, cx, &d, k) }
            if d.is("WATTBOX") { ui.add_space(8.0); controls::heading(ui, "Outlets"); if let Some(w) = self.outlet_rows(ui, &d, &self.sheet, go, &mut again, &mut act) { want = Some(w) } if !found { act = self.gear.care_part(ui, &d, theirs).or(act.take()) } }
            if d.is("SWITCH") || d.is("ROUTER_HUB") { act = self.gear.ports_part(ui, &d, theirs).or(act.take()) }
            if !found { act = self.gear.own_part(ui, &d, theirs).or(act.take()) }
            if !found { act = self.gear.speaker_part(ui, &d, theirs).or(act.take()) }
            act = self.gear.happened_part(ui).or(act.take());
            // A controller has its ways under Control, and what the hub only saw is in no location of his.
            if !found && !d.is("CONTROL4") && more.is_some() && let Some(p) = &place { ui.add_space(6.0); back.device_part(ui, cx, &d, p, !theirs, gear::THEIRS) }
        }));
        self.back = back;
        if let Some(a) = act { self.gear.act(cx, a) }
        if again { self.sheet.outlets.again() }
        if control { self.tab = Tab::Control; self.gear.controllers_first() }
        if updates { self.tab = Tab::Updates }
        if camera && let Some(p) = &place { self.tab = Tab::Cameras; self.gear.show_camera(&p.id, &d.id) }
        if sound && let Some(p) = &place { self.tab = Tab::Entertainment; self.gear.show_av(&p.id, &d.id) }
        if let Some(w) = want { self.want(cx, w) }
        if close { self.choose(None) }
    }
    /// Restart, what became of the last try, and why it cannot be done. The same on the Network page.
    fn restart_part(&self, ui: &mut Ui, d: &Row, sheet: &Sheet) -> Option<Change> {
        let (c, mut want, more) = (colors(), None, sheet.one.now.as_ref());
        if let Some((_, t)) = self.failed.as_ref().filter(|f| f.0 == d.id) { ui.add_space(2.0); states::note(ui, Icon::Warning, t) }
        if let Some(e) = &sheet.one.error { ui.add_space(2.0); states::note(ui, Icon::Warning, &trouble(e).1) }
        ui.add_space(4.0);
        if self.follow.iter().any(|f| f.id == d.id) { ui.horizontal(|ui| { states::busy(ui); ui.label("Restarting. This can take some minutes."); }); }
        else {
            let can = more.is_some_and(|m| m.can.restart) && !self.changing(&d.id);
            let why = more.map_or("Reading the device...", |m| m.why_not.restart.as_str());
            ui.horizontal(|ui| { if controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Normal, can, why).clicked() { want = Some(Change::Restart { device: d.id.clone(), name: d.label().into() }) } if self.changing(&d.id) { states::busy(ui) } });
            if more.is_some_and(|m| !m.can.restart) && !why.is_empty() { ui.add(egui::Label::new(RichText::new(why).font(small()).color(c.muted)).wrap()); }
        }
        want
    }
    /// What OvrC can do with a device of the Network page, found by its MAC address: nothing at all when nobody is signed
    /// in or OvrC does not have it. The same state and the same code as in the tab. True: show it there.
    pub fn beside(&mut self, ui: &mut Ui, cx: &mut Cx, mac: &str, go: &mut Option<Go>) -> bool {
        if let Some(j) = &mut self.job { j.away = true }
        self.news(cx);
        let Some(status) = self.status.now.clone().filter(|s| s.signed_in) else { return false };
        self.signed_in_part(cx, &status);
        let house = self.house.now.as_ref().and_then(|h| h.found.as_ref()).map(|f| f.location.clone()).unwrap_or_default();
        if self.near.location != house { self.near = Near { location: house, ..Default::default() } }
        if !self.near.location.is_empty() && let Some(a) = self.near.devices.due(LIST) { let l = &self.near.location; self.jobs.start(Todo::Near(l.clone()), cx.run("ovrc", "devices", args(json!({ "location": l }), a))) }
        // In the house of the open project, or else in the location that is open in the tab.
        let known = |rows: &[Row], l: &str| rows.iter().find(|r| !r.seen && same_mac(&r.mac, mac)).map(|r| (r.clone(), l.to_string()));
        let found = self.near.devices.now.as_ref().and_then(|d| known(&d.devices, &self.near.location)).or_else(|| known(&self.rows, &self.place.as_ref()?.id));
        self.near.sheet.show(found.as_ref().map(|f| f.0.id.clone()));
        let Some((listed, location)) = found else { return false };
        read_sheet(&mut self.near.sheet, &mut self.jobs, cx, listed.is("WATTBOX"));
        let d = self.near.sheet.one.now.as_ref().map_or(listed, |o| o.device.clone());
        let (mut again, mut open, mut act) = (false, false, None);
        // The way there stands at the top: a WattBox has many outlets below.
        ui.horizontal(|ui| {
            controls::heading(ui, "In OvrC");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| open = controls::link(ui, "Open in OvrC").on_hover_text(format!("Shows \"{}\" with everything OvrC has about it", d.label())).clicked());
        });
        if let Some((word, ink)) = d.mark() { ui.horizontal(|ui| { controls::badge(ui, word, ink); if d.last_seen > 0 { controls::hint(ui, &format!("Last seen {}", ago(d.last_seen))); } }); }
        let mut want = self.restart_part(ui, &d, &self.near.sheet);
        if d.is("WATTBOX") { ui.add_space(4.0); if let Some(w) = self.outlet_rows(ui, &d, &self.near.sheet, go, &mut again, &mut act) { want = Some(w) } }
        if let Some(a) = act { self.gear.act(cx, a) }
        ui.add_space(8.0);
        if again { self.near.sheet.outlets.again() }
        if let Some(w) = want { self.want(cx, w) }
        if open { self.open_device(&location, &d.id) }
        open
    }
    fn outlet_rows(&self, ui: &mut Ui, d: &Row, sheet: &Sheet, go: &mut Option<Go>, again: &mut bool, act: &mut Option<gear::Act>) -> Option<Change> {
        let c = colors();
        let mut want = None;
        let Some(o) = &sheet.outlets.now else {
            match &sheet.outlets.error { Some(e) if !sheet.outlets.busy() => { states::note(ui, Icon::Error, &trouble(e).1); if controls::button(ui, Icon::Refresh, "Try again").clicked() { *again = true } } _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the outlets..."); }); } }
            return None;
        };
        if !o.known {
            states::note(ui, Icon::Info, if o.says.is_empty() { "OvrC's answer for this WattBox is new to the program. On the house's own network, use Tools > Power outlets." } else { &o.says });
            if controls::button(ui, Icon::Outlet, "Power outlets in Tools").clicked() { *go = Some(Go::Outlets(d.address.clone())) }
            return None;
        }
        if let Some(e) = &sheet.outlets.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        let busy = self.changing(&d.id);
        for x in &o.outlets {
            let name = x.label();
            let can = x.can_switch && !busy;
            let mut ask = |what| want = Some(Change::Outlet { device: d.id.clone(), outlet: x.outlet.clone(), name: name.clone(), what, network: x.network });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), sizes().control + 14.0), egui::Sense::hover());
            ui.painter().rect(r, egui::CornerRadius::same(6), c.raised, Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
            let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("outlet", x.number())).max_rect(r.shrink2(vec2(8.0, 4.0))).layout(Layout::right_to_left(Align::Center)));
            if controls::named(controls::icon_button(&mut u, Icon::Edit, "Its name, what it may do, and how long it waits"), &format!("Change {name}...")).clicked() { *act = Some(gear::Act::Edit(gear::Edit::outlet(&d.id, x))) }
            let b = controls::button_with(&mut u, Icon::Restart, "Restart...", controls::Tone::Normal, x.can_restart && !busy, if x.why_not_restart.is_empty() { &x.why_not } else { &x.why_not_restart });
            if controls::named(b, &format!("Restart {name}...")).clicked() { ask("restart") }
            // It moves only when the WattBox says that it did: here is only the wish.
            if let Some(mut on) = x.on { let was = on; u.add_enabled_ui(can, |ui| controls::switch_named(ui, &mut on, "", &format!("Power of {name}"))); if on != was { ask(if on { "on" } else { "off" }) } }
            u.with_layout(Layout::top_down(Align::LEFT), |ui| {
                (ui.spacing_mut().item_spacing.y, ui.spacing_mut().interact_size.y) = (0.0, 14.0);
                ui.add(egui::Label::new(RichText::new(&name).font(body_medium()).color(c.strong)).truncate());
                let (word, ink) = match x.on { Some(true) => ("On", c.ok), Some(false) => ("Off", c.muted), None => ("Not known", c.grey) };
                ui.horizontal(|ui| { if !x.name.is_empty() { controls::hint(ui, &x.number()); } ui.label(RichText::new(word).font(small()).color(ink)); if x.tripped == Some(true) { ui.label(RichText::new("Tripped").font(small()).color(c.warn)); } if let Some(w) = x.watts { controls::hint(ui, &format!("{w:.0} W")); } });
            });
            if !x.plugged.is_empty() { controls::hint(ui, &format!("Plugged in: {}", gear::things(&x.plugged))).on_hover_text("As OvrC knows it"); }
            // The reasons under it: what cannot be switched at all, or, for one that is on, only not restarted.
            let mut why: Vec<&str> = vec![];
            if !x.can_switch { why.push(&x.why_not) }
            if !x.can_restart && x.on != Some(false) && x.why_not_restart != x.why_not { why.push(&x.why_not_restart) }
            why.retain(|t| !t.is_empty());
            if !why.is_empty() { ui.add(egui::Label::new(RichText::new(why.join(" ")).font(small()).color(c.muted)).wrap()); }
        }
        if let Some(a) = self.gear.outlets_foot(ui, d, o) { *act = Some(a) }
        if o.outlets.is_empty() { controls::hint(ui, "OvrC names no outlets for it."); } else if !o.says.is_empty() { ui.add(egui::Label::new(RichText::new(&o.says).font(small()).color(c.muted)).wrap()); }
        want
    }
}

/// The four states of a controller, each with its word.
fn state_badges(ui: &mut Ui, c: &Controller) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (i, (name, word, ink, st)) in c.states().into_iter().enumerate() {
            if i > 0 { ui.add_space(9.0) }
            // The name and its word stay together in one line.
            let w = room::wide(ui, name, small()) + room::wide(ui, word, small()) + 26.0;
            ui.allocate_ui_with_layout(vec2(w, 20.0), Layout::left_to_right(Align::Center), |ui| {
                controls::hint(ui, name);
                let from = [st.says.clone(), st.from.clone(), if st.at > 0 { ago(st.at) } else { String::new() }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
                let r = controls::badge(ui, word, ink);
                if !from.is_empty() { r.on_hover_text(from); }
            });
        }
    });
}
/// `again`: not what the engine remembers.
fn args(mut v: Value, again: bool) -> Value { if again { v["again"] = json!(true) } v }
fn read_sheet(s: &mut Sheet, jobs: &mut Jobs<Todo>, cx: &mut Cx, outlets: bool) {
    let Some(d) = s.device.clone() else { return };
    if s.one.due(ONE).is_some() { jobs.start(Todo::One(d.clone()), cx.run("ovrc", "device", json!({ "id": d }))) }
    if outlets && s.outlets.due(OUTLETS).is_some() { jobs.start(Todo::Outlets(d.clone()), cx.run("ovrc", "outlets", json!({ "device": d }))) }
}
/// However it is written: with colons, with lines, or without anything between.
fn same_mac(a: &str, b: &str) -> bool {
    let plain = |t: &str| t.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_ascii_lowercase();
    let a = plain(a);
    a.len() == 12 && a == plain(b)
}
const AGAIN: &str = "Signing in again...";
const TAKE_OVER: &str = "Take over a system...";
/// The engine asks: its question is in the detail, with its number.
fn wants_yes(e: &AreaError) -> bool { e.code == "needs_yes" && e.detail.as_ref().is_some_and(|d| !s(d, "ask").is_empty()) }
fn title(p: &Place) -> String { if p.name.is_empty() || p.name == p.customer { p.customer.clone() } else { format!("{}, {}", p.customer, p.name) } }
fn copy(ui: &Ui, t: &str) { ui.ctx().copy_text(t.into()); kit::toast::ok(ui.ctx(), format!("Copied {t}")) }
/// One line of the details. A click copies it.
fn fact(ui: &mut Ui, label: &str, v: &str) {
    if v.is_empty() { return }
    ui.horizontal(|ui| {
        let w = scaled(104.0);
        ui.allocate_ui_with_layout(vec2(w, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(w); controls::hint(ui, label) });
        let r = ui.add(egui::Label::new(RichText::new(v).font(if matches!(label, "Address" | "MAC address" | "Serial number") { mono() } else { body() })).truncate().selectable(true).sense(egui::Sense::click()));
        if r.on_hover_text(format!("{v}\nClick to copy")).clicked() { copy(ui, v) }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_mac_address_however_it_is_written() {
        assert!(same_mac("00:0F:FF:00:00:03", "000fff000003") && same_mac("00-0f-ff-00-00-03", "00:0F:FF:00:00:03"));
        assert!(!same_mac("", "") && !same_mac("00:0F", "00:0F") && !same_mac("00:0F:FF:00:00:03", "00:0F:FF:00:00:04"));
    }
    #[test]
    fn a_restarted_device_is_back_only_after_it_was_gone() {
        let mut f = Follow { id: "a".into(), name: "Rack Switch".into(), since: Instant::now(), next: Instant::now(), gone: false };
        let t = Duration::from_secs;
        assert_eq!(f.see("online", t(3)), Seen::Wait, "it has not gone down yet");
        assert_eq!(f.see("", t(8)), Seen::Wait, "no answer from OvrC says nothing about the device");
        assert_eq!(f.see("online", t(12)), Seen::Wait);
        assert_eq!(f.see("offline", t(20)), Seen::Wait);
        assert_eq!(f.see("online", t(90)), Seen::Back);
        assert_eq!(f.see("offline", t(300)), Seen::Late);
    }
    #[test]
    fn the_question_has_the_words_of_the_engine() {
        let c = Change::Outlet { device: "a".into(), outlet: json!(3), name: "Modem".into(), what: "off", network: false };
        assert_eq!(c.call(), ("outlet_set", json!({ "device": "a", "outlet": 3, "do": "off" })), "only the question: nothing is sent");
        let q = json!({ "ask": "q1", "op": "outlet_set", "device": "a", "outlet": 3, "do": "off", "name": "Modem" });
        assert_eq!(Change::of(&q).unwrap().call(), c.call(), "the same, whoever asked");
        let c = |what| Change::Outlet { device: "a".into(), outlet: json!(3), name: "Modem".into(), what, network: true }.call().0;
        assert_eq!((c("off"), c("restart"), c("on")), ("outlet_network", "outlet_network", "outlet_set"), "what cuts the house off has an op for a person only");
        assert!(Change::of(&json!({ "op": "register" })).is_none());
        assert_eq!(Change::Restart { device: "a".into(), name: "x".into() }.call(), ("restart", json!({ "device": "a" })));
    }
}
