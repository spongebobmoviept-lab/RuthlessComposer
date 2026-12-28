//! The larger tabs of an item: its devices, a room's Navigator menus, buttons, light presets,
//! programming, Lua and the driver's documentation.
use crate::data::*;
use crate::detail::{Edit, Want};
use area::{Cx, Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use egui::{RichText, Ui, vec2};
use kit::code::Lang;
use kit::theme::{mono, parse_hex, small, to_hex};
use kit::{Column, Held, Icon, Node, Place, Table, Tone, Tree, colors, controls, pickers, sizes, split, states};

/// The menus of a room that stand on the first screen of a touch screen; the others are parts of them.
const EXPERIENCE: [&str; 6] = ["Comfort", "Lights", "Listen", "Security", "Shades", "Watch"];
/// What a room can play, as Composer lists it.
const SOURCES: &[kit::Column] = &[kit::Column::new("name", "Device", 160.0).grow(), kit::Column::new("room", "Room", 110.0), kit::Column::new("kind", "Device Type", 150.0), kit::Column::new("how", "Connection", 180.0), kit::Column::new("sound", "Audio Path", 90.0)];
/// The same in a small window. Other keys: a table keeps the widths it has for a key.
const SMALL_SOURCES: &[kit::Column] = &[kit::Column::new("s.name", "Device", 140.0).grow(), kit::Column::new("s.room", "Room", 95.0), kit::Column::new("s.kind", "Device Type", 90.0), kit::Column::new("s.how", "Connection", 90.0), kit::Column::new("s.sound", "Audio", 62.0)];
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Plays { watch: Vec<Source>, listen: Vec<Source> }
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
struct Source { /** Whether its sound comes to this room too. Only told of video sources. */ audio_path: Option<bool>, id: i64, name: String, room: Option<String>, kind: Option<String>, connection_label: String }

#[derive(Default)]
pub struct Pages {
    list: Table, reveal: bool, menu: Option<usize>, entries: Tree,
    /// What a room can watch and listen to.
    sources: [Table; 2],
    /// The order a menu had on screen when something in it was hidden or shown: the controller puts what is hidden
    /// last, and the next click would hit another row. Room, menu, its entries.
    still: Option<(i64, String, Vec<i64>)>,
    /// The menu another page asked for, by its name, until the menus are read.
    pub ask_menu: Option<String>,
    /// The menu whose rooms are shown, of a device that can stand in several.
    shown: String,
    code: String, pub output: Option<Result<String, String>>,
    /// Lua Output: what was cleared away (up to this line), and what stood there when it was paused.
    cleared: (i64, u64), paused: Option<(i64, Vec<PrintedLine>)>,
    guides: ui_docs::DeviceGuides,
    /// A level that is being dragged, until the controller reports it.
    level: Option<Level>,
    /// The switches of lights that were just switched: they show what was asked until the light reports it.
    waits: kit::Waits<i64, bool>,
    /// What the controller said about variables since the list of lights was read.
    news: News,
    /// The same for the one light at the top of its page.
    one: News,
}
/// `sent`: when it was let go. From then on the controller has a moment to report it.
struct Level { id: i64, to: i64, sent: Option<Instant> }
/// A light that moves slowly reports where it is on its way: that long the level that was asked for stays.
const TRAVEL: Duration = Duration::from_secs(4);
/// The switch and the slider of a light.
fn work(ui: &mut Ui, held: &mut Option<Level>, waits: &mut kit::Waits<i64, bool>, id: i64, name: &str, on: Option<bool>, level: Option<i64>) -> Option<Want> {
    let mut want = None;
    if let Some(is) = waits.switch(ui, id, on.unwrap_or(false), "", &format!("{name} on")) { want = Some(Want::Do("light_command", json!({ "id": id, "command": if is { "ON" } else { "OFF" } }), format!("{name} switched {}", if is { "on" } else { "off" }))) }
    if let Some(now) = level {
        let mut v = held.as_ref().filter(|h| h.id == id).map_or(now, |h| h.to);
        // In a narrow column the slider gives way, so that the number stays whole.
        let number = ui.painter().layout_no_wrap("100%".into(), kit::theme::body(), colors().text).size().x + 2.0 * ui.spacing().item_spacing.x;
        let s = controls::named(slider(ui, &mut v, (ui.available_width() - number).clamp(30.0, 80.0), false), &format!("{name} level"));
        if s.changed() { *held = Some(Level { id, to: v, sent: None }) }
        if s.drag_stopped() || s.changed() && !s.dragged() { want = Some(Want::Do("light_command", json!({ "id": id, "command": "SET_LEVEL", "level": v }), format!("{name} set to {v}%"))) }
        if !s.dragged() && let Some(h) = held.as_mut().filter(|h| h.id == id) {
            let left = TRAVEL.saturating_sub(h.sent.get_or_insert_with(Instant::now).elapsed());
            if now == v || left.is_zero() { *held = None } else { ui.ctx().request_repaint_after(left) }
        }
        controls::hint(ui, &format!("{v}%"));
    }
    want
}
struct Line { id: i64, name: String, room: String, driver: String, icon: Icon, light: bool, on: Option<bool>, level: Option<i64>, now: String }

/// The newest value of each variable that the last list of lights has in it.
#[derive(Default)]
struct News { list: Option<std::sync::Arc<ListReply>>, said: HashMap<String, (String, Instant)> }
impl News {
    /// A new list was read. What came while it was read can be newer than the list, so it stays on top for a while.
    fn take(&mut self, r: &std::sync::Arc<ListReply>) {
        if self.list.as_ref().is_some_and(|l| std::sync::Arc::ptr_eq(l, r)) { return }
        self.list = Some(r.clone());
        self.said.retain(|_, s| s.1.elapsed() < Duration::from_secs(20));
    }
    fn hear(&mut self, e: &area::LiveEvent) {
        let text = |k: &str| match &e.data[k] { Value::String(s) => Some(s.trim().to_string()), Value::Number(n) => Some(n.to_string()), _ => None };
        let (Some(d), Some(v), Some(value)) = (text("iddevice"), text("idvariable"), text("value")) else { return };
        let key = format!("{d}:{v}");
        if self.list.as_ref().is_some_and(|l| l.watch.contains_key(&key)) { self.said.insert(key, (value, Instant::now())); }
    }
    /// Whether a light is on, and its level, as last heard.
    fn now(&self, d: &ListDevice) -> (Option<bool>, Option<i64>) {
        let (mut on, mut level) = (d.on, d.level);
        for (key, (value, _)) in &self.said {
            let Some(f) = self.list.as_ref().and_then(|l| l.watch.get(key)).filter(|f| f.id == d.id) else { continue };
            if f.field == "on" { on = Some(matches!(value.as_str(), "1" | "True" | "true")) } else if let Ok(n) = value.parse::<f64>() { level = Some(n.round() as i64) }
        }
        (on, level)
    }
}

impl Pages {
    pub fn heard(&mut self, e: &area::LiveEvent) { self.news.hear(e); self.one.hear(e) }
    /// The state of one light, to be worked where its name stands.
    pub fn light(&mut self, ui: &mut Ui, cx: &Cx, id: i64, name: &str) -> Option<Want> {
        let r = cx.ops.read::<ListReply>("system", "light", json!({ "id": id })).value?;
        self.one.take(&r);
        let d = r.rooms.iter().flat_map(|r| &r.devices).find(|d| d.id == id && (d.on.is_some() || d.level.is_some()))?;
        let (on, level) = self.one.now(d);
        work(ui, &mut self.level, &mut self.waits, d.id, name, on, level)
    }
    /// The light answered. One that did not do it is shown as it is, and not as it was asked to be.
    pub fn level_was(&mut self, id: i64, done: bool) { if !done { self.level = None; self.waits.drop(&id) } }
    pub fn reset(&mut self) { self.output = None; self.level = None; self.waits.clear(); self.entries.selected.clear(); self.still = None }

    /// Every device in it, with its room; lights can be worked from here (Composer's List View).
    /// The device that is selected in the list, while it is in it.
    pub fn picked(&self) -> Option<(i64, String)> { let id = self.list.one()?; self.news.list.as_ref()?.rooms.iter().flat_map(|r| &r.devices).find(|d| d.id == id).map(|d| (id, d.name.clone())) }
    /// Bring the chosen line into sight: the list became shorter.
    pub fn reveal(&mut self) { self.reveal = true }
    /// `now`: how a device is, in a few words, for those that are no light.
    pub fn devices(&mut self, ui: &mut Ui, cx: &mut Cx, place: i64, now: &dyn Fn(i64) -> Option<String>) -> Option<Want> {
        const WIDE: &[Column] = &[Column::new("name", "Device", 220.0).grow(), Column::new("room", "Room", 150.0), Column::new("driver", "Driver", 170.0), Column::new("level", "Now", 190.0)];
        // In a small window the driver is told when the pointer rests on the line: the names need the room.
        const SMALL: &[Column] = &[Column::new("name", "Device", 150.0).grow(), Column::new("room", "Room", 115.0), Column::new("level", "Now", 180.0)];
        let tight = ui.available_width() < 700.0;
        let cols = if tight { SMALL } else { WIDE };
        let last = cols.len() - 1;
        let look = crate::look_only(cx);
        let reply = cx.ops.read::<ListReply>("system", "list_view", json!({ "id": place })).show(ui, cx.ops, "Reading the devices...")?;
        self.news.take(&reply);
        let news = &self.news;
        let lines: Vec<Line> = reply.rooms.iter().flat_map(|r| r.devices.iter().map(|d| (d, news.now(d))).map(|(d, (on, level))| Line { id: d.id, name: d.name.clone(), room: r.name.clone(), driver: d.driver.clone(), icon: Icon::named(&d.icon), light: d.icon == "light" && (level.is_some() || on.is_some()), on, level, now: now(d.id).unwrap_or_default() })).collect();
        controls::toolbar(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The levels follow what the controller reports.
                if reply.watch.is_empty() || !cx.ops.is_connected() {
                    if lines.iter().any(|l| l.light) { if controls::link(ui, "Refresh").clicked() { cx.ops.refresh("system/list_view") } controls::hint(ui, "Not live"); }
                } else { ui.label(RichText::new("Live").font(small()).color(colors().ok)).on_hover_text("The lights are shown as they are now"); }
                controls::hint(ui, &match lines.len() { 1 => "1 device".into(), n => format!("{n} devices") });
                controls::search(ui, &mut self.list.filter, "Filter the devices", 0.0);
            });
        });
        let mut want = None;
        let (level, waits) = (&mut self.level, &mut self.waits);
        let out = self.list.view(cols, lines.len(), |r| lines[r].id).empty("There are no devices in it")
            .text(|r, c| match c { 0 => lines[r].name.as_str().into(), 1 => lines[r].room.as_str().into(), 2 if !tight => lines[r].driver.as_str().into(), _ => if lines[r].light { lines[r].level.map(|l| format!("{l}%")).unwrap_or_default().into() } else { lines[r].now.as_str().into() } })
            .find(|r| { let l = &lines[r]; format!("{} {} {}", l.name, l.room, l.driver).into() })
            .tip(|r| if tight { format!("Driver: {}", lines[r].driver) } else { String::new() })
            .icon(|r| (lines[r].icon, None))
            .cell(|ui, r, c| {
                let l = &lines[r];
                if c != last || !l.light { return false }
                if look { ui.disable() }
                if let Some(w) = work(ui, level, waits, l.id, &l.name, l.on, l.level) { want = Some(w) }
                true
            }).show(ui);
        if std::mem::take(&mut self.reveal) && let Some(n) = self.list.one().and_then(|id| self.list.shown().iter().position(|&r| lines[r].id == id)) { self.list.rows.reveal(n); ui.ctx().request_repaint() }
        if let Some(id) = out.activated { want = Some(Want::Control(id)) }
        out.menu(|ui, id| {
            if kit::menu::item(ui, Icon::Remote, "Control...", "").clicked() { want = Some(Want::Control(id)) }
            if kit::menu::item(ui, Icon::Jump, "Go to the device", "").clicked() { want = Some(Want::Open(id)) }
        });
        want
    }

    /// Composer's "Audio Video Devices" of a room: what it can watch and listen to, and what it plays
    /// through. All of it follows from the connections, so it is read here and changed there.
    pub fn av(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) -> Option<Want> {
        let points = cx.ops.read::<RoomPoints>("connections", "bindings", json!({ "id": item.id, "parts": false })).show(ui, cx.ops, "Reading what the room plays through...")?;
        let menus = cx.ops.read::<Menus>("system", "room_menus", json!({ "id": item.id, "menus": ["Watch", "Listen"] }));
        let plays = cx.ops.read::<Plays>("media", "room", json!({ "id": item.id })).value;
        let sources = &mut self.sources;
        let mut want = None;
        kit::scroll(ui, "room av", |ui| controls::padded(ui, |ui| {
            controls::hint(ui, "A device is listed here as soon as it is connected to this room. To change the order or to hide one, use the Navigator tab.");
            // What the room plays through: its end-points and what sets its volume, video first.
            for (group, menu, title) in [("Video", "Watch", "Available Video Sources"), ("Audio", "Listen", "Available Audio Sources")] {
                if let Some(p) = &plays {
                    let (n, all) = if group == "Video" { (0, &p.watch) } else { (1, &p.listen) };
                    let hidden = |id: i64| menus.value.as_ref().is_some_and(|m| m.menus.iter().filter(|x| x.menu == menu).flat_map(|x| &x.devices).any(|d| d.id == id && d.hidden));
                    controls::heading(ui, &format!("{title} ({})", all.len()));
                    // As high as its rows: the page scrolls, not the list.
                    let high = if all.is_empty() { sizes().row * 4.0 } else { (sizes().row + 1.0) * (all.len() + 1) as f32 + 12.0 };
                    let out = ui.allocate_ui(vec2(ui.available_width(), high), |ui| { ui.set_min_height(high); ui.push_id(menu, |ui| sources[n].view(&(if ui.available_width() < 690.0 { SMALL_SOURCES } else { SOURCES })[..if n == 0 { 5 } else { 4 }], all.len(), |r| all[r].id).single()
                        .text(|r, c| { let d = &all[r]; match c { 0 if hidden(d.id) => format!("{} (hidden in this room)", d.name).into(), 0 => d.name.as_str().into(), 1 => d.room.as_deref().unwrap_or("").into(), 2 => d.kind.as_deref().unwrap_or("").into(), 3 => d.connection_label.as_str().into(), _ => match d.audio_path { Some(true) => "Yes", Some(false) => "None", None => "" }.into() } })
                        .tone(|r| hidden(all[r].id).then(|| colors().faint))
                        .empty("None. Nothing that plays is connected to this room.").show(ui)).inner }).inner;
                    if let Some(id) = out.activated { want = Some(Want::Control(id)) }
                    out.menu(|ui, id| if kit::menu::item(ui, Icon::Jump, "Go to the device", "").clicked() { want = Some(Want::Open(id)) });
                } else { controls::heading(ui, title); match (&menus.value, &menus.error) {
                    (Some(m), _) => {
                        // The entries that every room has by itself (Now Playing) are in no room: they are no devices.
                        let all: Vec<&Entry> = m.menus.iter().filter(|x| x.menu == menu).flat_map(|x| &x.devices).filter(|d| d.room.as_ref().is_some_and(|r| !r.is_empty())).collect();
                        if all.is_empty() { controls::hint(ui, "None. Nothing that plays is connected to this room."); }
                        for d in all { ui.horizontal(|ui| {
                            Icon::named(&d.icon).show(ui);
                            if controls::link(ui, &d.name).on_hover_text("Go to it").clicked() { want = Some(Want::Open(d.id)) }
                            controls::hint(ui, &format!("{}{}", d.room.as_deref().unwrap_or(""), if d.hidden { ", hidden in this room" } else { "" }));
                        }); }
                    }
                    (None, Some(e)) => { controls::hint(ui, &format!("Could not be read: {}", e.message)); }
                    _ => states::busy(ui),
                } }
                ui.add_space(4.0);
                // A source goes into what the room plays through. Without that, this comes first.
                let class = if group == "Video" { "VIDEO_SELECTION" } else { "AUDIO_SELECTION" };
                if let Some(end) = points.points.iter().find(|p| p.class_label == class && p.name.starts_with(group) && !p.name.starts_with("Additional")) {
                    let button = format!("Connect {} source...", if group == "Video" { "a video" } else { "an audio" });
                    match end.bound.first() {
                        Some(b) => {
                            let open = connecting().with(("source", group));
                            let on = ui.data(|d| d.get_temp::<i64>(open)) == Some(b.device_id);
                            if !on && controls::button_with(ui, Icon::Connect, &button, Tone::Normal, !crate::look_only(cx), crate::LOOK_ONLY).on_hover_text(format!("To one of the free inputs of {}", b.device_name)).clicked() { ui.data_mut(|d| { d.insert_temp(open, b.device_id); }) }
                            if on && let Some(w) = source(ui, cx, b, group == "Video", open) { want = Some(w) }
                        }
                        None => if controls::button_with(ui, Icon::Connect, &button, Tone::Normal, !crate::look_only(cx), crate::LOOK_ONLY).on_hover_text(format!("First choose what {} in this room", if group == "Video" { "shows the picture" } else { "plays the sound" })).clicked() { begin(ui, (end.device_id, end.binding_id)) },
                    }
                }
                let mut of: Vec<&RoomPoint> = points.points.iter().filter(|p| matches!(p.class_label.as_str(), "VIDEO_SELECTION" | "AUDIO_SELECTION" | "AUDIO_VOLUME") && (p.name.starts_with("Video") || p.name.starts_with("Additional Video")) == (group == "Video")).collect();
                // Where it plays first, then what sets its volume.
                of.sort_by_key(|p| (p.name.contains("Volume"), p.name.starts_with("Additional"), p.name.clone()));
                for p in of { controls::row(ui, &p.name, |ui| if let Some(w) = link(ui, cx, p, &p.name, Ends::Room, &item.name) { want = Some(w) }); }
                ui.add_space(8.0);
            }
        }));
        want
    }

    /// A room's menus: drag to put them in order, the eye hides.
    pub fn menus(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, busy: bool) -> Option<Want> {
        let reply = cx.ops.read::<Menus>("system", "room_menus", json!({ "id": item.id })).show(ui, cx.ops, "Reading the menus...")?;
        // On a system that is marked look only nothing here can be pressed that would change it.
        let look = crate::look_only(cx);
        let busy = busy || look;
        if reply.menus.is_empty() { states::empty(ui, Icon::Menu, "No menus", "This room stores no Navigator menus."); return None }
        let mut want = None;
        if let Some(i) = self.ask_menu.take().and_then(|n| reply.menus.iter().position(|m| m.menu.eq_ignore_ascii_case(&n))) { self.menu = Some(i); self.entries.selected.clear() }
        let at = self.menu.or_else(|| reply.menus.iter().position(|m| m.menu == "Watch")).unwrap_or(0).min(reply.menus.len() - 1);
        let [left, right] = split::columns(ui, "system.menus", [kit::Size::Fixed(235.0, 176.0), kit::Size::Rest(200.0)]);
        kit::pane(ui, left, |ui| kit::scroll(ui, "menus", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, m) in reply.menus.iter().enumerate() {
                // Composer's two groups, over the first menu of each.
                let group = |m: &Menu| if EXPERIENCE.contains(&m.menu.as_str()) { "Experience Menus" } else { "Submenu Filters" };
                if i == 0 || group(m) != group(&reply.menus[i - 1]) { ui.horizontal(|ui| { ui.add_space(8.0); controls::heading(ui, group(m)) }); }
                let (c, z) = (colors(), sizes());
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), z.row + 3.0), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, i == at, &m.menu));
                if i == at { ui.painter().rect_filled(r, 0, c.select_idle); } else if resp.hovered() { ui.painter().rect_filled(r, 0, c.row_hover); }
                let icon = Icon::named(&m.icon);
                icon.paint(ui.painter(), r.left_center() + vec2(18.0, 0.0), z.icon, if m.visible > 0 { icon.hue() } else { c.faint });
                let count = ui.painter().text(r.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, format!("{} of {}", m.visible, m.devices.len()), small(), c.faint);
                let name = controls::shortened(ui, &m.menu, kit::theme::body(), count.left() - r.left() - 38.0);
                ui.painter().text(r.left_center() + vec2(34.0, 0.0), egui::Align2::LEFT_CENTER, &name, kit::theme::body(), if m.visible > 0 { c.text } else { c.muted });
                let resp = if name == m.menu { resp } else { resp.on_hover_text(&m.menu) };
                if resp.clicked() { self.menu = Some(i); self.entries.selected.clear() }
            }
        }));
        kit::pane(ui, right, |ui| {
            let mut m = reply.menus[at].clone();
            let same = self.still.as_ref().is_some_and(|(room, menu, ids)| *room == item.id && *menu == m.menu && ids.len() == m.devices.len() && m.devices.iter().all(|e| ids.contains(&e.id)));
            if same { let ids = self.still.as_ref().map_or(&[][..], |s| &s.2); m.devices.sort_by_key(|e| ids.iter().position(|i| *i == e.id)) } else { self.still = None }
            let m = &m;
            let send = |all: &[Entry]| json!({ "id": item.id, "menu": m.menu, "devices": all.iter().map(|e| json!({ "id": e.id, "hidden": e.hidden })).collect::<Vec<_>>() });
            let edit = |all: Vec<Entry>| Some(Want::Edit(Edit { op: "set_room_menu", key: "menu".into(), label: format!("{} menu", m.menu), args: send(&all) }));
            let sel: Vec<i64> = m.devices.iter().filter(|e| self.entries.selected.contains(&e.id)).map(|e| e.id).collect();
            let hidden = |of: &[i64], on: bool| -> Vec<Entry> { m.devices.iter().map(|e| Entry { hidden: if of.contains(&e.id) { on } else { e.hidden }, ..e.clone() }).collect() };
            let mut stay = false;
            controls::toolbar(ui, |ui| {
                let some = !sel.is_empty() && !busy;
                let why = if look { crate::LOOK_ONLY } else if busy { "Saving" } else { "Select something in the list first" };
                if controls::button_with(ui, Icon::Eye, "Show", controls::Tone::Quiet, some, why).clicked() { want = edit(hidden(&sel, false)); stay = true }
                if controls::button_with(ui, Icon::Hidden, "Hide", controls::Tone::Quiet, some, why).clicked() { want = edit(hidden(&sel, true)); stay = true }
                // The two arrows stay side by side.
                controls::keep_whole(ui, 2.0 * sizes().control + 5.0);
                ui.horizontal(|ui| for (up, icon, tip) in [(true, Icon::Up, "Up"), (false, Icon::Down, "Down")] {
                    let to = shift(&m.devices, &sel, up);
                    ui.add_enabled_ui(to.is_some() && !busy, |ui| if controls::icon_button(ui, icon, tip).clicked() && let Some(all) = to { want = edit(all) });
                });
                if busy && !look { states::busy(ui) } else { ui.skip_ahead_auto_ids(1) }
            });
            // The search stands on a second line: beside all the buttons its words were cut off.
            // In a narrow page the search has a line of its own: beside the button nothing of its words is left.
            let narrow = ui.available_width() < 280.0;
            controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if controls::button_with(ui, Icon::Copy, "Apply To...", controls::Tone::Quiet, !look, crate::LOOK_ONLY).clicked() { want = Some(Want::CopyMenus(vec![m.menu.clone()])) }
                if !narrow { controls::search(ui, &mut self.entries.filter, "Find in this menu", 0.0); }
            }); });
            if narrow { controls::toolbar(ui, |ui| { controls::search(ui, &mut self.entries.filter, "Find in this menu", 0.0); }) }
            let wide = ui.available_width();
            let rows: Vec<Node> = m.devices.iter().map(|e| Node::new(e.id, 0, e.name.clone(), Icon::named(&e.icon)).muted(e.hidden).detail({ let kind = if e.kind.is_empty() { String::new() } else { crate::kind_name(&e.kind) }; let said: Vec<&str> = [e.room.as_deref().unwrap_or_default(), &kind].into_iter().filter(|t| !t.is_empty()).collect(); said.join(", ") })).map(|n| clear_of_eye(ui, n, wide)).collect();
            let area = ui.available_rect_before_wrap();
            let out = self.entries.view(&rows).drag("menu").accept(|h, to| if h.kind != "menu" { Err("Only the devices of this menu".into()) } else if matches!(to, Place::Into(_)) { Err("Put it between two".into()) } else { Ok(()) }).empty("Nothing in this menu yet. The controller fills the menus of a new room by itself.").show(ui);
            // An eye at the end of every row, where it stays whether the entry is shown or not.
            let high = sizes().row;
            for (i, e) in self.entries.visible(&rows).into_iter().map(|at| &m.devices[at]).enumerate() {
                let top = self.entries.rows.top(area, i, high);
                let spot = egui::Rect::from_min_size(egui::pos2(area.right() - 40.0, top), vec2(26.0, high)).intersect(area);
                if spot.height() < 4.0 { continue }
                let tip = if e.hidden { "Show in this menu" } else { "Hide in this menu" };
                let hit = controls::named(ui.interact(spot, ui.scope_id().with(("eye", e.id)), if busy { egui::Sense::hover() } else { egui::Sense::click() }), &format!("{tip}: {}", e.name)).on_hover_text(tip);
                let ink = if hit.hovered() { colors().strong } else if self.entries.selected.contains(&e.id) { colors().text } else if e.hidden { colors().faint } else { colors().muted };
                (if e.hidden { Icon::Hidden } else { Icon::Eye }).paint(&ui.painter_at(area), spot.center(), sizes().icon, ink);
                if hit.clicked() { want = edit(hidden(&[e.id], !e.hidden)); stay = true }
            }
            // Delete takes it out of the menu, as Hide does. The room and the device stay.
            if out.focused && !busy && !sel.is_empty() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)) && m.devices.iter().any(|e| !e.hidden && sel.contains(&e.id)) { want = edit(hidden(&sel, true)); stay = true }
            if let Some(d) = &out.dropped { want = reorder(&m.devices, &d.held, d.to).and_then(&edit) }
            if let Some(id) = out.activated { want = Some(Want::Control(id)) }
            out.menu(|ui, id| {
                let off = m.devices.iter().find(|e| e.id == id).is_some_and(|e| e.hidden);
                if kit::menu::item(ui, if off { Icon::Eye } else { Icon::Hidden }, if off { "Show in this menu" } else { "Hide in this menu" }, if off { "" } else { "Delete" }).clicked() { want = edit(hidden(&[id], !off)); stay = true }
                if kit::menu::item(ui, Icon::Jump, "Go to the device", "").clicked() { want = Some(Want::Open(id)) }
            });
            if stay { self.still = Some((item.id, m.menu.clone(), m.devices.iter().map(|e| e.id).collect())) } else if want.is_some() { self.still = None }
        });
        want
    }

    /// The rooms that can show a device in one of their menus, each with a switch. In Composer this
    /// is a visit to every room.
    pub fn shown(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, busy: bool) -> Option<Want> {
        let reply = cx.ops.read::<ShownIn>("system", "shown_in", json!({ "id": item.id })).show(ui, cx.ops, "Reading the rooms...")?;
        if reply.menus.is_empty() { states::empty(ui, Icon::Room, "In no menu", "No room offers this device in one of its menus. An audio or video device stands there once it is connected to the room."); return None }
        if !reply.menus.contains(&self.shown) { self.shown = reply.rooms.iter().find(|r| !r.hidden).map_or(&reply.menus[0], |r| &r.menu).clone() }
        let menu = self.shown.clone();
        let rooms: Vec<(&ShownRoom, bool)> = reply.rooms.iter().filter(|r| r.menu == menu).map(|r| (r, !r.hidden)).collect();
        let on = rooms.iter().filter(|r| r.1).count();
        let look = crate::look_only(cx);
        if look { controls::padded(ui, |ui| states::note(ui, Icon::Lock, crate::LOOK_ONLY)) }
        let mut want = None;
        let send = |rooms: Vec<i64>, hidden: bool| Some(Want::Edit(Edit { op: "show_in", key: "shown".into(), label: format!("{menu} menu"), args: json!({ "id": item.id, "rooms": rooms, "hidden": hidden, "menu": menu }) }));
        if reply.menus.len() > 1 { controls::toolbar(ui, |ui| {
            controls::hint(ui, "In the menu");
            let all: Vec<(String, &str)> = reply.menus.iter().map(|m| (m.clone(), m.as_str())).collect();
            controls::segments(ui, &mut self.shown, &all);
        }) }
        controls::toolbar(ui, |ui| { controls::hint(ui, "Rooms whose Navigator shows this device."); });
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Eye, "Show in all", controls::Tone::Quiet, !look && !busy && on < rooms.len(), if look { crate::LOOK_ONLY } else if busy { "Saving" } else { "All of them show it" }).clicked() { want = send(rooms.iter().filter(|r| !r.1).map(|r| r.0.id).collect(), false) }
            if controls::button_with(ui, Icon::Hidden, "Hide in all", controls::Tone::Quiet, !look && !busy && on > 0, if look { crate::LOOK_ONLY } else if busy { "Saving" } else { "None of them shows it" }).clicked() { want = send(rooms.iter().filter(|r| r.1).map(|r| r.0.id).collect(), true) }
            controls::hint(ui, &format!("{menu}: shown in {on} of {} rooms", rooms.len()));
            if busy { states::busy(ui) }
        });
        // The floor is said only when there is more than one: two of them can have a "Bath".
        let floors = rooms.iter().any(|r| r.0.place != rooms[0].0.place);
        kit::scroll(ui, "shown", |ui| controls::padded(ui, |ui| for (r, shown) in &rooms {
            ui.horizontal(|ui| {
                let mut k = *shown;
                ui.add_enabled_ui(!busy && !look, |ui| if controls::switch_named(ui, &mut k, &r.name, &format!("Shown in {}", r.name)).changed() { want = send(vec![r.id], !k) });
                if floors && let Some(f) = &r.place { controls::hint(ui, f); }
            });
        }));
        want
    }

    /// What uses it: its own scripts, the ones of others, its connections and its lighting scenes. Every heading is always
    /// there, and says so when there is nothing or when it could not be read.
    pub fn summary(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) -> Option<Want> {
        // The project itself has no scripts, no connections and is in no scene.
        if item.kind == "project" { return None }
        let p = cx.ops.read::<Programming>("system", "programming", json!({ "id": item.id }));
        let points = cx.ops.read::<RoomPoints>("connections", "bindings", json!({ "id": item.id }));
        let all = cx.ops.read::<Scenes>("agents", "scenes", json!({}));
        let mut want = None;
        // Something stands below a heading: what it is, that it is being read, or why it is not there.
        fn state<T>(ui: &mut Ui, r: &area::Loaded<T>) -> bool {
            if r.value.is_some() { return true }
            match &r.error { Some(e) => { controls::hint(ui, &format!("Could not be read: {}", e.message)); } None => states::busy(ui) }
            false
        }
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, Icon::AreaProgramming, "Open in Programming").clicked() { cx.publish(area::Msg::OpenItem { area: "script", id: item.id }) }
            if controls::button(ui, Icon::AreaConnections, "Show in Connections").clicked() { want = Some(Want::Connections) }
        });
        ui.add_space(4.0);
        fn steps(ui: &mut Ui, all: &[Step], depth: usize) {
            for s in all {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(18.0 + depth as f32 * 16.0);
                    let icon = match s.kind.as_str() { "if" => Icon::Conditional, "while" => Icon::Loop, "else" => Icon::Else, _ => Icon::Command };
                    icon.show(ui);
                    ui.label(RichText::new(&s.display).color(if s.enabled { colors().text } else { colors().faint }));
                });
                steps(ui, &s.children, depth + 1);
            }
        }
        for own in [true, false] {
            controls::heading(ui, if own { "Its own scripts" } else { "Scripts that use it" });
            if !state(ui, &p) { continue }
            let list = p.value.iter().flat_map(|p| if own { &p.events } else { &p.used_by });
            let mut none = true;
            for (i, e) in list.enumerate() {
                none = false;
                ui.push_id((own, i), |ui| {
                    let name = if e.owner.is_empty() || e.name.contains(&e.owner) { e.name.clone() } else { format!("{}: {}", e.owner, e.name) };
                    ui.horizontal(|ui| { Icon::Event.show(ui); if controls::link(ui, &name).on_hover_text("Open in Programming").clicked() { want = Some(Want::Script { device: e.device, event: e.event, title: e.name.clone() }) } });
                    steps(ui, &e.steps, 0);
                    for l in &e.lines { ui.horizontal_wrapped(|ui| { ui.add_space(18.0); Icon::Command.show(ui); ui.label(l); }); }
                    ui.add_space(6.0);
                });
            }
            if none { controls::hint(ui, if own { "No Programming found." } else { "No script uses it." }); }
        }
        controls::heading(ui, "Connected to");
        if state(ui, &points) {
            let bound: Vec<&RoomPoint> = points.value.iter().flat_map(|p| p.points.iter()).filter(|p| !p.internal && !p.mirror && !p.bound.is_empty()).collect();
            for p in &bound { ui.horizontal_wrapped(|ui| { Icon::Bind.show(ui); ui.label(format!("{}:", p.name)); for (i, b) in p.bound.iter().enumerate() { if controls::link(ui, &format!("{}{}", b.said(), if i + 1 < p.bound.len() { "," } else { "" })).clicked() { want = Some(go_to(b)) } } }); }
            if bound.is_empty() { controls::hint(ui, "Not Connected"); }
        }
        controls::heading(ui, "Lighting scenes it is in");
        // Without the lighting agent there is no answer, and there are no scenes.
        let gone = all.error.as_ref().is_some_and(|e| e.code == "not_found");
        if gone || state(ui, &all) {
            let has = |s: &&Scene| s.member_ids.iter().any(|m| *m == item.id || *m == item.device_id || item.children.iter().flatten().any(|c| c.id == *m));
            let mut none = true;
            for (s, agent) in all.value.iter().flat_map(|a| a.scenes.iter().filter(has).map(|s| (s, a.agent_id))) {
                none = false;
                ui.horizontal(|ui| { Icon::Scene.show(ui); if controls::link(ui, &s.name).on_hover_text("Show the lighting scenes").clicked() { crate::open_scene(cx, agent, s.scene_id * 3 + 1) } });
            }
            if none { controls::hint(ui, "Not in a lighting scene."); }
        }
        want
    }

    pub fn lua(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, busy: bool) -> Option<Want> {
        // What the driver prints, as it comes: by itself, from a timer, or as the answer of its device.
        let device = if item.device_id > 0 { item.device_id } else { item.id };
        let live = cx.ops.read::<Printed>("tools", "lua_output", json!({ "device_id": device, "limit": 400 })).value;
        if self.paused.as_ref().is_some_and(|p| p.0 != device) { self.paused = None }
        let from = if self.cleared.0 == device { self.cleared.1 } else { 0 };
        let lines: Vec<PrintedLine> = match &self.paused { Some((_, kept)) => kept.clone(), None => live.iter().flat_map(|l| l.lines.iter()).filter(|l| l.seq > from).cloned().collect() };
        let mut want = None;
        let allowed = cx.read("system", "lua_allowed", json!({ "id": item.id }));
        let look = crate::look_only(cx);
        let locked = allowed.value.is_some_and(|v| v["allowed"] == false);
        let [top, bottom] = split::rows(ui, "system.lua", [kit::Size::Rest(120.0), kit::Size::Fixed(220.0, 80.0)]);
        kit::pane(ui, top, |ui| {
            controls::toolbar(ui, |ui| {
                let run = controls::button_with(ui, Icon::Play, "Execute", controls::Tone::Primary, !look && !locked && !busy && !self.code.trim().is_empty(), if look { crate::LOOK_ONLY } else if locked { "The maker of this driver locked its Lua" } else if busy { "It is running" } else { "Type some Lua first" }).on_hover_text(kit::menu::keys(ui.ctx(), &egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter)));
                if run.clicked() || !look && !locked && !busy && !self.code.trim().is_empty() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) { want = Some(Want::Lua(self.code.clone())) }
                if controls::button_with(ui, Icon::Delete, "Clear", controls::Tone::Quiet, !self.code.is_empty(), "There is nothing to clear").clicked() { self.code.clear() }
                controls::hint(ui, "Runs inside this driver, on the controller.");
            });
            if locked { states::note(ui, Icon::Lock, "The maker of this driver locked its Lua. No code can be run in it, not from Composer either.") }
            controls::named(kit::code::editor(ui, "lua", &mut self.code, Lang::Lua, true), "Lua");
        });
        kit::pane(ui, bottom, |ui| {
            controls::pane_title(ui, "Lua Output", |ui| {
                if busy { states::busy(ui) }
                if controls::icon_button(ui, Icon::Delete, "Clear").clicked() { self.cleared = (device, lines.last().map_or(from, |l| l.seq)); self.paused = None; self.output = None }
                let paused = self.paused.is_some();
                if controls::icon_toggle(ui, Icon::Pause, "Pause Scrolling", paused).clicked() { self.paused = if paused { None } else { Some((device, lines.clone())) } }
                if !lines.is_empty() && controls::icon_button(ui, Icon::Copy, "Copy the output").clicked() { ui.ctx().copy_text(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")) }
            });
            if let Some(Err(e)) = &self.output { controls::padded(ui, |ui| ui.label(RichText::new(e).color(colors().danger))); }
            if lines.is_empty() {
                let said = match &self.output {
                    Some(Ok(t)) if !t.is_empty() => t.clone(),
                    Some(Ok(_)) => "It ran and printed nothing. A driver prints only while its debug mode is on.".into(),
                    _ => "Nothing yet. What this driver prints shows here as it comes, also later: from a timer, or when its device answers.".into(),
                };
                let printed = matches!(&self.output, Some(Ok(t)) if !t.is_empty());
                controls::padded(ui, |ui| { if printed { ui.add(egui::Label::new(RichText::new(said.as_str()).font(mono())).selectable(true).wrap()); } else { controls::hint(ui, &said); } });
            } else {
                // The newest line stays in view, unless it is paused or scrolled away from.
                egui::ScrollArea::vertical().id_salt("lua output").auto_shrink([false, false]).stick_to_bottom(self.paused.is_none()).show(ui, |ui| controls::padded(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")).font(mono())).selectable(true).wrap());
                }));
            }
        });
        want
    }

    /// Its driver's own manual, the maker's guides for this model, and the person's own notes.
    /// The guides know a device by itself and by its first part, not by the others.
    pub fn docs(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) { self.guides.show(ui, cx, if item.device_id > 0 { item.device_id } else { item.id }) }
}
/// A level from 0 to 100.
pub fn slider(ui: &mut Ui, v: &mut i64, width: f32, number: bool) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = width;
        controls::slider(ui, egui::Slider::new(v, 0..=100).suffix("%").show_value(number))
    }).inner
}
/// What is selected one place up or down, each past its neighbour. `None`: it stands at the end already.
fn shift(all: &[Entry], ids: &[i64], up: bool) -> Option<Vec<Entry>> {
    let mut v = all.to_vec();
    if !up { v.reverse() }
    let mut moved = false;
    for i in 1..v.len() { if ids.contains(&v[i].id) && !ids.contains(&v[i - 1].id) { v.swap(i - 1, i); moved = true } }
    if !up { v.reverse() }
    moved.then_some(v)
}
/// Room for the eye behind what the row says.
const EYE: &str = "          ";
/// Puts that room behind it. The tree would cut a long one at its end, and the room with it: the words are cut here
/// instead, and told in full when the pointer rests on the row. `wide`: the width of the list.
fn clear_of_eye(ui: &Ui, mut n: Node, wide: f32) -> Node {
    if n.detail.is_empty() { return n }
    let long = |t: &str| ui.painter().layout_no_wrap(format!("{t}{EYE}"), small(), colors().faint).size().x;
    // What the tree leaves for it: its margins, the icon, and 90 points for the name.
    let room = wide - 14.0 - (25.0 + sizes().icon + 9.0) - 90.0 - 2.0;
    if long(&n.detail) > room {
        let whole = n.detail.clone();
        let mut t = whole.clone();
        while !t.is_empty() && long(&format!("{t}...")) > room { t.pop(); }
        n.detail = if t.is_empty() { String::new() } else { format!("{}...", t.trim_end_matches([' ', ','])) };
        n.tip = whole;
    }
    if !n.detail.is_empty() { n.detail += EYE }
    n
}
/// The entries with the held ones put where they were dropped. Moving hides and shows nothing.
pub fn reorder(all: &[Entry], held: &Held, to: Place) -> Option<Vec<Entry>> {
    let (id, after) = match to { Place::Before(id) => (id, false), Place::After(id) => (id, true), Place::Into(_) => return None };
    if held.ids.contains(&id) { return None }
    let (moved, mut rest): (Vec<Entry>, Vec<Entry>) = all.iter().cloned().partition(|e| held.ids.contains(&e.id));
    let at = rest.iter().position(|e| e.id == id)? + after as usize;
    for (i, e) in moved.into_iter().enumerate() { rest.insert(at + i, e) }
    (rest.iter().map(|e| (e.id, e.hidden)).ne(all.iter().map(|e| (e.id, e.hidden)))).then_some(rest)
}

/// How many positions a keypad has. A button takes one to three; the half buttons Up and Down (0) share the last.
const PLACES: i64 = 6;
/// Which button (its position and size) stands on each position.
fn places(keys: &[(i64, i64)]) -> [Option<(i64, i64)>; PLACES as usize] {
    let mut out = [None; PLACES as usize];
    for &(b, s) in keys { for i in if s == 0 { 5..6 } else { b..b + s } { if let Some(o) = usize::try_from(i).ok().and_then(|i| out.get_mut(i)) { *o = Some((b, s)) } } }
    out
}
/// One step up or down: into a free place, or it changes places with its neighbour. Entries are (button, new position).
pub fn step(keys: &[(i64, i64)], button: i64, up: bool) -> Option<Vec<(i64, i64)>> {
    let (b, s) = *keys.iter().find(|k| k.0 == button && k.1 > 0)?;
    let next = if up { b - 1 } else { b + s };
    match *places(keys).get(usize::try_from(next).ok()?)? {
        None => Some(vec![(b, if up { b - 1 } else { b + 1 })]),
        Some((_, 0)) => None,
        Some((n, t)) => Some(if up { vec![(b, n), (n, n + s)] } else { vec![(b, b + t), (n, b)] }),
    }
}
/// The free positions, each with the largest button that fits there.
pub fn free(keys: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let at = places(keys);
    (0..PLACES).filter(|p| at[*p as usize].is_none()).map(|p| (p, (p..PLACES.min(p + 3)).take_while(|i| at[*i as usize].is_none()).count() as i64)).collect()
}
fn keys(item: &Item) -> Vec<(i64, i64)> { item.buttons.iter().filter(|b| b.of == "keypad").map(|b| (b.button, b.slots)).collect() }
fn called(b: &Button) -> String { if b.name.is_empty() { format!("Button {}", b.button + 1) } else { b.name.clone() } }

/// The buttons of a keypad, a rocker, or the button colours of a light. A keypad that can be laid out has its picture beside them.
pub fn buttons(ui: &mut Ui, cx: &Cx, item: &Item, busy: &impl Fn(&str) -> bool) -> Option<Want> {
    if !item.can_add_buttons { return cards(ui, cx, item, busy) }
    let mut want = None;
    // In a narrow window the picture stands above the buttons: beside it they would be cut off.
    let beside = ui.available_width() >= 138.0 + 2.0 * sizes().pad + 340.0;
    ui.with_layout(if beside { egui::Layout::left_to_right(egui::Align::TOP) } else { egui::Layout::top_down(egui::Align::LEFT) }, |ui| {
        ui.allocate_ui_with_layout(vec2(138.0, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| want = face(ui, item, busy));
        ui.add_space(sizes().pad);
        ui.vertical(|ui| {
            if keys(item).is_empty() { controls::hint(ui, "This keypad has no buttons yet. Click a free place on it to put one there."); }
            else if let Some(w) = for_all(ui, item) { want = Some(w) }
            if let Some(w) = cards(ui, cx, item, busy) { want = Some(w) }
        });
    });
    want
}
/// What is done to all buttons of a keypad at once.
fn for_all(ui: &mut Ui, item: &Item) -> Option<Want> {
    let mut want = None;
    let now = keys(item);
    let blank: Vec<Value> = item.buttons.iter().filter(|b| b.of == "keypad" && b.engraving_plain && b.engraving.as_deref() == Some("") && crate::engraving::can_stand(&b.name, &b.engraving_takes)).map(|b| json!({ "id": item.id, "button": b.button, "text": b.name })).collect();
    ui.horizontal_wrapped(|ui| {
        // A keypad whose buttons cannot be engraved has nothing to fill.
        let engraved = item.buttons.iter().any(|b| b.of == "keypad" && b.engraving.is_some());
        if engraved && controls::button_with(ui, Icon::Copy, crate::engraving::FILL, Tone::Quiet, !blank.is_empty(), crate::engraving::FULL).on_hover_text(crate::engraving::FILL_HELP).clicked() { want = Some(Want::Many("set_engraving", json!({ "texts": blank }), crate::engraving::TEXTS.into())) }
        if controls::button_with(ui, Icon::Delete, "Delete All Buttons...", Tone::Quiet, !now.is_empty(), "There are no buttons").clicked() { want = Some(Want::RemoveButton(None, if now.len() == 1 { "the button".into() } else { format!("all {} buttons", now.len()) })) }
    });
    want
}
/// The keypad as it hangs on the wall. A free place puts a button there, a button leads to its settings.
fn face(ui: &mut Ui, item: &Item, busy: &impl Fn(&str) -> bool) -> Option<Want> {
    let (c, high, edge) = (colors(), 30.0, 6.0);
    let mut want = None;
    let (all, _) = ui.allocate_exact_size(vec2(138.0, PLACES as f32 * high + 2.0 * edge), egui::Sense::hover());
    ui.painter().rect(all, 8.0, c.raised, egui::Stroke::new(1.0, c.line_strong), egui::StrokeKind::Inside);
    let inside = all.shrink(edge);
    let spot = |top: i64, tall: i64| egui::Rect::from_min_size(inside.min + vec2(0.0, top as f32 * high), vec2(inside.width(), tall as f32 * high)).shrink(1.5);
    let now = keys(item);
    for (p, _) in free(&now) {
        let (r, name) = (spot(p, 1), format!("Free place {}", p + 1));
        let hit = controls::named(ui.interact(r, ui.scope_id().with(("free", p)), egui::Sense::click()), &name).on_hover_text("Put a button here");
        let ink = if hit.hovered() { c.accent } else { c.faint };
        ui.painter().rect(r, 4.0, if hit.hovered() { c.hover } else { c.pane }, egui::Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
        Icon::Add.paint(ui.painter(), r.center(), 12.0, ink);
        if hit.clicked() { want = Some(Want::AddButton(p)) }
    }
    for b in item.buttons.iter().filter(|b| b.of == "keypad") {
        // Composer draws Down on the left and Up on the right.
        let r = if b.slots == 0 { let r = spot(5, 1); let (l, rr) = r.split_left_right_at_x(r.center().x); if b.button == 5 { rr } else { l } } else { spot(b.button, b.slots) };
        let name = called(b);
        let hit = controls::named(ui.interact(r, ui.scope_id().with(("key", b.button)), egui::Sense::click()), &format!("{name} on the keypad")).on_hover_text("Go to its settings");
        ui.painter().rect(r, 4.0, if hit.hovered() { c.press } else { c.hover }, egui::Stroke::new(1.0, c.line_strong), egui::StrokeKind::Inside);
        let lit = b.on_color.as_deref().and_then(parse_hex).filter(|_| b.slots > 0);
        let room = r.width() - if lit.is_some() { 24.0 } else { 6.0 };
        let text = egui::WidgetText::from(RichText::new(&name).font(small()).color(c.text)).into_galley(ui, Some(egui::TextWrapMode::Truncate), room, small());
        ui.painter().galley(egui::pos2(r.left() + 6.0, r.center().y - text.size().y / 2.0), text, c.text);
        if let Some(k) = lit { ui.painter().circle(egui::pos2(r.right() - 9.0, r.center().y), 3.5, k, egui::Stroke::new(1.0, c.line_strong)); }
        if hit.clicked() { ui.data_mut(|d| { d.insert_temp(egui::Id::unique("system.button"), b.button); }) }
        if b.slots > 0 { kit::menu::context(&hit, |ui| if kit::menu::item(ui, Icon::AreaProgramming, "Program this button", "").clicked() { want = Some(Want::Script { device: item.id, event: 5001 + 100 * b.button, title: format!("{name}: Pushed") }) }); }
    }
    ui.add_space(6.0);
    let last = places(&now)[5].is_some();
    if controls::button_with(ui, Icon::Add, "Add button...", Tone::Normal, !free(&now).is_empty(), "All six positions are taken").clicked() { want = free(&now).first().map(|f| Want::AddButton(f.0)) }
    if controls::button_with(ui, Icon::Add, "Down / Up", Tone::Normal, !last, "The last position has to be free").on_hover_text("Adds the small down and up buttons in the last position.").clicked() { want = Some(Want::Do("add_button", json!({ "id": item.id, "kind": "up_down" }), "Added Down / Up".into())) }
    if controls::button_with(ui, Icon::Add, "Rocker Button", Tone::Normal, now.is_empty(), "A rocker takes the whole keypad: delete the buttons first").on_hover_text("One rocker that takes the whole keypad.").clicked() { want = Some(Want::Do("add_button", json!({ "id": item.id, "kind": "rocker" }), "Added a rocker".into())) }
    if busy("layout") { states::busy(ui) }
    want
}
/// The key says something else than the name of its button, and the name could stand on it.
fn differs(b: &Button) -> bool {
    let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    b.engraving.as_deref().is_some_and(|e| !e.is_empty() && plain(e) != plain(&b.name)) && crate::engraving::can_stand(&b.name, &b.engraving_takes)
}
/// Its key has room for an upper and a lower line.
fn two_lines(b: &Button) -> bool { !matches!(b.engraving_takes.as_str(), "line" | "icon") }
#[derive(Clone, Copy, PartialEq)]
enum Part { Title, Name, Engraving, Blank, Colours, Led, Press, Place }
/// As many on a row as fit.
fn rows(parts: &[(Part, f32)], width: f32, gap: f32) -> Vec<Vec<Part>> {
    let (mut out, mut x) = (vec![vec![]], 0.0);
    for &(p, w) in parts {
        if x > 0.0 && x + gap + w > width { out.push(vec![]); x = 0.0 }
        x += if x > 0.0 { gap + w } else { w };
        if let Some(r) = out.last_mut() { r.push(p) }
    }
    out
}
/// Which connection point is being connected.
fn connecting() -> egui::Id { egui::Id::unique("system.connect") }
fn begin(ui: &Ui, point: (i64, i64)) { ui.data_mut(|d| { d.insert_temp(connecting(), point); d.insert_temp(connecting().with("first"), true); }) }
/// A source on one of the free inputs of what the room plays through, picked here: the input first, then what goes in it.
fn source(ui: &mut Ui, cx: &Cx, at: &RoomEnd, video: bool, open: egui::Id) -> Option<Want> {
    let mut want = None;
    let mut shut = false;
    let points = cx.ops.read::<RoomPoints>("connections", "bindings", json!({ "id": at.device_id, "parts": false }));
    ui.horizontal_wrapped(|ui| {
        controls::hint(ui, &format!("Input of {}", at.device_name));
        match (&points.value, &points.error) {
            (Some(p), _) => {
                // Video is 5 and sound is 6 among the kinds of connections.
                let all: Vec<&RoomPoint> = p.points.iter().filter(|p| !p.provider && !p.internal && !p.mirror && p.sort == if video { 5 } else { 6 }).collect();
                let free: Vec<&&RoomPoint> = all.iter().filter(|p| p.bound.is_empty()).collect();
                if free.is_empty() { controls::hint(ui, if all.is_empty() { "It has no inputs of this kind." } else { "All its inputs are in use." }); }
                else {
                    let key = open.with("input");
                    let mut now = ui.data(|d| d.get_temp::<i64>(key)).filter(|n| free.iter().any(|p| p.binding_id == *n)).unwrap_or(free[0].binding_id);
                    let names: Vec<(i64, &str)> = free.iter().map(|p| (p.binding_id, p.name.as_str())).collect();
                    if controls::choice(ui, &format!("Input of {}", at.device_name), &mut now, &names, 170.0) { ui.data_mut(|d| { d.insert_temp(key, now); }) }
                    if let Some(p) = free.iter().find(|p| p.binding_id == now) {
                        let fit = cx.ops.read::<Candidates>("connections", "candidates", json!({ "id": p.device_id, "binding": p.binding_id }));
                        match (&fit.value, &fit.error) {
                            (Some(c), _) if c.candidates.is_empty() => { controls::hint(ui, "Nothing in the project fits this input."); }
                            (Some(c), _) => {
                                // What the room has nothing of yet comes first. An output may serve several inputs.
                                let mut order: Vec<usize> = (0..c.candidates.len()).collect();
                                order.sort_by_cached_key(|i| { let e = &c.candidates[*i]; (!e.bound.is_empty(), e.device_name.to_lowercase(), e.name.clone()) });
                                let lines: Vec<pickers::Item> = order.iter().map(|i| { let e = &c.candidates[*i]; let (name, about) = e.parts(); pickers::Item::new(*i as i64, name, if e.bound.is_empty() { about } else { format!("{about}. In use") }, Icon::None) }).collect();
                                let mut to = None;
                                if crate::detail::pick(ui, &format!("Source for {}", p.name), &mut to, &lines, "Pick a source", 300.0) && let Some(e) = to.and_then(|i: i64| c.candidates.get(i as usize)) {
                                    if e.busy { kit::toast::warn(cx.ctx, format!("{} is in use. Disconnect it there first.", e.said())) }
                                    else { shut = true; want = Some(Want::Link("connect", json!({ "device": p.device_id, "binding": p.binding_id, "to_device": e.device_id, "to_binding": e.binding_id }), format!("Connected {} to {}", e.said(), p.name))) }
                                }
                            }
                            (None, Some(e)) => { controls::hint(ui, &format!("What fits could not be read: {}", e.message)); }
                            _ => states::busy(ui),
                        }
                    }
                }
            }
            (None, Some(e)) => { controls::hint(ui, &format!("Its inputs could not be read: {}", e.message)); }
            _ => states::busy(ui),
        }
        if controls::link(ui, "All its connections").on_hover_text("Opens it in Connections").clicked() { want = Some(Want::Wire(at.device_id)) }
        if controls::button_with(ui, Icon::None, "Cancel", Tone::Quiet, true, "").clicked() { shut = true }
    });
    if shut { ui.data_mut(|d| d.remove::<i64>(open)) }
    want
}
fn go_to(b: &RoomEnd) -> Want { if b.device_kind == "agent" { Want::Agent(b.device_id, b.binding_id) } else { Want::Open(b.device_id) } }
/// What the button of a configurable keypad is connected to, and a way to connect it. A button that has a connection shows
/// it, and gets another one only through Change.
fn link(ui: &mut Ui, cx: &Cx, point: &RoomPoint, name: &str, ends: Ends, place: &str) -> Option<Want> {
    let mut want = None;
    let room = ends == Ends::Room;
    let open = connecting();
    let me = (point.device_id, point.binding_id);
    let look = crate::look_only(cx);
    let (on, picking) = (!point.bound.is_empty(), ui.data(|d| d.get_temp::<(i64, i64)>(open)) == Some(me));
    ui.horizontal_wrapped(|ui| {
        if on && !picking {
            if !room { controls::hint(ui, "Connected to"); }
            for b in &point.bound { if controls::link(ui, &b.said()).on_hover_text(if b.device_kind == "agent" { "Show the lighting scenes" } else { "Go to it" }).clicked() { want = Some(go_to(b)) } }
            if controls::button_with(ui, Icon::None, "Change...", Tone::Quiet, !look, crate::LOOK_ONLY).on_hover_text("Connect it to something else instead").clicked() { begin(ui, me) }
            if controls::button_with(ui, Icon::None, "Disconnect", Tone::Quiet, !look, crate::LOOK_ONLY).clicked() { want = Some(Want::Link("disconnect", json!({ "device": me.0, "binding": me.1 }), format!("Disconnected {name}"))) }
        } else if !picking {
            if controls::named(controls::button_with(ui, Icon::Bind, if room { "Connect..." } else { "Connect to a light or scene..." }, Tone::Quiet, !look, crate::LOOK_ONLY), &if room { format!("Connect {name}...") } else { "Connect to a light or scene...".into() }).clicked() { begin(ui, me) }
        } else {
            let all = cx.ops.read::<Candidates>("connections", "candidates", json!({ "id": me.0, "binding": me.1 }));
            match (&all.value, &all.error) {
                (Some(a), _) if a.candidates.is_empty() => { controls::hint(ui, "Nothing in the project can be connected to it."); }
                (Some(a), _) => {
                    // What another room or button has already stands last, and says who has it. It is never taken away from there.
                    let mut order: Vec<usize> = (0..a.candidates.len()).filter(|i| !point.bound.iter().any(|b| (b.device_id, b.binding_id) == (a.candidates[*i].device_id, a.candidates[*i].binding_id))).collect();
                    // The name counts, not the words of the connection: "tt" is in "Button" too.
                    let title = format!("Connect {name} to");
                    let typed: String = ui.data(|d| d.get_temp(ui.scope_id().with(("pick", &title)).with("find"))).unwrap_or_default();
                    order.sort_by_cached_key(|i| { let c = &a.candidates[*i]; let (name, about) = c.parts(); (taken(c, room, on, me.0).is_some(), fits(&name, &typed), c.room.as_deref() != Some(place), name.to_lowercase(), c.room.clone(), about.contains('('), about.contains("off")) });
                    let lines: Vec<pickers::Item> = order.iter().map(|i| (i, &a.candidates[*i])).map(|(i, c)| { let (name, about) = if room { c.parts() } else { c.line() }; pickers::Item::new(*i as i64, name, taken(c, room, on, me.0).map_or(about.clone(), |t| format!("{about}. In use by {t}")), Icon::None) }).collect();
                    let mut to = None;
                    // The first time it is there: the list is open and in view, nobody clicks a second time.
                    if ui.data_mut(|d| d.remove_temp::<bool>(open.with("first"))).is_some() { ui.scroll_to_cursor(Some(egui::Align::Center)); pickers::open(ui, &title) }
                    if crate::detail::pick(ui, &title, &mut to, &lines, if room { "Pick a device" } else { "Pick a light or scene" }, 330.0) && let Some(c) = to.and_then(|i: i64| a.candidates.get(i as usize)) {
                        ui.data_mut(|d| d.remove::<(i64, i64)>(open));
                        if let Some(t) = taken(c, room, on, me.0) { kit::toast::warn(cx.ctx, format!("{} is in use by {t}. Disconnect it there first.", c.said())); return }
                        let mut args = json!({ "device": me.0, "binding": me.1, "to_device": c.device_id, "to_binding": c.binding_id });
                        if on { args["replace"] = json!(true) }
                        want = Some(Want::Link("connect", args, format!("Connected {name} to {}", c.said())));
                    }
                }
                (None, Some(e)) => { controls::hint(ui, &format!("What fits could not be read: {}", e.message)); }
                _ => states::busy(ui),
            }
            if controls::button_with(ui, Icon::None, "Cancel", Tone::Quiet, true, "").clicked() { ui.data_mut(|d| d.remove::<(i64, i64)>(open)) }
        }
    });
    // One button for on and off needs a scene that says what off is.
    if on && !picking && point.bound.iter().any(RoomEnd::toggles_scene) && let Some(all) = cx.ops.read::<Scenes>("agents", "scenes", json!({})).value {
        for b in point.bound.iter().filter(|b| b.toggles_scene()) {
            let Some(s) = all.scenes.iter().find(|s| s.scene_id * 3 + 3 == b.binding_id && s.toggle_id.is_none() && s.off_toggle == Some(false)) else { continue };
            ui.horizontal_wrapped(|ui| {
                Icon::Warning.show_with(ui, sizes().icon, colors().warn);
                controls::hint(ui, &format!("{} has no Toggle Scene, so a second press does nothing.", s.name));
                if controls::link(ui, "Choose one").on_hover_text("Opens the scene in Agents").clicked() { want = Some(go_to(b)) }
            });
        }
    }
    want
}
#[derive(Clone, Copy, PartialEq)]
enum Ends { Button, Room }
/// Who has it already: another room of an output, or another button of a light.
/// `me`: the room itself. What it has already it may use for picture and sound both.
fn taken(c: &RoomEnd, room: bool, on: bool, me: i64) -> Option<String> {
    let others = || c.bound.iter().filter(|b| !(room && b.device_id == me));
    // A point that has a connection makes everything busy that could take its place: that is what Change replaces.
    if !(c.busy && !(on && c.provider) || room && others().next().is_some()) { return None }
    let mut by: Vec<String> = vec![];
    for b in others() { let t = if b.room.as_ref() == Some(&b.device_name) { b.device_name.clone() } else { b.said() }; if !by.contains(&t) { by.push(t) } }
    Some(by.join(", ")).filter(|t| !t.is_empty()).or(Some("something else".into()))
}
/// What happens with a button, in the order of the controller's numbers: 5000 and a hundred more for every position
/// (read on every keypad of a 4.3.0 project).
const PRESSES: [&str; 5] = ["Released", "Pushed", "Single tapped", "Double tapped", "Triple tapped"];
/// The scripts of one button, each a way to it. `linked`: it is known whether it is connected to something.
fn scripts(ui: &mut Ui, item: i64, button: i64, name: &str, all: &Happens, linked: Option<bool>) -> Option<Want> {
    let mut want = None;
    let mine: Vec<(&Happening, &str)> = all.events.iter().filter_map(|e| Some((e, *PRESSES.get(usize::try_from(e.id - 5000 - 100 * button).ok()?)?))).collect();
    if mine.is_empty() { return None }
    let with: Vec<_> = mine.iter().filter(|(e, _)| e.steps > 0).collect();
    if with.is_empty() {
        // Whether it is connected or not: a press can also start a script.
        let press = 5001 + 100 * button;
        if mine.iter().any(|m| m.0.id == press) { ui.horizontal(|ui| {
            if linked == Some(false) { controls::hint(ui, "Does nothing yet."); }
            if controls::named(controls::link(ui, "Program this button"), &format!("Program the button {name}")).on_hover_text("Opens what happens when it is pushed, in Programming").clicked() { want = Some(Want::Script { device: item, event: press, title: format!("{name}: Pushed") }) }
        }); }
        return want
    }
    ui.horizontal_wrapped(|ui| for (e, how) in with {
        if controls::link(ui, &format!("{how}: {}", if e.steps == 1 { "1 line".to_string() } else { format!("{} lines", e.steps) })).on_hover_text("Open in Programming").clicked() { want = Some(Want::Script { device: item, event: e.id, title: format!("{name}: {how}") }) }
    });
    want
}
fn cards(ui: &mut Ui, cx: &Cx, item: &Item, busy: &impl Fn(&str) -> bool) -> Option<Want> {
    let mut want = None;
    let mut last = "";
    // The button that was clicked on the picture: its name gets the cursor.
    let go = ui.data_mut(|d| d.remove_temp::<i64>(egui::Id::unique("system.button")));
    let mut all: Vec<&Button> = item.buttons.iter().collect();
    // Of a configurable keypad each button has its connection at 300 and three more for every position (seen on 3.4.2 and
    // 4.3.0). Of others it is not known which one belongs to which button: the Summary lists them.
    let points = if item.can_add_buttons { cx.ops.read::<RoomPoints>("connections", "bindings", json!({ "id": item.id, "parts": false })).value } else { None };
    let happens = if item.buttons.iter().any(|b| b.of == "keypad") { cx.ops.read::<Happens>("programming", "events", json!({ "id": item.id })).value } else { None };
    if item.can_add_buttons { all.sort_by_key(|b| (b.of != "keypad", b.button)) }
    for b in all {
        if b.of != last { last = &b.of; controls::heading(ui, match b.of.as_str() { "light" => "Button and Button Connection Status LED Colors", "fan" => "Fan Speed Button Connection Status LED Colors", "rocker" => "Rocker", _ => "Buttons" }); }
        let key = |f: &str| format!("button.{}.{}.{f}", b.of, b.button);
        let set = |f: &str, label: &str, to: Value| Some(Want::Edit(Edit { op: "set_button", key: key(f), label: format!("{} {label}", b.name), args: json!({ "id": item.id, "of": b.of, "button": b.button, "field": f, "value": to }) }));
        let name = called(b);
        let own = item.can_add_buttons && b.of == "keypad";
        let led = b.led.filter(|_| b.led_choices.len() > 1 && b.can.iter().any(|x| x == "LED_BEHAVIOR"));
        let press = b.press.filter(|_| b.press_choices.len() > 1 && b.can.iter().any(|x| x == "BUTTON_BEHAVIOR"));
        // What belongs together stays together; a row breaks only between these.
        let mut parts = vec![];
        parts.push(if b.can.iter().any(|c| c == "NAME") { (Part::Name, 170.0) } else { (Part::Title, 150.0) });
        if b.engraving.is_some() { parts.push((Part::Engraving, (if two_lines(b) { 300.0 } else { 170.0 }) + if differs(b) { 32.0 } else { 0.0 })) }
        if b.order_blank.is_some() { parts.push((Part::Blank, 130.0)) }
        if b.on_color.is_some() || b.off_color.is_some() { parts.push((Part::Colours, 300.0)) }
        if led.is_some() { parts.push((Part::Led, 258.0)) }
        if press.is_some() { parts.push((Part::Press, 276.0)) }
        if own { parts.push((Part::Place, if b.slots > 0 && !b.name.starts_with("Rocker ") { 256.0 } else { 28.0 })) }
        let (rows, waits) = (|ui: &Ui| rows(&parts, ui.available_width(), ui.spacing().item_spacing.x), ["name", "engraving", "on_color", "off_color", "led", "press", "order_blank"].iter().any(|f| busy(&key(f))));
        let mut why = None;
        let point = points.as_ref().filter(|_| b.of == "keypad").and_then(|p| p.points.iter().find(|p| p.binding_id == 300 + 3 * b.button && p.class_label == "BUTTON_LINK"));
        let locked = b.colors_locked && (b.on_color.is_some() || b.off_color.is_some());
        let locked = locked.then(|| format!("Colors come from {}", point.and_then(|p| p.bound.first()).map_or("the connection", |b| b.device_name.as_str())));
        ui.push_id((&b.of, b.button), |ui| controls::card(ui, "", |ui| { for (i, row) in rows(ui).into_iter().enumerate() { ui.horizontal(|ui| { for part in row { match part {
            Part::Title => { let (r, _) = ui.allocate_exact_size(vec2(150.0, sizes().control), egui::Sense::hover()); ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, &name, kit::theme::body_medium(), colors().text); }
            Part::Name | Part::Engraving => {
                let (f, hint, now) = if part == Part::Name { ("name", "Name", b.name.clone()) } else { ("engraving", "Engraving", b.engraving.clone().unwrap_or_default()) };
                let id = ui.scope_id().with(f);
                let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.clone());
                let kept = part == Part::Engraving && !b.engraving_plain;
                let two = part == Part::Engraving && two_lines(b);
                let (mut upper, mut lower) = if two { crate::engraving::halves(&t) } else { (t.clone(), String::new()) };
                let gap = ui.spacing().item_spacing.x;
                let r = controls::named(ui.add_enabled_ui(!kept, |ui| controls::field(ui, &mut upper, if two { "Upper line" } else { hint }, if two { 150.0 - gap } else { 170.0 })).inner, &format!("{f} of {name}"));
                let l = two.then(|| controls::named(ui.add_enabled_ui(!kept, |ui| controls::field(ui, &mut lower, "Lower line", 150.0)).inner, &format!("lower line of {name}")));
                // Who types the | goes on in the lower line.
                if two && r.changed() && upper.contains('|') && let Some(l) = &l { let (a, b) = crate::engraving::halves(&upper); (upper, lower) = (a.trim_end().to_string(), format!("{b}{lower}")); l.request_focus() }
                t = if two { crate::engraving::whole(&upper, &lower) } else { upper };
                if kept { r.on_disabled_hover_text("It holds something that would be lost when it is written here"); continue }
                if part == Part::Engraving {
                    why = crate::engraving::wrong(&t, item.setup.iter().find(|s| s.key.ends_with(".TEXT_SIZE")).map(|s| crate::detail::text(&s.value)).unwrap_or_default().as_str(), &b.engraving_takes);
                    if !r.has_focus() { r.clone().on_hover_text(match b.engraving_takes.as_str() { "icon" => "One icon by its number, like [icon 109]", "line" => "One line. [icon 5] is an icon by its number", _ => "The upper line of the key; the field beside it is the lower one. [icon 5] is an icon by its number" }); }
                }
                if own && f == "name" && go == Some(b.button) { r.request_focus(); r.scroll_to_me(Some(egui::Align::Center)) }
                let (here, lost) = (r.has_focus() || l.as_ref().is_some_and(|l| l.has_focus()), r.lost_focus() || l.as_ref().is_some_and(|l| l.lost_focus()));
                if here { ui.data_mut(|d| { d.insert_temp(id, t.clone()); }); }
                // From one line to the other is not leaving it.
                if lost && !here { ui.data_mut(|d| d.remove::<String>(id)); if t.trim() != now && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    want = set(f, f, json!(t.trim()));
                    // The key had its name on it: a new name goes onto the key too. Any other text stays.
                    if f == "name" && b.engraving_plain && b.of == "keypad" && !now.is_empty() && b.engraving.as_deref() == Some(now.as_str()) && crate::engraving::can_stand(t.trim(), &b.engraving_takes) && let Some(Want::Edit(e)) = &mut want { e.args["engrave"] = json!(true) }
                } }
                if part == Part::Engraving && b.engraving_plain && !here && b.of == "keypad" && differs(b) {
                    let r = controls::named(controls::icon_button(ui, Icon::Compare, &format!("The key says something else than the name of the button. Click to engrave \"{}\"", b.name)), &format!("Engrave the name of {name}"));
                    if r.clicked() { want = set("engraving", "engraving", json!(b.name)) }
                }
            }
            Part::Blank => {
                let (mut on, free) = (b.order_blank == Some(true), b.engraving.as_deref().unwrap_or("").is_empty());
                let r = ui.add_enabled(free, egui::Checkbox::new(&mut on, "Order it blank")).on_hover_text("Puts a blank rocker into the engraving order").on_disabled_hover_text("It has an engraving");
                if r.changed() { want = set("order_blank", "ordered blank", json!(on)) }
            }
            Part::Colours => {
                for (f, label, now) in [("on_color", "On Color", &b.on_color), ("off_color", "Off Color", &b.off_color)] { if let Some(now) = now {
                    controls::hint(ui, label);
                    let mut k = parse_hex(now).unwrap_or_default();
                    let to = format!("{label} of {name}");
                    if b.colors_locked { ui.add_enabled_ui(false, |ui| pickers::color(ui, &to, &mut k)).response.on_disabled_hover_text(locked.as_deref().unwrap_or("")); } else if pickers::color(ui, &to, &mut k) { want = set(f, label, json!(to_hex(k))) }
                } }
            }
            Part::Led | Part::Press => {
                let (f, label, now, all) = if part == Part::Led { ("led", "LED Behavior", led, &b.led_choices) } else { ("press", "Button Behavior", press, &b.press_choices) };
                controls::hint(ui, label);
                let o: Vec<(i64, &str)> = all.iter().map(|p| (p.value, p.label.as_str())).collect();
                let mut v = now.unwrap_or_default();
                if controls::choice(ui, &format!("{label} of {name}"), &mut v, &o, 168.0) { want = set(f, label, json!(v)) }
            }
            Part::Place => if let Some(w) = place(ui, item, b, &name) { want = Some(w) },
        } } if i == 0 && waits { states::busy(ui) } }); if let Some(why) = why.take() { ui.horizontal(|ui| crate::engraving::mark(ui, &why)); } } if let Some(l) = &locked { match point.and_then(|p| p.bound.first()) {
            Some(b) => { ui.horizontal(|ui| { controls::hint(ui, "The colors are set at"); if controls::link(ui, &b.parts().0).on_hover_text("Go to its colors").clicked() { want = Some(go_to(b)) } }); }
            None => { controls::hint(ui, l); }
        } } if let Some(p) = point && let Some(w) = link(ui, cx, p, &name, Ends::Button, item.path.iter().rev().nth(1).map_or("", |p| &p.name)) { want = Some(w) } if let Some(h) = happens.as_ref().filter(|_| b.of == "keypad") && let Some(w) = scripts(ui, item.id, b.button, &name, h, point.map(|p| !p.bound.is_empty())) { want = Some(w) } }));
        ui.add_space(4.0);
    }
    want
}
/// How high a button of a keypad is and where it stands, and taking it off.
fn place(ui: &mut Ui, item: &Item, b: &Button, name: &str) -> Option<Want> {
    let (mut want, now) = (None, keys(item));
    let lay = |moves: Vec<(i64, i64, i64)>| Some(Want::Edit(Edit { op: "arrange_buttons", key: "layout".into(), label: format!("Place of {name}"), args: json!({ "id": item.id, "buttons": moves.iter().map(|m| json!({ "button": m.0, "to": m.1, "slots": m.2 })).collect::<Vec<_>>() }) }));
    let rocker = b.name.starts_with("Rocker ") && b.slots == 3;
    if b.slots > 0 && !rocker {
        let at = places(&now);
        let room = (b.button..PLACES.min(b.button + 3)).take_while(|i| at[*i as usize].is_none_or(|k| k.0 == b.button)).count() as i64;
        let sizes: Vec<(i64, String)> = (1..=room.max(b.slots)).map(|n| (n, if n == 1 { "1 Slot High".to_string() } else { format!("{n} Slots High") })).collect();
        let sizes: Vec<(i64, &str)> = sizes.iter().map(|(n, t)| (*n, t.as_str())).collect();
        let mut v = b.slots;
        controls::hint(ui, "Size");
        if controls::choice(ui, &format!("Size of {name}"), &mut v, &sizes, 110.0) { want = lay(vec![(b.button, b.button, v)]) }
        for (icon, way, up) in [(Icon::Up, "up", true), (Icon::Down, "down", false)] {
            let to = step(&now, b.button, up);
            if ui.add_enabled_ui(to.is_some(), |ui| controls::icon_button(ui, icon, &format!("Move {name} {way}"))).inner.clicked() && let Some(to) = to {
                want = lay(to.into_iter().map(|(k, p)| (k, p, now.iter().find(|n| n.0 == k).map_or(1, |n| n.1))).collect());
            }
        }
    }
    // What came as a pair goes as one.
    let what = if b.slots == 0 { "Down / Up" } else if rocker { "Rocker" } else { name };
    if controls::icon_button(ui, Icon::Delete, &format!("Delete {what}")).clicked() { want = Some(Want::RemoveButton(Some(b.button), what.into())) }
    want
}

/// Brightness presets: what a connected button can set the light to.
pub fn presets(ui: &mut Ui, item: &Item, busy: &impl Fn(&str) -> bool) -> Option<Want> {
    let mut want = None;
    controls::hint(ui, "Levels a connected button can set this light to. Every added preset makes a connection of its own.");
    ui.add_space(4.0);
    for p in &item.presets {
        let key = format!("preset.{}", p.id);
        ui.push_id(p.id, |ui| controls::row(ui, &p.name, |ui| {
            let id = ui.scope_id().with("level");
            let fixed = p.id == 10 || p.id == 2;
            if p.id != 10 && controls::icon_button(ui, Icon::Play, &format!("Test {}: sets the light to it now", p.name)).clicked() { want = Some(Want::Do("light_command", json!({ "id": item.id, "command": "SET_LEVEL", "level": p.level }), format!("{} set to {}%", item.name, p.level))) }
            if fixed { controls::hint(ui, if p.id == 2 { "0%" } else { "The level it had before" }); return }
            let mut v = ui.data(|d| d.get_temp::<i64>(id)).unwrap_or(p.level);
            // In a narrow page the rail is shorter: the number and the button after it stay whole.
            let wide = (ui.available_width() - 66.0 - if p.own { sizes().control + 8.0 } else { 0.0 }).clamp(50.0, 160.0);
            let s = controls::named(slider(ui, &mut v, wide, true), &format!("Level of {}", p.name));
            if s.changed() { ui.data_mut(|d| d.insert_temp(id, v)); }
            if v != p.level && !s.dragged() && !s.has_focus() && !busy(&key) {
                ui.data_mut(|d| d.remove::<i64>(id));
                want = Some(Want::Edit(Edit { op: "set_preset", key: key.clone(), label: format!("Preset {}", p.name), args: json!({ "id": item.id, "preset": p.id, "level": v }) }))
            }
            if p.own && controls::icon_button(ui, Icon::Delete, &format!("Delete {}", p.name)).clicked() { want = Some(Want::RemovePreset(p.id, p.name.clone())) }
            if busy(&key) { states::busy(ui) }
        }));
    }
    ui.add_space(6.0);
    if controls::button(ui, Icon::Add, "Add Preset...").clicked() { want = Some(Want::AddPreset) }
    want
}
