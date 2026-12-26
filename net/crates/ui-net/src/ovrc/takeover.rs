//! "Take over a system": one guided job that makes a system his that another dealer looked after. The plan with the words is
//! `native/OVRC-TAKEOVER.md`, part 5. It asks what the case is, shows only the road that fits, and one step at a time.
//!
//! * Where a takeover on site stands is never remembered here: `takeover_state` of the engine says it, also after the window was
//!   closed or the program was started again. So the window can be closed at any moment.
//! * Every change is a question of the engine first ([`Doing`]), and only a click here says yes to it. What cannot be taken back
//!   stands on the page before the question, and in the question.
//! * What came of it is shown in the engine's words, and "done" only when it was read back.
//!
//! `start.rs`: the questions and the road. `site.rs`: on site. `anywhere.rs`: customers who chose him, and what Control4 still
//! wants. `owner.rs`: the new homeowner. `shapes.rs`: the answers.
mod anywhere;
mod owner;
pub(super) mod shapes;
mod site;
mod start;

use super::newjob_form;
use super::shapes::{Customers, Devices, Kept, read, same_name, trouble};
use crate::room::scaled;
use area::{AreaError, AreaResult, Cx, Jobs, Value, json};
use egui::{Align, Context, FontId, Layout, RichText, Sense, Stroke, Ui, vec2};
use kit::controls::Tone;
use kit::theme::{body_medium, semibold, small};
use kit::{Icon, colors, controls, dialog, sizes, states};
use shapes::*;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// So often it looks how far something is while somebody waits for it.
const OFTEN: Duration = Duration::from_secs(15);
const MINUTE: Duration = Duration::from_secs(60);
const SELDOM: Duration = Duration::from_secs(5 * 60);
const RARELY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    // the questions
    Mine, Which, Owner, Control4, Can, Road,
    // on site
    Bring, Place, Device, Plug, Search, Take, Left, Tidy,
    // from anywhere
    Tell, Wait, Who, Accepted,
    // the new homeowner
    Overview, Unregister, New, Move, Old, Register, Hand,
    // beside the roads
    Single, Still,
}
use Page::*;
const SITE: &[(Page, &str)] = &[(Bring, "What you need"), (Place, "Temporary place"), (Device, "Your Pro device"), (Plug, "Plug it in"), (Search, "Search the house"), (Take, "Take it over"), (Left, "What is left to do"), (Tidy, "Tidy up")];
const ANYWHERE: &[(Page, &str)] = &[(Tell, "What the customer does"), (Wait, "Who chose you"), (Who, "Accept him"), (Accepted, "What is left to do")];
const OWNER: &[(Page, &str)] = &[(Overview, "What happens"), (Unregister, "Off the old account"), (New, "The new customer"), (Move, "Move the gear"), (Old, "The old location"), (Register, "Register again"), (Hand, "Hand it over")];
/// Without a Control4 controller nothing is registered.
const DETAILS: &[(Page, &str)] = &[(Overview, "What happens"), (New, "The new customer"), (Move, "Move the gear"), (Old, "The old location")];

/// What the search for one of his own locations is for.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Pick { #[default] Mine, /** Where his Pro device goes. */ Place, /** The new homeowner's. */ NewHome, Single }

/// The answers to the questions.
#[derive(Clone, Default, PartialEq, Debug)]
struct Case { mine: Option<bool>, /** Which location of his it is. */ place: String, new_owner: Option<bool>, control4: Option<bool>, can: Option<bool> }

/// The controller a takeover is about, as far as another page knew it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct About { address: String, name: String, mac: String }
impl About {
    pub fn of(v: &Value) -> Option<About> { let t = |k: &str| v[k].as_str().unwrap_or("").trim().to_string(); Some(About { address: t("address"), name: t("name"), mac: t("mac") }).filter(|a| *a != About::default()) }
    fn says(&self) -> String {
        let mac = match self.mac.as_str() { m if m.len() == 12 && m.is_ascii() => (0..6).map(|i| &m[i * 2..i * 2 + 2]).collect::<Vec<_>>().join(":"), m => m.into() };
        let at = [(" at ", &self.address), (", MAC address ", &mac)].iter().filter(|x| !x.1.is_empty()).map(|x| format!("{}{}", x.0, x.1)).collect::<String>();
        if self.name.is_empty() { format!("This is about the controller{at}.") } else { format!("This is about \"{}\", the controller{at}.", self.name) }
    }
}

/// A change that is asked for: the op that puts the question.
#[derive(Clone, Debug)]
pub struct Doing { op: &'static str, args: Value }
impl Doing {
    fn new(op: &'static str, args: Value) -> Doing { Doing { op, args } }
    /// The title of its question, the word on the button, and whether something is lost by it.
    fn words(&self) -> (&'static str, &'static str, bool) {
        match (self.op, self.args["do"].as_str().unwrap_or("")) {
            ("takeover_start", _) => ("Search this house?", "Search the house", true),
            ("takeover_finish", _) => ("Make this house yours?", "Take it over", true),
            ("takeover_cleanup", "device") => ("Back into your inventory?", "Put it into my inventory", false),
            ("takeover_cleanup", "scan") | ("location_scan", _) => ("Look over the network once?", "Look", false),
            ("takeover_cleanup", "location") => ("Delete the temporary location?", "Delete", true),
            ("takeover_cleanup", _) => ("Delete the temporary customer?", "Delete", true),
            ("customer_new", _) => ("Make this customer?", "Make it", false),
            ("customer_change", _) => ("Change this customer?", "Change it", false),
            ("location_new", _) => ("Make this location?", "Make it", false),
            ("hub_claim", _) => ("Use this device?", "Yes, use it", false),
            ("pending_accept", _) => ("Accept this customer?", "Yes, accept", false),
            ("pending_deny", _) => ("Decline this customer?", "Decline", true),
            ("account_resolve", _) => ("Put this right at Control4?", "Put it right", true),
            ("unregister", _) => ("Take it off the account?", "Take it off", true),
            ("device_move", _) => ("Move this device?", "Move it", false),
            ("location_delete", _) => ("Delete this location?", "Delete", true),
            ("customer_delete", _) => ("Delete this customer?", "Delete", true),
            ("register_new", _) => ("Register it to a new account?", "Register", true),
            ("handoff_send", _) => ("Send the invitation?", "Send it", true),
            _ => ("Withdraw the invitation?", "Withdraw it", true),
        }
    }
    /// The ops of this window, for a question that an AI asked for.
    fn of(q: &Value) -> Option<Doing> {
        const ALL: &[&str] = &["takeover_start", "takeover_finish", "takeover_cleanup", "customer_new", "customer_change", "location_new", "location_scan", "location_delete", "customer_delete", "hub_claim", "device_move", "pending_accept", "pending_deny", "account_resolve", "unregister", "register_new", "handoff_send", "handoff_cancel"];
        ALL.iter().find(|o| q["op"] == **o).map(|op| Doing::new(op, q.clone()))
    }
}

/// A question on screen.
struct Question { doing: Doing, ask: String, says: String, warnings: Vec<String>, /** What has to be typed. */ word: String, typed: String, /** An AI asked for it. */ strange: bool }
impl Question {
    fn new(doing: Doing, d: &Value) -> Question {
        let t = |k: &str| d[k].as_str().unwrap_or("").to_string();
        Question { doing, ask: t("ask"), says: t("says"), warnings: d["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect(), word: t("type"), typed: String::new(), strange: false }
    }
    /// The question itself, what follows it, and the sentence that says it is final.
    fn parts(&self) -> (String, String, Option<&'static str>) {
        const FINAL: &[&str] = &["We cannot undo this.", "You can't take that back.", "It cannot be brought back."];
        let (head, rest) = self.says.split_once("? ").map_or((self.says.clone(), String::new()), |(a, b)| (format!("{a}?"), b.to_string()));
        let last = FINAL.iter().find(|f| rest.contains(**f)).copied();
        let rest = last.map_or(rest.clone(), |f| rest.replacen(f, "", 1)).replace("  ", " ");
        (head, rest.trim().into(), last)
    }
    /// `Some(true)`: yes. `Some(false)`: closed, and that is a no.
    fn show(&mut self, ctx: &Context) -> Option<bool> {
        let (title, yes, lost) = self.doing.words();
        let (head, rest, last) = self.parts();
        let ready = self.word.is_empty() || same_name(&self.typed, &self.word);
        let (mut go, mut no) = (false, false);
        let open = dialog::show(ctx, title, wide(ctx, 500.0), |ui| {
            if self.doing.op == "handoff_send" { crate::ovrc::newjob_ask::big(ui, self.doing.args["email"].as_str().unwrap_or("")) }
            if self.strange { controls::hint(ui, "An AI asked for this. Only you can answer."); }
            ui.add(egui::Label::new(RichText::new(&head).font(body_medium()).color(colors().strong)).wrap());
            ui.add_space(2.0);
            if !rest.is_empty() { para(ui, &rest) }
            ui.add_space(4.0);
            if let Some(t) = last { states::note(ui, Icon::Error, t) }
            for w in &self.warnings { states::note(ui, Icon::Warning, w) }
            if !self.word.is_empty() {
                ui.add_space(6.0);
                if self.doing.op == "handoff_send" { type_word(ui, "Type the address to go on:", &self.word, &mut self.typed, "The address") } else { type_word(ui, "Type this to go on:", &self.word, &mut self.typed, "The word") }
            }
        }, |ui| {
            go = controls::button_with(ui, Icon::None, yes, if lost { Tone::Danger } else { Tone::Primary }, ready, "Type the word first").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if go { Some(true) } else if no || !open { Some(false) } else { None }
    }
}

enum Todo {
    /** The address of the old location, for the new owner. */ OldPlace(String), /** What the open project knows. */ Project,
    All, State(String), Ready, Advice, Inventory, Find, Button, Waiting, Needs(String), Every, Gear(String), Controllers(String), Handing(String), Others(String), Registering,
    Forget, /** Puts the question. Nothing is sent by it. */ Ask(Doing), /** The person said yes. */ Yes(Doing), /** Or no. */ No,
}

/// The button at the right end of the window: the one thing to do on this page.
struct Act { text: String, tone: Tone, on: bool, why: String, run: Run }
type Run = Box<dyn FnOnce(&mut Takeover, &mut Cx)>;
fn act(text: &str, run: impl FnOnce(&mut Takeover, &mut Cx) + 'static) -> Option<Act> { Some(Act { text: text.into(), tone: Tone::Primary, on: true, why: String::new(), run: Box::new(run) }) }
impl Act {
    fn only(mut self, on: bool, why: &str) -> Act { (self.on, self.why) = (on, why.into()); self }
    fn tone(mut self, t: Tone) -> Act { self.tone = t; self }
}

/// What the tab has to do.
#[derive(Default)]
pub struct Out { pub signed_out: Option<AreaError>, /** The list of customers is another one now. */ pub customers: bool, /** Show this location. */ pub place: Option<String>, /** The window with its name, address and notifications. */ pub settings: Option<String> }

/// What came of the last change.
struct Came { done: Option<bool>, says: String, small: String, /** It went along to the next page once. That is enough. */ old: bool }

#[derive(Default)]
pub struct Takeover {
    jobs: Jobs<Todo>,
    /// Takeovers this computer remembers. It also says whether this engine knows the job at all.
    all: Kept<AllJobs>,
    waiting: Kept<Waiting>,
    /// What Control4 still wants, by location.
    needs: HashMap<String, Kept<Needs>>,
    every: Kept<AllNeeds>,
    needs_at: String,

    open: bool,
    page: Option<Page>,
    road: &'static [(Page, &'static str)],
    case: Case,
    about: Option<About>,
    advice: Kept<Advice>,
    pick: Pick,
    find: String,
    /// After the takeover the house gets a new owner, too.
    then_owner: bool,

    ready: Kept<Ready>,
    job: Option<String>,
    state: Kept<State>,
    /// The page of the last state: when it is another one, the window goes there.
    at: Option<Page>,
    /// The last step that was told while the window was closed.
    told_step: String,
    place: start::NewPlace,
    inventory: Kept<Inventory>,
    hub: site::HubForm,
    chosen: Option<String>,
    unfolded: HashSet<String>,
    /// The answer to the yes, with the proof.
    finished: Option<Told>,
    gear: Kept<Devices>,
    gear_at: String,
    /// The Pro device stays in the house.
    stays: bool,
    /// The real first and last name, phone and email of a customer who was only made for the takeover, and has the house now.
    real: [String; 4],
    /// The person said that the Pro device is plugged in at the customer's house. OvrC only knows that it is online, and not where.
    there: bool,
    /// "Done" with something that should not stay like this.
    leave: Option<kit::Ask<()>>,
    /// Does OvrC tell him when something goes down in the house? Nothing: not known yet. The tab reads it.
    pub tells: Option<bool>,
    /// Another window of the tab stands before this one.
    pub covered: bool,

    who: anywhere::Who,
    accepted: Option<Told>,
    company: Option<String>,
    /// The name was put in from OvrC once: who empties the field means it.
    company_read: bool,
    /// The location of the open project in OvrC, and its name with the customer's. The tab knows it.
    pub house: (String, String),
    others: Kept<Others>,
    others_at: String,
    owner: owner::NewOwner,

    question: Option<Question>,
    asked: Option<String>,
    over: Vec<String>,
    came: Option<Came>,
    error: Option<String>,
    /// This one is done: the engine may forget it.
    forget: Option<String>,
    out: Out,
}

impl Takeover {
    /// This engine knows how to take a system over. Without it there is no button that leads nowhere.
    pub fn there(&self) -> bool { self.all.now.is_some() }
    /// It was asked whether it does.
    pub fn known(&self) -> bool { self.there() || self.all.error.is_some() }

    /// What was begun and is not over, below the title of the tab: nobody has to look for it after a restart of the program.
    pub fn strip(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.open || !self.there() { return }
        let mut go = None;
        for j in self.all.now.iter().flat_map(|a| &a.jobs) {
            let name = start::job_name(j);
            let s = self.state.now.as_ref().filter(|s| s.job == j.job && Some(&j.job) == self.job.as_ref());
            let now = match s.map(|s| s.step.as_str()) { Some("searching") => "The house is being searched", Some("found") => "The search is done. Choose the location", Some("nothing") => "The search found nothing", Some("finishing") => "It was asked for, and has to show up on your list", _ => start::job_says(j) };
            crate::room::line(ui, Some((Icon::History, colors().info)), &format!("Taking over {}: {}.", name.trim_matches('"'), now));
            controls::toolbar(ui, |ui| if controls::named(controls::button(ui, Icon::None, "Go on"), &format!("Go on with {name}")).clicked() { go = Some(j.job.clone()) });
        }
        if let Some(j) = go { self.go_on(&j) }
        if self.owner.kept(cx) {
            crate::room::line(ui, Some((Icon::History, colors().info)), "A house gets a new owner, and that is not done yet.");
            controls::toolbar(ui, |ui| if controls::named(controls::button(ui, Icon::None, "Go on"), "Go on with the new homeowner").clicked() { self.go_on_owner(cx) });
        }
    }

    /// A name may be another one now.
    pub fn renamed(&mut self) { self.state.again(); self.all.again() }
    /// The house that was taken over, while the page is open that says what is left to do there.
    pub fn left_in(&self) -> Option<String> { self.state.now.as_ref().filter(|_| self.open && self.page == Some(Left)).and_then(|s| s.house.as_ref()).map(|h| h.id.clone()) }

    // ------------------------------------------------------------ opened from the tab

    /// From the beginning, with the first question. About a controller that another page named, it is known that another
    /// dealer has it and that it is Control4.
    pub fn start(&mut self, about: Option<About>) {
        self.begin(if about.is_some() { Case { mine: Some(false), control4: Some(true), ..Default::default() } } else { Case::default() });
        self.about = about;
    }
    /// OvrC says of this location or account that another dealer has it. `customer_may`: he can choose his dealer himself.
    pub fn start_known(&mut self, customer_may: bool) { self.begin(Case { mine: Some(false), control4: Some(true), can: (!customer_may).then_some(false), ..Default::default() }) }
    fn begin(&mut self, case: Case) {
        (self.case, self.about, self.open, self.road, self.then_owner) = (case, None, true, &[], false);
        (self.find, self.came, self.error, self.finished, self.chosen, self.stays) = Default::default();
        self.hub = Default::default();
        self.all.again();
        self.ask_next();
    }
    /// Go on with one that this computer remembers.
    pub fn go_on(&mut self, job: &str) {
        self.set_job(job);
        self.about = None;
        (self.open, self.road, self.at, self.page) = (true, SITE, None, Some(Bring));
        (self.came, self.error) = (None, None);
        self.state.again();
    }
    fn set_job(&mut self, job: &str) {
        if self.job.as_deref() != Some(job) { (self.state, self.at, self.finished, self.chosen, self.stays, self.told_step, self.hub, self.real, self.there) = Default::default(); }
        self.job = Some(job.into());
    }
    pub fn accept(&mut self, c: &Chose) { self.who = anywhere::Who::new(c); self.look_at(ANYWHERE, Who) }
    pub fn deny(&mut self, cx: &Cx, c: &Chose) { self.want(cx, Doing::new("pending_deny", json!({ "who": c.who }))) }
    pub fn put_right(&mut self, cx: &Cx, location: &str, n: &Need) { self.want(cx, Doing::new("account_resolve", json!({ "location": location, "type": n.kind }))) }
    /// Go on with the new homeowner that this computer remembers.
    pub fn go_on_owner(&mut self, cx: &mut Cx) { if self.owner.load(cx) { self.look_at(if self.owner.control4 { OWNER } else { DETAILS }, if self.owner.to.is_empty() { Overview } else { Move }) } }
    fn look_at(&mut self, road: &'static [(Page, &'static str)], p: Page) { (self.open, self.road, self.page, self.came, self.error) = (true, road, Some(p), None, None) }
    fn close(&mut self) { (self.open, self.came, self.error) = (false, None, None); self.all.again() }

    /// A question that this window asked itself, or is about to show.
    pub fn mine(&self, ask: &str) -> bool { self.busy() || self.asked.as_deref() == Some(ask) || self.over.iter().any(|o| o == ask) }
    /// A question that an AI asked for. False: it is none of this window's.
    pub fn knows(q: &Value) -> bool { Doing::of(q).is_some() }
    pub fn show_strange(&mut self, q: &Value) { if let Some(d) = Doing::of(q) { let mut q = Question::new(d, q); q.strange = true; self.put(q) } }
    pub fn say_no(&mut self, cx: &Cx, ask: String) { self.jobs.start(Todo::No, cx.run("ovrc", "answer", json!({ "ask": ask, "yes": false }))); self.over.push(ask) }

    /// OvrC wants the sign-in first. Nothing goes out later by itself.
    pub fn signed_out(&mut self) { (self.question, self.asked, self.owner.chain) = (None, None, false) }
    pub fn signed_in(&mut self) {
        // A yes that is still on its way stays.
        if !self.jobs.running(|t| matches!(t, Todo::Yes(_))) { self.jobs = Jobs::default() }
        (self.all.anew(), self.waiting.anew(), self.every.anew(), self.advice.anew(), self.ready.anew(), self.state.anew(), self.inventory.anew(), self.gear.anew(), self.others.anew());
        self.needs.clear();
        self.owner.anew();
        self.hub.anew();
    }

    // ------------------------------------------------------------ changes

    fn busy(&self) -> bool { self.jobs.running(|t| matches!(t, Todo::Ask(_) | Todo::Yes(_))) }
    fn sending(&self) -> bool { self.jobs.running(|t| matches!(t, Todo::Yes(_))) }
    /// First the question. Nothing is sent by this.
    fn want(&mut self, cx: &Cx, d: Doing) {
        if self.busy() { return }
        (self.came, self.error) = (None, None);
        self.jobs.start(Todo::Ask(d.clone()), cx.run("ovrc", d.op, d.args));
    }
    fn put(&mut self, q: Question) {
        self.asked = Some(q.ask.clone());
        self.question = Some(q);
    }
    fn answers(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            if matches!(todo, Todo::No) { continue }
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) {
                if matches!(todo, Todo::Yes(_)) { self.error = Some("It was not sent, because OvrC wanted the sign-in first. Press it again.".into()) }
                self.out.signed_out = Some(e.clone());
                continue
            }
            match todo {
                Todo::No => {}
                Todo::OldPlace(l) => self.owner.old_place(&l, r),
                Todo::Project => match r { Ok(v) => if !self.owner.form.from_project(&v, true) { cx.ok("The open project has nothing that is of use here") }, Err(e) => cx.error(&e) },
                Todo::All => self.all.take(r),
                Todo::State(j) => if self.job.as_ref() == Some(&j) { self.state.take(r); self.moved(cx) },
                Todo::Ready => self.ready.take(r),
                Todo::Advice => self.advice.take(r),
                Todo::Inventory => self.inventory.take(r),
                Todo::Find => self.hub.found(r),
                Todo::Button => self.hub.pressed(r),
                Todo::Waiting => self.waiting.take(r),
                Todo::Needs(l) => self.needs.entry(l).or_default().take(r),
                Todo::Every => self.every.take(r),
                Todo::Gear(l) => if self.gear_at == l { self.gear.take(r) } else { self.gear.anew() },
                Todo::Controllers(l) => self.owner.controllers_came(&l, r),
                Todo::Handing(l) => self.owner.handing_came(&l, r),
                Todo::Others(l) => if self.others_at == l { self.others.take(r) } else { self.others.anew() },
                Todo::Registering => self.owner.registering_came(r),
                Todo::Forget => match r { Ok(_) => self.all.again(), Err(e) => self.error = Some(oops(&e)) },
                Todo::Ask(d) => match r {
                    Err(e) if needs_yes(&e) => self.put(Question::new(d, e.detail.as_ref().unwrap_or(&Value::Null))),
                    Err(e) => self.fails(cx, &d, &e),
                    // Nothing was to ask: it is so already.
                    Ok(v) => self.did(cx, &d, v),
                },
                Todo::Yes(d) => match r {
                    // Something changed since, or it was open too long: the question once more.
                    Err(e) if needs_yes(&e) => { self.error = Some(e.message.clone()); self.put(Question::new(d, e.detail.as_ref().unwrap_or(&Value::Null))) }
                    Err(e) if e.code == "question_over" => self.want(cx, d),
                    Err(e) => self.fails(cx, &d, &e),
                    Ok(v) => self.did(cx, &d, v),
                },
            }
        }
    }
    fn fails(&mut self, cx: &Cx, d: &Doing, e: &AreaError) {
        let t = if e.code == "timeout" { "There was no answer in time. It may have been sent all the same. Look how it is now before you do it again.".into() } else { oops(e) };
        if !self.open { cx.error(&AreaError::new(e.status, &e.code, t.clone())) }
        self.error = Some(t);
        self.owner.failed(d, e);
        self.look_again(d);
    }
    fn did(&mut self, cx: &mut Cx, d: &Doing, v: Value) {
        let t: Told = match read(v) { Ok(t) => t, Err(e) => return self.fails(cx, d, &e) };
        let small = [if t.ovrc_says.is_empty() { String::new() } else { format!("OvrC says: \"{}\"", t.ovrc_says) }, t.note.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        if !self.open { if t.done == Some(true) { cx.ok(t.says.clone()) } else { kit::toast::warn(cx.ctx, t.says.clone()) } }
        self.came = Some(Came { done: t.done, says: t.says.clone(), small, old: false });
        // On a page with several things "there" and "it" say too little.
        let what = match (d.op, d.args["do"].as_str().unwrap_or("")) { ("hub_claim", _) => Some("Your Pro device is in the temporary location."), ("takeover_cleanup", "device") => Some("Your Pro device is in your inventory."), ("takeover_cleanup", "location") => Some("The temporary location is gone."), ("takeover_cleanup", "customer") => Some("The temporary customer is gone."), _ => None };
        if t.done == Some(true) && let (Some(says), Some(c)) = (what, &mut self.came) { c.says = format!("Done. {says}") }
        self.look_again(d);
        // The page itself says that it runs, or that the house is his.
        if matches!(d.op, "takeover_start" | "takeover_finish") && t.done == Some(true) && t.note.is_empty() && t.ovrc_says.is_empty() { self.came = None }
        match d.op {
            "customer_new" if d.args["temporary"] == true => if !t.job.is_empty() { self.set_job(&t.job); self.road = SITE },
            "customer_new" => self.owner.made(cx, &t),
            "takeover_use" => { self.came = None; self.set_job(&t.job); self.road = SITE }
            "hub_claim" => if t.done == Some(true) { self.hub = Default::default() },
            "takeover_start" => { self.chosen = None; if let Ok(s) = read::<State>(t.state) && !s.step.is_empty() { self.state.now = Some(s); self.moved(cx) } }
            "takeover_finish" => self.finished = Some(t),
            "device_move" if self.page == Some(Tidy) => self.stays = t.done == Some(true),
            "device_move" => self.owner.moved(&t),
            "pending_accept" => { self.accepted = Some(t); if self.open { self.page = Some(Accepted) } }
            "location_delete" => self.owner.old_gone |= t.done == Some(true),
            "location_scan" => self.owner.scanned |= t.sent,
            "register_new" => { self.came = None; self.owner.sent = Some(Instant::now()) }
            _ => {}
        }
    }
    /// What stands on the page about it is old now.
    fn look_again(&mut self, d: &Doing) {
        (self.state.again(), self.all.again(), self.ready.again(), self.gear.again());
        self.owner.again();
        match d.op {
            "hub_claim" => self.inventory.again(),
            "pending_accept" | "pending_deny" => { self.waiting.again(); self.out.customers = true }
            "account_resolve" => { self.needs.values_mut().for_each(Kept::again); self.every.again() }
            "customer_new" | "customer_change" | "location_new" | "location_delete" | "customer_delete" | "takeover_finish" | "takeover_cleanup" => self.out.customers = true,
            _ => {}
        }
        if d.op == "takeover_finish" { self.needs.clear() }
    }
    /// A new state came: the window goes where the takeover is, and says so when it is closed.
    fn moved(&mut self, cx: &Cx) {
        let Some(s) = &self.state.now else { return };
        let p = site::page_of(s, self.there);
        if self.at != Some(p) {
            self.at = Some(p);
            if self.road == SITE && self.page != Some(Tidy) {
                self.came.take_if(|c| std::mem::replace(&mut c.old, true));
                self.page = Some(p)
            }
        }
        if !self.open && !self.told_step.is_empty() && self.told_step != s.step {
            match s.step.as_str() {
                "found" => cx.ok("The search of the house is done. Go on in the tab OvrC"),
                "nothing" => kit::toast::warn(cx.ctx, "The search is done and found nothing of another dealer"),
                "finished" => cx.ok(s.says.clone()),
                _ => {}
            }
        }
        self.told_step = s.step.clone();
    }

    // ------------------------------------------------------------ reads

    fn read(&mut self, cx: &Cx, todo: Todo, op: &'static str, a: Value) { self.jobs.start(todo, cx.run("ovrc", op, a)) }
    fn wanted(&mut self, cx: &mut Cx) {
        if self.all.due(SELDOM).is_some() { self.read(cx, Todo::All, "takeover_state", json!({})) }
        if !self.there() { return }
        let shown = self.page.filter(|_| self.open);
        let on = |p: Page| shown == Some(p);
        let (road, bring, device, wait, left, needs) = (on(Road), on(Bring), on(Device), on(Wait) || on(Tell), on(Left), on(Still));
        // Which other Pro devices the house has, and whether its hub can look.
        if on(Tidy) && let Some(h) = self.state.now.as_ref().and_then(|s| s.house.as_ref()).map(|h| h.id.clone()) { self.want_gear(cx, &h, MINUTE) }
        if self.waiting.due(if wait { MINUTE } else { SELDOM }).is_some() { self.read(cx, Todo::Waiting, "pending", json!({})) }
        // One that searches is followed, also with the window closed and after a restart of the program.
        if self.job.is_none() && !self.open { let j = self.all.now.iter().flat_map(|a| &a.jobs).find(|j| j.waits).map(|j| j.job.clone()); if let Some(j) = j { self.set_job(&j) } }
        let follow = self.open && self.road == SITE || self.all.now.iter().flat_map(|a| &a.jobs).any(|j| j.waits && Some(&j.job) == self.job.as_ref());
        if let Some(j) = self.job.clone().filter(|_| follow) && self.state.due(OFTEN).is_some() { self.read(cx, Todo::State(j.clone()), "takeover_state", json!({ "job": j })) }
        if road && self.advice.due(Duration::MAX).is_some() { let a = self.case.args(); self.read(cx, Todo::Advice, "takeover_advice", a) }
        if (bring || on(Tell)) && self.ready.due(MINUTE).is_some() { self.read(cx, Todo::Ready, "takeover_ready", json!({})) }
        if device && self.inventory.due(MINUTE).is_some() { self.read(cx, Todo::Inventory, "inventory", json!({})) }
        if device && let Some(a) = self.hub.button_due() { self.read(cx, Todo::Button, "hub_button", a) }
        if left && let Some(h) = self.state.now.as_ref().and_then(|s| s.house.as_ref()).map(|h| h.id.clone()) { self.want_gear(cx, &h, SELDOM); self.want_needs(cx, &h) }
        if on(Accepted) && let Some(l) = self.accepted.as_ref().map(|t| t.location.id.clone()).filter(|l| !l.is_empty()) { self.want_needs(cx, &l) }
        if needs { if self.needs_at.is_empty() { if self.every.due(SELDOM).is_some() { self.read(cx, Todo::Every, "account_needs", json!({})) } } else { let l = self.needs_at.clone(); self.want_needs(cx, &l) } }
        if on(Single) && !self.others_at.is_empty() && self.others.due(SELDOM).is_some() { let l = self.others_at.clone(); self.read(cx, Todo::Others(l.clone()), "other_devices", json!({ "location": l })) }
        if self.open && (self.road == OWNER || self.road == DETAILS) { self.owner_wants(cx) }
    }
    fn want_gear(&mut self, cx: &Cx, location: &str, age: Duration) {
        if location.is_empty() { return }
        if self.gear_at != location { (self.gear, self.gear_at) = (Kept::default(), location.into()) }
        if let Some(again) = self.gear.due(age) { let mut a = json!({ "location": location }); if again { a["again"] = json!(true) } self.read(cx, Todo::Gear(location.into()), "devices", a) }
    }
    /// What Control4 wants for this location. The page of the location asks for it, too.
    pub fn want_needs(&mut self, cx: &Cx, location: &str) {
        if !self.there() || location.is_empty() { return }
        if self.needs.entry(location.into()).or_default().due(RARELY).is_some() { self.read(cx, Todo::Needs(location.into()), "account_needs", json!({ "location": location })) }
    }

    // ------------------------------------------------------------ the window

    /// Call it in every frame: it reads, follows a search, and draws the window or the question.
    pub fn frame(&mut self, cx: &mut Cx, customers: Option<&Customers>) -> Out {
        self.answers(cx);
        if self.out.signed_out.is_none() {
            self.wanted(cx);
            if let Some(j) = self.forget.take() { self.job = self.job.take().filter(|x| *x != j); self.read(cx, Todo::Forget, "takeover_forget", json!({ "job": j })) }
            // The question stands alone: a no leads back to the window.
            if let Some(q) = &mut self.question {
                if let Some(yes) = q.show(cx.ctx) && let Some(q) = self.question.take() {
                    self.asked = None;
                    (self.came, self.error) = (None, None);
                    if yes {
                        let mut a = json!({ "ask": q.ask, "yes": true });
                        if !q.word.is_empty() { a["typed"] = json!(q.typed.trim()) }
                        self.over.push(q.ask);
                        self.jobs.start(Todo::Yes(q.doing), cx.run("ovrc", "answer", a));
                    } else { self.owner.chain = false; self.say_no(cx, q.ask) }
                }
            } else if self.leave.is_some() { if kit::Ask::show(&mut self.leave, cx.ctx).is_some() { self.finish_site() } }
            else if self.open && !self.covered { self.window(cx, customers) }
        }
        std::mem::take(&mut self.out)
    }
    /// Where "Back" leads.
    fn before(&self) -> Option<Page> {
        let p = self.page?;
        // He only looked at giving it up.
        if p == Tidy && let Some(at) = self.at.filter(|a| !matches!(a, Left | Tidy)) { return Some(at) }
        if let Some(i) = self.road.iter().position(|s| s.0 == p) {
            if i > 0 { return (p != Accepted).then(|| self.road[i - 1].0) }
            return self.case.whole().then_some(Road);
        }
        match p {
            Mine => None,
            Which => Some(match self.pick { Pick::Mine | Pick::Single => Mine, Pick::Place => Place, Pick::NewHome => New }),
            Owner => Some(if self.case.mine == Some(true) { Which } else { Mine }),
            Control4 => Some(Owner),
            Can => Some(Control4),
            Road => Some(if self.case.asks_can() { Can } else { Control4 }),
            _ => Some(Mine),
        }
    }
    fn back(&mut self, p: Page) {
        (self.came, self.error) = (None, None);
        // Beside a road, or before it.
        if !self.road.iter().any(|s| s.0 == p) { self.road = &[] }
        self.page = Some(p);
    }
    fn go(&mut self, p: Page) { (self.came, self.error) = (None, None); self.page = Some(p) }
    /// The next step of this road.
    fn next(&mut self) { if let Some(p) = self.page && let Some(i) = self.road.iter().position(|s| s.0 == p) && let Some(n) = self.road.get(i + 1) { self.go(n.0) } }
    /// This step is behind him: he only looks back at it.
    fn behind(&self, p: Page) -> bool { let at = |p: Page| SITE.iter().position(|s| s.0 == p); self.at.is_some_and(|now| at(p) < at(now)) }

    fn window(&mut self, cx: &mut Cx, customers: Option<&Customers>) {
        let ctx = cx.ctx;
        let page = self.page.unwrap_or(Mine);
        let (back, sending, asking) = (self.before(), self.sending(), self.busy());
        let road = self.road;
        // A job that this computer remembers can be left alone.
        let later = self.job.is_some() && road == SITE || (road == OWNER || road == DETAILS) && self.owner.begun();
        let main = std::cell::RefCell::new(None);
        let (mut close, mut goes_back, mut press) = (false, false, false);
        let w = wide(ctx, if road.is_empty() { 600.0 } else { 860.0 });
        let title = if road == ANYWHERE { "Customers who chose you" } else if road == OWNER || road == DETAILS { "New homeowner" } else if page == Still { "What Control4 still wants" } else { "Take over a system" };
        let stay = dialog::show(ctx, title, w, |ui| {
            // It does not jump from step to step.
            ui.set_min_height((ctx.content_rect().height() - 220.0).clamp(120.0, scaled(400.0)));
            let mut a = None;
            if road.is_empty() { self.page(ui, cx, page, customers, &mut a) }
            else if ui.available_width() < scaled(620.0) {
                let i = road.iter().position(|s| s.0 == page);
                if let Some(i) = i { controls::hint(ui, &format!("Step {} of {}: {}", i + 1, road.len(), road[i].1)); ui.add_space(4.0); }
                self.page(ui, cx, page, customers, &mut a);
            } else {
                ui.horizontal_top(|ui| {
                    let side = scaled(178.0);
                    ui.allocate_ui_with_layout(vec2(side, 0.0), Layout::top_down(Align::LEFT), |ui| { ui.set_width(side); self.steps(ui, page) });
                    ui.add_space(14.0);
                    ui.vertical(|ui| { ui.set_width(ui.available_width()); self.page(ui, cx, page, customers, &mut a) });
                });
            }
            *main.borrow_mut() = a;
        }, |ui| {
            if let Some(a) = main.borrow().as_ref() { press = controls::button_with(ui, Icon::None, &a.text, a.tone, a.on && !asking, if asking { "One moment..." } else { &a.why }).clicked() }
            if back.is_some() { goes_back = controls::button_with(ui, Icon::None, "Back", Tone::Normal, !sending, "It is being sent").clicked() }
            // Why the button is grey, without having to point at it.
            if asking { states::busy(ui) } else if let Some(a) = main.borrow().as_ref().filter(|a| !a.on) { crate::room::help(ui, &a.why); }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                close = controls::button_with(ui, Icon::None, if later { "Close, go on later" } else { "Close" }, Tone::Quiet, true, "").clicked();
            });
        });
        if press && let Some(a) = main.into_inner() { (a.run)(self, cx) }
        else if goes_back && let Some(p) = back { self.back(p) }
        if close || !stay { self.close() }
    }
    /// The road at the left: what is done, where he is, what comes.
    fn steps(&self, ui: &mut Ui, page: Page) {
        let c = colors();
        let here = self.road.iter().position(|s| s.0 == page).unwrap_or(0);
        let far = if self.road == SITE {
            let at = self.at.and_then(|p| self.road.iter().position(|s| s.0 == p)).unwrap_or(0);
            // Who gives it up never did the steps between: they get no tick.
            if page == Tidy && self.state.now.as_ref().is_some_and(|s| s.house.is_none()) { at } else { at.max(here) }
        } else { here };
        ui.spacing_mut().item_spacing.y = 3.0;
        for (i, (_, name)) in self.road.iter().enumerate() {
            let (r, said) = ui.allocate_exact_size(vec2(ui.available_width(), sizes().control), Sense::hover());
            said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, *name));
            if i == here { ui.painter().rect_filled(r, 6, c.hover); }
            let at = egui::pos2(r.left() + 14.0, r.center().y);
            if i < far && i != here { Icon::Check.paint(ui.painter(), at, 13.0, c.ok) } else { ui.painter().text(at, egui::Align2::CENTER_CENTER, (i + 1).to_string(), small(), if i == here { c.strong } else { c.muted }); }
            ui.painter().text(egui::pos2(r.left() + 28.0, r.center().y), egui::Align2::LEFT_CENTER, *name, if i == here { body_medium() } else { kit::theme::body() }, if i == here { c.strong } else { c.muted });
        }
    }
    fn page(&mut self, ui: &mut Ui, cx: &mut Cx, page: Page, customers: Option<&Customers>, a: &mut Option<Act>) {
        ui.spacing_mut().item_spacing.y = 6.0;
        if let Some(t) = self.about.as_ref().filter(|_| road_to_it(page)) { quiet(ui, &t.says()); ui.add_space(2.0) }
        if let Some(t) = &self.error { states::note(ui, Icon::Error, t); ui.add_space(4.0) }
        if let Some(t) = &self.came {
            states::note(ui, if t.done == Some(true) { Icon::Ok } else { Icon::Warning }, &t.says);
            if !t.small.is_empty() { ui.add(egui::Label::new(RichText::new(&t.small).font(small()).color(colors().muted)).wrap().selectable(true)); }
            ui.add_space(4.0);
        }
        if self.sending() { ui.horizontal(|ui| { states::busy(ui); ui.label("Sent to OvrC. Looking what came of it. Leave the program open."); }); ui.add_space(4.0); }
        match page {
            Mine => self.mine_page(ui, cx),
            Which => self.which_page(ui, cx, customers),
            Owner => self.owner_page(ui),
            Control4 => self.control4_page(ui),
            Can => self.can_page(ui),
            Road => self.road_page(ui, a),
            Bring => self.bring_page(ui, a),
            Place => self.place_page(ui, a),
            Device => self.device_page(ui, cx, a),
            Plug => self.plug_page(ui, a),
            Search => self.search_page(ui, a),
            Take => self.take_page(ui, cx, a),
            Left => self.left_page(ui, cx, a),
            Tidy => self.tidy_page(ui, cx, a),
            Tell => self.tell_page(ui, cx, a),
            Wait => self.wait_page(ui, cx),
            Who => self.who_page(ui, customers, a),
            Accepted => self.accepted_page(ui, cx, a),
            Overview => self.overview_page(ui, customers, a),
            Unregister => self.unregister_page(ui, cx, customers, a),
            New => self.new_page(ui, cx, a),
            Move => self.move_page(ui, cx, customers, a),
            Old => self.old_page(ui, cx, customers, a),
            Register => self.register_page(ui, cx, a),
            Hand => self.hand_page(ui, cx, a),
            Single => self.single_page(ui, customers),
            Still => self.needs_page(ui, cx),
        }
        if self.can_give_up() { ui.add_space(6.0); if controls::link(ui, "Give this takeover up").on_hover_text("Your Pro device goes back, and the temporary customer is deleted. Each step asks first.").clicked() { self.go(Tidy) } }
    }
}

// ------------------------------------------------------------ small things for all pages

/// The pages where it helps to read which house it is about.
fn road_to_it(p: Page) -> bool { matches!(p, Mine | Owner | Control4 | Can | Road | Place | Search | Take) }
fn needs_yes(e: &AreaError) -> bool { e.code == "needs_yes" && e.detail.as_ref().is_some_and(|d| !d["ask"].as_str().unwrap_or("").is_empty()) }
/// A no of the engine, with OvrC's own words when it has some.
fn oops(e: &AreaError) -> String {
    let own = e.detail.as_ref().and_then(|d| d["ovrc_says"].as_str()).filter(|t| !t.is_empty()).map(|t| format!(" OvrC says: \"{t}\"")).unwrap_or_default();
    format!("{}{own}", e.message)
}
/// A width that has its room in this window.
fn wide(ctx: &Context, w: f32) -> f32 { scaled(w).min(ctx.content_rect().width() - 40.0) }
fn para(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(text).wrap()); }
fn quiet(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(RichText::new(text).font(small()).color(colors().muted)).wrap()); }
fn head(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(RichText::new(text).font(FontId::new(sizes().font + 3.0, semibold())).color(colors().strong)).wrap()); ui.add_space(2.0); }
/// Short lines with a mark in front.
fn points(ui: &mut Ui, icon: Icon, all: &[&str]) {
    for t in all { ui.horizontal_top(|ui| { icon.show_with(ui, sizes().icon, icon.hue()); ui.add(egui::Label::new(*t).wrap()); }); }
}
/// A big button with a sentence below its name: one of the answers to a question.
fn way(ui: &mut Ui, icon: Icon, title: &str, text: &str) -> bool { card(ui, icon, title, text, false, true) }
fn card(ui: &mut Ui, icon: Icon, title: &str, text: &str, chosen: bool, can: bool) -> bool {
    let (c, w) = (colors(), ui.available_width());
    let t = ui.painter().layout(title.into(), body_medium(), if can { c.strong } else { c.muted }, w - 56.0);
    let x = (!text.is_empty()).then(|| ui.painter().layout(text.into(), small(), c.muted, w - 56.0));
    let high = t.size().y + x.as_ref().map_or(0.0, |x| x.size().y + 2.0) + 20.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, high.max(sizes().control + 8.0)), if can { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| if chosen { egui::WidgetInfo::selected(egui::Role::RadioButton, can, true, title) } else { egui::WidgetInfo::labeled(egui::Role::Button, can, title) });
    let line = if chosen { Stroke::new(2.0, c.accent) } else { Stroke::new(1.0, if resp.hovered() && can { c.line_strong } else { c.line }) };
    ui.painter().rect(r, 7, if resp.hovered() && can { c.hover } else { c.pane }, line, egui::StrokeKind::Inside);
    if resp.has_focus() { ui.painter().rect_stroke(r.shrink(2.0), 6, Stroke::new(1.0, c.accent), egui::StrokeKind::Inside); }
    icon.paint(ui.painter(), egui::pos2(r.left() + 24.0, r.center().y), 20.0, if can { icon.hue() } else { c.faint });
    let left = r.left() + 46.0;
    let top = r.center().y - (high - 20.0) / 2.0;
    let below = top + t.size().y + 2.0;
    ui.painter().galley(egui::pos2(left, top), t, c.strong);
    if let Some(x) = x { ui.painter().galley(egui::pos2(left, below), x, c.muted); }
    if can { resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() } else { false }
}
/// Something that is read, or why it could not be. True: try again.
fn waits<T>(ui: &mut Ui, k: &Kept<T>, text: &str) -> bool where Kept<T>: Failing {
    match k.failed() {
        Some(e) => { let (title, text) = trouble(e); states::note(ui, Icon::Error, &format!("{title}. {text}")); controls::button(ui, Icon::Refresh, "Try again").clicked() }
        None => { ui.horizontal(|ui| { states::busy(ui); ui.label(text); }); false }
    }
}
trait Failing { fn failed(&self) -> Option<&AreaError>; }
impl<T: serde::de::DeserializeOwned> Failing for Kept<T> { fn failed(&self) -> Option<&AreaError> { self.error.as_ref().filter(|_| !self.busy()) } }
fn type_word(ui: &mut Ui, text: &str, word: &str, typed: &mut String, name: &str) {
    ui.horizontal_wrapped(|ui| { ui.label(text); ui.label(RichText::new(word).font(body_medium()).color(colors().strong)); });
    controls::named(controls::start_here(controls::field(ui, typed, "", 0.0)), name);
}
/// One line of a form. What is to be said about it stands beside its name: inside the empty field it reads as if it were filled in.
fn entry(ui: &mut Ui, label: &str, text: &mut String, more: &str) {
    controls::row(ui, &if more.is_empty() { label.to_string() } else { format!("{label} ({more})") }, |ui| { let w = ui.available_width(); controls::named(controls::field(ui, text, "", w), label) });
}
/// He, or a customer without a name.
fn some<'a>(name: &'a str, or: &'a str) -> &'a str { if name.trim().is_empty() { or } else { name } }
fn count(n: i64, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {many}") } }
