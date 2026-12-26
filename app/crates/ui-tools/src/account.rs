//! Account Services: the controller and the customer's Control4 account, the old way, with the 10-digit code. What each
//! button does is in `native/REGISTER-LEGACY.md`; the engine is `account.rs` of the area `tools`.
//!
//! * The page only reads. A button puts its question (`account_ask`), the answer goes out with the click in the window
//!   (`account_answer`). A question this page did not put itself is from an AI, and stands at the top.
//! * How it ended is the engine's own sentence. An error means that nothing was sent.
//! * The code is forgotten when it is handed over, when the window is closed, and when somebody goes to another page.
use crate::oops;
use crate::{Page, title};
use area::{AreaError, Cx, Jobs, LiveEvent, Msg, Value, json, ops::Task};
use egui::{RichText, Ui};
use kit::{Icon, controls, controls::Tone, dialog, states, theme};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Registering through OvrC: another part of the program.
const OVRC: &str = "ovrc.account_services";
const LOOK_ONLY: &str = "This system is marked Look Only, so nothing can be changed here. File > Look Only allows changes again.";
/// Composer's window says that another controller can be registered with the same account.
const SWAP: &str = "Swapping a controller? Unregister the old one first, while you can still connect to it. Then connect to the new one and register it here with a new code.";
/// How long the engine keeps a question.
const OPEN: Duration = Duration::from_secs(601);
/// A question that was answered with one of these is still open.
const STILL_OPEN: &[&str] = &["read_only", "remote", "no_agent", "conflict", "not_connected", "no_answer", "wrong_name", "bad_request"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do { Register, CheckIn, Unregister }
impl Do {
    const ALL: [Do; 3] = [Do::Register, Do::CheckIn, Do::Unregister];
    fn key(self) -> &'static str { match self { Do::Register => "register", Do::CheckIn => "check_in", Do::Unregister => "unregister" } }
    fn of(v: &Value) -> Option<Do> { Do::ALL.into_iter().find(|d| v.as_str() == Some(d.key())) }
    fn button(self) -> &'static str { match self { Do::Register => "Register with a code...", Do::CheckIn => "Check In...", Do::Unregister => "Unregister..." } }
    fn asks(self, name: &str) -> String { match self { Do::Register => format!("An AI asks: register {name} with a code."), Do::CheckIn => format!("An AI asks: check in {name}."), Do::Unregister => format!("An AI asks: unregister {name}.") } }
    fn runs(self, stage: &str) -> &'static str {
        match (self, stage) {
            (Do::Register, "asking") => "The controller is asking Control4. This can take a minute.",
            (Do::Register, "checking_in") => "Control4 took the code. Checking in.",
            (Do::CheckIn, "checking_in") => "The controller is reporting to Control4. This can take half a minute.",
            (Do::Unregister, "asking") => "The controller is deleting its registration.",
            _ => "Reading how the controller stands.",
        }
    }
}

/// The window with the question.
struct Window {
    what: Do, ask: String, controller: String, project: String, ai: bool,
    /// Registering: the code was typed, the question is next.
    second: bool,
    /// The code, or the controller's name.
    typed: String,
    field: Option<egui::Id>,
}
impl Window {
    /// Also what the field keeps for Ctrl+Z.
    fn forget(&mut self, ctx: &egui::Context) {
        self.typed.clear();
        self.second = false;
        if let Some(id) = self.field.take() { egui::text_edit::TextEditState::default().store(ctx, id) }
    }
}
enum Todo { Ask(Do), Find(Do), Answer { what: Do, ask: String }, Close, /** Put the agent Remote Access into the project. */ Add }
/// How the last one ended.
struct End { icon: Icon, text: String, /** What somebody still has to do. */ left: String, /** The controller's own words, when it did not work. */ said: String }
impl End { fn new(icon: Icon, text: impl Into<String>) -> End { End { icon, text: text.into(), left: String::new(), said: String::new() } } }

#[derive(Default)]
pub struct Account {
    jobs: Jobs<Todo>,
    window: Option<Window>,
    /// The question of a button that was pressed is on its way.
    opening: Option<Do>,
    /// The questions this page put itself.
    mine: HashSet<String>,
    end: Option<End>,
    /// The state that came with an answer, until it is read again.
    after: Option<Value>,
    stage: String,
    /// The person goes on in OvrC.
    to_ovrc: bool,
    /// An AI's question may be waiting while another page is open.
    listen: bool,
    /// Ends when somebody put a question. The events of the program only reach the page that is on the screen.
    ear: Option<Task<()>>,
    /// When the last question was heard: it is over after ten minutes, and nobody says so.
    heard: Option<Instant>,
    drawn: u64,
}

fn t<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
/// The digits of what was typed or pasted, without the spaces and dashes between them. `None`: there is something else in it.
fn digits(s: &str) -> Option<String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}')).collect();
    s.bytes().all(|b| b.is_ascii_digit()).then_some(s)
}
fn older(os: &str, than: [u32; 3]) -> bool {
    let n: Vec<u32> = os.split('.').map_while(|p| p.parse().ok()).collect();
    n.len() == 3 && n[..] < than[..]
}
fn end_of(v: &Value) -> End {
    let says = t(v, "says");
    // The controller's half is done; the other half is the customer's.
    let (text, left) = match says.split_once(" One thing is left:") { Some((a, b)) if v["outcome"] == "unregistered" => (a, format!("One thing is left:{b}")), _ => (says, String::new()) };
    let icon = match t(v, "outcome") { "registered" if v["checked_in"] == true => Icon::Ok, "checked_in" | "unregistered" => Icon::Ok, "registered" | "not_known" | "not_checked_in" | "not_ready" => Icon::Warning, _ => Icon::Error };
    // Word for word: what Control4 answers to a wrong code is known to nobody yet. The engine takes the code out.
    let said = if icon == Icon::Ok || text.contains(t(v, "said")) { "" } else { t(v, "said") };
    End { icon, text: text.into(), left, said: said.into() }
}

impl Account {
    fn running(&self) -> Option<Do> { Do::ALL.into_iter().find(|d| self.jobs.running(|t| matches!(t, Todo::Answer { what, .. } if what == d))) }
    fn begin(&mut self, what: Do, cx: &Cx) {
        self.end = None;
        self.opening = Some(what);
        self.jobs.start(Todo::Ask(what), cx.run("tools", "account_ask", json!({ "do": what.key() })));
    }
    fn close(&mut self, ask: &str, cx: &Cx) { self.jobs.start(Todo::Close, cx.run("tools", "account_answer", json!({ "ask": ask, "yes": false }))) }
    /// The questions that did not come from this page, and whether they are being read.
    fn from_ai(&self, cx: &Cx) -> (Vec<Value>, bool) {
        let read = cx.read("tools", "account_questions", json!({}));
        let Some(v) = read.value else { return (vec![], read.busy) };
        let all = v["questions"].as_array().into_iter().flatten().filter(|q| Do::of(&q["do"]).is_some_and(|d| self.opening != Some(d)) && !self.mine.contains(t(q, "ask")) && self.window.as_ref().is_none_or(|w| w.ask != t(q, "ask"))).cloned().collect();
        (all, read.busy)
    }
    fn open(&mut self, q: &Value, ai: bool) {
        let Some(what) = Do::of(&q["do"]) else { return };
        self.window = Some(Window { what, ask: t(q, "ask").into(), controller: t(q, "controller").into(), project: t(q, "project").into(), ai, second: false, typed: String::new(), field: None });
    }

    /// What came back. Called in every frame, also while another page is open. Answers an AI's question that waits.
    pub fn over(&mut self, ctx: &egui::Context, cx: &mut Cx) -> Option<String> {
        let here = self.drawn == ctx.cumulative_frame_nr();
        if !here && let Some(w) = &mut self.window { w.forget(ctx) }
        for (todo, r) in self.jobs.done() {
            match (todo, r) {
                (Todo::Ask(what), Ok(_)) => self.jobs.start(Todo::Find(what), cx.run("tools", "account_questions", json!({}))),
                (Todo::Find(what), Ok(v)) => {
                    self.opening = None;
                    match v["questions"].as_array().into_iter().flatten().find(|q| q["do"] == what.key()) {
                        Some(q) => { self.mine.insert(t(q, "ask").into()); self.open(q, false) }
                        None => self.end = Some(End::new(Icon::Warning, "The question is gone. Nothing was sent. Press the button again.")),
                    }
                }
                (Todo::Ask(_) | Todo::Find(_), Err(e)) => { self.opening = None; self.failed(&e, here, cx) }
                (Todo::Answer { .. }, Ok(v)) => {
                    let end = end_of(&v);
                    if !here { if end.icon == Icon::Ok { cx.ok(end.text.clone()) } else { kit::toast::warn(ctx, end.text.clone()) } }
                    self.end = Some(end);
                    self.after = v["state"].is_object().then(|| v["state"].clone());
                    cx.ops.refresh("tools/account_");
                }
                (Todo::Answer { what, ask }, Err(mut e)) => {
                    if STILL_OPEN.contains(&e.code.as_str()) { self.close(&ask, cx) }
                    if what == Do::Register && e.code != "timeout" { e.message += " The code was not kept: type it again when you try again." }
                    self.failed(&e, here, cx);
                }
                (Todo::Add, Ok(_)) => { cx.ok("Remote Access added"); cx.ops.refresh("tools/account_"); cx.ops.refresh("agents/") }
                (Todo::Add, Err(e)) => self.failed(&e, here, cx),
                // The question was over already: nothing is missing.
                (Todo::Close, _) => {}
            }
            ctx.request_repaint();
        }
        self.hear(ctx, cx);
        if !self.listen || !cx.ops.is_connected() { return None }
        let (q, busy) = self.from_ai(cx);
        if q.is_empty() && !busy { self.listen = false }
        q.first().and_then(|q| Some(Do::of(&q["do"])?.asks(t(q, "controller"))))
    }
    fn asked(&mut self, cx: &Cx) {
        (self.listen, self.heard) = (true, Some(Instant::now()));
        cx.ops.refresh("tools/account_questions");
    }
    /// Notices a question on every page of the program.
    fn hear(&mut self, ctx: &egui::Context, cx: &Cx) {
        let Some(session) = cx.ops.session() else { return };
        if self.ear.as_mut().is_none_or(|e| e.take().is_some()) {
            let first = self.ear.is_none();
            // It listens again before the questions are read, so that none falls in between.
            let (mut hub, session) = (session.hub(), session.clone());
            self.ear = Some(cx.ops.spawn(async move {
                // Messages were missed: there may have been one among them.
                while let Ok(m) = hub.recv().await { if m.name == "tools.account" && m.data["stage"] == "question" { break } }
                drop(session);
            }));
            if !first { self.asked(cx) }
        }
        if self.listen && let Some(at) = self.heard {
            match OPEN.checked_sub(at.elapsed()) { Some(left) => ctx.request_repaint_after(left), None => self.asked(cx) }
        }
    }
    fn failed(&mut self, e: &AreaError, here: bool, cx: &Cx) {
        if !here { cx.error(e) }
        self.end = Some(End::new(Icon::Warning, e.message.clone()));
        cx.ops.refresh("tools/account_");
    }
    pub fn on_event(&mut self, e: &LiveEvent, cx: &Cx) {
        match t(&e.data, "stage") {
            "question" => self.asked(cx),
            "question_closed" => cx.ops.refresh("tools/account_questions"),
            "done" => { self.stage.clear(); cx.ops.refresh("tools/account_") }
            s => self.stage = s.into(),
        }
    }
    /// Another system, or none: nothing here is about it.
    fn leave(&mut self, ctx: &egui::Context) {
        if let Some(mut w) = self.window.take() { w.forget(ctx) }
        (self.end, self.after) = (None, None);
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.ctx().cumulative_frame_nr();
        // Opening the page reads. What was read an hour ago says nothing about now.
        if std::mem::replace(&mut self.drawn, now) + 1 < now { cx.ops.refresh("tools/account_") }
        let there = cx.ops.is_connected();
        if !there { self.leave(ui.ctx()) }
        let read = if there { Some(cx.read("tools", "account_state", json!({}))) } else { None };
        let busy = read.as_ref().is_some_and(|r| r.busy) || self.opening.is_some();
        title(ui, Page::Account, |ui| {
            if controls::button_with(ui, Icon::Refresh, "Look Again", Tone::Normal, there && !busy && self.running().is_none(), if there { "The controller is being asked" } else { "Connect to a controller first" }).clicked() {
                // What is left for the customer to do stays until it is closed.
                if self.end.as_ref().is_some_and(|e| e.left.is_empty()) { self.end = None }
                self.after = None;
                cx.ops.refresh("tools/account_");
            }
            if busy { states::busy(ui) }
        });
        let Some(read) = read else {
            if states::offer(ui, Icon::Account, "Connect to a controller first", "", &[(Icon::Connect, "Connect...")]).is_some() { cx.publish(Msg::Run("shell.connect".into())) }
            return;
        };
        if !read.busy { self.after = None }
        // An old answer is no answer here: what stands on this page has to be so.
        let v = match (&self.after, read.value, read.error) {
            (Some(v), ..) => std::sync::Arc::new(v.clone()),
            (_, _, Some(e)) if !read.busy => {
                if e.code == "not_connected" { if states::offer(ui, Icon::Account, "Connect to a controller first", "", &[(Icon::Connect, "Connect...")]).is_some() { cx.publish(Msg::Run("shell.connect".into())) } }
                else if states::error(ui, "It is not known how the controller stands", &oops::plain(&e).0) { cx.ops.refresh("tools/account_") }
                return;
            }
            (_, Some(v), _) => v,
            _ => return states::loading(ui, "Asking the controller how it stands..."),
        };
        kit::scroll(ui, "account", |ui| controls::padded(ui, |ui| {
            { let w = ui.available_width().min(720.0); ui.set_max_width(w); }
            ui.spacing_mut().item_spacing.y = 6.0;
            self.questions(ui, &v, cx);
            if let Some(what) = self.running() {
                ui.horizontal(|ui| { states::busy(ui); ui.add(egui::Label::new(what.runs(&self.stage)).wrap()); });
                ui.add_space(6.0);
            }
            self.ended(ui);
            page(ui, &v);
            self.buttons(ui, &v, cx);
        }));
        self.dialog(ui.ctx(), &v, cx);
        if std::mem::take(&mut self.to_ovrc) { cx.publish(Msg::Show("ovrc")); cx.publish(Msg::Other { to: "ovrc", what: "control", data: Value::Null }) }
    }

    /// What an AI asked for. Only a click here answers it.
    fn questions(&mut self, ui: &mut Ui, v: &Value, cx: &Cx) {
        for q in self.from_ai(cx).0 {
            let Some(what) = Do::of(&q["do"]) else { continue };
            states::note(ui, Icon::Ai, &what.asks(t(&q, "controller")));
            let other = !t(v, "controller").is_empty() && t(&q, "controller") != t(v, "controller");
            let why = if other { "You are connected to another controller now." } else { self.why_not(what, v, cx) };
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Eye, "Look at It", Tone::Normal, why.is_empty(), why).clicked() { self.end = None; self.open(&q, true) }
                if controls::button(ui, Icon::None, "No").on_hover_text("Closes the question. Nothing is sent.").clicked() { self.mine.insert(t(&q, "ask").into()); self.close(t(&q, "ask"), cx) }
                if !why.is_empty() { controls::hint(ui, why); }
            });
            ui.add_space(8.0);
        }
    }
    fn ended(&mut self, ui: &mut Ui) {
        let Some(e) = &self.end else { return };
        let mut gone = false;
        ui.horizontal_top(|ui| {
            let w = ui.available_width() - theme::sizes().control - 8.0;
            ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                states::note(ui, e.icon, &e.text);
                if !e.said.is_empty() { controls::value(ui, &format!("The controller says: \"{}\"", e.said)); }
                if !e.left.is_empty() { states::note(ui, Icon::Warning, &e.left) }
            });
            gone = controls::icon_button(ui, Icon::Close, "Close this message").clicked();
        });
        ui.add_space(8.0);
        if gone { self.end = None }
    }
    /// Why a button is off. Empty: it can be pressed.
    fn why_not<'a>(&self, what: Do, v: &'a Value, cx: &Cx) -> &'a str {
        if cx.ops.status()["read_only"] == true || v["look_only"] == true { return "This system is marked Look Only." }
        if self.running().is_some() || self.opening.is_some() { return "Wait until the first one is finished." }
        if v["can"][what.key()] == true { return "" }
        v["why_not"][what.key()].as_str().filter(|w| !w.is_empty()).unwrap_or("The controller did not say how it stands. Press Look Again.")
    }
    fn buttons(&mut self, ui: &mut Ui, v: &Value, cx: &mut Cx) {
        let (os, yes, no) = (t(v, "os"), v["registered"] == "yes", v["registered"] == "no");
        let look_only = cx.ops.status()["read_only"] == true || v["look_only"] == true;
        ui.add_space(12.0);
        if v["agent"] == false {
            states::note(ui, Icon::Warning, t(v, "note"));
            let adding = self.jobs.running(|t| matches!(t, Todo::Add));
            let why = if look_only { "This system is marked Look Only." } else if adding { "It is being added" } else { "" };
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Add, "Add Remote Access", Tone::Primary, why.is_empty(), why).clicked() {
                    self.end = None;
                    self.jobs.start(Todo::Add, cx.run("agents", "agent_add", json!({ "name": "Remote Access", "file": "control4_agent_remoteaccess.c4i" })));
                }
                if adding { states::busy(ui) } else { controls::hint(ui, if look_only { why } else { "Adds the agent to this project. Nothing is registered by it." }); }
            });
        } else {
            controls::heading(ui, "With the 10-digit code");
            if look_only { states::note(ui, Icon::Lock, LOOK_ONLY) }
            else if v["route"] == "remote" { states::note(ui, Icon::Lock, "You are connected as a Remote System. Do this on the house's own network.") }
            else if v["answered"] == false { states::note(ui, Icon::Warning, if t(v, "note").is_empty() { "The controller did not answer. Nothing was changed." } else { t(v, "note") }) }
            if no {
                ui.add(egui::Label::new(if older(os, [3, 4, 2]) { "Use the code. We have not tried it on this version of the controller." } else { "Has the customer given you a 10-digit code? Use it here." }).wrap());
                controls::hint(ui, SWAP);
            } else if yes {
                // Advice to press a button only where it can be pressed.
                let more = if look_only || v["route"] == "remote" { "." } else { ", then press Check In." };
                if v["servers"] == "no" { states::note(ui, Icon::Warning, &format!("It is registered but does not reach Control4's servers. Check the internet at the house{more}")) }
                ui.add(egui::Label::new("The controller does not say how it was registered. If OvrC did it, unregister it in OvrC, not here.").wrap());
            } else if v["answered"] != false { ui.add(egui::Label::new("The controller did not say how it stands. Press Look Again.").wrap()); }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                for (what, icon, tone) in [(Do::Register, Icon::Key, if no { Tone::Primary } else { Tone::Normal }), (Do::CheckIn, Icon::Sync, Tone::Normal), (Do::Unregister, Icon::Unbind, Tone::Danger)] {
                    let why = self.why_not(what, v, cx);
                    let r = controls::button_with(ui, icon, what.button(), tone, why.is_empty(), why);
                    if why.is_empty() && r.on_hover_text(match what { Do::Register => "Asks for the code first", Do::CheckIn => "The controller reports to Control4 now. Asks first", Do::Unregister => "Asks first, and says what ends for the customer" }).clicked() { self.begin(what, cx) }
                }
            });
        }
        // The same reason as over the buttons is not said twice.
        if v["agent"] != false && !look_only && v["route"] != "remote" && self.running().is_none() {
            if no { controls::hint(ui, "Check In and Unregister are for a controller that is registered. This one is not."); }
            if yes { controls::hint(ui, "It is registered already. To use a new code, unregister it first."); }
        }
        ui.add_space(12.0);
        controls::heading(ui, "Through OvrC");
        let old = older(os, [3, 4, 2]);
        ui.add(egui::Label::new(if old { "Registering through OvrC needs OS 3.4.2 or newer." } else if yes { "For a controller that was registered through OvrC." } else { "No code? This is the way for a new system or a new customer." }).wrap());
        if controls::button(ui, Icon::Cloud, if yes { "Open OvrC..." } else { "Register through OvrC..." }).clicked() { cx.publish(Msg::Run(OVRC.into())) }
    }

    fn dialog(&mut self, ctx: &egui::Context, v: &Value, cx: &Cx) {
        let Some(w) = &mut self.window else { return };
        let (mut go, mut next, mut enter, mut back, mut no) = (false, false, false, false, false);
        let head = match (w.what, w.second) { (Do::Register, false) => "Register with a code (Manual Registration)", (Do::Register, true) => "Register this controller?", (Do::CheckIn, _) => "Check in with Control4 now?", (Do::Unregister, _) => "Unregister this controller?" };
        let code = digits(&w.typed);
        let ten = code.as_ref().is_some_and(|c| c.len() == 10);
        let named = kit::same_name(&w.typed, &w.controller);
        // Which account and which customer it is about, and which way it was registered: OvrC knows.
        let house = if w.what == Do::Unregister && cx.ops.has("ovrc") { Some(told(cx)) } else { None };
        let mut ovrc = false;
        let open = dialog::show(ctx, head, 480.0, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let say = |ui: &mut Ui, text: &str| { ui.add(egui::Label::new(text).wrap()); };
            if w.ai { states::note(ui, Icon::Ai, "An AI asks for this. Only you can say yes.") }
            ui.add(egui::Label::new(RichText::new(&w.controller).font(theme::body_medium()).color(theme::colors().strong)).selectable(true).wrap());
            if !w.project.is_empty() { controls::hint(ui, &format!("Project {}", w.project)); }
            match (w.what, w.second) {
                (Do::Register, false) => {
                    ui.add_space(2.0);
                    say(ui, "Enter the 10-digit registration code");
                    let r = controls::start_here(controls::named(controls::field(ui, &mut w.typed, "10 digits", 200.0), "Registration code"));
                    w.field = Some(r.id);
                    enter = ten && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    match &code {
                        None => { ui.colored_label(theme::colors().warn, "The code has only digits."); }
                        Some(c) if c.len() > 10 => { ui.colored_label(theme::colors().warn, format!("The code has 10 digits. These are {}.", c.len())); }
                        Some(c) => { controls::hint(ui, &format!("{} of 10 digits", c.len())); }
                    }
                    controls::hint(ui, "The customer finds it at customer.control4.com, signed in: My Devices > Controller Registration > Register New Controller. It is good for about 10 minutes.");
                    controls::hint(ui, "Next sends nothing yet. It asks once more first.");
                }
                (Do::Register, true) => {
                    // To read back to the customer. It is gone from the screen with the click.
                    if let Some(c) = code.as_deref().filter(|_| ten) { say(ui, &format!("Registration code: {} {} {}", &c[..4], &c[4..8], &c[8..])) }
                    say(ui, "The controller sends the code to Control4 and joins the customer's account. Your project is not changed.");
                    if v["code_worked_before"] == false { states::note(ui, Icon::Info, "This program has not registered a real controller yet: this would be the first. If the code is refused, the controller stays as it is now, not registered.") }
                }
                (Do::CheckIn, _) => say(ui, "The controller reports to Control4's servers. If the customer's account has let go of this controller, Control4 can end its registration now."),
                (Do::Unregister, _) => {
                    say(ui, "These stop for the customer: remote access, the app away from home, online updates, and the services on the Control4 account. The project stays.");
                    states::note(ui, Icon::Warning, "Only a new code from the customer's account brings them back. Make sure somebody can sign in at customer.control4.com.");
                    match house.as_ref().and_then(|h| h.as_ref()) {
                        Some(h) => { if h.through_ovrc == Some(true) { states::note(ui, Icon::Warning, &h.says) } else { states::note(ui, Icon::Info, &h.says) } }
                        None => say(ui, "Registered through OvrC? Then cancel and unregister it in OvrC."),
                    }
                    if house.is_some() { ovrc = controls::button(ui, Icon::Cloud, "Open in OvrC").on_hover_text("Closes this question. Nothing is sent.").clicked() }
                    ui.add_space(2.0);
                    let r = controls::start_here(dialog::type_name(ui, &w.controller, &mut w.typed));
                    w.field = Some(r.id);
                }
            }
        }, |ui| {
            match (w.what, w.second) {
                (Do::Register, false) => next = controls::button_with(ui, Icon::None, "Next", Tone::Primary, ten, "The code has 10 digits.").clicked(),
                (Do::Register, true) => go = controls::primary(ui, Icon::None, "Register").clicked(),
                (Do::CheckIn, _) => go = controls::primary(ui, Icon::None, "Check In").clicked(),
                (Do::Unregister, _) => go = controls::button_with(ui, Icon::None, "Unregister", Tone::Danger, named, "Type the controller's name first").clicked(),
            }
            no = controls::button(ui, Icon::None, "Cancel").clicked();
            if w.second { back = controls::button(ui, Icon::None, "Back").clicked() }
        });
        if ovrc { no = true; self.to_ovrc = true }
        if next || enter { w.second = true; ctx.request_repaint() }
        if back { w.second = false }
        if !(go || no || !open) { return }
        let Some(mut w) = self.window.take() else { return };
        self.mine.insert(w.ask.clone());
        if go {
            let mut a = json!({ "ask": w.ask, "yes": true });
            match w.what { Do::Register => a["code_secret"] = json!(code), Do::Unregister => a["typed"] = json!(w.typed.trim()), Do::CheckIn => {} }
            self.end = None;
            self.stage.clear();
            self.jobs.start(Todo::Answer { what: w.what, ask: w.ask.clone() }, cx.run("tools", "account_answer", a));
        } else { self.close(&w.ask, cx) }
        w.forget(ctx);
        ctx.request_repaint();
    }
}

/// What OvrC says about the registration of the connected controller, in a sentence. `None`: nothing (signed out, not
/// found, still reading).
struct Told { through_ovrc: Option<bool>, says: String }
fn told(cx: &Cx) -> Option<Told> {
    let house = cx.ops.read::<Value>("ovrc", "house", json!({})).value?;
    let location = house["found"]["location"].as_str()?;
    let all = cx.ops.read::<Value>("ovrc", "controllers", json!({ "location": location })).value;
    let mine = all.as_ref().and_then(|v| v["controllers"].as_array()?.iter().find(|c| c["this_one"] == true).cloned());
    let account = mine.as_ref().and_then(|c| cx.ops.read::<Value>("ovrc", "controller", json!({ "device": c["id"], "location": location })).value).map(|c| t(&c["registration"], "account_name").to_string()).unwrap_or_default();
    Some(whose(&house, mine.as_ref(), &account))
}
/// The same for the page of a migration.
pub fn way(cx: &Cx) -> Option<String> { told(cx).filter(|t| t.through_ovrc.is_some()).map(|t| t.says) }
fn whose(house: &Value, mine: Option<&Value>, account: &str) -> Told {
    let names = &house["found"]["names"];
    let mut says = format!("Customer in OvrC: {}{}.", t(names, "customer"), if t(names, "location").is_empty() || t(names, "location") == t(names, "customer") { String::new() } else { format!(", {}", t(names, "location")) });
    if !account.is_empty() { says += &format!(" Control4 account: {account}.") }
    // The account is what OvrC registered it to; the controller speaks of any registration.
    let through_ovrc = mine.and_then(|c| match (c["registered"]["is"].as_bool(), c["believes"]["is"].as_bool()) { (Some(true), _) => Some(true), (Some(false), Some(true)) => Some(false), _ => None });
    says += match through_ovrc { Some(true) => " It was registered through OvrC: unregister it there, not here.", Some(false) => " It was not registered through OvrC, so here is the right place.", None => " OvrC does not say which way it was registered." };
    Told { through_ovrc, says }
}

/// How the controller stands.
fn page(ui: &mut Ui, v: &Value) {
    let c = theme::colors();
    let line = |ui: &mut Ui, name: &str, icon: Option<(Icon, egui::Color32)>, text: &str| controls::row(ui, name, |ui| {
        if let Some((i, ink)) = icon { i.show_with(ui, theme::sizes().icon, ink); }
        ui.add(egui::Label::new(if text.is_empty() { "Not known" } else { text }).selectable(true).truncate())
    });
    let (ok, off, dim) = (Some((Icon::Ok, c.ok)), Some((Icon::Remove, c.muted)), Some((Icon::Help, c.warn)));
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        line(ui, "Controller", None, t(v, "controller"));
        if !t(v, "project").is_empty() { line(ui, "Project", None, t(v, "project")); }
        line(ui, "OS", None, t(v, "os"));
        if v["agent"] == false { return }
        let (i, s) = match t(v, "registered") { "yes" => (ok, "Yes"), "no" => (off, "No"), _ => (dim, "Not known") };
        line(ui, "Registered", i, s).on_hover_text(if s == "Yes" { "The controller has a registration file. Whether Control4 still accepts it shows when it checks in." } else { "What the controller says about itself" });
        let (i, s) = match t(v, "servers") { "yes" => (ok, "Connected"), "no" => (if v["registered"] == "yes" { Some((Icon::Warning, c.warn)) } else { off }, if v["registered"] == "no" { "Not connected, because it is not registered yet" } else { "Not connected" }), _ => (dim, "Not known") };
        line(ui, "Control4's servers", i, s);
        if let Some(on) = v["remote_access"].as_bool() { line(ui, "Remote access", if on { ok } else { off }, if on { "On" } else { "Not listed" }); }
        // Before it is registered this means nothing, and looks like something to repair.
        if v["registered"] == "yes" && let Some(on) = v["service_connections"].as_bool() { line(ui, "Service connections", if on { ok } else { off }, if on { "Allowed" } else { "Not allowed" }); }
        if let Some(at) = v["read_at_ms"].as_u64() {
            let at = kit::when::ms(at as i64).time();
            let said = if t(v, "said").is_empty() { "nothing more".to_string() } else { format!("\"{}\"", t(v, "said")) };
            ui.add_space(4.0);
            controls::hint(ui, &format!("In the controller's words: {said}, read at {at}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_pasted_code_may_have_spaces_and_dashes() {
        for s in ["0123456789", " 012-345-6789 ", "01234 56789\n", "012\u{2013}345\u{2011}6789"] { assert_eq!(digits(s).as_deref(), Some("0123456789"), "{s:?}") }
        assert_eq!(digits("01234O6789"), None);
        assert_eq!(digits("").as_deref(), Some(""));
    }
    #[test]
    fn the_question_names_the_customer_and_the_way_it_was_registered() {
        let house = json!({ "found": { "location": "l", "names": { "customer": "Lake House", "location": "Main" } } });
        let of = |r: Value, b: Value| whose(&house, Some(&json!({ "registered": { "is": r }, "believes": { "is": b } })), "lake@example.com");
        let v = of(json!(true), json!(true));
        assert_eq!((v.through_ovrc, v.says.as_str()), (Some(true), "Customer in OvrC: Lake House, Main. Control4 account: lake@example.com. It was registered through OvrC: unregister it there, not here."));
        assert_eq!(of(json!(false), json!(true)).through_ovrc, Some(false));
        assert_eq!(of(Value::Null, json!(true)).through_ovrc, None, "not known is not guessed");
    }
    #[test]
    fn versions_compare_by_number() {
        assert!(older("3.4.1", [3, 4, 2]) && older("2.10.6", [3, 4, 2]));
        assert!(!older("3.4.2", [3, 4, 2]) && !older("4.3.0", [3, 4, 2]) && !older("3.10.0", [3, 4, 2]) && !older("", [3, 4, 2]));
    }
}
