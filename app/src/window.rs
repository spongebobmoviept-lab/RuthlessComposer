//! Where the window stood and how large it was, kept from run to run in `ui.json`, for each settings folder its own.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const FIRST: (f32, f32) = (1440.0, 900.0);
pub const LEAST: (f32, f32) = (900.0, 560.0);
/// A window that has not changed for so long has come to rest.
const REST: Duration = Duration::from_millis(500);

/// The size without the frame, in points as they are without the size chosen for the text. The place of the frame counts as the
/// desktop itself counts: in points on a Mac, in pixels elsewhere. Wayland tells no program where its window is: no place then.
/// While the window fills the screen, both stay what they were before that.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stood { pub size: (f32, f32), pub at: Option<(f32, f32)>, pub scale: f32, pub max: bool }
impl Default for Stood { fn default() -> Self { Stood { size: FIRST, at: None, scale: 1.0, max: false } } }

impl Stood {
    /// The size that `at` belongs to, counted like it. One that fills the screen is as large as that now: what counts is the size
    /// it gets back when it no longer does.
    fn outer(&self, now: (f32, f32), mac: bool) -> (f32, f32) {
        let k = if mac { 1.0 } else { self.scale.max(0.5) };
        if self.max { (self.size.0 * k, self.size.1 * k) } else { now }
    }
    /// How the window begins. A Mac fills the screen in [`put_right`]: done here, the place it goes back to would be higher by the
    /// title bar. What a screen of today cannot show is put right in [`put_right`], once the screens are known.
    pub fn begin(&self, b: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let sound = |v: f32, least: f32| if v.is_finite() { v.clamp(least, 16000.0) } else { least };
        let b = b.with_inner_size([sound(self.size.0, LEAST.0), sound(self.size.1, LEAST.1)]).with_maximized(self.max && !cfg!(target_os = "macos"));
        match self.at { Some((x, y)) if x.is_finite() && y.is_finite() => { let k = if cfg!(target_os = "macos") { 1.0 } else { self.scale.max(0.5) }; b.with_position([x / k, y / k]) } _ => b }
    }
}

/// Sees how the window stands. What it passes through on the way to filling the screen does not count: only how it stood for a moment.
#[derive(Default)]
pub struct Watch {
    next: Option<Next>,
    /// It is to fill the screen and does not yet: for how many frames.
    filling: Option<u8>,
    /// On a Mac nobody says while the program runs that the window fills the screen (zoomed) or lies in the Dock: the window
    /// library leaves it out, because asking in the middle of an event can hang. So the window is asked itself, once each time it
    /// has come to rest, and when the program ends.
    ask: Option<Box<dyn Fn() -> bool>>,
}
struct Next { size: (f32, f32), at: Option<(f32, f32)>, scale: f32, since: Instant, /** Whether it fills the screen, asked at rest. */ full: Option<bool> }
impl Watch {
    pub fn new(max: bool) -> Watch { Watch { filling: max.then_some(0), ..Default::default() } }
    /// For a Mac. The window has filled the screen from the start then, if it is to.
    pub fn asking(ask: impl Fn() -> bool + 'static) -> Watch { Watch { ask: Some(Box::new(ask)), ..Default::default() } }
    pub fn look(&mut self, ctx: &egui::Context, stood: &mut Option<Stood>) {
        let zoom = ctx.zoom_factor();
        let (mut v, ppp) = ctx.input(|i| (i.viewport().clone(), i.pixels_per_point));
        if self.ask.is_some() {
            // What is said about these two is how it began. A window in the Dock has no place.
            (v.maximized, v.minimized) = (None, Some(v.inner_rect.is_none()));
            // Into the Dock at once after it was moved: that place counts.
            if v.minimized == Some(true) { return self.end(stood) }
        }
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
        if let Some(t) = self.rest() { ctx.request_repaint_after(t) }
    }
    fn seen(&mut self, size: (f32, f32), at: Option<(f32, f32)>, scale: f32, max: bool, now: Instant, stood: &mut Option<Stood>) {
        if max { self.next = None; stood.get_or_insert_default().max = true; return }
        let size = (size.0.round(), size.1.round());
        let at = at.map(|(x, y)| (x.round(), y.round()));
        match &mut self.next {
            Some(n) if (n.size, n.at) == (size, at) => if now.duration_since(n.since) > REST {
                let full = *n.full.get_or_insert_with(|| self.ask.as_ref().is_some_and(|ask| ask()));
                n.keep(full, stood)
            },
            _ => self.next = Some(Next { size, at, scale, since: now, full: None }),
        }
    }
    /// How long until it has come to rest and is to be looked at once more. Nothing else may draw a picture by then.
    fn rest(&self) -> Option<Duration> { self.next.as_ref().filter(|n| n.full.is_none()).map(|n| REST.saturating_sub(n.since.elapsed()) + Duration::from_millis(20)) }
    /// The program ends: how it stood last counts, also when that was only just now.
    pub fn end(&mut self, stood: &mut Option<Stood>) {
        if let Some(n) = self.next.take() { n.keep(n.full.unwrap_or_else(|| self.ask.as_ref().is_some_and(|ask| ask())), stood) }
    }
}
impl Next {
    fn keep(&self, full: bool, stood: &mut Option<Stood>) {
        if full { stood.get_or_insert_default().max = true } else { *stood = Some(Stood { size: self.size, at: self.at, scale: self.scale, max: false }) }
    }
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
/// For Linux, where a window as large as its screen is neither cut nor moved by the desktop: the place and the size without the frame
/// of one that was kept as large as the screen of today or larger. It gets a little smaller than the screen, with room for the frame
/// and the title bar, and stands on it as a whole. `None`: it is smaller than its screen, and [`better`] says where it goes.
#[cfg(any(test, target_os = "linux"))]
fn fitted(w: Place, scale: f32, screens: &[Place]) -> Option<Place> {
    let on = |s: &&Place| ((w.0 + w.2).min(s.0 + s.2) - w.0.max(s.0)).max(0.0) * ((w.1 + w.3).min(s.1 + s.3) - w.1.max(s.1)).max(0.0);
    let s = screens.iter().max_by(|a, b| on(a).total_cmp(&on(b))).filter(|s| on(s) > 0.0).or(screens.first())?;
    if w.2 < s.2 && w.3 < s.3 { return None }
    let axis = |at: f32, long: f32, from: f32, room: f32, frame: f32, least: f32| {
        let long = if long < room { long } else { (room - frame).max(least) };
        (at.min(from + room - frame - long).max(from), long)
    };
    let ((x, wide), (y, high)) = (axis(w.0, w.2, s.0, s.2, 16.0 * scale, LEAST.0 * scale), axis(w.1, w.3, s.1, s.3, 80.0 * scale, LEAST.1 * scale));
    Some((x, y, wide, high))
}
/// The window is made and not shown yet: a screen may have been taken away since the last time, or have another size.
pub fn put_right(cc: &eframe::CreationContext, stood: &Stood) {
    if let Some(kept) = stood.at { back_on_screen(cc, kept, stood) }
    if cfg!(target_os = "macos") && stood.max && let Some(w) = cc.winit_window() { w.set_maximized(true) }
}
fn back_on_screen(cc: &eframe::CreationContext, kept: (f32, f32), stood: &Stood) {
    let Some(w) = cc.winit_window() else { return };
    let mac = cfg!(target_os = "macos");
    // A Mac gives every screen in its own pixels: counted in points they lie beside each other.
    let k = |scale: f64| if mac { scale as f32 } else { 1.0 };
    let screens: Vec<Place> = w.primary_monitor().into_iter().chain(w.available_monitors()).map(|m| { let (p, s, k) = (m.position(), m.size(), k(m.scale_factor())); (p.x as f32 / k, p.y as f32 / k, s.width as f32 / k, s.height as f32 / k) }).filter(|s| s.2 > 0.0 && s.3 > 0.0).collect();
    // The window library has cut the window to the screen by now, so the size that was kept is looked at.
    #[cfg(target_os = "linux")]
    if !stood.max && let z = stood.scale.max(0.5) && let Some((x, y, wide, high)) = fitted((kept.0, kept.1, stood.size.0 * z, stood.size.1 * z), z, &screens) {
        let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(wide.round() as u32, high.round() as u32));
        if let Ok(mut p) = w.outer_position() { (p.x, p.y) = (x.round() as i32, y.round() as i32); w.set_outer_position(p) }
        return
    }
    let (size, mine) = (w.outer_size(), k(w.scale_factor()));
    let (wide, high) = stood.outer((size.width as f32 / mine, size.height as f32 / mine), mac);
    let to = better((kept.0, kept.1, wide, high), &screens);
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
    fn a_window_larger_than_the_screen_of_today_stands_on_it_as_a_whole() {
        let screens = [(0.0, 0.0, 1600.0, 1000.0), (1600.0, 0.0, 1920.0, 1080.0)];
        let one = &screens[..1];
        assert_eq!(fitted((100.0, 20.0, 1800.0, 1000.0), 1.0, one), Some((0.0, 0.0, 1584.0, 920.0)));
        assert_eq!(fitted((100.0, 20.0, 1600.0, 1000.0), 1.0, one), Some((0.0, 0.0, 1584.0, 920.0)), "as an earlier version kept it");
        assert_eq!(fitted((900.0, 20.0, 1000.0, 1200.0), 1.0, one), Some((584.0, 0.0, 1000.0, 920.0)), "too high only");
        assert_eq!(fitted((1700.0, 30.0, 1950.0, 900.0), 1.0, &screens), Some((1600.0, 30.0, 1904.0, 900.0)), "on the second screen");
        assert_eq!(fitted((4000.0, 30.0, 1950.0, 900.0), 1.0, one), Some((0.0, 20.0, 1584.0, 900.0)), "its screen is gone");
        assert_eq!(fitted((0.0, 0.0, 2400.0, 1500.0), 1.5, one), Some((0.0, 0.0, 1576.0, 880.0)), "room for a larger title bar");
        assert_eq!(fitted((0.0, 0.0, 1440.0, 900.0), 1.0, &[(0.0, 0.0, 800.0, 480.0)]), Some((0.0, 0.0, 900.0, 560.0)), "never below the least");
        assert_eq!(fitted((900.0, 200.0, 1440.0, 900.0), 1.0, one), None, "half outside, as somebody put it");
        assert_eq!(fitted((0.0, 0.0, 1440.0, 900.0), 1.0, &[]), None);
    }
    #[test]
    fn a_window_that_fills_the_screen_goes_back_to_its_own_place() {
        // As Windows says it: a little larger than the screen on every side.
        let (one, full) = ([(0.0, 0.0, 1920.0, 1200.0)], (1936.0, 1168.0));
        let place = |s: Stood| { let (x, y) = s.at.unwrap(); let (w, h) = s.outer(full, false); better((x, y, w, h), &one) };
        let kept = Stood { size: (1100.0, 750.0), at: Some((240.0, 150.0)), scale: 1.0, max: true };
        assert_eq!(place(kept), None, "it stays where it was");
        assert_eq!(place(Stood { at: Some((2500.0, 150.0)), ..kept }), Some((410.0, 225.0)), "its screen is gone: the middle, for its own size");
        assert_eq!((Stood { scale: 1.5, ..kept }.outer(full, false), Stood { scale: 2.0, ..kept }.outer(full, true)), ((1650.0, 1125.0), (1100.0, 750.0)), "pixels, on a Mac points");
        assert_eq!(Stood { max: false, ..kept }.outer((1116.0, 789.0), false), (1116.0, 789.0));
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
    fn a_mac_is_asked_once_when_the_window_has_come_to_rest() {
        use std::{cell::Cell, rc::Rc};
        let (full, asked) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
        let (f, a) = (full.clone(), asked.clone());
        let (mut w, mut s, t) = (Watch::asking(move || { a.set(a.get() + 1); f.get() }), None, Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        let small = Stood { size: (1100.0, 668.0), at: Some((150.0, 90.0)), scale: 1.0, max: false };
        for ms in [0, 300, 600, 900, 1200] { w.seen(small.size, small.at, 1.0, false, at(ms), &mut s) }
        assert_eq!((s, asked.get()), (Some(small), 1));
        // It grows: nobody asks on the way.
        full.set(true);
        for n in 0..50u16 { w.seen((1200.0 + f32::from(n), 700.0), small.at, 1.0, false, at(1300 + u64::from(n) * 16), &mut s) }
        assert_eq!((s, asked.get()), (Some(small), 1));
        for ms in [2200, 2800, 3000] { w.seen((1920.0, 928.0), Some((0.0, 30.0)), 1.0, false, at(ms), &mut s) }
        assert_eq!((s, asked.get()), (Some(Stood { max: true, ..small }), 2), "the size from before is kept");
        w.end(&mut s);
        assert_eq!((s, asked.get()), (Some(Stood { max: true, ..small }), 2));
        // Back, and closed at once.
        full.set(false);
        w.seen(small.size, small.at, 1.0, false, at(3100), &mut s);
        w.end(&mut s);
        assert_eq!((s, asked.get()), (Some(small), 3));
    }
    #[test]
    fn a_window_in_the_dock_of_a_mac_keeps_its_place() {
        let ctx = egui::Context::default();
        let look = |w: &mut Watch, s: &mut Option<Stood>, r: Option<egui::Rect>| {
            let mut i = egui::RawInput::default();
            // What the window library said when the window was made, for as long as the program runs.
            *i.viewports.entry(egui::ViewportId::ROOT).or_default() = egui::ViewportInfo { inner_rect: r, outer_rect: r, maximized: Some(false), minimized: Some(false), ..Default::default() };
            ctx.run_ui(i, |ui| w.look(ui.ctx(), s)).textures_delta.clear();
        };
        let (mut w, mut s) = (Watch::asking(|| false), None);
        look(&mut w, &mut s, Some(egui::Rect::from_min_size(egui::pos2(170.0, 110.0), egui::vec2(1050.0, 680.0))));
        look(&mut w, &mut s, None);
        w.end(&mut s);
        assert_eq!(s.map(|s| (s.size, s.at)), Some(((1050.0, 680.0), Some((170.0, 110.0)))));
    }
    #[test]
    fn a_window_that_was_moved_is_looked_at_once_more_when_it_rests() {
        let ctx = egui::Context::default();
        let (mut w, mut s) = (Watch::new(false), None);
        let mut look = |w: &mut Watch| {
            let mut i = egui::RawInput::default();
            let r = Some(egui::Rect::from_min_size(egui::pos2(170.0, 110.0), egui::vec2(1050.0, 680.0)));
            *i.viewports.entry(egui::ViewportId::ROOT).or_default() = egui::ViewportInfo { inner_rect: r, outer_rect: r, maximized: Some(false), minimized: Some(false), ..Default::default() };
            let mut o = ctx.run_ui(i, |ui| w.look(ui.ctx(), &mut s));
            o.textures_delta.clear();
            o.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for _ in 0..3 { look(&mut w); }
        let wait = look(&mut w);
        assert!(wait > Duration::ZERO && wait < Duration::from_millis(600), "{wait:?}");
        std::thread::sleep(wait);
        look(&mut w);
        assert_eq!(look(&mut w), Duration::MAX, "then it is quiet");
        assert_eq!(s.map(|s| (s.size, s.at)), Some(((1050.0, 680.0), Some((170.0, 110.0)))), "kept without a quit");
    }
    #[test]
    fn a_broken_settings_file_opens_a_window_all_the_same() {
        let b = Stood { size: (f32::NAN, 3.0), at: Some((f32::INFINITY, 0.0)), ..Default::default() }.begin(Default::default());
        assert_eq!((b.inner_size, b.position), (Some(egui::vec2(LEAST.0, LEAST.1)), None));
    }
}
