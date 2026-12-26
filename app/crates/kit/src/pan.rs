//! Moving and zooming a picture with the wheel, the trackpad and the hand: the same in every map and drawing.
use egui::{Event, MouseWheelUnit, Rect, Ui, Vec2, vec2};
use egui::MouseWheelSource;

/// What is left of the last turn of the wheel: it comes to rest softly.
#[derive(Default, Clone, Copy, Debug)]
pub struct Wheel { left: f32 }

impl Wheel {
    /// How far the picture slides in this frame, in points, and by how much it grows. The wheel zooms, two fingers move, Shift
    /// moves to the side, Ctrl or a pinch zooms. Only with the pointer over `area`, or with something in hand (`busy`).
    pub fn turn(&mut self, ui: &Ui, area: Rect, busy: bool) -> (Vec2, f32) {
        if !(ui.rect_contains_pointer(area) || busy) { return (Vec2::ZERO, 1.0) }
        let (mut wheel, mut slide) = (0.0, Vec2::ZERO);
        let dt = ui.input_mut(|i| {
            for e in &i.events { if let Event::MouseWheel { unit, delta, source, modifiers, .. } = e {
                if modifiers.command || modifiers.ctrl { continue } // counted by zoom_delta
                let d = match unit { MouseWheelUnit::Point => *delta, MouseWheelUnit::Line => *delta * 50.0, MouseWheelUnit::Page => *delta * 400.0 };
                let fingers = match source { MouseWheelSource::Wheel => false, MouseWheelSource::Unknown => *unit == MouseWheelUnit::Point, _ => true };
                if fingers { slide += d } else if modifiers.shift { slide.x += d.x + d.y } else { wheel += d.y; slide.x += d.x }
            } }
            i.smooth_scroll_delta = Vec2::ZERO;
            i.stable_dt.min(0.05)
        });
        self.left += wheel * 0.0032;
        let step = self.left * (1.0 - (-dt * 22.0).exp());
        self.left -= step;
        if self.left.abs() > 0.002 { ui.ctx().request_repaint() } else { self.left = 0.0 }
        (slide, step.exp() * ui.input(|i| i.zoom_delta()))
    }
}

/// Something is held near an edge: the picture comes along. So many points in this frame.
pub fn edge(ui: &Ui, area: Rect) -> Vec2 {
    let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return Vec2::ZERO };
    let push = |v: f32, lo: f32, hi: f32| if v < lo + 44.0 { (v - lo - 44.0).max(-90.0) } else if v > hi - 44.0 { (v - hi + 44.0).min(90.0) } else { 0.0 };
    let by = vec2(push(p.x, area.left(), area.right()), push(p.y, area.top(), area.bottom()));
    if by != Vec2::ZERO { ui.ctx().request_repaint() }
    by * ui.input(|i| i.stable_dt).min(0.05) * 9.0
}
