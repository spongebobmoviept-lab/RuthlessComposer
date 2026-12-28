//! Where the window stood and how large it was, kept from run to run in `ui.json`, for each settings folder its own.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const FIRST: (f32, f32) = (1440.0, 900.0);
pub const LEAST: (f32, f32) = (900.0, 560.0);

/// The size without the frame, in points as they are without the size chosen for the text. The place of the frame counts as the
/// desktop itself counts: in points on a Mac, in pixels elsewhere. Wayland tells no program where its window is: no place then.
/// While the window fills the screen, both stay what they were before that.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stood { pub size: (f32, f32), pub at: Option<(f32, f32)>, pub scale: f32, pub max: bool }
impl Default for Stood { fn default() -> Self { Stood { size: FIRST, at: None, scale: 1.0, max: false } } }

impl Stood {
    /// How the window begins. What a screen of today cannot show is put right in [`put_right`], once the screens are known.
    pub fn begin(&self, b: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let sound = |v: f32, least: f32| if v.is_finite() { v.clamp(least, 16000.0) } else { least };
        let b = b.with_inner_size([sound(self.size.0, LEAST.0), sound(self.size.1, LEAST.1)]).with_maximized(self.max);
        match self.at { Some((x, y)) if x.is_finite() && y.is_finite() => { let k = if cfg!(target_os = "macos") { 1.0 } else { self.scale.max(0.5) }; b.with_position([x / k, y / k]) } _ => b }
    }
}

/// Sees how the window stands. What it passes through on the way to filling the screen does not count: only how it stood for a moment.
#[derive(Default)]
pub struct Watch { next: Option<((f32, f32), Option<(f32, f32)>, f32, Instant)>, /** It is to fill the screen and does not yet: for how many frames. */ filling: Option<u8> }
impl Watch {
    pub fn new(max: bool) -> Watch { Watch { next: None, filling: max.then_some(0) } }
    pub fn look(&mut self, ctx: &egui::Context, stood: &mut Option<Stood>) {
        let zoom = ctx.zoom_factor();
        let (v, ppp) = ctx.input(|i| (i.viewport().clone(), i.pixels_per_point));
        let Some(inner) = v.inner_rect.map(|r| r.size()).or_else(|| v.maximized.map(|_| ctx.content_rect().size())) else { return };
        // X11 forgets this of a window that is not shown yet, and it is shown after the first picture: then it is said once more.
        if let Some(n) = self.filling.filter(|n| *n < 30 && v.maximized != Some(true)) {
            if n == 3 { ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)) }
            self.filling = Some(n + 1);
            return ctx.request_repaint()
        }
        self.filling = None;
        if v.minimized == Some(true) || v.fullscreen == Some(true) { self.next = None; return }
        let k = if cfg!(target_os = "macos") { zoom } else { ppp };
        self.seen((inner.x * zoom, inner.y * zoom), v.outer_rect.map(|r| (r.left() * k, r.top() * k)), ppp / zoom, v.maximized == Some(true), Instant::now(), stood);
    }
    fn seen(&mut self, size: (f32, f32), at: Option<(f32, f32)>, scale: f32, max: bool, now: Instant, stood: &mut Option<Stood>) {
        if max { self.next = None; stood.get_or_insert_default().max = true; return }
        let size = (size.0.round(), size.1.round());
        let at = at.map(|(x, y)| (x.round(), y.round()));
        match self.next {
            Some((s, a, _, since)) if (s, a) == (size, at) => if now.duration_since(since) > Duration::from_millis(500) { *stood = Some(Stood { size, at, scale, max: false }) },
            _ => self.next = Some((size, at, scale, now)),
        }
    }
    /// The program ends: how it stood last counts, also when that was only just now.
    pub fn end(&mut self, stood: &mut Option<Stood>) { if let Some((size, at, scale, _)) = self.next.take() { *stood = Some(Stood { size, at, scale, max: false }) } }
}

type Place = (f32, f32, f32, f32);
/// Where a window of this place and size goes when it cannot stay: left, top, width, height. A title bar that no screen shows
/// could not be taken hold of, so the window goes to the middle of the first screen. One larger than its screen begins at its corner.
fn better(w: Place, screens: &[Place]) -> Option<(f32, f32)> {
    let first = *screens.first()?;
    // The part of the title bar on this screen. Some of it has to be there to be taken hold of.
    let shows = |s: &Place| ((w.0 + w.2).min(s.0 + s.2) - w.0.max(s.0)).max(0.0) * f32::from(w.1 >= s.1 - 8.0 && w.1 < s.1 + s.3 - 40.0);
    let on = *screens.iter().max_by(|a, b| shows(a).total_cmp(&shows(b)))?;
    if shows(&on) < 120.0 { return Some((first.0 + ((first.2 - w.2) / 2.0).max(0.0), first.1 + ((first.3 - w.3) / 2.0).max(0.0))) }
    let to = (if w.2 > on.2 { on.0 } else { w.0 }, if w.3 > on.3 { on.1 } else { w.1 });
    (to != (w.0, w.1)).then_some(to)
}
/// The window is made and not shown yet: a screen may have been taken away since the last time, or have another size.
pub fn put_right(cc: &eframe::CreationContext, stood: &Stood) {
    let (Some(w), Some(kept)) = (cc.winit_window(), stood.at) else { return };
    let mac = cfg!(target_os = "macos");
    // A Mac gives every screen in its own pixels: counted in points they lie beside each other.
    let k = |scale: f64| if mac { scale as f32 } else { 1.0 };
    let screens: Vec<Place> = w.primary_monitor().into_iter().chain(w.available_monitors()).map(|m| { let (p, s, k) = (m.position(), m.size(), k(m.scale_factor())); (p.x as f32 / k, p.y as f32 / k, s.width as f32 / k, s.height as f32 / k) }).filter(|s| s.2 > 0.0 && s.3 > 0.0).collect();
    let (size, mine) = (w.outer_size(), k(w.scale_factor()));
    let to = better((kept.0, kept.1, size.width as f32 / mine, size.height as f32 / mine), &screens);
    // Pixels are given once more also when nothing is wrong: before the window was there, nobody knew the scale of its screen.
    let Some(to) = to.or((!mac && !stood.max).then_some(kept)) else { return };
    let Ok(mut p) = w.outer_position() else { return };
    (p.x, p.y) = ((to.0 * mine).round() as i32, (to.1 * mine).round() as i32);
    w.set_outer_position(p);
    // Windows takes a window that is moved out of filling the screen.
    if stood.max { w.set_maximized(true) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_never_opens_outside_every_screen() {
        let two = [(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 2560.0, 1440.0)];
        let w = |x, y| (x, y, 1440.0, 900.0);
        assert_eq!(better(w(2500.0, 200.0), &two), None);
        assert_eq!(better(w(-700.0, 50.0), &two), None, "half outside, as somebody put it");
        assert_eq!(better(w(2500.0, 200.0), &two[..1]), Some((240.0, 90.0)), "the second screen is gone");
        assert_eq!(better(w(100.0, -300.0), &two), Some((240.0, 90.0)), "no title bar to take hold of");
        assert_eq!(better((300.0, 80.0, 2500.0, 1000.0), &two[..1]), Some((0.0, 80.0)), "wider than the screen");
        assert_eq!(better(w(0.0, 0.0), &[]), None, "nobody knows the screens");
    }
    #[test]
    fn the_size_before_it_filled_the_screen_is_kept() {
        let (mut w, mut s, t) = (Watch::default(), None, Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        for ms in [0, 600] { w.seen((1300.0, 800.0), Some((60.0, 40.0)), 1.0, false, at(ms), &mut s) }
        let small = Stood { size: (1300.0, 800.0), at: Some((60.0, 40.0)), scale: 1.0, max: false };
        assert_eq!(s, Some(small));
        // On its way it is large already, and nobody says yet that it fills the screen.
        w.seen((1900.0, 1000.0), Some((0.0, 0.0)), 1.0, false, at(700), &mut s);
        w.seen((1920.0, 1050.0), Some((0.0, 0.0)), 1.0, true, at(800), &mut s);
        w.end(&mut s);
        assert_eq!(s, Some(Stood { max: true, ..small }));
        w.seen((1000.0, 700.0), None, 1.0, false, at(900), &mut s);
        w.end(&mut s);
        assert_eq!(s, Some(Stood { size: (1000.0, 700.0), at: None, scale: 1.0, max: false }), "closed at once");
    }
    #[test]
    fn a_broken_settings_file_opens_a_window_all_the_same() {
        let b = Stood { size: (f32::NAN, 3.0), at: Some((f32::INFINITY, 0.0)), ..Default::default() }.begin(Default::default());
        assert_eq!((b.inner_size, b.position), (Some(egui::vec2(LEAST.0, LEAST.1)), None));
    }
}
