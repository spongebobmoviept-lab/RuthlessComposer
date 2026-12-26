//! The color of a light: the swatch in its row and what opens from it.
use super::Want;
use crate::live::Light;
use area::{Ops, Value, json};
use egui::{Color32, CornerRadius, Key, Mesh, Popup, Sense, Stroke, StrokeKind, Ui, ecolor::Hsva, pos2, vec2};
use kit::{colors, controls, states};
use serde::Deserialize;

/// What `navigator/light_colors` answers.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Can { pub colors: bool, pub whites: Option<(i64, i64)> }
/// What is being chosen, until the light says it has it.
#[derive(Default)]
pub struct Hue { open: Option<i64>, color: Color32, kelvin: i64, changed: Option<Value> }

type Matrix = [[f64; 3]; 3];
/// Red, green and blue to CIE XYZ and back: of a screen, and of the wide colors a controller works with from OS 3.3.1 on.
const SCREEN: [Matrix; 2] = [[[0.4124564, 0.3575761, 0.1804375], [0.2126729, 0.7151522, 0.072175], [0.0193339, 0.119192, 0.9503041]], [[3.2404542, -1.5371385, -0.4985314], [-0.969266, 1.8760108, 0.041556], [0.0556434, -0.2040259, 1.0572252]]];
const WIDE: [Matrix; 2] = [[[0.636958, 0.1446169, 0.168881], [0.2627002, 0.6779981, 0.0593017], [0.0, 0.0280727, 1.0609851]], [[1.7166512, -0.3556708, -0.2533663], [-0.6666844, 1.6164812, 0.0157685], [0.0176399, -0.0427706, 0.9421031]]];
fn times(m: &Matrix, v: [f64; 3]) -> [f64; 3] { m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2]) }
fn matrices(version: &str) -> &'static [Matrix; 2] {
    let mut n = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    if [(); 3].map(|()| n.next().unwrap_or(0)) >= [3, 3, 1] { &WIDE } else { &SCREEN }
}
/// The color as it looks at full brightness.
fn shown(x: f64, y: f64, version: &str) -> Color32 {
    if y <= 0.0 { return Color32::BLACK }
    let lin = times(&matrices(version)[1], [x / y, 1.0, (1.0 - x - y) / y]).map(|v| v.max(0.0));
    let top = lin.iter().copied().fold(1e-9, f64::max);
    let [r, g, b] = lin.map(|v| { let v = v / top; ((if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8 });
    Color32::from_rgb(r, g, b)
}
/// x and y of a color; black has none.
pub(super) fn xy(c: Color32, version: &str) -> Option<(f64, f64)> {
    let [x, y, z] = times(&matrices(version)[0], [c.r(), c.g(), c.b()].map(|v| { let v = v as f64 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }));
    let (sum, round) = (x + y + z, |v: f64| (v * 1e6).round() / 1e6);
    (sum > 0.0).then(|| (round(x / sum), round(y / sum)))
}

/// `x,y,mode` of a light; mode 1 is a white.
fn parts(l: &Light) -> Option<(f64, f64, bool)> {
    let mut n = l.chroma.split(',').map(|p| p.trim().parse::<f64>());
    Some((n.next()?.ok()?, n.next()?.ok()?, n.next().and_then(Result::ok) == Some(1.0)))
}
/// The color a light says it has, at full brightness.
pub(super) fn color(l: &Light, version: &str) -> Option<Color32> { parts(l).map(|(x, y, _)| shown(x, y, version)) }
/// What brings the light back to the color it has now. A white goes by its Kelvin: the controller takes x and y as a color.
pub fn args_now(l: &Light) -> Option<Value> {
    let (x, y, white) = parts(l)?;
    Some(match l.kelvin.filter(|k| white && *k > 0.0) { Some(k) => json!({ "id": l.id, "kelvin": k.round() as i64 }), None => json!({ "id": l.id, "x": x, "y": y }) })
}
/// Every color a light can have at full brightness: the hue from left to right, white at the bottom. A click or a drag
/// picks, the arrow keys move.
fn field(ui: &mut Ui, color: &mut Color32) -> bool {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(214.0, 110.0), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColorWell, true, "Color field"));
    let at = |h: f32, s: f32| Color32::from(Hsva::new(h, s, 1.0, 1.0));
    let (mut m, n) = (Mesh::default(), 24u32);
    for i in 0..=n {
        let h = i as f32 / n as f32;
        let x = egui::lerp(r.x_range(), h);
        m.colored_vertex(pos2(x, r.top()), at(h, 1.0));
        m.colored_vertex(pos2(x, r.bottom()), at(h, 0.0));
        if i > 0 { let k = 2 * i; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1) }
    }
    ui.painter().add(m);
    let now = Hsva::from(*color);
    let (mut h, mut s) = (now.h, now.s);
    if resp.is_pointer_button_down_on() && let Some(p) = resp.interact_pointer_pos() {
        resp.request_focus();
        h = ((p.x - r.left()) / r.width()).clamp(0.0, 0.999);
        s = ((r.bottom() - p.y) / r.height()).clamp(0.0, 1.0);
    }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let step = |more, less| ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, more) as f32 - i.count_and_consume_key(egui::Modifiers::NONE, less) as f32);
        h = (h + step(Key::ArrowRight, Key::ArrowLeft) / 36.0).rem_euclid(1.0);
        s = (s + step(Key::ArrowUp, Key::ArrowDown) / 20.0).clamp(0.0, 1.0);
    }
    let dot = pos2(r.left() + h * r.width(), r.bottom() - s * r.height());
    ui.painter().rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, if resp.has_focus() { c.focus } else { c.line_strong }), StrokeKind::Inside);
    ui.painter().with_clip_rect(r).circle_stroke(dot, 6.0, Stroke::new(2.0, Color32::BLACK));
    ui.painter().with_clip_rect(r).circle_stroke(dot, 5.0, Stroke::new(1.0, Color32::WHITE));
    let new = at(h, s);
    let hit = (h, s) != (now.h, now.s) && new != *color;
    if hit { *color = new }
    hit
}
/// The whites of a light from warm to cool, in steps of 50 K.
fn strip(ui: &mut Ui, kelvin: &mut i64, low: i64, high: i64) -> bool {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(214.0, 22.0), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::slider(true, *kelvin as f64, "White"));
    let (mut m, middle) = (Mesh::default(), r.center().x);
    for (i, (x, k)) in [(r.left(), Color32::from_rgb(255, 180, 95)), (middle, Color32::from_rgb(255, 240, 220)), (r.right(), Color32::from_rgb(200, 220, 255))].into_iter().enumerate() {
        m.colored_vertex(pos2(x, r.top()), k);
        m.colored_vertex(pos2(x, r.bottom()), k);
        if i > 0 { let k = 2 * i as u32; m.add_triangle(k - 2, k - 1, k); m.add_triangle(k - 1, k, k + 1) }
    }
    ui.painter().add(m);
    let span = (high - low).max(1) as f32;
    let mut to = *kelvin as f32;
    if resp.is_pointer_button_down_on() && let Some(p) = resp.interact_pointer_pos() { resp.request_focus(); to = low as f32 + (p.x - r.left()) / r.width() * span }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        to += 50.0 * ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowRight) as f32 - i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowLeft) as f32);
    }
    let new = (((to / 50.0).round() * 50.0) as i64).clamp(low, high);
    let hit = to != *kelvin as f32 && new != *kelvin;
    if hit { *kelvin = new }
    let x = (r.left() + (*kelvin - low) as f32 / span * r.width()).clamp(r.left() + 3.0, r.right() - 3.0);
    ui.painter().rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, if resp.has_focus() { c.focus } else { c.line_strong }), StrokeKind::Inside);
    ui.painter().rect(egui::Rect::from_center_size(pos2(x, r.center().y), vec2(6.0, 22.0)), CornerRadius::same(2), Color32::WHITE, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
    hit
}
/// What it shows, in words.
fn says(l: &Light) -> String { match (parts(l), l.kelvin) { (Some((_, _, true)), Some(k)) if k > 0.0 => format!("white, {k:.0} K"), (Some(_), _) => "a color".into(), _ => "not reported".into() } }

impl Hue {
    pub fn button(&mut self, ui: &mut Ui, l: &Light, ops: &Ops, wants: &mut Vec<Want>) {
        let status = ops.status();
        let version = status["director"]["version"].as_str().unwrap_or("");
        let c = colors();
        let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
        let label = format!("{} color", l.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let fill = parts(l).map_or(c.raised, |(x, y, _)| shown(x, y, version));
        ui.painter().rect(r.shrink(2.0), CornerRadius::same(4), fill, Stroke::new(if resp.has_focus() { 2.0 } else { 1.0 }, if resp.has_focus() { c.focus } else if resp.hovered() { c.strong } else { c.line_strong }), StrokeKind::Inside);
        let resp = resp.on_hover_text(format!("Color: {}. Click to change it.", says(l)));
        let shown_now = Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(230.0);
            if self.open != Some(l.id) { *self = Hue { open: Some(l.id), color: fill, kelvin: l.kelvin.map_or(2700, |k| k.round() as i64), changed: None } }
            let read = ops.read::<Can>("navigator", "light_colors", json!({ "id": l.id }));
            let Some(can) = &read.value else { if let Some(e) = &read.error { controls::hint(ui, &e.to_string()); } else { states::busy(ui) } return };
            if let Some((low, high)) = can.whites {
                controls::hint(ui, &format!("White: {} K", self.kelvin.clamp(low, high)));
                self.kelvin = self.kelvin.clamp(low, high);
                if strip(ui, &mut self.kelvin, low, high) { self.changed = Some(json!({ "id": l.id, "kelvin": self.kelvin })) }
            }
            if can.colors {
                controls::hint(ui, "Color");
                if field(ui, &mut self.color) && let Some((x, y)) = xy(self.color, version) { self.changed = Some(json!({ "id": l.id, "x": x, "y": y })) }
            }
            if !can.colors && can.whites.is_none() { controls::hint(ui, "This light offers no colors to choose."); }
            else if l.on != Some(true) { controls::hint(ui, "Shows when the light is on."); }
        }).is_some();
        // Sent once, when it is let go.
        if self.open == Some(l.id) {
            if !ui.input(|i| i.pointer.any_down()) && let Some(args) = self.changed.take() { wants.push(Want::Do { op: "light_color", args, on: l.id, done: String::new() }) }
            if !shown_now { self.open = None }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_go_there_and_back() {
        for v in ["3.3.0", "4.3.0"] { for h in [0xff0000u32, 0x00ff00, 0x0000ff, 0xffffff, 0xff8000] {
            let c = Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
            let (x, y) = xy(c, v).unwrap();
            let b = shown(x, y, v);
            for (p, q) in [(c.r(), b.r()), (c.g(), b.g()), (c.b(), b.b())] { assert!(p.abs_diff(q) < 6, "{h:x} came back as {b:?}") }
        } }
        assert_eq!((xy(Color32::RED, "3.3.0"), xy(Color32::RED, "4.3.0"), xy(Color32::BLACK, "4.3.0")), (Some((0.64, 0.33)), Some((0.708, 0.292)), None));
    }
    #[test]
    fn a_white_goes_back_by_its_kelvin() {
        let l = |chroma: &str| Light { id: 42, chroma: chroma.into(), kelvin: Some(2700.0), ..Default::default() };
        assert_eq!(args_now(&l("0.459858,0.410599,1")), Some(json!({ "id": 42, "kelvin": 2700 })));
        assert_eq!(args_now(&l("0.708,0.292,0")), Some(json!({ "id": 42, "x": 0.708, "y": 0.292 })));
        assert_eq!(args_now(&l("")), None);
    }
}
