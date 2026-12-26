//! One device of the house to work by hand, away from its room: the window that a double-click in System Design opens, and
//! the tab of the same name on the page of a device. The controls are those of the Navigator page, for this device only:
//! a light, a thermostat, a fan, a shade, a lock or a relay, an alarm, a keypad, a camera with its live picture. Under them,
//! and alone for everything else, stands the panel that works the device itself ([`panel`]): never its room, and not the
//! remote of that room. Only a music service has nothing to press; it is played in a room.
use super::{Navigator, Question, Todo, Want, camera, panel, reach, room, things};
use crate::live::{Live, Room, Rooms, degrees};
use crate::media::data::{Can, Matrix};
use area::{Cx, LiveEvent, json};
use egui::Ui;
use kit::{Ask, Icon, controls, dialog, states};

/// The device: its item in the project, the driver it belongs to, and its name.
#[derive(Clone, PartialEq, Default, Debug)]
struct Device { id: i64, driver: i64, name: String }

#[derive(Default)]
pub struct Control {
    nav: Navigator,
    /// The window of this device is open.
    open: Option<Device>,
    /// What was shown last. Another one starts from its beginning.
    now: i64,
    /// The room a music service is played in.
    room: Option<i64>,
    panel: panel::Panel,
    /// Whether a TV or a player is on, and how loud: the house page does not know it.
    states: panel::States,
    look: Option<camera::Look>,
    /// The window needs room for a remote or a picture.
    wide: bool,
}

/// The device, alone in its room, and the room as it is.
fn find(live: &Live, d: &Device) -> Option<(Room, Room)> {
    let of = |fits: &dyn Fn(i64, i64) -> bool| live.now.rooms.iter().find_map(|r| {
        let mut one = r.clone();
        one.lights.retain(|x| fits(x.id, 0));
        one.climate.retain(|x| fits(x.id, 0));
        one.fans.retain(|x| fits(x.id, 0));
        one.others.retain(|x| fits(x.id, x.driver));
        (!(one.lights.is_empty() && one.climate.is_empty() && one.fans.is_empty() && one.others.is_empty())).then(|| (r.clone(), one))
    });
    of(&|id, _| id == d.id).or_else(|| of(&|_, driver| driver > 0 && (driver == d.id || driver == d.driver)))
}
fn said(r: &Room, id: i64) -> Option<String> {
    if let Some(t) = r.climate.iter().find(|t| t.id == id) {
        let mut out: Vec<String> = t.reading().map(|v| degrees(v, &t.scale)).into_iter().collect();
        let set = |v: Option<f64>| v.filter(|v| *v > 0.0).map(|v| degrees(v, &t.scale));
        match t.hvac_mode.as_str() {
            "" => {}
            "Off" => out.push("Off".into()),
            m => out.push(match (m, set(t.heat_setpoint), set(t.cool_setpoint), set(t.single_setpoint)) { ("Heat", Some(h), ..) => format!("Heat to {h}"), ("Cool", _, Some(c), _) => format!("Cool to {c}"), (_, Some(h), Some(c), _) => format!("{m} {h} to {c}"), (_, _, _, Some(s)) => format!("{m} to {s}"), _ => m.to_string() }),
        }
        return Some(out.join(", "));
    }
    if let Some(f) = r.fans.iter().find(|f| f.id == id) { return Some(match (f.runs(), f.speeds) { (Some(0), _) => "Off".into(), (Some(n), Some(top)) => format!("Speed {n} of {top}"), (Some(n), _) => format!("Speed {n}"), _ => f.on.map_or("", |on| if on { "On" } else { "Off" }).into() }) }
    let o = r.others.iter().find(|o| o.id == id)?;
    Some(if matches!(o.kind.as_str(), "shade" | "lock" | "sensor" | "relay" | "security") && !o.silent() { o.says().0 } else { String::new() })
}
/// `SET_SCENE` as words.
pub(super) fn plain(command: &str) -> String {
    let t = command.replace('_', " ");
    if t.chars().any(|c| c.is_lowercase()) { return t }
    if t.len() < 4 { return t }
    const LETTERS: [&str; 24] = ["AM", "AUX", "AV", "CBL", "CD", "CPU", "DVD", "DVR", "EQ", "FM", "HDMI", "HVAC", "ID", "IP", "IR", "LED", "PC", "RGB", "SAT", "TV", "URL", "USB", "VCR", "VGA"];
    let mut words: Vec<String> = t.split_whitespace().map(|w| { let word = w.trim_end_matches(|c: char| c.is_ascii_digit()); if LETTERS.contains(&word) { w.to_string() } else { w.to_lowercase() } }).collect();
    if let Some(c) = words.first_mut().and_then(|w| w.get_mut(0..1)) { c.make_ascii_uppercase() }
    words.join(" ")
}
/// Afterwards somebody can come in, or something is gone: asked first.
pub(super) fn grave(kind: &str, command: &str) -> bool {
    let c = command.to_lowercase();
    // A blind or a disc drawer lets nobody in.
    let harmless = kind == "shade" || c.starts_with("blinds_") || c.starts_with("louvers_") || c == "open_close";
    matches!(kind, "lock" | "relay" | "security") || (c.contains("open") && !harmless)
        || ["unlock", "reboot", "restart", "reset", "delete", "remove", "erase", "factory", "clear", "format", "firmware", "update_device", "leave", "unpair", "shutdown", "disarm", "arm_"].iter().any(|w| c.contains(w))
}

impl Control {
    /// Open the window of a device.
    pub fn open(&mut self, id: i64, driver: i64, name: &str) { self.open = Some(Device { id, driver, name: name.into() }); self.now = 0 }

    /// Called in every frame: the answers of what was pressed, the questions, and the window.
    pub fn show(&mut self, cx: &mut Cx) {
        self.nav.finish(cx);
        self.nav.left_alone(cx);
        self.nav.fresh(cx);
        if let Some(d) = self.open.clone() {
            let (ctx, mut close, mut wants) = (cx.ctx.clone(), false, Vec::new());
            let open = dialog::show(&ctx, &d.name, if self.wide { self.panel.need.clamp(640.0, (ctx.content_rect().width() - 60.0).max(640.0)) } else { 500.0 }, |ui| self.body(ui, cx, &d, &mut wants), |ui| close = controls::button(ui, Icon::None, "Close").clicked());
            // What leads to another page or item leaves nothing standing over it.
            if !open || close || wants.iter().any(|w| matches!(w, Want::Connections(_) | Want::System(_) | Want::Page(_))) { self.open = None; self.now = 0 }
            for w in wants { self.act(w, cx) }
        }
        if let Some((Question::Do(w), _)) = Ask::show(&mut self.nav.ask, cx.ctx) { self.act(*w, cx) }
        self.panel.work(cx);
    }
    fn act(&mut self, w: Want, cx: &mut Cx) { if let Want::Send(s) = w { self.panel.send(s) } else { self.nav.act(w, cx) } }
    /// The same controls on the page of the device. Not while its window is open: one of them is enough.
    pub fn page(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64, driver: i64, name: &str) {
        if self.open.is_some() { return }
        let mut wants = Vec::new();
        let d = Device { id, driver, name: name.into() };
        kit::scroll(ui, "control", |ui| controls::padded(ui, |ui| { let w = ui.available_width().min(900.0); ui.set_max_width(w); self.body(ui, cx, &d, &mut wants) }));
        for w in wants { self.act(w, cx) }
    }
    /// How devices are now, for a list of them. The house is read once for all, and followed after that.
    pub fn follow(&mut self, cx: &Cx) { self.states.follow(cx); if let Some(r) = cx.ops.read::<Rooms>("navigator", "rooms", json!({})).value { self.nav.live.take(&r) } }
    /// In a few words: "71\u{b0}F, Heat to 68", "Locked", "Speed 2 of 4". Nothing for one that does not say.
    pub fn now(&self, id: i64) -> Option<String> { let r = &self.nav.live.now.rooms; r.iter().find_map(|r| said(r, id)).filter(|t| !t.is_empty()).or_else(|| self.states.now(id)) }
    pub fn on_event(&mut self, e: &LiveEvent) { self.panel.hear(e); self.states.hear(e); if self.nav.live.event(e) { self.nav.stale = Some(std::time::Instant::now()) } }

    fn body(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Device, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Rooms>("navigator", "rooms", json!({}));
        let Some(rooms) = read.show(ui, cx.ops, "Asking the controller how it is...") else { return };
        self.nav.live.take(&rooms);
        let found = find(&self.nav.live, d);
        if self.now != d.id {
            (self.now, self.room, self.look, self.wide) = (d.id, None, None, true);
            self.nav.view = room::View::default();
            self.nav.view.one = true;
            if let Some((home, _)) = &found { self.nav.tree.select(home.id) }
        }
        let locked = crate::look_only(cx.ops);
        if locked { states::note(ui, Icon::Lock, crate::LOOK_ONLY) }
        let Some((home, one)) = found else {
            // The house page does not know it: a device of a kind that has no page there. The panel does not need one.
            self.panel.show(ui, cx, d.id, Some(d.driver), "", false, locked, wants);
            return;
        };
        let kind = one.others.first().map(|o| o.kind.clone()).unwrap_or_default();
        let mut apart = true;
        if kind == "camera" {
            // A picture changes nothing, so a system that is look only shows it too.
            let busy = self.nav.jobs.running(|t| matches!(t, Todo::Camera { .. }));
            let o = &one.others[0];
            self.look.get_or_insert_with(|| camera::Look::new(o.id, o.name.clone())).inside(ui, cx, busy, wants);
        } else {
            let net = if one.others.iter().any(|o| o.silent()) { reach::Reach::read(cx.ops) } else { Default::default() };
            let Navigator { view, jobs, .. } = &mut self.nav;
            let busy = |on: i64| jobs.running(|t| matches!(t, Todo::Do { on: o, .. } if *o == on));
            ui.add_enabled_ui(!locked, |ui| {
                if !(one.lights.is_empty() && one.climate.is_empty() && one.fans.is_empty()) || kind == "shade" { view.comfort(ui, &one, &net, cx.ops, &busy, wants) }
                else if matches!(kind.as_str(), "lock" | "relay" | "sensor") { things::doors(ui, &one, &net, &mut view.waits, &busy, wants) }
                else if kind == "security" && !one.others[0].state.is_empty() { things::alarm(ui, &one, &mut view.pad, &busy, wants) }
                else if one.others.iter().any(|o| !o.buttons.is_empty()) { view.others(ui, &one, &[], wants) }
                else { apart = false }
            });
        }
        let any = self.panel.show(ui, cx, d.id, Some(d.driver), &kind, apart, locked, wants);
        if kind == "av" && !any { ui.add_enabled_ui(!locked, |ui| self.plays(ui, cx, one.others[0].id, &home, wants)); }
    }

    /// A music service takes no command itself: it is started in a room.
    fn plays(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64, home: &Room, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Matrix>("media", "matrix", json!({}));
        if read.value.is_none() && read.error.is_none() { states::busy(ui); return }
        let mut rooms: Vec<(i64, String, Can)> = read.value.iter().flat_map(|m| { let s = m.sources.iter().find(|s| s.item.id == id); m.rooms.iter().filter_map(move |r| Some((r.id, r.name.clone(), *s?.rooms.get(&r.id.to_string()).filter(|c| c.watch || c.listen)?))) }).collect();
        // A TV or a receiver is no source: it works for the room it stands in.
        if rooms.is_empty() { rooms.push((home.id, home.name.clone(), Can::default())) }
        let Navigator { live, view, jobs, .. } = &mut self.nav;
        let on = |r: i64| live.room(r).is_some_and(|r| r.av.playing() == Some(id));
        let first = rooms.iter().find(|r| on(r.0)).or_else(|| rooms.iter().find(|r| r.0 == home.id)).unwrap_or(&rooms[0]).0;
        let mut at = self.room.filter(|a| rooms.iter().any(|r| r.0 == *a)).unwrap_or(first);
        if rooms.len() > 1 {
            let list: Vec<(i64, &str)> = rooms.iter().map(|r| (r.0, r.1.as_str())).collect();
            controls::row(ui, "Room", |ui| controls::choice(ui, "Room", &mut at, &list, 240.0));
        }
        self.room = Some(at);
        let can = rooms.iter().find(|r| r.0 == at).map(|r| r.2).unwrap_or_default();
        let Some(r) = live.room(at) else { return };
        controls::hint(ui, &match r.av.playing() { None => format!("{} is off.", r.name), Some(p) if p == id => format!("{} plays this now.", r.name), Some(p) => format!("{} plays {} now.", r.name, live.name(p)) });
        let busy = jobs.running(|t| matches!(t, Todo::Do { on, .. } if *on == r.id));
        ui.horizontal(|ui| {
            for (may, icon, text, kind) in [(can.watch, Icon::Tv, "Watch", "watch"), (can.listen, Icon::Music, "Listen", "listen")] {
                if may && controls::button(ui, icon, text).on_hover_text(format!("{text} to it in {}", r.name).replace("Watch to it", "Watch it")).clicked() { wants.push(Want::Do { op: "select", args: json!({ "room": r.id, "device": id, "kind": kind }), on: r.id, done: String::new() }) }
            }
            if r.av.playing().is_some() && controls::button(ui, Icon::Power, "Room off").clicked() { wants.push(room::turn_off(r)) }
            if busy { states::busy(ui) }
        });
        view.volume(ui, r, busy, wants);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_read_as_words_and_the_grave_ones_ask() {
        assert_eq!([plain("ON"), plain("INPUT_SELECT"), plain("Power_On")], ["ON", "Input select", "Power On"]);
        assert!(grave("lock", "TOGGLE") && grave("", "FACTORY_RESET") && grave("", "UNLOCK") && !grave("av", "PLAY") && !grave("shade", "OPEN") && !grave("", "BLINDS_OPEN"));
    }
}
