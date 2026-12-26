//! One page to put things on, such as a floor plan. The hand moves it, the wheel zooms it, and whoever shows it draws on
//! top. Places on it are parts of the page: `[0.5, 0.5]` is the middle, whatever the size.
//!
//! ```ignore
//! self.drawing.open(ui.ctx(), &path, page, turn);          // every frame is fine
//! if let Some(v) = self.drawing.show(ui, dragging) { ui.painter_at(v.area).circle_filled(v.at([0.2, 0.7]), 9.0, ink); }
//! ```
use crate::engine::News;
use crate::shots::{STILL, Seen, Shots};
use egui::{Align2, Context, CornerRadius, CursorIcon, PointerButton, Pos2, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use kit::pan::{self, Wheel};
use kit::theme::{colors, small};
use kit::{Icon, states};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Space around the page when all of it is in view.
const EDGE: f32 = 18.0;
/// The largest it gets: points on the screen for one of the page.
const NEAREST: f32 = 9.0;

/// A file, a page of it, and how it is turned.
type Which = (PathBuf, usize, i64);
/// The part of the page in the middle of the view, and the size: points on the screen for one of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cam { at: Vec2, k: f32 }

#[derive(Default)]
pub struct Drawing {
    of: Option<Which>,
    shots: Option<Shots>,
    failed: Option<String>,
    ready: bool,
    cam: Option<Cam>,
    goal: Option<Cam>,
    /// Nobody has moved it: it goes on fitting into the window.
    fits: bool,
    /// The part of the page that matters (left, top, right, bottom): all of it is in view at first, and the wide margins of
    /// the sheet are not. Set it when [`Drawing::open`] says that something new is shown.
    pub home: Option<[f32; 4]>,
    /// So much of the view is covered at its lower edge: what fills the view stands above it.
    pub below: f32,
    /// Fitting the whole sheet, margins and all.
    sheet: bool,
    wheel: Wheel,
    /// What is being dragged has been in the middle of the view: from now on the edges pull the page along. Something that
    /// comes from a list beside it crosses the edge first.
    inside: bool,
    changed: f64,
    /// Where one was on the others.
    places: HashMap<Which, Cam>,
    pub dark: bool,
}

/// Where the page is on the screen in this frame.
#[derive(Clone)]
pub struct View {
    /// What can be seen of it.
    pub area: Rect,
    /// The whole page, also what is out of view.
    pub paper: Rect,
    /// Everything that is not a thing put on top: clicks and the menu.
    pub ground: Response,
    /// 1 when all of the page is in view, 2 when it is twice as large.
    pub zoom: f32,
}
impl View {
    pub fn at(&self, p: [f32; 2]) -> Pos2 { self.paper.min + vec2(p[0], p[1]) * self.paper.size() }
    pub fn part(&self, p: Pos2) -> [f32; 2] { let v = (p - self.paper.min) / self.paper.size(); [v.x, v.y] }
}

fn fitting(view: Vec2, size: Vec2) -> f32 { ((view.x - 2.0 * EDGE).max(60.0) / size.x).min((view.y - 2.0 * EDGE).max(60.0) / size.y) }

impl Drawing {
    /// True when it is another one than before.
    pub fn open(&mut self, ctx: &Context, path: &Path, page: usize, turn: i64) -> bool {
        let of = (path.to_path_buf(), page, turn);
        if self.of.as_ref() == Some(&of) { return false }
        if let (Some(was), Some(c), false) = (self.of.take(), self.cam, self.fits) { self.places.insert(was, c); }
        self.cam = self.places.get(&of).copied();
        (self.goal, self.fits, self.failed, self.ready) = (None, self.cam.is_none(), None, false);
        (self.home, self.sheet) = (None, false);
        self.shots = Some(Shots::open(ctx, of.0.clone(), turn, self.dark));
        self.of = Some(of);
        true
    }
    pub fn close(&mut self) { *self = Drawing { dark: self.dark, places: std::mem::take(&mut self.places), ..Default::default() } }
    /// All that matters in view, and when it is already, the whole sheet.
    pub fn fit(&mut self) { self.sheet = self.fits && !self.sheet && self.home.is_some(); self.fits = true; self.goal = None; self.cam = self.cam.map(|c| Cam { at: c.at, k: 0.0 }) }
    pub fn zoom_by(&mut self, f: f32) { if let Some(c) = self.goal.or(self.cam) { self.fits = false; self.goal = Some(Cam { at: c.at, k: c.k * f }) } }
    /// Bring a place into the middle, near enough to see it.
    pub fn go_to(&mut self, p: [f32; 2]) { if let Some(c) = self.cam { self.fits = false; self.goal = Some(Cam { at: vec2(p[0], p[1]), k: c.k.max(0.9) }) } }
    /// Every picture that is needed is there. For tests and for measuring.
    pub fn sharp(&self) -> bool { self.ready && self.shots.as_ref().is_some_and(|s| s.bytes > 0) }

    /// The page in what is left of `ui`. Nothing while it opens, or when it cannot be shown: the page says so itself.
    /// `busy`: something on it is being dragged, so it comes along at the edges.
    pub fn show(&mut self, ui: &mut Ui, busy: bool) -> Option<View> {
        let shots = self.shots.as_mut()?;
        if shots.dark != self.dark { shots.dark = self.dark }
        for n in shots.news() { match n { News::Open { .. } => self.ready = true, News::Failed(why) => self.failed = Some(why), _ => {} } }
        if let Some(why) = &self.failed { states::empty(ui, Icon::Warning, "This drawing cannot be shown", why); return None }
        if !self.ready { states::loading(ui, "Opening the drawing..."); return None }
        let page = self.of.as_ref().map_or(0, |o| o.1);
        let Some(size) = shots.sizes.get(page).copied() else { states::empty(ui, Icon::Warning, "This drawing cannot be shown", &format!("Its file has no page {}.", page + 1)); return None };

        let area = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(area);
        let ground = ui.interact(area, ui.scope_id().with("drawing"), Sense::click_and_drag());
        ground.widget_info(|| WidgetInfo::labeled(Role::Document, true, "The drawing"));
        let free = vec2(area.width(), (area.height() - self.below).max(area.height() * 0.4));
        let whole = fitting(free, size);
        let mut cam = self.cam.unwrap_or(Cam { at: vec2(0.5, 0.5), k: whole });
        let was = cam;
        if self.fits {
            cam = match self.home.filter(|_| !self.sheet) {
                Some([l, t, r, b]) => Cam { at: vec2((l + r) / 2.0, (t + b) / 2.0), k: fitting(free, vec2((r - l).max(0.05), (b - t).max(0.05)) * size).clamp(whole, whole * 3.0) },
                None => Cam { at: vec2(0.5, 0.5), k: whole },
            };
            cam.at.y += (area.height() - free.y) / 2.0 / cam.k / size.y;
        }
        let range = whole * 0.4..=NEAREST.max(whole * 1.5);
        let (slide, f) = self.wheel.turn(ui, area, busy);
        if (f - 1.0).abs() > 1e-4 && let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            // What is under the pointer stays there.
            let k = (cam.k * f).clamp(*range.start(), *range.end());
            let off = p - area.center();
            cam = Cam { at: cam.at + (off / cam.k - off / k) / size, k };
            (self.goal, self.fits) = (None, false);
        }
        let mut move_by = slide;
        if ground.dragged() || ui.rect_contains_pointer(area) && ui.input(|i| i.pointer.button_down(PointerButton::Middle)) { move_by += ui.input(|i| i.pointer.delta()); ui.ctx().set_cursor_icon(CursorIcon::Grabbing) }
        let held = ui.input(|i| i.pointer.latest_pos()).filter(|p| busy && area.contains(*p));
        self.inside = busy && (self.inside || held.is_some_and(|p| area.shrink(44.0).contains(p)));
        if self.inside && held.is_some() { move_by -= pan::edge(ui, area) }
        if move_by != Vec2::ZERO { cam.at -= move_by / cam.k / size; (self.goal, self.fits) = (None, false) }
        if let Some(g) = self.goal {
            let g = Cam { at: g.at, k: g.k.clamp(*range.start(), *range.end()) };
            let t = 1.0 - (-ui.input(|i| i.stable_dt).min(0.05) * 11.0).exp();
            cam = Cam { at: cam.at + (g.at - cam.at) * t, k: cam.k * (g.k / cam.k).powf(t) };
            if ((g.at - cam.at) * size * cam.k).length() < 0.4 && (g.k / cam.k - 1.0).abs() < 0.002 { cam = g; self.goal = None }
            ui.ctx().request_repaint();
        }
        // The page never leaves the window.
        cam.at = cam.at.clamp(Vec2::ZERO, Vec2::splat(1.0));
        let now = ui.input(|i| i.time);
        if cam.k != was.k || self.cam.is_none() { self.changed = if self.cam.is_none() { f64::MIN } else { now } }
        self.cam = Some(cam);

        let dot = ui.ctx().pixels_per_point();
        let seen = Seen::new(page, size, area.center() - cam.at * size * cam.k, cam.k, dot);
        let still = now - self.changed >= STILL;
        if !still { ui.ctx().request_repaint_after(Duration::from_secs_f64((STILL - (now - self.changed)).clamp(0.01, STILL))) }
        shots.order(ui.ctx(), &[seen], area, still, &[], page);
        let p = ui.painter_at(area);
        p.rect_filled(area, 0.0, colors().window);
        shots.paint(&p, &seen, area);
        p.rect_stroke(seen.rect, 0.0, Stroke::new(1.0, colors().line), StrokeKind::Outside);
        shots.trim(&[seen]);
        Some(View { area, paper: seen.rect, ground, zoom: cam.k / whole })
    }
}

/// All pages of a file as small pictures, to choose some of them.
#[derive(Default)]
pub struct Pages { of: Option<PathBuf>, shots: Option<Shots>, failed: Option<String>, ready: bool }
/// A small picture is so wide, and its place so high.
const THUMB: Vec2 = vec2(196.0, 168.0);

impl Pages {
    pub fn open(&mut self, ctx: &Context, path: &Path) {
        if self.of.as_deref() == Some(path) { return }
        *self = Pages { of: Some(path.to_path_buf()), shots: Some(Shots::open(ctx, path.to_path_buf(), 0, false)), failed: None, ready: false }
    }
    /// How many there are, as soon as that is known.
    pub fn count(&self) -> Option<usize> { self.ready.then(|| self.shots.as_ref().map_or(0, |s| s.sizes.len())) }
    pub fn show(&mut self, ui: &mut Ui, high: f32, on: &mut BTreeSet<usize>) {
        let Some(shots) = &mut self.shots else { return };
        for n in shots.news() { match n { News::Open { .. } => self.ready = true, News::Failed(why) => self.failed = Some(why), _ => {} } }
        if let Some(why) = &self.failed { return states::note(ui, Icon::Warning, why) }
        if !self.ready { return states::loading(ui, "Opening the file...") }
        let all = shots.sizes.clone();
        ScrollArea::vertical().id_salt("pages").max_height(high).min_scrolled_height(high).auto_shrink([false, false]).show(ui, |ui| {
            let (c, dot, window) = (colors(), ui.ctx().pixels_per_point(), ui.clip_rect());
            let row = ((ui.available_width() + 10.0) / (THUMB.x + 10.0)).floor().max(1.0) as usize;
            let mut seen = vec![];
            for (r, line) in all.chunks(row).enumerate() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), THUMB.y + 10.0), Sense::hover());
                for (i, size) in line.iter().enumerate() {
                    let n = r * row + i;
                    let cell = Rect::from_min_size(rect.min + vec2(i as f32 * (THUMB.x + 10.0), 0.0), THUMB);
                    let resp = ui.interact(cell, ui.scope_id().with(("page", n)), Sense::click());
                    let chosen = on.contains(&n);
                    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, chosen, format!("Page {}", n + 1)));
                    if resp.clicked() && !on.remove(&n) { on.insert(n); }
                    if !cell.intersects(window) { continue }
                    let p = ui.painter();
                    p.rect(cell, CornerRadius::same(6), if chosen { c.accent_soft } else if resp.hovered() { c.row_hover } else { c.raised }, Stroke::new(if chosen { 2.0 } else { 1.0 }, if chosen { c.accent } else { c.line }), StrokeKind::Inside);
                    let room = vec2(THUMB.x - 16.0, THUMB.y - 34.0);
                    let k = (room.x / size.x).min(room.y / size.y);
                    let at = pos2(cell.center().x - size.x * k / 2.0, cell.top() + 8.0 + (room.y - size.y * k) / 2.0);
                    let s = Seen::new(n, *size, at, k, dot);
                    shots.paint(p, &s, window);
                    seen.push(s);
                    p.text(pos2(cell.center().x, cell.bottom() - 13.0), Align2::CENTER_CENTER, format!("Page {}", n + 1), small(), if chosen { c.strong } else { c.muted });
                    if chosen { Icon::Ok.paint_filled(p, pos2(cell.right() - 14.0, cell.top() + 14.0), 18.0, c.accent) }
                    resp.on_hover_cursor(CursorIcon::PointingHand);
                }
            }
            shots.order(ui.ctx(), &seen, window, true, &[], 0);
        });
    }
}
