//! A room as it is now, and the table of the whole house.
use super::reach::Reach;
use super::windows::Which;
use super::{NOW_PLAYING, Own, SESSIONS, Source, Sources, Want, things, trouble};
use crate::live::{self, Climate, Live, Room, degrees};
use area::{Loaded, Ops, Value, json};
use serde::Deserialize;
use egui::{Align, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use kit::controls::{self, Tone};
use kit::theme::{medium, semibold, small};
use kit::{Column, Icon, Table, Waits, colors, sizes, states};
use std::time::{Duration, Instant};

const HOUSE: &[Column] = &[Column::new("room", "Room", 150.0).grow(), Column::new("playing", "Playing", 150.0).grow(), Column::new("volume", "Volume", 72.0).right(), Column::new("lights", "Lights on", 82.0).right(), Column::new("open", "Open or unlocked", 160.0).grow(), Column::new("temp", "Temperature", 98.0).right(), Column::new("floor", "Floor", 100.0)];
/// For a narrow window: the tree beside it tells the floor, and what gives way is not the name of the room.
const NARROW: &[Column] = &[Column::new("room", "Room", 132.0), Column::new("playing", "Playing", 100.0).grow(), Column::new("volume", "Volume", 72.0).right(), Column::new("lights", "Lights on", 74.0).right(), Column::new("open", "Open", 100.0).grow(), Column::new("temp", "Temperature", 92.0).right()];

/// What a room plays and which way it takes (`media/now`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Path { pub audio_path: Option<Vec<Stop>>, pub video_path: Option<Vec<Stop>>, pub audio_path_raw: Option<String>, pub video_path_raw: Option<String>, /** The channel, station or album that is on. */ pub media: Option<Playing>, pub media_variable: Option<i64> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Playing { pub kind: String, pub id: i64, pub name: String, pub location: String }
/// What the room can play by name (`media/library`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Library { pub lists: Vec<Shelf> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Shelf { pub key: String, pub label: String, pub rows: Vec<Value> }
impl Shelf {
    pub(super) fn kind(&self) -> &'static str { match self.key.as_str() { "albums" => "album", "movies" => "movie", "stations" => "station", _ => "channel" } }
}
impl Library {
    /// One channel, station, album or movie, and its name.
    pub(super) fn find(&self, kind: &str, id: i64) -> Option<(&Value, String)> { self.lists.iter().filter(|l| l.kind() == kind).flat_map(|l| &l.rows).find(|e| number(e, "id") == id).map(|e| (e, titled(e).to_string())) }
}
fn number(e: &Value, k: &str) -> i64 { e[k].as_i64().or_else(|| e[k].as_str()?.trim().parse().ok()).unwrap_or(0) }
fn words<'a>(e: &'a Value, k: &str) -> &'a str { e[k].as_str().unwrap_or("").trim() }
fn titled(e: &Value) -> &str { let t = words(e, "title"); if t.is_empty() { words(e, "name") } else { t } }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Stop { pub id: i64, pub name: String, pub known: bool }
/// What the page of a room needs beside the room.
pub struct Around<'a> { pub sources: &'a Loaded<Sources>, pub path: Option<&'a Path>, pub library: Option<&'a Library>, pub net: &'a Reach, pub ops: &'a Ops, pub busy: &'a dyn Fn(i64) -> bool }

const OFF: &str = "Turn the Room Off";
pub const OFF_DOES: &str = "Turns off what this room watches and listens to. This works on the real house. Undo starts it again.";
/// The same from everywhere: at once, said, and Undo starts it again.
pub fn turn_off(r: &Room) -> Want { Want::Do { op: "room_off", args: json!({ "room": r.id }), on: r.id, done: format!("{} is off", r.name) } }
/// A right-click switches no lights by itself: it asks first.
fn ask_lights(r: &Room, on: bool) -> Want {
    let word = if on { "on" } else { "off" };
    let lights = match r.lights.len() { 1 => "the light".into(), n => format!("all {n} lights") };
    Want::Sure { title: format!("All lights {word}"), text: format!("Turn {word} {lights} in {}? This works on the real house. Undo gives every light its level back.", r.name), yes: format!("Turn {word}"), then: Box::new(all_lights(r, on)) }
}
/// The commands of a room on its right-click, in the tree and in the table.
pub fn actions(ui: &mut Ui, r: &Room, wants: &mut Vec<Want>) {
    use kit::menu::item_with;
    if item_with(ui, Icon::Power, OFF, "", None, if r.av.playing().is_some() { "" } else { "Nothing is playing in this room" }).on_hover_text(OFF_DOES).clicked() { wants.push(turn_off(r)) }
    let none = if r.lights.is_empty() { "This room has no lights" } else { "" };
    if item_with(ui, Icon::Light, "All lights on...", "", None, none).clicked() { wants.push(ask_lights(r, true)) }
    if item_with(ui, Icon::Moon, "All lights off...", "", None, none).clicked() { wants.push(ask_lights(r, false)) }
}

#[derive(Default)]
pub struct View {
    house: Table,
    /// The slider that is being moved, and its value. Sent when it is let go.
    moving: Option<(i64, f32)>,
    /// The slider that was let go: device, value, the value before it, when. Shown until the controller reports a change.
    sent: Option<(i64, f32, f32, Instant)>,
    hidden: bool,
    /// The lists of channels, stations and albums that are open in full, and what is looked for in them.
    whole: Vec<String>,
    find: String,
    /// The name of what was started last, for the title of its undo step.
    started: String,
    pub(super) pad: things::Keypad,
    /// Only one device is shown: nothing about "all".
    pub(super) one: bool,
    hue: super::hue::Hue,
    /// Switches that show what was asked for until the device says it.
    pub(super) waits: Waits<i64, bool>,
}

pub fn all_lights(r: &Room, on: bool) -> Want {
    Want::Do { op: "lights_all", args: json!({ "room": r.id, "on": on }), on: r.id, done: format!("All lights {} in {}", if on { "on" } else { "off" }, r.name) }
}

impl View {
    pub fn house(&mut self, ui: &mut Ui, live: &Live, wants: &mut Vec<Want>) {
        let rooms = &live.now.rooms;
        if rooms.is_empty() {
            if states::offer(ui, Icon::Room, "This project has no rooms", "Rooms are made in System Design. They stand here as soon as there is one.", &[(Icon::AreaSystem, "Add rooms in System Design")]).is_some() { wants.push(Want::Page("system")) }
            return
        }
        let cols = if ui.available_width() < 820.0 { NARROW } else { HOUSE };
        let out = self.house.view(cols, rooms.len(), |r| rooms[r].id).single().text(|r, c| {
            let r = &rooms[r];
            match c {
                0 => r.name.as_str().into(),
                1 => r.av.playing().map(|d| live.name(d)).unwrap_or_default().into(),
                2 => match (r.av.playing(), r.av.level(), r.av.muted) { (None, ..) => "".into(), (_, _, Some(true)) => "muted".into(), (_, Some(v), _) => v.to_string().into(), _ => "".into() },
                3 => if r.lights.is_empty() { "".into() } else { format!("{} of {}", r.lights_on(), r.lights.len()).into() },
                4 => r.others.iter().filter(|o| o.open_now()).map(|o| if o.kind == "lock" || o.kind == "security" { format!("{} {}", o.name, o.says().0.to_lowercase()) } else { o.name.clone() }).collect::<Vec<_>>().join(", ").into(),
                5 => r.temperature().unwrap_or_default().into(),
                _ => r.floor.clone().unwrap_or_default().into(),
            }
        }).icon(|r| (Icon::Room, (rooms[r].lights_on() == 0 && rooms[r].av.playing().is_none()).then(|| colors().grey))).tone(|r| rooms[r].hidden.then(|| colors().muted)).show(ui);
        if out.changed && let Some(id) = self.house.one() { wants.push(Want::Aim(id)) }
        if let Some(id) = out.activated { wants.push(Want::Open(id)) }
        out.menu(|ui, id| {
            let Some(r) = live.room(id) else { return };
            if kit::menu::item(ui, Icon::Open, "Open", "Enter").clicked() { wants.push(Want::Open(id)) }
            actions(ui, r, wants);
        });
    }

    pub fn room(&mut self, ui: &mut Ui, live: &Live, r: &Room, around: Around, wants: &mut Vec<Want>) {
        let (sources, busy) = (around.sources, around.busy);
        let net = around.net;
        let nothing = |ui: &mut Ui, wants: &mut Vec<Want>| { controls::hint(ui, "Nothing to watch or listen to is connected to this room."); connect(ui, r, wants) };
        kit::scroll(ui, "room", |ui| controls::padded(ui, |ui| {
            // Everything is shown as it is, and nothing can be worked.
            if crate::look_only(around.ops) { states::note(ui, Icon::Lock, crate::LOOK_ONLY); ui.disable() }
            let wide = ui.available_width() > 860.0;
            // A room without a TV or music starts with its lights.
            let quiet = r.av.playing().is_none() && sources.value.as_ref().is_some_and(|s| s.watch.is_empty() && s.listen.is_empty());
            // Gear the homeowner's menus hide stays behind the switch of the sources, in this list too.
            let unseen: Vec<i64> = sources.value.as_ref().filter(|_| !self.hidden).map(|s| s.hidden.clone()).unwrap_or_default();
            if quiet && !wide {
                self.comfort(ui, r, net, around.ops, busy, wants);
                things::alarm(ui, r, &mut self.pad, busy, wants);
                things::doors(ui, r, net, &mut self.waits, busy, wants);
                self.others(ui, r, &[], wants);
                controls::card(ui, "Watch and listen", |ui| nothing(ui, wants));
            } else if wide {
                ui.columns(2, |c| {
                    if quiet { controls::card(&mut c[0], "Watch and listen", |ui| nothing(ui, wants)); } else { self.play(&mut c[0], live, r, &around, wants); }
                    things::alarm(&mut c[0], r, &mut self.pad, busy, wants);
                    things::doors(&mut c[0], r, net, &mut self.waits, busy, wants);
                    self.others(&mut c[0], r, if quiet { &[] } else { &unseen }, wants);
                    self.comfort(&mut c[1], r, net, around.ops, busy, wants);
                });
            } else {
                self.play(ui, live, r, &around, wants);
                self.comfort(ui, r, net, around.ops, busy, wants);
                things::alarm(ui, r, &mut self.pad, busy, wants);
                things::doors(ui, r, net, &mut self.waits, busy, wants);
                self.others(ui, r, &unseen, wants);
            }
        }));
    }

    /// Watch, listen, volume.
    fn play(&mut self, ui: &mut Ui, live: &Live, r: &Room, around: &Around, wants: &mut Vec<Want>) {
        let (sources, busy) = (around.sources, around.busy);
        let c = colors();
        let on = r.av.playing();
        controls::card(ui, "Watch and listen", |ui| {
            ui.horizontal(|ui| {
                if on.is_some() { Icon::Play } else { Icon::Power }.show_with(ui, 20.0, if on.is_some() { c.ok } else { c.faint });
                let media = on.and(around.path).and_then(|p| p.media.as_ref()).filter(|m| !m.name.is_empty());
                let words = match (on, media) { (Some(d), Some(m)) => format!("{}: {}", live.name(d), m.name), (Some(d), None) => live.name(d), (None, _) => "Off".into() };
                ui.add(egui::Label::new(RichText::new(words).font(FontId::new(sizes().title, semibold())).color(c.strong)).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if controls::button_with(ui, Icon::Power, OFF, Tone::Normal, on.is_some(), "Nothing is playing").on_hover_text(OFF_DOES).clicked() { wants.push(turn_off(r)) }
                    if busy(r.id) { states::busy(ui) }
                });
            });
            if on.is_some() && let Some(p) = around.path { way(ui, "Sound", &p.audio_path, &p.audio_path_raw, r, wants); way(ui, "Picture", &p.video_path, &p.video_path_raw, r, wants) }
            self.volume(ui, r, busy(r.id), wants);
            ui.add_space(4.0);
            match (&sources.value, &sources.error) {
                (Some(s), _) => {
                    if s.menus_read == Some(false) { states::note(ui, Icon::Warning, "The room's menus could not be read. This is everything that is connected.") }
                    self.tiles(ui, live, ("Watch", "watch"), (&s.watch, &s.watch_own, &s.watch_also), r, r.av.video, wants);
                    self.tiles(ui, live, ("Listen", "listen"), (&s.listen, &s.listen_own, &s.listen_also), r, r.av.audio, wants);
                    if let Some(l) = around.library { self.shelves(ui, live, r, l, on.and(around.path).and_then(|p| p.media.as_ref()), wants) }
                    let tiles = s.watch.iter().chain(&s.listen);
                    let more = r.others.iter().filter(|o| s.hidden.contains(&o.id) && !tiles.clone().any(|t| t.id == o.id)).count();
                    let hidden = tiles.filter(|s| s.hidden).count() + more;
                    if hidden > 0 { controls::switch(ui, &mut self.hidden, &format!("Also what the homeowner does not see ({hidden})")); }
                }
                (None, Some(e)) if !sources.busy => if trouble(ui, &e.message) { around.ops.refresh("navigator/sources") },
                _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the menu...") }); }
            }
        });
    }

    /// The title of what `play` starts, for its undo step.
    pub fn title(&self, _: &Value) -> String { if self.started.is_empty() { "what plays".into() } else { self.started.clone() } }

    /// The channels, stations, albums and movies the homeowner can pick here. One click plays it.
    fn shelves(&mut self, ui: &mut Ui, live: &Live, r: &Room, l: &Library, now: Option<&Playing>, wants: &mut Vec<Want>) {
        /// As many as show before the rest is asked for.
        const FEW: usize = 8;
        let lists: Vec<&Shelf> = l.lists.iter().filter(|s| !s.rows.is_empty()).collect();
        if lists.iter().any(|s| s.rows.len() > FEW) { ui.add_space(4.0); controls::search(ui, &mut self.find, "Find a channel, station or album", 240.0); } else { self.find.clear() }
        let find = self.find.trim().to_lowercase();
        for s in lists {
            controls::heading(ui, &s.label);
            let mut rows: Vec<&Value> = s.rows.iter().filter(|e| find.is_empty() || format!("{} {} {} {}", titled(e), words(e, "location"), words(e, "artist"), words(e, "genre")).to_lowercase().contains(&find)).collect();
            if rows.is_empty() { controls::hint(ui, "Nothing here matches."); continue }
            let broadcast = matches!(s.kind(), "channel" | "station");
            rows.sort_by(|a, b| { let k = |e: &Value| (if broadcast { words(e, "location").parse::<f64>().unwrap_or(f64::MAX) } else { 0.0 }, titled(e).to_lowercase()); k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal) });
            let all = self.whole.contains(&s.key) || !find.is_empty();
            let shown = if all { rows.len().min(200) } else { rows.len().min(FEW) };
            let gap = 6.0;
            let n = ((ui.available_width() + gap) / (170.0 + gap)).floor().max(1.0);
            let w = (ui.available_width() - gap * (n - 1.0)) / n;
            ui.push_id(&s.key, |ui| ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(gap - 0.01, gap);
                for e in &rows[..shown] {
                    let id = number(e, "id");
                    let from = live.name(number(e, "device_id"));
                    let sub = if broadcast { format!("{}, {from}", words(e, "location")) } else if words(e, "artist").is_empty() { from } else { words(e, "artist").to_string() };
                    let icon = match s.kind() { "channel" => Icon::Satellite, "station" => Icon::Tuner, "album" => Icon::Album, _ => Icon::Film };
                    let on = now.is_some_and(|m| m.kind == s.kind() && m.id == id);
                    if card(ui, w - 0.5, Face { icon, ink: icon.hue(), name: titled(e), sub: &sub, text: colors().text, on }).clicked() {
                        self.started = titled(e).to_string();
                        wants.push(Want::Do { op: "play", args: json!({ "room": r.id, "kind": s.kind(), "id": id }), on: r.id, done: String::new() })
                    }
                }
            }));
            if rows.len() > shown || all && find.is_empty() && rows.len() > FEW {
                let word = if all && rows.len() <= shown { "Show fewer".to_string() } else if all { format!("{} more: type into the find box", rows.len() - shown) } else { format!("Show all {}", rows.len()) };
                if controls::button_with(ui, Icon::None, &word, Tone::Quiet, true, "").clicked() { if let Some(at) = self.whole.iter().position(|k| *k == s.key) { self.whole.remove(at); } else { self.whole.push(s.key.clone()) } }
            }
        }
    }

    /// The last change was taken.
    pub fn went(&mut self, on: i64) { self.pad.taken(on) }
    /// The last change was refused: show what the controller reports.
    pub fn failed(&mut self, on: Option<i64>) { self.sent = None; if let Some(id) = on { self.waits.drop(&id) } }
    /// The same for the alarm. True when its card says why: it goes away there with the next try.
    pub fn refused(&mut self, r: Option<&Room>, on: i64, why: &str) -> bool { r.and_then(|r| r.others.iter().find(|o| o.id == on)).is_some_and(|o| self.pad.refused(on, &o.state, why)) }

    pub(super) fn volume(&mut self, ui: &mut Ui, r: &Room, starting: bool, wants: &mut Vec<Want>) {
        const OFF: &str = "Nothing is playing in this room";
        let playing = r.av.playing().is_some();
        let send = |args| Want::Do { op: "volume", args, on: -r.id, done: String::new() };
        ui.horizontal(|ui| {
            let muted = playing && r.av.muted == Some(true);
            if tool(ui, playing, OFF, |ui| controls::icon_toggle(ui, if muted { Icon::Mute } else { Icon::Speaker }, if muted { "Unmute" } else { "Mute" }, muted)) { wants.push(Want::Do { op: "mute", args: json!({ "room": r.id, "on": !muted }), on: -r.id, done: String::new() }) }
            if tool(ui, playing, OFF, |ui| controls::icon_button(ui, Icon::Remove, "Volume down one step")) { self.forget(r); wants.push(send(json!({ "room": r.id, "step": "down" }))) }
            let known = r.av.level().filter(|_| playing);
            // A level can only be set when the room says its volume takes one.
            if r.av.discrete_volume == Some(true) && let Some(v) = known {
                let w = (ui.available_width() - 140.0).clamp(80.0, 260.0);
                if let Some(v) = self.slider(ui, -r.id, "Volume", v as f32, w, 100.0) { wants.push(send(json!({ "room": r.id, "level": v }))) }
            }
            if tool(ui, playing, OFF, |ui| controls::icon_button(ui, Icon::Add, "Volume up one step")) { self.forget(r); wants.push(send(json!({ "room": r.id, "step": "up" }))) }
            // Between two sources the room still tells the volume of the old one.
            if starting { controls::hint(ui, "..."); } else if let Some(v) = known { controls::hint(ui, &format!("{:.0}%", self.at(-r.id, v as f32))); if muted { ui.label(RichText::new("Muted").font(FontId::new(sizes().font, kit::theme::medium())).color(colors().warn)); } } else if playing { controls::hint(ui, if r.av.volume_device.is_some_and(|d| d > 0) { "No volume reported yet" } else { "This room reports no volume" }); if muted { ui.label(RichText::new("Muted").font(FontId::new(sizes().font, kit::theme::medium())).color(colors().warn)); } }
        });
    }

    /// A step starts from what the room reports, not from where the slider was put.
    fn forget(&mut self, r: &Room) { self.sent.take_if(|s| s.0 == -r.id); }

    /// What a slider shows: where the hand is, then what was sent, then what the controller reports.
    pub(super) fn at(&self, id: i64, now: f32) -> f32 {
        if let Some(m) = self.moving.filter(|m| m.0 == id) { return m.1 }
        self.sent.filter(|s| s.0 == id && s.2 == now && s.3.elapsed() < Duration::from_secs(4)).map_or(now, |s| s.1)
    }

    /// A level from 0 to `top`. Returns the value once: when it is let go, or for an arrow key.
    pub(super) fn slider(&mut self, ui: &mut Ui, id: i64, name: &str, now: f32, width: f32, top: f32) -> Option<i64> {
        let c = colors();
        let (r, resp) = ui.allocate_exact_size(vec2(width, sizes().control), Sense::click_and_drag());
        let rail = Rect::from_center_size(r.center(), vec2(width - 16.0, 4.0));
        let mut out = None;
        if resp.is_pointer_button_down_on() && let Some(p) = resp.interact_pointer_pos() {
            self.moving = Some((id, ((p.x - rail.left()) / rail.width() * top).clamp(0.0, top).round()));
        } else if let Some((_, v)) = self.moving.take_if(|m| m.0 == id) { out = Some(v); resp.request_focus() }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let step = ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) as f32 - i.count_and_consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) as f32);
            if step != 0.0 { out = Some((self.at(id, now) + step * 5.0).clamp(0.0, top)) }
        }
        let out = out.filter(|v| (v - self.at(id, now)).abs() >= 0.5);
        if let Some(v) = out { self.sent = Some((id, v, now, Instant::now())); ui.ctx().request_repaint_after(Duration::from_secs(4)) }
        let v = self.at(id, now);
        resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), v as f64, name));
        let x = rail.left() + rail.width() * (v / top).min(1.0);
        let round = CornerRadius::same(2);
        ui.painter().rect_filled(rail, round, c.line_strong);
        ui.painter().rect_filled(Rect::from_min_max(rail.min, pos2(x, rail.bottom())), round, c.accent);
        let hot = resp.hovered() || resp.is_pointer_button_down_on() || resp.has_focus();
        ui.painter().circle(pos2(x, rail.center().y), if hot { 8.0 } else { 7.0 }, c.strong, Stroke::new(if resp.has_focus() { 2.0 } else { 1.0 }, if resp.has_focus() { c.focus } else { c.line }));
        resp.on_hover_text(format!("{name}: {v:.0}%"));
        out.map(|v| v as i64)
    }

    #[allow(clippy::too_many_arguments)]
    fn tiles(&mut self, ui: &mut Ui, live: &Live, (title, kind): (&'static str, &'static str), (list, own, also): (&[Source], &[Own], &[String]), r: &Room, now: Option<i64>, wants: &mut Vec<Want>) {
        ui.horizontal(|ui| {
            controls::heading(ui, title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if controls::named(controls::button_with(ui, Icon::None, "Change this menu...", Tone::Quiet, true, ""), &format!("Change this menu: {title}")).clicked() { wants.push(Want::Menu(kind)) });
        });
        let shown: Vec<&Source> = list.iter().filter(|s| self.hidden || !s.hidden).collect();
        // Now Playing and Sessions open here as they do on a screen of the house.
        let opens: Vec<(&Own, Which)> = own.iter().filter_map(|o| Some((o, match o.id { NOW_PLAYING => Which::Playing(r.id), SESSIONS => Which::Sessions(r.id), _ => return None }))).collect();
        let also: Vec<&str> = also.iter().map(String::as_str).filter(|a| !opens.iter().any(|o| o.0.name == *a)).collect();
        let more = |ui: &mut Ui| if !also.is_empty() { controls::hint(ui, &format!("Also in this menu: {}", also.join(", "))); };
        if shown.is_empty() {
            if list.is_empty() { controls::hint(ui, "Nothing is connected to this room for this."); connect(ui, r, wants) } else { controls::hint(ui, "Everything in this menu is hidden."); }
            if opens.is_empty() { return more(ui) }
        }
        let gap = 6.0;
        let n = ((ui.available_width() + gap) / (170.0 + gap)).floor().max(1.0);
        let w = (ui.available_width() - gap * (n - 1.0)) / n;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap - 0.01, gap);
            for s in shown {
                let on = r.av.playing().is_some() && now == Some(s.id);
                let from = s.room_name.as_deref().filter(|_| s.room != Some(r.id)).unwrap_or("");
                let t = tile(ui, w - 0.5, s, from, on);
                let play = || Want::Do { op: "select", args: json!({ "room": r.id, "device": s.id, "kind": kind }), on: r.id, done: String::new() };
                if t.clicked() { wants.push(play()) }
                kit::menu::context(&t, |ui| {
                    if kit::menu::item(ui, Icon::Play, "Play", "").clicked() { wants.push(play()) }
                    // What is in no menu cannot be shown or hidden there.
                    if s.in_menu == Some(true) && kit::menu::item(ui, if s.hidden { Icon::Add } else { Icon::Remove }, &if s.hidden { format!("Show in {title}") } else { format!("Hide from {title}") }, "").clicked() { wants.push(Want::ShowIn { room: r.id, id: s.id, name: s.name.clone(), menu: title, hidden: !s.hidden }) }
                    if kit::menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { wants.push(Want::System(s.id)) }
                });
            }
            for (o, which) in opens {
                let playing = r.av.playing().map(|d| live.name(d));
                let (icon, sub) = if o.id == NOW_PLAYING { (Icon::Music, playing.clone().unwrap_or_else(|| "nothing now".into())) } else { (Icon::Speaker, "what plays in the house".to_string()) };
                let on = o.id == NOW_PLAYING && playing.is_some();
                if card(ui, w - 0.5, Face { icon, ink: icon.hue(), name: &o.name, sub: &sub, text: colors().text, on: false }).on_hover_text(if on { "What plays here, its volume, and the rooms that play along" } else { "Rooms can be added and taken away" }).clicked() { wants.push(Want::Window(which)) }
            }
        });
        more(ui);
    }

    /// Lights, climate and fans.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn comfort(&mut self, ui: &mut Ui, r: &Room, net: &Reach, ops: &Ops, busy: &dyn Fn(i64) -> bool, wants: &mut Vec<Want>) {
        let c = colors();
        if !r.lights.is_empty() {
            controls::card(ui, "Lights", |ui| {
                if !self.one { ui.horizontal(|ui| {
                    controls::hint(ui, &format!("{} of {} on", r.lights_on(), r.lights.len()));
                    if busy(r.id) { states::busy(ui) }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if controls::button(ui, Icon::Moon, "All off").clicked() { wants.push(all_lights(r, false)) }
                        if controls::button(ui, Icon::Light, "All on").clicked() { wants.push(all_lights(r, true)) }
                    });
                }); }
                for l in &r.lights {
                    let on = l.on == Some(true);
                    line(ui, &l.name, |ui, at| { if on { Icon::Light.paint_filled(ui.painter(), at, 18.0, c.amber) } else { Icon::Light.paint(ui.painter(), at, 18.0, c.faint) } }, |ui, name| {
                        if !l.known { controls::hint(ui, "gives no state"); }
                        if let Some(sw) = self.waits.switch(ui, l.id, on, "", name) { wants.push(Want::Do { op: "light", args: json!({ "id": l.id, "on": sw }), on: l.id, done: String::new() }) }
                        if l.dimmable {
                            let now = l.level.unwrap_or(0.0) as f32;
                            ui.add_sized(vec2(38.0, 20.0), egui::Label::new(RichText::new(format!("{:.0}%", self.at(l.id, now))).font(small()).color(c.muted)));
                            if let Some(v) = self.slider(ui, l.id, &format!("{name} level"), now, 110.0, 100.0) { wants.push(Want::Do { op: "light", args: json!({ "id": l.id, "level": v }), on: l.id, done: String::new() }) }
                        }
                        if l.color { self.hue.button(ui, l, ops, wants) }
                        if busy(l.id) { states::busy(ui) }
                    });
                    if self.one && l.dimmable { ui.horizontal(|ui| { ui.add_space(26.0); for v in [10, 25, 50, 75, 100] { if controls::button(ui, Icon::None, &format!("{v}%")).clicked() { wants.push(Want::Do { op: "light", args: json!({ "id": l.id, "level": v }), on: l.id, done: String::new() }) } } }); }
                }
            });
        }
        for t in &r.climate { ui.push_id(t.id, |ui| climate(ui, t, r.temp_hidden, busy(t.id), wants)); }
        if !r.fans.is_empty() {
            controls::card(ui, "Fans", |ui| for f in &r.fans {
                let on = f.on == Some(true);
                line(ui, &f.name, |ui, at| Icon::Fan.paint(ui.painter(), at, 18.0, if on { c.sky } else { c.faint }), |ui, name| {
                    if let Some(sw) = self.waits.switch(ui, f.id, on, "", name) { wants.push(Want::Do { op: "fan", args: json!({ "id": f.id, "on": sw }), on: f.id, done: String::new() }) }
                    if tool(ui, f.ends(true).is_empty(), f.ends(true), |ui| controls::icon_button(ui, Icon::Add, &format!("{name} faster"))) { wants.push(Want::Do { op: "fan", args: json!({ "id": f.id, "step": "up" }), on: f.id, done: String::new() }) }
                    controls::hint(ui, &f.speed.map(|s| format!("{s:.0}")).unwrap_or_default());
                    if tool(ui, f.ends(false).is_empty(), f.ends(false), |ui| controls::icon_button(ui, Icon::Remove, &format!("{name} slower"))) { wants.push(Want::Do { op: "fan", args: json!({ "id": f.id, "step": "down" }), on: f.id, done: String::new() }) }
                    if busy(f.id) { states::busy(ui) }
                });
            });
        }
        things::shades(ui, r, net, busy, wants, |ui, o, now| {
            ui.add_sized(vec2(38.0, 20.0), egui::Label::new(RichText::new(format!("{:.0}%", self.at(o.id, now))).font(small()).color(c.muted)));
            self.slider(ui, o.id, &format!("{} level", o.name), now, 90.0, 100.0)
        });
        if r.lights.is_empty() && r.climate.is_empty() && r.fans.is_empty() && !r.others.iter().any(|o| o.kind == "shade") { controls::card(ui, "Comfort", |ui| { controls::hint(ui, "This room has no lights, thermostat, fan or shades."); }); }
    }

    /// Everything else in the room: seen here, set up elsewhere.
    pub(super) fn others(&mut self, ui: &mut Ui, r: &Room, unseen: &[i64], wants: &mut Vec<Want>) {
        let rest: Vec<_> = r.others.iter().filter(|o| !unseen.contains(&o.id)).filter(|o| match o.kind.as_str() { "shade" | "lock" | "relay" | "sensor" => false, "security" => o.state.is_empty(), _ => true }).collect();
        if rest.is_empty() { return }
        controls::card(ui, "Also in this room", |ui| {
            for o in rest {
                let icon = live::icon(&o.kind, &o.proxy);
                line(ui, &o.name, |ui, at| icon.paint(ui.painter(), at, 16.0, icon.hue()), |ui, name| {
                    if controls::icon_button(ui, Icon::Open, &format!("Show {name} in System Design")).clicked() { wants.push(Want::System(o.id)) }
                    if o.kind == "camera" { if controls::button(ui, Icon::Camera, "Show picture").clicked() { wants.push(Want::Camera(o.id, o.name.clone())) } } else { controls::hint(ui, live::kind_words(&o.kind)); }
                });
                if o.buttons.is_empty() { continue }
                // Pressed here as on the wall: the first thing a dealer tries on a new keypad.
                ui.push_id(("buttons", o.id), |ui| ui.horizontal_wrapped(|ui| {
                    ui.add_space(26.0);
                    for b in &o.buttons {
                        let press = controls::named(controls::button(ui, Icon::None, &b.name), &format!("Press {} on {}", b.name, o.name));
                        if press.on_hover_text(format!("Presses \"{}\" on {}, as a finger on the wall does", b.name, o.name)).clicked() { wants.push(Want::Do { op: "keypad", args: json!({ "id": o.id, "button": b.id }), on: o.id, done: String::new() }) }
                    }
                }));
            }
        });
    }
}

fn connect(ui: &mut Ui, r: &Room, wants: &mut Vec<Want>) { if controls::button(ui, Icon::AreaConnections, "Connect a source...").on_hover_text(format!("Opens Connections on {}", r.name)).clicked() { wants.push(Want::Connections(r.id)) } }

/// "Sound: Tuner > Receiver > Office". Each device opens in Connections.
fn way(ui: &mut Ui, what: &str, path: &Option<Vec<Stop>>, raw: &Option<String>, r: &Room, wants: &mut Vec<Want>) {
    match (path, raw) {
        (Some(p), _) if !p.is_empty() => { ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            controls::hint(ui, &format!("{what}:"));
            for d in p {
                if !d.known { controls::hint(ui, &live::gone(d.id)); }
                else if ui.add(egui::Button::new(RichText::new(&d.name).font(small()).color(colors().accent_hover)).frame(false).small()).on_hover_text(format!("Show the connections of {}", d.name)).clicked() { wants.push(Want::Connections(d.id)) }
                controls::hint(ui, ">");
            }
            controls::hint(ui, &r.name);
        }); }
        (None, Some(text)) => { ui.horizontal(|ui| { controls::hint(ui, live::NO_PATH); if controls::button_with(ui, Icon::Copy, "Copy it", Tone::Quiet, true, "").clicked() { wants.push(Want::Copy(text.clone())) } }); }
        _ => {}
    }
}

/// One device: icon, name, and its controls from the right edge inwards.
pub(super) fn line(ui: &mut Ui, name: &str, icon: impl FnOnce(&mut Ui, egui::Pos2), add: impl FnOnce(&mut Ui, &str)) {
    let (c, z) = (colors(), sizes());
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), z.row + 6.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
    ui.painter().hline(r.x_range(), r.top() - 1.0, Stroke::new(1.0, c.line));
    icon(ui, pos2(r.left() + 10.0, r.center().y));
    let mut u = ui.new_child(UiBuilder::new().id_salt(("line", name, r.top() as i32)).max_rect(r).layout(Layout::right_to_left(Align::Center)));
    u.spacing_mut().item_spacing.x = 6.0;
    add(&mut u, name);
    let end = u.min_rect().left() - 8.0;
    let g = ui.painter().layout_job(crate::clip(name, kit::theme::body(), c.text, (end - r.left() - 28.0).max(20.0)));
    ui.painter().galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, c.text);
}

/// A tool that only works while something plays; otherwise it is dim and says why.
fn tool(ui: &mut Ui, on: bool, why: &str, add: impl FnOnce(&mut Ui) -> egui::Response) -> bool {
    let resp = ui.add_enabled_ui(on, add).inner;
    let hit = on && resp.clicked();
    if !on { resp.on_disabled_hover_text(why); }
    hit
}

/// A source: big enough to hit with a finger.
fn tile(ui: &mut Ui, w: f32, s: &Source, from: &str, on: bool) -> egui::Response {
    let c = colors();
    let icon = live::icon(&s.kind, &s.proxy);
    let why = if s.in_menu == Some(false) { "connected, not in the menu" } else { "hidden in the menu" };
    let sub = if s.hidden { if from.is_empty() { why.to_string() } else { format!("{from}, {why}") } } else { from.to_string() };
    card(ui, w, Face { icon, ink: if s.hidden { c.faint } else { icon.hue() }, name: &s.name, sub: &sub, text: if s.hidden { c.muted } else { c.text }, on })
}
/// What stands on a tile.
struct Face<'a> { icon: Icon, ink: egui::Color32, name: &'a str, sub: &'a str, text: egui::Color32, on: bool }
fn card(ui: &mut Ui, w: f32, f: Face) -> egui::Response {
    let (c, z) = (colors(), sizes());
    let (r, resp) = ui.allocate_exact_size(vec2(w, z.control + 14.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, f.on, f.name));
    let fill = if f.on { c.accent_soft } else if resp.is_pointer_button_down_on() { c.press } else if resp.hovered() { c.hover } else { c.pane };
    ui.painter().rect(r, CornerRadius::same(7), fill, Stroke::new(1.0, if f.on { c.accent } else if resp.has_focus() { c.focus } else { c.line }), StrokeKind::Inside);
    f.icon.paint(ui.painter(), pos2(r.left() + 18.0, r.center().y), 18.0, f.ink);
    let text = Rect::from_min_max(pos2(r.left() + 34.0, r.top()), pos2(r.right() - 6.0, r.bottom()));
    let g = ui.painter().layout_job(crate::clip(f.name, FontId::new(z.font, medium()), f.text, text.width()));
    if f.sub.is_empty() { ui.painter().galley(pos2(text.left(), text.center().y - g.size().y / 2.0), g, f.text); }
    else {
        let d = ui.painter().layout_job(crate::clip(f.sub, small(), c.muted, text.width()));
        let top = text.center().y - (g.size().y + d.size().y) / 2.0;
        let h = g.size().y;
        ui.painter().galley(pos2(text.left(), top), g, f.text);
        ui.painter().galley(pos2(text.left(), top + h), d, c.muted);
    }
    resp
}

fn climate(ui: &mut Ui, t: &Climate, hidden: bool, busy: bool, wants: &mut Vec<Want>) {
    let c = colors();
    let send = |k: &str, v: area::Value| Want::Do { op: "climate", args: { let mut a = json!({ "id": t.id }); a[k] = v; a }, on: t.id, done: String::new() };
    controls::card(ui, &t.name, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t.reading().map(|v| degrees(v, &t.scale)).unwrap_or_else(|| "--".into())).font(FontId::new(26.0, semibold())).color(c.strong));
            ui.vertical(|ui| {
                let mut words = Vec::new();
                if !t.hvac_state.is_empty() { words.push(format!("running: {}", t.hvac_state.to_lowercase())) }
                if let Some(h) = t.humidity.filter(|h| !t.away() && *h > 0.0) { words.push(format!("humidity {h:.0}%")) }
                if let Some(o) = t.outdoor_temperature.filter(|o| !t.away() && t.has_outdoor != Some(false) && (*o != 0.0 || t.scale == "C")) { words.push(format!("outside {}", degrees(o, &t.scale))) }
                controls::hint(ui, &words.join(", "));
                if hidden { controls::hint(ui, "Hidden from the homeowner in this room"); }
            });
            if busy { states::busy(ui) }
        });
        if t.away() { states::note(ui, Icon::Warning, "The controller cannot reach this thermostat, so it cannot be changed now.") }
        if !t.message.is_empty() { controls::hint(ui, &t.message); }
        ui.add_enabled_ui(!t.away(), |ui| {
        if let Some(v) = t.one().filter(|_| !t.away()) {
            controls::row(ui, "Set to", |ui| {
                // What was asked for counts until the thermostat says it: three quick clicks are three steps.
                let id = egui::Id::unique(("set to", t.id));
                let asked = ui.data(|d| d.get_temp::<(f64, Instant)>(id)).filter(|a| a.1.elapsed() < Duration::from_secs(4)).map_or(v, |a| a.0);
                let by = if t.scale == "C" { 0.5 } else { 1.0 };
                let mut to = None;
                if controls::icon_button(ui, Icon::Remove, "Set to: lower").clicked() { to = Some(asked - by) }
                let (at, _) = ui.allocate_exact_size(vec2(64.0, sizes().control), Sense::hover());
                ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, degrees(asked, &t.scale), FontId::new(sizes().title, medium()), c.text);
                if controls::icon_button(ui, Icon::Add, "Set to: higher").clicked() { to = Some(asked + by) }
                if let Some(to) = to { ui.data_mut(|d| d.insert_temp(id, (to, Instant::now()))); wants.push(send("single_setpoint", json!(to))) }
                if asked != v { ui.ctx().request_repaint_after(Duration::from_secs(1)) }
            });
        }
        for (label, v, up, down) in [("Heat to", t.heat_setpoint, "heat_up", "heat_down"), ("Cool to", t.cool_setpoint, "cool_up", "cool_down")] {
            let Some(v) = v.filter(|_| !t.away() && t.one().is_none()) else { continue };
            controls::row(ui, label, |ui| {
                if controls::icon_button(ui, Icon::Remove, &format!("{label}: lower")).clicked() { wants.push(send("nudge", json!(down))) }
                let (at, _) = ui.allocate_exact_size(vec2(64.0, sizes().control), Sense::hover());
                ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, degrees(v, &t.scale), FontId::new(sizes().title, medium()), c.text);
                if controls::icon_button(ui, Icon::Add, &format!("{label}: higher")).clicked() { wants.push(send("nudge", json!(up))) }
            });
        }
        for (label, now, list, arg) in [("Mode", &t.hvac_mode, &t.hvac_modes, "hvac_mode"), ("Fan", &t.fan_mode, &t.fan_modes, "fan_mode"), ("Hold", &t.hold_mode, &t.hold_modes, "hold_mode")] {
            // "-" is how a driver says that it has none.
            if list.iter().all(|m| m.trim().is_empty() || m == "-") { continue }
            controls::row(ui, label, |ui| {
                let mut v = now.clone();
                let options: Vec<(String, &str)> = list.iter().map(|m| (m.clone(), m.as_str())).collect();
                if controls::choice(ui, label, &mut v, &options, 160.0) { wants.push(send(arg, json!(v))) }
            });
        }
        });
    });
}
