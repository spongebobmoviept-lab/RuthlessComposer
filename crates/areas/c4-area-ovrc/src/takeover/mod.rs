//! Taking a system over from another dealer. The plan, with what is known and what is a guess: `native/OVRC-TAKEOVER.md`.
//!
//! * Nobody on our side has ever sent the changes in here. So a wrong guess has to show: the first answer of each call goes
//!   into the log with the names of its fields (`Way::first_use`), a no of OvrC reaches the person together with what was sent
//!   ([`refused`]), and an answer that looks new says so (`note` and `answer` in [`told`]).
//! * Every op that changes something only reads, and puts a question. The person's `answer` runs the same function again:
//!   everything is read once more, and only when the question would still be the same one, it is sent. Once.
//! * **Nothing is called done without the read that proves it.** `done` is true, false, or null: not known.
//! * A job outlasts the program: ids and steps in `takeover.json`, no names, no addresses.

mod accounts;
mod change;
mod details;
mod facts;
mod fresh;
mod gear;
mod hub;
mod pending;
mod router;
mod seen;
mod site;
mod tidy;
mod updates;
mod watt;
mod wifi;
mod control;
mod luma;
mod step;
mod av;
mod people;
mod own;

pub use change::Change;
#[cfg(test)]
pub use control::command_line;
use change::What;

use crate::house::{rows, text};
use crate::way::Tries;
use crate::wire::{field_names, Call, Id, Kind, Secret, Trouble};
use crate::{now, power, soft, word, write_private, Desk, KEY};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::time::Instant;

pub use accounts::{At, Fix};
pub use details::{map_find, map_link};
pub(crate) use own::terms_in;
pub(crate) use people::email as email_of;
pub(crate) use gear::for_a_person;
pub use gear::behind;
pub use pending::Goes;
pub use seen::{carries, web_pages, On};
pub use tidy::{in_words, NewPlace, Person};
pub use updates::{updating, BUSY};

/// The types of a device that can be the Pro device of a location, as OvrC's page has them.
pub const PRO: [&str; 3] = ["CONTROL4", "HUB", "ROUTER_HUB"];

/// What an open question of a takeover is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Start { job: String },
    Finish { job: String, location: Id },
    Move { device: Id, to: Option<Id>, job: Option<String> },
    Scan { location: Id, job: Option<String> },
    DeleteLocation { location: Id, job: Option<String> },
    DeleteCustomer { customer: Id, job: Option<String> },
    NewCustomer { who: Box<Person>, place: Box<NewPlace>, temporary: bool },
    NewLocation { customer: Id, place: Box<NewPlace> },
    Claim { mac: String, to: Id, job: Option<String>, number: Option<Secret>, attempt: Option<String>, name: Option<String> },
    Accept { who: String, into: Goes, notify: bool },
    Deny { who: String },
    Resolve { at: At, kind: Fix },
    Unregister { device: Id, location: Id },
    RegisterNew { device: Id, location: Id, another: bool },
    // A new job from nothing, and the road back.
    ChangeCustomer { customer: Id, to: Value },
    ChangePlace { location: Id, to: Value },
    DirectorOn { device: Id, location: Id },
    AccountMove { device: Id, location: Id, account: Option<String> },
    HandOff { location: Id, email: String, no_assist: bool, preselect: Option<String> },
    CancelHandOff { location: Id },
    /// The gear itself: names, rooms, ports, tests.
    Gear(Box<gear::Todo>),
    /// Updates of a device or a controller.
    Update(updates::Todo),
    /// The router, the hub, the own address of a device.
    Network(Box<router::Todo>),
    /// The rest of a WattBox.
    Power(Box<watt::Todo>),
    /// The Wi-Fi of a house.
    Wifi(Box<wifi::Todo>),
    /// Routines, programs, cloud backups and the rooms of a house.
    Control(Box<control::Todo>),
    /// Cameras and recorders.
    Cameras(Box<luma::Todo>),
    /// Amplifiers, mixers, MoIP and TVs.
    Av(Box<av::Todo>),
    /// The customer's app, your people, the plan of a system.
    People(Box<people::Todo>),
    /// Your own OvrC, and the rest of a house.
    Own(Box<own::Todo>),
}

impl Todo {
    /// The op that put the question.
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Start { .. } => "takeover_start",
            Todo::Finish { .. } => "takeover_finish",
            Todo::Move { job: Some(_), .. } | Todo::Scan { job: Some(_), .. } | Todo::DeleteLocation { job: Some(_), .. } | Todo::DeleteCustomer { job: Some(_), .. } => "takeover_cleanup",
            Todo::Move { .. } => "device_move",
            Todo::Scan { .. } => "location_scan",
            Todo::DeleteLocation { .. } => "location_delete",
            Todo::DeleteCustomer { .. } => "customer_delete",
            Todo::NewCustomer { .. } => "customer_new",
            Todo::NewLocation { .. } => "location_new",
            Todo::Claim { .. } => "hub_claim",
            Todo::Accept { .. } => "pending_accept",
            Todo::Deny { .. } => "pending_deny",
            Todo::Resolve { .. } => "account_resolve",
            Todo::Unregister { .. } => "unregister",
            Todo::RegisterNew { .. } => "register_new",
            Todo::ChangeCustomer { .. } => "customer_change",
            Todo::ChangePlace { .. } => "location_change",
            Todo::DirectorOn { .. } => "director_on",
            Todo::AccountMove { .. } => "account_move",
            Todo::HandOff { .. } => "handoff_send",
            Todo::CancelHandOff { .. } => "handoff_cancel",
            Todo::Gear(g) => g.op(),
            Todo::Update(u) => u.op(),
            Todo::Network(n) => n.op(),
            Todo::Power(p) => p.op(),
            Todo::Wifi(w) => w.op(),
            Todo::Control(c) => c.op(),
            Todo::Cameras(c) => c.op(),
            Todo::Av(c) => c.op(),
            Todo::People(c) => c.op(),
            Todo::Own(c) => c.op(),
        }
    }

    /// What it is about, for the screen that has it open. Never the number of a label.
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let (mut out, mut j): (Vec<(&'static str, String)>, Option<&String>) = (Vec::new(), None);
        match self {
            Todo::Start { job } => j = Some(job),
            Todo::Finish { job, location } => {
                j = Some(job);
                out.push(("location", location.to_string()));
            }
            Todo::Move { device, to, job } => {
                j = job.as_ref();
                out.push(("device", device.to_string()));
                out.extend(to.as_ref().map(|t| ("location", t.to_string())));
                out.extend(job.as_ref().map(|_| ("do", "device".to_string())));
            }
            Todo::Scan { location, job } => {
                j = job.as_ref();
                out.push(("location", location.to_string()));
                out.extend(job.as_ref().map(|_| ("do", "scan".to_string())));
            }
            Todo::DeleteLocation { location, job } => {
                j = job.as_ref();
                out.push(("location", location.to_string()));
                out.extend(job.as_ref().map(|_| ("do", "location".to_string())));
            }
            Todo::DeleteCustomer { customer, job } => {
                j = job.as_ref();
                out.push(("customer", customer.to_string()));
                out.extend(job.as_ref().map(|_| ("do", "customer".to_string())));
            }
            Todo::NewCustomer { .. } => {}
            Todo::NewLocation { customer, .. } => out.push(("customer", customer.to_string())),
            Todo::Claim { mac, to, job, .. } => {
                j = job.as_ref();
                out.extend([("mac", mac.clone()), ("location", to.to_string())]);
            }
            Todo::Accept { who, into, .. } => {
                out.push(("who", who.clone()));
                if let Goes::Existing(c) = into {
                    out.push(("customer", c.to_string()));
                }
            }
            Todo::Deny { who } => out.push(("who", who.clone())),
            Todo::Resolve { at, kind } => {
                out.push(("need", kind.key().into()));
                out.push(match at {
                    At::Location(l) => ("location", l.to_string()),
                    At::Account(x) => ("account", x.clone()),
                });
            }
            Todo::ChangeCustomer { customer, .. } => out.push(("customer", customer.to_string())),
            Todo::ChangePlace { location, .. } => out.push(("location", location.to_string())),
            Todo::AccountMove { device, location, account } => {
                out.extend([("device", device.to_string()), ("location", location.to_string())]);
                out.extend(account.as_ref().map(|a| ("account", a.clone())));
            }
            Todo::Unregister { device, location } | Todo::RegisterNew { device, location, .. } | Todo::DirectorOn { device, location } => out.extend([("device", device.to_string()), ("location", location.to_string())]),
            Todo::HandOff { location, .. } | Todo::CancelHandOff { location } => out.push(("location", location.to_string())),
            Todo::Gear(g) => out.extend(g.ids()),
            Todo::Update(u) => out.push(("device", u.device().to_string())),
            Todo::Network(n) => out.extend(n.ids()),
            Todo::Power(p) => out.extend(p.ids()),
            Todo::Wifi(w) => out.extend(w.ids()),
            Todo::Control(c) => out.extend(c.ids()),
            Todo::Cameras(c) => out.extend(c.ids()),
            Todo::Av(c) => out.extend(c.ids()),
            Todo::People(c) => out.extend(c.ids()),
            Todo::Own(c) => out.extend(c.ids()),
        }
        out.extend(j.map(|j| ("job", j.clone())));
        out
    }
}

/// One takeover, as it is kept: ids and steps, no names and no addresses.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub job: String,
    pub at: u64,
    /// The program made the customer and the location for this, so they are temporary.
    pub temporary: bool,
    pub customer: Option<String>,
    pub location: Option<String>,
    pub device: Option<String>,
    /// The search was sent, when; and OvrC said yes to it.
    pub search: Option<u64>,
    pub search_taken: bool,
    /// A running search was seen since.
    pub seen_running: bool,
    /// The location that was chosen, and when the finish was sent.
    pub chosen: Option<String>,
    pub finish: Option<u64>,
    /// The house was seen on the list after the finish.
    pub proven: bool,
    /// The devices that were in the temporary location before the search, and the locations that were on his list before the
    /// finish. What is there afterwards and not in here came with it.
    pub before: Option<Vec<String>>,
    pub had: Vec<String>,
    /// The house came under a number of its own, and not under the one that was chosen.
    pub landed: Option<String>,
    /// The search itself put the gear into the temporary location, and there was nothing to choose.
    pub moved: bool,
    pub scanned: bool,
    pub device_home: bool,
    pub location_gone: bool,
    pub customer_gone: bool,
}
impl Job {
    /// Something was sent whose end nobody has seen.
    pub fn waits(&self) -> bool {
        self.search.is_some() && !self.proven && !self.moved
    }
    /// The house that was taken over, by the number it has now.
    fn house(&self) -> Option<&String> {
        self.landed.as_ref().or(self.chosen.as_ref())
    }
    fn place(&self) -> AreaResult<Id> {
        let l = self.location.as_deref().ok_or_else(|| AreaError::conflict("There is no temporary location yet. Make it first."))?;
        Id::new(l)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

/// What is only remembered while the program runs.
#[derive(Default)]
pub struct Memory {
    /// The whole answer about what a search found, by job: names stand in it.
    found: HashMap<String, Value>,
    /// What `find` said last, by MAC address. Asking again could start the time of the ID button anew.
    finds: HashMap<String, (Instant, hub::Found)>,
    /// The last update that was started, until it is seen back.
    updating: Option<updates::Last>,
}

/// A change that may go out, and what the person is told about it.
struct Ready(Change, Told);
/// The call and the names of its fields.
#[derive(Clone)]
struct Told {
    call: String,
    fields: Vec<String>,
    /// The fields the answer has to have. `None`: nobody has ever seen this answer.
    expect: Option<&'static [&'static str]>,
    /// Only a no that proves that nothing was done is a no.
    strict: bool,
}
impl Told {
    fn json(&self) -> Value {
        json!({ "call": self.call, "fields": self.fields })
    }
    fn words(&self) -> String {
        format!("{} with {}", self.call, self.fields.join(", "))
    }
}

/// How a change went out.
enum Went {
    Yes(Value, Told),
    /// Sent, and nobody knows whether it took.
    Unknown(Trouble, Told),
}
impl Went {
    fn answer(&self) -> &Value {
        match self {
            Went::Yes(v, _) => v,
            Went::Unknown(..) => &Value::Null,
        }
    }
    fn clear(&self) -> bool {
        matches!(self, Went::Yes(..))
    }
}

/// The names in an answer, without OvrC's envelope.
fn top_names(v: &Value) -> Vec<String> {
    field_names(v).into_iter().filter(|n| n != "message" && !n.starts_with("message.")).collect()
}

/// What the person is told after a change that went out. `done`: what the read afterwards proved; `None`: not known.
fn told(went: &Went, done: Option<bool>, says: impl Into<String>, more: Value) -> Value {
    let (sent, mut out) = match went {
        Went::Yes(v, t) => {
            let names = top_names(v);
            let new: Vec<&String> = names.iter().filter(|n| t.expect.is_none_or(|e| !e.contains(&n.as_str()))).collect();
            let missing: Vec<&&str> = t.expect.unwrap_or(&[]).iter().filter(|e| !names.iter().any(|n| n == **e)).collect();
            let note = if !missing.is_empty() {
                Some(format!("OvrC's answer was not the one the program expected: {} is missing. Sent was: {}. What you see here was read afterwards.", missing.iter().map(|m| **m).collect::<Vec<_>>().join(", "), t.words()))
            } else if !new.is_empty() {
                Some(format!("OvrC's answer has something in it that is new to the program: {}. Sent was: {}.", new.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", "), t.words()))
            } else {
                None
            };
            (t, json!({ "answer": names, "note": note }))
        }
        Went::Unknown(t, s) => {
            let what = if t.clear() { "OvrC answered with an error, and that does not say whether it was done" } else { "OvrC gave no clear answer" };
            (s, json!({ "answer": t.raw.0.as_ref().map(|v| top_names(v)).unwrap_or_default(), "ovrc_says": own_words(t), "note": format!("{what}. Sent was: {}. It is never sent again by itself.", s.words()), "trouble": t.numbers() }))
        }
    };
    out["sent"] = json!(true);
    out["clear"] = json!(went.clear());
    out["done"] = json!(done);
    out["says"] = json!(says.into());
    out["call"] = sent.json();
    if let Value::Object(m) = more {
        for (k, v) in m {
            out[k] = v;
        }
    }
    out
}

/// Beside a question whose call nobody has sent before: that it is the first time, and what to do when it does not work.
fn first_time(then: &str) -> String {
    format!("First time from this program. If it does not work: {then}")
}

const NO_MAPPING: &str = "OvrC does not know your Control4 dealer sign-in yet, so it does nothing with Control4 gear for you. Link it once on OvrC's own page: your name, Company, Control4.";

/// What OvrC itself says about a no.
fn own_words(t: &Trouble) -> Option<String> {
    let v = t.raw.0.as_ref()?;
    ["internalError", "description", "title"].iter().find_map(|k| text(&v["message"], k)).map(|s| s.chars().take(300).collect())
}

/// A clear no of OvrC to a change: in plain words, with what was sent and with OvrC's own words beside it.
fn refused(t: Trouble, sent: &Told) -> AreaError {
    // Not signed in, or this program did not send it: that is said already.
    if matches!(t.kind, Kind::NotSent | Kind::SignedOut) || t.says.is_some() {
        return t.into();
    }
    let inner = t.raw.0.as_ref().map(|v| v["message"].to_string().to_lowercase()).unwrap_or_default();
    let names = t.raw.0.as_ref().map(|v| top_names(v)).unwrap_or_default();
    let detail = json!({ "http": t.http, "code": t.code, "call": sent.json(), "answer": names, "ovrc_says": own_words(&t) });
    let (code, says) = if inner.contains("dealer mapping does not exist") {
        ("no_dealer_mapping", NO_MAPPING)
    } else if inner.contains("registered automation controller") || inner.contains("registered control4 controller") {
        ("still_registered", "OvrC says a registered controller is still in it. Unregister it, or move the location's gear first.")
    } else {
        match t.kind {
            Kind::NotAllowed => ("not_allowed", "Your OvrC account may not do this."),
            Kind::NotThere => ("not_found", "OvrC does not know this any more. Look again."),
            Kind::Busy => ("busy", "OvrC has too much to do right now. Try it again in a minute."),
            Kind::CannotTalk => ("device_unreachable", "OvrC cannot talk to this device right now."),
            Kind::BadQuestion => ("bad_question", "OvrC did not understand what the program sent."),
            _ => ("refused", "OvrC said no to this."),
        }
    };
    AreaError::new(if t.kind == Kind::Busy { 429 } else { 409 }, code, format!("{says} Nothing was changed, as far as OvrC says.")).with_detail(detail)
}

/// The answer itself, or what lies one layer deeper.
fn layer(v: &Value) -> &Value {
    ["item", "data"].iter().find_map(|k| v.get(*k).filter(|x| x.is_object())).unwrap_or(v)
}
fn is(v: &Value, k: &str) -> Option<bool> {
    v.get(k).and_then(Value::as_bool)
}
fn devices(n: usize) -> String {
    if n == 1 { "1 device".into() } else { format!("{n} devices") }
}

impl Desk {
    /// The ops of this module. The name was found in the list already.
    pub async fn takeover_op(&self, op: &str, a: &Args) -> AreaResult {
        let id = |k: &str| Id::new(a.str(k)?);
        let job = || -> AreaResult<String> { Ok(self.job(a.str("job")?)?.job) };
        let todo = match op {
            "takeover_ready" => return self.takeover_ready(a).await,
            "takeover_state" => return self.takeover_state(a).await,
            "takeover_use" => return self.takeover_use(id("location")?).await,
            "takeover_forget" => return self.takeover_forget(&job()?),
            "inventory" => return self.inventory().await,
            "hub_find" => return self.hub_find(a).await,
            "hub_button" => return self.hub_button(a).await,
            "other_devices" => return self.other_devices(id("location")?).await,
            "pending" => return self.pending().await,
            "account_needs" => return self.account_needs(a).await,
            "customer_details" => return self.customer_details(&id("customer")?).await,
            "location_details" => return self.location_details(&id("location")?).await,
            "timezones" => return self.timezones().await,
            "providers" => return self.providers(a).await,
            "director_state" => return self.director_state(&id("device")?, &id("location")?).await,
            "box_state" => return self.box_state(&id("device")?, &id("location")?).await,
            "account_list" => return self.account_list(a).await,
            "handoff_state" => return self.handoff_state(id("location")?).await,
            "takeover_start" => Todo::Start { job: job()? },
            "takeover_finish" => Todo::Finish { job: job()?, location: id("location")? },
            "takeover_cleanup" => self.cleanup_step(&self.job(a.str("job")?)?, a.str("do")?)?,
            "customer_new" => Todo::NewCustomer { who: Box::new(Person::from(a)?), place: Box::new(NewPlace::from(a.value("place")?)?), temporary: a.bool_or("temporary", false)? },
            "location_new" => Todo::NewLocation { customer: id("customer")?, place: Box::new(NewPlace::from(a.value("place")?)?) },
            "location_scan" => Todo::Scan { location: id("location")?, job: None },
            "location_delete" => Todo::DeleteLocation { location: id("location")?, job: None },
            "customer_delete" => Todo::DeleteCustomer { customer: id("customer")?, job: None },
            "device_move" => Todo::Move { device: id("device")?, to: a.opt_str("location")?.map(Id::new).transpose()?, job: None },
            "hub_claim" => self.claim_from(a)?,
            "pending_accept" => pending::accept_from(a)?,
            "pending_deny" => Todo::Deny { who: a.str("who")?.trim().to_string() },
            "account_resolve" => accounts::resolve_from(a)?,
            "unregister" => Todo::Unregister { device: id("device")?, location: id("location")? },
            "register_new" => Todo::RegisterNew { device: id("device")?, location: id("location")?, another: a.bool_or("another", false)? },
            "customer_change" => Todo::ChangeCustomer { customer: id("customer")?, to: details::customer_from(a)? },
            "location_change" => Todo::ChangePlace { location: id("location")?, to: a.value("place")?.clone() },
            "director_on" => Todo::DirectorOn { device: id("device")?, location: id("location")? },
            "account_move" => Todo::AccountMove { device: id("device")?, location: id("location")?, account: a.opt_str("account")?.map(str::trim).filter(|x| !x.is_empty()).map(str::to_string) },
            "handoff_send" => accounts::hand_off_from(a)?,
            "handoff_cancel" => Todo::CancelHandOff { location: id("location")? },
            "links" => return self.links(a).await,
            "ports" => return self.ports(a).await,
            "activities" => return self.activities(a).await,
            "clients" => return self.clients(a).await,
            "overview" => return self.overview(a).await,
            "totals" => return self.totals().await,
            "reach" => return self.reach(a).await,
            "updates" => return self.updates(a).await,
            "update" => return self.update(a).await,
            "os_state" => return self.os_state(a).await,
            "reservations" => return self.reservations(a).await,
            "router" => return self.router(a).await,
            "device_net" => return self.device_net(a).await,
            "hub_care" => return self.hub_care(a).await,
            "watt_care" => return self.watt_care(a).await,
            "hosts_try" => return self.hosts_try(a).await,
            "sockets" => return self.sockets_of_house(a).await,
            "wifi" => return self.wifi(a).await,
            "wifi_net" => return self.wifi_net(a).await,
            "wifi_groups" => return self.wifi_groups(a).await,
            "control" => return self.control(a).await,
            "routines" => return self.routines(a).await,
            "routine" => return self.routine(a).await,
            "programs" => return self.programs(a).await,
            "program_log" => return self.program_log(a).await,
            "cloud_backups" => return self.cloud_backups(a).await,
            "room_setup" => return self.room_setup(a).await,
            "cameras" => return self.cameras(a).await,
            "camera" => return self.camera(a).await,
            "camera_page" => return self.camera_page(a).await,
            "camera_picture" => return self.camera_picture(a).await,
            "camera_ptz" => return self.camera_ptz(a).await,
            "recorder" => return self.recorder(a).await,
            "bridge_areas" => return self.bridge_areas(a).await,
            "recorder_sign_in" => return self.recorder_sign_in(a).await,
            "av" => return Box::pin(self.av(a)).await,
            "av_device" => return Box::pin(self.av_device(a)).await,
            "av_page" => return Box::pin(self.av_page(a)).await,
            "av_picture" => return Box::pin(self.av_picture(a)).await,
            "av_secrets" => return Box::pin(self.av_secrets(a)).await,
            "client" => return Box::pin(self.client(a)).await,
            "client_page" => return Box::pin(self.client_page(a)).await,
            "plan" => return Box::pin(self.plan(a)).await,
            "people" => return Box::pin(self.people(a)).await,
            "group_reach" => return Box::pin(self.group_reach(a)).await,
            "colleague_free" => return Box::pin(self.colleague_free(a)).await,
            "colleague_link" => return Box::pin(self.colleague_link(a)).await,
            "my_settings" => return Box::pin(self.my_settings(a)).await,
            "company_page" => return Box::pin(self.company_page(a)).await,
            "reports" => return Box::pin(self.reports(a)).await,
            "report_file" => return Box::pin(self.report_file(a)).await,
            "house_links" => return Box::pin(self.house_links(a)).await,
            "bulbs" => return Box::pin(self.bulbs(a)).await,
            "lynk" => return Box::pin(self.lynk(a)).await,
            "lutron" => return Box::pin(self.lutron(a)).await,
            "password_good" => return Box::pin(self.password_good(a)).await,
            _ => match (gear::from(op, a)?, updates::from(op, a)?, router::from(op, a)?, watt::from(op, a)?, wifi::from(op, a)?) {
                (Some(g), ..) => Todo::Gear(Box::new(g)),
                (_, Some(u), ..) => Todo::Update(u),
                (_, _, Some(n), ..) => Todo::Network(Box::new(n)),
                (.., Some(p), _) => Todo::Power(Box::new(p)),
                (.., Some(w)) => Todo::Wifi(Box::new(w)),
                _ => match (control::from(op, a)?, luma::from(op, a)?, av::from(op, a)?, people::from(op, a)?, own::from(op, a)?) {
                    (Some(c), ..) => Todo::Control(Box::new(c)),
                    (_, Some(c), ..) => Todo::Cameras(Box::new(c)),
                    (_, _, Some(c), ..) => Todo::Av(Box::new(c)),
                    (.., Some(c), _) => Todo::People(Box::new(c)),
                    (.., Some(c)) => Todo::Own(Box::new(c)),
                    _ => return Err(AreaError::unknown_op(KEY, op)),
                },
            },
        };
        self.take_over(todo, None).await
    }

    /// `said`: the question the person said yes to. Without it, or when the question is another one by now, it asks and
    /// sends nothing.
    pub async fn take_over(&self, t: Todo, said: Option<String>) -> AreaResult {
        self.not_shared(&t, said.is_some()).await?;
        match &t {
            Todo::Start { job } => self.start_search(&t, job, said).await,
            Todo::Finish { job, location } => self.take_house(&t, job, location, said).await,
            Todo::Move { device, to, job } => self.move_device(&t, device, to.as_ref(), job.as_deref(), said).await,
            Todo::Scan { location, job } => self.scan(&t, location, job.as_deref(), said).await,
            Todo::DeleteLocation { location, job } => self.delete_location(&t, location, job.as_deref(), said).await,
            Todo::DeleteCustomer { customer, job } => self.delete_customer(&t, customer, job.as_deref(), said).await,
            Todo::NewCustomer { who, place, temporary } => self.new_customer(&t, who, place, *temporary, said).await,
            Todo::NewLocation { customer, place } => self.new_location(&t, customer, place, said).await,
            Todo::Claim { mac, to, job, number, attempt, name } => {
                let how = hub::Proof { number: number.as_ref(), attempt: attempt.as_deref(), name: name.as_deref() };
                self.claim(&t, mac, to, job.as_deref(), how, said).await
            }
            Todo::Accept { who, into, notify } => self.accept(&t, who, into, *notify, said).await,
            Todo::Deny { who } => self.deny(&t, who, said).await,
            Todo::Resolve { at, kind } => self.resolve(&t, at, *kind, said).await,
            Todo::Unregister { device, location } => self.unregister(&t, device, location, said).await,
            Todo::RegisterNew { device, location, another } => self.register_new(device.clone(), location.clone(), *another, said).await,
            Todo::ChangeCustomer { customer, to } => self.change_customer(&t, customer, to, said).await,
            Todo::ChangePlace { location, to } => self.change_place(&t, location, to, said).await,
            Todo::DirectorOn { device, location } => self.director_on(&t, device, location, said).await,
            Todo::AccountMove { device, location, account } => self.account_move(device.clone(), location.clone(), account.clone(), said).await,
            Todo::HandOff { location, email, no_assist, preselect } => self.hand_off(&t, location, email, *no_assist, preselect.as_deref(), said).await,
            Todo::CancelHandOff { location } => self.cancel_hand_off(&t, location, said).await,
            Todo::Gear(g) => self.gear(g, said).await,
            Todo::Update(u) => self.updates_do(u, said).await,
            Todo::Network(n) => self.network_do(n, said).await,
            Todo::Power(p) => self.watt_do(p, said).await,
            Todo::Wifi(w) => self.wifi_do(w, said).await,
            Todo::Control(c) => self.control_do(c, said).await,
            Todo::Cameras(c) => self.cameras_do(c, said).await,
            Todo::Av(c) => Box::pin(self.av_do(c, said)).await,
            Todo::People(c) => Box::pin(self.people_do(c, said)).await,
            Todo::Own(c) => Box::pin(self.own_do(c, said)).await,
        }
    }

    /// **The one place that keeps every change here out of the house of another dealer** who only lets you in. OvrC's own page
    /// does not unregister, hand over, move or delete there. A new kind of [`Todo`] does not compile before it says here whose
    /// house it touches. Where a device is now is not known here yet: [`Desk::carry`] looks at that one.
    async fn not_shared(&self, t: &Todo, fresh: bool) -> AreaResult<()> {
        let of_job = |j: &String| self.job(j).ok().and_then(|j| j.place().ok());
        let (location, customer): (Option<Id>, Option<&Id>) = match t {
            Todo::Start { job } | Todo::Finish { job, .. } => (of_job(job), None),
            Todo::Move { to, .. } => (to.clone(), None),
            Todo::Scan { location, .. } | Todo::DeleteLocation { location, .. } | Todo::ChangePlace { location, .. } | Todo::HandOff { location, .. } | Todo::CancelHandOff { location } => (Some(location.clone()), None),
            Todo::Unregister { location, .. } | Todo::RegisterNew { location, .. } | Todo::DirectorOn { location, .. } | Todo::AccountMove { location, .. } | Todo::Claim { to: location, .. } => (Some(location.clone()), None),
            Todo::DeleteCustomer { customer, .. } | Todo::NewLocation { customer, .. } | Todo::ChangeCustomer { customer, .. } | Todo::Accept { into: Goes::Existing(customer), .. } => (None, Some(customer)),
            Todo::Resolve { at: At::Location(l), .. } => (Some(l.clone()), None),
            // By the account: `resolve` looks at the location that stands beside it.
            Todo::Resolve { at: At::Account(_), .. } => (None, None),
            Todo::NewCustomer { .. } | Todo::Accept { into: Goes::New { .. }, .. } | Todo::Deny { .. } => (None, None),
            Todo::Gear(g) => g.whose(),
            // Looked at with the device itself.
            Todo::Update(_) | Todo::Power(_) | Todo::Av(_) => (None, None),
            Todo::People(p) => p.whose(),
            Todo::Own(o) => (o.whose(), None),
            Todo::Network(n) => (n.whose(), None),
            Todo::Wifi(w) => (Some(w.whose()), None),
            Todo::Control(c) => (c.whose(), None),
            Todo::Cameras(c) => (c.whose(), None),
        };
        self.refuse_shared(location.as_ref(), customer, fresh).await
    }

    /// 409 when this location or this customer belongs to another dealer.
    pub async fn refuse_shared(&self, location: Option<&Id>, customer: Option<&Id>, fresh: bool) -> AreaResult<()> {
        if location.is_none() && customer.is_none() {
            return Ok(());
        }
        let all = self.all_customers(fresh).await?;
        let his = |c: &&crate::house::Customer| customer.is_some_and(|x| x.as_str() == c.id) || location.is_some_and(|l| c.locations.iter().any(|x| x.id == l.as_str()));
        if all.list.iter().filter(|c| c.shared).any(|c| his(&c)) {
            return Err(AreaError::new(409, "shared", crate::control4::SHARED.to_string() + " Nothing was sent."));
        }
        Ok(())
    }

    /// Go on only when the person said yes to exactly this question. In a practice run nothing is asked: it ends before the call.
    fn asked(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        if self.ctx.is_practice() || said.as_deref() == Some(says) {
            return Ok(());
        }
        Err(self.ask_person(power::Todo::Takeover(t.clone()), name, says, warnings, typed, said.is_some()))
    }

    /// The last stop before a change. After this, and not before, it may be written down that it goes out.
    fn prepared(&self, what: What) -> AreaResult<Ready> {
        let (expect, strict) = (what.expect(), what.no_way_back());
        let c = Change::of(what);
        let (call, fields) = c.line().named();
        self.ctx.before_change(&format!("OvrC {call}"), &fields.join(", "))?;
        Ok(Ready(c, Told { call, fields, expect, strict }))
    }

    /// Send it, once. A clear no is an error; no answer is not: then only reading tells.
    async fn send(&self, r: Ready) -> AreaResult<Went> {
        match self.ask(Call::Change(r.0), Tries::Once).await {
            Ok(v) => Ok(Went::Yes(v, r.1)),
            Err(t) if if r.1.strict { t.nothing_done() } else { t.clear() } => Err(refused(t, &r.1)),
            Err(t) => Ok(Went::Unknown(t, r.1)),
        }
    }

    // --------------------------------------------------------------- the jobs

    fn jobs_file(&self) -> Option<std::path::PathBuf> {
        Some(self.ctx.data_dir(KEY).ok()?.join("takeover.json"))
    }
    pub fn jobs(&self) -> Vec<Job> {
        self.jobs_file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Jobs>(&b).ok()).unwrap_or_default().jobs
    }
    fn job(&self, job: &str) -> AreaResult<Job> {
        self.jobs().into_iter().find(|j| j.job == job).ok_or_else(|| AreaError::not_found("This takeover is not remembered on this computer any more."))
    }
    /// Change the list, on the disk, before anything else happens.
    fn edit_jobs(&self, f: impl FnOnce(&mut Vec<Job>)) -> AreaResult<()> {
        let _one = self.engine.takeover.lock().unwrap();
        let file = self.ctx.data_dir(KEY)?.join("takeover.json");
        let had = std::fs::read(&file).ok();
        let mut all: Jobs = match had.as_deref().map(serde_json::from_slice) {
            None => Jobs::default(),
            Some(Ok(j)) => j,
            // Not thrown away: a search may stand in it.
            Some(Err(_)) => {
                let _ = std::fs::rename(&file, file.with_extension("broken.json"));
                Jobs::default()
            }
        };
        f(&mut all.jobs);
        Ok(write_private(&file, serde_json::to_string(&all)?.as_bytes())?)
    }
    fn edit_job(&self, job: &str, f: impl FnOnce(&mut Job)) -> AreaResult<()> {
        self.edit_jobs(|all| {
            if let Some(j) = all.iter_mut().find(|j| j.job == job) {
                f(j);
            }
        })
    }

    async fn takeover_use(&self, l: Id) -> AreaResult {
        self.refuse_shared(Some(&l), None, false).await?;
        let p = self.place(&l).await?;
        if let Some(j) = self.jobs().iter().find(|j| j.location.as_deref() == Some(l.as_str())) {
            return Ok(json!({ "job": j.job, "location": { "id": p.id, "name": p.name }, "customer": { "name": p.customer } }));
        }
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).map(|c| c.id.clone());
        let j = Job { job: word(), at: now(), customer: c, location: Some(l.to_string()), ..Default::default() };
        let id = j.job.clone();
        self.edit_jobs(|all| all.push(j))?;
        Ok(json!({ "job": id, "location": { "id": p.id, "name": p.name }, "customer": { "name": p.customer } }))
    }

    fn takeover_forget(&self, job: &str) -> AreaResult {
        self.edit_jobs(|all| all.retain(|j| j.job != job))?;
        self.engine.takeover.lock().unwrap().found.remove(job);
        Ok(json!({ "forgotten": true }))
    }

    /// Your company in OvrC, which a new customer needs.
    async fn company(&self) -> AreaResult<Option<String>> {
        let g = self.got("me", 1800, false, Call::Me, Tries::Patient).await?;
        let inner = ["user", "data", "item", "me"].iter().filter_map(|k| g.v.get(*k));
        Ok(std::iter::once(&g.v).chain(inner).find_map(|v| text(v, "companyId")))
    }
    /// Its name, letter by letter as OvrC writes it: a customer who chooses his dealer has to type exactly that.
    async fn company_name(&self) -> AreaResult<Option<String>> {
        let Some(g) = soft(self.got("company", 1800, false, Call::Companies, Tries::Patient).await)? else { return Ok(None) };
        let Ok(all) = rows(&g.v, &["items", "data"]) else { return Ok(None) };
        let name = |v: &Value| text(v, "name").or_else(|| text(v, "companyName"));
        // Whoever sees more than one gets the one he belongs to.
        Ok(match all.as_slice() {
            [one] => name(one),
            more => {
                let mine = self.company().await?;
                more.iter().find(|v| mine.is_some() && text(v, "companyId") == mine).and_then(name)
            }
        })
    }
    /// Does OvrC know the dealer's Control4 certification? `None`: it did not say.
    async fn certified(&self) -> AreaResult<Option<bool>> {
        let g = soft(self.got("mappings", 300, false, Call::DealerMappings, Tries::Patient).await)?;
        Ok(g.and_then(|g| rows(&g.v, &["items", "data"]).ok().map(|r| r.iter().any(|i| is(i, "c4Certified") == Some(true)))))
    }
}

/// Which road: OvrC's own table of cases, and the question it does not ask. Asks nobody.
pub fn advice(a: &Args) -> AreaResult {
    let (mine, new_owner, control4) = (a.bool("mine")?, a.bool("new_owner")?, a.bool("control4")?);
    let can = a.bool_or("customer_can", false)?;
    let step = |op: &str, says: &str| json!({ "op": op, "says": says });
    let site = [
        step("customer_new", "Make a temporary customer for your Pro device. Nobody gets a mail"),
        step("hub_claim", "Put your Pro device into it. Do not plug it in at the house before that"),
        step("takeover_ready", "Plug it into the customer's network and wait until it is online"),
        step("takeover_start", "Search the house. This can take 20 minutes"),
        step("takeover_finish", "Choose the location, and take it over"),
        step("account_needs", "Look what Control4 still wants"),
        step("takeover_cleanup", "Tidy up: your Pro device, the temporary location, the temporary customer"),
    ];
    let owner = [
        step("devices", "Write down the names of the devices"),
        step("unregister", "Take the controller off the old owner's account. Remote access stops"),
        step("customer_new", "Make the new customer with his address"),
        step("device_move", "Move the gear: the controller first, then each Pro device, then the rest"),
        step("location_delete", "Delete the old location when it is empty"),
        step("location_scan", "Let the hub look over the network once"),
        step("register_new", "Register the controller to a new account"),
        step("handoff_send", "Hand the account to the new owner"),
    ];
    let (road, why, steps): (&str, &str, Vec<Value>) = match (mine, new_owner, control4) {
        (false, false, _) if can && control4 => (
            "anywhere",
            "The customer can choose you himself at Control4, so nobody has to drive there. It only works when the old dealer handed him his account. If not, on site still works.",
            vec![step("pending", "The customer changes his pro at customer.control4.com and picks your company. Then he waits here"), step("pending_accept", "Accept him"), step("account_needs", "Look what Control4 still wants")],
        ),
        (false, false, _) | (false, true, false) => ("site", "Another dealer has it. You bring a Pro device of yours, and OvrC finds the old dealer's gear on the network.", site.into()),
        (false, true, true) => ("site_then_owner", "First the takeover on site. The old owner's Control4 account does not pass to the new one, so the controller gets a new account after that.", site.into_iter().chain(owner).collect()),
        (true, true, true) => ("owner", "It is yours already, so there is no takeover. The controller needs an account for the new owner.", owner.into()),
        (true, true, false) => ("details", "It is yours already. Only the customer's details change; if he has more locations, move this one's devices to a new customer.", vec![step("customer_new", "Make the new customer, if the old one has more locations"), step("device_move", "Move this location's devices to him")]),
        (true, false, _) => ("nothing", "It is yours already, and the owner is the same. There is nothing to take over.", Vec::new()),
    };
    Ok(json!({ "road": road, "why": why, "steps": steps }))
}

/// One of each change, for the test of the gate.
#[cfg(test)]
pub fn samples() -> Vec<Change> {
    change::samples()
}
#[cfg(test)]
pub(crate) fn found_share(found: usize, of: Option<i64>) -> Option<i64> {
    site::share(found, of)
}
