//! The remotes on screen, each laid out like the real one: Halo, Halo Touch and SR-260 (Control4's own button guides).
//!
//! A key is a command to the room, which passes it on to what it plays. A short press sends it once;
//! holding a key that can be held sends start, and letting go sends stop. Most keys cannot be read
//! back, and the remote says so: it never claims that a press worked.
mod looks;
mod pages;
use super::{Said, Want, menus::Reply};
use crate::live::Live;
use looks::Kind;
use pages::Page;
use area::{AreaResult, Cx, Loaded, json};
use egui::{CornerRadius, Key as K, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use kit::controls::{self, Tone};
use kit::theme::small;
use kit::{Column, Icon, Table, colors, dialog};
use serde::Deserialize;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Keys { pub keys: Vec<RemoteKey> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct RemoteKey { pub id: String, pub label: String, pub group: String, pub command: String, pub holdable: bool }

/// The Halo remotes of the project. The names on their three buttons, and what these send, are settings of each remote.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Halos { pub remotes: Vec<Halo> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Halo { pub name: String, pub room: Option<i64>, pub room_name: Option<String>, pub buttons: Vec<HaloButton> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct HaloButton { pub name: String, pub key: Option<String> }
impl Halos {
    /// The one of this room, else the first of the project.
    fn of(&self, room: Option<i64>) -> Option<&Halo> { self.remotes.iter().find(|h| h.room.is_some() && h.room == room).or(self.remotes.first()) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Press { pub room: i64, pub key: String, pub label: String, pub action: &'static str }

/// Longer than this is holding, not pressing.
const HOLD: Duration = Duration::from_millis(400);
/// How long the screen says that a key was sent, and what went wrong. An error also stands in the message at the edge of the window.
const SAID: Duration = Duration::from_secs(6);
const WRONG: Duration = Duration::from_secs(12);
/// As much smaller as the words on the keys can take. A window that is lower than that scrolls the last keys.
const SMALLEST: f32 = 0.42;
/// What the screen says about a key, and the room it was for.
#[derive(Debug, PartialEq)]
struct Word { room: i64, ok: bool, text: String, at: Instant }
impl Word { fn left(&self) -> Duration { if self.ok { SAID } else { WRONG }.saturating_sub(self.at.elapsed()) } }
struct Down { room: i64, key: String, label: String, since: Instant, holding: bool, /** It works the list on the screen, so nothing of it goes to the room, also when the list closes under it. */ list: bool }

#[derive(Default)]
pub struct Remote {
    /// Waiting to be sent, one after the other.
    pub queue: VecDeque<Press>,
    down: Option<Down>,
    said: Option<Word>,
    /// A volume key that was pressed: the room, whether up, and the volume before it.
    heard: Option<(i64, bool, i64)>,
    /// The key that was sent last, lit for a moment.
    flash: Option<(String, Instant)>,
    list: Option<Table>,
    /// What the screen of the remote shows.
    page: Page,
    /// The line of the SR-260's list the arrows are on, and whether SELECT was pressed on it.
    line: usize,
    pick: bool,
    /// The room of the frame before.
    room: Option<i64>,
    /// The colour key of the Halo was pressed: 2, 4, 6 and 8 are the coloured keys until one of them is used.
    glow: bool,
    /// The list of all keys was just opened.
    fresh: bool,
}

const KEYBOARD: &[(K, &str)] = &[(K::ArrowUp, "up"), (K::ArrowDown, "down"), (K::ArrowLeft, "left"), (K::ArrowRight, "right"), (K::Enter, "select"), (K::Backspace, "back"), (K::Escape, "cancel"), (K::Plus, "vol_up"), (K::Equals, "vol_up"), (K::Minus, "vol_down"), (K::M, "mute"), (K::PageUp, "page_up"), (K::PageDown, "page_down"), (K::Space, "play"),
    (K::Num0, "0"), (K::Num1, "1"), (K::Num2, "2"), (K::Num3, "3"), (K::Num4, "4"), (K::Num5, "5"), (K::Num6, "6"), (K::Num7, "7"), (K::Num8, "8"), (K::Num9, "9")];

struct Pad<'a> { room: Option<i64>, /** Look only: it shows, and sends nothing. */ locked: bool, keys: &'a [RemoteKey], origin: egui::Pos2, k: f32, kind: Kind, sources: Option<Said<'a>>, /** The menus of the room, once they are read. */ menus: Option<Arc<Reply>>, /** Why there are none. */ no_menus: bool, /** The real Halo this one is drawn after. */ halo: Option<&'a Halo> }
impl Pad<'_> {
    /// A key by its id, with the word this remote has on it. The SR-260's Back sends CANCEL: that is the event a dealer programs on.
    fn find(&self, id: &str) -> Option<RemoteKey> {
        let mut key = self.keys.iter().find(|k| k.id == id)?.clone();
        if self.kind == Kind::Sr260 && id == "cancel" { key.label = "Back".into() }
        if let Some(b) = self.button(id) {
            if !b.name.is_empty() { key.label = b.name.clone() }
            key.command = b.key.as_ref().and_then(|k| self.keys.iter().find(|x| x.id == *k)).map(|k| k.command.clone()).unwrap_or_default();
        }
        Some(key)
    }
    /// The setting of one of the three buttons of the real Halo.
    fn button(&self, id: &str) -> Option<&HaloButton> {
        let i = ["custom_1", "custom_2", "custom_3"].iter().position(|x| *x == id)?;
        self.halo.filter(|_| self.kind == Kind::Halo)?.buttons.get(i)
    }
    /// The key that goes to the room for a key of this remote. `None`: this one sends nothing.
    fn sends(&self, id: &str) -> Option<String> { match self.button(id) { Some(b) => b.key.clone(), None => Some(id.to_string()) } }
}

impl Remote {
    /// What goes out now: the next press, and with it the short presses for the same room that wait right behind it.
    pub fn next(&mut self) -> Option<Vec<Press>> {
        /// As many as the op takes.
        const MANY: usize = 60;
        let first = self.queue.pop_front()?;
        let mut all = vec![first];
        while all.len() < MANY && all[0].action == "pulse" && self.queue.front().is_some_and(|p| p.action == "pulse" && p.room == all[0].room) { all.extend(self.queue.pop_front()) }
        Some(all)
    }
    /// `n`: how many presses went out together; `p` is the last of them.
    pub fn answered(&mut self, p: &Press, n: usize, r: &AreaResult) {
        let (ok, text) = match (r, p.action) {
            (Ok(_), _) if n > 1 => (true, format!("{n} keys sent, {} was the last", p.label)),
            (Err(e), _) => (false, e.message.clone()),
            (Ok(_), "start") => (true, format!("{} held", p.label)),
            (Ok(_), "stop") => (true, format!("{} let go", p.label)),
            (Ok(_), _) => (true, format!("{} sent", p.label)),
        };
        self.say(p.room, ok, text);
    }
    fn say(&mut self, room: i64, ok: bool, text: String) { self.said = Some(Word { room, ok, text, at: Instant::now() }) }
    /// After "Vol +" a lower number: what the room plays through counted from a level of its own. The number is right,
    /// so the remote says where it comes from. Without this it looks like the key did the opposite.
    fn listen(&mut self, live: &Live) {
        let Some((room, up, was)) = self.heard else { return };
        let Some(now) = live.room(room).and_then(|r| r.av.level()).filter(|&n| n != was) else { return };
        self.heard = None;
        if (now < was) == up { self.say(room, true, format!("Was {was}; its volume device says {now}")) }
    }
    fn press(&mut self, room: i64, key: &str, label: &str, action: &'static str, wants: &mut Vec<Want>) {
        self.flash = Some((key.into(), Instant::now()));
        wants.push(Want::Key(Press { room, key: key.into(), label: label.into(), action }));
    }

    /// The SR-260 shows a list: there the arrows and SELECT work the list, as its guide says, and send nothing.
    fn in_list(&self, kind: Kind) -> bool { kind == Kind::Sr260 && self.page != Page::Home }
    /// A key of the drawn remote or of the keyboard.
    fn stroke(&mut self, pad: &Pad, key: &RemoteKey, action: &'static str, wants: &mut Vec<Want>) {
        if self.lists(pad.kind, &key.id) {
            self.flash = Some((key.id.clone(), Instant::now()));
            match key.id.as_str() { "up" => self.line = self.line.saturating_sub(1), "down" => self.line += 1, _ => self.pick = true }
        } else if let Some(room) = pad.room.filter(|_| !pad.locked) {
            match pad.sends(&key.id) {
                Some(id) => self.press(room, &id, &key.label, action, wants),
                None => self.say(room, true, format!("{} sends nothing to the room", key.label)),
            }
            self.flash = Some((key.id.clone(), Instant::now()));
        }
    }
    /// This key works the list on the screen: also without a room and on a look only system, since nothing is sent.
    fn lists(&self, kind: Kind, key: &str) -> bool { self.in_list(kind) && matches!(key, "up" | "down" | "select") }
    fn turn(&mut self, page: Page) { self.page = page; self.line = 0; self.pick = false }

    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, live: &Live, room: Option<i64>, sources: Option<Said>, keys: Loaded<Keys>, cx: &mut Cx, wants: &mut Vec<Want>) {
        let mut kind = match cx.settings.get("navigator.remote").and_then(|v| v.as_str()) { Some("halo") => Kind::Halo, Some("halo_touch") => Kind::Touch, _ => Kind::Sr260 };
        controls::pane_title(ui, "Remote", |ui| {
            if controls::icon_button(ui, Icon::Close, "Close the remote (F8 brings it back)").clicked() { cx.settings.set("navigator.no_remote", true) }
            if controls::icon_button(ui, Icon::List, "All keys and their commands").clicked() { self.list = Some(Table::default()); self.fresh = true }
            if controls::segments(ui, &mut kind, &[(Kind::Halo, "Halo"), (Kind::Touch, "Touch"), (Kind::Sr260, "SR-260")]) { cx.settings.set("navigator.remote", match kind { Kind::Halo => "halo", Kind::Touch => "halo_touch", Kind::Sr260 => "sr260" }) }
        });
        let Some(all) = keys.show(ui, cx.ops, "Reading the keys...") else { return };
        self.listen(live);
        // What was said belongs to the room it was for, and a menu to the room that has it.
        if self.room != room { self.room = room; if matches!(self.page, Page::Menu(_)) { self.turn(Page::Home) } }
        if let Some(w) = &self.said { if Some(w.room) != room || w.left().is_zero() { self.said = None } else { ui.ctx().request_repaint_after(w.left()) } }
        // Let go somewhere else, or another room was picked while holding.
        let released = !ui.input(|i| i.pointer.primary_down());
        if let Some(d) = &self.down && (d.room != room.unwrap_or(0) || released && d.holding) && let Some(d) = self.down.take() && d.holding && !d.list { self.press(d.room, &d.key, &d.label, "stop", wants) }

        let tall = ui.available_height();
        kit::scroll(ui, "remote", |ui| {
            let c = colors();
            let (w, h) = kind.size();
            // The whole remote is in sight; what is said about it stands below. Never so small that its words cannot be read: then it scrolls.
            let k = ((ui.available_width() - 14.0) / w).min(((tall - 12.0) / (h + looks::HEAD)).max(SMALLEST));
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), (h + looks::HEAD) * k + 74.0), Sense::hover());
            let body = Rect::from_min_size(pos2(area.center().x - w * k / 2.0, area.top() + looks::HEAD * k), vec2(w, h) * k);
            let me = ui.scope_id().with("remote");
            let back = ui.interact(body, me, Sense::click());
            back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, "Remote body"));
            if back.clicked() { back.request_focus() }
            let locked = crate::look_only(cx.ops);
            // The room's menus are only read for a screen that lists them.
            let menus = room.filter(|_| kind != Kind::Sr260 || self.page != Page::Home).map(|id| cx.ops.read::<Reply>("navigator", "settings", json!({ "room": id })));
            let no_menus = menus.as_ref().is_some_and(|m| m.error.is_some() || m.value.as_ref().is_some_and(|v| !v.settings_read));
            let halos = (kind == Kind::Halo).then(|| cx.ops.read::<Halos>("navigator", "halos", json!({})).value).flatten();
            let halo = halos.as_ref().and_then(|h| h.of(room));
            let pad = Pad { room, locked, keys: &all.keys, origin: body.min, k, kind, sources, menus: menus.and_then(|m| m.value).filter(|m| m.settings_read), no_menus, halo };
            self.draw(ui, live, &pad, wants);
            // A click on one of its keys is a click on the remote too: the keyboard goes on working it.
            if ui.input(|i| i.pointer.primary_clicked()) && ui.rect_contains_pointer(body) { back.request_focus() }
            if back.has_focus() { ui.painter().rect_stroke(body.expand(3.0), CornerRadius::same(12), Stroke::new(2.0, c.focus), StrokeKind::Outside); }
            if back.has_focus() { self.keyboard(ui, me, &pad, wants) }
            if let Some(p) = wants.iter().rev().find_map(|w| match w { Want::Key(p) if matches!(p.key.as_str(), "vol_up" | "vol_down") && p.action != "stop" => Some(p), _ => None }) { self.heard = live.room(p.room).and_then(|r| r.av.level()).map(|v| (p.room, p.key == "vol_up", v)) }
            let help = if locked { crate::LOOK_ONLY } else if room.is_none() { "Select a room to use the remote." } else { "Click the remote to use the keyboard: arrows, Enter, Backspace, digits, + and -, M, Space, Page Up and Page Down. Shift with Page Up or Page Down changes the channel. Keys other than volume and mute cannot be read back." };
            let g = ui.painter().layout(help.into(), small(), c.muted, area.width() - 20.0);
            ui.painter().galley(pos2(area.left() + 10.0, body.bottom() + 10.0), g, c.muted);
        });
        self.all_keys(ui, room.filter(|_| !crate::look_only(cx.ops)), &all.keys, wants);
        if let Some((_, at)) = &self.flash { if at.elapsed() > Duration::from_millis(180) { self.flash = None } else { ui.ctx().request_repaint_after(Duration::from_millis(60)) } }
    }

    /// What a digit of the Halo is after its colour key.
    fn colour(&self, kind: Kind, digit: &str) -> Option<&'static str> {
        if !self.glow || kind == Kind::Sr260 { return None }
        match digit { "2" => Some("green"), "4" => Some("red"), "6" => Some("blue"), "8" => Some("yellow"), _ => None }
    }
    fn keyboard(&mut self, ui: &mut Ui, me: egui::Id, pad: &Pad, wants: &mut Vec<Want>) {
        // The arrows belong to the remote while it has the focus. The lock alone comes one frame late (it is only taken from a
        // widget that had the focus in the frame before), so an arrow right after the click walked the focus to the switch
        // above, and Enter then changed the remote instead of pressing OK. So the step itself is called off as well.
        ui.memory_mut(|m| { m.set_focus_lock_filter(me, egui::EventFilter { vertical_arrows: true, horizontal_arrows: true, escape: true, ..Default::default() }); m.move_focus(egui::FocusDirection::None) });
        for (k, id) in KEYBOARD {
            // Consumed, so the page does not use the same key for something else.
            let shift = ui.input(|i| i.modifiers.shift_only());
            let id = match (*id, shift) { ("page_up", true) => "ch_up", ("page_down", true) => "ch_down", ("back", _) if pad.kind == Kind::Sr260 => "cancel", (id, _) => self.colour(pad.kind, id).unwrap_or(id) };
            let page = matches!(k, K::PageUp | K::PageDown) && shift;
            let hit = ui.input_mut(|i| if !page && i.modifiers.any() && *k != K::Plus && *k != K::Equals { false } else if i.modifiers.command || i.modifiers.alt { false } else { let n = i.count_and_consume_key(i.modifiers, *k); n > 0 });
            if hit && let Some(key) = pad.find(id) { self.stroke(pad, &key, "pulse", wants); self.glow = false; ui.ctx().request_repaint() }
        }
    }

    /// Press, hold, let go.
    fn hands(&mut self, resp: &Response, pad: &Pad, key: &RemoteKey, wants: &mut Vec<Want>) {
        if resp.is_pointer_button_down_on() {
            match &mut self.down {
                Some(d) if d.key == key.id => if key.holdable && !d.list && !d.holding && d.since.elapsed() >= HOLD { d.holding = true; self.stroke(pad, key, "start", wants) },
                _ => { let list = self.lists(pad.kind, &key.id); self.down = Some(Down { room: pad.room.unwrap_or(0), key: key.id.clone(), label: key.label.clone(), since: Instant::now(), holding: false, list }) }
            }
            if key.holdable && self.down.as_ref().is_some_and(|d| !d.holding && !d.list) { resp.ctx.request_repaint_after(Duration::from_millis(40)) }
            return;
        }
        let was = self.down.take_if(|d| d.key == key.id);
        // `clicked` misses long presses, so a key that was down under the pointer counts too.
        match was {
            Some(d) if d.holding => self.stroke(pad, key, "stop", wants),
            Some(_) if resp.clicked() || resp.contains_pointer() => self.stroke(pad, key, "pulse", wants),
            None if resp.clicked() => self.stroke(pad, key, "pulse", wants),
            _ => {}
        }
    }

    /// Every key the room knows, also the ones that are on no remote.
    fn all_keys(&mut self, ui: &mut Ui, room: Option<i64>, keys: &[RemoteKey], wants: &mut Vec<Want>) {
        let Some(mut t) = self.list.take() else { return };
        const COLS: &[Column] = &[Column::new("key", "Key", 170.0).grow(), Column::new("part", "Group", 124.0), Column::new("command", "Command", 170.0), Column::new("send", "", 74.0).unsorted()];
        let said = self.said.as_ref().map(|w| w.text.clone());
        let open = dialog::show(ui.ctx(), "All keys", 620.0, |ui| {
            controls::hint(ui, "What each key sends to the room. The controller accepts every key; only volume and mute report back.");
            let find = controls::search(ui, &mut t.filter, "Find a key", 0.0);
            if std::mem::take(&mut self.fresh) { find.request_focus() }
            let h = 380.0;
            let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
            ui.allocate_rect(r, Sense::hover());
            kit::pane(ui, r, |ui| t.view(COLS, keys.len(), |r| r as i64).single()
                .text(|r, c| match c { 0 => keys[r].label.as_str().into(), 1 => keys[r].group.as_str().into(), 2 => keys[r].command.as_str().into(), _ => "".into() })
                .cell(|ui, r, c| {
                    if c != 3 { return false }
                    let b = controls::button_with(ui, Icon::None, "Send", Tone::Quiet, room.is_some(), "Select a room first. A look only system takes no keys");
                    let b = controls::named(b, &format!("Send {}", keys[r].label));
                    if b.clicked() && let Some(room) = room { self.press(room, &keys[r].id, &keys[r].label, "pulse", wants) }
                    true
                }).show(ui));
        }, |ui| if let Some(s) = &said { controls::hint(ui, s); });
        if open { self.list = Some(t) }
    }
}

pub(super) fn select(room: i64, device: i64, watch: bool) -> Want { Want::Do { op: "select", args: json!({ "room": room, "device": device, "kind": if watch { "watch" } else { "listen" } }), on: room, done: String::new() } }
#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{Av, Room};
    #[test]
    fn a_volume_that_went_the_other_way_is_explained() {
        let at = |v: i64| { let mut l = Live::default(); let r = crate::live::Rooms { rooms: vec![Room { id: 5, av: Av { selected: Some(9), volume: Some(v), ..Av::default() }, ..Room::default() }], ..Default::default() }; l.take(&std::sync::Arc::new(r)); l };
        let mut r = Remote { heard: Some((5, true, 30)), ..Remote::default() };
        r.listen(&at(30));
        assert!(r.said.is_none() && r.heard.is_some(), "nothing yet");
        r.listen(&at(26));
        assert_eq!(r.said.map(|w| (w.room, w.ok, w.text)), Some((5, true, "Was 30; its volume device says 26".into())));
        let mut r = Remote { heard: Some((5, true, 30)), ..Remote::default() };
        r.listen(&at(32));
        assert!(r.said.is_none() && r.heard.is_none());
    }
}
