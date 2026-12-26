//! Media Sessions: what plays now with its volume, mute and rooms, and the top of the volume slider.
use crate::work::{Plan, Work, b, i, list, s};
use crate::parts::small;
use area::{Cx, Msg, Value, json};
use egui::{RichText, Ui};
use kit::props::Kind;
use kit::{Icon, Prop, Props, colors, controls, menu, sizes, states};

/// A volume that was moved. It is sent when it has stood still for a moment, and stays on screen while the house gets there.
struct Held { name: String, value: i64, at: f64, sent: bool }
#[derive(Default)]
pub struct Sessions { grid: Props, held: Option<Held>, busy: bool }

impl Sessions {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(v) = cx.ops.read::<Value>("agents", "media_sessions", json!({})).show(ui, cx.ops, "Reading what plays...") else { return };
        let all = list(&v, "sessions");
        self.busy = work.any();
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Power, "Turn all rooms off", controls::Tone::Normal, !all.is_empty() || !b(&v, "seen"), "Nothing is playing").clicked() {
                work.really("Turn all rooms off?", "Music and video stop in every room now.", "Turn off", Plan::new("sessions_off", json!({}), "All rooms are off"))
            }
        });
        kit::scroll(ui, "sessions page", |ui| controls::padded(ui, |ui| {
            controls::heading(ui, "Now Playing");
            if !b(&v, "seen") { states::note(ui, Icon::Music, "This cannot be read while the program may only look at this system.") }
            else if all.is_empty() { states::note(ui, Icon::Music, "Nothing is playing.") }
            for x in all { self.session(ui, cx, work, x, i(&v, "limit")); ui.add_space(8.0) }
            ui.add_space(10.0);
            let mut p = Prop::new("limit", "Session Master Volume Slider upper-threshold", i(&v, "limit").to_string(), Kind::Number { min: Some(i(&v, "min") as f64), max: Some(i(&v, "max") as f64), whole: true }).unit("%").group("Volume of all rooms");
            p.help = "The slider that moves all rooms of a session goes from 0 to this. It ends there.".into();
            if let Some(c) = self.grid.show(ui, "sessions", &[p]) { work.go(cx, Plan::new("volume_limit_set", json!({ "value": c.value.parse::<i64>().unwrap_or(0) }), "Volume limit saved").back(json!({ "value": v["limit"] }))) }
        }));
    }

    fn session(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, x: &Value, top: i64) {
        let (id, c, rooms) = (i(x, "id"), colors(), list(x, "rooms"));
        let set = |what: Value, ok: &str| { let mut a = what; a["session_id"] = json!(id); Plan::new("session_set", a, ok) };
        controls::card(ui, "", |ui| {
            ui.horizontal(|ui| {
                Icon::Music.show(ui);
                let title = if s(x, "title").is_empty() { s(x, "device") } else { s(x, "title") };
                ui.label(RichText::new(if title.is_empty() { "Something" } else { title }).strong().color(c.strong));
                let from: Vec<&str> = [s(x, "artist"), s(x, "device")].into_iter().filter(|t| !t.is_empty() && *t != title).collect();
                if !from.is_empty() { ui.label(RichText::new(from.join(", ")).color(c.muted)); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if controls::button_with(ui, Icon::Power, "Turn off", controls::Tone::Quiet, true, "").clicked() { work.go(cx, Plan::new("sessions_off", json!({ "session_id": id }), format!("{title} is off"))) }
                    let more = list(x, "more");
                    if !more.is_empty() { menu::button(ui, Icon::Add, "Add a room", |ui| for r in more { if menu::item(ui, Icon::Room, s(r, "name"), "").clicked() { work.go(cx, set(json!({ "room_id": r["id"], "plays": true }), &format!("{} plays along", s(r, "name")))) } }); }
                });
            });
            if list(x, "more").is_empty() {
                small(ui, &no_more(x));
                if controls::link(ui, "Open Connections").clicked() { cx.publish(Msg::Show("connections")) }
            }
            ui.add_space(4.0);
            if rooms.len() > 1 {
                controls::row(ui, "All rooms", |ui| {
                    self.sound(ui, "All rooms", x, top, |v| work.go(cx, match v {
                        Sound::Volume(n) => { let p = set(json!({ "volume": n }), "Volume set"); if x["volume"].is_i64() { p.back(json!({ "session_id": id, "volume": x["volume"] })) } else { p } }
                        Sound::Step(d) => set(json!({ "step": d }), "Sent"),
                        Sound::Mute(on) => set(json!({ "muted": on }), if on { "Muted" } else { "Sound is on" }).back(json!({ "session_id": id, "muted": !on })),
                    }));
                });
            }
            for r in rooms {
                let (room, name) = (i(r, "id"), s(r, "name"));
                controls::row(ui, name, |ui| {
                    self.sound(ui, name, r, 100, |v| work.go(cx, match v {
                        Sound::Volume(n) => { let p = Plan::new("volume", json!({ "room": room, "level": n }), "Volume set").of("navigator"); if r["volume"].is_i64() { p.back(json!({ "room": room, "level": r["volume"] })) } else { p } }
                        Sound::Step(d) => Plan::new("volume", json!({ "room": room, "step": d }), "Sent").of("navigator"),
                        Sound::Mute(on) => Plan::new("mute", json!({ "room": room, "on": on }), if on { "Muted" } else { "Sound is on" }).of("navigator").back(json!({ "room": room, "on": !on })),
                    }));
                    if rooms.len() > 1 && controls::icon_button(ui, Icon::Close, &format!("Stop in {name}")).clicked() { work.go(cx, set(json!({ "room_id": room, "plays": false }), &format!("{name} is off")).back(json!({ "session_id": id, "room_id": room, "plays": true }))) }
                });
            }
        });
    }

    /// Volume and mute as far as the devices can.
    fn sound(&mut self, ui: &mut Ui, name: &str, x: &Value, top: i64, mut go: impl FnMut(Sound)) {
        if b(x, "takes_number") { if let Some(v) = self.volume(ui, &format!("Volume of {name}"), x["volume"].as_i64(), top) { go(Sound::Volume(v)) } }
        else {
            if controls::icon_button(ui, Icon::Remove, "Quieter").clicked() { go(Sound::Step("down")) }
            if controls::icon_button(ui, Icon::Add, "Louder").clicked() { go(Sound::Step("up")) }
        }
        if let Some(mut on) = x["muted"].as_bool() && controls::switch_named(ui, &mut on, "Muted", &format!("Muted, {name}")).clicked() { go(Sound::Mute(on)) }
    }
    fn volume(&mut self, ui: &mut Ui, name: &str, now: Option<i64>, top: i64) -> Option<i64> {
        const STILL: f64 = 0.4;
        let t = ui.input(|i| i.time);
        if self.held.as_ref().is_some_and(|h| h.name == name && h.sent && (now == Some(h.value) || !self.busy && t - h.at > STILL)) { self.held = None }
        let known = self.held.as_ref().filter(|h| h.name == name).map(|h| h.value).or(now);
        let mut v = known.unwrap_or(0);
        let r = ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.bg_fill = colors().line_strong;
            ui.spacing_mut().slider_width = 170.0;
            ui.spacing_mut().interact_size.y = sizes().control;
            kit::controls::slider(ui, egui::Slider::new(&mut v, 0..=top).trailing_fill(true).custom_formatter(|v, _| if known.is_some() { format!("{v:.0}%") } else { "?".into() }).custom_parser(|t| t.trim_end_matches('%').trim().parse().ok()))
        }).inner;
        let r = controls::named(r, name).on_hover_text(if known.is_some() { "" } else { "Nobody has said this volume yet" });
        let v = v.min(top);
        if r.changed() { self.held = Some(Held { name: name.into(), value: v, at: t, sent: false }) }
        let h = self.held.as_mut().filter(|h| h.name == name && !h.sent)?;
        if r.is_pointer_button_down_on() || t - h.at < STILL { ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)); return None }
        (h.sent, h.at) = (true, t);
        Some(h.value).filter(|v| now != Some(*v))
    }
}
/// Why no room can be added, in place of a button that is only missing.
fn no_more(x: &Value) -> String {
    let from = match s(x, "device") { "" => "what plays".to_string(), d => d.to_string() };
    format!("No other room can join. The controller names none: only a room that can also play {from} can. Connect that source to the sound of the other room in Connections.")
}
enum Sound { Volume(i64), Step(&'static str), Mute(bool) }
