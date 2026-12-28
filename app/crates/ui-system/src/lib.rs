//! System Design: the project tree at the left, everything about the selected item in the middle,
//! and what can be added at the right.
//!
//! This page is also the example for the other owners:
//! * `data.rs`: the shapes of the answers, and the project tree turned into rows.
//! * `lib.rs`: the area: what it reads, what it changes, its commands and messages.
//! * `detail.rs`, `pages.rs`: the selected item. Drawing only returns what the user wants.
//! * `add.rs`: what can be added. `dialogs.rs`: the questions. `exchange.rs`: one of them, a device
//!   that takes the place of another.
//! * `tests/system.rs`: works the page on a recorded session.
mod about;
mod add;
mod data;
mod detail;
mod dialogs;
mod engraving;
mod exchange;
mod fresh;
mod lists;
mod pages;
mod place;
mod tall;
mod pictures;

use add::{Add, New};
use area::{kind_name, Area, Call, Command, Cx, EventRef, Jobs, Module, Msg, Step, Value, json, op_set};
use data::{Fact, Item, TreeReply};
use detail::{Edit, Want};
use dialogs::{Answer, Dialog};
use exchange::{Done, Replace};
use fresh::{Fresh, Part, Wish};
use egui::{Key, Modifiers, Ui};
use ui_connections::known;
use kit::{Ask, Icon, Node, Place, Size, Tree, controls, menu, pane, split};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

pub fn module() -> Module {
    Module::new().area(System::default()).ops(op_set!(c4_area_system)).ops(op_set!(c4_area_tools)).ops(ui_docs::ops())
        .ops(op_set!(c4_area_find)).ops(op_set!(c4_area_programming)).ops(op_set!(c4_area_connections)).ops(op_set!(c4_area_agents)).ops(op_set!(c4_area_drivers))
}

/// Where an item is: its parent, and what comes after it.
type Spot = (i64, Option<i64>);
/// A running change: its name in the undo list, how to do it again, and what follows it.
struct Todo { title: String, again: Call, after: After }
enum After { Say(String), Edit { id: i64, key: String, label: String }, /** What was added, and whether it still has to be named. */ Add(String, bool), Copy, Remove(String), Many(String), /** Several settings to several items: one step. */ Applied, Lua, Replace(String), /** A part of what a new device still needed. */ Fresh(Part), /** OvrC asks before it does this. */ Ovrc, /** The person said yes to an OvrC question right where it was started. */ Sent }
/// What a one-line question on screen is about.
enum Question { RemovePreset(i64, i64, String), RemoveButton(i64, Option<i64>, String), Zone(Edit), Add(&'static str, i64), /** Say yes to an OvrC question: the token that opened it. */ Ovrc(String) }
/// The commands about what is selected. Another page can ask for one along with the item it opens, before the tree has it.
const ABOUT: &[&str] = &["system.rename", "system.copy", "system.move_to", "system.copy_to", "system.apply", "system.replace", "system.remove", "system.identify", "system.driver", "system.edit_driver", "system.export_driver", "system.info"];

#[derive(Default)]
pub struct System {
    tree: Tree,
    /// There is no room for three panes, and the Items stand over the properties then.
    tight: bool, over: bool,
    /// The rows and what is known about each, made once per answer.
    rows: (Option<Arc<TreeReply>>, Vec<Node>),
    facts: HashMap<i64, Fact>,
    /// Device types and categories to show; empty is everything. The rows that are left.
    only: (BTreeSet<String>, BTreeSet<String>),
    fewer: Vec<Node>,
    detail: detail::Detail,
    add: Add,
    jobs: Jobs<Todo>,
    ask: Option<Ask<Question>>,
    dialog: Option<Dialog>,
    /// Items to paste.
    clip: Vec<i64>,
    /// The Replace window as it was when it was closed without an answer.
    kept: Option<Box<Replace>>,
    /// A device that was just added, until its page is read.
    fresh: Option<i64>,
    /// Opened from elsewhere or just made: a search that hides it ends as soon as the tree has it.
    seek: Option<i64>,
    /// A command that waits for the item it is about.
    later: Option<String>,
    /// What was just made and is to be named in its row, as soon as the tree has it.
    name: Option<(i64, String)>,
    /// The name of a new device is being written: afterwards the cursor goes back to the driver search.
    back: bool,
    /// A device that was just added, until it is known what it needs besides a name.
    check: Option<(i64, String)>,
    /// The cursor goes into the search field. The field, and whether what is selected was found with it.
    find: bool,
    field: Option<egui::Id>,
    hit: bool,
    /// Rows whose name another one has too.
    twins: Vec<usize>,
    said_where: bool,
    /// The last replacement: its title in Undo, the device it was about and the one that is there now.
    swapped: Option<(String, i64, i64)>,
    /// What a message about many things leaves out: behind its link.
    more: (String, Vec<String>),
    pictures: pictures::Pictures,
    /// What was done last, said in the Items pane.
    notice: Option<Notice>,
    /// The number the tree has when it has the keys, and what had them when something else was selected in the tree by itself.
    keys: Option<egui::Id>,
    left_keys: Option<egui::Id>,
    /// Where the device stands that is being added, when it was found on the network.
    give: Option<known::Loose>,
    /// A device was given an address: whether it answers there.
    expect: Option<known::Expect>,
    /// The items that were open before this one, and those one went back from. What was open when it was last drawn, and when.
    trail: Vec<Been>,
    ahead: Vec<Been>,
    here: Option<Been>,
    drawn: u64,
}
/// A message where nothing has to be clicked: under the buttons of the Items pane. `step`: the change it offers to undo.
struct Notice { text: String, step: Option<String>, until: f64 }
/// An item that was open, and which part of its page.
#[derive(Clone, Copy)]
struct Been { id: i64, tab: detail::Tab, view: detail::View, more: detail::More }
/// How long it stands there.
const NOTICE: f64 = 12.0;
/// How old what the drivers use may be, for the mark in the tree.
const CALM: std::time::Duration = std::time::Duration::from_secs(60);

impl System {
    fn selected(&self) -> Option<&Node> { let id = self.tree.one()?; self.rows.1.iter().find(|n| n.id == id) }
    fn node(&self, id: i64) -> Option<&Node> { self.rows.1.iter().find(|n| n.id == id) }
    fn label(&self, id: i64) -> String { self.node(id).map(|n| n.label.clone()).unwrap_or_default() }
    fn said(&self, ids: &[i64]) -> String { if ids.len() == 1 { self.label(ids[0]) } else { format!("{} items", ids.len()) } }
    /// The selected rows without those inside another one.
    fn chosen(&self) -> Vec<i64> { data::outermost(&self.rows.1, &self.tree.selected) }
    fn start(&mut self, cx: &Cx, op: &str, args: Value, title: impl Into<String>, after: After) {
        self.start_in("system", cx, op, args, title, after)
    }
    fn start_in(&mut self, area: &str, cx: &Cx, op: &str, args: Value, title: impl Into<String>, after: After) {
        let job = cx.run(area, op, args.clone());
        self.jobs.start(Todo { title: title.into(), again: Call::new(area, op, args), after }, job)
    }
    /// Something else asked for this item, and the tree does not have it yet.
    fn coming(&self) -> bool { self.seek.is_some_and(|id| self.node(id).is_none()) }
    fn go(&mut self, id: i64, cx: &mut Cx) { self.left_keys = cx.ctx.memory(|m| m.focused()); self.tree.select(id); self.hit = false; self.seek = Some(id); cx.shared.items = vec![id]; self.detail.reset() }
    /// Whatever opened another item (the tree, a link on the page, an AI): the way back to the one before is kept.
    fn trace(&mut self, cx: &Cx) {
        let (now, last) = (cx.ctx.cumulative_frame_nr(), self.drawn);
        self.drawn = now;
        let Some(id) = self.tree.one() else { return };
        let new = Been { id, tab: self.detail.tab, view: self.detail.view, more: self.detail.more };
        let Some(old) = self.here.replace(new).filter(|h| h.id != id) else { return };
        self.ahead.clear();
        // Opened from another page: from here the way back leads there.
        if now > last + 1 { return self.trail.clear() }
        self.trail.push(old);
        if self.trail.len() > 50 { self.trail.remove(0); }
    }
    /// The item that is one step back or ahead. What is not in the project any more is left out.
    fn way(&self, back: bool) -> Option<usize> { let l = if back { &self.trail } else { &self.ahead }; l.iter().rposition(|b| self.tree.one() != Some(b.id) && self.node(b.id).is_some()) }
    fn step(&mut self, back: bool, cx: &mut Cx) {
        let Some(at) = self.way(back) else { return };
        let (from, to) = if back { (&mut self.trail, &mut self.ahead) } else { (&mut self.ahead, &mut self.trail) };
        let been = from[at];
        from.truncate(at);
        to.extend(self.here);
        self.go(been.id, cx);
        (self.detail.tab, self.detail.view, self.detail.more) = (been.tab, been.view, been.more);
        self.here = Some(been);
        cx.ctx.request_repaint();
    }
    /// F2 and Delete are about the tree, unless something was selected in another list since: a template in Items, a device
    /// in a menu of a room. There they would hit what is still selected in the tree.
    fn has_keys(&self, cx: &Cx) -> bool { cx.ctx.memory(|m| m.focused()).is_none_or(|f| Some(f) == self.keys || Some(f) == self.left_keys) }
    /// Something worked. While the Items pane is open it is said there: a message over its list would take the next click.
    fn say(&mut self, cx: &Cx, text: impl Into<String>, step: Option<String>) {
        if !self.items(cx) { return cx.ok(text) }
        self.notice = Some(Notice { text: text.into(), step, until: cx.ctx.input(|i| i.time) + NOTICE });
        cx.ctx.request_repaint();
    }
    /// The last message, for as long as it is true and new.
    fn notice(&mut self, cx: &Cx) -> Option<(String, bool)> {
        let left = self.notice.as_ref()?.until - cx.ctx.input(|i| i.time);
        // Taken back, or something was done since: the message is about nothing that stands there now.
        let gone = self.notice.as_ref().and_then(|n| n.step.as_ref()).is_some_and(|s| cx.undo.next_undo() != Some(s.as_str()));
        if left <= 0.0 || gone { self.notice = None; return None }
        cx.ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        self.notice.as_ref().map(|n| (n.text.clone(), n.step.is_some()))
    }
    fn filtering(&self) -> bool { !self.only.0.is_empty() || !self.only.1.is_empty() }
    fn narrow(&mut self) {
        let (t, c) = &self.only;
        self.fewer = if self.filtering() { data::only(&self.rows.1, |id| self.facts.get(&id).is_some_and(|f| f.kind == "device" && (t.is_empty() || t.contains(&f.proxy)) && (c.is_empty() || c.contains(&f.category)))) } else { vec![] };
    }

    fn seek(&mut self) {
        let Some(id) = self.seek.filter(|id| self.node(*id).is_some()) else { return };
        self.seek = None;
        let has = |rows: &[Node]| rows.iter().any(|n| n.id == id);
        if self.filtering() && !has(&self.fewer) { self.only = Default::default(); self.narrow() }
        // What was just made or opened from elsewhere is brought into view: the tree had no row to scroll to before.
        if self.tree.filter.trim().is_empty() || self.tree.visible(&self.rows.1).into_iter().any(|i| self.rows.1[i].id == id) { return self.reveal(id) }
        self.tree.filter.clear();
        self.reveal(id);
    }
    /// The next one that has what is searched for, or the one before; after the last comes the first.
    fn next(&mut self, back: bool, cx: &mut Cx) {
        let rows = if self.filtering() { &self.fewer } else { &self.rows.1 };
        let here = self.tree.one().and_then(|id| rows.iter().position(|n| n.id == id));
        let hits = data::found(rows, &self.tree.filter);
        // From something that was not found the best one is meant, not the next one below it.
        let best = if here.is_some_and(|h| hits.contains(&h)) { None } else { data::best(rows, &hits, &self.tree.filter) };
        let to = if back { hits.iter().rev().find(|i| here.is_some_and(|h| **i < h)).or(hits.last()) } else { hits.iter().find(|i| here.is_none_or(|h| **i > h)).or(hits.first()) };
        if let Some(id) = best.or(to.copied()).map(|i| rows[i].id) { self.go(id, cx); self.hit = true }
    }
    /// Opens the tree down to a selected row and scrolls to it. What else is selected stays.
    fn reveal(&mut self, id: i64) { let all = self.tree.selected.clone(); self.tree.select(id); self.tree.selected = all }
    /// Whether the Items are shown.
    fn items(&self, cx: &Cx) -> bool { if self.tight { self.over } else { !cx.settings.flag("system.add_closed") } }
    fn show_items(&mut self, on: bool, cx: &mut Cx) { self.over = on; if !self.tight { cx.settings.set("system.add_closed", !on) } }
    fn left(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::pane_title(ui, "System Design", |ui| {
            let open = self.items(cx);
            if controls::icon_toggle(ui, Icon::Sidebar, "Show or hide Items", open).clicked() { self.show_items(!open, cx) }
            // From the right: Refresh stands at the left of the two.
            if controls::icon_button(ui, Icon::Touchscreen, "Refresh Navigators (Shift+F5)").clicked() { cx.publish(Msg::Run("shell.refresh_navigators".into())) }
            if controls::icon_button(ui, Icon::Refresh, "Refresh (F5)").clicked() { self.run("system.refresh", cx) }
        });
        let reply = cx.ops.read::<TreeReply>("system", "tree", json!({}));
        let late = reply.busy;
        let Some(reply) = reply.show(ui, cx.ops, "Reading the project...") else { return };
        if !self.rows.0.as_ref().is_some_and(|r| Arc::ptr_eq(r, &reply)) {
            // The first time: open down to the rooms.
            if self.rows.0.is_none() { self.tree.open = reply.open_to_rooms().into_iter().collect(); if self.tree.selected.is_empty() && let Some(p) = &reply.project { self.tree.select(p.id); cx.shared.items = vec![p.id] } }
            if let Some(p) = &reply.project { cx.shared.project = p.name.clone() }
            let old = std::mem::replace(&mut self.rows, (Some(reply.clone()), reply.rows())).1;
            self.facts = reply.facts();
            self.twins = data::twins(&self.rows.1);
            self.said_where = false;
            self.pictures.ask();
            self.narrow();
            // What was removed, here or by someone else, is not selected any more.
            let was = self.tree.selected.clone();
            let rows = &self.rows.1;
            self.tree.selected.retain(|id| rows.iter().any(|n| n.id == *id));
            if self.tree.selected.len() != was.len() {
                // An add that was undone: the room it was in takes the next one.
                if self.tree.selected.is_empty() && let Some(id) = was.first().and_then(|id| data::around(&old, rows, *id)) { self.tree.select(id); self.detail.reset() }
                cx.shared.items = self.tree.selected.iter().copied().collect();
            }
        }
        // A replacement that was taken back: the device it was about is shown again, not the one that stood in for it.
        if let Some((_, old, new)) = self.swapped.take_if(|s| cx.undo.next_redo() == Some(s.0.as_str())) && self.tree.one().is_none_or(|id| id == new) && self.rows.1.iter().any(|n| n.id == old) { self.go(old, cx) }
        // Another page may know a device by its driver's number. In the tree stands its first part.
        if let Some(id) = self.seek.filter(|id| self.node(*id).is_none()) && let Some(row) = self.facts.iter().filter(|f| f.1.device == id).map(|f| *f.0).min() { self.go(row, cx) }
        self.seek();
        if let Some(c) = self.later.take() {
            if !self.coming() { self.run(&c, cx) } else if late { self.later = Some(c) } else { self.seek = None; kit::toast::warn(cx.ctx, "This is not in the project any more") }
        }
        if let Some((id, name)) = self.name.take_if(|n| self.rows.1.iter().any(|r| r.id == n.0)) { self.tree.rename(id, &name) }
        let pictures = cx.settings.flag("system.pictures");
        if self.pictures.read(cx, pictures, &self.facts) { for n in self.rows.1.iter_mut().chain(&mut self.fewer) { n.tint = self.pictures.tint(&self.facts, n.id) } }
        self.leaking(cx);
        let searched = !self.tree.filter.trim().is_empty();
        // A text field keeps the keys without Ctrl to itself. These mean what was found with it.
        if self.field.is_some_and(|f| ui.memory(|m| m.has_focus(f))) && searched {
            for (keys, key, run) in [(Modifiers::SHIFT, Key::F3, "system.previous"), (Modifiers::NONE, Key::F3, "system.next"), (Modifiers::NONE, Key::Delete, "system.remove"), (Modifiers::NONE, Key::F2, "system.rename")] {
                if (self.hit || key == Key::F3) && ui.input_mut(|i| i.consume_key(keys, key)) { self.run(run, cx) }
            }
        }
        let (mut field, mut step) = (None, None);
        let found: Vec<i64> = { let rows = if self.filtering() { &self.fewer } else { &self.rows.1 }; data::found(rows, &self.tree.filter).into_iter().map(|i| rows[i].id).collect() };
        controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            self.funnel(ui, &reply);
            if searched && !found.is_empty() {
                if controls::icon_button(ui, Icon::Down, "Find Next (F3)").clicked() { step = Some(false) }
                if controls::icon_button(ui, Icon::Up, "Find Previous (Shift+F3)").clicked() { step = Some(true) }
                let at = self.tree.one().and_then(|id| found.iter().position(|f| *f == id));
                controls::hint(ui, &at.map_or(format!("{}", found.len()), |at| format!("{} of {}", at + 1, found.len())));
            }
            let before = self.tree.filter.clone();
            // Its own id: the arrows beside it come and go while somebody types, and the cursor must stay.
            field = Some(ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::unique("system.find")), |ui| controls::search(ui, &mut self.tree.filter, "Find a room or device", 0.0)).inner);
            if before != self.tree.filter { self.hit = false }
        }); });
        if let Some(back) = step { self.next(back, cx) }
        self.field = field.as_ref().map(|f| f.id);
        if let Some(f) = &field && std::mem::take(&mut self.find) { f.request_focus() }
        // Enter goes from one to the next, and the cursor stays where it is.
        if let Some(field) = field.filter(|f| f.lost_focus()) && let Some(back) = ui.input(|i| i.key_pressed(Key::Enter).then_some(i.modifiers.shift)) { self.next(back, cx); field.request_focus() }
        // Equal names say their room while something is searched for.
        let look = !self.tree.filter.trim().is_empty();
        if look != self.said_where {
            self.said_where = look;
            for i in &self.twins { let n = &mut self.rows.1[*i]; n.detail = if look { self.facts.get(&n.id).map(|f| f.room.clone()).unwrap_or_default() } else { String::new() } }
            self.narrow();
        }
        if look && found.is_empty() && self.tree.visible(if self.filtering() { &self.fewer } else { &self.rows.1 }).is_empty() {
            let text = self.tree.filter.trim().to_string();
            controls::padded(ui, |ui| {
                controls::hint(ui, &format!("Nothing in the project matches \"{text}\""));
                if controls::link(ui, &format!("Search the drivers for \"{text}\"")).clicked() { self.show_items(true, cx); self.add.look_for(&text) }
            });
        }
        // The search ends: what was found and selected is still in view.
        if searched && self.tree.filter.trim().is_empty() && let Some(id) = self.tree.selected.first().copied() { self.reveal(id) }
        if self.filtering() { controls::toolbar(ui, |ui| { controls::hint(ui, &format!("Only {}", self.only.0.iter().map(|p| kind_name(p)).chain(self.only.1.iter().cloned()).collect::<Vec<_>>().join(", "))); if controls::link(ui, "Clear All Filters").clicked() { self.only = Default::default(); self.narrow() } }); }

        let all = &self.rows.1;
        let rows = if self.only.0.is_empty() && self.only.1.is_empty() { all } else { &self.fewer };
        let add = &self.add;
        let area = ui.available_rect_before_wrap();
        let out = self.tree.view(rows).drag("item").empty("No device is of this kind").accept(|h, to| {
            if h.kind == "item" { return if kit::drag::copying(cx.ctx) { copy_land(all, h, to) } else { data::may_land(all, h, to) } }
            let new = add.held(h);
            if new.is_empty() { return Err("This does not go into the project tree".into()) }
            new.iter().try_for_each(|n| data::may_add(all, n.icon, to).map(|_| ()))
        }).show(ui);
        self.pictures.paint(ui, area, &self.tree, rows, &self.facts, out.focused);
        if let Some((id, text)) = out.renamed.clone() { let from = self.label(id); self.start(cx, "rename", json!({ "id": id, "name": text }), area::said("rename", &from, "", &text), After::Say(format!("{from} is now {text}"))) }
        if out.focused { self.keys = ui.memory(|m| m.focused()) }
        // The next device is one more search away. Who clicked somewhere else stays there.
        if self.back && self.check.is_none() && self.dialog.is_none() && self.name.is_none() && self.tree.renaming().is_none() {
            self.back = false;
            if !ui.input(|i| i.pointer.any_pressed()) { self.add.look() }
        }
        if let Some(id) = out.activated { self.control(id) }
        if out.changed { self.seek = None; self.hit = false; self.detail.reset(); cx.shared.items = self.tree.selected.iter().copied().collect(); }
        if out.focused && !egui::Popup::is_any_open(ui.ctx()) {
            let (copy, paste) = ui.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Copy)), i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
            if copy { self.run("system.copy", cx) }
            if paste { self.run("system.paste", cx) }
        }
        let mut run = None;
        out.menu(|ui, id| {
            let can = self.commands(cx);
            let mut line = |ui: &mut Ui, c: &'static str| if let Some(k) = can.iter().find(|k| k.id == c) {
                // Copy and paste arrive as events of the system, not as keys.
                let key = |key| egui::KeyboardShortcut::new(Modifiers::COMMAND, key);
                let keys = match c { "system.copy" => Some(key(Key::C)), "system.paste" => Some(key(Key::V)), _ => k.shortcut }.map(|s| menu::keys(ui.ctx(), &s)).unwrap_or_default();
                let off = k.off.clone().unwrap_or_default();
                let r = if c == "system.remove" && off.is_empty() { menu::danger(ui, k.icon, &k.title, &keys) } else { menu::item_with(ui, k.icon, &k.title, &keys, None, &off) };
                if r.clicked() { run = Some(c) }
            };
            let place = self.facts.get(&id).is_some_and(|f| f.kind != "device");
            if !place { line(ui, "system.control") }
            for c in ["system.rename", "system.rooms", "system.devices", "system.expand"] { line(ui, c) }
            if !place { for c in ["system.driver", "system.edit_driver", "system.export_driver"] { line(ui, c) } }
            for c in ["system.info", "system.remove"] { line(ui, c) }
            menu::separator(ui);
            for c in ["system.add_room", "system.add_floor", "system.add_device"] { line(ui, c) }
            menu::separator(ui);
            for c in ["system.copy", "system.paste", "system.move_to", "system.copy_to", "system.apply"] { line(ui, c) }
            if !place { for c in ["system.replace", "system.identify"] { line(ui, c) } }
            if self.node(id).is_some_and(|n| n.icon == Icon::Controller) { line(ui, "system.reboot") }
            menu::separator(ui);
            if menu::item(ui, Icon::AreaConnections, "Show in Connections", "").clicked() { cx.publish(Msg::OpenItem { area: "connections", id }) }
            if menu::item(ui, Icon::AreaProgramming, "Open in Programming", "").clicked() { cx.publish(Msg::OpenItem { area: "script", id }) }
            if menu::item(ui, Icon::AreaFind, "Where Used", "").clicked() && let Some(f) = self.facts.get(&id) { cx.publish(Msg::Other { to: "find", what: "uses", data: json!({ "device": f.device }) }); cx.publish(Msg::Show("find")) }
            menu::sub(ui, "Copy as text", |ui| {
                let Some(f) = self.facts.get(&id) else { return };
                for (title, text) in [("Name", self.label(id)), ("Name with its room", format!("{} ({})", self.label(id), f.room)), (id_name(&f.kind), id.to_string()), ("Device ID", f.device.to_string()), ("Device File", f.file.clone())] {
                    if f.kind != "device" && title != "Name" && title != id_name(&f.kind) { continue }
                    if menu::item(ui, Icon::Copy, title, "").on_hover_text(&text).clicked() { ui.ctx().copy_text(text) }
                }
            });
        });
        if let Some(c) = run { self.run(c, cx) }
        if let Some(d) = out.dropped {
            if d.held.kind == "item" { if d.copy { if let Ok(p) = self.copy_home(&d.held.ids, d.to) { self.start_copy(d.held.ids.clone(), p, None, cx) } } else if let Some(to) = data::landing(&self.rows.1, d.to) { self.start_move(d.held.ids.clone(), to, cx) } }
            else { let all = self.add.held(&d.held); for n in &all { if let Ok(p) = data::may_add(&self.rows.1, n.icon, d.to) { self.start_add(n, p, all.len() == 1, cx) } } }
        }
    }
    /// The window that works this device. A room or a controller has none.
    fn control(&mut self, id: i64) {
        let Some(f) = self.facts.get(&id).filter(|f| f.kind == "device") else { return };
        if self.node(id).is_none_or(|n| n.icon == Icon::Controller) { return }
        self.detail.control.open(id, f.device, &self.label(id))
    }
    /// Drivers that take far too much memory have a mark in the tree, and say so on their page. What Tools found out about
    /// the last weeks counts too, once somebody looked there: it takes the controller too long to ask for it here.
    fn leaking(&mut self, cx: &Cx) {
        if !cx.ops.is_connected() || !cx.ops.has("tools") { return }
        // Every change marks it to be read again, and it does not change with one: a minute old is good enough here.
        let now = match cx.ops.known::<Value>("tools", "memory", &json!({})) {
            Some((v, Some(age))) if age < CALM => v,
            _ => {
                let l = cx.ops.read::<Value>("tools", "memory", json!({}));
                if l.at.is_some_and(|t| t.elapsed() > std::time::Duration::from_secs(600)) && !l.busy { cx.ops.refresh("tools/memory") }
                let Some(now) = l.value else { return };
                now
            }
        };
        let weeks = cx.ops.known::<Value>("tools", "driver_memory", &json!({})).map(|k| k.0);
        let new: HashMap<i64, String> = now["devices"].as_array().into_iter().flatten().filter_map(|d| {
            let id = d["id"].as_i64()?;
            if d["level"] == "bad" { return Some((id, d["says"].as_str().unwrap_or("").to_string())) }
            // One that was started anew has given it back.
            let w = weeks.as_ref()?["drivers"].as_array()?.iter().find(|w| w["id"] == id && w["level"] == "bad")?;
            d["usage"].as_f64().filter(|u| *u > 2e6).map(|_| (id, w["says"].as_str().unwrap_or("").to_string()))
        }).collect();
        for n in self.rows.1.iter_mut().chain(&mut self.fewer) {
            let bad = self.facts.get(&n.id).is_some_and(|f| f.kind == "device" && new.contains_key(&f.device));
            if bad { n.mark = Some(LEAKS) } else if n.mark == Some(LEAKS) { n.mark = None }
        }
        self.detail.leaks = new;
    }
    /// The funnel: which kinds of device the tree shows.
    fn funnel(&mut self, ui: &mut Ui, reply: &TreeReply) {
        let r = controls::icon_toggle(ui, Icon::Filter, "Filter", self.filtering());
        let mut changed = false;
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_min_width(260.0);
            // A menu paints no frames, and a check box without one is not seen.
            *ui.visuals_mut() = ui.ctx().global_style().visuals.clone();
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for (title, all, on) in [("Category", &reply.categories, &mut self.only.1), ("Device Type", &reply.device_types, &mut self.only.0)] {
                    controls::heading(ui, title);
                    for v in all { let mut k = on.contains(v); if ui.checkbox(&mut k, kind_name(v)).changed() { changed = true; if k { on.insert(v.clone()); } else { on.remove(v); } } }
                }
            });
            if controls::button_with(ui, Icon::Close, "Clear All Filters", controls::Tone::Normal, !self.only.0.is_empty() || !self.only.1.is_empty(), "Everything is shown").clicked() { self.only = Default::default(); changed = true }
        });
        if changed { self.narrow(); self.tree.open.extend(self.fewer.iter().filter(|n| n.holds).map(|n| n.id)) }
    }

    fn start_move(&mut self, ids: Vec<i64>, to: Spot, cx: &mut Cx) {
        let ids: Vec<i64> = ids.into_iter().filter(|id| Some(*id) != to.1).collect();
        let from: Vec<Spot> = ids.iter().map(|id| data::position(&self.rows.1, *id)).collect();
        if ids.is_empty() || ids.len() == 1 && from[0] == to { return }
        let name = self.said(&ids);
        self.start(cx, "move", move_args(&ids, to), area::said("move", &name, "", &self.label(to.0)), After::Say(format!("Moved {name}")));
    }
    fn copy_home(&self, ids: &[i64], to: Place) -> Result<i64, String> { let mut p = 0; for id in ids { p = data::may_add(&self.rows.1, self.node(*id).map_or(Icon::Device, |n| n.icon), to)?; } Ok(p) }
    fn start_copy(&mut self, ids: Vec<i64>, to: i64, name: Option<String>, cx: &mut Cx) {
        let mut a = json!({ "ids": ids, "parent": to });
        if let Some(n) = name { a["name"] = json!(n) }
        let what = self.said(&ids);
        kit::toast::info(cx.ctx, format!("Copying {what}..."));
        self.start(cx, "copy", a, format!("copy of {what}"), After::Copy);
    }
    /// `name_it`: the name is the one of the template or the driver; ask for the real one once it is there.
    fn start_add(&mut self, n: &New, parent: i64, name_it: bool, cx: &mut Cx) { self.tree.open.insert(parent); self.give = n.at.clone(); if n.online() { kit::toast::info(cx.ctx, format!("Fetching {} from the online drivers, then adding it...", n.name)) } self.start_in(n.area(), cx, n.op(), n.args(parent), format!("add {}", n.name), After::Add(n.name.clone(), name_it)) }

    /// A finished change: say so, and remember how to take it back. The op itself says how.
    fn finish(&mut self, cx: &mut Cx) {
        for (Todo { title, again, after }, r) in self.jobs.done() {
            // It came from the driver list, not from what the controller found.
            let searched = again.op == "add_device" && again.args["found"].is_null();
            let v = match r { Ok(v) => v, Err(e) => {
                // The networks were looked at and are right. Now it is asked: they can lock somebody out.
                // OvrC asks once more before it changes something. A plain yes/no is answered right here, where the change was started, instead of on the OvrC page; a change that needs the name typed keeps to the OvrC page, which has that field.
                if e.code == "needs_yes" && again.area == "ovrc" && let Some(d) = e.detail.as_ref().filter(|d| d["ask"].is_string()) {
                    if d["typed"].as_str().unwrap_or_default().is_empty() {
                        let ask = d["ask"].as_str().unwrap_or_default().to_string();
                        let says = d["says"].as_str().unwrap_or("Send this change to OvrC?");
                        let warns: Vec<String> = d["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect();
                        let text = if warns.is_empty() { says.to_string() } else { format!("{says}\n\n{}", warns.join("\n")) };
                        self.ask = Some(Ask::new("Send to OvrC", text, "Send", Question::Ovrc(ask)));
                    } else {
                        cx.publish(Msg::Show("ovrc"));
                    }
                    continue
                }
                if e.code == "needs_confirmation" && let After::Edit { key, label, .. } = &after && key == "cidr_rules" {
                    let every = detail::text(&again.args["value"]).trim().is_empty();
                    self.ask = Some(Ask::danger("Change the allowed networks", if every { "Every network may reach the controller again." } else { "Afterwards only programs in these networks can reach the controller." }, "Change", Question::Zone(Edit { op: "set_project", key: key.clone(), label: label.clone(), args: again.args.clone() })));
                    continue
                }
                match &after { After::Lua => { self.detail.pages.output = Some(Err(e.message)); continue }
                    After::Fresh(p) => if let Some(Dialog::Fresh(f)) = &mut self.dialog { f.done(p.clone(), Err(e.message)); continue },
                    // The reason stands under the field. A message of its own would stay on every page after this one.
                    After::Edit { key, .. } if self.detail.failed(key, &e.message) => { continue }, _ => {} }
                if again.op == "light_command" { self.detail.pages.level_was(again.args["id"].as_i64().unwrap_or(0), false) }
                if let (After::Applied, Some(d)) = (&after, e.detail.as_ref().filter(|d| d["failed"].as_array().is_some_and(|f| !f.is_empty()) && d["undo"].as_array().is_none_or(Vec::is_empty))) {
                    let (said, left) = dialogs::applied(d, again.args["settings"].as_array().map_or(0, Vec::len), &|id| self.room_of(id));
                    self.tell(cx, said, "Not changed", left);
                    continue
                }
                // What was done before it stopped can be taken back.
                let back = e.detail.as_ref().map(|d| calls(&d["undo"], &again.area)).unwrap_or_default();
                if !back.is_empty() { cx.undo.push(Step { title: format!("unfinished: {title}"), back, again: vec![again] }) }
                cx.error(&e);
                continue
            } };
            let back = calls(&v["undo"], &again.area);
            let step = (!back.is_empty()).then(|| title.clone());
            if !back.is_empty() { cx.undo.push(Step { title, back, again: vec![again.clone()] }) }
            if again.op == "light_command" { self.detail.pages.level_was(again.args["id"].as_i64().unwrap_or(0), v["confirmed"] != false) }
            if again.op == "network_set" { self.expect = known::Expect::new(&again.args, cx) }
            match after {
                // Sent is not done: a light that did not do it says so.
                After::Say(said) => match v["note"].as_str().filter(|_| v["confirmed"] == false) { Some(note) => kit::toast::warn(cx.ctx, note), None => self.say(cx, said, step) },
                // The device can have made something else of it: its page shows what.
                After::Edit { label, .. } => match v["note"].as_str() { Some(note) => kit::toast::warn(cx.ctx, note), None => self.say(cx, edited(&again, &label), step) },
                After::Add(name, name_it) => {
                    // The drivers area answers with the driver; in the tree stands its first part.
                    let id = v["proxies"][0]["id"].as_i64().or(v["id"].as_i64());
                    if again.area != "system" { cx.ops.refresh("system") }
                    if let Some(id) = id { self.go(id, cx); self.fresh = Some(id) }
                    let name = v["name"].as_str().unwrap_or(&name).to_string();
                    // As in Composer: what is new is ready to be named, in its row. Enter keeps the name it has.
                    let ask = name_it && self.ask.is_none() && self.dialog.is_none() && self.tree.renaming().is_none();
                    if ask && let Some(id) = id { if again.op == "add_device" { self.check = Some((id, name.clone())) } else { self.name = Some((id, name.clone())) } self.back = searched }
                    if let Some(why) = v["note"].as_str() { kit::toast::warn(cx.ctx, format!("Added {name}. {why}")) } else { self.say(cx, format!("Added {name}{}{}", v["address"].as_str().filter(|a| !a.is_empty()).map(|a| format!(" at {a}")).unwrap_or_default(), if ask { "" } else { ". Press F2 to rename it" }), step) }
                    if let Some(also) = v["also"].as_str() { kit::toast::info(cx.ctx, format!("{name}: {also} Connections > Rooms changes that.")) }
                }
                After::Copy => {
                    let ids: Vec<i64> = v["ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
                    if let Some(id) = ids.first() { self.go(*id, cx); if ids.len() > 1 { self.tree.selected = ids.iter().copied().collect(); cx.shared.items = ids.clone() } }
                    let notes: Vec<&str> = v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    if notes.is_empty() { self.say(cx, "Copied", step) } else { let all = notes.iter().map(|n| n.to_string()).collect(); self.tell(cx, "Copied, but not everything".into(), "What was not copied", all) }
                }
                After::Remove(name) => {
                    self.tree.selected.clear(); cx.shared.items.clear(); self.detail.reset();
                    // What Undo cannot bring back is said now, while it can still be written down.
                    let lost: Vec<&str> = v["not_back"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    let undo = v["undo"].as_array().is_some_and(|u| !u.is_empty());
                    let mut said = format!("Deleted {name}.");
                    if undo && lost.is_empty() { said += " Undo puts it back." }
                    if v["copy"].is_string() { said += " A safety copy is in Tools > Backup and Restore." }
                    if undo && !lost.is_empty() { said += if lost.len() == 1 { " Undo puts it back, except for one thing." } else { " Undo puts it back, except for some things." } }
                    // With a way back it is a message that carries Undo; without one it stays longer.
                    if !lost.is_empty() { let all = lost.iter().map(|n| n.to_string()).collect(); self.tell(cx, said, "What Undo cannot put back", all) } else if undo { self.say(cx, said, step) } else { kit::toast::info(cx.ctx, said) }
                }
                After::Applied => {
                    let (said, left) = dialogs::applied(&v, again.args["settings"].as_array().map_or(0, Vec::len), &|id| self.room_of(id));
                    if left.is_empty() { self.say(cx, said, step) } else { self.tell(cx, said, "Not changed", left) }
                }
                After::Many(label) => {
                    let (said, failed) = dialogs::many_said(&v, &label, &|id| self.room_of(id));
                    match failed { None => self.say(cx, format!("{label}: {said}"), step), Some(f) => { let f: Vec<String> = f.lines().map(String::from).collect(); self.tell(cx, format!("{label}: {said}. {} not", dialogs::count(f.len(), "was", "were")), "Not changed", f) } }
                }
                After::Replace(name) => {
                    let d = Done::new(&name, &v);
                    self.swapped = Some((format!("replace {name}"), d.old.unwrap_or(d.new), d.new));
                    self.go(d.new, cx);
                    self.dialog = Some(Dialog::Replaced(d))
                }
                After::Fresh(part) => if let Some(Dialog::Fresh(f)) = &mut self.dialog && f.done(part, Ok(())) {
                    let (id, identify, back, said) = (f.id, f.identify, f.back, f.said());
                    self.dialog = None;
                    self.say(cx, said, None);
                    if identify { self.identify(id, cx) } else if back { self.next_search() }
                },
                After::Ovrc => cx.publish(Msg::Show("ovrc")),
                After::Sent => { let said = v["says"].as_str().unwrap_or("Sent to OvrC.").to_string(); cx.ops.refresh("ovrc"); self.say(cx, said, None); }
                After::Lua => self.detail.pages.output = Some(Ok(v["output"].as_str().unwrap_or("").to_string())),
            }
        }
    }

    /// One sentence, and behind its link the whole list.
    fn tell(&mut self, cx: &Cx, said: String, title: &str, lines: Vec<String>) {
        kit::toast::warn(cx.ctx, said);
        kit::toast::and(cx.ctx, if title == "Not changed" { "Show which" } else { "Show what" }, MORE);
        self.more = (title.into(), lines);
    }

    /// Its name is asked for in its row; a device that needs more gets a window with all of it.
    fn check(&mut self, cx: &mut Cx) {
        let Some((id, name)) = self.check.clone().filter(|c| self.node(c.0).is_some()) else { return };
        if self.tree.one() != Some(id) || self.dialog.is_some() { self.check = None; return }
        let item = cx.ops.read::<Item>("system", "item", json!({ "id": id }));
        let net = cx.ops.read::<data::Network>("connections", "network_device", json!({ "id": id }));
        if item.busy || net.busy || item.value.is_none() && item.error.is_none() || net.value.is_none() && net.error.is_none() { return }
        self.check = None;
        match item.value {
            Some(i) => {
                let f = Fresh::new(&name, &i, net.value.as_deref(), self.back).found(self.give.take());
                // Added by hand from the search and needs nothing but a name: add it with the driver's
                // name and rename it in its row, as Composer does. No window, so Undo (Ctrl+Z) works at
                // once and it is one step fewer. A device that still needs an address or buttons, or one
                // that announced itself (not from the search), still gets the window.
                if self.back && f.only_name() { self.name = Some((id, name)) } else { self.back = false; self.dialog = Some(Dialog::Fresh(Box::new(f))) }
            }
            None => self.name = Some((id, name)),
        }
    }
    /// The window of Connections in which a device takes its address.
    /// The room an item stands in, also when it is known by the number of its device.
    fn room_of(&self, id: i64) -> String { self.facts.get(&id).or_else(|| self.facts.values().find(|f| f.device == id)).map(|f| f.room.clone()).unwrap_or_default() }
    fn identify(&mut self, id: i64, cx: &mut Cx) {
        // The network knows it by its driver, not by the part that stands in the tree.
        let id = self.facts.get(&id).map(|f| f.device).filter(|d| *d > 0).unwrap_or(id);
        cx.publish(Msg::Show("connections")); cx.publish(Msg::Other { to: "connections", what: "identify", data: json!({ "id": id }) })
    }
    /// This computer looks for every device on the network. The lists of what was found fill by themselves.
    fn scan(&mut self, cx: &Cx) { self.start_in("net", cx, "scan_start", json!({}), "", After::Say("Looking on the network. What is found shows up by itself".into())) }
    /// The next device is one more search away.
    fn next_search(&mut self) { self.back = false; self.add.look() }
    /// What was pressed in the window of a new device.
    fn wish(&mut self, w: Wish, cx: &mut Cx) {
        if let Wish::Skip = w { return self.next_search() }
        if let Wish::Scan = w { return self.scan(cx) }
        let Some(Dialog::Fresh(f)) = &mut self.dialog else { return };
        let id = f.id;
        f.failed.clear();
        let calls = match w {
            Wish::Six | Wish::One => vec![(Part::Buttons, Call::new("system", "add_button", fresh::buttons(id, matches!(w, Wish::Six))), if matches!(w, Wish::Six) { "add six buttons".into() } else { "add a button".to_string() })],
            _ => { f.identify = matches!(w, Wish::Identify); f.calls() }
        };
        f.waiting = calls.len();
        if calls.is_empty() { let (identify, back) = (f.identify, f.back); self.dialog = None; if identify { self.identify(id, cx) } else if back { self.next_search() } return }
        for (part, call, title) in calls { self.start_in(&call.area, cx, &call.op, call.args, title, After::Fresh(part)) }
    }

    fn middle(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(id) = self.tree.one() else { return self.several(ui, cx) };
        let answer = cx.ops.read::<Item>("system", "item", json!({ "id": id }));
        controls::pane_title(ui, "Properties", |ui| { self.detail.views(ui); if answer.busy { kit::states::busy(ui) } });
        if let Some(at) = self.way(true) {
            let to = self.label(self.trail[at].id);
            let r = ui.horizontal(|ui| { ui.add_space(4.0); controls::button_with(ui, Icon::Left, &format!("Back to {to}"), controls::Tone::Quiet, true, "").on_hover_text(kit::keys::named("To what was open before, on the same tab (Alt+Left)")) }).inner;
            if r.clicked() { return self.step(true, cx) }
        // The fields below keep their ids, and with them the cursor, when the button comes or goes.
        } else { ui.skip_ahead_auto_ids(1) }
        let Some(item) = answer.show(ui, cx.ops, "Reading the item...") else { return };
        if self.fresh == Some(id) {
            self.fresh = None;
            // A new experience button is hidden everywhere: show where to change that.
            if item.info.as_ref().and_then(|i| i.get("proxy")).and_then(Value::as_str) == Some("uibutton") { self.detail.tab = detail::Tab::Shown; kit::toast::info(cx.ctx, "It is still hidden in every room. Switch on the rooms that should show it.") }
        }
        let jobs = &self.jobs;
        let busy = |key: &str| jobs.running(|t| match &t.after { After::Edit { id: i, key: k, .. } => *i == id && k == key, After::Lua => key == "lua", After::Many(l) => key == "engraving" && l == engraving::TEXTS, _ => false });
        let Some(want) = self.detail.show(ui, cx, &item, busy) else { return };
        match want {
            Want::Edit(edit) if edit.key == "timezone" && edit.op == "set_project" => self.ask = Some(Ask::danger("Change the timezone", "The controller restarts when its timezone changes. Until it is back, nothing in the house can be controlled.", "Change and restart", Question::Zone(edit))),
            Want::Edit(edit) => self.save(id, edit, cx),
            // The controller also changes the LED of a button that is connected: the op here puts that back too.
            Want::Link(op, mut args, said) => { args["join"] = json!(op != "disconnect"); self.start(cx, "link", args, small(&said), After::Say(said)) }
            Want::Do(op, args, said) => self.start(cx, op, args, small(&said), After::Say(said)),
            Want::Choose(i) if item.properties[i].kind == "VARIABLE_SELECTOR" => { let p = &item.properties[i]; let was = detail::text(&p.value); self.dialog = Some(Dialog::Variable { id, name: p.name.clone(), kind: p.variable_type.clone(), to: was.clone(), was, list: Default::default() }) }
            Want::Choose(i) => { let p = &item.properties[i]; let was = detail::ids_of(p); let mut all: Vec<(i64, String, String)> = p.choices.iter().filter_map(|c| Some((c.value.parse().ok()?, c.label.clone(), String::new()))).collect(); all.sort_by_key(|c| !was.contains(&c.0)); self.dialog = Some(Dialog::Devices { id, name: p.name.clone(), all, on: was.iter().copied().collect(), was, find: String::new() }) }
            Want::Press(i) => { let a = &item.actions[i]; if a.params.is_empty() { self.start(cx, "run_action", json!({ "id": id, "command": a.command }), a.name.clone(), After::Say(format!("{} sent", a.name))) } else { self.dialog = Some(Dialog::Action { id, name: a.name.clone(), command: a.command.clone(), values: dialogs::start(&a.params), params: a.params.clone(), list: Default::default() }) } }
            Want::Many(op, args, label) => self.start(cx, op, args, small(&label), After::Many(label)),
            Want::Defaults(on) => self.dialog = Some(Dialog::Defaults { on, style: true, leds: false, backlight: false, find: String::new() }),
            Want::Open(id) => self.go(id, cx),
            Want::Control(id) => self.control(id),
            Want::Rename => self.run("system.rename", cx),
            Want::Apply => self.run("system.apply", cx),
            Want::CopyMenus(m) => self.dialog = Some(Dialog::Menus { id, menus: m.into_iter().collect(), rooms: BTreeSet::new(), find: String::new(), eq: item.room.as_ref().and_then(|r| r.get("eq_hidden")).and_then(Value::as_bool), with_eq: false }),
            Want::Group => { let was: BTreeSet<i64> = item.group.iter().flatten().map(|l| l.id).collect(); self.dialog = Some(Dialog::Group { id, on: was.clone(), was, find: String::new() }) }
            Want::AddPreset => self.dialog = Some(Dialog::Preset { id, name: String::new(), level: 50 }),
            Want::RemovePreset(p, n) => self.ask = Some(Ask::danger("Delete the preset", format!("Delete \"{n}\"? The button connection it made is deleted too, with what is connected to it."), "Delete", Question::RemovePreset(id, p, n))),
            Want::AddButton(at) => { let keys: Vec<(i64, i64)> = item.buttons.iter().filter(|b| b.of == "keypad").map(|b| (b.button, b.slots)).collect(); self.dialog = Some(Dialog::Button { id, at, slots: 1, free: pages::free(&keys), name: String::new(), text: Default::default(), own: false }) }
            Want::RemoveButton(b, n) => self.ask = Some(if b.is_some() { Ask::danger("Delete the button", format!("Delete \"{n}\"? Its connection and its programming are deleted too. Undo puts it back."), "Delete", Question::RemoveButton(id, b, n)) } else { Ask::danger("Delete All Buttons", format!("Delete {n}? Their connections and their programming are deleted too. Undo puts them back."), "Delete All", Question::RemoveButton(id, b, n)) }),
            Want::Script { device, event, title } => cx.publish(Msg::OpenScript { event: EventRef { device, event, variable: None, title }, step: None }),
            Want::Lua(code) => self.start(cx, "run_lua", json!({ "id": id, "code": code }), "Lua", After::Lua),
            Want::Identify => self.identify(id, cx),
            Want::Wire(id) => cx.publish(Msg::OpenItem { area: "connections", id }),
            Want::Agent(id, binding) => open_scene(cx, id, binding),
            Want::Restart => self.run("system.reboot", cx),
            Want::Tools("zwave") => { cx.publish(Msg::Show("connections")); cx.publish(Msg::Other { to: "connections", what: "network", data: json!({ "sheet": "zwave" }) }) }
            Want::Tools(page) => { cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!(page) }) }
            Want::Ovrc(op, args) => self.start_in("ovrc", cx, op, args, "", After::Ovrc),
            Want::Run(call, title, said) => self.start_in(&call.area, cx, &call.op, call.args, title, After::Say(said)),
            Want::Known(go) => if let Some(call) = known::follow(cx, go) { let after = if call.area == "ovrc" { After::Ovrc } else { return self.scan(cx) }; self.start_in(&call.area, cx, &call.op, call.args, "", after) },
            Want::Update(file) => cx.publish(Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": file }) }),
            Want::Connections => cx.publish(Msg::OpenItem { area: "connections", id }),
        }
    }
    fn save(&mut self, id: i64, e: Edit, cx: &Cx) { self.start(cx, e.op, e.args, area::said("change", &format!("{} of {}", e.label, self.label(id)), "", ""), After::Edit { id, key: e.key, label: e.label }) }
    /// Nothing or several things selected.
    fn several(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::pane_title(ui, "Properties", |_| {});
        let ids = self.chosen();
        if ids.is_empty() { return kit::states::empty(ui, Icon::AreaSystem, "Nothing selected", "Select a room or a device in the tree.") }
        let mut run = None;
        controls::padded(ui, |ui| {
            controls::heading(ui, &format!("{} items selected", ids.len()));
            controls::hint(ui, "What you do here is done to all of them.");
            ui.add_space(6.0);
            let can = self.commands(cx);
            ui.horizontal_wrapped(|ui| for c in ["system.move_to", "system.copy_to", "system.apply", "system.remove"] {
                if let Some(k) = can.iter().find(|k| k.id == c) && controls::button_with(ui, k.icon, &k.title, if c == "system.remove" { controls::Tone::Danger } else { controls::Tone::Normal }, k.off.is_none(), k.off.as_deref().unwrap_or("")).clicked() { run = Some(c) }
            });
            ui.add_space(8.0);
        });
        if let Some(c) = run { self.run(c, cx) }
        let mut open = None;
        kit::scroll(ui, "several", |ui| controls::padded(ui, |ui| for id in &ids { if let Some(n) = self.node(*id) {
            ui.horizontal(|ui| { if controls::button_with(ui, n.icon, &n.label, controls::Tone::Quiet, true, "").clicked() { open = Some(*id) } controls::hint(ui, self.facts.get(id).map_or("", |f| f.room.as_str())); });
        } }));
        if let Some(id) = open { self.go(id, cx) }
    }
}
/// The link under a message that opens the whole list.
const MORE: &str = "system.more";
/// The calls that take a change back, as its answer says.
fn calls(v: &Value, area: &str) -> Vec<Call> { v.as_array().into_iter().flatten().filter_map(|c| Some(Call::new(c["area"].as_str().unwrap_or(area), c["op"].as_str()?, c["args"].clone()))).collect() }
/// What a changed setting is told as. A new name is said itself: the label still has the old one.
fn edited(c: &Call, label: &str) -> String {
    match (c.op.as_str(), c.args["field"].as_str(), c.args["value"].as_str()) {
        ("set_button", Some("name"), Some(to)) => format!("{} is now {to}", label.strip_suffix(" name").filter(|t| !t.is_empty()).unwrap_or("The button")),
        // Eight fields one after the other are one message, not eight.
        ("set_information", ..) => "Information saved".into(),
        _ => format!("{label} saved"),
    }
}
fn move_args(ids: &[i64], (parent, before): Spot) -> Value { let mut v = if let [id] = ids { json!({ "id": id, "parent": parent }) } else { json!({ "ids": ids, "parent": parent }) }; if let Some(b) = before { v["before"] = json!(b) } v }
fn copy_land(rows: &[Node], h: &kit::Held, to: Place) -> Result<(), String> { h.ids.iter().try_for_each(|id| { if data::part_of_device(rows, *id) { return Err("This is a part of a device. Copy the device".into()) } data::may_add(rows, rows.iter().find(|n| n.id == *id).map_or(Icon::Device, |n| n.icon), to).map(|_| ()) }) }
/// "Added Movie" behind another word: "Undo added Movie".
/// The lighting scene behind one of the button links of the agent that holds them.
const LEAKS: (Icon, &str) = (Icon::Error, "This driver takes far too much memory");
pub(crate) const LOOK_ONLY: &str = "This system is marked look only. File > Look Only allows changes again";
/// The system is marked look only: nothing can be changed.
/// What kind of device it is, by the controller's own name for it.
pub(crate) fn proxy(item: &Item) -> &str { item.info.as_ref().and_then(|i| i.get("proxy")).and_then(Value::as_str).unwrap_or("") }
pub(crate) fn controller(item: &Item) -> bool { Icon::named(&item.icon) == Icon::Controller }
pub(crate) fn look_only(cx: &Cx) -> bool { cx.ops.status()["read_only"] == true }
pub(crate) fn open_scene(cx: &mut Cx, agent: i64, binding: i64) { cx.publish(Msg::Show("agents")); cx.publish(Msg::Other { to: "agents", what: "scene", data: json!({ "agent": agent, "binding": binding }) }) }
fn small(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default() }
/// What the number of an item is called: Composer has Room ID and Proxy ID, the rest goes the same way.
pub(crate) fn id_name(kind: &str) -> &'static str {
    match kind { "device" => "Proxy ID", "room" => "Room ID", "floor" => "Floor ID", "building" => "Building ID", "site" => "Site ID", "project" => "Project ID", _ => "Item ID" }
}

impl Area for System {
    fn key(&self) -> &'static str { "system" }
    fn name(&self) -> &'static str { "System Design" }
    fn icon(&self) -> Icon { Icon::AreaSystem }
    fn order(&self) -> i32 { 10 }
    /// Devices come and go on the network without a change to the project.
    fn events(&self) -> &'static [&'static str] { &["OnSDDPDevice", "OnPhysicalDevice", "OnDiscoveredDevice", "system.put_back", "OnDataToUI", "OnVariableChanged"] }
    fn on_event(&mut self, e: &area::LiveEvent, cx: &mut Cx) {
        if e.name == "OnVariableChanged" { self.detail.pages.heard(e); self.detail.control.on_event(e); return }
        // A driver said something: the Lua Output of the open item reads it.
        if e.name == "OnDataToUI" { if self.detail.prints() { cx.ops.refresh("tools/lua_output") } return }
        // Undo of a removal made it again: show it, and say what did not come back.
        if e.name == "system.put_back" {
            if let Some(id) = e.data["id"].as_i64() { self.go(id, cx) }
            let notes: Vec<&str> = e.data["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !notes.is_empty() { let all = notes.iter().map(|n| n.to_string()).collect(); self.tell(cx, "It is back, but not all of it".into(), "What did not come back", all) }
            return
        }
        self.add.heard(e); cx.ops.refresh("system/discovered")
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.finish(cx);
        self.detail.control.show(cx);
        if self.expect.is_some() { let knows = self.detail.watch.read(cx); self.expect.take_if(|e| e.look(cx, &knows)); }
        if kit::toast::pressed(cx.ctx, MORE) && self.dialog.is_none() { self.dialog = Some(Dialog::More(self.more.0.clone(), self.more.1.clone())) }
        self.check(cx);
        let mut new = vec![];
        if ui.input(|i| i.pointer.any_pressed()) { self.left_keys = None }
        // In large letters a small window has no room for three panes: the Items then take the place of the properties when they are asked for.
        self.tight = ui.available_width() < 750.0;
        if !self.tight { self.over = false }
        let (items, notice) = (self.items(cx), if self.items(cx) { self.notice(cx) } else { None });
        let (tree, page) = (Size::Fixed(285.0, 212.0), Size::Rest(368.0));
        let [left, main, right] = match (items, self.tight) {
            (true, false) => split::columns(ui, "system", [tree, page, Size::Fixed(304.0, 216.0)]).map(Some),
            (_, narrow) => { let [a, b] = split::columns(ui, "system", [tree, page]); if items && narrow { [Some(a), None, Some(b)] } else { [Some(a), Some(b), None] } }
        };
        if let Some(r) = left { pane(ui, r, |ui| self.left(ui, cx)); }
        if let Some(r) = main { pane(ui, r, |ui| self.middle(ui, cx)); }
        if let Some(r) = right { pane(ui, r, |ui| { let (rows, one) = (&self.rows.1, self.tree.one()); new = self.add.ui(ui, cx, notice.as_ref(), |icon| data::home(rows, one, icon).map(|id| rows.iter().find(|n| n.id == id).map(|n| n.label.clone()).unwrap_or_default())) }); }
        if std::mem::take(&mut self.add.shut) { self.show_items(false, cx) }
        if std::mem::take(&mut self.add.scan) { self.scan(cx) }
        let one = new.len() == 1;
        for n in new { match data::home(&self.rows.1, self.tree.one(), n.icon) { Ok(p) => self.start_add(&n, p, one, cx), Err(why) => kit::toast::warn(cx.ctx, format!("{why}. Select it in the tree first")) } }

        if let Some((q, text)) = Ask::show(&mut self.ask, ui.ctx()) {
            match q {
                Question::RemovePreset(id, p, n) => self.start(cx, "remove_preset", json!({ "id": id, "preset": p }), "", After::Say(format!("Deleted {n}"))),
                Question::RemoveButton(id, b, n) => self.start(cx, "remove_button", match b { Some(b) => json!({ "id": id, "button": b }), None => json!({ "id": id, "all": true }) }, format!("delete {n}"), After::Say(format!("Deleted {n}"))),
                Question::Add(kind, p) => { let n = self.add.called(kind, text.trim()); self.start_add(&n, p, false, cx) }
                Question::Zone(mut e) => { e.args["confirm"] = json!(true); self.save(self.tree.one().unwrap_or(0), e, cx) }
                Question::Ovrc(ask) => self.start_in("ovrc", cx, "answer", json!({ "ask": ask, "yes": true }), "", After::Sent),
            }
        }
        match Dialog::show(&mut self.dialog, ui.ctx(), cx, &self.rows.1) {
            Some(Answer::Remove(ids, keep)) => {
                cx.settings.set("system.remove_no_copy", !keep);
                let mut a = if let [id] = ids[..] { json!({ "id": id }) } else { json!({ "ids": ids }) };
                if keep { kit::toast::info(cx.ctx, "Backing up the project first...") } else { a["keep_copy"] = json!(false) }
                let what = self.said(&ids);
                self.start(cx, "remove", a, format!("delete {what}"), After::Remove(what))
            }
            Some(Answer::Place { ids, copy: false, to, .. }) => self.start_move(ids, (to, None), cx),
            Some(Answer::Place { ids, to, name, .. }) => self.start_copy(ids, to, name, cx),
            Some(Answer::Apply(ids, settings)) => {
                let what = if let [one] = &settings[..] { one["label"].as_str().unwrap_or("a setting").to_string() } else { format!("{} settings", settings.len()) };
                self.start(cx, "apply_settings", json!({ "ids": ids, "settings": settings }), format!("{what} to {}", dialogs::count(ids.len(), "other", "others")), After::Applied)
            }
            Some(Answer::Do(op, args, said)) => self.start(cx, op, args, small(&said), After::Say(said)),
            Some(Answer::Many(op, args, label)) => self.start(cx, op, args, small(&label), After::Many(label)),
            Some(Answer::Replace(args, name)) => {
                kit::toast::info(cx.ctx, format!("Replacing {name}. This takes a moment..."));
                self.start(cx, "replace", args, format!("replace {name}"), After::Replace(name))
            }
            Some(Answer::Run(call, title, said)) => self.start_in(&call.area, cx, &call.op, call.args, title, After::Say(said)),
            Some(Answer::Scan) => self.scan(cx),
            Some(Answer::Update(file)) => cx.publish(Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": file }) }),
            Some(Answer::Identify(id)) => { self.go(id, cx); self.identify(id, cx) }
            Some(Answer::Fresh(w)) => self.wish(w, cx),
            Some(Answer::Delete(id)) => { self.go(id, cx); self.run("system.remove", cx) }
            Some(Answer::Kept(r)) => { if r.chose() { kit::toast::info(cx.ctx, "Closed. What you chose is still there when you open Replace for this device again") } self.kept = Some(r) }
            None => {}
        }
        self.trace(cx);
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let one = self.selected();
        let ids = self.chosen();
        let icons: Vec<Icon> = ids.iter().filter_map(|id| self.node(*id)).map(|n| n.icon).collect();
        let device = |i: &Icon| !matches!(i, Icon::Project | Icon::Site | Icon::Building | Icon::Floor | Icon::Room);
        let part = ids.iter().any(|id| data::part_of_device(&self.rows.1, *id));
        let same = icons.windows(2).all(|w| w[0] == w[1] || device(&w[0]) && device(&w[1]));
        let stuck = if ids.is_empty() { Some("Select something in the tree first") } else if icons.contains(&Icon::Project) { Some("Not for the project itself") } else if part { Some("This is a part of a device. Select the device itself") } else { None };
        let alike = stuck.or((!same).then_some("Select items of one kind: rooms, or devices"));
        let place = |i: Icon| data::home(&self.rows.1, self.tree.one(), i).err();
        let coming = self.coming();
        let off = |c: Command, why: Option<&str>| match why { Some(w) => c.only_if(false, w), None => c };
        let paste = if self.clip.is_empty() { Some("Copy something first") } else if self.clip.iter().any(|id| self.node(*id).is_none()) { Some("What was copied is gone") } else { self.clip.first().and_then(|id| self.node(*id)).and_then(|n| place(n.icon)) };
        let mine = self.has_keys(cx);
        let key = |c: Command, k: Key| if mine { c.key(Modifiers::NONE, k) } else { c };
        let mut all = vec![
            key(Command::new("system.rename", "Rename", Icon::Rename).menu("Edit"), Key::F2).only_if(one.is_some(), "Select one item first"),
            off(Command::new("system.copy", "Copy", Icon::Copy).menu("Edit"), stuck),
            off(Command::new("system.paste", "Paste", Icon::Paste).menu("Edit"), paste),
            off(Command::new("system.move_to", "Move To...", Icon::Jump).menu("Edit"), alike),
            off(Command::new("system.copy_to", "Copy To...", Icon::Duplicate).menu("Edit"), alike),
            off(Command::new("system.apply", "Apply To...", Icon::Sync).menu("Edit"), if ids.is_empty() { Some("Select a room or a device first") } else if icons.iter().any(|i| matches!(i, Icon::Project | Icon::Site | Icon::Building | Icon::Floor)) { Some("Only rooms and devices have settings to give to others") } else { None }),
            off(Command::new("system.replace", "Replace Device...", Icon::Compare).menu("Edit"), stuck.or((ids.len() != 1 || !icons.iter().all(device)).then_some("Select one device first"))),
            off(Command::new("system.add_room", "Add Room...", Icon::Room).menu("Edit"), place(Icon::Room)),
            off(Command::new("system.add_floor", "Add Floor...", Icon::Floor).menu("Edit"), place(Icon::Floor)),
            off(Command::new("system.add_device", "Add Device", Icon::Add).menu("Edit"), place(Icon::Device)),
            off(key(Command::new("system.remove", "Delete...", Icon::Delete).menu("Edit"), Key::Delete), stuck),
            Command::new("system.find", "Find a room or device", Icon::Search).menu("Edit").key(Modifiers::COMMAND, Key::F),
            Command::new("system.next", "Find Next", Icon::Down).menu("Edit").key(Modifiers::NONE, Key::F3).only_if(!self.tree.filter.trim().is_empty(), "Type what to find first"),
            Command::new("system.previous", "Find Previous", Icon::Up).menu("Edit").key(Modifiers::SHIFT, Key::F3).only_if(!self.tree.filter.trim().is_empty(), "Type what to find first"),
            Command::new("system.identify", "Identify...", Icon::Target).menu("Driver").only_if(one.is_some_and(|n| device(&n.icon)), "Select one device first").only_if(one.is_none_or(|n| self.detail.no_address != Some(n.id)), "This device has no address to identify"),
            Command::new("system.reboot", "Restart Controller...", Icon::Restart).menu("Driver").only_if(one.is_some_and(|n| n.icon == Icon::Controller), "Select a controller first"),
            Command::new("system.driver", "Update Driver...", Icon::AreaDrivers).menu("Driver").only_if(one.is_some_and(|n| device(&n.icon)), "Select one device first"),
            Command::new("system.edit_driver", "Edit Driver...", Icon::Edit).menu("Driver").only_if(one.is_some_and(|n| device(&n.icon)), "Select one device first"),
            Command::new("system.export_driver", "Export Driver...", Icon::AreaDrivers).menu("Driver").only_if(one.is_some_and(|n| device(&n.icon)), "Select one device first"),
            Command::new("system.control", "Control...", Icon::Remote).menu("Driver").only_if(one.is_some_and(|n| device(&n.icon) && n.icon != Icon::Controller), "Select one device first"),
            Command::new("system.info", "Info...", Icon::Info).menu("Driver").only_if(one.is_some(), "Select one item first"),
            Command::new("system.rooms", "Collapse Rooms", Icon::Collapse).menu("View").key(Modifiers::COMMAND, Key::R),
            Command::new("system.devices", "Collapse Devices", Icon::Collapse).menu("View").key(Modifiers::COMMAND, Key::D),
            Command::new("system.expand", "Expand All", Icon::Expand).menu("View").key(Modifiers::COMMAND, Key::E),
            Command::new("system.refresh", "Refresh This Tree", Icon::Refresh),
            Command::new("system.back", self.way(true).map_or("Back to the Item Before".into(), |i| format!("Back to {}", self.label(self.trail[i].id))), Icon::Left).menu("View").key(Modifiers::ALT, Key::ArrowLeft).only_if(self.way(true).is_some(), "This is the first item you opened"),
            Command::new("system.forward", self.way(false).map_or("Forward to the Next Item".into(), |i| format!("Forward to {}", self.label(self.ahead[i].id))), Icon::Right).menu("View").key(Modifiers::ALT, Key::ArrowRight).only_if(self.way(false).is_some(), "You did not go back"),
            Command::new("system.pane", "Items Pane", Icon::Sidebar).menu("View").checked(self.items(cx)),
            Command::new("system.pictures", "Driver Pictures in the Tree", Icon::Image).menu("View").checked(cx.settings.flag("system.pictures")),
        ];
        // What the item is, the tree will say. The command waits for it.
        if coming { for c in all.iter_mut().filter(|c| ABOUT.contains(&c.id)) { c.off = None } }
        all
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        if self.commands(cx).iter().any(|c| c.id == id && c.off.is_some()) { return }
        if self.coming() && ABOUT.contains(&id) { return self.later = Some(id.into()) }
        let (one, ids) = (self.selected().cloned(), self.chosen());
        let kind = ids.first().and_then(|id| self.node(*id)).map_or(Icon::Device, |n| n.icon);
        match id {
            "system.find" => self.find = true,
            "system.next" => self.next(false, cx),
            "system.previous" => self.next(true, cx),
            "system.rename" => if let Some(n) = one {
                // A search that hides it ends: the name is written in the row.
                self.seek = Some(n.id);
                self.seek();
                self.tree.rename(n.id, &n.label)
            },
            "system.copy" => { cx.ctx.copy_text(ids.iter().map(|i| self.label(*i)).collect::<Vec<_>>().join("\n")); cx.ok(format!("{} copied. Select where it goes and paste", self.said(&ids))); self.clip = ids }
            "system.paste" => { let icon = self.node(self.clip[0]).map_or(Icon::Device, |n| n.icon); if let Ok(p) = data::home(&self.rows.1, self.tree.one(), icon) { self.start_copy(self.clip.clone(), p, None, cx) } }
            "system.move_to" | "system.copy_to" => self.dialog = Some(Dialog::Place { icon: kind, copy: id == "system.copy_to", to: None, name: if ids.len() == 1 { self.label(ids[0]) } else { String::new() }, ids }),
            "system.apply" => self.dialog = Some(Dialog::Apply { id: ids[0], keys: BTreeSet::new(), to: ids[1..].iter().copied().collect(), find: String::new() }),
            "system.replace" => self.dialog = Some(Dialog::Replace(match self.kept.take().filter(|k| k.id == ids[0]) { Some(k) => k, None => Box::new(Replace::new(ids[0], &self.rows.1, &self.facts)) })),
            "system.add_room" | "system.add_floor" => {
                let (kind, icon) = if id == "system.add_room" { ("room", Icon::Room) } else { ("floor", Icon::Floor) };
                if let Ok(p) = data::home(&self.rows.1, self.tree.one(), icon) { self.ask = Some(Ask::text(format!("Add a {kind}"), format!("Name of the new {kind} in {}", self.label(p)), "", "Add", Question::Add(kind, p))) }
            }
            "system.add_device" => { self.show_items(true, cx); self.add.look() }
            "system.remove" => self.dialog = Some(Dialog::Remove { ids, keep: !cx.settings.flag("system.remove_no_copy") }),
            // Tools asks first, and knows whether it is the connected controller or another one.
            "system.reboot" => if let Some(n) = one.filter(|n| n.icon == Icon::Controller) {
                let id = self.facts.get(&n.id).map_or(n.id, |f| f.device);
                let alone = self.rows.1.iter().filter(|r| r.icon == Icon::Controller).count() == 1;
                cx.publish(Msg::Show("tools"));
                cx.publish(Msg::Other { to: "tools", what: "reboot", data: json!({ "id": id, "name": n.label, "alone": alone }) })
            },
            "system.identify" => if let Some(n) = one { self.identify(n.id, cx) },
            // Updating, exporting and editing a driver is done there.
            // Both windows are on the Drivers page.
            "system.edit_driver" | "system.export_driver" => if let Some(f) = one.and_then(|n| self.facts.get(&n.id)) {
                cx.publish(Msg::Show("drivers"));
                cx.publish(Msg::Other { to: "drivers", what: if id == "system.edit_driver" { "edit" } else { "export" }, data: json!({ "file": f.file }) });
            },
            "system.driver" => if let Some(f) = one.and_then(|n| self.facts.get(&n.id)) { cx.publish(Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": f.file }) }) },
            "system.control" => if let Some(n) = one { self.control(n.id) },
            "system.info" => if let Some(n) = one { self.dialog = Some(Dialog::Info { id: n.id, room: self.facts.get(&n.id).map(|f| f.room.clone()).unwrap_or_default() }) },
            "system.rooms" => { let rows = &self.rows.1; self.tree.open.retain(|id| rows.iter().any(|n| n.id == *id && matches!(n.icon, Icon::Project | Icon::Site | Icon::Building | Icon::Floor))) }
            "system.devices" => { let rows = &self.rows.1; self.tree.open.retain(|id| rows.iter().any(|n| n.id == *id && n.holds)) }
            "system.expand" => self.tree.open = self.rows.1.iter().map(|n| n.id).collect(),
            "system.refresh" => cx.ops.refresh("system"),
            "system.back" => self.step(true, cx),
            "system.forward" => self.step(false, cx),
            "system.pictures" => { let k = cx.settings.flag("system.pictures"); cx.settings.set("system.pictures", !k); self.pictures.ask() }
            "system.pane" => { let open = self.items(cx); self.show_items(!open, cx) }
            _ => {}
        }
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { .. } | Msg::Other { to: "system", .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            Msg::OpenItem { id, .. } => self.go(id, cx),
            // From other pages: `tab` is { id?, tab } or the tab alone, `add_driver` { text } the driver search with that in it.
            Msg::Other { what: "tab", data, .. } => {
                // These tabs are the project's: it is selected for them.
                let of_project = data["id"].is_null() && matches!(data["tab"].as_str().or(data.as_str()), Some("information" | "lighting" | "networks" | "engraving"));
                if of_project && let Some(id) = self.facts.iter().find(|(_, f)| f.kind == "project").map(|(id, _)| *id).filter(|id| self.tree.one() != Some(*id)) { self.go(id, cx) }
                if let Some(id) = data["id"].as_i64().filter(|id| self.tree.one() != Some(*id)) { self.go(id, cx) } self.detail.open(data["tab"].as_str().or(data.as_str()).unwrap_or("")); if let Some(m) = data["menu"].as_str() { self.detail.pages.ask_menu = Some(m.into()) } self.detail.type_in = data["field"].as_str().map(Into::into);
            }
            Msg::Other { what: "add_driver", data, .. } => { self.show_items(true, cx); self.add.look_for(data["text"].as_str().unwrap_or("")) }
            // A device that was found on the network, by its address: from there it goes into the project.
            Msg::Other { what: "add_found", data, .. } => { self.show_items(true, cx); self.add.show_found(data["address"].as_str().unwrap_or("")); kit::toast::info(cx.ctx, "Select its room in the tree, then press Add.") }
            // The Items pane on one of its tabs: "locations", "discovered", "my_drivers", "search".
            Msg::Other { what: "items", data, .. } => { self.show_items(true, cx); self.add.turn_to(data.as_str().unwrap_or("")) }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    /// Every kind in the filters is a word, not half a file name.
    #[test]
    fn kinds_are_words() {
        for (raw, said) in [
            ("tv", "TV"), ("light_v2", "Light"), ("keypad_proxy", "Keypad"), ("thermostatV2", "Thermostat"), ("control4_thermostat_proxy", "Thermostat"), ("contactsingle_doorcontactsensor_c4", "Door contact"), ("contactsingle_motionsensor", "Motion sensor"),
            ("relaysingle_relay_c4", "Relay"), ("relaycontact_garagedoor_c4", "Garage door"), ("Genericdoorstation", "Door station"), ("GenericVoiceInput", "Voice input"), ("control4_doorstation_DriverWorks", "Door station"),
            ("din_rail_8_channel_0-10V_module", "DIN rail 8 channel 0-10V module"), ("camera_ip_http_axis_207W", "Camera"), ("rf_cable", "Cable box"), ("Audio/Video", "Audio/Video"), ("Load Controllers", "Load Controllers"), ("HVAC", "HVAC"), ("vantage_keypad", "Vantage keypad"), ("", ""),
        ] { assert_eq!(area::kind_name(raw), said, "{raw}") }
        assert_eq!(area::kind_name("control4_relaysingle"), "Relay");
        assert_eq!(area::kind_name("control4_contactsingle"), "Contact sensor");
    }
}
