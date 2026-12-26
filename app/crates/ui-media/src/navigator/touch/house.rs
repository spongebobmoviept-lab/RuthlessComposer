//! Everything of a room that is not music: lights and their colors, heating, shades, doors, the alarm, cameras.
use super::board::{Board, Page, Tone, Turn};
use super::glass::{self, COOL, H, HEAD, HEAT, W};
use super::home::{Go, Tile, goes};
use super::model::{self, Part};
use crate::live::{self, Climate, Light, Mood, Other};
use crate::navigator::menus::Entry;
use crate::navigator::{Want, hue, things};
use area::{Value, json};
use egui::{Align2, Color32, CornerRadius, Mesh, Rect, Sense, Stroke, StrokeKind, Ui, ecolor::Hsva, pos2, vec2};
use kit::Icon;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

const ROW: f32 = 74.0;
/// How long a finger rests before a setpoint is sent: three taps are one change.
pub const REST: Duration = Duration::from_millis(900);
/// What stands for the time until an alarm panel has read the code.
const DOTS: &str = "\u{2022}";

fn mood(m: Mood) -> Color32 { match m { Mood::Quiet => glass::DIM, Mood::On => glass::FOCUS, Mood::Look => glass::LIGHTING, Mood::Danger => Color32::from_rgb(255, 110, 110) } }

impl<'a> Board<'a> {
    /// The rows of a page, each on its own field.
    fn rows(&mut self, ui: &mut Ui, id: &str, top: f32, n: usize, mut one: impl FnMut(&mut Self, &mut Ui, glass::Scr, usize)) {
        let (s, gap, end) = (self.s, self.s.gap() + 1.0, self.end());
        self.list(ui, id, s.r(0.0, top, W, end - top), n as f32 * (ROW + gap) + 14.0, |b, ui, at| for i in 0..n {
            let at = glass::Scr { at: at.p(24.0, 4.0 + i as f32 * (ROW + gap)), ..at };
            ui.painter().rect_filled(at.r(0.0, 0.0, W - 48.0, ROW), b.s.corner(), b.s.plate(false, false));
            one(b, ui, at, i)
        });
    }
    /// The two halves of Lighting, if the room has both.
    fn halves(&mut self, ui: &mut Ui, scenes: bool) {
        self.head(ui, if scenes { "Lighting Scenes" } else { "Lighting" });
        let s = self.s;
        if self.shown("scenes").is_empty() || self.shown("lights").is_empty() { return }
        for (i, (on, word)) in [(!scenes, "Lights"), (scenes, "Scenes")].into_iter().enumerate() {
            if self.key(ui, &format!("lights:{}", word.to_lowercase()), word, word, Icon::None, s.r(560.0 + i as f32 * 122.0, 10.0, 118.0, 42.0), if on { Tone::On } else { Tone::Plain }, true) && !on { self.hand.back(); self.hand.go(if scenes { Page::Lights } else { Page::Scenes }) }
        }
    }
    pub fn lights(&mut self, ui: &mut Ui) {
        self.halves(ui, false);
        let (all, free, id) = (self.shown("lights"), self.free(), self.f.id);
        let s = self.s;
        if all.is_empty() { self.note(ui, Icon::Light, "No lights", "The menu of this room shows none.", None); return }
        // The whole room at once, also over the lights that are not in the menu: that is what the room's own command does.
        let on = all.iter().filter(|d| model::light(&self.h.rooms, d.id).is_some_and(|l| l.on == Some(true))).count();
        glass::text(ui.painter(), s.p(28.0, HEAD + 30.0), Align2::LEFT_CENTER, &format!("{on} of {} on", all.len()), s.font(18.0), glass::DIM, 400.0 * s.k);
        for (i, (word, to, icon)) in [("All off", false, Icon::Moon), ("All on", true, Icon::Light)].into_iter().enumerate() {
            if self.key(ui, &format!("lights:all:{to}"), word, word, icon, s.r(W - 24.0 - (i + 1) as f32 * 158.0 + 8.0, HEAD + 6.0, 150.0, 46.0), Tone::Plain, free) { self.act("lights_all", json!({ "room": id, "on": to }), id) }
        }
        self.rows(ui, "lights", HEAD + 60.0, all.len(), |b, ui, at, i| b.light_row(ui, at, &all[i]));
        self.bar(ui);
    }
    fn light_row(&mut self, ui: &mut Ui, at: glass::Scr, d: &Entry) {
        let (s, free) = (self.s, self.free());
        let Some(l) = model::light(&self.h.rooms, d.id) else { glass::text(ui.painter(), at.p(72.0, ROW / 2.0), Align2::LEFT_CENTER, &d.name, s.font(20.0), glass::DIM, 600.0 * s.k); return };
        let on = l.on == Some(true);
        let part = at.r(0.0, 0.0, 420.0, ROW);
        let v = if on { l.level.unwrap_or(0.0) as f32 } else { 0.0 };
        let shown = self.level((Part::Level, l.id), v);
        let says = if !l.known { "Gives no state".into() } else if !on && shown < 1.0 { "Off".into() } else if l.dimmable && shown >= 1.0 { format!("{shown:.0}%") } else { "On".to_string() };
        if self.cell(ui, &format!("light:{}", l.id), part, Icon::Light, if on { glass::LIGHTING } else { glass::DIM }, &d.name, &says, on, free) { self.act("light", json!({ "id": l.id, "on": !on }), l.id) }
        if l.dimmable && let Some(v) = self.slide(ui, &format!("light:{}:level", l.id), &format!("{} level", d.name), (Part::Level, l.id), at.r(444.0, ROW / 2.0 - 13.0, 400.0, 26.0), v, 100.0, glass::LIGHTING, free) { self.act("light", json!({ "id": l.id, "level": v }), l.id) }
        if l.color {
            let r = at.r(W - 48.0 - 68.0, 13.0, 48.0, 48.0);
            let h = self.hit(ui, &format!("light:{}:color", l.id), &format!("{} color", d.name), r, None, true);
            let c = hue::color(l, self.f.version).unwrap_or(Color32::from_rgb(90, 94, 104));
            ui.painter().circle(r.center(), 19.0 * s.k, c, Stroke::new((2.0 * s.k).max(1.0), Color32::from_white_alpha(if h.over { 255 } else { 150 })));
            if h.tapped() { self.hand.go(Page::Light(l.id)) }
        }
    }
    pub fn scenes(&mut self, ui: &mut Ui) {
        self.halves(ui, true);
        let all = self.shown("scenes");
        let free = self.free();
        let s = self.s;
        let (gap, end) = (s.gap() + 3.0, self.end());
        let wide = (W - 48.0 - gap) / 2.0;
        if all.is_empty() { self.note(ui, Icon::Scene, "No lighting scenes", "The menu of this room shows none.", None); return }
        self.list(ui, "scenes", s.r(0.0, HEAD, W, end - HEAD), all.len().div_ceil(2) as f32 * (ROW + gap) + 14.0, |b, ui, at| for (i, d) in all.iter().enumerate() {
            let on = b.h.scenes.iter().find(|x| x.scene_id == d.id).and_then(|x| x.is_active);
            let r = at.r(24.0 + (i % 2) as f32 * (wide + gap), 4.0 + (i / 2) as f32 * (ROW + gap), wide, ROW);
            let sub = match on { Some(true) => "On", Some(false) => "Off", None => "" };
            if b.cell(ui, &format!("scene:{}", d.id), r, Icon::Scene, if on == Some(true) { glass::LIGHTING } else { b.s.ink() }, &d.name, sub, on == Some(true), free) {
                b.wants.push(Want::Agents { op: "scene_run", args: json!({ "scene_id": d.id, "action": if on == Some(true) { "deactivate" } else { "activate" } }), said: String::new(), title: format!("scene {}", d.name) })
            }
        });
        self.bar(ui);
    }
    /// The colors of one light.
    pub fn light(&mut self, ui: &mut Ui, id: i64) {
        let Some(l) = model::light(&self.h.rooms, id) else { return self.hand.back() };
        self.head(ui, &l.name);
        let (s, free, on) = (self.s, self.free(), l.on == Some(true));
        let now = hue::color(l, self.f.version).unwrap_or(glass::LIGHTING);
        let p = ui.painter().clone();
        let c = s.p(210.0, 236.0);
        if on { for (r, a) in [(150.0, 14), (118.0, 20), (92.0, 30)] { p.circle_filled(c, r * s.k, Color32::from_rgba_unmultiplied(now.r(), now.g(), now.b(), a)); } }
        if self.round(ui, "light:on", &format!("{} on and off", l.name), Icon::Light, if on { now } else { glass::DIM }, c, 74.0, Some(on), free, false).tapped() { self.act("light", json!({ "id": id, "on": !on }), id) }
        let v = if on { l.level.unwrap_or(0.0) as f32 } else { 0.0 };
        let shown = self.level((Part::Level, id), v);
        glass::text(&p, s.p(210.0, 350.0), Align2::CENTER_CENTER, &if !on && shown < 1.0 { "Off".into() } else if l.dimmable && shown >= 1.0 { format!("{shown:.0}%") } else { "On".to_string() }, s.strong(30.0), s.ink(), 300.0 * s.k);
        if l.dimmable && let Some(v) = self.slide(ui, "light:level", &format!("{} level", l.name), (Part::Level, id), s.r(50.0, 396.0, 320.0, 30.0), v, 100.0, glass::LIGHTING, free) { self.act("light", json!({ "id": id, "level": v }), id) }
        if !on { glass::text(&p, s.p(210.0, 462.0), Align2::CENTER_CENTER, "A color shows when it is on.", s.font(17.0), glass::DIM, 340.0 * s.k); }
        let Some((colors, whites)) = self.f.colors else { glass::text(&p, s.p(700.0, 250.0), Align2::CENTER_CENTER, "Asking the light for its colors...", s.font(18.0), glass::DIM, 500.0 * s.k); return };
        if !colors && whites.is_none() { glass::text(&p, s.p(700.0, 250.0), Align2::CENTER_CENTER, "This light offers no colors to choose.", s.font(18.0), glass::DIM, 500.0 * s.k); }
        if colors { self.field(ui, l, now, s.r(430.0, 96.0, 560.0, if whites.is_some() { 330.0 } else { 440.0 }), free) }
        if let Some((low, high)) = whites { self.whites(ui, l, low, high, s.r(430.0, 500.0, 560.0, 54.0), free) }
        self.bar(ui);
    }
    /// Every color at full brightness: the finger picks, and it is sent once, when it is lifted.
    fn field(&mut self, ui: &mut Ui, l: &Light, now: Color32, r: Rect, free: bool) {
        let resp = ui.interact(r, egui::Id::unique("touch screen color"), if free && !self.covered { Sense::click_and_drag() } else { Sense::hover() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, free, super::board::said("Color field")));
        let color = |h: f32, s: f32| Color32::from(Hsva::new(h, s, 1.0, 1.0));
        let (mut m, n) = (Mesh::default(), 30u32);
        for i in 0..=n {
            let h = i as f32 / n as f32;
            let x = egui::lerp(r.x_range(), h);
            m.colored_vertex(pos2(x, r.top()), color(h, 1.0));
            m.colored_vertex(pos2(x, r.bottom()), color(h, 0.0));
            if i > 0 { let k = 2 * i; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1) }
        }
        ui.painter().add(m);
        let had = Hsva::from(now);
        let picked = self.hand.hue.filter(|h| h.0 == l.id && h.3 == 0);
        let (h, s) = picked.map_or((had.h, had.s), |p| (p.1, p.2));
        if resp.is_pointer_button_down_on() && let Some(p) = resp.interact_pointer_pos() { self.hand.hue = Some((l.id, ((p.x - r.left()) / r.width()).clamp(0.0, 0.999), ((r.bottom() - p.y) / r.height()).clamp(0.0, 1.0), 0)) }
        else if picked.is_some() { self.hand.hue = None; if let Some((x, y)) = hue::xy(color(h, s), self.f.version) { self.act("light_color", json!({ "id": l.id, "x": x, "y": y }), l.id) } }
        let dot = pos2(r.left() + h * r.width(), r.bottom() - s * r.height());
        ui.painter().with_clip_rect(r).circle(dot, 14.0 * self.s.k, color(h, s), Stroke::new((3.0 * self.s.k).max(1.5), Color32::WHITE));
        ui.painter().rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(60)), StrokeKind::Inside);
    }
    /// From warm to cool, in steps of 50 K.
    fn whites(&mut self, ui: &mut Ui, l: &Light, low: i64, high: i64, r: Rect, free: bool) {
        let s = self.s;
        let resp = ui.interact(r, egui::Id::unique("touch screen white"), if free && !self.covered { Sense::click_and_drag() } else { Sense::hover() });
        let (mut m, mid) = (Mesh::default(), r.center().x);
        for (i, (x, k)) in [(r.left(), Color32::from_rgb(255, 180, 95)), (mid, Color32::from_rgb(255, 240, 220)), (r.right(), Color32::from_rgb(200, 220, 255))].into_iter().enumerate() {
            m.colored_vertex(pos2(x, r.top()), k);
            m.colored_vertex(pos2(x, r.bottom()), k);
            if i > 0 { let k = 2 * i as u32; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1) }
        }
        ui.painter().add(m);
        let span = (high - low).max(1) as f32;
        let picked = self.hand.hue.filter(|h| h.0 == l.id && h.3 > 0).map(|h| h.3);
        let kelvin = picked.unwrap_or_else(|| l.kelvin.map_or(2700, |k| k.round() as i64)).clamp(low, high);
        resp.widget_info(|| egui::WidgetInfo::slider(free, kelvin as f64, super::board::said("White")));
        if resp.is_pointer_button_down_on() && let Some(p) = resp.interact_pointer_pos() { let k = low as f32 + (p.x - r.left()) / r.width() * span; self.hand.hue = Some((l.id, 0.0, 0.0, (((k / 50.0).round() * 50.0) as i64).clamp(low, high))) }
        else if picked.is_some() { self.hand.hue = None; self.act("light_color", json!({ "id": l.id, "kelvin": kelvin }), l.id) }
        let x = (r.left() + (kelvin - low) as f32 / span * r.width()).clamp(r.left() + 5.0 * s.k, r.right() - 5.0 * s.k);
        ui.painter().rect(Rect::from_center_size(pos2(x, r.center().y), vec2(10.0 * s.k, r.height() + 8.0 * s.k)), CornerRadius::same(3), Color32::WHITE, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
        glass::text(ui.painter(), pos2(r.left(), r.top() - 22.0 * s.k), Align2::LEFT_CENTER, &format!("White: {kelvin} K"), s.font(17.0), glass::DIM, r.width());
    }

    /// The thermostats and fans. One thermostat alone is the page itself.
    pub fn comfort(&mut self, ui: &mut Ui) {
        let all = self.shown("comfort");
        if all.is_empty() { self.head(ui, "Comfort"); self.note(ui, Icon::Thermostat, "Nothing here", "The menu of this room shows no thermostat.", None); return }
        if let [one] = &all[..] && model::climate(&self.h.rooms, one.id).is_some() { return self.climate(ui, one.id) }
        self.head(ui, "Comfort");
        let free = self.free();
        self.rows(ui, "comfort", HEAD, all.len(), |b, ui, at, i| {
            let d = &all[i];
            if let Some(t) = model::climate(&b.h.rooms, d.id) {
                let sub = [t.reading().map(|v| live::degrees(v, &t.scale)).unwrap_or_default(), t.hvac_mode.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                if b.cell(ui, &format!("climate:{}", d.id), at.r(0.0, 0.0, W - 48.0, ROW), Icon::Thermostat, HEAT, &d.name, &sub, false, true) { b.hand.go(Page::Climate(d.id)) }
            } else if let Some(f) = model::fan(&b.h.rooms, d.id) {
                let on = f.runs().unwrap_or(0) > 0 || f.on == Some(true);
                let sub = match f.runs() { Some(0) => "Off".into(), Some(n) => format!("Speed {n}"), None if on => "On".into(), None => String::new() };
                if b.cell(ui, &format!("fan:{}", d.id), at.r(0.0, 0.0, 620.0, ROW), Icon::Fan, if on { COOL } else { glass::DIM }, &d.name, &sub, on, free) { b.act("fan", json!({ "id": d.id, "on": !on }), d.id) }
                for (x, icon, word, step, up) in [(W - 180.0, Icon::Remove, "slower", "down", false), (W - 100.0, Icon::Add, "faster", "up", true)] {
                    if b.round(ui, &format!("fan:{}:{step}", d.id), &format!("{} {word}", d.name), icon, b.s.ink(), at.p(x, ROW / 2.0), 26.0, None, free && f.ends(up).is_empty(), false).tapped() { b.act("fan", json!({ "id": d.id, "step": step }), d.id) }
                }
            } else if d.kind == "button" {
                let t = b.button(d.id, &d.name);
                if b.cell(ui, &t.id, at.r(0.0, 0.0, W - 48.0, ROW), t.icon, t.ink, &t.name, "", t.on, free) { b.follow(t.go) }
            } else { glass::text(ui.painter(), at.p(72.0, ROW / 2.0), Align2::LEFT_CENTER, &format!("{}: on the real screen only", d.name), b.s.font(20.0), glass::DIM, 600.0 * at.k); }
        });
        self.bar(ui);
    }
    pub fn climate(&mut self, ui: &mut Ui, id: i64) {
        let Some(t) = model::climate(&self.h.rooms, id) else { return self.hand.back() };
        self.head(ui, &t.name);
        let (s, free) = (self.s, self.free() && !t.away());
        let p = ui.painter().clone();
        let set = |part: Part, now: Option<f64>, b: &Self| b.hand.turn.as_ref().filter(|x| x.id == id && x.part == part).map(|x| x.value).or(now);
        let (heat, cool, single) = (set(Part::Heat, t.heat_setpoint, self), set(Part::Cool, t.cool_setpoint, self), set(Part::Single, t.single_setpoint, self));
        let mode = t.hvac_mode.to_lowercase();
        let dead = mode == "off";
        // Only what the mode uses; all of them while it says none.
        let single = single.filter(|_| heat.is_none() && cool.is_none());
        let (heats, cools) = (heat.is_some() && !(dead || mode == "cool"), cool.is_some() && !(dead || mode == "heat" || mode.starts_with("emergency")));
        self.ring(ui, t, heat.filter(|_| heats).or(single.filter(|_| !dead)), cool.filter(|_| cools));

        let set = [heats, cools, !dead && single.is_some()].iter().filter(|x| **x).count() as f32;
        let high = 8.0 + set * 92.0 + if dead { 54.0 } else { 0.0 } + [&t.hvac_modes, &t.fan_modes, &t.hold_modes].iter().filter(|l| !l.is_empty()).map(|l| 34.0 + l.len().div_ceil(if l.len() == 4 { 4 } else { 3 }) as f32 * 56.0).sum::<f32>();
        self.list(ui, "climate", s.r(548.0, HEAD, W - 548.0, self.end() - HEAD), high, |b, ui, at| {
            let mut y = 8.0;
            for (part, word, v, ink) in [(Part::Heat, "Heat to", heat.filter(|_| heats), HEAT), (Part::Cool, "Cool to", cool.filter(|_| cools), COOL), (Part::Single, "Set to", single.filter(|_| !dead), HEAT)] {
                let Some(v) = v else { continue };
                ui.painter().rect_filled(at.r(0.0, y, 452.0, 84.0), b.s.corner(), b.s.plate(false, false));
                glass::text(ui.painter(), at.p(20.0, y + 42.0), Align2::LEFT_CENTER, word, b.s.font(20.0), b.s.ink(), 130.0 * at.k);
                glass::text(ui.painter(), at.p(304.0, y + 42.0), Align2::CENTER_CENTER, &live::degrees(v, ""), b.s.strong(36.0), ink, 110.0 * at.k);
                for (x, icon, w, by) in [(212.0, Icon::Down, "lower", -1.0), (396.0, Icon::Up, "higher", 1.0)] {
                    if b.round(ui, &format!("climate:{part:?}:{w}"), &format!("{word}: {w}"), icon, b.s.ink(), at.p(x, y + 42.0), 30.0, None, free, false).tapped() {
                        let step = if t.scale == "C" { 0.5 } else { 1.0 };
                        let (low, top) = span(t);
                        b.hand.turn = Some(Turn { id, part, value: (v + by * step).clamp(low, top), at: Instant::now() });
                    }
                }
                y += 92.0;
            }
            if dead { glass::text(ui.painter(), at.p(4.0, y + 26.0), Align2::LEFT_CENTER, "It is off. Pick a mode to heat or cool.", b.s.font(18.0), glass::DIM, 440.0 * at.k); y += 54.0 }
            for (word, key, now, list) in [("Mode", "hvac_mode", &t.hvac_mode, &t.hvac_modes), ("Fan", "fan_mode", &t.fan_mode, &t.fan_modes), ("Hold", "hold_mode", &t.hold_mode, &t.hold_modes)] {
                if list.is_empty() { continue }
                glass::text(ui.painter(), at.p(4.0, y + 18.0), Align2::LEFT_CENTER, word, b.s.strong(17.0), glass::DIM, 200.0 * at.k);
                y += 34.0;
                let cols = if list.len() == 4 { 4 } else { 3 };
                let wide = 456.0 / cols as f32;
                for (i, m) in list.iter().enumerate() {
                    let r = at.r((i % cols) as f32 * wide, y + (i / cols) as f32 * 56.0, wide - 4.0, 50.0);
                    let on = m.eq_ignore_ascii_case(now);
                    if b.key(ui, &format!("climate:{key}:{m}"), &format!("{word} {m}"), m, Icon::None, r, if on { Tone::On } else { Tone::Plain }, free) && !on { b.act("climate", { let mut a = json!({ "id": id }); a[key] = json!(m); a }, id) }
                }
                y += list.len().div_ceil(cols) as f32 * 56.0;
            }
        });
        if t.away() { glass::text(&p, s.p(275.0, 548.0), Align2::CENTER_CENTER, "The controller cannot reach this thermostat.", s.font(17.0), glass::LIGHTING, 480.0 * s.k); }
        self.bar(ui);
    }
    /// Three hundred degrees of a ring: from the left the part that is heated, from the right the part that is cooled.
    fn ring(&mut self, ui: &mut Ui, t: &Climate, heat: Option<f64>, cool: Option<f64>) {
        let (s, p) = (self.s, ui.painter());
        let c = s.p(275.0, if self.end() < H { 316.0 } else { 340.0 });
        let (r, w) = (186.0 * s.k, 15.0 * s.k);
        let (low, top) = span(t);
        let (a0, sweep) = (TAU / 3.0, TAU * 300.0 / 360.0);
        let at = |v: f64| a0 + sweep * (((v - low) / (top - low)) as f32).clamp(0.0, 1.0);
        glass::arc(p, c, r, a0, a0 + sweep, w, Color32::from_rgb(62, 68, 84));
        if let Some(h) = heat { glass::arc(p, c, r, a0, at(h), w, HEAT) }
        if let Some(v) = cool { glass::arc(p, c, r, at(v), a0 + sweep, w, COOL) }
        if let Some(v) = t.reading() { let d = egui::Vec2::angled(at(v)); p.line_segment([c + d * (r - 26.0 * s.k), c + d * (r + 14.0 * s.k)], Stroke::new((4.0 * s.k).max(2.0), Color32::WHITE)); }
        for (v, ink) in [(heat, HEAT), (cool, COOL)] {
            let Some(v) = v else { continue };
            let b = c + egui::Vec2::angled(at(v)) * r;
            p.circle(b, 25.0 * s.k, Color32::from_rgb(20, 24, 36), Stroke::new((3.0 * s.k).max(1.5), ink));
            glass::text(p, b, Align2::CENTER_CENTER, &format!("{v:.0}"), s.strong(19.0), Color32::WHITE, 44.0 * s.k);
        }
        glass::text(p, c - vec2(0.0, 22.0) * s.k, Align2::CENTER_CENTER, &t.reading().map_or("--".into(), |v| live::degrees(v, "")), s.font(88.0), s.ink(), 270.0 * s.k);
        let state = match t.hvac_state.to_lowercase() { x if x.contains("heat") => ("Heating", HEAT), x if x.contains("cool") => ("Cooling", COOL), _ => (if t.hvac_mode.is_empty() { "" } else if t.hvac_mode.eq_ignore_ascii_case("off") { "Off" } else { "Idle" }, glass::DIM) };
        glass::text(p, c + vec2(0.0, 48.0) * s.k, Align2::CENTER_CENTER, state.0, s.strong(21.0), state.1, 240.0 * s.k);
        let mut more = Vec::new();
        if let Some(h) = t.humidity.filter(|_| !t.away()) { more.push(format!("Humidity {h:.0}%")) }
        if let Some(o) = t.outdoor_temperature.filter(|_| !t.away() && t.has_outdoor != Some(false)) { more.push(format!("Outside {}", live::degrees(o, &t.scale))) }
        glass::text(p, c + vec2(0.0, 84.0) * s.k, Align2::CENTER_CENTER, &more.join("  "), s.font(17.0), glass::DIM, 260.0 * s.k);
    }

    pub fn shades(&mut self, ui: &mut Ui) {
        self.head(ui, "Shades");
        let (all, s, free, id) = (self.shown("shades"), self.s, self.free(), self.f.id);
        if all.is_empty() { self.note(ui, Icon::Blinds, "No shades", "The menu of this room shows none.", None); return }
        let open = all.iter().filter(|d| model::other(&self.h.rooms, d.id).is_some_and(|o| goes(o) > o.can.low)).count();
        glass::text(ui.painter(), s.p(28.0, HEAD + 30.0), Align2::LEFT_CENTER, &format!("{open} of {} open", all.len()), s.font(18.0), glass::DIM, 400.0 * s.k);
        for (i, (word, to, icon)) in [("Close all", "close", Icon::Down), ("Open all", "open", Icon::Up)].into_iter().enumerate() {
            if self.key(ui, &format!("shades:{to}"), word, word, icon, s.r(W - 24.0 - (i + 1) as f32 * 168.0 + 8.0, HEAD + 6.0, 160.0, 46.0), Tone::Plain, free) { self.act("shades_all", json!({ "room": id, "move": to }), id) }
        }
        self.rows(ui, "shades", HEAD + 60.0, all.len(), |b, ui, at, i| {
            let d = &all[i];
            let Some(o) = model::other(&b.h.rooms, d.id) else { glass::text(ui.painter(), at.p(72.0, ROW / 2.0), Align2::LEFT_CENTER, &d.name, at.font(20.0), glass::DIM, 600.0 * at.k); return };
            let v = goes(o) as f32;
            let up = v > o.can.low as f32;
            glass::text(ui.painter(), at.p(72.0, ROW / 2.0 - 11.0), Align2::LEFT_CENTER, &d.name, at.font(20.0), b.s.ink(), 270.0 * at.k);
            let says = if o.target.is_some_and(|t| o.level.is_some_and(|l| (t - l).abs() >= 1.0)) { format!("Goes to {v:.0}%") } else { o.says().0 };
            glass::text(ui.painter(), at.p(72.0, ROW / 2.0 + 14.0), Align2::LEFT_CENTER, &says, at.font(15.5), glass::DIM, 270.0 * at.k);
            Icon::Blinds.paint(ui.painter(), at.p(38.0, ROW / 2.0), 30.0 * at.k, if up { glass::SHADES } else { glass::DIM });
            if o.can.level && let Some(v) = b.slide(ui, &format!("shade:{}:level", o.id), &format!("{} level", d.name), (Part::Goes, o.id), at.r(360.0, ROW / 2.0 - 13.0, 330.0, 26.0), v, 100.0, glass::SHADES, free) { b.wants.push(things::act(o, "shade", "level", json!(v))) }
            for (x, icon, word, to) in [(W - 256.0, Icon::Up, "Open", "open"), (W - 176.0, Icon::Stop, "Stop", "stop"), (W - 96.0, Icon::Down, "Close", "close")] {
                if to == "stop" && !o.can.stop { continue }
                if b.round(ui, &format!("shade:{}:{to}", o.id), &format!("{word} {}", d.name), icon, b.s.ink(), at.p(x, ROW / 2.0), 27.0, None, free, false).tapped() { b.wants.push(things::act(o, "shade", "move", json!(to))) }
            }
        });
        self.bar(ui);
    }

    /// The alarm panels of the room, and the way to its cameras and locks where the menu has them.
    pub fn security(&mut self, ui: &mut Ui) {
        let all = self.shown("security");
        let panels: Vec<&Entry> = all.iter().filter(|d| d.kind != "menu" && d.kind != "button").collect();
        if let [one] = &panels[..] && all.len() == 1 && model::other(&self.h.rooms, one.id).is_some_and(|o| o.kind == "security") { return self.alarm(ui, one.id) }
        self.head(ui, "Security");
        let mut out: Vec<Tile> = panels.iter().map(|d| { let o = model::other(&self.h.rooms, d.id); let (says, m) = o.map(|o| o.says()).unwrap_or((String::new(), Mood::Quiet)); Tile { id: format!("panel:{}", d.id), icon: live::icon(&d.kind, &d.proxy), ink: if m == Mood::Quiet { glass::ALARM } else { mood(m) }, name: d.name.clone(), sub: says, on: m >= Mood::On, go: if o.is_some_and(|o| o.kind == "security") { Go::Page(Page::Alarm(d.id)) } else if d.kind == "camera" { Go::Page(Page::Camera(d.id, d.name.clone())) } else { Go::Page(Page::Locks) } } }).collect();
        for d in all.iter().filter(|d| d.kind == "menu") {
            let (key, icon, page) = match d.name.as_str() { "Cameras" => ("cameras", Icon::Camera, Page::Cameras), "Locks & Sensors" => ("locks", Icon::Lock, Page::Locks), _ => continue };
            if !self.shown(key).is_empty() { out.push(Tile { id: format!("panel:{key}"), icon, ink: glass::SILVER, name: d.name.clone(), sub: String::new(), on: false, go: Go::Page(page) }) }
        }
        out.extend(self.buttons("security"));
        if out.is_empty() { self.note(ui, Icon::Security, "Nothing here", "The menu of this room shows no alarm.", None); return }
        let end = self.end();
        self.grid(ui, "security", end, out);
        self.bar(ui);
    }
    pub fn alarm(&mut self, ui: &mut Ui, id: i64) {
        let Some(o) = model::other(&self.h.rooms, id) else { return self.hand.back() };
        self.head(ui, &o.name);
        let (s, free) = (self.s, self.free());
        let p = ui.painter().clone();
        let up = o.state.to_uppercase();
        let off = up.starts_with("DISARMED");
        let (text, m) = o.says();
        let armed = o.armed.to_lowercase();
        let ink = if up == "ALARM" || m == Mood::Danger { Color32::from_rgb(195, 32, 50) } else if off { if o.open_zones.unwrap_or(0) > 0 { glass::LIGHTING } else { glass::LISTEN } } else if armed.contains("away") { HEAT } else if armed.contains("home") || armed.contains("stay") { Color32::from_rgb(255, 204, 0) } else { Color32::from_rgb(195, 32, 50) };
        let c = s.p(280.0, 210.0);
        for (r, a) in [(116.0, 16), (100.0, 26)] { p.circle_filled(c, r * s.k, Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), a)); }
        p.circle(c, 84.0 * s.k, Color32::from_rgb(20, 24, 36), Stroke::new((5.0 * s.k).max(2.0), ink));
        if off { Icon::Security } else { Icon::Lock }.paint(&p, c, 74.0 * s.k, ink);
        glass::text(&p, s.p(280.0, 352.0), Align2::CENTER_CENTER, &text, s.strong(27.0), s.ink(), 500.0 * s.k);
        let below = if !o.trouble.is_empty() { o.trouble.clone() } else if off && !o.arm_failed.is_empty() { "The last try to arm it failed.".into() } else { o.text.clone() };
        glass::words(&p, s.p(280.0, 378.0), &below, s.font(17.0), glass::DIM, 480.0 * s.k, 2);

        // The code is only ever shown as dots.
        let dots = DOTS.repeat(self.hand.code.len());
        let line = s.r(640.0, 80.0, 330.0, 56.0);
        p.rect_filled(line, s.corner(), Color32::from_white_alpha(18));
        glass::text(&p, line.center(), Align2::CENTER_CENTER, if dots.is_empty() { "Code" } else { &dots }, s.font(if dots.is_empty() { 19.0 } else { 32.0 }), if dots.is_empty() { glass::DIM } else { s.ink() }, line.width() - 16.0 * s.k);
        for (i, k) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "Clear", "0", "Erase"].into_iter().enumerate() {
            let r = s.r(640.0 + (i % 3) as f32 * 112.0, 148.0 + (i / 3) as f32 * 74.0, 106.0, 68.0);
            if self.key(ui, &format!("code:{k}"), &format!("Code {k}"), k, Icon::None, r, Tone::Plain, free) { match k { "Clear" => self.hand.code.clear(), "Erase" => { self.hand.code.pop(); } k => if self.hand.code.len() < 12 { self.hand.code.push_str(k) } } }
        }
        let typed = !self.hand.code.is_empty();
        if off {
            let zones = o.open_zones.unwrap_or(0) > 0;
            let able = free && (typed || !o.can.code_to_arm);
            if o.can.arm.is_empty() { glass::text(&p, s.p(280.0, 470.0), Align2::CENTER_CENTER, "This panel does not say how it can be armed.", s.font(17.0), glass::DIM, 500.0 * s.k); }
            let n = o.can.arm.len().clamp(1, 3) as f32;
            let wide = ((500.0 - (n - 1.0) * 10.0) / n).min(220.0);
            let left = 280.0 - (n * wide + (n - 1.0) * 10.0) / 2.0;
            for (i, k) in o.can.arm.iter().enumerate() {
                let r = s.r(left + (i % 3) as f32 * (wide + 10.0), 440.0 + (i / 3) as f32 * 66.0, wide, 58.0);
                if self.key(ui, &format!("arm:{k}"), &format!("Arm {k}"), &format!("Arm {k}"), Icon::None, r, Tone::Go, able) { let by = std::mem::take(&mut self.hand.bypass); self.send(o, json!({ "arm": k, "bypass": by })) }
            }
            if o.can.code_to_arm && !typed { glass::text(&p, s.p(805.0, 462.0), Align2::CENTER_CENTER, "Type the code first.", s.font(17.0), glass::DIM, 330.0 * s.k); }
            if zones { let on = self.hand.bypass; if self.key(ui, "arm:bypass", "Leave the open zones out", if on { "Open zones are left out" } else { "Leave the open zones out" }, if on { Icon::Check } else { Icon::None }, s.r(640.0, 486.0, 330.0, 50.0), if on { Tone::On } else { Tone::Plain }, free) { self.hand.bypass = !on } }
        } else {
            if self.key(ui, "disarm", "Disarm", "Disarm", Icon::Unlock, s.r(150.0, 440.0, 260.0, 62.0), Tone::Go, free && typed) { self.send(o, json!({ "disarm": true })) }
            if !typed { glass::text(&p, s.p(805.0, 462.0), Align2::CENTER_CENTER, "Type the code first.", s.font(17.0), glass::DIM, 330.0 * s.k); }
        }
        if self.f.practice { glass::text(&p, s.p(805.0, 558.0), Align2::CENTER_CENTER, "Practice: every code is right.", s.font(17.0), glass::PRACTICE, 340.0 * s.k); }
    }
    /// To the panel, with the code, which is forgotten here.
    fn send(&mut self, o: &Other, mut a: Value) {
        a["id"] = json!(o.id);
        let code = std::mem::take(&mut self.hand.code);
        if !code.is_empty() { a["user_code"] = json!(code) }
        self.act("alarm", a, o.id);
        if !self.f.practice { self.hand.say("Sent to the panel. It says how it is when it has done it.") }
    }

    /// Locks, doors and relays with the way they can go now, and below them what only reports.
    pub fn locks(&mut self, ui: &mut Ui) {
        self.head(ui, "Locks & Sensors");
        let mut all: Vec<(Entry, &'a Other)> = self.shown("locks").into_iter().filter_map(|d| { let o = model::other(&self.h.rooms, d.id)?; Some((d, o)) }).collect();
        if all.is_empty() { self.note(ui, Icon::Lock, "Nothing here", "The menu of this room shows no locks or sensors.", None); return }
        all.sort_by_key(|(_, o)| o.kind == "sensor");
        let free = self.free();
        self.rows(ui, "locks", HEAD, all.len(), |b, ui, at, i| {
            let (d, o) = &all[i];
            let (says, m) = o.says();
            let icon = if o.kind == "lock" { if m == Mood::Quiet { Icon::Lock } else { Icon::Unlock } } else { live::icon(&o.kind, &o.proxy) };
            icon.paint(ui.painter(), at.p(38.0, ROW / 2.0), 30.0 * at.k, if m == Mood::Quiet { b.s.ink() } else { mood(m) });
            glass::text(ui.painter(), at.p(72.0, ROW / 2.0 - 11.0), Align2::LEFT_CENTER, &d.name, at.font(20.0), b.s.ink(), 480.0 * at.k);
            let sub = if o.battery_low() { format!("{says}, battery low") } else { says };
            glass::text(ui.painter(), at.p(72.0, ROW / 2.0 + 14.0), Align2::LEFT_CENTER, &sub, at.font(15.5), mood(m), 480.0 * at.k);
            let mut x = W - 48.0 - 14.0;
            for (word, icon, ask, then) in ways(o) {
                x -= 170.0;
                let text = if ask { format!("{word}...") } else { word.clone() };
                if b.key(ui, &format!("lock:{}:{word}", o.id), &format!("{word} {}", d.name), &text, icon, at.r(x, 12.0, 160.0, 50.0), Tone::Plain, free) { if ask { b.ask(things::sure(o, &word, then)) } else { b.wants.push(then) } }
            }
        });
        self.bar(ui);
    }
    /// The program's own question, over the page.
    fn ask(&mut self, w: Want) { if let Want::Sure { title, text, yes, then } = w { self.hand.sure = Some(super::board::Sure { title, text, yes, then: *then }) } }

    pub fn cameras(&mut self, ui: &mut Ui) {
        self.head(ui, "Cameras");
        let out: Vec<Tile> = self.shown("cameras").into_iter().map(|d| Tile { id: format!("camera:{}", d.id), icon: Icon::Camera, ink: glass::SILVER, sub: String::new(), on: false, go: Go::Page(Page::Camera(d.id, d.name.clone())), name: d.name }).collect();
        if out.is_empty() { self.note(ui, Icon::Camera, "No cameras", "The menu of this room shows none.", None); return }
        let end = self.end();
        self.grid(ui, "cameras", end, out);
        self.bar(ui);
    }
    /// The picture of a camera, new every two seconds as the rest of the page has it. Practice asks no camera.
    pub fn camera(&mut self, ui: &mut Ui, name: &str) {
        self.head(ui, name);
        let s = self.s;
        let r = s.r(56.0, HEAD + 8.0, 912.0, 513.0);
        ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(8, 9, 12));
        ui.interact(r, egui::Id::unique("touch screen camera"), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, super::board::said(&format!("Picture of {name}"))));
        let line = |ui: &Ui, t: &str, ink: Color32| { glass::text(ui.painter(), s.p(W / 2.0, 606.0), Align2::CENTER_CENTER, t, s.font(17.0), ink, 900.0 * s.k); };
        if self.f.practice { glass::scene(ui.painter(), r); return line(ui, "Practice: a made-up picture. No camera is asked.", glass::PRACTICE) }
        let Some(look) = self.f.camera else { return };
        match look.picture() {
            Some(t) => { let z = t.resolution_vec2(); ui.painter().image(t.id(), Rect::from_center_size(r.center(), z * (r.width() / z.x).min(r.height() / z.y)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
            None => Icon::Camera.paint(ui.painter(), r.center(), 60.0 * s.k, glass::DIM),
        }
        if look.error().is_empty() { line(ui, &look.says(), glass::DIM) } else { line(ui, look.error(), glass::LIGHTING) }
    }
}
/// The span of the ring and of the setpoints.
fn span(t: &Climate) -> (f64, f64) { if t.scale == "C" { (5.0, 35.0) } else { (40.0, 95.0) } }
/// What a lock, a door or a relay can do now: the word, its icon, whether it is asked first, and what it sends. The same
/// rules as on the page of the room.
fn ways(o: &Other) -> Vec<(String, Icon, bool, Want)> {
    if o.kind == "lock" { return vec![if o.lock.eq_ignore_ascii_case("locked") { ("Unlock".into(), Icon::Unlock, true, things::act(o, "lock", "locked", json!(false))) } else { ("Lock".into(), Icon::Lock, false, things::act(o, "lock", "locked", json!(true))) }] }
    if o.kind != "relay" { return vec![] }
    if o.is_switch() { let on = o.closed == Some(true); return vec![(if on { "Turn off" } else { "Turn on" }.into(), Icon::Power, false, things::act(o, "relay", "move", json!(if on { "open" } else { "close" })))] }
    let w = &o.words;
    [("close", &w.to_close, "closed"), ("open", &w.to_open, "open")].into_iter().filter(|(to, ..)| o.closed != Some(*to == "close")).map(|(to, verb, side)| (verb.clone(), match verb.as_str() { "Lock" => Icon::Lock, "Unlock" => Icon::Unlock, _ if to == "open" => Icon::Up, _ => Icon::Down }, w.way_in && w.tells == side, things::act(o, "relay", "move", json!(to)))).collect()
}
