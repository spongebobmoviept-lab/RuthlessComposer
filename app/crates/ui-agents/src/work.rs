//! What every agent screen shares: running a change, asking first, saying what happened, undo.
use crate::gone::{Gone, Of};
use area::{Call, Cx, Jobs, Step, Value};
use kit::{Ask, Icon, controls, states};
use egui::Ui;

/// What to do with the answer of a finished change.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Then { Nothing, ShowScene, /** A scene without loads: it asks for them. */ NewScene, ShowAgent, ShowRow, Events, MoreEvents, Installed, /** What an agent printed. */ Said, /** What Lua printed that was typed here. */ Lua, /** Something was deleted: its number is not asked for again. */ Gone, /** Loads got one more action each. */ Action, /** A menu of buttons was made in another room. */ Moved }
/// A change: the op, its arguments, and what to say when it worked.
#[derive(Clone)]
pub struct Plan { area: &'static str, op: &'static str, args: Value, ok: String, then: Then, undo: Option<Step>, /** The argument a question's text goes into, and the text it had. */ typed: Option<(&'static str, String)>, /** Its question is still open: it waits for the answer. */ asked: bool, noted: bool, /** With "Undo" in the message. */ link: bool, /** Goes into the answer for the screen. */ with: Option<Value>, /** Its way back is not a step of its own in Undo. */ silent: bool, /** Runs when this one worked, never when it failed. */ next: Option<Box<Plan>> }
impl Plan {
    pub fn new(op: &'static str, args: Value, ok: impl Into<String>) -> Plan { Plan { area: "agents", op, args, ok: ok.into(), then: Then::Nothing, undo: None, typed: None, asked: false, noted: false, link: false, with: None, silent: false, next: None } }
    pub fn of(mut self, area: &'static str) -> Plan { self.area = area; self }
    pub fn then(mut self, t: Then) -> Plan { self.then = t; self }
    /// Also show what the answer has to say about it.
    pub fn noted(mut self) -> Plan { self.noted = true; self }
    /// These fields come back with the answer.
    pub fn with(mut self, v: Value) -> Plan { self.with = Some(v); self }
    /// Only a step on the way: nothing for Undo.
    pub fn silent(mut self) -> Plan { self.silent = true; self }
    /// The message has an "Undo" to click, for a change that is not asked about first.
    pub fn linked(mut self) -> Plan { self.link = true; self }
    /// Another change right after this one, only when this one worked.
    pub fn and_then(mut self, p: Plan) -> Plan { self.next = Some(Box::new(p)); self }
    /// The same op with these arguments takes it back.
    pub fn back(mut self, args: Value) -> Plan { let (area, op) = (self.area, self.op); self = self.back_with(vec![(op, args)]); if let Some(s) = &mut self.undo { s.back[0].area = area.into() } self }
    pub fn back_with(mut self, calls: Vec<(&'static str, Value)>) -> Plan {
        self.undo = Some(Step { title: self.ok.clone(), back: calls.into_iter().map(|(o, a)| Call::new("agents", o, a)).collect(), again: vec![Call::new(self.area, self.op, self.args.clone())] });
        self
    }
    /// The way back, and forward again, that an op gives in its answer.
    fn answered(&self, v: &Value) -> Option<Step> {
        let calls = |k: &str| list(v, k).iter().map(|c| Call::new(c["area"].as_str().unwrap_or(self.area), s(c, "op"), c["args"].clone())).collect::<Vec<_>>();
        let (back, mut again) = (calls("undo"), calls("redo"));
        if again.is_empty() { again.push(Call::new(self.area, self.op, self.args.clone())) }
        (!back.is_empty()).then(|| Step { title: self.ok.clone(), back, again })
    }
}

/// One call of a [`Batch`]: what it is about ("Cans"), and the calls that take it back.
pub struct Part { pub name: String, pub op: &'static str, pub args: Value, pub back: Vec<(&'static str, Value)> }
/// Several calls that are one change for the person who made it: one message, one step in Undo. They go one after the
/// other. When some fail, the message names them, and Undo takes back those that worked.
pub struct Batch {
    pub parts: std::collections::VecDeque<Part>,
    /// The step in Undo, and the message when all worked; empty for no message.
    pub title: String, pub ok: String,
    /// The area of the ops.
    pub area: &'static str,
    /// "load", "loads": for "3 loads saved".
    pub words: (&'static str, &'static str),
    /// Said after the message, also when all worked.
    pub also: String,
    /// The others make no sense without the first part.
    first: bool,
    /// What to do with the answers.
    then: Then, answers: Vec<Value>,
    job: Option<(Part, area::Job)>, back: Vec<Call>, again: Vec<Call>, saved: Vec<String>, failed: Vec<(String, String)>,
}
impl Batch {
    pub fn new(parts: Vec<Part>, title: impl Into<String>) -> Batch { let title = title.into(); Batch { parts: parts.into(), ok: title.clone(), title, area: "agents", words: ("load", "loads"), also: String::new(), first: false, then: Then::Nothing, answers: vec![], job: None, back: vec![], again: vec![], saved: vec![], failed: vec![] } }
    pub fn quiet(mut self) -> Batch { self.ok.clear(); self }
    pub fn then(mut self, t: Then) -> Batch { self.then = t; self }
    /// When the first part fails, the others are not tried.
    pub fn chain_first(mut self) -> Batch { self.first = true; self }
    /// Goes on with it. True when it is through.
    fn step(&mut self, cx: &Cx) -> bool {
        if let Some((p, mut job)) = self.job.take() {
            match job.take() {
                None => { self.job = Some((p, job)); return false }
                Some(Ok(v)) => {
                    // The last change is taken back first. Without a way back of its own, the answer has one.
                    let area = self.area;
                    let own = |c: &Value| Call::new(area, s(c, "op"), c["args"].clone());
                    let back: Vec<Call> = if p.back.is_empty() { list(&v, "undo").iter().map(own).collect() } else { p.back.into_iter().map(|(o, a)| Call::new(area, o, a)).collect() };
                    self.back.splice(0..0, back);
                    self.again.push(Call::new(area, p.op, p.args));
                    if !self.saved.contains(&p.name) { self.saved.push(p.name) }
                    if self.then != Then::Nothing { self.answers.push(v) }
                }
                Some(Err(e)) => { if !self.failed.iter().any(|f| f.0 == p.name) { self.failed.push((p.name, e.message)) } if self.first && self.saved.is_empty() { self.parts.clear() } }
            }
        }
        let Some(p) = self.parts.pop_front() else { return true };
        let job = cx.run(self.area, p.op, p.args.clone());
        self.job = Some((p, job));
        false
    }
    /// What to say when something failed: "3 loads saved. Cans was not: ...". With one reason for several, once.
    fn failure(&self) -> Option<String> {
        let (first, why) = self.failed.first()?;
        let n = self.saved.iter().filter(|s| !self.failed.iter().any(|f| f.0 == **s)).count();
        let start = if n == 0 { String::new() } else { format!("{} saved. ", count(n, self.words.0, self.words.1)) };
        let who = match self.failed.len() { 1 => format!("{first} was not"), m => format!("{first} and {} more were not", m - 1) };
        Some(format!("{start}{who}{}: {why}", if n == 0 { " saved" } else { "" }))
    }
    fn undo(&mut self) -> Option<Step> { (!self.back.is_empty()).then(|| Step { title: self.title.clone(), back: std::mem::take(&mut self.back), again: std::mem::take(&mut self.again) }) }
}

/// The question for a name. It stays open until the name is taken: a refused one is still there to be changed.
struct Naming { title: String, text: String, yes: String, plan: Plan, fresh: bool, sent: bool, why: String, /** It was not the name that was refused: the same one can be sent again. */ again: bool }
impl Naming {
    fn show(slot: &mut Option<Naming>, ctx: &egui::Context) -> Option<Plan> {
        let n = slot.as_mut()?;
        let (mut yes, mut no) = (false, false);
        let ready = !n.text.trim().is_empty() && !n.sent && !n.fresh && (n.why.is_empty() || n.again);
        let why = if n.sent { "Asking the controller...".to_string() } else if n.why.is_empty() { "Type something first".into() } else { n.why.clone() };
        let (title, word, sent) = (n.title.clone(), n.yes.clone(), n.sent);
        let open = crate::parts::window(ctx, &title, 420.0, |ui| {
            ui.label("Name");
            ui.add_space(4.0);
            let r = controls::field(ui, &mut n.text, "", 0.0);
            if r.changed() { n.why.clear() }
            if n.fresh {
                r.request_focus();
                let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n.text.chars().count()))));
                st.store(ui.ctx(), r.id);
            } else if r.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter)) { r.request_focus() }
            controls::named(r, "Name");
            if !n.why.is_empty() { ui.add_space(2.0); ui.colored_label(kit::colors().danger, &n.why); }
        }, |ui, enter| {
            yes = controls::button_with(ui, Icon::None, &word, controls::Tone::Primary, ready, &why).clicked() || enter && ready;
            no = controls::button(ui, Icon::None, "Cancel").clicked();
            if sent { states::busy(ui) }
        });
        n.fresh = false;
        if no || !open { *slot = None; return None }
        if !yes { return None }
        let (mut p, text) = (n.plan.clone(), n.text.trim().to_string());
        if let Some((field, from)) = p.typed.take() {
            // The present name again changes nothing. A suggested one, for a copy, is in the arguments already.
            if text == from && p.args[field].is_null() { *slot = None; return None }
            let mut back = p.args.clone();
            back[field] = from.clone().into();
            p.args[field] = text.clone().into();
            p.ok = p.ok.replace("{}", &text);
            if !from.is_empty() && p.op.contains("rename") { p = p.back(back) }
        }
        (n.sent, p.asked) = (true, true);
        Some(p)
    }
}

#[derive(Default)]
pub struct Work { jobs: Jobs<Plan>, batches: std::collections::VecDeque<Batch>, ask: Option<Ask<Plan>>, naming: Option<Naming>, gone: Option<Gone>, /** Answers the screens still have to look at. */ pub made: Vec<(Then, Value)>, waiting: Vec<Plan>, /** The change whose message has "Undo", by its place in the history. */ linked: Option<(u64, String)> }
/// The "Undo" in a message.
const UNDO: &str = "agents.undo";
impl Work {
    pub fn go(&mut self, cx: &Cx, p: Plan) { let j = cx.run(p.area, p.op, p.args.clone()); self.jobs.start(p, j) }
    /// Several calls as one change, after those that are running.
    pub fn all(&mut self, cx: &Cx, b: Batch) { if !b.parts.is_empty() { self.batches.push_back(b); cx.ctx.request_repaint() } }
    /// Ask first; `text` is what will be lost.
    pub fn sure(&mut self, title: impl Into<String>, text: impl Into<String>, yes: &str, p: Plan) { self.ask = Some(Ask::danger(title, text, yes, p)) }
    /// Ask first, with the script lines the controller takes along.
    pub fn gone(&mut self, title: impl Into<String>, text: impl Into<String>, yes: &'static str, of: Of, plan: Plan) { self.gone = Some(Gone { title: title.into(), text: text.into(), yes, of, plan }) }
    /// Ask first for something that is not lost but moves real things.
    pub fn really(&mut self, title: impl Into<String>, text: impl Into<String>, yes: &str, p: Plan) { self.ask = Some(Ask::new(title, text, yes, p)) }
    /// Ask for a name; it goes into the argument `field`. With a `start` that is not empty the change can be undone.
    pub fn name(&mut self, title: impl Into<String>, start: &str, yes: &str, field: &'static str, mut p: Plan) { p.typed = Some((field, start.into())); self.naming = Some(Naming { title: title.into(), text: start.into(), yes: yes.into(), plan: p, fresh: true, sent: false, why: String::new(), again: false }) }
    pub fn busy(&self, op: &str) -> bool { self.jobs.running(|p| p.op == op) || self.batches.iter().any(|b| b.job.iter().map(|j| &j.0).chain(&b.parts).any(|p| p.op == op)) }
    pub fn any(&self) -> bool { self.jobs.any() || !self.batches.is_empty() }
    /// Once a frame, before drawing.
    pub fn poll(&mut self, cx: &mut Cx) {
        self.made.clear();
        // The link takes back its own change and no later one.
        if self.linked.as_ref().is_some_and(|n| n.0 != cx.undo.pushed() || cx.undo.next_undo() != Some(&n.1)) { self.linked = None; kit::toast::unlink(cx.ctx, UNDO) }
        if kit::toast::pressed(cx.ctx, UNDO) && self.linked.take().is_some() { cx.undo.undo(cx.ops) }
        for p in std::mem::take(&mut self.waiting) { self.go(cx, p) }
        while let Some(b) = self.batches.front_mut() {
            if !b.step(cx) { break }
            let Some(mut b) = self.batches.pop_front() else { break };
            match b.failure() {
                Some(t) => { cx.error(&area::AreaError::internal(if b.also.is_empty() { t } else { format!("{t} {}", b.also) })) }
                None => { let t = [b.ok.as_str(), b.also.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". "); if !t.is_empty() { cx.ok(&t) } }
            }
            if let Some(s) = b.undo() { cx.undo.push(s) }
            self.made.extend(b.answers.drain(..).map(|v| (b.then, v)));
        }
        for (mut p, r) in self.jobs.done() {
            match r {
                // A name that was not taken stays in its window, with the reason under it.
                Err(e) => match self.naming.as_mut().filter(|n| p.asked && n.sent) { Some(n) => (n.sent, n.again, n.why) = (false, !["bad_request", "conflict"].contains(&e.code.as_str()), e.message), None => cx.error(&e) },
                Ok(mut v) => {
                    if let Some(w) = p.with.take() { if let (Some(v), Some(w)) = (v.as_object_mut(), w.as_object()) { v.extend(w.clone()) } }
                    if p.asked && self.naming.as_ref().is_some_and(|n| n.sent) { self.naming = None }
                    if p.link { kit::toast::ok_with(cx.ctx, p.ok.as_str(), "Undo", UNDO) } else if !p.ok.is_empty() { cx.ok(&p.ok) }
                    if let Some(n) = p.next.take() { self.waiting.push(*n); cx.ctx.request_repaint() }
                    if p.noted && !s(&v, "note").is_empty() { kit::toast::info(cx.ctx, s(&v, "note")) }
                    if let Some(s) = p.answered(&v).or_else(|| p.undo.clone()).filter(|_| !p.silent && p.then != Then::Moved) { cx.undo.push(s); if p.link { self.linked = Some((cx.undo.pushed(), p.ok.clone())) } }
                    if p.then == Then::Installed {
                        // The file is on the controller now: add the agent itself.
                        self.waiting.push(Plan::new("agent_add", p.args["then"].clone(), format!("{} added", p.args["then"]["name"].as_str().unwrap_or("Agent"))).then(Then::ShowAgent));
                        cx.ctx.request_repaint();
                    } else if p.then != Then::Nothing { self.made.push((p.then, v)) }
                }
            }
        }
    }
    /// Once a frame, after drawing.
    pub fn dialogs(&mut self, cx: &mut Cx) {
        if let Some(p) = Gone::show(&mut self.gone, cx) { self.go(cx, p) }
        if let Some((p, _)) = Ask::show(&mut self.ask, cx.ctx) { self.go(cx, p) }
        if let Some(p) = Naming::show(&mut self.naming, cx.ctx) { self.go(cx, p) }
    }
    pub fn take(&mut self, t: Then) -> Option<Value> { let i = self.made.iter().position(|(k, _)| *k == t)?; Some(self.made.remove(i).1) }
}

// ---- small things for reading answers
pub fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
pub fn i(v: &Value, k: &str) -> i64 { v[k].as_i64().unwrap_or(0) }
pub fn b(v: &Value, k: &str) -> bool { v[k].as_bool().unwrap_or(false) }
pub fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map(Vec::as_slice).unwrap_or(&[]) }
pub fn count(n: usize, one: &str, many: &str) -> String { format!("{n} {}", if n == 1 { one } else { many }) }
/// Milliseconds as seconds, without a tail of zeros.
pub fn secs(ms: i64) -> String { let s = format!("{:.3}", ms as f64 / 1000.0); s.trim_end_matches('0').trim_end_matches('.').to_string() }
pub fn ms(secs: &str) -> i64 { (secs.trim().parse::<f64>().unwrap_or(0.0) * 1000.0).round() as i64 }

/// The settings of an agent the way the `agent` op lays them out: fields, tables and notes.
pub fn sections(ui: &mut Ui, all: &[Value]) {
    let c = kit::colors();
    for (n, sec) in all.iter().enumerate() {
        ui.push_id(("section", n), |ui| controls::card(ui, s(sec, "title"), |ui| match s(sec, "kind") {
            "fields" => for r in list(sec, "rows") { controls::row(ui, s(r, "label"), |ui| { let v = plain(&r["value"]); if v.is_empty() { controls::hint(ui, "Not set"); } else { controls::value(ui, &v); } }); },
            "table" => {
                let cols = list(sec, "columns");
                egui::ScrollArea::horizontal().show(ui, |ui| egui::Grid::new("grid").striped(true).spacing([18.0, 6.0]).show(ui, |ui| {
                    for c2 in cols { ui.label(egui::RichText::new(plain(c2)).font(kit::theme::small()).color(c.muted)); }
                    ui.end_row();
                    for r in list(sec, "rows").iter().take(400) { for x in r.as_array().into_iter().flatten() { ui.label(plain(x)); } ui.end_row(); }
                }));
                if list(sec, "rows").is_empty() { controls::hint(ui, "Nothing here."); }
            }
            _ => states::note(ui, Icon::Info, s(sec, "text")),
        }));
        ui.add_space(6.0);
    }
}
pub fn plain(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), Value::Bool(b) => if *b { "Yes".into() } else { "No".into() }, v => v.to_string() } }
