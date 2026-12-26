//! Programming: at the left everything that can start a script, in the middle the script.
//! (The actions at the right are a pane of `ui-actions`.)
//!
//! * `data.rs`: the shapes of the answers; events and script lines as rows; where a line can go.
//! * `lib.rs`: what is open, and every change: one queue, so quick work stays in order.
//! * `events.rs`, `editor.rs`: the two panes. `suggest.rs`: typing a line. `fields.rs`: its values.
//! * `flow.rs`: the script as boxes and lines, instead of the list.
//! * `cond.rs`: And / Or. `dialogs.rs`: missing devices when pasting, earlier versions, XML.
//! * `wish.rs`: "What do you want it to do?": the AI drafts, the person accepts or refuses.
//! * `shared.rs`: what the columns at the left and at the right do in the same way.
//! * `pick.rs`: the window for a value a driver lets one browse for; the Actions pane uses it too.
mod cond;
mod data;
mod dialogs;
mod editor;
mod events;
mod fields;
mod flow;
pub mod date;
pub mod pick;
pub mod shared;
/// The form for the values of a command, for other pages that send one.
pub mod value { pub use crate::data::{Choice, Field}; pub use crate::fields::show; }
mod suggest;
mod wish;

use area::{Action, Area, AreaResult, Call, Command, Cx, EventRef, Jobs, Module, Msg, ScriptPos, StepKind, Value, json, op_set};
use data::{Doc, Script};
use egui::{Key, Modifiers, Ui};
use kit::{Ask, Icon, Size, Tree, pane, split};
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use suggest::Suggest;

pub fn module() -> Module { Module::new().area(Page::default()).ops(op_set!(c4_area_programming)) }

const AREA: &str = "programming";
const EXECUTES: &str = "Runs this script on the real devices now.";

/// A change that waits for the one before it.
struct Change { op: &'static str, args: Value, /** Select what is new afterwards. */ follow: bool, said: Option<&'static str>, /** Its place is where the next line goes once the changes before it are done. */ late: bool }
enum Todo { Change { op: &'static str, count: usize, before: Value, mark: String, follow: bool, said: Option<&'static str>, event: (i64, i64) }, Copy { xml: bool, cut: bool, all: bool, ids: Vec<i64> }, CheckPaste { xml: String, at: ScriptPos }, /** A whole script, or lines of it. */ Run((i64, i64)), ShowXml, /** An earlier version of the script. */ Back, /** The whole event on or off. */ Event { on: bool, event: (i64, i64) }, /** Whose line it is. */ Owner { event: (i64, i64), step: i64, to: &'static str } }
enum Question { Delete(Vec<i64>), Clear }

#[derive(Default)]
pub struct Page {
    left: events::Left,
    /// Said in plain words, drafted by the AI.
    wish: wish::Wish,
    /// The event that is open, and its script as last read.
    event: Option<EventRef>,
    doc: Option<Doc>,
    seen: Option<Arc<Script>>,
    tree: Tree,
    /// Goes up with every script that is shown.
    edition: u64,
    /// The script is shown as boxes and lines.
    lined: bool,
    flow: flow::Flow,
    /// Every line that holds others was opened once; what the user closes stays closed.
    known: HashSet<i64>,
    typed: Suggest,
    /// New lines go after the selected If or While, not into it.
    after: bool,
    /// The next condition is joined to the selected If with this.
    join: Option<&'static str>,
    /// Values being changed: the line, the action, and that they have to be saved.
    form: Option<editor::Form>,
    /// The Actions pane has this line, and which of its conditions.
    lent: Option<(i64, usize)>,
    /// A line to go to once the script is there.
    go: Option<i64>,
    /// The device whose lines somebody came to see from another page: its numbers and its name.
    about: Option<(Vec<i64>, String)>,
    /// The same as its number alone, until the script and the project are there.
    from: Option<i64>,
    queue: VecDeque<Change>,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    cond: Option<cond::CondEdit>,
    missing: Option<dialogs::Missing>,
    versions: Option<dialogs::Versions>,
    xml: Option<dialogs::Xml>,
    replace: Option<dialogs::Replace>,
    rules: bool,
    /// Paste was picked in a menu: the clipboard comes a frame later.
    paste: Option<f64>,
    /// A menu or a button did something: the lines get the keyboard back, so Delete and the arrows go on working.
    refocus: bool,
    vars: (Option<Arc<data::Project>>, dialogs::Vars),
    /// The lines (as a list or as a chart) have the keyboard.
    has: bool,
    /// What the controller said to Execute: when it was sent and whether an If is in it, or why it was not.
    sent: Option<Result<(String, bool), String>>,
    /// So many lines were copied here since the program was started.
    copied: Option<usize>,
    /// What is pasted goes to the end of the script, whatever is selected.
    to_end: bool,
    /// When something last came from the clipboard.
    clip: f64,
    /// A menu was open in the last frame.
    menu: bool,
    once: Once,
    /// The Delay that was just added gets the keyboard in its number.
    amount: bool,
    /// The sentence of a line, in its own window.
    describe: Option<String>,
    /// The event that was open is not in the project any more: what it was called. With Redo it comes back.
    gone: Option<(String, EventRef)>,
}

impl Page {
    fn at(&self) -> Option<(i64, i64)> { self.event.as_ref().map(|e| (e.device, e.event)) }
    /// The selected line, when it is one.
    fn line(&self) -> Option<i64> { self.tree.one().filter(|i| self.doc.as_ref().is_some_and(|d| d.spots.contains_key(i))) }
    /// The selected lines, outermost only.
    fn lines(&self) -> Vec<i64> { self.doc.as_ref().map_or(vec![], |d| d.outer(&self.tree.selected.iter().copied().collect())) }
    fn busy(&self) -> bool { !self.queue.is_empty() || self.jobs.running(|t| matches!(t, Todo::Change { .. })) }

    fn open(&mut self, e: EventRef, step: Option<i64>, cx: &mut Cx) {
        if self.at() != Some((e.device, e.event)) {
            self.doc = None; self.seen = None; self.known.clear(); self.queue.clear(); self.form = None; self.join = None; self.lent = None; self.sent = None; self.to_end = false; self.amount = false;
            self.tree = Tree::default();
            self.flow.close();
        }
        self.wish.open = false;
        self.go = step;
        (self.about, self.from, self.gone) = (None, None, None);
        cx.shared.event = Some(e.clone());
        self.event = Some(e);
    }

    /// The timer or macro whose script is open was deleted, or taken back with Undo: nothing can be written there.
    fn is_gone(&mut self, title: String, cx: &mut Cx) {
        self.queue.clear();
        self.gone = self.event.take().map(|e| (title, e));
        (self.event, self.doc, self.seen, self.form, self.join, self.lent, self.sent, self.about, self.from) = (None, None, None, None, None, None, None, None, None);
        self.tree = Tree::default();
        self.flow.close();
        cx.shared.event = None;
    }
    /// Come from a device: its first line in the script is the one that is meant. Not in a script of its own.
    fn seek(&mut self, cx: &Cx) {
        let (Some(id), Some(d), Some(at)) = (self.from, &self.doc, self.at()) else { return };
        let Some(p) = cx.ops.read::<data::Project>(AREA, "tree", json!({})).value else { return };
        self.from = None;
        self.about = data::thing(&p, id).filter(|(ids, _)| !ids.contains(&at.0) && !d.about(ids).is_empty());
        if let Some(l) = self.about.as_ref().and_then(|(ids, _)| d.about(ids).first().copied()) { self.tree.select(l); self.flow.fresh = true }
    }

    /// Where the next line goes.
    fn place(&self) -> ScriptPos {
        if self.lined && self.flow.open && let Some(p) = self.flow.at { return p }
        let Some(d) = &self.doc else { return ScriptPos::default() };
        let Some(id) = self.line().or_else(|| self.tree.cursor.filter(|c| d.spots.contains_key(c))) else { return ScriptPos::default() };
        if !self.after && d.step(id).is_some_and(|s| s.holds()) { ScriptPos { parent: id, before: 0 } } else { d.after(id) }
    }
    /// The same in words.
    fn place_said(&self) -> String { self.place_in(46) }
    /// With so many letters of the line it is about.
    fn place_in(&self, room: usize) -> String {
        let (Some(d), p) = (&self.doc, self.place()) else { return String::new() };
        if d.rows.is_empty() { return "is the first one".into() }
        let cut = |t: &str| if t.chars().count() > room { t.chars().take(room.saturating_sub(1)).collect::<String>() + "\u{2026}" } else { t.to_string() };
        let sel = self.line().and_then(|l| d.step(l));
        match (sel, d.step(p.parent)) {
            (Some(s), _) if p.parent != s.id => format!("goes after \"{}\"", cut(&s.text)),
            (_, Some(s)) => format!("goes inside \"{}\"", cut(&s.text)),
            _ => "goes at the end".into(),
        }
    }
    /// A chart, a copy, a run: what belongs to the open event only.
    fn is_open(&self, e: &EventRef) -> bool { self.at() == Some((e.device, e.event)) }

    // ------------------------------------------------------------------ changes

    fn change(&mut self, op: &'static str, args: Value) { self.queue.push_back(Change { op, args, follow: false, said: None, late: false }) }
    fn change_follow(&mut self, op: &'static str, args: Value) { self.queue.push_back(Change { op, args, follow: true, said: None, late: false }) }
    fn next(&mut self, cx: &mut Cx) {
        if self.jobs.running(|t| matches!(t, Todo::Change { .. })) || cx.undo.busy() { return }
        let (Some(at), Some(d)) = (self.at(), &self.doc) else { return };
        let Some(c) = self.queue.pop_front() else { return };
        let mut a = c.args;
        if c.late { a = self.place().put(a) }
        (a["device"], a["event"], a["expect"]) = (json!(at.0), json!(at.1), json!(d.script.mark));
        self.jobs.start(Todo::Change { op: c.op, count: d.script.step_count, before: d.script.lines.clone(), mark: d.script.mark.clone(), follow: c.follow, said: c.said, event: at }, cx.run(AREA, c.op, a));
    }
    fn finish(&mut self, t: Todo, r: AreaResult, cx: &mut Cx) {
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                // The window stays, with the reason in it.
                if matches!(t, Todo::Change { op: "replace_device", .. }) && let Some(r) = &mut self.replace { self.queue.clear(); r.said = e.message.clone(); return }
                if matches!(t, Todo::Change { .. }) { self.queue.clear(); self.form = None; self.flow.graph.put_back(); cx.ops.refresh(AREA) }
                // Said beside the button, where it was pressed.
                if let Todo::Run(at) = t && self.at() == Some(at) { self.sent = Some(Err(e.message.trim_end_matches('.').to_string() + ".")); return }
                return cx.error(&e)
            }
        };
        match t {
            Todo::Change { op, count, before, mark, follow, said, event } => {
                let what = v["what"].as_str().unwrap_or("change the script").to_string();
                let added = v["added"].as_i64().or_else(|| v["added"].as_array().and_then(|a| a.last()?.as_i64()));
                let now = serde_json::from_value::<Script>(v).unwrap_or_default();
                if now.mark != mark {
                    let call = |lines: &Value, expect: &str| Call::new(AREA, "restore", json!({ "device": event.0, "event": event.1, "script": lines, "expect": expect }));
                    cx.did(what.clone(), call(&before, &now.mark), call(&now.lines, &mark));
                }
                if let Some(s) = said { cx.ok(s) } else if op == "paste" { cx.ok(format!("{} pasted", data::lines(now.step_count.saturating_sub(count)))) }
                // How many lines went over, and how many could not.
                if op == "replace_device" { if let Some(r) = &mut self.replace { r.said = format!("Done: {what}.") } else { cx.ok(format!("Done: {what}")) } }
                if self.at() == Some(event) {
                    self.show(now);
                    if follow && let Some(id) = added { self.tree.select(id); self.after = false; (self.flow.at, self.flow.fresh) = (None, true) }
                }
            }
            Todo::Copy { xml, cut, all, ids } => {
                let text = v[if xml { "xml" } else { "text" }].as_str().unwrap_or("").to_string();
                cx.ctx.copy_text(text);
                let k = v["step_count"].as_u64().unwrap_or(0) as usize;
                let n = data::lines(k);
                // What the menus call "Paste 15 lines". Text on the clipboard is no lines.
                self.copied = xml.then_some(k);
                if cut { self.remove(ids) }
                let more = self.doc.as_ref().is_some_and(|d| d.rows.len() > k);
                if cut { cx.ok(format!("{n} cut")) } else if !xml { cx.ok(format!("{n} copied as text")) } else if all { cx.ok(format!("Whole script copied, {n}")) } else {
                    let t = format!("{} copied", n.replacen(" line", " selected line", 1));
                    // Who meant the whole script gets it with one click.
                    if more { kit::toast::ok_with(cx.ctx, t, "Copy All", "script.copy_all") } else { cx.ok(t) }
                }
            }
            Todo::CheckPaste { xml, at } => {
                if v["missing"].as_array().is_some_and(|m| !m.is_empty()) { self.missing = Some(dialogs::Missing::new(xml, (at.parent, at.before), &v)) }
                else { self.change_follow("paste", at.put(json!({ "xml": xml }))) }
            }
            Todo::Run(at) => {
                let now = kit::when::now().exact();
                // Only the sending is known. Of a script that is not open there is no button to say it beside.
                if self.at() == Some(at) { self.sent = Some(Ok((now, v["tests"] == true))) } else { cx.ok(format!("Sent {now}")) }
            }
            Todo::ShowXml => { let t = v["xml"].as_str().unwrap_or("").to_string(); self.xml = Some(dialogs::Xml { was: t.clone(), text: t }) }
            Todo::Back => {
                let calls = |k: &str| -> Vec<Call> { v[k].as_array().into_iter().flatten().filter_map(|c| Some(Call::new(c["area"].as_str()?, c["op"].as_str()?, c["args"].clone()))).collect() };
                let back = calls("undo");
                if !back.is_empty() { cx.undo.push(area::Step { title: "restore an earlier version".into(), back, again: calls("redo") }) }
                cx.ok("The earlier version is back");
                cx.ops.refresh(AREA);
            }
            Todo::Event { on, event } => {
                let call = |on: bool| Call::new(AREA, "enable_event", json!({ "device": event.0, "event": event.1, "enabled": on }));
                let name = cx.shared.event.as_ref().filter(|e| (e.device, e.event) == event).map(|e| e.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "the event".into());
                cx.did(area::said(if on { "enable" } else { "disable" }, &name, "", ""), call(!on), call(on));
                cx.ok(if on { "The event is enabled again" } else { "The event is disabled: its script is kept and does not run" });
                if self.at() == Some(event) { self.show(serde_json::from_value::<Script>(v).unwrap_or_default()) }
            }
            Todo::Owner { event, step, to } => {
                let call = |to: &str| Call::new(AREA, "set_owner", json!({ "device": event.0, "event": event.1, "step": step, "owner": to }));
                cx.did(format!("change the line to the {to}"), call(if to == "customer" { "dealer" } else { "customer" }), call(to));
                cx.ok(if to == "customer" { "The line is the customer's now" } else { "The line is the dealer's now" });
                if self.at() == Some(event) { self.show(serde_json::from_value::<Script>(v).unwrap_or_default()) }
            }
        }
    }
    fn show(&mut self, s: Script) {
        if self.event.is_none() { return }
        let d = Doc::new(s);
        if self.doc.as_ref().is_some_and(|o| o.script.mark != d.script.mark) { self.sent = None }
        for n in &d.rows { if n.holds && self.known.insert(n.id) { self.tree.open.insert(n.id); } }
        // Keep the keyboard near where it was when its line is gone.
        let row = self.doc.as_ref().and_then(|o| o.spots.get(&self.tree.cursor?).map(|s| s.row));
        self.tree.selected.retain(|i| d.spots.contains_key(i));
        if self.tree.selected.is_empty() && let Some(row) = row && let Some(n) = d.rows.get(row.min(d.rows.len().saturating_sub(1))) { self.tree.select(n.id) }
        if self.tree.cursor.is_some_and(|c| !d.spots.contains_key(&c)) { self.tree.cursor = self.tree.selected.first().copied() }
        if let Some(g) = self.go.take() && d.spots.contains_key(&g) { self.tree.select(g) }
        if self.about.as_ref().is_some_and(|(ids, _)| d.about(ids).is_empty()) { self.about = None }
        self.known.retain(|k| d.spots.contains_key(k));
        // The first line of an empty script is asked for at once.
        if d.rows.is_empty() && self.doc.is_none() { self.flow.open = true }
        self.edition += 1;
        self.doc = Some(d);
    }

    fn insert(&mut self, a: &Action, cx: &mut Cx) {
        if shared::look_only(cx.ops) { return kit::toast::info(cx.ctx, shared::LOOK) }
        if self.event.is_none() { return kit::toast::warn(cx.ctx, "Pick an event at the left first.") }
        match a.kind { StepKind::And => return self.arm("and", cx), StepKind::Or => return self.arm("or", cx), StepKind::Else => return self.add_else(cx), _ => {} }
        self.insert_at(a.to_json(), matches!(a.kind, StepKind::If | StepKind::While), None, cx.shared.position, cx);
    }
    fn insert_at(&mut self, action: Value, test: bool, join: Option<&str>, p: ScriptPos, cx: &mut Cx) {
        let join = join.map(str::to_string).or_else(|| self.join.map(str::to_string));
        if let Some(j) = join {
            if !test { return kit::toast::warn(cx.ctx, "And / Or needs a conditional. Pick one, or press Escape") }
            let Some(id) = self.line().and_then(|l| self.doc.as_ref()?.test_at(l)).map(|s| s.id) else { return kit::toast::warn(cx.ctx, "Select the If or While first, then press And or Or above the script.") };
            self.join = None;
            return self.change("join_condition", json!({ "step": id, "join": j, "action": action }));
        }
        if action["key"] == "flow.else" { return self.add_else(cx) }
        self.put(json!({ "action": action }), p);
    }
    /// A new line. While a change before it still runs, its place is known only afterwards: behind what that one adds.
    fn put(&mut self, a: Value, p: ScriptPos) {
        let late = self.busy() && p == self.place();
        self.queue.push_back(Change { op: "add_step", args: if late { a } else { p.put(a) }, follow: true, said: None, late });
    }
    /// "if a and b" in one go: one line, one step to undo.
    fn insert_several(&mut self, condition: Value, looped: bool, cx: &mut Cx) {
        let Some(j) = self.join.take() else { let p = self.place(); return self.put(json!({ "condition": condition, "loop": looped }), p) };
        let Some(id) = self.line().and_then(|l| self.doc.as_ref()?.test_at(l)).map(|s| s.id) else { return kit::toast::warn(cx.ctx, "Select the If or While first, then press And or Or above the script.") };
        self.change("join_condition", json!({ "step": id, "join": j, "condition": condition }))
    }
    fn flow(&mut self, key: &str, values: Value) {
        let p = self.place();
        self.put(json!({ "action": { "device": 0, "key": key, "values": values } }), p);
    }
    /// The If an Else can be added to now.
    fn wants_else(&self) -> Result<i64, &'static str> {
        let (Some(d), Some(l)) = (&self.doc, self.line()) else { return Err("Select an If first") };
        let mut id = l;
        loop {
            let s = d.step(id).ok_or("Select an If first")?;
            if s.kind == 2 { return if d.els(id).is_some() { Err("This If already has an Else") } else { Ok(id) } }
            if s.kind == 4 { return Err("This If already has an Else") }
            id = d.parent(id);
        }
    }
    /// On the chart: where the first line of the Else of the selected If goes.
    fn no_of(&self) -> Option<ScriptPos> {
        let (d, mut id) = (self.doc.as_ref()?, self.line()?);
        loop {
            let s = d.step(id)?;
            if s.kind == 2 { return Some(ScriptPos { parent: d.els(id).map_or(-id, |e| e.id), before: 0 }) }
            id = d.parent(id);
        }
    }
    fn add_else(&mut self, cx: &mut Cx) {
        match self.wants_else() {
            Ok(id) => { let p = self.doc.as_ref().unwrap().after(id); self.change_follow("add_step", json!({ "parent": p.parent, "before": p.before, "action": { "device": 0, "key": "flow.else" } })) }
            Err(why) => kit::toast::warn(cx.ctx, why),
        }
    }
    fn arm(&mut self, j: &'static str, cx: &mut Cx) {
        if self.line().and_then(|l| self.doc.as_ref()?.test_at(l)).is_none() { return kit::toast::warn(cx.ctx, "Select the If or While first, then press And or Or above the script.") }
        self.join = if self.join == Some(j) { None } else { Some(j) };
        self.typed.focus = self.join.is_some();
        // What comes next is a condition: the pane at the right shows those.
        if self.join.is_some() { cx.publish(Msg::Other { to: "actions", what: "tab", data: json!("conditions") }) }
    }
    fn move_to(&mut self, ids: Vec<i64>, to: ScriptPos) { if !ids.is_empty() { self.change("move_step", to.put(json!({ "steps": ids }))) } }
    /// As a list or as lines; the choice is remembered.
    fn show_as(&mut self, lined: bool, cx: &mut Cx) {
        (self.lined, self.join) = (lined, None);
        cx.settings.set("script.lines", lined);
        self.flow.close();
        // An empty script asks for its first line.
        self.flow.open = self.doc.as_ref().is_some_and(|d| d.rows.is_empty());
        self.flow.fresh = true;
    }
    fn remove(&mut self, ids: Vec<i64>) { if !ids.is_empty() { self.change("remove_step", json!({ "steps": ids })) } }
    fn ask_remove(&mut self) {
        let ids = self.lines();
        let Some(d) = &self.doc else { return };
        let n: usize = ids.iter().map(|i| count(d.step(*i)) + d.els(*i).map_or(0, |e| count(Some(e)))).sum();
        if n > ids.len() {
            // Undo brings them back, so Enter may say yes.
            let what = if let [one] = ids[..] { format!("\"{}\" goes, with {} inside it.", d.step(one).map_or("", |s| &s.text), data::lines(n - 1)) } else { format!("{} go, with {} inside them.", data::lines(ids.len()), data::lines(n - ids.len())) };
            self.ask = Some(Ask::new("Delete these lines", format!("{what} Undo brings them back."), "Delete", Question::Delete(ids)));
        } else { self.remove(ids) }
    }
    fn copy(&mut self, xml: bool, cut: bool, all: bool, cx: &mut Cx) {
        let Some(at) = self.at() else { return };
        let ids = if all { vec![] } else { self.lines() };
        if ids.is_empty() && !all { return }
        let mut a = json!({ "device": at.0, "event": at.1 });
        if !all { a["steps"] = json!(ids) }
        self.jobs.start(Todo::Copy { xml, cut, all, ids }, cx.run(AREA, "export", a));
    }
    /// What is on the clipboard: programming goes into the script, a sentence into the field.
    fn pasted(&mut self, text: &str, cx: &mut Cx) {
        self.paste = None;
        if self.event.is_none() { return kit::toast::info(cx.ctx, "Open an event first.") }
        if shared::look_only(cx.ops) { return kit::toast::info(cx.ctx, shared::LOOK) }
        if !text.trim_start().starts_with('<') { self.typed.text = text.lines().next().unwrap_or("").trim().to_string(); self.typed.focus = true; return }
        let at = if std::mem::take(&mut self.to_end) { ScriptPos::default() } else { self.place() };
        self.jobs.start(Todo::CheckPaste { xml: text.into(), at }, cx.run(AREA, "check_paste", json!({ "xml": text })));
    }
    fn run_lines(&mut self, a: Value, cx: &mut Cx) {
        let Some(at) = self.at() else { return };
        let mut a = a;
        (a["device"], a["event"]) = (json!(at.0), json!(at.1));
        self.sent = None;
        self.jobs.start(Todo::Run(at), cx.run(AREA, "run_steps", a));
    }

    fn ask_paste(&mut self, cx: &Cx) { self.paste = Some(cx.ctx.input(|i| i.time)); cx.ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste) }
    /// Copy, paste and redo mean the script wherever the keyboard is on this page, except in a field for text.
    fn clipboard(&mut self, ui: &Ui, cx: &mut Cx) {
        let (now, came) = ui.input(|i| (i.time, i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
        if came { self.clip = now }
        let typing = ui.ctx().text_edit_focused();
        if typing || self.has || self.ask.is_some() || self.cond.is_some() || ui.ctx().memory(|m| m.top_modal_layer().is_some()) {
            // An empty clipboard says nothing at all: only the key that goes up again tells that it was pressed.
            if !typing && self.has { self.nothing_came(ui, cx, now) }
            return
        }
        for e in ui.input(|i| i.events.clone()) {
            match e {
                egui::Event::Copy if self.once.first(Key::C, cx) => if self.event.is_none() { kit::toast::info(cx.ctx, "Open an event first.") } else { let all = self.lines().is_empty(); self.copy(true, false, all, cx) },
                egui::Event::Paste(t) if self.paste.is_none() && self.once.first(Key::V, cx) => self.pasted(&t, cx),
                _ => {}
            }
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y)) { cx.undo.redo(cx.ops) }
        self.nothing_came(ui, cx, now)
    }
    /// Nothing on the page has the keyboard (a button was clicked): letters are the next line.
    fn letters(&mut self, ui: &Ui) {
        if self.doc.is_none() || self.ask.is_some() || self.cond.is_some() || egui::Popup::is_any_open(ui.ctx()) || ui.memory(|m| m.focused().is_some() || m.top_modal_layer().is_some()) { return }
        let mut typed = String::new();
        ui.input_mut(|i| i.events.retain(|e| if let egui::Event::Text(t) = e { typed.push_str(t); false } else { true }));
        if !typed.trim().is_empty() { self.typed.text.push_str(&typed); self.typed.focus = true }
    }
    fn nothing_came(&mut self, ui: &Ui, cx: &mut Cx, now: f64) {
        let up = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::V, pressed: false, modifiers, .. } if modifiers.command)));
        if up && now - self.clip > 1.5 && self.paste.is_none() { kit::toast::info(cx.ctx, if self.event.is_none() { "Open an event first." } else { NOTHING }) }
    }

    // ------------------------------------------------------------------ dialogs

    fn dialogs(&mut self, cx: &mut Cx) {
        let asked = self.ask.is_some();
        if asked { shared::enter_presses_the_ring(cx.ctx) }
        let answer = Ask::show(&mut self.ask, cx.ctx);
        // The keyboard goes back to the lines, whatever the answer was: the next Delete works at once.
        if asked && self.ask.is_none() { self.refocus = true }
        if let Some((q, _)) = answer { match q { Question::Delete(ids) => self.remove(ids), Question::Clear => self.change("clear_event", json!({})) } }
        if let Some(c) = &mut self.cond {
            let step = c.step;
            match c.show(cx) { Ok(true) => {} Ok(false) => self.cond = None, Err(v) => { self.cond = None; self.change("set_condition", json!({ "step": step, "condition": v })) } }
        }
        if self.rules { self.rules = dialogs::rules(cx.ctx) }
        if self.describe.as_ref().is_some_and(|t| !dialogs::describe(cx.ctx, t)) { self.describe = None; self.refocus = true }
        if let Some(m) = &mut self.missing && let Some(go) = m.show(cx.ctx) {
            let m = self.missing.take().unwrap();
            if go { self.change_follow("paste", ScriptPos { parent: m.parent, before: m.before }.put(json!({ "xml": m.xml, "map": m.map(), "replace": m.before == -1 }))) }
        }
        if let (Some(v), Some(at)) = (&mut self.versions, self.event.as_ref().map(|e| (e.device, e.event))) {
            if let Some(done) = v.show(cx, at.0, at.1) {
                self.versions = None;
                if let Some(version) = done { self.jobs.start(Todo::Back, cx.run("find", "restore", json!({ "scripts": [{ "device": at.0, "event": at.1, "version": version }] }))) }
            }
        }
        if let (true, Some(d), Some(at)) = (self.replace.is_some(), &self.doc, self.at()) {
            let line = self.line().and_then(|l| d.step(l)).map(|s| (s.id, s.text.as_str()));
            match self.replace.as_mut().and_then(|r| r.show(cx, at, line)) {
                Some(dialogs::Press::Close) => { self.replace = None; self.refocus = true }
                Some(dialogs::Press::Go(l)) => { self.tree.select(l); self.flow.fresh = true }
                Some(dialogs::Press::Do { find, with, only }) => {
                    let mut a = json!({ "find": find["device"], "with": with["device"] });
                    if find["variable"].is_i64() { (a["find_variable"], a["with_variable"]) = (find["variable"].clone(), with["variable"].clone()) }
                    if let Some(l) = only { a["steps"] = json!([l]); a["alone"] = json!(true) }
                    self.change("replace_device", a);
                }
                None => {}
            }
        }
        if let Some(x) = &mut self.xml && let Some(save) = x.show(cx.ctx) {
            let x = self.xml.take().unwrap();
            if save { self.queue.push_back(Change { op: "paste", args: json!({ "xml": x.text, "replace": true }), follow: false, said: Some("The script was replaced"), late: false }) }
        }
    }
}
/// The keys for copy, cut and paste, each once for every time it goes down. A key that is held repeats, and a program that
/// works this one may send the key beside what it means: neither copies or pastes a second time.
#[derive(Default)]
struct Once(Vec<(Key, f64)>);
impl Once {
    /// The key was not down yet.
    fn first(&mut self, k: Key, cx: &Cx) -> bool {
        let now = cx.ctx.input(|i| i.time);
        let down = self.0.iter().any(|x| x.0 == k && now - x.1 < 2.0);
        self.0.retain(|x| x.0 != k);
        self.0.push((k, now));
        !down
    }
    /// The command came by its key, and the clipboard has done it already.
    fn twice(&self, id: &str) -> bool { let k = match id { "script.copy" => Key::C, "script.cut" => Key::X, _ => Key::V }; self.0.iter().any(|x| x.0 == k) }
    /// At the end of a frame: which keys went up, or were let go where nobody saw it.
    fn look(&mut self, cx: &Cx) { let (now, up) = cx.ctx.input(|i| (i.time, i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: false, .. } = e { Some(*key) } else { None }).collect::<Vec<_>>())); self.0.retain(|x| !up.contains(&x.0) && now - x.1 < 2.0) }
}
/// What changes something on the controller, or runs it.
const WRITES: &[&str] = &["script.up", "script.down", "script.event", "script.enable", "script.comment", "script.condition", "script.cut", "script.paste", "script.replace", "script.delete", "script.clear", "script.owner", "script.nest", "script.unnest", "script.run", "script.run_lines", "script.run_from", "script.type"];
const ELSE: &str = "An Else moves with its If. Move the If instead";
const NOTHING: &str = "Nothing to paste. Copy lines in a script first.";
fn count(s: Option<&data::Step>) -> usize { s.map_or(0, |s| 1 + s.steps.iter().map(|s| count(Some(s))).sum::<usize>()) }

impl Area for Page {
    fn key(&self) -> &'static str { "script" }
    fn name(&self) -> &'static str { "Programming" }
    fn icon(&self) -> Icon { Icon::AreaProgramming }
    fn order(&self) -> i32 { 50 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.lined = cx.settings.flag("script.lines");
        for (t, r) in self.jobs.done() { self.finish(t, r, cx) }
        // Somebody else may have opened another one.
        if cx.shared.event != self.event && let Some(e) = cx.shared.event.clone() { self.open(e, None, cx) }
        // The menu's Paste.
        if let Some(t) = self.paste {
            let got = ui.input(|i| i.events.iter().find_map(|e| if let egui::Event::Paste(s) = e { Some(s.clone()) } else { None }));
            if let Some(s) = got {
                // The lines have the keyboard again after a menu: they must not take the same paste a second time.
                ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_))));
                self.pasted(&s, cx)
            } else if ui.input(|i| i.time) - t > 2.0 { self.paste = None; self.to_end = false; kit::toast::info(cx.ctx, NOTHING) }
        }
        self.clipboard(ui, cx);
        if !shared::look_only(cx.ops) { self.letters(ui) }
        if kit::toast::pressed(cx.ctx, "script.copy_all") { self.copy(true, false, true, cx) }
        let [left, mid] = split::columns(ui, "script", [Size::Fixed(330.0, 220.0), Size::Rest(360.0)]);
        if let Some(e) = pane(ui, left, |ui| self.left.show(ui, cx, self.event.as_ref())) {
            match e {
                events::Want::Open(e, hand) => { if !self.is_open(&e) { self.open(e, None, cx) } if hand { self.refocus = true } }
                events::Want::Paste(e) => { if !self.is_open(&e) { self.open(e, None, cx) } self.to_end = true; self.ask_paste(cx) }
                events::Want::Copy(e) => self.jobs.start(Todo::Copy { xml: true, cut: false, all: true, ids: vec![] }, cx.run(AREA, "export", json!({ "device": e.device, "event": e.event }))),
                events::Want::Run(e) => self.jobs.start(Todo::Run((e.device, e.event)), cx.run(AREA, "execute", json!({ "device": e.device, "event": e.event }))),
                events::Want::Enable(e, on) => self.jobs.start(Todo::Event { on, event: (e.device, e.event) }, cx.run(AREA, "enable_event", json!({ "device": e.device, "event": e.event, "enabled": on }))),
            }
        }
        if let Some(e) = self.wish.follow(cx, self.wish.open || self.event.is_none()) {
            self.left.go_event(&e);
            // Its lines are other ones now, also when it was open before.
            self.wish.open = false;
            self.open(e, None, cx);
        }
        self.seek(cx);
        pane(ui, mid, |ui| self.editor(ui, cx));
        self.dialogs(cx);
        self.next(cx);
        self.once.look(cx);
        cx.shared.position = self.place();
        // The column at the right says it beside its button.
        let said = if self.doc.is_some() { self.place_said() } else { String::new() };
        let joins = self.join.and_then(|j| Some(format!("joins with {}: \"{}\"", if j == "and" { "And" } else { "Or" }, self.doc.as_ref()?.test_at(self.line()?)?.text)));
        shared::say_place(cx.ctx, if let Some(j) = joins { j } else { match said.strip_prefix("goes ") { Some(t) => t.to_string(), None if said.is_empty() => said, None => "as the first line".into() } }, self.join.is_some());
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let some = !self.lines().is_empty();
        let d = self.doc.as_ref();
        let any = d.is_some_and(|d| !d.rows.is_empty());
        let one = self.line().and_then(|l| d?.step(l));
        let first = self.lines().first().copied();
        let (why, none, shut) = ("Select a line of the script first", "Open an event with a script first", "Open an event first");
        let on = self.lines().iter().all(|i| d.and_then(|d| d.step(*i)).is_some_and(|s| s.enabled));
        let off = d.is_some_and(|d| d.script.event_off);
        let mv = |r: Result<ScriptPos, &'static str>| r.err().map(str::to_string);
        // Keys that mean something else in the trees belong to the script only while its lines have the keyboard. An open
        // menu shows them.
        let own = self.has || egui::Popup::is_any_open(cx.ctx);
        let key = |c: Command, on: bool, k: Key| if on { c.key(Modifiers::COMMAND, k) } else { c };
        let edit = |id: &'static str, title: &str, icon: Icon| Command::new(id, title, icon).menu("Edit");
        // Composer's order, as in the menu of a line (`flow::MENU`).
        let mut out = vec![
            key(edit("script.up", "Move Up", Icon::Up), own, Key::U).or_key(Modifiers::ALT, Key::ArrowUp).only_if(some, why),
            key(edit("script.down", "Move Down", Icon::Down), own, Key::D).or_key(Modifiers::ALT, Key::ArrowDown).only_if(some, why),
            edit("script.event", if off { "Enable Event" } else { "Disable Event" }, Icon::Hidden).only_if(any, none),
            key(edit("script.enable", if on { "Disable Item" } else { "Enable Item" }, Icon::Hidden), own, Key::E).only_if(some, why),
            edit("script.comment", "Insert Comment", Icon::Comment).key(Modifiers::COMMAND, Key::Slash).only_if(d.is_some(), shut),
            edit("script.condition", "Edit Expression...", Icon::Conditional).only_if(one.is_some_and(|s| s.is_test()), "Select an If or a While first"),
            edit("script.describe", "View Code Item Description", Icon::Text).only_if(one.is_some(), "Select one line first"),
            edit("script.copy_all", "Copy All", Icon::Copy).only_if(any, none),
            key(edit("script.copy", "Copy Selected", Icon::Copy), own, Key::C).only_if(some, why),
            key(edit("script.cut", "Cut Selected", Icon::Cut), own, Key::X).only_if(some, why),
            key(edit("script.paste", &self.copied.map_or("Paste".into(), |n| format!("Paste {}", data::lines(n))), Icon::Paste), own, Key::V).only_if(d.is_some(), shut),
            key(edit("script.replace", "Find and Replace...", Icon::Compare), own, Key::R).only_if(any, none),
            edit("script.delete", "Delete", Icon::Delete).only_if(some, why),
            edit("script.clear", "Delete All...", Icon::Delete).only_if(any, none),
            edit("script.owner", if one.is_some_and(|s| s.creator == data::CUSTOMER) { "Change to Dealer" } else { "Change to Customer" }, Icon::Users)
                .only_if(one.is_some_and(|s| matches!(s.kind, 1 | 5) && d.is_some_and(|d| d.parent(s.id) == 0)), "Select a command or a comment at the top level of the script first"),
            edit("script.nest", "Move Into the One Above", Icon::Indent).only_if(some, why),
            edit("script.unnest", "Move Out", Icon::Outdent).only_if(some, why),
            // No keys for these: one slip would run things in a real house.
            edit("script.run", "Execute", Icon::Play).about(EXECUTES).only_if(any, none).only_if(!any || !off, events::DISABLED),
            Command::new("script.run_lines", "Execute Selected", Icon::Play).about("Runs the selected lines on the real devices now.").only_if(some, why),
            Command::new("script.run_from", "Execute From Here", Icon::Next).about("Runs this line and all after it on the real devices now.").only_if(one.is_some(), "Select one line first"),
            Command::new("script.ask", "Say What It Should Do...", Icon::Ai).about(wish::ABOUT.what),
            Command::new("script.type", "Type a Line", Icon::Edit).key(Modifiers::COMMAND, Key::L).only_if(d.is_some(), shut),
            // The Edit menu has to fit on a screen 800 high: what has no menu here is in the menu of the script.
            Command::new("script.copy_text", "Copy as Text", Icon::Text).only_if(any, none),
            Command::new("script.xml", "Script as XML...", Icon::Xml).menu("View").only_if(any, none),
            Command::new("script.versions", "Script Changes...", Icon::History).menu("View").only_if(d.is_some(), shut),
            Command::new("script.rules", "How a Script Runs", Icon::Info).menu("Help"),
            Command::new("script.lines", "Script as Chart", Icon::Else).menu("View").checked(self.lined),
        ];
        if let (Some(d), Some(f)) = (d, first) {
            // An Else goes where its If goes.
            let els = self.lines().iter().any(|i| d.step(*i).is_some_and(|s| s.kind == 4));
            for c in &mut out {
                match c.id { "script.nest" | "script.unnest" | "script.up" | "script.down" if els => c.off = Some(ELSE.into()), "script.nest" => c.off = mv(d.nest(f)), "script.unnest" => c.off = mv(d.unnest(f)), "script.up" if d.up(f).is_none() => c.off = Some("It is the first line".into()), "script.down" if self.lines().last().and_then(|l| d.down(*l)).is_none() => c.off = Some("It is the last line".into()), _ => {} }
            }
        }
        if shared::look_only(cx.ops) { for c in out.iter_mut().filter(|c| WRITES.contains(&c.id)) { c.off = Some(shared::LOOK.into()) } }
        out
    }

    fn run(&mut self, id: &str, cx: &mut Cx) {
        if WRITES.contains(&id) && shared::look_only(cx.ops) { return kit::toast::info(cx.ctx, shared::LOOK) }
        let ids = self.lines();
        let (first, last) = (ids.first().copied(), ids.last().copied());
        if id == "script.rules" { self.rules = true }
        if id == "script.ask" { self.wish.open = true }
        if id == "script.lines" { self.show_as(!self.lined, cx) }
        let Some(d) = &self.doc else { return };
        match id {
            "script.up" | "script.down" | "script.nest" | "script.unnest" if ids.iter().any(|i| d.step(*i).is_some_and(|s| s.kind == 4)) => kit::toast::info(cx.ctx, ELSE),
            "script.up" => if let Some(p) = first.and_then(|f| d.up(f)) { self.move_to(ids, p) },
            "script.down" => if let Some(p) = last.and_then(|l| d.down(l)) { self.move_to(ids, p) },
            "script.nest" | "script.unnest" => if let Some(f) = first { match if id == "script.nest" { d.nest(f) } else { d.unnest(f) } { Ok(p) => { self.tree.open.insert(p.parent); self.move_to(ids, p) } Err(why) => kit::toast::info(cx.ctx, why) } },
            "script.enable" => { let on = !ids.iter().all(|i| d.step(*i).is_some_and(|s| s.enabled)); if !ids.is_empty() { self.change("enable_step", json!({ "steps": ids, "enabled": on })) } }
            "script.condition" => self.cond = self.line().and_then(|l| d.step(l)).filter(|s| s.is_test()).map(cond::CondEdit::new),
            "script.comment" => { self.typed.text = "# ".into(); self.typed.focus = true }
            "script.type" => self.typed.focus = true,
            "script.copy" | "script.cut" | "script.paste" if self.once.twice(id) => {}
            "script.copy" => self.copy(true, false, false, cx),
            "script.cut" => self.copy(true, true, false, cx),
            "script.copy_all" => self.copy(true, false, true, cx),
            "script.copy_text" => self.copy(false, false, true, cx),
            "script.paste" => self.ask_paste(cx),
            "script.describe" => self.describe = self.line().and_then(|l| d.step(l)).map(|s| s.text.clone()),
            "script.delete" => self.ask_remove(),
            "script.clear" => self.ask = Some(Ask::danger("Delete All", format!("All {} of \"{}\" go. Undo brings them back.", data::lines(d.script.step_count), d.script.title), "Delete", Question::Clear)),
            "script.xml" => if let Some(at) = self.at() { self.jobs.start(Todo::ShowXml, cx.run(AREA, "export", json!({ "device": at.0, "event": at.1 }))) },
            "script.versions" => self.versions = Some(Default::default()),
            "script.run" => if let Some(at) = self.at() { self.sent = None; self.jobs.start(Todo::Run(at), cx.run(AREA, "execute", json!({ "device": at.0, "event": at.1 }))) },
            "script.run_lines" => if !ids.is_empty() { self.run_lines(json!({ "steps": ids }), cx) },
            "script.run_from" => if let Some(l) = self.line() { self.run_lines(json!({ "from": l }), cx) },
            "script.replace" => self.replace = Some(dialogs::Replace { near: self.line(), ..Default::default() }),
            "script.event" => if let Some(at) = self.at() { let on = d.script.event_off; self.jobs.start(Todo::Event { on, event: at }, cx.run(AREA, "enable_event", json!({ "device": at.0, "event": at.1, "enabled": on }))) },
            "script.owner" => if let (Some(at), Some(s)) = (self.at(), self.line().and_then(|l| d.step(l))) {
                let (step, to) = (s.id, if s.creator == data::CUSTOMER { "dealer" } else { "customer" });
                self.jobs.start(Todo::Owner { event: at, step, to }, cx.run(AREA, "set_owner", json!({ "device": at.0, "event": at.1, "step": step, "owner": to })))
            },
            _ => {}
        }
    }

    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { area: "script", .. } | Msg::OpenScript { .. } | Msg::Other { to: "script", .. } | Msg::Insert(_) | Msg::ReplaceStep { .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            Msg::OpenItem { id, .. } => self.left.go(id),
            Msg::OpenScript { event, step } => {
                self.left.go_event(&event);
                self.open(event, step, cx);
                // The device that was selected where the link was clicked.
                self.from = cx.shared.items.first().copied().filter(|_| step.is_none() && cx.shared.items.len() == 1);
            }
            Msg::Other { what: "timer", data, .. } => self.typed.timer_is(data == true),
            Msg::Insert(a) => self.insert(&a, cx),
            Msg::ReplaceStep { event, step, action } if self.at() == Some((event.device, event.event)) => {
                let mut a = json!({ "step": step, "action": action.to_json() });
                if let Some((_, t)) = self.lent.take().filter(|l| l.0 == step) { a["test"] = json!(t) }
                self.change("update_step", a);
            }
            _ => {}
        }
    }
}
