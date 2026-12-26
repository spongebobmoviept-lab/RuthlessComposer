//! Account Services: registering the controller the old way, with the 10-digit code of the customer's Control4 account,
//! checking it in, and unregistering it. The plan is `native/REGISTER-LEGACY.md`, the calls are in
//! `native/FACTS-CAPTURED.md` ("Account Services").
//!
//! The program talks to the controller's own agent Remote Access (item 100117) and to nobody else; the controller
//! talks to Control4. The agent gives most answers as notices (`OnDataToUI`), so everything here listens first and
//! sends then.
//!
//! * **Only [`answer`] sends a change**, and it is for a person. An AI can [`ask`], and never sees the word that
//!   answers the question.
//! * **An error means that no change was sent.** What was sent comes back as an answer with an `outcome`.
//! * **`GenerateCert` deletes the registration that is there before it asks Control4**, also when the code is then
//!   refused (proven). So it goes out only right after a read that says "not registered", and only once.
//! * Only the read afterwards decides what is said. `<success/>` proves nothing.
//! * The code is a secret: it is in no answer, event, question or log line, also when the controller repeats it.
//!
//! Never seen by us: a code that is accepted, a check-in that works, and what Control4 says to a wrong code.

use crate::util::scalar;
use c4_ctx::c4_core::guard::{call_text, ACCOUNT_SERVICES};
use c4_ctx::c4_core::{decode, item_type, payload, redact, Director, Element, Error, Event, Param, RequestOptions};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::broadcast::{error::RecvError, Receiver};
use tokio::time::Instant;
use tracing::instrument::WithSubscriber;
use tracing::Instrument;

/// The agent Remote Access is always this item.
pub const AGENT: i64 = 100117;
/// How long a question waits for its answer.
const OPEN: Duration = Duration::from_secs(600);

// How long each step may take. Together the longest way is 110 s, and an op is stopped after 120 s: count again before
// one of them gets longer.
const READ: Duration = Duration::from_secs(10);
const DIRECT: Duration = Duration::from_secs(20);
const FOLLOW_REGISTER: Duration = Duration::from_secs(60);
const FOLLOW: Duration = Duration::from_secs(30);
const CHECKED: Duration = Duration::from_secs(15);
const AGAIN: Duration = Duration::from_secs(5);

const NOTHING_CAME: &str = "The controller did not answer. Nothing was changed.";
const NOT_SAID: &str = "The controller did not say how it stands. Press Look Again.";
const NO_AGENT: &str = "This project has no Remote Access agent, so the controller cannot be registered from here.";
const REMOTE: &str = "You are connected as a Remote System. Do this on the house's own network.";
const WAIT: &str = "Wait until the first one is finished.";
const REGISTERED: &str = "It is registered already. Unregister it first.";
const NOT_REGISTERED: &str = "It is not registered.";

/// The three changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    Register,
    CheckIn,
    Unregister,
}
use Job::*;

impl Job {
    const ALL: [Job; 3] = [Register, CheckIn, Unregister];
    fn key(self) -> &'static str {
        match self {
            Register => "register",
            CheckIn => "check_in",
            Unregister => "unregister",
        }
    }
    fn words(self) -> &'static str {
        match self {
            Register => "register",
            CheckIn => "check in",
            Unregister => "unregister",
        }
    }
    fn command(self) -> &'static str {
        match self {
            Register => "GenerateCert",
            CheckIn => "CheckIn",
            Unregister => "RemoveCert",
        }
    }
    fn parse(s: &str) -> AreaResult<Job> {
        Job::ALL.into_iter().find(|j| j.key() == s).ok_or_else(|| AreaError::bad_request("do is \"register\", \"check_in\" or \"unregister\"."))
    }
    /// Why it does not fit the state that was read. `None`: it fits.
    fn why_not(self, registered: Option<bool>) -> Option<(&'static str, &'static str)> {
        match (self, registered) {
            (_, None) => Some(("no_answer", NOT_SAID)),
            (Register, Some(true)) => Some(("already_registered", REGISTERED)),
            (CheckIn | Unregister, Some(false)) => Some(("not_registered", NOT_REGISTERED)),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- what the controller says

/// One notice of the agent: a whole `<GetState>`, or a bare `<Status>` or `<ClientSideCertExists>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    whole: bool,
    registered: Option<bool>,
    status: Option<String>,
    services: Vec<String>,
    connections: Option<bool>,
    /// The names of its fields, for the log.
    names: BTreeSet<String>,
}

fn yes_no(t: &str) -> Option<bool> {
    match t.trim().to_ascii_lowercase().as_str() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// The controller's words without the code and without other secrets.
fn clean(text: &str, code: &str) -> String {
    let t = if code.is_empty() { text.to_string() } else { text.replace(code, redact::HIDDEN) };
    redact::text(t.trim())
}

impl Notice {
    /// From the `data` of the notice. `code`: what may not be repeated.
    pub fn read(data: &Element, code: &str) -> Option<Notice> {
        // The same content as text instead of as elements.
        let text = data.text.trim();
        if data.children.is_empty() && text.starts_with('<') {
            return Notice::read(&Element::parse(&format!("<data>{text}</data>")).ok()?, code);
        }
        let whole = data.child("GetState");
        let from = whole.unwrap_or(data);
        let mut n = Notice { whole: whole.is_some(), ..Default::default() };
        for e in &from.children {
            n.names.insert(e.name.clone());
            match e.name.as_str() {
                "Status" => n.status = Some(clean(&e.text_content(), code)),
                "ClientSideCertExists" => n.registered = yes_no(&e.text_content()),
                "ServiceConnectionsAllowed" => n.connections = yes_no(&e.text_content()),
                "GetServiceList" => n.services = e.children.iter().map(|s| clean(&s.text_content(), code)).filter(|s| !s.is_empty()).collect(),
                _ => {}
            }
        }
        (n.whole || n.status.is_some() || n.registered.is_some()).then_some(n)
    }

    fn of(ev: &Event, code: &str) -> Option<Notice> {
        (ev.name == "OnDataToUI" && ev.device_id() == Some(AGENT)).then(|| Notice::read(ev.param("data")?, code)).flatten()
    }
}

/// Outcomes that a text of the controller stands for. The texts are read in Composer's own files; only the one for
/// `not_ready` was ever seen.
fn sorted(text: &str) -> Option<&'static str> {
    // In this order: "another account" comes inside "Error while communicating".
    const TEXTS: [(&str, &str); 9] = [
        ("code invalid or expired", "bad_code"),
        ("registered_to_another_account", "other_account"),
        ("unable to connect to the web service", "no_way"),
        ("message timed out", "no_way"),
        ("still being established", "not_ready"),
        ("error while communicating with the web services", "refused"),
        ("error saving certificate", "refused"),
        ("error initializing ssl", "refused"),
        ("credential are invalid", "refused"),
    ];
    let t = text.to_lowercase();
    TEXTS.iter().find(|(part, _)| t.contains(part)).map(|(_, o)| *o)
}

/// What the agent says when nothing is going on: no answer to anything that was sent.
fn idle(status: &str) -> bool {
    let s = status.to_lowercase();
    s.is_empty() || s == "connected" || s == "disconnected" || s.starts_with("no response to check-in request")
}

/// The direct answer to a change.
#[derive(Debug)]
pub enum Direct {
    /// `<success>`: it was asked. Not more.
    Asked,
    /// `<fail>text`.
    Refused(String),
    /// An empty answer, none in time, or the line is gone: it may have happened.
    Nothing,
    /// It never left this program.
    NotSent(AreaError),
}

/// The line to the agent. A trait, so that every ending can be played without a controller: a registration that works
/// can be tested in no other way.
pub trait Line: Send {
    /// Ask for the state. The answer is a notice.
    fn ask(&mut self) -> AreaResult<()>;
    /// Send one change, once.
    fn send(&mut self, job: Job, code: &str, longest: Duration) -> impl Future<Output = Direct> + Send;
    /// The next notice. `None`: none until then, or the line is gone.
    fn next(&mut self, until: Instant) -> impl Future<Output = Option<Notice>> + Send;
}

/// The real one: **one** connection from beginning to end, so that nothing can reach another controller.
struct Wire {
    d: Director,
    events: Receiver<Event>,
    code: String,
    /// For the log: the call, the names of what was sent, and the names of what came back.
    used: Vec<(&'static str, &'static str, BTreeSet<String>)>,
}

impl Wire {
    fn new(d: Director, code: &str) -> Wire {
        Wire { events: d.events(), d, code: code.into(), used: Vec::new() }
    }
    fn using(&mut self, command: &'static str, sent: &'static str) {
        if !self.used.iter().any(|u| u.0 == command) {
            self.used.push((command, sent, BTreeSet::new()));
        }
    }
    fn came(&mut self, command: Option<&str>, names: impl Iterator<Item = String> + Clone) {
        for u in self.used.iter_mut().filter(|u| command.is_none_or(|c| c == u.0)) {
            u.2.extend(names.clone());
        }
    }
}

/// The first use of each call writes one line: names only, never a value.
impl Drop for Wire {
    fn drop(&mut self) {
        static FIRST: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
        for (command, sent, came) in self.used.drain(..) {
            if FIRST.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).insert(command) {
                let came = if came.is_empty() { "nothing".to_string() } else { came.into_iter().collect::<Vec<_>>().join(", ") };
                tracing::info!(target: "c4::tools", "Account Services, first use of {command}: sent {sent}; came back: {came}");
            }
        }
    }
}

impl Line for Wire {
    fn ask(&mut self) -> AreaResult<()> {
        self.using("GetState", "SendToDeviceAsync iddevice, data (command, no parameters)");
        // Not `agent_request`: this agent refuses GetState through SendToDevice.
        Ok(self.d.send_to_device_no_reply(AGENT, "GetState", "")?)
    }

    async fn send(&mut self, job: Job, code: &str, longest: Duration) -> Direct {
        let command = job.command();
        let (xml, sent) = match job {
            Register => (payload::cmd_param("Key", code, "STRING"), "SendToDevice iddevice, data (command, parameter Key of type STRING)"),
            _ => (String::new(), "SendToDevice iddevice, data (command, no parameters)"),
        };
        self.using(command, sent);
        let params = [Param::number("iddevice", AGENT), Param::raw("data", payload::simple_command(command, &xml))];
        let opts = RequestOptions { timeout: Some(longest), ..Default::default() };
        // The line of the wire log is written here: the usual one would repeat what the controller says, and it might
        // repeat the code.
        let r = ACCOUNT_SERVICES.scope((), self.d.call_with("SendToDevice", &params, &opts)).with_subscriber(tracing::subscriber::NoSubscriber::default()).await;
        let (direct, short) = match r {
            Ok(r) => match r.fault().map(|f| clean(f, code)) {
                Some(why) => (Direct::Refused(why.clone()), format!("refused by the controller: {why}")),
                None if r.is_success() => (Direct::Asked, "success".to_string()),
                None => (Direct::Nothing, "an answer without success or fail".to_string()),
            },
            Err(e @ (Error::ReadOnly { .. } | Error::Practice { .. } | Error::Invalid(_))) => (Direct::NotSent(e.into()), "not sent".to_string()),
            Err(e) => (Direct::Nothing, clean(&e.to_string(), code)),
        };
        tracing::debug!(target: "c4::wire", method = "SendToDevice", "{short} {}", call_text(&params));
        let name = match direct {
            Direct::Asked => "success",
            Direct::Refused(_) => "fail",
            _ => "no answer",
        };
        self.came(Some(command), std::iter::once(name.to_string()));
        direct
    }

    async fn next(&mut self, until: Instant) -> Option<Notice> {
        let d = self.d.clone();
        let gone = d.closed();
        tokio::pin!(gone);
        loop {
            let ev = tokio::select! {
                biased;
                ev = self.events.recv() => ev,
                _ = &mut gone => return None,
                _ = tokio::time::sleep_until(until) => return None,
            };
            match ev {
                Ok(ev) => {
                    if let Some(n) = Notice::of(&ev, &self.code) {
                        let kind = if n.whole { "GetState" } else { "notice" };
                        self.came(None, n.names.iter().map(|f| format!("{kind}/{f}")));
                        return Some(n);
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return None,
            }
        }
    }
}

// ---------------------------------------------------------------- the steps

/// What was heard while a change was on its way.
#[derive(Debug, Default)]
struct Heard {
    /// The outcome a text stands for, with the text.
    refused: Option<(&'static str, String)>,
    /// The last text that says something about what was sent.
    said: String,
    /// Everything it said since, word for word and in order, for the log: nobody has seen yet what Control4 answers to
    /// a wrong code.
    all: Vec<String>,
    checked: Option<bool>,
}

impl Heard {
    fn keep(&mut self, text: &str) {
        if self.all.last().is_none_or(|l| l != text) && self.all.len() < 40 {
            self.all.push(text.to_string());
        }
    }
    fn take(&mut self, n: &Notice) {
        let Some(s) = n.status.as_deref().filter(|s| !idle(s)) else { return };
        let low = s.to_lowercase();
        if low.contains("check in unsuccessful") {
            self.checked = Some(false);
        } else if low.contains("check in successful") {
            self.checked = Some(true);
        }
        if let Some(o) = sorted(s) {
            self.refused = Some((o, s.to_string()));
        }
        self.said = s.to_string();
        self.keep(s);
    }
    fn fail(&mut self, text: String) {
        self.refused = Some((sorted(&text).unwrap_or("refused"), text.clone()));
        self.keep(&text);
        self.said = text;
    }
    /// The words to show: a refusal before anything else.
    fn words(&self) -> String {
        self.refused.as_ref().map_or(&self.said, |r| &r.1).clone()
    }
}

/// Read the state, at most [`READ`]. The latest whole notice counts.
async fn look<L: Line>(line: &mut L, heard: &mut Heard) -> Option<Notice> {
    // What is still in the queue is older than this question.
    while let Some(n) = line.next(Instant::now()).await {
        heard.take(&n);
    }
    line.ask().ok()?;
    let end = Instant::now() + READ;
    let (mut found, mut until): (Option<Notice>, Instant) = (None, end);
    while let Some(n) = line.next(until).await {
        heard.take(&n);
        if n.whole {
            // "Registering controller..." says false while it is still asking. Something better may follow.
            let busy = n.registered != Some(true) && n.status.as_deref().is_some_and(|s| s.to_lowercase().starts_with("registering"));
            until = end.min(Instant::now() + Duration::from_millis(if busy { 1500 } else { 300 }));
            found = Some(n);
        }
    }
    found
}

/// What came out of a change that was sent.
#[derive(Debug)]
pub struct Done {
    pub outcome: &'static str,
    pub said: String,
    /// All it said, in order.
    pub heard: Vec<String>,
    pub checked_in: Option<bool>,
    pub state: Option<Notice>,
}

/// What the steps ask of the outside: may it be sent now, and how far it is.
pub struct Hooks<'a> {
    pub before: &'a (dyn Fn() -> AreaResult<()> + Sync),
    pub stage: &'a (dyn Fn(&str) + Sync),
}

fn no(code: &str, words: &str) -> AreaError {
    AreaError::new(409, code, if words.contains("Nothing was") { words.to_string() } else { format!("{words} Nothing was sent.") })
}

/// Listen until `end`, and ask for the state every [`AGAIN`] in case a notice was missed. True: `enough` was seen.
async fn follow<L: Line>(line: &mut L, heard: &mut Heard, end: Instant, enough: impl Fn(&Notice, &Heard) -> bool) -> bool {
    let mut again = Instant::now() + AGAIN;
    loop {
        match line.next(again.min(end)).await {
            Some(n) => {
                heard.take(&n);
                if enough(&n, heard) {
                    return true;
                }
            }
            None if Instant::now() >= end || line.ask().is_err() => return false,
            None => again = Instant::now() + AGAIN,
        }
    }
}

/// Listen until `end` for the word about a check-in. True: it came.
async fn hear_check_in<L: Line>(line: &mut L, heard: &mut Heard, end: Instant) -> bool {
    while let Some(n) = line.next(end).await {
        heard.take(&n);
        if heard.checked.is_some() || heard.refused.is_some() || n.registered == Some(false) {
            break;
        }
    }
    heard.checked == Some(true)
}

/// One of the three, from the read before to the read after. An error: no change was sent.
pub async fn carry_out<L: Line>(line: &mut L, job: Job, code: &str, hooks: &Hooks<'_>) -> AreaResult<Done> {
    (hooks.stage)("reading");
    let now = look(line, &mut Heard::default()).await.ok_or_else(|| no("no_answer", NOTHING_CAME))?;
    if let Some((code, words)) = job.why_not(now.registered) {
        return Err(no(code, words));
    }
    // Nothing else may stand between that read and the change.
    (hooks.before)()?;
    (hooks.stage)(if job == CheckIn { "checking_in" } else { "asking" });
    let mut heard = Heard::default();
    let sent = Instant::now();
    let direct = line.send(job, code, DIRECT).await;
    let refused = match direct {
        Direct::NotSent(e) => return Err(e),
        Direct::Refused(why) => {
            heard.fail(why);
            true
        }
        Direct::Asked | Direct::Nothing => false,
    };
    if !refused {
        match job {
            Register => {
                let end = sent + FOLLOW_REGISTER;
                // A `false` is no refusal: it comes with "Registering controller..." too.
                let came = follow(line, &mut heard, end, |n, h| n.registered == Some(true) || h.refused.is_some()).await;
                if came && heard.refused.is_none() {
                    register_check_in(line, &mut heard, hooks).await;
                }
            }
            CheckIn => {
                hear_check_in(line, &mut heard, sent + FOLLOW).await;
            }
            Unregister => {
                follow(line, &mut heard, sent + FOLLOW, |n, _| n.registered == Some(false)).await;
            }
        }
    }
    (hooks.stage)("reading");
    let state = look(line, &mut heard).await;
    let registered = state.as_ref().and_then(|s| s.registered);
    let why = heard.refused.as_ref().map(|r| r.0);
    let outcome = match (job, registered) {
        (Register, Some(true)) => "registered",
        (Register, Some(false)) => why.unwrap_or("not_known"),
        (CheckIn, Some(false)) => "registration_ended",
        (CheckIn, Some(true)) => match (heard.checked, why) {
            (Some(true), _) => "checked_in",
            (_, Some(o)) => o,
            (Some(false), None) => "not_checked_in",
            (None, None) => "not_known",
        },
        (Unregister, Some(false)) => "unregistered",
        (Unregister, Some(true)) => "still_registered",
        // The controller said itself that it checked in; nothing more is claimed.
        (CheckIn, None) if heard.checked == Some(true) => "checked_in",
        (_, None) => "not_known",
    };
    let checked_in = (outcome == "registered").then_some(heard.checked == Some(true));
    Ok(Done { outcome, said: heard.words(), heard: heard.all, checked_in, state })
}

/// After a good code the agent checks in by itself. When it does not say so, ask for it once, as Composer's window does.
async fn register_check_in<L: Line>(line: &mut L, heard: &mut Heard, hooks: &Hooks<'_>) {
    (hooks.stage)("checking_in");
    if heard.checked == Some(true) || hear_check_in(line, heard, Instant::now() + CHECKED).await || heard.refused.is_some() {
        return;
    }
    heard.checked = None;
    let end = Instant::now() + CHECKED;
    match line.send(CheckIn, "", CHECKED).await {
        // Its refusal says nothing about the registration, which the last read decides.
        Direct::Refused(why) => {
            heard.keep(&why);
            heard.said = why;
        }
        Direct::NotSent(_) => {}
        Direct::Asked | Direct::Nothing => {
            hear_check_in(line, heard, end).await;
        }
    }
}

const TEN_MINUTES: &str = "A code is good for about 10 minutes: after that the customer has to make a new one.";

/// How it ended, in plain words. For the window, and for whoever reads the answer.
fn says(job: Job, outcome: &str, checked_in: Option<bool>, said: &str, registered: Option<bool>) -> String {
    let still = match (job, registered) {
        (_, None) => "It is not known how it stands now. Press Look Again.",
        (_, Some(true)) => "It is still registered.",
        (_, Some(false)) => "It is still not registered.",
    };
    match (job, outcome) {
        (Register, "registered") if checked_in == Some(true) => "Registered. The controller has checked in with Control4.".into(),
        (Register, "registered") => "Registered, but Control4 has not confirmed the check-in yet. Wait a minute, then press Check In.".into(),
        (Register, "bad_code") => format!("Control4 did not take the code: it is wrong or too old. {still} Read it back to the customer. If it was right, he has to make a new one."),
        (_, "other_account") => "This controller still belongs to another Control4 account. Its last owner has to press Unregister at customer.control4.com. If you cannot reach him, use the takeover in OvrC.".into(),
        (Register, "no_way") => format!("The controller could not reach Control4. {still} Check the internet at the house and try again. {TEN_MINUTES}"),
        (_, "no_way") => format!("The controller could not reach Control4. Check the internet at the house and try again. {still}"),
        (Register, "not_ready") => format!("The controller did not take the code, because it is still setting up its connections. {still} Check the internet at the house, wait a few minutes and try again. If it stays like this, the controller itself advises to identify it again (Connections > Network). {TEN_MINUTES}"),
        (_, "not_ready") => format!("The controller is still setting up its connections. Wait a few minutes and try again. {still}"),
        (Register, "not_known") => "It is not known whether it took. Press Look Again before you try another code.".into(),
        (CheckIn, "checked_in") => "Checked in.".into(),
        (CheckIn, "not_checked_in") => "Control4 did not confirm the check-in. The controller is still registered. Check the internet at the house.".into(),
        (CheckIn, "registration_ended") => "Control4 ended the registration. The controller is not registered any more. It needs a new code.".into(),
        (CheckIn, "not_known") => "It is not known whether it checked in. Press Look Again.".into(),
        (Unregister, "unregistered") => "The controller is unregistered. One thing is left: the customer should also press Unregister at customer.control4.com, or the account may still show it. Then wait a few minutes before you get a new code.".into(),
        (Unregister, "still_registered") if said.is_empty() => "It did not work: the controller is still registered.".into(),
        (Unregister, "still_registered") => format!("It did not work: the controller is still registered. It says: \"{said}\"."),
        (Unregister, _) => "It is not known whether it took. Press Look Again.".into(),
        _ => format!("The controller refused: \"{said}\". {still}"),
    }
}

// ---------------------------------------------------------------- questions, and one at a time

#[derive(Clone, Debug)]
struct Question {
    /// Its one-time word. Only [`questions`] gives it out, and that one is for a person.
    ask: String,
    job: Job,
    uuid: String,
    controller: String,
    project: String,
    until: Instant,
}

/// What lasts between two calls.
#[derive(Default)]
struct Desk {
    questions: Mutex<Vec<Question>>,
    running: Mutex<Option<Job>>,
}

impl Desk {
    /// One for each data folder: the program has one, and every test its own.
    fn of(ctx: &Ctx) -> Arc<Desk> {
        static ALL: OnceLock<Mutex<HashMap<PathBuf, Arc<Desk>>>> = OnceLock::new();
        ALL.get_or_init(Default::default).lock().unwrap().entry(ctx.config().data_dir.clone()).or_default().clone()
    }
    fn running(&self) -> Option<Job> {
        *self.running.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn begin(self: &Arc<Desk>, job: Job) -> AreaResult<Busy> {
        let mut r = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if r.is_some() {
            return Err(no("conflict", WAIT));
        }
        *r = Some(job);
        Ok(Busy(self.clone()))
    }
    fn find(&self, ask: &str) -> AreaResult<Question> {
        let mut all = self.questions.lock().unwrap();
        all.retain(|q| q.until > Instant::now());
        all.iter().find(|q| q.ask == ask).cloned().ok_or_else(|| no("question_over", "This question is not open any more."))
    }
    fn drop_question(&self, ask: &str) -> bool {
        let mut all = self.questions.lock().unwrap();
        let before = all.len();
        all.retain(|q| q.ask != ask);
        all.len() < before
    }
}

struct Busy(Arc<Desk>);
impl Drop for Busy {
    fn drop(&mut self) {
        *self.0.running.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// The code that is on its way, so that the event recorder can leave it out ([`without_code`]).
static CODE: Mutex<String> = Mutex::new(String::new());

/// Take the code out of a recorded event, in case the controller repeats it.
pub fn without_code(v: &mut Value) {
    fn walk(v: &mut Value, code: &str) {
        match v {
            Value::String(s) if s.contains(code) => *s = s.replace(code, redact::HIDDEN),
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, code)),
            Value::Object(o) => o.values_mut().for_each(|x| walk(x, code)),
            _ => {}
        }
    }
    let code = CODE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !code.is_empty() {
        walk(v, &code);
    }
}

// ---------------------------------------------------------------- the ops

/// The controller at the other end of this very connection.
struct Who {
    uuid: String,
    name: String,
}

async fn who(d: &Director) -> AreaResult<Who> {
    let name = scalar(&d.common_name().await?.check()?.root);
    let uuid = decode::director_info(&d.director_info().await?.check()?.root).uuid;
    Ok(Who { uuid, name })
}

async fn has_agent(ctx: &Ctx) -> AreaResult<bool> {
    Ok(ctx.items().await?.by_id(AGENT).is_some() || ctx.items_fresh().await?.by_id(AGENT).is_some())
}

async fn project(ctx: &Ctx) -> String {
    ctx.items().await.ok().and_then(|i| i.of_type(item_type::PROJECT).first().map(|n| n.name.clone())).unwrap_or_default()
}

fn is_remote(ctx: &Ctx) -> bool {
    ctx.status()["route"] == "remote"
}

/// The checks that need no word from the agent.
async fn may(ctx: &Ctx, desk: &Desk) -> AreaResult<Director> {
    let d = ctx.director().await?;
    if ctx.is_read_only() || d.is_read_only() {
        return Err(AreaError::read_only());
    }
    if is_remote(ctx) {
        return Err(no("remote", REMOTE));
    }
    if !has_agent(ctx).await? {
        return Err(no("no_agent", NO_AGENT));
    }
    if desk.running().is_some() {
        return Err(no("conflict", WAIT));
    }
    Ok(d)
}

/// A yes, no names: whether a code was ever taken here. Until then the window says that nobody has tried it.
fn worked_file(ctx: &Ctx) -> AreaResult<PathBuf> {
    Ok(ctx.data_dir("tools")?.join("registered-with-a-code"))
}

/// What the state op tells beside the state itself.
struct Facts {
    name: String,
    project: String,
    os: String,
    pc: bool,
    remote: bool,
    agent: bool,
    worked: bool,
}

/// "3.4.2.709892-res" is OS 3.4.2.
fn short_version(v: &str) -> String {
    v.split('.').take(3).collect::<Vec<_>>().join(".")
}

async fn facts(ctx: &Ctx, d: &Director, name: String, agent: bool) -> Facts {
    let versions = d.version_info().await.map(|r| decode::versions(&r.root)).unwrap_or_default();
    let os = versions.iter().find(|v| v.name.eq_ignore_ascii_case("Director")).or(versions.first()).map(|v| short_version(&v.version)).unwrap_or_default();
    let director = d.director_info().await.map(|r| decode::director_info(&r.root).name).unwrap_or_default();
    Facts {
        pc: crate::update::is_virtual(&director, &name),
        project: project(ctx).await,
        remote: is_remote(ctx),
        worked: worked_file(ctx).is_ok_and(|f| f.exists()),
        name,
        os,
        agent,
    }
}

fn told(f: &Facts, look_only: bool, running: Option<Job>, state: Option<&Notice>) -> Value {
    let word = |b: Option<bool>| match b {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    };
    let registered = state.and_then(|s| s.registered);
    let said = state.and_then(|s| s.status.clone()).unwrap_or_default();
    let low = said.to_lowercase();
    let servers = match low.as_str() {
        "connected" => Some(true),
        "disconnected" => Some(false),
        s if s.starts_with("no response to check-in request") => Some(false),
        _ => None,
    };
    let (mut can, mut why_not) = (json!({}), json!({}));
    for j in Job::ALL {
        let why = if !f.agent {
            Some(NO_AGENT)
        } else if running.is_some() {
            Some(WAIT)
        } else if look_only {
            Some("This system is marked Look Only.")
        } else if f.remote {
            Some(REMOTE)
        } else {
            j.why_not(registered).map(|w| w.1)
        };
        can[j.key()] = json!(why.is_none());
        if let Some(w) = why {
            why_not[j.key()] = json!(w);
        }
    }
    let services: &[String] = state.map_or(&[], |s| &s.services);
    json!({
        "controller": f.name, "project": f.project, "os": f.os, "virtual": f.pc,
        "route": if f.remote { "remote" } else { "local" }, "look_only": look_only,
        "agent": f.agent, "answered": state.is_some(),
        "registered": word(registered), "servers": word(servers),
        "remote_access": (registered == Some(true)).then(|| services.iter().any(|s| s.eq_ignore_ascii_case("RemoteAccess"))),
        "services": services, "service_connections": state.and_then(|s| s.connections),
        "said": said, "read_at_ms": state.map(|_| now_ms()),
        "can": can, "why_not": why_not, "running": running.map(Job::key),
        "note": if !f.agent { NO_AGENT } else if state.is_none() { NOTHING_CAME } else { "" },
        "code_worked_before": f.worked,
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `account_state`: how the controller is registered. Only reads.
pub async fn state(ctx: &Ctx) -> AreaResult {
    let desk = Desk::of(ctx);
    let d = ctx.director().await?;
    let name = who(&d).await?.name;
    let agent = has_agent(ctx).await?;
    let f = facts(ctx, &d, name, agent).await;
    let read = if agent { look(&mut Wire::new(d.clone(), ""), &mut Heard::default()).await } else { None };
    Ok(told(&f, ctx.is_read_only(), desk.running(), read.as_ref()))
}

/// `account_ask`: put one of the three before the person. Sends no change.
pub async fn ask(ctx: &Ctx, a: &Args) -> AreaResult {
    let job = Job::parse(a.str("do")?)?;
    let desk = Desk::of(ctx);
    let d = may(ctx, &desk).await?;
    let who = named(who(&d).await?)?;
    let now = look(&mut Wire::new(d, ""), &mut Heard::default()).await.ok_or_else(|| no("no_answer", NOTHING_CAME))?;
    if let Some((code, words)) = job.why_not(now.registered) {
        return Err(no(code, words));
    }
    ctx.before_change("Account Services", &format!("the question whether to {} {}", job.words(), who.name))?;
    let project = project(ctx).await;
    {
        let mut all = desk.questions.lock().unwrap();
        all.retain(|q| q.until > Instant::now());
        let until = Instant::now() + OPEN;
        // The same question asked twice stays one.
        match all.iter_mut().find(|q| q.job == job && q.uuid == who.uuid && q.controller == who.name) {
            Some(q) => q.until = until,
            None => all.push(Question { ask: c4_ctx::c4_core::cloud::uuid4_hex(), job, uuid: who.uuid, controller: who.name, project, until }),
        }
    }
    ctx.emit("tools", "account", json!({ "do": job.key(), "stage": "question" }));
    Ok(json!({ "asked": true, "sent": false, "do": job.key(), "says": "Nothing was sent. A person has to answer in Tools > Account Services." }))
}

/// Without a name nobody can type it, and the question cannot say which controller it is about.
fn named(w: Who) -> AreaResult<Who> {
    if w.name.trim().is_empty() {
        return Err(no("no_answer", "The controller did not say its name."));
    }
    Ok(w)
}

/// `account_questions`: the open questions, with the word that answers each.
pub fn questions(ctx: &Ctx) -> AreaResult {
    let desk = Desk::of(ctx);
    let all = desk.questions.lock().unwrap();
    let open: Vec<Value> = all
        .iter()
        .filter(|q| q.until > Instant::now())
        .map(|q| json!({ "ask": q.ask, "do": q.job.key(), "controller": q.controller, "project": q.project, "type": (q.job == Unregister).then_some(&q.controller) }))
        .collect();
    Ok(json!({ "questions": open }))
}

/// Exactly ten digits, after spaces and dashes are taken out.
fn ten_digits(typed: &str) -> Option<String> {
    let code: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (code.len() == 10 && code.bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

/// `account_answer`: the person's yes or no. **The only op that sends a change.**
pub async fn answer(ctx: &Ctx, a: &Args) -> AreaResult {
    let (ask, yes) = (a.str("ask")?, a.bool("yes")?);
    let desk = Desk::of(ctx);
    let q = desk.find(ask)?;
    let job = q.job;
    let closed = |ctx: &Ctx| ctx.emit("tools", "account", json!({ "do": job.key(), "stage": "question_closed" }));
    if !yes {
        if !ctx.is_practice() {
            desk.drop_question(ask);
            closed(ctx);
        }
        return Ok(json!({ "sent": false, "do": job.key(), "says": "Nothing was sent." }));
    }
    let d = may(ctx, &desk).await?;
    let now = named(who(&d).await?)?;
    if now.uuid != q.uuid || now.name != q.controller {
        desk.drop_question(ask);
        closed(ctx);
        return Err(no("other_controller", "You are connected to another controller now."));
    }
    if job == Unregister && !a.opt_str("typed")?.is_some_and(|t| t.trim().to_lowercase() == q.controller.trim().to_lowercase()) {
        return Err(no("wrong_name", "The name that was typed is not the name of this controller."));
    }
    let code = match job {
        Register => ten_digits(a.opt_str("code_secret")?.unwrap_or("")).ok_or_else(|| AreaError::bad_request("The code has 10 digits. Nothing was sent."))?,
        _ => String::new(),
    };
    let f = facts(ctx, &d, now.name, true).await;
    let busy = desk.begin(job)?;
    // Good once. A practice run does not use it up.
    if !ctx.is_practice() {
        if !desk.drop_question(ask) {
            return Err(no("question_over", "This question is not open any more."));
        }
        closed(ctx);
    }
    // On a task of its own: a closed window or the time limit of the op does not stop it halfway.
    let ctx2 = ctx.clone();
    let task = tokio::spawn(run(ctx2, d, q, code, f, busy).instrument(tracing::Span::current()));
    match task.await {
        Ok(r) => r,
        // It crashed. Nobody knows how far it was.
        Err(_) => Ok(json!({ "sent": true, "do": job.key(), "outcome": "not_known", "said": "", "says": says(job, "not_known", None, "", None), "state": null })),
    }
}

async fn run(ctx: Ctx, d: Director, q: Question, code: String, f: Facts, busy: Busy) -> AreaResult {
    let job = q.job;
    let desk = busy.0.clone();
    if !code.is_empty() {
        CODE.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&code);
    }
    let practice = ctx.is_practice();
    let stage = |s: &str| {
        if !practice {
            ctx.emit("tools", "account", json!({ "do": job.key(), "stage": s }))
        }
    };
    let before = || ctx.before_change("Account Services", &format!("{} {}", job.words(), q.controller));
    let done = {
        let mut line = Wire::new(d, &code);
        carry_out(&mut line, job, &code, &Hooks { before: &before, stage: &stage }).await
    };
    if !code.is_empty() {
        // The recorder may still be busy with the last notices.
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let mut c = CODE.lock().unwrap_or_else(|e| e.into_inner());
            if *c == code {
                c.clear();
            }
        });
    }
    drop(busy);
    let out = match done {
        Err(e) => {
            // Nothing was sent. When the controller was only silent, the same question can be answered once more.
            if e.code == "no_answer" && !practice {
                desk.questions.lock().unwrap().push(q);
                stage("question");
            }
            stage("done");
            return Err(e);
        }
        Ok(o) => o,
    };
    // Word for word, without the code: a notice leaves only its name in the log.
    let heard = if out.heard.is_empty() { "nothing".to_string() } else { out.heard.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", then ") };
    tracing::info!(target: "c4::tools", "Account Services, {}: ended as {}. The controller said {heard}", job.words(), out.outcome);
    if out.outcome == "registered" {
        let _ = worked_file(&ctx).and_then(|p| Ok(std::fs::write(p, "yes\n")?));
    }
    ctx.emit("tools", "account", json!({ "do": job.key(), "stage": "done", "outcome": out.outcome }));
    let registered = out.state.as_ref().and_then(|s| s.registered);
    let mut v = json!({
        "sent": true, "do": job.key(), "outcome": out.outcome, "said": out.said,
        "says": says(job, out.outcome, out.checked_in, &out.said, registered),
        "state": told(&f, ctx.is_read_only(), None, out.state.as_ref()),
    });
    if let Some(c) = out.checked_in {
        v["checked_in"] = json!(c);
    }
    Ok(v)
}

#[cfg(test)]
mod tests;
