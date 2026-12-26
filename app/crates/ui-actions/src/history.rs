//! Earlier versions of every script, and what is different between two of them.
use crate::find::{list, s};
use crate::remember;
use area::{Cx, EventRef, Jobs, Msg, Value, json};
use egui::{RichText, Ui};
use kit::{Ask, Icon, Node, Size, Tree, colors, controls, pane, split, states, theme, tree};
use std::sync::Arc;

#[derive(Default)]
pub struct History {
    only_open: bool,
    tree: Tree,
    made: Option<Arc<Value>>,
    nodes: Vec<Node>,
    rows: Vec<Value>,
    /// Show everything that changed since this row, instead of this row alone.
    since: bool,
    ask: Option<Ask<Todo>>,
    jobs: Jobs<Todo>,
}
#[derive(Clone)]
enum Todo { Mark, Restore(Value, String) }

/// The day and the time, as the clock on the wall had it then.
fn when(ms: i64) -> (String, String) {
    use chrono::{Local, TimeZone};
    match Local.timestamp_millis_opt(ms).single() { Some(t) => (t.format("%a %b %-d, %Y").to_string(), t.format("%-I:%M %p").to_string()), None => Default::default() }
}

impl History {
    pub fn finish(&mut self, cx: &mut Cx) {
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (_, Err(e)) => {
                    if let Some(d) = e.detail.as_ref().filter(|d| d["undo"].is_array()) { remember(cx, "half done restore", d) }
                    cx.error(&e)
                }
                (Todo::Mark, Ok(_)) => cx.ok("This version has a name now"),
                (Todo::Restore(_, title), Ok(v)) => if v["changed"] == 0 { cx.ok("The script was the same already") } else { cx.ok("The script is back"); remember(cx, format!("restore of {title}"), &v) },
            }
        }
        if let Some((t, text)) = Ask::show(&mut self.ask, cx.ctx) {
            let job = match &t { Todo::Mark => cx.run("find", "history_mark", json!({ "name": text })), Todo::Restore(a, _) => cx.run("find", "restore", a.clone()) };
            self.jobs.start(t, job);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let open = cx.shared.event.clone();
        controls::toolbar(ui, |ui| {
            if controls::button(ui, Icon::Add, "Name This Version...").on_hover_text("To compare with it later").clicked() { self.ask = Some(Ask::text("Name This Version", "Name, for example: before the kitchen change", "", "Save", Todo::Mark)) }
            if open.is_some() { controls::switch(ui, &mut self.only_open, "Only the open script"); }
        });
        let args = match open.filter(|_| self.only_open) { Some(e) => json!({ "device": e.device, "event": e.event, "limit": 1000 }), None => json!({ "limit": 1000 }) };
        let Some(v) = cx.ops.read::<Value>("find", "history", args).show(ui, cx.ops, "Reading the history...") else { return };
        if !self.made.as_ref().is_some_and(|m| Arc::ptr_eq(m, &v)) { self.rows(&v); self.made = Some(v) }
        if self.nodes.is_empty() { return states::empty(ui, Icon::Restore, "No history yet", "From now on every change to a script is kept on this computer.") }
        let [left, right] = split::columns(ui, "find.history", [Size::Fixed(430.0, 260.0), Size::Rest(320.0)]);
        pane(ui, left, |ui| { self.tree.view(&self.nodes).single().empty("Nothing here").show(ui); });
        pane(ui, right, |ui| self.detail(ui, cx));
    }

    fn rows(&mut self, v: &Value) {
        self.nodes.clear();
        self.rows = list(v, "history").into_iter().filter(|r| r["what"] != "first seen").cloned().collect();
        let mut day = String::new();
        for (i, r) in self.rows.iter().enumerate() {
            let (d, t) = when(r["at"].as_i64().unwrap_or(0));
            if d != day { let id = tree::key(&("day", &d)); self.tree.open.insert(id); self.nodes.push(Node::new(id, 0, d.clone(), Icon::Clock)); day = d }
            let n = if r["what"] == "mark" { Node::new(i as i64 + 1, 1, s(r, "mark"), Icon::Info) } else { Node::new(i as i64 + 1, 1, s(r, "title"), if r["what"] == "emptied" { Icon::Delete } else { Icon::Edit }) };
            self.nodes.push(n.detail(t));
        }
        // The start of the history is one row, not one for each script.
        if let Some(at) = v["since"].as_i64() {
            let (d, t) = when(at);
            self.rows.push(json!({ "at": at, "what": "mark", "mark": "The history begins" }));
            if d != day { let id = tree::key(&("day", &d)); self.tree.open.insert(id); self.nodes.push(Node::new(id, 0, d, Icon::Clock)) }
            self.nodes.push(Node::new(self.rows.len() as i64, 1, "The history begins", Icon::Info).detail(t));
        }
    }

    fn detail(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(r) = self.tree.one().and_then(|i| self.rows.get((i - 1).max(-1) as usize)).cloned() else { controls::pane_title(ui, "What changed", |_| {}); return states::empty(ui, Icon::Compare, "Nothing selected", "Pick a change to see it line by line, or a named version to see all that changed since.") };
        let mark = r["what"] == "mark";
        controls::pane_title(ui, &if mark { format!("Since: {}", s(&r, "mark")) } else { s(&r, "title") }, |_| {});
        let (device, event, at) = (r["device"].as_i64().unwrap_or(0), r["event"].as_i64().unwrap_or(0), r["at"].as_i64().unwrap_or(0));
        if !mark {
            controls::toolbar(ui, |ui| {
                if controls::button(ui, Icon::AreaProgramming, "Open in Programming").clicked() { cx.publish(Msg::OpenScript { event: EventRef { device, event, variable: None, title: s(&r, "title") }, step: None }) }
                if controls::button_with(ui, Icon::Restore, "Restore This Version...", controls::Tone::Normal, !self.jobs.any(), "It is running").clicked() { self.back(device, event, &s(&r, "version"), &s(&r, "title")) }
                if let Some(b) = self.before(&r) { if controls::button_with(ui, Icon::Undo, "Restore the One Before...", controls::Tone::Normal, !self.jobs.any(), "It is running").clicked() { self.back(device, event, &b, &s(&r, "title")) } }
                controls::switch(ui, &mut self.since, "All since then");
            });
        }
        if mark || self.since {
            let Some(v) = cx.ops.read::<Value>("find", "compare", json!({ "from": at })).show(ui, cx.ops, "Comparing...") else { return };
            let all = list(&v, "changes");
            if all.is_empty() { return states::empty(ui, Icon::Ok, "Nothing changed", "Every script is as it was then.") }
            kit::scroll(ui, "all changes", |ui| controls::padded(ui, |ui| for c in all {
                controls::heading(ui, &format!("{} ({})", s(c, "title"), s(c, "change")));
                lines(ui, &list(c, "lines"));
                if controls::button_with(ui, Icon::Restore, "Restore as It Was Then...", controls::Tone::Quiet, !self.jobs.any(), "It is running").clicked() { self.back(c["device"].as_i64().unwrap_or(0), c["event"].as_i64().unwrap_or(0), &s(c, "before"), &s(c, "title")) }
            }));
            return;
        }
        let Some(v) = cx.ops.read::<Value>("find", "compare", json!({ "before": self.before(&r).unwrap_or_default(), "after": r["version"] })).show(ui, cx.ops, "Comparing...") else { return };
        kit::scroll(ui, "one change", |ui| controls::padded(ui, |ui| lines(ui, &list(&v, "lines"))));
    }
    /// The version before this one. The list itself holds it, also where the row is not shown.
    fn before(&self, r: &Value) -> Option<String> {
        let all = list(self.made.as_ref()?, "history");
        let i = all.iter().position(|x| *x == r)?;
        all[i + 1..].iter().find(|x| x["device"] == r["device"] && x["event"] == r["event"] && x["what"] != "mark").map(|x| s(x, "version"))
    }
    fn back(&mut self, device: i64, event: i64, version: &str, title: &str) {
        let what = if version.is_empty() { "In that version the script is empty, so all its lines are removed." } else { "The lines that are there now are replaced." };
        self.ask = Some(Ask::danger("Restore This Version", format!("Restore this version of \"{title}\"? {what} The version of now stays in the history, and Undo takes it back."), "Restore", Todo::Restore(json!({ "scripts": [{ "device": device, "event": event, "version": version }] }), title.into())));
    }
}

fn lines(ui: &mut Ui, all: &[&Value]) {
    let c = colors();
    for l in all {
        let (sign, ink) = match l["mark"].as_str() { Some("+") => ("+", c.ok), Some("-") => ("-", c.danger), _ => (" ", c.text) };
        ui.add(egui::Label::new(RichText::new(format!("{sign} {}", s(l, "text"))).font(theme::mono()).color(ink)).selectable(true).wrap());
    }
}
