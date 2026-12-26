//! What stands for a missing device, earlier versions, and a script as XML.
use crate::data::ago;
use area::{Cx, Value, json};
use egui::{RichText, Ui};
use kit::{Icon, Item, colors, controls, dialog, pickers, theme};
use std::collections::HashMap;

// ------------------------------------------------------------------------------ find and replace

/// Composer's Find and Replace: the lines about one device or variable act on another one of its type.
#[derive(Default)]
pub struct Replace { /** What the selected line is about; it is found first. */ pub near: Option<i64>, pub from: Option<i64>, pub to: Option<i64>, /** What the last button did. */ pub said: String }
/// What a button of the window asks for: go to this line, or replace (`only`: in this line).
pub enum Press { Go(i64), Do { find: Value, with: Value, only: Option<i64> }, Close }
fn thing(v: &Value) -> Item { Item::new(kit::tree::key(&("thing", v["device"].as_i64(), v["variable"].as_i64())), v["name"].as_str().unwrap_or(""), v["room"].as_str().unwrap_or(""), if v["gone"] == true { Icon::Warning } else if v["variable"].is_i64() { Icon::Variable } else { Icon::Device }) }
impl Replace {
    /// `line`: the selected line and what it says.
    pub fn show(&mut self, cx: &Cx, at: (i64, i64), line: Option<(i64, &str)>) -> Option<Press> {
        let mut out = None;
        let mut ask = json!({ "device": at.0, "event": at.1 });
        let list = cx.read("programming", "replace_list", ask.clone());
        let rows = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
        let used = list.value.as_ref().map_or(vec![], |v| rows(v, "used"));
        if let Some(l) = self.near.take_if(|_| !used.is_empty()) { self.from = used.iter().find(|u| u["steps"].as_array().is_some_and(|s| s.contains(&json!(l)))).map(|u| thing(u).id) }
        // The last line about it went over: there is nothing left to find.
        if !used.is_empty() && self.from.is_some_and(|f| !used.iter().any(|u| thing(u).id == f)) { (self.from, self.to) = (None, None) }
        let find = used.iter().find(|u| Some(thing(u).id) == self.from).cloned();
        let mut busy = list.busy;
        let fits = find.as_ref().map_or(vec![], |f| {
            ask["find"] = f["device"].clone();
            if f["variable"].is_i64() { ask["find_variable"] = f["variable"].clone() }
            let l = cx.read("programming", "replace_list", ask);
            busy |= l.busy;
            l.value.as_ref().map_or(vec![], |v| rows(v, "fits"))
        });
        let with = fits.iter().find(|u| Some(thing(u).id) == self.to).cloned();
        let steps: Vec<i64> = find.as_ref().map_or(vec![], |f| f["steps"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect());
        let here = line.filter(|l| steps.contains(&l.0));
        let next = steps.iter().position(|s| Some(*s) == line.map(|l| l.0)).map_or(steps.first(), |i| steps.get((i + 1) % steps.len())).copied();
        let mut from = self.from;
        let open = dialog::show(cx.ctx, "Find and Replace", 520.0, |ui| {
            controls::row(ui, "Find what", |ui| { pickers::pick(ui, "Find what", &mut from, &used.iter().map(thing).collect::<Vec<_>>(), "A device or variable of this script", 320.0); });
            let gone = find.as_ref().is_some_and(|f| f["gone"] == true);
            if gone { controls::hint(ui, "The project no longer has it. These can do what the lines about it say, those that can do most of them first."); }
            let hint = if find.is_none() { "Pick what to find first" } else if gone { if fits.is_empty() && !busy { "Nothing in the project can do that" } else { "What takes its place" } } else if fits.is_empty() && !busy { "Nothing else of the same type" } else { "Another one of the same type" };
            controls::row(ui, "Replace with", |ui| { pickers::pick(ui, "Replace with", &mut self.to, &fits.iter().map(thing).collect::<Vec<_>>(), hint, 320.0); });
            ui.add_space(6.0);
            let n = steps.len();
            let text = match (here, n) { (Some((id, t)), _) => format!("{} of {n}: {t}", steps.iter().position(|s| *s == id).unwrap_or(0) + 1), (_, 0) => String::new(), (_, 1) => "1 line is about it.".into(), _ => format!("{n} lines are about it.") };
            ui.add(egui::Label::new(&text).wrap());
            if !self.said.is_empty() { controls::hint(ui, &self.said); }
        }, |ui| {
            let both = find.clone().zip(with.clone());
            let why = if find.is_none() { "Pick what to find first" } else if both.is_none() { "Pick what to put in its place" } else { "" };
            if controls::button_with(ui, Icon::Compare, "Replace All", controls::Tone::Primary, both.is_some(), why).clicked() && let Some((f, w)) = both.clone() { out = Some(Press::Do { find: f, with: w, only: None }) }
            if controls::button_with(ui, Icon::None, "Replace", controls::Tone::Normal, both.is_some() && here.is_some(), if why.is_empty() { "Press Find Next first" } else { why }).clicked() && let (Some((f, w)), Some(h)) = (both, here) { out = Some(Press::Do { find: f, with: w, only: Some(h.0) }) }
            if controls::button_with(ui, Icon::Next, "Find Next", controls::Tone::Normal, next.is_some(), "Pick what to find first").clicked() && let Some(n) = next { out = Some(Press::Go(n)) }
            if controls::button(ui, Icon::None, "Close").clicked() { out = Some(Press::Close) }
        });
        if from != self.from { (self.from, self.to) = (from, None); self.said.clear() }
        if !open { return Some(Press::Close) }
        out
    }
}

// ------------------------------------------------------------------------------ paste

/// Pasted lines use things this project does not have.
pub struct Missing { pub xml: String, pub parent: i64, pub before: i64, pub rows: Vec<Lost>, pub text: String }
pub struct Lost { key: String, kind: String, name: String, choices: Vec<(String, String)>, items: Vec<Item>, to: Option<i64>, leave: bool }
impl Missing {
    pub fn new(xml: String, at: (i64, i64), v: &Value) -> Missing {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let rows = v["missing"].as_array().into_iter().flatten().map(|m| {
            let choices: Vec<(String, String)> = m["choices"].as_array().into_iter().flatten().map(|c| (s(&c["value"]), s(&c["label"]))).collect();
            let icon = match m["kind"].as_str() { Some("variable") => Icon::Variable, Some("entry") => Icon::List, _ => Icon::Device };
            let items = choices.iter().enumerate().map(|(i, c)| { let (room, name) = c.1.rsplit_once("->").unwrap_or(("", &c.1)); Item::new(i as i64, name, format!("{room} {}", c.0), icon) }).collect();
            Lost { key: s(&m["key"]), kind: s(&m["kind"]), name: s(&m["name"]), choices, items, to: None, leave: false }
        }).collect();
        Missing { xml, parent: at.0, before: at.1, rows, text: s(&v["text"]) }
    }
    pub fn map(&self) -> Value {
        Value::Object(self.rows.iter().filter_map(|r| Some((r.key.clone(), if r.leave { json!("-") } else { json!(r.choices.get(r.to? as usize)?.0) }))).collect())
    }
    /// `Some(true)`: paste now. `Some(false)`: never mind.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let mut out = None;
        let left = self.rows.iter().filter(|r| r.to.is_none() && !r.leave).count();
        let open = dialog::show(ctx, "Paste into this project", 620.0, |ui| {
            controls::hint(ui, "These lines use things that are not in this project. Say what stands for each, or leave those lines out.");
            ui.add_space(8.0);
            for r in &mut self.rows {
                ui.horizontal(|ui| {
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(egui::vec2(w * 0.36, theme::sizes().control), egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new(&r.name).color(colors().strong)).truncate()));
                    let hint = if r.leave { "Left out" } else { match r.kind.as_str() { "variable" => "Pick a variable", "entry" => "Pick one", _ => "Pick a device" } };
                    if pickers::pick(ui, &r.key, &mut r.to, &r.items, hint, w * 0.40) { r.leave = false }
                    let mut leave = r.leave;
                    if controls::switch_named(ui, &mut leave, "Leave out", &format!("Leave out {}", r.name)).clicked() { r.leave = leave; if leave { r.to = None } }
                });
            }
            ui.add_space(8.0);
            egui::CollapsingHeader::new("The lines").show(ui, |ui| controls::code(ui, &self.text));
        }, |ui| {
            if controls::button_with(ui, Icon::Paste, "Paste", controls::Tone::Primary, left == 0, "Pick something for each line first").clicked() { out = Some(true) }
            if controls::button(ui, Icon::None, "Cancel").clicked() { out = Some(false) }
        });
        if !open { Some(false) } else { out }
    }
}

// ------------------------------------------------------------------------------ versions

/// Every version of this script that is kept on this computer: what was changed here, and what another program changed. The
/// same list as Find > Script Changes, for the open event.
#[derive(Default)]
pub struct Versions { at: usize }
/// One row: the version, when, and what happened then. `here`: what this program itself wrote down about its own changes.
struct Row { version: String, when: String, what: String }
/// Beside each other: the version the history of all scripts has, and what was done here at that moment.
fn version_rows(all: &Value, here: &Value) -> Vec<Row> {
    let at = |v: &Value| v["at"].as_u64().unwrap_or(0);
    let mine: Vec<&Value> = here["versions"].as_array().into_iter().flatten().collect();
    all["history"].as_array().into_iter().flatten().filter(|r| r["what"] != "mark").map(|r| {
        let n = r["steps"].as_u64().unwrap_or(0) as usize;
        // It is written down a moment after the change itself.
        let done = mine.iter().filter(|m| at(m) <= at(r) + 1_000 && at(r) < at(m) + 60_000).max_by_key(|m| at(m)).and_then(|m| m["what"].as_str());
        let what = match (r["what"].as_str(), done) { (Some("first seen"), _) => "As it was when the history began".to_string(), (_, Some(w)) => w.to_string(), (Some("emptied"), _) => "Emptied".into(), _ => format!("Changed: {}", crate::data::lines(n)) };
        Row { version: r["version"].as_str().unwrap_or("").into(), when: ago(at(r)), what }
    }).collect()
}
impl Versions {
    /// `Some(Some(version))`: put this one back. `Some(None)`: closed.
    pub fn show(&mut self, cx: &mut Cx, device: i64, event: i64) -> Option<Option<String>> {
        let mut out = None;
        let l = cx.read("find", "history", json!({ "device": device, "event": event, "limit": 200 }));
        let here = cx.read("programming", "history", json!({ "device": device, "event": event }));
        let list = l.value.as_ref().map_or(vec![], |v| version_rows(v, here.value.as_deref().unwrap_or(&Value::Null)));
        self.at = self.at.min(list.len().saturating_sub(1));
        let (now, picked) = (list.first().map(|r| r.version.clone()), list.get(self.at).map(|r| r.version.clone()));
        let same = picked == now;
        let mut all = false;
        let open = dialog::show(cx.ctx, "Script Changes", 820.0, |ui| {
            if list.is_empty() {
                if let Some(e) = &l.error { controls::hint(ui, &e.message); } else if l.busy || l.value.is_none() { kit::states::busy(ui); } else { controls::hint(ui, "Nothing was changed since this program looks at this project. From the first change on, every version is kept on this computer, also what another program changes."); }
                return
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(290.0);
                    egui::ScrollArea::vertical().id_salt("versions").max_height(420.0).show(ui, |ui| for (i, v) in list.iter().enumerate() {
                        let (what, when) = (v.what.as_str(), format!("{}{}", v.when, if i == 0 { ", as it is now" } else { "" }));
                        let on = i == self.at;
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(280.0, 42.0), egui::Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, format!("{what}, {when}")));
                        let (p, c) = (ui.painter_at(r), colors());
                        if on { p.rect_filled(r, 4.0, c.select); } else if resp.hovered() { p.rect_filled(r, 4.0, c.row_hover); }
                        let line = |t: &str, font, ink| p.layout_job(egui::text::LayoutJob { wrap: egui::text::TextWrapping::truncate_at_width(264.0), ..egui::text::LayoutJob::simple_singleline(t.to_string(), font, ink) });
                        let (a, b) = (line(what, theme::body(), if on { c.select_text } else { c.text }), line(&when, theme::small(), if on { c.select_text } else { c.muted }));
                        let cut = a.elided;
                        p.galley(r.min + egui::vec2(8.0, 4.0), a, c.text);
                        p.galley(r.min + egui::vec2(8.0, 23.0), b, c.text);
                        if resp.clicked() { self.at = i }
                        if cut { resp.on_hover_text(what); }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    if same { controls::hint(ui, "This is the script as it is now."); } else { controls::hint(ui, "Red: only in this version. Green: only in the script as it is now."); }
                    let diff = cx.read("find", "compare", json!({ "before": picked.clone().unwrap_or_default(), "after": now.clone().unwrap_or_default() }));
                    if diff.value.is_none() { if let Some(e) = &diff.error { controls::hint(ui, &e.message); } else { kit::states::busy(ui); } }
                    let c = colors();
                    for l in diff.value.iter().flat_map(|v| v["lines"].as_array().cloned().unwrap_or_default()) {
                        let (mark, ink) = match l["mark"].as_str() { Some("-") => ("-", c.danger), Some("+") => ("+", c.ok), _ => (" ", c.text) };
                        ui.label(RichText::new(format!("{mark} {}", l["text"].as_str().unwrap_or(""))).font(theme::mono()).color(ink));
                    }
                });
            });
            ui.add_space(6.0);
            if controls::link(ui, "See the changes of all scripts").clicked() { all = true }
        }, |ui| {
            let look = crate::shared::look_only(cx.ops);
            if controls::button_with(ui, Icon::Restore, "Restore This Version", controls::Tone::Primary, !same && !look, if look { crate::shared::LOOK } else { "This is the script as it is now" }).clicked() { out = Some(picked.clone()) }
            if controls::button(ui, Icon::None, "Close").clicked() { out = Some(None) }
        });
        if all { cx.publish(area::Msg::Show("find")); cx.publish(area::Msg::Run("find.history".into())) }
        if !open || all { Some(None) } else { out }
    }
}

// ------------------------------------------------------------------------------ XML

/// The script as XML, to change by hand and put back.
pub struct Xml { pub text: String, pub was: String }
impl Xml {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let mut out = None;
        let changed = self.text != self.was;
        let mut copy = false;
        let open = dialog::show(ctx, "Script as XML", 860.0, |ui: &mut Ui| {
            controls::hint(ui, "Change it here, or take it to another editor. Saving replaces the whole script; Undo brings the old one back.");
            ui.add_space(6.0);
            controls::named(ui.add(egui::TextEdit::multiline(&mut self.text).font(theme::mono()).desired_width(f32::INFINITY).desired_rows(22).code_editor()), "XML");
        }, |ui| {
            if controls::button_with(ui, Icon::Save, "Replace the script", controls::Tone::Primary, changed, "Nothing was changed").clicked() { out = Some(true) }
            if controls::button(ui, Icon::Copy, "Copy").clicked() { copy = true }
            if controls::button(ui, Icon::None, "Close").clicked() { out = Some(false) }
        });
        if copy { ctx.copy_text(self.text.clone()) }
        if !open { Some(false) } else { out }
    }
}

/// Composer's View Code Item Description: the whole sentence of a line, to read and to copy. False: closed.
pub fn describe(ctx: &egui::Context, text: &str) -> bool {
    let (mut close, mut copy) = (false, false);
    let open = dialog::show(ctx, "Code Item Description", 560.0, |ui| { controls::value(ui, text); }, |ui| {
        if controls::primary(ui, Icon::None, "Close").clicked() { close = true }
        if controls::button(ui, Icon::Copy, "Copy").clicked() { copy = true }
    });
    if copy { ctx.copy_text(text.to_string()); kit::toast::ok(ctx, "Copied") }
    open && !close
}

/// What people get wrong most often. False: closed.
pub fn rules(ctx: &egui::Context) -> bool {
    let mut close = false;
    let open = dialog::show(ctx, "How a Script Runs", 600.0, |ui| {
        for (icon, text) in [
            (Icon::Conditional, "An If decides only about the lines inside it. The lines after it always run."),
            (Icon::Conditional, "Two Ifs one below the other are both looked at. To do only one of them, put the second into the Else of the first."),
            (Icon::Else, "An Else belongs to the If right above it."),
            (Icon::Loop, "A While repeats for as long as its conditional is true. Give it a Delay, and something that ends it."),
            (Icon::Break, "Break leaves the loop it is in. The lines after the loop still run."),
            (Icon::Halt, "Stop ends this script. Other scripts go on."),
            (Icon::Delay, "A Delay cannot be called off. To be able to stop waiting, start a timer and use its event."),
            (Icon::Macro, "A macro runs right away, as if its lines stood here."),
        ] {
            ui.horizontal_top(|ui| { icon.show(ui); ui.add(egui::Label::new(text).wrap()); });
            ui.add_space(5.0);
        }
    }, |ui| if controls::primary(ui, Icon::None, "Close").clicked() { close = true });
    open && !close
}

/// Pick lists of variables, made once.
pub type Vars = Vec<(Item, i64, i64)>;
pub fn var_items(p: &crate::data::Project) -> Vars {
    let mut names: HashMap<i64, String> = [(crate::data::VARIABLES, "Variables".to_string())].into();
    fn walk(l: &[crate::data::Item], out: &mut HashMap<i64, String>) { for i in l { out.insert(i.id, i.name.clone()); if let Some(a) = i.also { out.insert(a, i.name.clone()); } walk(&i.children, out) } }
    walk(&p.nodes, &mut names);
    p.variables.iter().filter(|v| !v.hidden).enumerate().map(|(i, v)| (Item::new(i as i64, v.name.clone(), names.get(&v.device).cloned().unwrap_or_default(), Icon::Variable), v.device, v.id)).collect()
}

#[cfg(test)]
mod tests {
    use area::json;
    /// The list of all changes and what was done here were two lists that did not agree.
    #[test]
    fn a_version_says_what_was_done_here_or_that_another_program_did_it() {
        let r = super::version_rows(&json!({ "history": [{ "at": 9_000_000, "version": "d", "what": "changed", "steps": 3 }, { "at": 5_000_400, "version": "c", "what": "changed", "steps": 2 }, { "at": 4_000_000, "what": "mark", "mark": "x" }, { "at": 1_000_000, "version": "a", "what": "first seen", "steps": 1 }] }),
            &json!({ "versions": [{ "at": 5_000_000, "what": "delete 2 lines" }] }));
        assert_eq!(r.iter().map(|r| (r.version.as_str(), r.what.as_str())).collect::<Vec<_>>(), [("d", "Changed: 3 lines"), ("c", "delete 2 lines"), ("a", "As it was when the history began")]);
    }
}
