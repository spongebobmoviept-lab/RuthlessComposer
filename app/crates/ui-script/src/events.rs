//! The left pane, Device Events: the project, and under it every event of the selected thing at once.
use crate::data::{self, Events, Project, Side};
use crate::shared::{self, Finder, Fold};
use area::{Cx, EventRef, Msg, Value, json};
use egui::{Key, Ui};
use kit::{Icon, Tree, controls, menu, pane};
use std::collections::HashMap;
use std::sync::Arc;

pub enum Want { /** With true the keyboard goes to the script. */ Open(EventRef, bool), Copy(EventRef), Paste(EventRef), Run(EventRef), /** Switch the whole event on (true) or off. */ Enable(EventRef, bool) }
/// Why Execute is grey at an event that is disabled. The controller says yes to it and runs nothing.
pub const DISABLED: &str = "This event is disabled, so its script would not run. Enable the event first";

#[derive(Default)]
pub struct Left {
    tree: Tree,
    list: Tree,
    find: Finder,
    found: shared::Found,
    /// How many rows fit the search when no filter hides them.
    hidden: Option<((String, usize), usize)>,
    /// The event the arrows took in "Find an event".
    walked: Option<i64>,
    side: Side,
    icons: Vec<Icon>,
    made: Option<(Arc<Project>, bool, Option<Icon>, Option<shared::Category>)>,
    /// Only what has a script.
    only: bool,
    /// Only devices of this kind.
    kind: Option<Icon>,
    /// Only devices of this category.
    cat: Option<shared::Category>,
    /// The event that was open in the last frame.
    was: Option<(i64, i64)>,
    started: bool,
    go: Option<i64>,
    /// Open the single event of a thing that was just picked. True: with the mouse or Enter, so the script gets the keyboard.
    first: Option<bool>,
    /// The events of a thing that was just clicked are not shown yet: the list starts where its first script is.
    fresh: bool,
    /// When the entries of the Scheduler run, and the answer that was read from.
    /// When the entries of the Scheduler run, made from this answer and the sun of today.
    times: Option<(Arc<Value>, HashMap<i64, String>, usize)>,
}
impl Left {
    /// Whoever comes by a link has not looked for anything: the words of the last search do not hide where it leads.
    pub fn go(&mut self, id: i64) { self.go = Some(id); self.list.filter.clear(); self.walked = None }
    pub fn go_event(&mut self, e: &EventRef) { self.go(if e.device == data::VARIABLES { kit::tree::key(&("variable", e.device, e.variable.unwrap_or(e.event))) } else { e.device }) }
    fn driver(&self, id: i64) -> &str {
        fn find(l: &[data::Item], id: i64) -> Option<&str> { l.iter().find_map(|i| if i.id == id { i.driver.as_deref() } else { find(&i.children, id) }) }
        self.made.as_ref().and_then(|m| find(&m.0.nodes, id)).unwrap_or("")
    }
    fn funnel(&mut self, ui: &mut Ui, cx: &Cx) {
        let r = controls::icon_toggle(ui, Icon::Filter, "Filter events", self.kind.is_some() || self.cat.is_some());
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(200.0);
            shared::category_menu(ui, cx.ops, &mut self.cat);
            controls::hint(ui, "Device Type");
            if menu::item_with(ui, Icon::None, "All Device Types", "", Some(self.kind.is_none()), "").clicked() { self.kind = None }
            for i in &self.icons { if menu::item_with(ui, *i, &shared::kind_name(*i), "", Some(self.kind == Some(*i)), "").clicked() { self.kind = Some(*i) } }
        });
    }
    /// The command that adds one more of what this row holds, and its name.
    fn adds(&self, id: i64) -> Option<(&'static str, &'static str, Icon)> {
        if id == data::VARIABLES { return Some(("actions.variable", "Add Variable...", Icon::Variable)) }
        match self.driver(id) { "control4_agent_timer.c4i" => Some(("actions.timer", "Add Timer...", Icon::Timer)), "control4_agent_macros.c4i" => Some(("actions.macro", "Add Macro...", Icon::Macro)), _ => None }
    }

    /// A timer or a macro was looked for by its name: its events are what is wanted from the agent.
    fn meant(&self, p: &Project, row: Option<i64>) -> Option<String> {
        let want = self.tree.filter.trim().to_lowercase();
        fn find(l: &[data::Item], id: i64) -> Option<&data::Item> { l.iter().find_map(|i| if i.id == id { Some(i) } else { find(&i.children, id) }) }
        let i = find(&p.nodes, row?)?;
        let has = |t: &str| { let t = t.to_lowercase(); want.split_whitespace().all(|w| t.contains(w)) };
        (!want.is_empty() && !has(&i.name)).then(|| i.names.iter().find(|n| has(n)).cloned()).flatten()
    }
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, open: Option<&EventRef>) -> Option<Want> {
        let mut want = None;
        controls::pane_title(ui, "Device Events", |ui| {
            // In a narrow pane the title keeps the room; what the switch does is told when the pointer rests on it.
            let words = if ui.available_width() < 270.0 { "" } else { "Has a script" };
            self.funnel(ui, cx);
            controls::switch_named(ui, &mut self.only, words, "Has a script").on_hover_text("Show only what has a script");
        });
        let reply = cx.ops.read::<Project>("programming", "tree", json!({})).show(ui, cx.ops, "Reading the project...")?;
        if self.made.as_ref().is_none_or(|(r, only, kind, cat)| !Arc::ptr_eq(r, &reply) || (*only, *kind) != (self.only, self.kind) || *cat != self.cat) {
            self.side = data::project_rows(&reply, self.only, self.kind, self.cat.as_ref());
            if self.kind.is_some() || self.cat.is_some() { self.tree.open.extend(self.side.rows.iter().map(|n| n.id)) } else { let all = std::mem::take(&mut self.side.icons); self.icons = all }
            self.made = Some((reply.clone(), self.only, self.kind, self.cat.clone()));
        }
        if !self.started { self.started = true; self.tree.open = self.side.rows.iter().filter(|n| matches!(n.icon, Icon::Project | Icon::Site | Icon::Building | Icon::Floor)).map(|n| n.id).collect() }
        if let Some(id) = self.go.take() {
            // A device and its proxy are one row.
            fn row(l: &[data::Item], id: i64) -> Option<i64> { l.iter().find_map(|i| if i.id == id || i.also == Some(id) { Some(i.id) } else { row(&i.children, id) }) }
            let id = row(&reply.nodes, id).unwrap_or(id);
            if self.side.what.contains_key(&id) { self.tree.filter.clear(); self.tree.select(id) } else if self.only || self.kind.is_some() || self.cat.is_some() { (self.only, self.kind, self.cat) = (false, None, None); self.go = Some(id) }
        }
        let mut enter = None;
        let Side { rows, what, rooms, .. } = &mut self.side;
        controls::toolbar(ui, |ui| enter = self.find.show(ui, &mut self.tree, rows, "Find a device, room or variable", |n| what.get(&n.id).map(|t| if t.variable.is_some() { 3 } else if rooms.contains(&n.id) { 1 } else if n.depth == 0 { 2 } else { 0 })));
        let before = self.tree.one();
        if let Some(id) = enter { self.tree.select(id) }
        // Nothing selected: the whole column is for the tree.
        let looking = !self.tree.filter.trim().is_empty();
        let nothing = looking && (self.find.count() == 0 || self.tree.one().is_some_and(|i| self.found.lacks(&self.side.rows, i)));
        // What a filter hides is not gone: how many there are, and the way to them.
        let filtered = self.only || self.kind.is_some() || self.cat.is_some();
        if looking && filtered {
            let of = (self.tree.filter.trim().to_lowercase(), Arc::as_ptr(&reply) as usize);
            if self.hidden.as_ref().is_none_or(|h| h.0 != of) { let n = self.find.elsewhere(&data::project_rows(&reply, false, None, None).rows); self.hidden = Some((of, n)) }
            let n = self.hidden.as_ref().map_or(0, |h| h.1).saturating_sub(self.find.count());
            if n > 0 {
                let by = if self.only && self.kind.is_none() && self.cat.is_none() { "\"Has a script\" hides" } else { "The filter hides" };
                controls::toolbar(ui, |ui| { controls::hint(ui, &format!("{by} {n}{}.", if self.find.count() == 0 { "" } else { " more" })); if controls::link(ui, "Show All").clicked() { (self.only, self.kind, self.cat) = (false, None, None); ui.ctx().request_repaint() } });
            }
        }
        let (top, low) = shared::with_low(ui, "script.events.low", before.or(enter).is_some() && !nothing, 90.0);
        let empty = if self.kind.is_some() || self.cat.is_some() { "Nothing passes the filter" } else if self.only { "No script yet" } else { "This project is empty" };
        let out = pane(ui, top, |ui| { let (devices, what) = (&self.side.devices, &self.side.what); self.found.show(ui, &mut self.tree, &self.side.rows, empty, self.find.first(), |n| devices.contains(&n.id) || n.depth == 0 && what.contains_key(&n.id) && n.icon != Icon::Project) });
        shared::tree_has(cx.ctx, "left", out.focused);
        let mut fold = None;
        Fold::keys(ui, out.focused, &mut fold);
        let mut run = None;
        out.menu(|ui, id| {
            Fold::menu(ui, &mut fold);
            menu::separator(ui);
            if let Some((cmd, text, _)) = self.adds(id) && menu::item(ui, Icon::Add, text, "").clicked() { run = Some(cmd) }
            let Some(t) = self.side.what.get(&id) else { return };
            if menu::item(ui, Icon::AreaFind, "Where Used", "").clicked() { cx.publish(Msg::Other { to: "find", what: "uses", data: json!({ "device": t.device, "variable": t.variable }) }); cx.publish(Msg::Show("find")) }
            if (self.side.rooms.contains(&id) || self.side.devices.contains(&id)) && { let show = menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked(); let info = menu::item(ui, Icon::Info, "Info...", "").clicked(); if info { cx.publish(Msg::OpenItem { area: "system", id }); cx.publish(Msg::Run("system.info".into())) } show } { cx.publish(Msg::OpenItem { area: "system", id }) }
        });
        if let Some(f) = fold { f.go(self.found.open(&mut self.tree), &self.side.rows, &self.side.rooms, &self.side.devices) }
        let row = self.tree.one();
        // The pane under the tree comes with the first selection: the row must not end up behind it.
        if low.is_none() && !nothing && let Some(r) = row { self.tree.select(r); ui.ctx().request_repaint() }
        let thing = row.and_then(|i| self.side.what.get(&i)).copied();
        if out.changed || enter.is_some() && before != row { self.first = Some(!looks(ui)); self.fresh = true; self.list = Tree::default(); if let Some(t) = thing && t.variable.is_none() { cx.shared.items = vec![t.device] } }
        if (out.changed || enter.is_some()) && let Some(f) = self.meant(&reply, row) { self.list.filter = f }

        let mut back = false;
        let (Some(low), Some(row)) = (low, row) else { if let Some(c) = run { add_one(c, cx) } return want };
        pane(ui, low, |ui| {
            let name = self.side.rows.iter().find(|n| n.id == row).map_or(String::new(), |n| n.label.clone());
            let adds = self.adds(row);
            let title = thing.filter(|t| t.variable.is_none()).and_then(|t| data::thing(&reply, t.device)).map_or(name, |t| t.1);
            controls::pane_title(ui, format!("{title} Events").trim_start(), |ui| if let Some((cmd, text, _)) = adds && controls::button(ui, Icon::Add, text).clicked() { run = Some(cmd) });
            const NONE: &str = "There are no events for the selected item.";
            let Some(t) = thing else { return kit::states::empty(ui, Icon::Event, NONE, if row == data::VARIABLES { "Pick a variable under it." } else { "It has commands only: Delay, Break, Stop and Else." }) };
            let mut args = json!({ "id": t.device });
            if let Some(v) = t.variable { args["variable"] = json!(v) }
            let Some(e) = cx.ops.read::<Events>("programming", "events", args).show(ui, cx.ops, "Reading the events...") else { return };
            // Another event is open than one of these: what is written now goes there.
            if let Some(o) = open.filter(|o| !e.events.iter().any(|x| (x.device, x.id) == (o.device, o.event))) {
                let t = o.title.strip_prefix("When ").unwrap_or(&o.title);
                let room = ((ui.available_width() - 80.0) / 7.2) as usize;
                let short = shorter(t, room);
                controls::toolbar(ui, |ui| if controls::link(ui, &format!("Open: {short}")).on_hover_text(format!("{}\nIts script is in the middle. Click to go to that event", o.title)).clicked() { back = true });
            }
            let (mut enter, mut step, mut typing) = (false, 0i64, false);
            if e.events.len() > 12 || !self.list.filter.is_empty() { controls::toolbar(ui, |ui| {
                let was = self.list.filter.clone();
                let id = ui.scope_id().with("events-field");
                if ui.ctx().data(|d| d.get_temp::<egui::Id>(id)).is_some_and(|f| ui.memory(|m| m.has_focus(f))) { typing = true; ui.input_mut(|i| { enter = i.consume_key(egui::Modifiers::NONE, Key::Enter); if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) { step = 1 } if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) { step = -1 } }) }
                let r = controls::search(ui, &mut self.list.filter, "Find an event", 0.0);
                ui.ctx().data_mut(|d| d.insert_temp(id, r.id));
                if was != self.list.filter { self.walked = None }
            }) }
            // The Scheduler: its entries by name, with the time. Without an answer the name alone.
            let times = if e.events.first().is_some_and(|x| x.group == "Schedule") {
                if let Some(v) = cx.ops.read::<Value>("agents", "schedule", json!({})).value {
                    let sun = shared::sun(cx.ops);
                    let at = sun.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize);
                    if self.times.as_ref().is_none_or(|t| !Arc::ptr_eq(&t.0, &v) || t.2 != at) { let t = times(&v, sun.as_deref()); self.times = Some((v, t, at)) }
                }
                self.times.as_ref().map(|t| &t.1).filter(|t| !t.is_empty())
            } else { None };
            let mut rows = data::event_rows(&e, self.only, &self.list.filter, times);
            // Enter in the search opens the first event that fits, the arrows go from one to the next.
            let hits: Vec<i64> = rows.iter().filter(|n| n.id >= 0).map(|n| n.id).collect();
            let looking = typing && !self.list.filter.trim().is_empty();
            let on_it = self.walked.and_then(|w| hits.iter().position(|h| *h == w));
            let mut by_search = None;
            if step != 0 && !hits.is_empty() { let to = on_it.map_or(if step > 0 { 0 } else { hits.len() - 1 }, |i| (i as i64 + step).clamp(0, hits.len() as i64 - 1) as usize); self.walked = Some(hits[to]); by_search = Some((hits[to], false)) }
            if enter && (looking || on_it.is_some()) && let Some(i) = on_it.map(|i| hits[i]).or(hits.first().copied()) { by_search = Some((i, true)) }
            if looking && let Some(i) = on_it.map(|i| hits[i]).or(hits.first().copied()) && let Some(n) = rows.iter_mut().find(|n| n.id == i) { n.detail = shared::with_enter(&n.detail) }
            for n in &rows { if n.id < 0 { self.list.open.insert(n.id); } }
            let at = open.and_then(|o| e.events.iter().position(|x| (x.device, x.id) == (o.device, o.event))).map(|i| i as i64);
            // Opened from somewhere else: the row goes along.
            let now = open.map(|o| (o.device, o.event));
            if (self.list.selected.is_empty() || now != self.was) && let Some(i) = at { self.list.select(i) }
            self.was = now;
            // "1 script" at the device, and its event far down the list: the list begins where the first script is.
            if std::mem::take(&mut self.fresh) && at.is_none() && let Some(row) = rows.iter().position(|n| n.id >= 0 && e.events.get(n.id as usize).is_some_and(|x| x.steps > 0)) { self.list.rows.reveal(row) }
            let event = |i: i64| e.events.get(usize::try_from(i).ok()?).map(|x| EventRef { device: x.device, event: x.id, variable: t.variable, title: x.text.clone() });
            // The filter was applied to the rows already; it still marks what was found.
            let why = e.note.as_deref().unwrap_or(if self.list.filter.is_empty() { NONE } else { "No event fits" });
            let out = self.list.view(&rows).single().empty(why).show(ui);
            // A click or Enter is the choice: the keyboard goes on to the script. The arrows only look.
            let by_key = looks(ui);
            let hand = ui.input(|i| i.pointer.primary_clicked()) && ui.rect_contains_pointer(ui.max_rect()) && out.focused || out.activated.is_some();
            let pick = if let Some(hand) = self.first.take().filter(|_| e.events.len() == 1 && t.variable.is_some()) { Some((0, hand && !self.find.typing(ui))) } else if out.changed { self.list.one().map(|i| (i, !by_key)) } else if hand { out.activated.or(self.list.one()).map(|i| (i, true)) } else { None };
            if let Some((i, on)) = by_search.or(pick) && let Some(x) = event(i) {
                match e.events[i as usize].disabled.clone() { Some(why) => kit::toast::info(cx.ctx, why), None => want = Some(Want::Open(x, on)) }
            }
            out.menu(|ui, i| {
                let Some(x) = event(i) else { return };
                let v = &e.events[i as usize];
                let off = if v.steps > 0 { "" } else { "It has no script" };
                let look = shared::look_only(cx.ops);
                let wr = |w: &'static str| if look { shared::LOOK } else { w };
                if menu::item_with(ui, Icon::Play, "Execute", "", None, wr(if v.steps > 0 && v.off { DISABLED } else { off })).on_hover_text(crate::EXECUTES).clicked() { want = Some(Want::Run(x.clone())) }
                if menu::item_with(ui, Icon::Copy, "Copy its script", "", None, off).clicked() { want = Some(Want::Copy(x.clone())) }
                if menu::item_with(ui, Icon::Paste, "Paste into its script", "", None, if look { shared::LOOK } else { v.disabled.as_deref().unwrap_or("") }).clicked() { want = Some(Want::Paste(x.clone())) }
                menu::separator(ui);
                // Composer's Disable Event: the script stays and does not run.
                if menu::item_with(ui, Icon::Hidden, if v.off { "Enable Event" } else { "Disable Event" }, "", None, wr(off)).clicked() { want = Some(Want::Enable(x, v.off)) }
            });
        });
        if let Some(c) = run { add_one(c, cx) }
        if back && let Some(o) = open { self.go_event(o); self.list = Tree::default(); self.was = None }
        want
    }
}

/// A sentence about an event in so many letters. Its end tells it from the others of the same device, so the room goes
/// first, then the beginning.
fn shorter(t: &str, room: usize) -> String {
    let n = |t: &str| t.chars().count();
    let own = t.rsplit_once("->").map_or(t, |x| x.1);
    if n(t) <= room { return t.into() }
    if n(own) <= room { return own.into() }
    let tail: String = own.chars().skip(n(own) + 1 - room.clamp(2, n(own))).collect();
    format!("\u{2026}{}", tail.split_once(' ').map_or(tail.as_str(), |x| x.1))
}

/// The window for one more stands in the other column. From here a new timer is wanted for its own events.
pub fn add_one(cmd: &str, cx: &mut Cx) { if shared::look_only(cx.ops) { kit::toast::info(cx.ctx, shared::LOOK) } else if cmd == "actions.timer" { cx.publish(Msg::Other { to: "actions", what: "timer", data: Value::Null }) } else { cx.publish(Msg::Run(cmd.into())) } }

/// The arrow keys and the like: somebody looks around and has not chosen yet.
fn looks(ui: &Ui) -> bool { ui.input(|i| [Key::ArrowDown, Key::ArrowUp, Key::ArrowLeft, Key::PageDown, Key::PageUp, Key::Home, Key::End].iter().any(|k| i.key_pressed(*k))) }

/// When each entry of the Scheduler runs, in the words of its own page: at the sun also what time that is today, and that it is
/// switched off there.
fn times(v: &Value, sun: Option<&Value>) -> HashMap<i64, String> {
    let n = |e: &Value, k: &str| e[k].as_i64().unwrap_or(0);
    v["entries"].as_array().into_iter().flatten().filter_map(|e| {
        let (m, at) = (n(e, "offset_minutes"), if n(e, "offset") == 1 { "sunrise" } else { "sunset" });
        let t = if n(e, "offset") == 0 { kit::pickers::show_time(m.max(0) as u32) } else if m == 0 { format!("At {at}") } else { format!("{} min {} {at}", m.abs(), if m < 0 { "before" } else { "after" }) };
        let today = sun.and_then(|s| shared::at_sun(s, n(e, "offset"), m)).map_or(String::new(), |at| format!(", today {at}"));
        Some((e["event_id"].as_i64()?, format!("{t}{today}{}", if e["enabled"] == false { ", switched off" } else { "" })))
    }).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_long_event_keeps_its_end() {
        let t = "Living Room->Keypad Sconces button is triple tapped";
        assert_eq!(shorter(t, 60), t);
        assert_eq!(shorter(t, 40), "Keypad Sconces button is triple tapped");
        assert_eq!(shorter(t, 30), "\u{2026}button is triple tapped");
        assert!(shorter("Keypad", 0).chars().count() <= 6);
    }
    #[test]
    fn a_schedule_says_when() {
        let v = json!({ "entries": [{ "event_id": 3, "offset": 0, "offset_minutes": 1380 }, { "event_id": 4, "offset": 2, "offset_minutes": 0 }, { "event_id": 5, "offset": 1, "offset_minutes": -20 }, { "event_id": 6, "offset": 0, "offset_minutes": 60, "enabled": false }] });
        let t = times(&v, None);
        assert_eq!((t[&3].as_str(), t[&4].as_str(), t[&5].as_str(), t[&6].as_str()), ("11:00 PM", "At sunset", "20 min before sunrise", "1:00 AM, switched off"));
        let t = times(&v, Some(&json!({ "sunrise": { "hour": 7, "min": 12 }, "sunset": { "hour": 17, "min": 14 } })));
        assert_eq!((t[&3].as_str(), t[&4].as_str(), t[&5].as_str()), ("11:00 PM", "At sunset, today 5:14 PM", "20 min before sunrise, today 6:52 AM"));
    }
}
