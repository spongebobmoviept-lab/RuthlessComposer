//! The window "New job": from a new customer to his own Control4 account, one step after the other. Every step looks at OvrC
//! and not at a note, so what is done already shows as done, and the job can be left and taken up again on any day. Only the ids of the
//! locations with an open job are remembered. The plan is slice 1 of OVRC-FULL.md; the ops are in engine-newjob.md.
//!
//! Every change is a question of the engine first (`newjob_ask.rs`). Registering to an account from the list is the window of
//! `register.rs`; that one also looks whether a new account came to be.
use super::newjob_ask::{Asking, Came, How, Named, Said, how};
use super::fits::Open;
use super::newjob_form::{Form, Where, is_mail, put};
use super::shapes::{Controller, Controllers, Customers, Devices, Kept, trouble};
use super::{Place, title};
use crate::list::ago;
use area::{AreaError, Cx, Jobs, Msg, Value, json};
use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use kit::theme::{body, body_medium, small};
use kit::{Icon, colors, controls, dialog, sizes, states};
use serde::Deserialize;
use std::time::{Duration, Instant};

/// The settings remember which locations have an open job, and that a new account was seen to work.
const OPEN: &str = "net.ovrc_jobs";
pub const PROVEN: &str = "net.ovrc_new_account_worked";
const LIST: Duration = Duration::from_secs(45);
/// The ID button: this often it is looked whether somebody pressed it, and so long when OvrC does not say.
const PRESS: Duration = Duration::from_secs(3);
const PRESSES: Duration = Duration::from_secs(300);
/// A Director that was switched on: this often, and so long, it is looked whether it runs.
const START: Duration = Duration::from_secs(10);
const STARTS: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step { Customer, Controller, Director, Account, HandOver, Check }
const STEPS: [(Step, &str); 6] = [(Step::Customer, "Customer and location"), (Step::Controller, "Controller"), (Step::Director, "Director"), (Step::Account, "Account and registering"), (Step::HandOver, "Hand over to the owner"), (Step::Check, "Look at everything")];
impl Step { fn at(self) -> usize { STEPS.iter().position(|s| s.0 == self).unwrap_or(0) } fn next(self) -> Step { STEPS[(self.at() + 1).min(5)].0 } fn back(self) -> Step { STEPS[self.at().saturating_sub(1)].0 } }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mark { Done, Open, /** Sent, and somebody else has to do something. */ Waits, /** Not read yet. */ Reading }

#[derive(Clone, Copy, PartialEq)]
enum Do { Make, Change, Add, Director, New, HandOff, Withdraw }
impl Do { fn step(self) -> Step { match self { Do::Make | Do::Change => Step::Customer, Do::Add => Step::Controller, Do::Director => Step::Director, Do::New => Step::Account, Do::HandOff | Do::Withdraw => Step::HandOver } } }
enum Todo { Controllers, Devices, Where, Box(String), Awake(String), Account(String), HandOff, Net, Find(String), Press(String), Project }
pub enum Out { Stay, Close, SignedOut(AreaError), /** Read the customers again. */ Customers, /** There is a customer or a location that was not there before. */ Made(String), /** Open the window that registers to an account of the list. */ Register(String, Place), /** A registration was sent: look whether it works. */ Watch(String, Place), /** What stands about the location is old now. */ Changed, /** The job is over: show the location. */ Finish(String), /** The invitation is withdrawn: on with unregistering this controller. */ Unregister(String, Place) }

/// What OvrC knows of a MAC address.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Found { mac: String, name: String, model: String, kind: String, /** `Some(false)`: a hub, a switch, anything else. */ controller: Option<bool>, /** `Some(false)`: OvrC does not let it go where it is. */ can_move: Option<bool>, why_not: String, whose: String, ways: Vec<String>, attempt: String, timeout: u64, says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Press { ready: Option<bool>, says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct HandOff { pub status: String, pub can: Vec<String>, pub says: String, /** Where the open invitation went, when OvrC says it. */ pub email: String, /** The customer's own address, as OvrC has it. */ pub customer_email: String }
/// The devices on the network where this computer is.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Net { devices: Vec<NetDevice> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct NetDevice { ip: String, mac: String, name: String, kind: String, model: String }
/// One controller that could be the one.
struct Near { mac: String, what: String, more: String, now: bool }

/// What the program itself found on the controller it is connected to.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Box_ { empty: Option<bool>, says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Awake { on: Option<bool>, says: String }
/// The button was or was not pressed yet.
struct Button { since: Instant, next: Instant, ready: bool, late: bool }

#[derive(Default)]
struct Pick { mac: String, asked: String, found: Kept<Found>, number: String, name: String, button: Option<Button> }

pub struct NewJob {
    asking: Asking<Do>,
    jobs: Jobs<Todo>,
    step: Step,
    /// Go to the first step that is open, as soon as it is known which one that is.
    jump: bool,
    form: Form,
    saving: super::saving::Saving,
    /// This one was sent, and it is not known whether it took: when it shows up on the list, the job goes on.
    unsure: Option<String>,
    place: Option<Place>,
    controllers: Kept<Controllers>,
    devices: Kept<Devices>,
    account: Kept<Controller>,
    /// The address, as OvrC has it.
    at: Kept<Where>,
    /// The fields of the address are open.
    fix: bool,
    empty: Kept<Box_>,
    /// The Director was switched on: since when, when to look, and what it said.
    waking: Option<(Instant, Instant, String)>,
    /// It runs now: the page behind the window does not know that yet.
    woke: bool,
    /// OvrC has a free account with this name: a person wants a new one all the same.
    another: bool,
    handoff: Kept<HandOff>,
    net: Kept<Net>,
    pick: Pick,
    /// A new account, or one of the list. Nothing: nobody chose yet.
    new: Option<bool>,
    sent_new: bool,
    /// The invitation was sent to this address from here.
    mailed: String,
    /// His email was filled in once: what a person makes of it stays.
    filled: bool,
    /// This controller shall be unregistered, and the open invitation stood in the way.
    then_unregister: Option<String>,
    /// It began with "New customer...", and not with a location that was there.
    fresh: bool,
    /// The controller this program is connected to: its MAC address and name.
    pub here: Option<(String, String)>,
    /// The location of the open project in OvrC, and its name with the customer's.
    pub house: (String, String),
    said: Vec<(Step, Said)>,
    /// Closed, with something typed that would be a pity to lose; or the person is on another page for a moment.
    pub hidden: bool,
    pub away: bool,
}

/// The locations with an open job.
pub fn open_jobs(cx: &Cx) -> Vec<String> { cx.settings.get(OPEN).and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect() }
fn remember(cx: &mut Cx, location: &str, open: bool) {
    let mut all = open_jobs(cx);
    all.retain(|l| l != location);
    if open { all.push(location.into()) }
    cx.settings.set(OPEN, json!(all));
}
fn plain_mac(t: &str) -> String { t.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_ascii_uppercase() }
fn mac_shown(t: &str) -> String { plain_mac(t).as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(":") }
/// The controller of a location that is registered: never a secondary one.
fn main_of(c: &Controllers) -> Option<&Controller> { c.controllers.iter().find(|c| c.role == "primary").or_else(|| c.controllers.iter().find(|c| c.role != "secondary")) }
/// What the project on a controller means for the job. A box fresh out of the factory has none.
pub fn on_it(c: &Controller) -> Option<(Icon, &'static str)> {
    if c.project.yes() { Some((Icon::Info, "There is a project on this controller. Nothing here clears it.")) }
    else if c.project.no() && c.this_one && c.director.yes() { Some((Icon::Ok, "There is no project on this controller: it is fresh out of the box, or somebody cleared it. That is fine, registering does not need one. Build the project or load one whenever you like.")) }
    else if c.project.no() { Some((Icon::Info, "OvrC sees no project on this controller. For a new one that is right, and there is nothing to do. Was it in use somewhere before? Then look yourself first.")) }
    else { None }
}
/// It was registered, but not through OvrC.
pub fn elsewhere(c: &Controller) -> bool { c.believes.yes() && c.registered.no() }
pub const ELSEWHERE: &str = "This controller says that it is registered, but OvrC has no account for it. It was probably registered in Composer or with the 10-digit code. Tools > Account Services is the place for that kind.";

impl NewJob {
    pub fn new() -> NewJob { NewJob { fresh: true, ..NewJob::empty() } }
    fn empty() -> NewJob {
        NewJob { asking: Asking::default(), jobs: Jobs::default(), step: Step::Customer, jump: false, form: Form::default(), saving: Default::default(), unsure: None, place: None, controllers: Kept::default(), devices: Kept::default(), account: Kept::default(), at: Kept::default(), fix: false, empty: Kept::default(), waking: None, woke: false, another: false, handoff: Kept::default(), net: Kept::default(), pick: Pick::default(), new: None, sent_new: false, mailed: String::new(), filled: false, then_unregister: None, fresh: false, here: None, house: Default::default(), said: vec![], hidden: false, away: false }
    }
    /// Go on with a location that is there. `step`: this one, or the first one that is open.
    pub fn at(place: Place, step: Option<Step>) -> NewJob { NewJob { step: step.unwrap_or(Step::Controller), jump: step.is_none(), place: Some(place), ..NewJob::empty() } }
    pub fn then_unregister(mut self, device: Option<String>) -> NewJob { self.then_unregister = device; self }
    /// At the step of the account, with a new one chosen.
    pub fn new_account(place: Place) -> NewJob { NewJob { new: Some(true), ..NewJob::at(place, Some(Step::Account)) } }
    /// It is still about the customer, and something is typed.
    pub fn draft(&self) -> bool { self.place.is_none() && (self.form.begun() || self.unsure.is_some() || self.asking.busy()) }
    pub fn seen(&self) -> bool { !self.hidden && !self.away }
    /// The numbers of the questions that were answered here. Each is given once.
    pub fn over(&mut self) -> Vec<String> { std::mem::take(&mut self.asking.over) }
    pub fn busy(&self) -> bool { self.asking.busy() }
    /// Somebody has to sign in first. What was typed stays.
    pub fn signed_out(&mut self) {
        self.asking.forget();
        self.jobs = Jobs::default();
        self.again();
        self.pick.found.anew();
    }
    /// Read everything about the location again.
    pub fn again(&mut self) { (self.controllers.anew(), self.devices.anew(), self.account.anew(), self.handoff.anew(), self.at.anew(), self.empty.anew()); }

    fn main(&self) -> Option<&Controller> { main_of(self.controllers.now.as_ref()?) }
    fn mark(&self, s: Step) -> Mark {
        let yes = |b| if b { Mark::Done } else { Mark::Open };
        if self.place.is_none() || s == Step::Check { return Mark::Open }
        if s == Step::Customer { return Mark::Done }
        if self.controllers.now.is_none() { return if self.controllers.error.is_some() { Mark::Open } else { Mark::Reading } }
        let m = self.main();
        match s {
            Step::Controller => yes(m.is_some()),
            Step::Director => yes(m.is_some_and(|c| c.director.yes())),
            Step::Account => yes(m.is_some_and(|c| c.registered.yes())),
            _ => match self.handoff.now.as_ref().map(|h| h.status.as_str()) { Some("COMPLETE") => Mark::Done, Some("PENDING") => Mark::Waits, _ => Mark::Open },
        }
    }
    fn first_open(&self) -> Step { STEPS.iter().map(|s| s.0).find(|s| self.mark(*s) == Mark::Open).unwrap_or(Step::Check) }
    fn say(&mut self, step: Step, s: Option<Said>) { self.said.retain(|x| x.0 != step); if let Some(s) = s { self.said.push((step, s)) } }
    fn go(&mut self, s: Step) { (self.step, self.jump) = (s, false); }

    // ------------------------------------------------------------ answers

    fn answers(&mut self, cx: &mut Cx) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && e.code == "not_signed_in" { return Some(e.clone()) }
            match todo {
                Todo::Controllers => {
                    let had = self.main().map(|c| c.id.clone());
                    self.controllers.take(r);
                    let now = self.main().map(|c| c.id.clone());
                    if had != now { (self.account, self.empty, self.waking, self.another) = Default::default() }
                    if self.main().is_some_and(|c| c.director.yes()) { self.waking = None }
                    if self.sent_new && self.main().is_some_and(|c| c.registered.yes()) { cx.settings.set(PROVEN, true); self.sent_new = false; self.say(Step::Account, None) }
                    if self.jump { let s = self.first_open(); self.go(s) }
                }
                Todo::Devices => self.devices.take(r),
                Todo::Where => { self.at.take(r); if let Some(w) = self.at.now.as_ref().filter(|_| !self.fix) { self.form.fill(w) } }
                Todo::Box(d) => if self.main().is_some_and(|c| c.id == d) { self.empty.take(r) } else { self.empty.anew() },
                Todo::Awake(d) => if self.main().is_some_and(|c| c.id == d) && let (Some(w), Ok(a)) = (&mut self.waking, r.and_then(super::shapes::read::<Awake>)) {
                    w.2 = a.says;
                    if a.on == Some(true) { (self.waking, self.woke) = (None, true); self.empty.again(); self.say(Step::Director, None) }
                },
                Todo::Account(d) => if self.main().is_some_and(|c| c.id == d) { self.account.take(r) } else { self.account.anew() },
                Todo::HandOff => {
                    self.handoff.take(r);
                    // He typed it when he made the customer, perhaps days ago: nobody types it twice.
                    if let Some(h) = &self.handoff.now && !std::mem::replace(&mut self.filled, true) && self.form.email.trim().is_empty() { self.form.email = h.customer_email.clone() }
                }
                Todo::Net => self.net.take(r),
                Todo::Find(mac) => if self.pick.asked == mac {
                    self.pick.found.take(r);
                    if let Some(f) = &self.pick.found.now && self.pick.found.error.is_none() {
                        self.pick.name = if f.name.is_empty() { &f.model } else { &f.name }.chars().take(31).collect();
                        let press = f.whose == "free" && !f.ways.iter().any(|w| w == "number") && f.ways.iter().any(|w| w == "button");
                        self.pick.button = press.then(|| Button { since: Instant::now(), next: Instant::now(), ready: false, late: false });
                    }
                },
                // One reading that fails says nothing about the button.
                Todo::Press(mac) => if self.pick.asked == mac && let (Some(b), Ok(p)) = (&mut self.pick.button, r.and_then(super::shapes::read::<Press>)) { b.ready |= p.ready == Some(true); let _ = p.says; },
                Todo::Project => match r {
                    Ok(v) => if !self.form.from_project(&v, self.place.is_none()) { cx.ok("The open project has no address in it that is of use here") },
                    Err(e) => cx.error(&e),
                },
            }
        }
        None
    }
    fn wanted(&mut self, cx: &mut Cx) {
        let Some(l) = self.place.as_ref().map(|p| p.id.clone()) else { return };
        let of = json!({ "location": l });
        if self.controllers.due(LIST).is_some() { self.jobs.start(Todo::Controllers, cx.run("ovrc", "controllers", of.clone())) }
        if self.step == Step::Controller && self.controllers.now.is_some() && self.main().is_none() {
            if let Some(a) = self.devices.due(LIST) { self.jobs.start(Todo::Devices, cx.run("ovrc", "devices", super::args(of.clone(), a))) }
            if self.net.due(LIST).is_some() { self.jobs.start(Todo::Net, cx.run("net", "devices", json!({}))) }
        }
        if matches!(self.step, Step::Customer | Step::Account) && self.at.due(LIST).is_some() { self.jobs.start(Todo::Where, cx.run("ovrc", "location_details", of.clone())) }
        // Only the connected one can be counted.
        if let Some(d) = self.main().filter(|c| c.this_one && c.director.yes()).map(|c| c.id.clone()) && matches!(self.step, Step::Controller | Step::Director | Step::Account) && self.empty.due(LIST).is_some() { self.jobs.start(Todo::Box(d.clone()), cx.run("ovrc", "box_state", json!({ "device": d, "location": l }))) }
        if let Some((since, next, _)) = &mut self.waking {
            if since.elapsed() >= STARTS { self.waking = None; self.say(Step::Director, Some(Said { good: false, text: "The Director does not run after three minutes. On the house's own network, connect to the controller and start it in Tools > System Diagnostics. Then look again.".into(), code: String::new() })) }
            else if Instant::now() >= *next && !self.jobs.running(|t| matches!(t, Todo::Awake(_))) { *next = Instant::now() + START; if let Some(d) = self.main().map(|c| c.id.clone()) { self.jobs.start(Todo::Awake(d.clone()), cx.run("ovrc", "director_state", json!({ "device": d, "location": l }))) } }
            cx.ctx.request_repaint_after(Duration::from_secs(1));
        }
        let (id, registered) = self.main().map_or((String::new(), false), |c| (c.id.clone(), c.registered.yes()));
        if !id.is_empty() && self.step.at() >= Step::Account.at() && self.account.due(LIST).is_some() { self.jobs.start(Todo::Account(id.clone()), cx.run("ovrc", "controller", json!({ "device": id, "location": l }))) }
        if registered && self.handoff.due(LIST).is_some() { self.jobs.start(Todo::HandOff, cx.run("ovrc", "handoff_state", of)) }
        if let Some(b) = &mut self.pick.button && !b.ready && !b.late {
            let f = self.pick.found.now.clone().unwrap_or_default();
            let most = if f.timeout > 0 { Duration::from_secs(f.timeout) } else { PRESSES };
            if b.since.elapsed() >= most { b.late = true }
            else if Instant::now() >= b.next && !self.jobs.running(|t| matches!(t, Todo::Press(_))) { b.next = Instant::now() + PRESS; self.jobs.start(Todo::Press(self.pick.asked.clone()), cx.run("ovrc", "hub_button", json!({ "mac": f.mac, "attempt": f.attempt }))) }
            cx.ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    fn came(&mut self, cx: &mut Cx, c: Came<Do>) -> Out {
        match c {
            Came::SignedOut(e) => return Out::SignedOut(e),
            Came::No(_) => {}
            Came::Failed(d, e) => {
                let s = Said::failed(&e);
                let lost = matches!(e.code.as_str(), "timeout" | "no_clear_answer");
                // It may have been registered all the same: look, and send nothing twice.
                if d == Do::New && lost { self.sent_new = true; return self.watch() }
                if d == Do::Make && lost { self.unsure = Some(self.form.customer()) }
                if s.code == "account_there" { self.new = Some(false) }
                self.say(d.step(), Some(s));
                self.again();
                if d == Do::Make { return Out::Customers }
            }
            Came::Done(d, w) => {
                let s = Said::went(&w);
                match d {
                    Do::New => { self.sent_new = true; return self.watch() }
                    Do::Make => {
                        let made = !w.location.id.is_empty() && w.done == Some(true);
                        if made {
                            let customer = if w.customer.name.is_empty() { self.form.customer() } else { w.customer.name.clone() };
                            self.start(cx, Place { customer, id: w.location.id.clone(), name: w.location.name.clone(), address: String::new() });
                            self.say(Step::Controller, Some(s));
                            return Out::Made(w.location.id);
                        }
                        // The customer is there and his location is not: then only that one is missing.
                        if !w.customer.id.is_empty() && !self.form.old { (self.form.old, self.form.of) = (true, Some(Named { id: w.customer.id, name: w.customer.name })) } else { self.unsure = Some(self.form.customer()) }
                        self.say(Step::Customer, Some(Said { good: false, ..s }));
                        return Out::Customers;
                    }
                    // It takes some minutes until it runs.
                    Do::Director if w.done.is_none() && w.sent => { let now = Instant::now(); self.waking = Some((now, now + Duration::from_secs(2), String::new())); self.say(Step::Director, None) }
                    Do::Change => { if s.good { self.fix = false } self.say(Step::Customer, Some(s)); self.again(); return Out::Customers }
                    Do::HandOff => { self.mailed = self.form.email.trim().into(); self.say(Step::HandOver, Some(if s.good { Said { text: format!("Done. The invitation went to {}.", self.mailed), ..s } } else { s })) }
                    Do::Add => { if s.good { self.pick = Pick::default() } self.say(Step::Controller, Some(s)) }
                    _ => self.say(d.step(), Some(s)),
                }
                self.again();
                return Out::Changed;
            }
        }
        Out::Stay
    }
    /// The location is there: from here on the job belongs to it.
    fn start(&mut self, cx: &mut Cx, p: Place) {
        remember(cx, &p.id, true);
        (self.place, self.unsure) = (Some(p), None);
        (self.controllers, self.devices, self.account, self.handoff) = Default::default();
        self.go(Step::Controller);
    }
    fn watch(&self) -> Out { match (&self.place, self.main()) { (Some(p), Some(c)) => Out::Watch(c.id.clone(), p.clone()), _ => Out::Changed } }
    /// One that was sent without a clear answer is on the list now, once, with a location.
    fn turned_up(&mut self, cx: &mut Cx, all: Option<&Customers>) -> Option<String> {
        let name = self.unsure.clone()?;
        // A location for a customer who was there before: which one is new cannot be told apart from here.
        if self.form.old { return None }
        let hits: Vec<_> = all?.customers.iter().filter(|c| c.name.trim().eq_ignore_ascii_case(&name)).collect();
        let [c] = hits[..] else { return None };
        let l = c.locations.first()?;
        self.start(cx, Place { customer: c.name.clone(), id: l.id.clone(), name: l.name.clone(), address: l.address.clone() });
        self.say(Step::Controller, Some(Said { good: true, text: format!("{} is on your list now.", c.name), code: String::new() }));
        Some(l.id.clone())
    }

    // ------------------------------------------------------------ the window

    /// Call it in every frame, also while it is hidden: an answer may still come.
    pub fn ui(&mut self, cx: &mut Cx, all: Option<&Customers>, find: &dyn Fn(&str) -> Option<Place>) -> Out {
        if let Some(e) = self.answers(cx) { return Out::SignedOut(e) }
        self.form.work(cx);
        self.saving.work(cx);
        if std::mem::take(&mut self.woke) { self.again(); return Out::Changed }
        if let Some(c) = self.asking.ui(cx) { return self.came(cx, c) }
        if let Some(l) = self.turned_up(cx, all) { return Out::Made(l) }
        if self.asking.open() || !self.seen() { return Out::Stay }
        // As the list has it now: with its address, and with a name that was changed.
        if let Some(p) = self.place.as_ref().and_then(|p| find(&p.id)) { self.place = Some(p) }
        self.wanted(cx);
        let act = self.window(cx, all, find);
        self.act(cx, all, act)
    }
    fn window(&mut self, cx: &mut Cx, all: Option<&Customers>, find: &dyn Fn(&str) -> Option<Place>) -> Act {
        let (mut a, mut b) = (Act::None, Act::None);
        let step = self.step;
        let (label, act, on, why) = self.button(cx);
        let busy = self.asking.busy();
        let w = (cx.ctx.content_rect().width() - 48.0).min(crate::room::scaled(760.0));
        let later = self.place.is_some();
        let stay = dialog::show(cx.ctx, if self.fresh { "New customer" } else { "Set up a location" }, w, |ui| {
            let side = crate::room::scaled(178.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(side, 0.0), Layout::top_down(Align::LEFT), |ui| { ui.set_width(side); if let Some(s) = self.steps(ui) { a = Act::Step(s) } });
                ui.add_space(8.0);
                // A place of its own for each step: a field of one is never taken for a field of another.
                ui.push_id(step.at(), |ui| ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 5.0;
                    if let Some(p) = &self.place { controls::hint(ui, &title(p)); }
                    controls::heading(ui, STEPS[step.at()].1);
                    if let Some((_, s)) = self.said.iter().find(|s| s.0 == step) { s.ui(ui) }
                    let x = match step { Step::Customer => self.customer(ui, cx, all, find), Step::Controller => self.controller(ui, cx), Step::Director => self.director(ui), Step::Account => self.registering(ui, cx), Step::HandOver => self.hand_over(ui), Step::Check => self.everything(ui, all) };
                    if !matches!(x, Act::None) { a = x }
                }));
            });
        }, |ui| {
            if controls::button_with(ui, Icon::None, &label, controls::Tone::Primary, on && !busy, if busy { "One moment..." } else { &why }).clicked() { b = act }
            if step == Step::HandOver && label != "Next" && controls::button(ui, Icon::None, "Not now").clicked() { b = Act::Step(Step::Check) }
            if step != Step::Customer && controls::button(ui, Icon::Left, "Back").clicked() { b = Act::Step(step.back()) }
            if busy { states::busy(ui) } else if !on { crate::room::help(ui, &why); }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| if controls::button(ui, Icon::None, if later { "Close, go on later" } else { "Close" }).clicked() { b = Act::Close });
        });
        if !stay { return Act::Close }
        if matches!(b, Act::None) { a } else { b }
    }
    /// The steps at the left. One that can be gone to answers a click.
    fn steps(&self, ui: &mut Ui) -> Option<Step> {
        let c = colors();
        let mut hit = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (s, name)) in STEPS.iter().enumerate() {
            let (mark, on) = (self.mark(*s), *s == self.step);
            // The customer cannot be made a second time, and nothing goes without him.
            let can = self.place.is_some() || *s == Step::Customer;
            let w = ui.available_width();
            let g = ui.painter().layout(name.to_string(), if on { body_medium() } else { body() }, if on { c.strong } else if can { c.text } else { c.faint }, w - 38.0);
            let (r, resp) = ui.allocate_exact_size(vec2(w, (g.size().y + 10.0).max(sizes().control)), if can { Sense::click() } else { Sense::hover() });
            let says = match mark { Mark::Done => "done", Mark::Waits => "waits for the owner", Mark::Reading => "reading", Mark::Open => "open" };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, can, on, format!("Step {}: {name}, {says}", i + 1)));
            if on || resp.hovered() && can { ui.painter().rect_filled(r, egui::CornerRadius::same(6), if on { c.accent_soft } else { c.hover }); }
            let at = egui::pos2(r.left() + 16.0, r.center().y);
            match mark {
                Mark::Done => Icon::Ok.paint_filled(ui.painter(), at, 17.0, c.ok),
                Mark::Waits => Icon::Email.paint(ui.painter(), at, 16.0, c.info),
                Mark::Reading => states::spinner(ui, at, 13.0),
                Mark::Open => { ui.painter().circle_stroke(at, 9.0, egui::Stroke::new(1.0, if on { c.accent } else { c.line_strong })); ui.painter().text(at, egui::Align2::CENTER_CENTER, (i + 1).to_string(), small(), if can { c.muted } else { c.faint }); }
            }
            ui.painter().galley(egui::pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, c.text);
            if resp.clicked() { hit = Some(*s) }
        }
        hit
    }
    /// The one main button of the step: what it says, what it does, and why not.
    fn button(&self, cx: &Cx) -> (String, Act, bool, String) {
        let b = |l: &str, a: Act, on: bool, why: &str| (l.to_string(), a, on, why.to_string());
        let next = || b("Next", Act::Step(self.step.next()), true, "");
        let m = self.main();
        match self.step {
            Step::Customer if self.place.is_none() => b(if self.form.old { "Make the location..." } else { "Make the customer..." }, Act::Make, true, ""),
            Step::Customer if self.fixing() => b("Save the address...", Act::Save, self.at.now.is_some(), "Reading the address..."),
            Step::Controller if m.is_none() => {
                let f = self.pick.found.now.as_ref().filter(|_| self.pick.found.error.is_none() && !self.pick.asked.is_empty());
                match f {
                    None => b("Look it up", Act::Find(self.pick.mac.clone()), plain_mac(&self.pick.mac).len() == 12 && !self.pick.found.busy(), "Choose a controller, or type its MAC address"),
                    Some(f) => { let (on, why) = self.proof(f); b("Add it to the location...", Act::Add, on, why) }
                }
            }
            Step::Director => match m {
                Some(c) if self.waking.is_some() && !c.director.yes() => b("Look again", Act::Look, !self.controllers.busy(), "Reading..."),
                Some(c) if c.director.no() && c.online.yes() => b("Switch the Director on...", Act::Director, true, ""),
                Some(c) if !c.director.yes() => b("Look again", Act::Look, !self.controllers.busy(), "Reading..."),
                _ => next(),
            },
            Step::Account => match m {
                Some(c) if !c.registered.yes() && !elsewhere(c) => match self.chosen(cx) {
                    Some(true) => { let (on, why) = self.may_new(cx, c); b("Create the account and register...", Act::New, on, why) }
                    Some(false) => b("Choose the account...", Act::Pick, true, ""),
                    None => b("Go on...", Act::None, false, if !c.director.yes() { "First the Director has to run" } else if self.lacks() { "First the address has to be whole" } else { "Choose one of the two first" }),
                },
                _ => next(),
            },
            Step::HandOver => {
                let h = self.handoff.now.as_ref();
                if self.then_unregister.is_some() && h.is_some_and(|h| h.status == "NOT_SENT") { return b("Go on: unregister...", Act::Unregister, true, "") }
                if m.is_some_and(|c| c.registered.yes()) && h.is_some_and(|h| h.can.iter().any(|c| c == "send")) { b("Send the invitation...", Act::HandOff, is_mail(&self.form.email), "Type the owner's email first") }
                else { next() }
            }
            Step::Check => b("Finish", Act::Finish, true, ""),
            _ => next(),
        }
    }
    /// Is it proved that the found controller is his, as far as that is wanted?
    fn proof(&self, f: &Found) -> (bool, &'static str) {
        if f.controller == Some(false) { return (false, "This is not a controller") }
        if f.can_move == Some(false) { return (false, "OvrC does not let it be moved") }
        match f.whose.as_str() {
            "inventory" | "yours" => (true, ""),
            "free" if !self.pick.number.trim().is_empty() => (true, ""),
            "free" if self.pick.button.as_ref().is_some_and(|b| b.ready) => (true, ""),
            "free" if self.pick.button.is_some() => (false, "Press the ID button of the controller first"),
            "free" if f.ways.iter().any(|w| w == "number") => (false, "Type the number on the label first"),
            _ => (false, "This one cannot be added"),
        }
    }
    /// The fields of the address stand open: somebody wants them, or something is missing.
    fn fixing(&self) -> bool { self.fix || self.lacks() }
    /// OvrC does not register at a location without a whole address.
    fn lacks(&self) -> bool { self.at.now.as_ref().is_some_and(|w| !w.missing.is_empty()) }
    /// What is known about the project on it: counted by the program, or else what OvrC says. It stands only at the step where it matters. True: look, with a connection.
    fn project_note(&self, ui: &mut Ui, c: &Controller) -> bool {
        match &self.empty.now {
            Some(b) if c.this_one && c.director.yes() && !b.says.is_empty() => { states::note(ui, if b.empty == Some(true) { Icon::Ok } else { Icon::Info }, &b.says); false }
            _ => { if let Some((icon, t)) = on_it(c) { states::note(ui, icon, t) } !c.this_one && !c.project.yes() && c.director.yes() && controls::button(ui, Icon::Connect, "Connect and look...").on_hover_text("Connects this program to the controller. It has to be on the network where you are. Then the program looks itself whether there is a project").clicked() }
        }
    }
    /// OvrC has an account for this location that has no controller.
    fn has_account(&self) -> &str { self.account.now.as_ref().map_or("", |a| &a.registration.account_name) }
    /// Without an account there, a new one is the usual way of a new job.
    fn chosen(&self, cx: &Cx) -> Option<bool> { self.new.or_else(|| if !self.has_account().is_empty() { Some(false) } else { self.main().filter(|c| self.may_new(cx, c).0).map(|_| true) }) }
    fn may_new(&self, cx: &Cx, c: &Controller) -> (bool, &'static str) {
        if self.lacks() { (false, "The address of the location is not whole.") }
        else if !self.has_account().is_empty() { (false, "This location has a Control4 account already.") }
        else if !c.online.yes() { (false, "The controller is not online in OvrC.") }
        else if !c.director.yes() { (false, "The Director has to run first.") }
        else if c.project.no() || cx.settings.flag(PROVEN) { (true, "") }
        else if c.project.yes() { (false, "There is a project on this controller. For now a new account is made only for a controller without one: make the account on OvrC's own page, or choose one that is there.") }
        else { (false, "It is not known whether there is a project on the controller. For now a new account is made only for one without a project.") }
    }

    fn customer(&mut self, ui: &mut Ui, cx: &mut Cx, all: Option<&Customers>, find: &dyn Fn(&str) -> Option<Place>) -> Act {
        let mut act = Act::None;
        if let Some(p) = &self.place {
            states::note(ui, Icon::Ok, "The customer and the location are in OvrC.");
            let whole = self.at.now.as_ref().map(Where::line).filter(|t| !t.is_empty()).unwrap_or(p.address.clone());
            for (k, v) in [("Customer", &p.customer), ("Location", &p.name), ("Address", &whole)] { if !v.is_empty() { controls::row(ui, k, |ui| controls::value(ui, v)); } }
            let Some(w) = self.at.now.clone() else { if self.at.busy() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the address..."); }); } return act };
            if self.lacks() { states::note(ui, Icon::Warning, &format!("OvrC registers a controller only at a location with a whole address. Missing: {}.", w.lacks())) }
            if !self.fixing() { if controls::link(ui, "Change the address...").clicked() { act = Act::Fix } return act }
            let reading = self.jobs.running(|t| matches!(t, Todo::Project));
            // From here on it is the person's.
            let before = self.form.change("", &w);
            if self.form.address_ui(ui, &w, &Open::of(cx, if self.house.0 == p.id { String::new() } else { self.house.1.clone() }), reading) { act = Act::Project }
            if self.form.change("", &w) != before || reading { self.fix = true }
            return act;
        }
        let open: Vec<Place> = if self.form.begun() { vec![] } else { open_jobs(cx).iter().filter_map(|l| find(l)).take(4).collect() };
        if !open.is_empty() {
            controls::hint(ui, "Jobs that are not finished:");
            ui.horizontal_wrapped(|ui| for p in open { if controls::button(ui, Icon::Right, &format!("Go on with {}", title(&p))).clicked() { act = Act::GoOn(p) } });
            ui.add_space(4.0);
        }
        if self.unsure.is_some() { ui.horizontal(|ui| if controls::button(ui, Icon::Refresh, "Read the customers again").clicked() { act = Act::Customers }); }
        let reading = self.jobs.running(|t| matches!(t, Todo::Project));
        let (read, empty) = self.form.ui(ui, all, &Open::of(cx, self.house.1.clone()), reading);
        if read { act = Act::Project }
        if empty && !self.asking.busy() { act = Act::Clear }
        act
    }
    /// The controllers that can be seen from here: on this network, and by the hub of the location.
    fn near(&self, cx: &Cx) -> Vec<Near> {
        let host = cx.ops.status()["host"].as_str().unwrap_or("").to_string();
        let mut out: Vec<Near> = vec![];
        for d in self.net.now.iter().flat_map(|n| &n.devices).filter(|d| d.kind == "controller" && plain_mac(&d.mac).len() == 12) {
            let now = cx.ops.is_connected() && d.ip == host;
            out.push(Near { mac: plain_mac(&d.mac), what: if d.model.is_empty() { d.name.clone() } else { d.model.clone() }, more: d.ip.clone(), now });
        }
        if let Some((mac, name)) = self.here.as_ref().filter(|h| cx.ops.is_connected() && plain_mac(&h.0).len() == 12 && !out.iter().any(|o| o.mac == plain_mac(&h.0))) { out.push(Near { mac: plain_mac(mac), what: name.clone(), more: host.clone(), now: true }) }
        for d in self.devices.now.iter().flat_map(|d| &d.found).filter(|d| (d.is("CONTROL4") || d.brand.eq_ignore_ascii_case("Control4")) && plain_mac(&d.mac).len() == 12) {
            if !out.iter().any(|o| o.mac == plain_mac(&d.mac)) { out.push(Near { mac: plain_mac(&d.mac), what: d.label().into(), more: d.address.clone(), now: false }) }
        }
        out.sort_by_key(|o| !o.now);
        out
    }
    fn controller(&mut self, ui: &mut Ui, cx: &mut Cx) -> Act {
        if self.reading(ui) { return Act::Look }
        let Some(k) = &self.controllers.now else { return Act::None };
        if let Some(c) = main_of(k) {
            facts(ui, c);
            if k.controllers.len() > 1 { para(ui, "There is more than one controller in this location. Only the main one is registered; the others follow it."); }
            return Act::None;
        }
        let mut act = Act::None;
        // The added one may need a moment to show up.
        if self.said.iter().any(|s| s.0 == Step::Controller && s.1.good) && !k.controllers.is_empty() { para(ui, "OvrC does not say yet which one is the main controller.") }
        if self.pick.asked.is_empty() {
            para(ui, "Which controller belongs to this location? It has to have power and internet.");
            let near = self.near(cx);
            for n in &near {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), sizes().control + 12.0), Sense::click());
                let c = colors();
                let what = if n.what.is_empty() { "Controller" } else { &n.what };
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what}, {}", mac_shown(&n.mac))));
                ui.painter().rect(r, egui::CornerRadius::same(6), if resp.hovered() { c.hover } else { c.raised }, egui::Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
                let mut u = ui.new_child(egui::UiBuilder::new().id_salt(&n.mac).max_rect(r.shrink2(vec2(10.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
                Icon::Controller.show(&mut u);
                u.label(RichText::new(what).font(body_medium()).color(c.strong));
                controls::hint(&mut u, &[n.more.as_str(), &mac_shown(&n.mac)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   "));
                if n.now { controls::badge(&mut u, "Connected now", c.ok); }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { act = Act::Find(n.mac.clone()) }
            }
            if near.is_empty() {
                if self.net.busy() || self.devices.busy() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for controllers..."); }); }
                else { ui.horizontal_wrapped(|ui| { controls::hint(ui, "No controller was seen from here yet. In the house, scan the network, then come back."); if controls::link(ui, "Scan in Network").clicked() { act = Act::Net } }); }
            }
            ui.add_space(4.0);
            put(ui, 0.0, if near.is_empty() { "MAC address, from its label" } else { "Another one: MAC address, from its label" }, &mut self.pick.mac, "like 00:0F:FF:12:34:56", false);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter && plain_mac(&self.pick.mac).len() == 12 { act = Act::Find(self.pick.mac.clone()) }
            return act;
        }
        ui.horizontal(|ui| { Icon::Controller.show(ui); ui.label(RichText::new(mac_shown(&self.pick.asked)).font(body_medium()).color(colors().strong)); if controls::link(ui, "Another one").clicked() { act = Act::Other } });
        if let Some(e) = &self.pick.found.error { let (_, t) = trouble(e); states::note(ui, Icon::Warning, &t); return act }
        let Some(f) = self.pick.found.now.clone() else { ui.horizontal(|ui| { states::busy(ui); ui.label("Asking OvrC what it knows about this one..."); }); return act };
        let what = [f.name.as_str(), if f.model == f.name { "" } else { &f.model }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        if !what.is_empty() { para(ui, &what) }
        if f.can_move == Some(false) { states::note(ui, Icon::Warning, &format!("OvrC does not let this one be moved. {}", f.why_not)); return act }
        if f.controller == Some(false) { let k = other_kind(&f.kind); states::note(ui, Icon::Warning, &format!("This is {k}, not a controller. Look for the label on the controller itself, and type the MAC address from there.")); return act }
        let good = matches!(f.whose.as_str(), "inventory" | "free") && !(f.whose == "free" && f.ways.is_empty());
        // "Press the button now": the line below says it, and how far it is.
        if self.pick.button.is_none() { states::note(ui, if good { Icon::Info } else { Icon::Warning }, &f.says) }
        match f.whose.as_str() {
            "someone_else" => { para(ui, "If another dealer had this house before you, take the whole system over instead: \"Take over a system...\" at the top of the tab OvrC. If you bought the controller used, its last owner or dealer has to release it."); return act }
            "yours" => para(ui, "Adding it here moves it. If it is registered there, unregister it first: open that location, Control, \"Unregister...\"."),
            "free" => {
                if f.ways.iter().any(|w| w == "number") { put(ui, 0.0, "Service tag or serial number, from its label", &mut self.pick.number, "", true) }
                if let Some(b) = &mut self.pick.button {
                    if b.ready { states::note(ui, Icon::Ok, "The button was pressed. The controller is yours to add.") }
                    else if b.late { states::note(ui, Icon::Warning, "The time for the button is over."); if controls::button(ui, Icon::Refresh, "Start again").clicked() { act = Act::Find(self.pick.asked.clone()) } }
                    else { ui.horizontal(|ui| { states::busy(ui); ui.label(format!("Press the ID button on the controller once. Waiting, {} seconds so far.", b.since.elapsed().as_secs())); }); }
                }
            }
            _ => {}
        }
        if matches!(f.whose.as_str(), "free") && !f.ways.is_empty() { put(ui, 0.0, "Its name in OvrC", &mut self.pick.name, "like Main Controller", false) }
        act
    }
    fn director(&mut self, ui: &mut Ui) -> Act {
        if self.reading(ui) { return Act::Look }
        let Some(c) = self.main().cloned() else { return self.first(ui, Step::Controller, "First the controller has to be in the location.") };
        facts(ui, &c);
        let mut act = Act::None;
        if let Some((since, _, says)) = self.waking.as_ref().filter(|_| !c.director.yes()) {
            ui.horizontal_top(|ui| { states::busy(ui); ui.add(egui::Label::new(format!("OvrC took it. The Director can take some minutes to start. Looking since {} seconds. {says}", since.elapsed().as_secs())).wrap()); });
            return act;
        }
        if c.director.yes() { states::note(ui, Icon::Ok, "The Director is running, so the controller can be registered.") }
        else if !c.online.yes() { states::note(ui, Icon::Warning, "The controller is not online in OvrC, so nothing can be done with it from here. Look at its power and its network cable, then look again.") }
        else if c.director.no() {
            states::note(ui, Icon::Warning, "The Director is not running. A controller without it cannot be registered.");
            para(ui, "OvrC can switch it on. Some controllers refuse that, an EA-1 on OS 3.4.3 did.");
            para(ui, "If it does not work: be on the house's own network, connect to the controller, and start the Director in Tools > System Diagnostics. Then look again.");
            if c.this_one && controls::button(ui, Icon::Jump, "Open System Diagnostics").clicked() { act = Act::Page("tools.system") }
        } else { states::note(ui, Icon::Info, "OvrC does not say whether the Director is running. Right after a start that takes some minutes. Look again.") }
        if !c.director.yes() && c.director.no() && c.online.yes() && controls::button_with(ui, Icon::Refresh, "Look again", controls::Tone::Normal, !self.controllers.busy(), "Reading...").clicked() { act = Act::Look }
        act
    }
    fn registering(&mut self, ui: &mut Ui, cx: &mut Cx) -> Act {
        if self.reading(ui) { return Act::Look }
        let Some(c) = self.main().cloned() else { return self.first(ui, Step::Controller, "First the controller has to be in the location.") };
        if c.registered.yes() {
            let a = self.has_account();
            states::note(ui, Icon::Ok, &if a.is_empty() { "The controller is registered.".to_string() } else { format!("The controller is registered to the Control4 account \"{a}\".") });
            para(ui, "Was it the wrong account? Under Control, on the card of the controller, you can move it to another one or unregister it.");
            return Act::None;
        }
        if elsewhere(&c) { states::note(ui, Icon::Warning, ELSEWHERE); return Act::None }
        if !c.registered.no() { states::note(ui, Icon::Info, "OvrC does not say clearly whether this controller is registered."); if controls::button(ui, Icon::Refresh, "Look again").clicked() { return Act::Look } }
        if !c.director.yes() { return self.first(ui, Step::Director, "First the Director has to run.") }
        if self.lacks() { return self.first(ui, Step::Customer, &format!("OvrC registers a controller only at a location with a whole address. Missing: {}.", self.at.now.as_ref().map(Where::lacks).unwrap_or_default())) }
        para(ui, "Registering joins the controller to a Control4 account. The customer's app away from home needs that.");
        let customer = self.place.as_ref().map_or(String::new(), |p| p.customer.clone());
        let (can, why) = self.may_new(cx, &c);
        let now = self.chosen(cx);
        let has = self.has_account().to_string();
        let mut pick = None;
        ui.add_space(2.0);
        if ui.add_enabled(can, egui::RadioButton::new(now == Some(true), format!("A new account for {customer}"))).clicked() { pick = Some(true) }
        ui.indent("new", |ui| if can { small_para(ui, "Control4 makes the account while it registers the controller. You hold it until you hand it over. As far as we know nobody gets a mail by that.") } else { small_para(ui, why) });
        if ui.add(egui::RadioButton::new(now == Some(false), "An account that is there already")).clicked() { pick = Some(false) }
        ui.indent("old", |ui| small_para(ui, &if has.is_empty() { "You choose it from the list of your customers' accounts.".to_string() } else { format!("OvrC has the account \"{has}\" for this location. Choose it from the list.") }));
        if pick.is_some() { (self.new, self.another) = (pick, false) }
        // He was told of the free one: a second one only when he says so.
        if self.said.iter().any(|s| s.0 == Step::Account && s.1.code == "account_there") && controls::link(ui, "Make another new account all the same").clicked() { (self.new, self.another) = (Some(true), true) }
        if self.project_note(ui, &c) { return Act::Connect }
        if now == Some(true) && c.project.yes() && c.this_one { if self.saving.line(ui) { return Act::Page("tools.backup") } let mut b = false; ui.horizontal(|ui| b = self.saving.button(ui, "Back up first")); if b { return Act::BackUp } }
        Act::None
    }
    fn hand_over(&mut self, ui: &mut Ui) -> Act {
        if self.reading(ui) { return Act::Look }
        if !self.main().is_some_and(|c| c.registered.yes()) { return self.first(ui, Step::Account, "First the controller has to be registered. The account comes with that.") }
        let Some(h) = self.handoff.now.clone() else {
            if let Some(e) = &self.handoff.error { let (t, x) = trouble(e); states::note(ui, Icon::Warning, &format!("{t}. {x}")); if controls::button(ui, Icon::Refresh, "Look again").clicked() { return Act::Look } }
            else { ui.horizontal(|ui| { states::busy(ui); ui.label("Asking how far that is..."); }); }
            return Act::None;
        };
        let account = self.has_account().to_string();
        match h.status.as_str() {
            "COMPLETE" => { states::note(ui, Icon::Ok, "The owner has his account. There is nothing to do."); return Act::None }
            "PENDING" => states::note(ui, Icon::Info, &{ let to = [&h.email, &self.mailed].into_iter().find(|t| !t.is_empty()).map_or(String::new(), |t| format!(" at {t}")); format!("The owner is invited{to} and has not answered yet. He finds the mail in his inbox, or in the spam folder.") }),
            "EXPIRED" => states::note(ui, Icon::Warning, "The invitation ran out before the owner answered. Withdraw it, then send a new one."),
            _ => {}
        }
        if h.can.iter().any(|c| c == "cancel") {
            para(ui, "Was it the wrong address? Withdraw the invitation, then send a new one.");
            return if controls::button(ui, Icon::Undo, "Withdraw the invitation...").clicked() { Act::Withdraw } else { Act::None };
        }
        if !h.can.iter().any(|c| c == "send") { states::note(ui, Icon::Warning, if h.says.is_empty() { "OvrC does not let it be handed over now." } else { &h.says }); return Act::None }
        para(ui, &if account.is_empty() { "You hold the Control4 account now. The owner can take it over, today, later or never.".to_string() } else { format!("You hold the Control4 account \"{account}\" now. The owner can take it over, today, later or never.") });
        put(ui, 0.0, "Email of the owner", &mut self.form.email, "like owner@example.com", true);
        controls::heading(ui, "What he receives");
        para(ui, "One mail from Control4. In it he is invited to take over his account, and he chooses his own password there. After that he signs in to the Control4 app with it.");
        if self.then_unregister.is_some() { states::note(ui, Icon::Info, "No invitation is open any more, so the controller can be unregistered now."); }
        Act::None
    }
    fn everything(&mut self, ui: &mut Ui, all: Option<&Customers>) -> Act {
        if self.reading(ui) { return Act::Look }
        let mut act = Act::None;
        let Some(p) = self.place.clone() else { return act };
        let (c, m) = (colors(), self.main().cloned());
        let listed = all.map(|a| a.customers.iter().any(|c| c.locations.iter().any(|l| l.id == p.id)));
        let state = |s: Option<&super::shapes::State>, yes: &str, no: &str| match s { Some(s) if s.yes() => (Some(true), format!("{yes}{}", if s.at > 0 { format!(", read {}", ago(s.at)) } else { String::new() })), Some(s) if s.no() => (Some(false), no.to_string()), Some(_) => (None, "Not known".into()), None => (Some(false), "Not yet".into()) };
        let account = self.has_account();
        let hand = self.handoff.now.as_ref().map(|h| h.status.as_str());
        let rows: [(&str, Step, (Option<bool>, String)); 6] = [
            ("Customer and location", Step::Customer, match listed { Some(true) => (Some(true), "On your list in OvrC".into()), Some(false) => (Some(false), "Not on your list yet".into()), None => (None, "Reading...".into()) }),
            ("Controller", Step::Controller, match &m { Some(c) => (Some(true), format!("{} is in the location", c.label())), None => (Some(false), "None in the location".into()) }),
            ("Online", Step::Director, state(m.as_ref().map(|c| &c.online), "Yes", "No")),
            ("Director", Step::Director, state(m.as_ref().map(|c| &c.director), "Running", "Not running")),
            ("Registered", Step::Account, { let (is, t) = state(m.as_ref().map(|c| &c.registered), "Yes", "No"); (is, if is == Some(true) && !account.is_empty() { format!("To \"{account}\"") } else { t }) }),
            ("Handed over", Step::HandOver, match hand { Some("COMPLETE") => (Some(true), "The owner has his account".into()), Some("PENDING") => (None, "The owner is invited".into()), Some("EXPIRED") => (Some(false), "The invitation ran out".into()), _ => (None, "Not yet. You hold the account".into()) }),
        ];
        let reading = self.controllers.busy() || self.account.busy() || self.handoff.busy();
        let failed = [&self.controllers.error, &self.handoff.error].into_iter().flatten().next();
        let missing = rows.iter().take(5).filter(|r| r.2.0 != Some(true)).count();
        if reading { ui.horizontal(|ui| { states::busy(ui); ui.label("Asking OvrC about everything once more..."); }); }
        else if let Some(e) = failed { states::note(ui, Icon::Warning, &format!("Not everything could be read now. {} What stands here may be from before.", trouble(e).1)) }
        else if missing == 0 { states::note(ui, Icon::Ok, "Everything is there: OvrC was just asked, and it shows it.") } else { states::note(ui, Icon::Info, "This is what OvrC shows now. A click on a step at the left goes on with it.") }
        let high = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 20.0);
        for (name, step, (is, t)) in rows {
            ui.horizontal(|ui| {
                match is { Some(true) => Icon::Ok.show_with(ui, 16.0, c.ok), Some(false) => Icon::Offline.show_with(ui, 16.0, c.warn), None => Icon::Info.show_with(ui, 16.0, c.grey) };
                let w = crate::room::scaled(150.0);
                ui.allocate_ui_with_layout(vec2(w, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(w); ui.label(RichText::new(name).color(c.muted)) });
                ui.label(RichText::new(t).color(c.strong));
                if is == Some(false) && controls::link(ui, "Go there").clicked() { act = Act::Step(step) }
            });
        }
        ui.spacing_mut().interact_size.y = high;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if controls::button_with(ui, Icon::Refresh, "Look again", controls::Tone::Normal, !self.controllers.busy(), "Reading...").clicked() { act = Act::Look }
            if m.is_some_and(|c| c.this_one) && self.saving.button(ui, "Make a backup") { act = Act::BackUp }
        });
        if self.saving.line(ui) { act = Act::Page("tools.backup") }
        act
    }
    /// This step waits for an earlier one.
    fn first(&self, ui: &mut Ui, step: Step, why: &str) -> Act {
        states::note(ui, Icon::Info, why);
        if controls::button(ui, Icon::Left, &format!("Go to \"{}\"", STEPS[step.at()].1)).clicked() { Act::Step(step) } else { Act::None }
    }
    /// The controllers are not there yet. True: try again.
    fn reading(&self, ui: &mut Ui) -> bool {
        if self.controllers.now.is_some() { if let Some(e) = &self.controllers.error { states::note(ui, Icon::Warning, &format!("{} What stands here is from before.", trouble(e).1)) } return false }
        match &self.controllers.error {
            Some(e) => { let (t, x) = trouble(e); states::note(ui, Icon::Warning, &format!("{t}. {x}")); controls::button(ui, Icon::Refresh, "Try again").clicked() }
            None => { ui.horizontal(|ui| { states::busy(ui); ui.label("Reading what OvrC has about this location..."); }); false }
        }
    }

    // ------------------------------------------------------------ what a click does

    fn act(&mut self, cx: &mut Cx, all: Option<&Customers>, a: Act) -> Out {
        let place = self.place.clone().unwrap_or_default();
        let device = self.main().map_or(String::new(), |c| c.id.clone());
        let of = json!({ "device": device, "location": place.id });
        match a {
            Act::None => {}
            // While a change is on its way its answer has to come first.
            Act::Close => if self.asking.busy() { cx.ok("One moment, OvrC is being asked right now") } else { return Out::Close },
            Act::Step(s) => if self.place.is_some() || s == Step::Customer {
                self.go(s);
                // The end shows only what was asked now.
                if s == Step::Check { self.again(); return Out::Customers }
            },
            Act::Customers => return Out::Customers,
            Act::Clear => *self = NewJob::new(),
            Act::GoOn(p) => { *self = NewJob::at(p, None) }
            Act::Make => {
                (self.form.tried, self.form.point) = (true, true);
                if self.form.missing(all).is_empty() { let (op, a) = self.form.call(); self.say(Step::Customer, None); self.asking.want(cx, Do::Make, how(op), op, a) }
            }
            Act::Fix => self.fix = true,
            Act::Save => {
                self.form.tried = true;
                if let Some(w) = self.at.now.as_ref().filter(|_| self.form.address_good()) { let a = self.form.change(&place.id, w); self.say(Step::Customer, None); self.asking.want(cx, Do::Change, how("location_change"), "location_change", a) }
            }
            Act::Project => self.jobs.start(Todo::Project, cx.run("system", "project", json!({}))),
            Act::Find(mac) => {
                let mac = plain_mac(&mac);
                self.say(Step::Controller, None);
                self.pick = Pick { mac: mac.clone(), asked: mac.clone(), ..Default::default() };
                let _ = self.pick.found.due(Duration::ZERO);
                self.jobs.start(Todo::Find(mac.clone()), cx.run("ovrc", "hub_find", json!({ "mac": mac_shown(&mac), "location": place.id })));
            }
            Act::Other => self.pick = Pick::default(),
            Act::Add => {
                let Some(f) = self.pick.found.now.clone() else { return Out::Stay };
                let mut a = json!({ "mac": mac_shown(&self.pick.asked), "location": place.id });
                if f.whose == "free" {
                    if !self.pick.number.trim().is_empty() { a["number"] = json!(self.pick.number.trim()) } else { a["attempt"] = json!(f.attempt) }
                    if !self.pick.name.trim().is_empty() { a["name"] = json!(self.pick.name.trim()) }
                }
                self.say(Step::Controller, None);
                self.asking.want(cx, Do::Add, how("hub_claim"), "hub_claim", a);
            }
            Act::Director => { self.say(Step::Director, None); self.asking.want(cx, Do::Director, how("director_on"), "director_on", of) }
            Act::New => { self.say(Step::Account, None); self.asking.want(cx, Do::New, how("register_new"), "register_new", if self.another { json!({ "device": device, "location": place.id, "another": true }) } else { of }) }
            Act::Pick => return Out::Register(device, place),
            Act::HandOff => { self.say(Step::HandOver, None); self.asking.want(cx, Do::HandOff, How { big: self.form.email.trim().into(), ..how("handoff_send") }, "handoff_send", json!({ "location": place.id, "email": self.form.email.trim() })) }
            Act::Withdraw => { self.say(Step::HandOver, None); self.asking.want(cx, Do::Withdraw, how("handoff_cancel"), "handoff_cancel", json!({ "location": place.id })) }
            Act::Unregister => if let Some(d) = self.then_unregister.take() { return Out::Unregister(d, place) },
            Act::Connect => { self.away = true; cx.publish(Msg::Run("shell.connect".into())) }
            Act::Look => { self.controllers.again(); self.devices.again(); self.account.again(); self.handoff.again(); if self.step == Step::Check { return Out::Customers } }
            Act::Net => { self.away = true; self.net.again(); cx.publish(Msg::Show("net")) }
            Act::BackUp => self.saving.start(cx),
            Act::Page(id) => { self.away = true; cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!(id) }) }
            Act::Finish => { remember(cx, &place.id, false); return Out::Finish(place.id) }
        }
        Out::Stay
    }
}
enum Act { None, BackUp, Close, Clear, Step(Step), Customers, GoOn(Place), Make, Fix, Save, Project, Find(String), Other, Add, Director, New, Pick, HandOff, Withdraw, Unregister, /** To the controller itself, with this program. */ Connect, Look, Net, /** A page of Tools. */ Page(&'static str), Finish }

/// Something else than a controller, in words.
fn other_kind(kind: &str) -> &'static str {
    match kind.to_ascii_uppercase().as_str() { "HUB" => "a hub", "ROUTER_HUB" | "ROUTER" => "a router", "SWITCH" => "a switch", "WAP" => "an access point", "WATTBOX" => "a WattBox", "CAMERA" => "a camera", "NVR" => "a recorder", "AMPLIFIER" | "TRIADAMP" => "an amplifier", "DOORBELL" => "a doorbell", _ => "another kind of device" }
}
/// What is known about a controller, in one line, and its states.
fn facts(ui: &mut Ui, k: &Controller) {
    let c = colors();
    ui.horizontal_wrapped(|ui| {
        Icon::Controller.show_with(ui, 18.0, Icon::Controller.hue());
        ui.label(RichText::new(k.label()).font(body_medium()).color(c.strong));
        if k.this_one { controls::badge(ui, "Connected now", c.ok); }
        controls::hint(ui, &k.facts());
    });
    super::state_badges(ui, k);
}
fn para(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
fn small_para(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(RichText::new(t).font(small()).color(colors().muted)).wrap()); }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ovrc::shapes::read;
    fn job(controllers: Value, handoff: Value) -> NewJob {
        let mut j = NewJob::at(Place { customer: "Cedar Cabin".into(), id: "1".into(), name: "Home".into(), address: String::new() }, None);
        j.controllers.take(Ok(json!({ "controllers": controllers })));
        if !handoff.is_null() { j.handoff.take(Ok(json!({ "status": handoff }))) }
        j
    }
    fn one(role: &str, director: &str, registered: &str) -> Value { json!({ "id": role, "name": role, "role": role, "online": { "is": "yes" }, "director": { "is": director }, "registered": { "is": registered } }) }
    #[test]
    fn the_reads_say_where_the_job_is() {
        let at = |c: Value, h: Value| job(c, h).first_open();
        assert_eq!(NewJob::new().first_open(), Step::Customer);
        assert_eq!(at(json!([]), Value::Null), Step::Controller);
        assert_eq!(at(json!([one("secondary", "yes", "yes")]), Value::Null), Step::Controller, "a second controller is not the one");
        assert_eq!(at(json!([one("primary", "no", "no")]), Value::Null), Step::Director);
        assert_eq!(at(json!([one("primary", "unknown", "no")]), Value::Null), Step::Director, "not known is not done");
        assert_eq!(at(json!([one("primary", "yes", "no")]), Value::Null), Step::Account);
        assert_eq!(at(json!([one("primary", "yes", "yes")]), json!("NOT_SENT")), Step::HandOver);
        assert_eq!(at(json!([one("primary", "yes", "yes")]), json!("PENDING")), Step::Check);
    }
    #[test]
    fn what_is_said_about_a_fresh_box() {
        let say = |v: Value| on_it(&read::<Controller>(v).unwrap()).map_or("", |s| s.1);
        assert!(say(json!({ "project": { "is": "no" }, "director": { "is": "yes" }, "this_one": true })).contains("fresh out of the box"));
        // Only OvrC says so: that proves nothing.
        assert!(say(json!({ "project": { "is": "no" }, "director": { "is": "yes" } })).contains("look yourself first"));
        assert_eq!(say(json!({ "project": { "is": "unknown" }, "director": { "is": "no" } })), "", "nobody can look while the Director is off, and nobody asked");
        assert!(say(json!({ "project": { "is": "yes" } })).contains("Nothing here clears it"));
    }
    /// The kinds are those of OvrC's own list of devices.
    #[test]
    fn a_hub_is_no_controller() {
        assert_eq!((other_kind("HUB"), other_kind("ROUTER_HUB"), other_kind("OTHER")), ("a hub", "a router", "another kind of device"));
        let mut j = NewJob::new();
        j.pick.number = "1".into();
        let may = |controller| j.proof(&Found { whose: "free".into(), ways: vec!["number".into()], controller, ..Default::default() }).0;
        assert_eq!((may(Some(false)), may(Some(true)), may(None)), (false, true, true), "what OvrC does not say is no no");
    }
    #[test]
    fn a_mac_address_as_it_is_typed() {
        assert_eq!((plain_mac("00-0f-ff 12:34:56").as_str(), mac_shown("000fff123456").as_str()), ("000FFF123456", "00:0F:FF:12:34:56"));
    }
}
