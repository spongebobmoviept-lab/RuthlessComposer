//! What the menus of a room show: which devices, in which order. The same as Composer's Navigator tab
//! of a room, without the extra dialog: switch a device on or off, or drag it to its place.
use super::Want;
use crate::live::{self, Live};
use area::{Ops, Value, json};
use egui::{Ui, vec2};
use kit::controls::{self, Tone};
use kit::{Column, Icon, Node, Size, Table, Tree, dialog, menu, pane, split, states};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Reply { pub settings_read: bool, pub hidden: Option<bool>, pub temp_hidden: Option<bool>, pub eq_hidden: Option<bool>, pub menus: Vec<Menu> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Menu { pub key: String, pub label: String, pub visible: usize, pub total: usize, /** The room has not made it yet: it does when it is first asked for. */ pub unmade: bool, pub devices: Vec<Entry> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Entry { pub id: i64, pub name: String, pub kind: String, pub proxy: String, pub room_name: Option<String>, pub hidden: bool }

/// A change of one menu, and how it was: `(device, hidden)` in order.
#[derive(Clone, Debug)]
pub struct Edit { pub room: i64, pub menu: String, pub label: String, pub from: Vec<(i64, bool)>, pub to: Vec<(i64, bool)> }
impl Edit { pub fn args(&self, w: &[(i64, bool)]) -> Value { json!({ "room": self.room, "menu": self.menu, "devices": w.iter().map(|(id, hidden)| json!({ "id": id, "hidden": hidden })).collect::<Vec<_>>() }) } }
/// The same menus in other rooms. `menus`: `None` is all of them. `eq`: also this equalizer setting.
#[derive(Clone, Debug)]
pub struct Apply { pub from: i64, pub to: Vec<i64>, pub menus: Option<Vec<String>>, pub words: String, pub eq: Option<bool> }

/// What a room setting is now, in words. `hidden`: what the controller keeps.
pub fn said(field: &str, room: &str, hidden: bool) -> String {
    match (field, hidden) {
        ("room_hidden", true) => format!("{room} is hidden in the Location Menu"), ("room_hidden", false) => format!("{room} is shown in the Location Menu"),
        ("temperature_hidden", true) => format!("{room} hides its thermostat"), ("temperature_hidden", false) => format!("{room} shows its thermostat"),
        (_, true) => format!("{room} does not show EQ in Navigator"), (_, false) => format!("{room} shows EQ in Navigator"),
    }
}

struct Applying { rooms: BTreeSet<i64>, all: bool, eq: bool }
pub struct Menus { menu: String, list: Tree, table: Table, rows: (Option<Arc<Reply>>, Vec<Node>), applying: Option<Applying> }
impl Default for Menus { fn default() -> Self { Menus { menu: "watch".into(), list: Tree::default(), table: Table::default(), rows: (None, vec![]), applying: None } } }

/// A change is on its way.
const SAVING: &str = "Saving...";
const SHOWN: Column = Column::new("shown", "Visibility", 76.0).unsorted();
const COLS: &[Column] = &[Column::new("device", "Device", 200.0).grow().unsorted(), Column::new("room", "Room", 140.0).unsorted(), Column::new("kind", "Device Type", 130.0).unsorted(), SHOWN];
/// For a small window: what has to be there.
const FEW: &[Column] = &[Column::new("device", "Device", 120.0).grow().unsorted(), SHOWN];

/// The new order after moving `ids` onto the row `to` (upwards: before it, downwards: after it).
fn moved(shown: &[i64], ids: &[i64], to: i64) -> Vec<i64> {
    let at = |x: i64| shown.iter().position(|&i| i == x);
    let (Some(first), Some(target)) = (ids.iter().filter_map(|&i| at(i)).min(), at(to)) else { return shown.to_vec() };
    if ids.contains(&to) { return shown.to_vec() }
    let held: Vec<i64> = shown.iter().copied().filter(|i| ids.contains(i)).collect();
    let mut rest: Vec<i64> = shown.iter().copied().filter(|i| !ids.contains(i)).collect();
    let k = rest.iter().position(|&i| i == to).unwrap() + usize::from(first < target);
    rest.splice(k..k, held);
    rest
}

impl Menus {
    /// Another menu, by its key.
    pub fn open(&mut self, key: &str) { self.menu = key.into(); self.table = Table::default() }
    pub fn show(&mut self, ui: &mut Ui, room: i64, live: &Live, ops: &Ops, busy: bool, wants: &mut Vec<Want>) {
        let read = ops.read::<Reply>("navigator", "settings", json!({ "room": room }));
        let Some(s) = read.show(ui, ops, "Reading the menus of this room...") else { return };
        if !s.settings_read { return states::empty(ui, Icon::Warning, "This room did not give its menus", "The controller has no Navigator settings for it yet. Open it once in the Control4 app, or read again.") }
        let locked = crate::look_only(ops);
        if locked { controls::padded(ui, |ui| states::note(ui, Icon::Lock, crate::LOOK_ONLY)); }
        ui.add_enabled_ui(!locked, |ui| self.switches(ui, room, &s, wants));
        if !self.rows.0.as_ref().is_some_and(|r| Arc::ptr_eq(r, &s)) {
            const MAIN: usize = 6;
            let mut rows = Vec::new();
            for (i, m) in s.menus.iter().enumerate() {
                if i == 0 { rows.push(Node::new(-1, 0, "Experience Menus", Icon::None)) }
                if i == MAIN { rows.push(Node::new(-2, 0, "Submenu Filters", Icon::None)) }
                rows.push(Node::new(i as i64 + 1, 1, m.label.clone(), menu_icon(&m.key)).detail(match (m.visible, m.total) { _ if m.unmade => "not yet".to_string(), (_, 0) => "empty".to_string(), (v, t) => format!("{v} of {t}") }).muted(m.visible == 0));
            }
            self.list.open.extend([-1, -2]);
            self.rows = (Some(s.clone()), rows);
        }
        let Some(k) = s.menus.iter().position(|m| m.key == self.menu).or(if s.menus.is_empty() { None } else { Some(0) }) else { return states::empty(ui, Icon::List, "No menus", "This room reports no menus.") };
        self.list.selected = [k as i64 + 1].into();
        let [left, main] = split::columns(ui, "navigator.menus", [Size::Fixed(224.0, 150.0), Size::Rest(320.0)]);
        pane(ui, left, |ui| {
            let out = self.list.view(&self.rows.1).show(ui);
            if out.changed && let Some(m) = self.list.one().and_then(|i| usize::try_from(i - 1).ok()).and_then(|i| s.menus.get(i)) { self.menu = m.key.clone(); self.table = Table::default() }
        });
        pane(ui, main, |ui| self.devices(ui, room, &s.menus[k], if busy { SAVING } else if locked { crate::LOOK_ONLY } else { "" }, wants));
        self.apply(ui, room, live, &s, &s.menus[k], wants);
    }

    fn switches(&mut self, ui: &mut Ui, room: i64, s: &Reply, wants: &mut Vec<Want>) {
        // Next to the remote there is no room for everything: the switches get shorter words.
        let small = ui.available_width() < 660.0;
        controls::toolbar(ui, |ui| {
            for (words, label, field, now) in [("Hide Room in Location Menu", "Hide Room", "room_hidden", s.hidden), ("Hide Room's Thermostat", "Hide Thermostat", "temperature_hidden", s.temp_hidden), ("Show EQ in Navigator", "Show EQ", "eq_hidden", s.eq_hidden)] {
                let Some(hidden) = now else { continue };
                // The same three as on System Design, the same way round: two hide, one shows. What is sent is always "hidden".
                let shows = field == "eq_hidden";
                let mut on = hidden != shows;
                if controls::switch_named(ui, &mut on, if small { label } else { words }, words).on_hover_text(words).clicked() { wants.push(Want::Setting { room, field, label: words, value: on != shows }) }
                ui.add_space(8.0);
            }
        });
    }

    fn devices(&mut self, ui: &mut Ui, room: i64, m: &Menu, stop: &'static str, wants: &mut Vec<Want>) {
        let busy = !stop.is_empty();
        if m.unmade {
            // Asking the room for it would save a list in the project: that is not for a look to do.
            let text = "The controller makes this menu the first time somebody opens it, and saves the order in the project. Touch screens and Composer do that too.";
            if states::offer(ui, menu_icon(&m.key), &format!("{} is not made yet", m.label), text, &[(Icon::Add, if stop == SAVING { "Making it..." } else { "Make This Menu" })]).is_some() {
                if stop == crate::LOOK_ONLY { return kit::toast::info(ui.ctx(), stop) }
                if busy { return }
                 wants.push(Want::MenuMake { room, menu: m.key.clone(), label: m.label.clone() }) }
            return;
        }
        let shown: Vec<i64> = m.devices.iter().filter(|d| !d.hidden).map(|d| d.id).collect();
        let edit = |to: Vec<i64>, hide: Option<i64>| {
            // Named: everything shown before or after, so one change is one full, checkable list.
            let list = |vis: &[i64], other: &[i64]| vis.iter().map(|&i| (i, false)).chain(other.iter().filter(|i| !vis.contains(i)).map(|&i| (i, true))).collect::<Vec<_>>();
            let to: Vec<i64> = to.into_iter().filter(|i| Some(*i) != hide).collect();
            Want::MenuSet(Edit { room, menu: m.key.clone(), label: m.label.clone(), from: list(&shown, &to), to: list(&to, &shown) })
        };
        let picked: Vec<i64> = shown.iter().copied().filter(|i| self.table.selected.contains(i)).collect();
        let (first, last) = (picked.first().and_then(|f| shown.iter().position(|i| i == f)), picked.last().and_then(|f| shown.iter().position(|i| i == f)));
        let step = |up: bool| if up { first.filter(|&f| f > 0).map(|f| moved(&shown, &picked, shown[f - 1])) } else { last.filter(|&l| l + 1 < shown.len()).map(|l| moved(&shown, &picked, shown[l + 1])) };
        let (mut go, mut apply) = (None, false);
        let small = ui.available_width() < 490.0;
        controls::toolbar(ui, |ui| {
            let why = if busy { stop } else if picked.is_empty() { "Select a shown device first" } else { "It is already there" };
            for (up, icon, words) in [(true, Icon::Up, "Up"), (false, Icon::Down, "Down")] {
                let b = controls::button_with(ui, icon, if small { "" } else { words }, Tone::Normal, !busy && step(up).is_some(), why);
                if controls::named(b, words).on_hover_text(words).clicked() { go = step(up) }
            }
            if controls::button_with(ui, Icon::Copy, "Apply To...", Tone::Normal, !busy, stop).on_hover_text("Give other rooms the order and visibility of this menu, or of all menus").clicked() { apply = true }
            if stop == SAVING { states::busy(ui) }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if !small {
                let w = (ui.available_width() - 60.0).clamp(60.0, 200.0);
                controls::search(ui, &mut self.table.filter, "Find a device", w);
                controls::hint(ui, &format!("{} of {}", shown.len(), m.devices.len()));
            });
        });
        if apply { self.applying = Some(Applying { rooms: BTreeSet::new(), all: false, eq: false }) }
        // What is hidden stands below, grey: it is there to be shown again.
        let mut rows: Vec<&Entry> = m.devices.iter().collect();
        rows.sort_by_key(|d| d.hidden);
        let mut flip = None;
        let cols = if small { FEW } else { COLS };
        let out = self.table.view(cols, rows.len(), |r| rows[r].id)
            .text(|r, c| match cols[c].key { "device" => rows[r].name.as_str().into(), "room" => rows[r].room_name.as_deref().unwrap_or("").into(), "kind" => live::kind_words(&rows[r].kind).into(), _ => "".into() })
            .icon(|r| (live::icon(&rows[r].kind, &rows[r].proxy), rows[r].hidden.then(|| kit::colors().faint)))
            .tone(|r| rows[r].hidden.then(|| kit::colors().muted))
            .cell(|ui, r, c| {
                if cols[c].key != "shown" { return false }
                let mut on = !rows[r].hidden;
                ui.add_enabled_ui(!busy, |ui| if controls::switch_named(ui, &mut on, "", &format!("Show {}", rows[r].name)).clicked() { flip = Some((rows[r].id, on)) });
                true
            })
            .drag("media")
            .accept(|h, to| {
                if h.kind != "media" { return Err("Only the devices of this menu can be moved here".into()) }
                if stop == SAVING { return Err("The last change is still being saved".into()) }
                if busy { return Err(stop.into()) }
                if h.ids.iter().any(|i| !shown.contains(i)) { return Err("Show the device first, then give it a place".into()) }
                match to { Some(t) if shown.contains(&t) => Ok(()), _ => Err("Drop it on a device that is shown".into()) }
            })
            .empty("Nothing in this menu yet.").show(ui);
        if let Some((h, Some(to))) = out.dropped() { go = Some(moved(&shown, &h.ids, to)) }
        out.menu(|ui, id| {
            let on = shown.contains(&id);
            if menu::item_with(ui, if on { Icon::Remove } else { Icon::Add }, if on { "Hide" } else { "Show" }, "", None, stop).clicked() { flip = Some((id, !on)) }
            let why = |ok: bool| if busy { stop } else if ok { "" } else { "It is already there, or not shown" };
            if menu::item_with(ui, Icon::Up, "Up", "", None, why(step(true).is_some())).clicked() { go = step(true) }
            if menu::item_with(ui, Icon::Down, "Down", "", None, why(step(false).is_some())).clicked() { go = step(false) }
            // A lighting scene and a menu's own entry (Now Playing, Cameras) are no devices of the project.
            if m.key != "scenes" && !m.devices.iter().any(|d| d.id == id && d.kind == "menu") { menu::separator(ui); if menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { wants.push(Want::System(id)) } }
        });
        if let Some((id, on)) = flip { wants.push(if on { let mut v = shown.clone(); v.push(id); edit(v, None) } else { edit(shown.clone(), Some(id)) }) }
        else if let Some(v) = go && v != shown { wants.push(edit(v, None)) }
    }

    fn apply(&mut self, ui: &mut Ui, room: i64, live: &Live, s: &Reply, m: &Menu, wants: &mut Vec<Want>) {
        let Some(a) = &mut self.applying else { return };
        let a = std::cell::RefCell::new(a);
        let mut done = None;
        let open = dialog::show(ui.ctx(), "Apply To...", 460.0, |ui| {
            let a = &mut **a.borrow_mut();
            ui.label("Give other rooms the same order and visibility. Devices only those rooms have keep their place.");
            ui.add_space(4.0);
            let one = format!("Only {}", m.label);
            controls::segments(ui, &mut a.all, &[(false, one.as_str()), (true, "All menus")]);
            if s.eq_hidden.is_some() { controls::switch(ui, &mut a.eq, "Also Show EQ in Navigator"); }
            ui.add_space(4.0);
            let others: Vec<_> = live.now.rooms.iter().filter(|r| r.id != room).collect();
            if others.is_empty() { controls::hint(ui, "This project has no other rooms."); }
            else {
                let mut all = a.rooms.len() == others.len();
                if controls::switch(ui, &mut all, "All rooms").clicked() { a.rooms = if all { others.iter().map(|r| r.id).collect() } else { BTreeSet::new() } }
                for r in others {
                    let mut on = a.rooms.contains(&r.id);
                    ui.horizontal(|ui| { ui.allocate_space(vec2(10.0, 0.0)); if controls::switch(ui, &mut on, &r.name).clicked() { if on { a.rooms.insert(r.id); } else { a.rooms.remove(&r.id); } } });
                }
            }
        }, |ui| {
            let a = &**a.borrow();
            if controls::button_with(ui, Icon::None, "Apply...", Tone::Primary, !a.rooms.is_empty(), "Pick a room first").clicked() {
                let words = format!("{}{}", if a.all { "all menus".into() } else { format!("the {} menu", m.label) }, if a.eq { " and Show EQ in Navigator" } else { "" });
                done = Some(Apply { from: room, to: a.rooms.iter().copied().collect(), menus: if a.all { None } else { Some(vec![m.key.clone()]) }, words, eq: if a.eq { s.eq_hidden } else { None } });
            }
        });
        if let Some(d) = done { wants.push(Want::Apply(d)); self.applying = None } else if !open { self.applying = None }
    }
}

pub(super) fn menu_icon(key: &str) -> Icon {
    match key { "comfort" => Icon::Thermostat, "lights" => Icon::Light, "listen" => Icon::Music, "security" => Icon::Security, "shades" => Icon::Blinds, "watch" => Icon::Tv, "cameras" => Icon::Camera, "channels" => Icon::Satellite, "scenes" => Icon::Scene, "locks" => Icon::Lock, "movies" => Icon::Film, "music" => Icon::Music, "pools" => Icon::Pool, "stations" => Icon::Tuner, _ => Icon::List }
}

#[cfg(test)]
mod tests {
    use super::moved;
    #[test]
    fn a_device_takes_the_place_it_is_dropped_on() {
        assert_eq!(moved(&[1, 2, 3, 4], &[4], 2), [1, 4, 2, 3]);
        assert_eq!(moved(&[1, 2, 3, 4], &[1], 3), [2, 3, 1, 4]);
        assert_eq!(moved(&[1, 2, 3, 4], &[1, 2], 4), [3, 4, 1, 2]);
        assert_eq!(moved(&[1, 2, 3], &[2], 2), [1, 2, 3]);
    }
}
