//! The pages of a PDF, one below the other.
use crate::engine::News;
use crate::find::Find;
use crate::shots::{STILL, Seen, Shots};
use c4_area_docs::pdf::{Area, Chapter, Goal, PageText, areas};
use c4_area_docs::search::Plain;
use egui::{Context, CursorIcon, Event, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use kit::theme::colors;
use std::path::PathBuf;
use std::sync::Arc;

/// Space around the pages, and between two of them.
const EDGE: f32 = 14.0;
const GAP: f32 = 12.0;
/// 100 percent: a page as large as it is on paper.
const UNIT: f32 = 96.0 / 72.0;
const STEPS: [f32; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 6.0, 8.0];

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Fit { #[default] Width, Page, Free }

/// A place in the document: a page and a point on it.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Spot { pub page: usize, pub x: f32, pub y: f32 }
/// Where somebody was in a document, to come back to.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Place { spot: Spot, fit: Fit, k: f32 }

enum Go { Page(usize), Back(Place), /** Something found: it comes into view. */ Area(usize, Area), /** Where a link leads. */ Part(usize, Area) }
enum State { Opening, Failed(String), Open }

/// A place in the text: a page and the letter before which it is.
type Letter = (usize, usize);

pub struct Sheets {
    shots: Shots,
    state: State,
    pub chapters: Vec<Chapter>,
    words: Vec<Option<Arc<(PageText, Plain)>>>,
    pub fit: Fit,
    /// Points on the screen for one point of the page.
    k: f32,
    changed: f64,
    offset: Vec2,
    view: Vec2,
    set: Option<Vec2>,
    go: Option<Go>,
    zoom: Option<f32>,
    /// The size from before a link showed something larger. The next link goes back to it.
    before: Option<(Fit, f32)>,
    pub dark: bool,
    pick: Option<(Letter, Letter)>,
    menu: Option<String>,
    /// A page in view has no picture yet. For measuring and for tests.
    pub blank: bool,
}

impl Sheets {
    pub fn open(ctx: &Context, path: PathBuf, back: Option<Place>, dark: bool) -> Sheets {
        Sheets { shots: Shots::open(ctx, path, 0, dark), state: State::Opening, chapters: vec![], words: vec![], fit: Fit::Width, k: 0.0, changed: f64::MIN, offset: Vec2::ZERO, view: Vec2::ZERO, set: Some(Vec2::ZERO), go: back.map(Go::Back), zoom: None, before: None, dark, pick: None, menu: None, blank: false }
    }
    pub fn pages(&self) -> usize { self.shots.sizes.len() }
    /// How much memory the pictures use, in bytes.
    pub fn bytes(&self) -> usize { self.shots.bytes }
    pub fn is_open(&self) -> bool { matches!(self.state, State::Open) }
    pub fn go_to(&mut self, page: usize) { self.go = Some(Go::Page(page)) }
    /// The page one reads: the one at a third of the height.
    pub fn page(&self) -> usize { if self.k <= 0.0 { return 0 } self.spot(vec2(self.view.x / 2.0, self.view.y / 3.0)).page }
    pub fn place(&self) -> Option<Place> { (self.k > 0.0).then(|| Place { spot: self.spot(vec2(self.view.x / 2.0, 0.0)), fit: self.fit, k: self.k }) }
    pub fn percent(&self) -> f32 { (self.k / UNIT * 100.0).round() }
    pub fn zoom_to(&mut self, percent: f32) { self.zoom = Some(percent / 100.0 * UNIT) }
    pub fn zoom_step(&mut self, larger: bool) {
        let now = self.k / UNIT;
        let to = if larger { STEPS.iter().find(|s| **s > now * 1.01) } else { STEPS.iter().rev().find(|s| **s < now * 0.99) };
        if let Some(s) = to { self.zoom = Some(s * UNIT) }
    }
    pub fn picked(&self) -> bool { self.pick.is_some_and(|(a, b)| a != b) }
    /// The words that are marked with the mouse.
    pub fn picked_text(&self) -> String {
        let Some((a, b)) = self.span() else { return String::new() };
        (a.0..=b.0).filter_map(|p| { let w = self.words.get(p)?.as_ref()?; Some(w.0.text[self.range(p, &w.0, a, b)?].replace('\t', "  ")) }).collect::<Vec<_>>().join("\n")
    }
    pub fn pick_all(&mut self) { if let Some(n) = self.shots.sizes.len().checked_sub(1) { self.pick = Some(((0, 0), (n, usize::MAX))) } }

    // ------------------------------------------------------------ where things are

    /// The upper edges of all pages, and the size of everything.
    fn layout(&self, k: f32) -> (Vec<f32>, Vec2) {
        let (mut y, mut wide) = (EDGE, 0f32);
        let tops = self.shots.sizes.iter().map(|s| { let t = y; y += s.y * k + GAP; wide = wide.max(s.x * k); t }).collect();
        (tops, vec2(wide + 2.0 * EDGE, y - GAP + EDGE))
    }
    fn left(&self, page: usize, k: f32, all: Vec2) -> f32 { (all.x.max(self.view.x) - self.shots.sizes[page].x * k) / 2.0 }
    /// What is at a point of the window.
    fn spot(&self, at: Vec2) -> Spot {
        let (tops, all) = self.layout(self.k);
        let y = self.offset.y + at.y;
        let page = tops.partition_point(|t| *t <= y).saturating_sub(1);
        if self.shots.sizes.is_empty() { return Spot::default() }
        Spot { page, x: (self.offset.x + at.x - self.left(page, self.k, all)) / self.k, y: (y - tops[page]) / self.k }
    }
    /// How far to scroll to have a place at a point of the window.
    fn offset_for(&self, s: Spot, at: Vec2, k: f32) -> Vec2 {
        let (tops, all) = self.layout(k);
        let page = s.page.min(tops.len().saturating_sub(1));
        vec2(self.left(page, k, all) + s.x * k - at.x, tops[page] + s.y * k - at.y)
    }
    fn fitting(&self, fit: Fit, view: Vec2) -> f32 {
        let wide = self.shots.sizes.iter().map(|s| s.x).fold(1.0, f32::max);
        let width = (view.x - 2.0 * EDGE - 4.0).max(40.0) / wide;
        if fit == Fit::Page { width.min((view.y - 2.0 * EDGE).max(40.0) / self.shots.sizes.get(self.page()).map_or(1.0, |s| s.y)) } else { width }
    }

    // ------------------------------------------------------------ one frame

    fn news(&mut self) {
        for n in self.shots.news() {
            match n {
                News::Open { sizes, chapters } => { self.words = vec![None; sizes.len()]; (self.chapters, self.state) = (chapters, State::Open) }
                News::Failed(why) => self.state = State::Failed(why),
                News::Words(n, w) => if let Some(x) = self.words.get_mut(n) { *x = Some(w) },
                News::Drawn(..) => {}
            }
        }
    }

    /// Shows the pages in what is left of `ui`. Gives back the address of a link that was clicked.
    pub fn show(&mut self, ui: &mut Ui, find: &mut Find) -> Option<String> {
        self.shots.dark = self.dark;
        self.news();
        match &self.state {
            State::Opening => { kit::states::loading(ui, "Opening the document..."); return None }
            State::Failed(why) => { kit::states::empty(ui, kit::Icon::Warning, "This document cannot be shown here", why); return None }
            State::Open => {}
        }
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap();
        let (now, over) = (ctx.input(|i| i.time), ui.rect_contains_pointer(area));
        let first = self.k <= 0.0;
        if first { self.k = self.fitting(Fit::Width, area.size()); self.view = area.size() }
        self.resize(&ctx, area, over, now);
        if first { self.changed = f64::MIN }
        if find.step(self.shots.sizes.len(), self.page(), |n| self.words[n].as_deref().map(|w| &w.1)) { ctx.request_repaint() }
        if std::mem::take(&mut find.moved) && let Some((p, r)) = find.place() && let Some(w) = &self.words[p] && let Some(a) = areas(&w.0, &r).first() { self.go = Some(Go::Area(p, *a)) }
        self.travel();
        let (tops, size) = self.layout(self.k);
        let mut all = egui::ScrollArea::both().id_salt("pages").auto_shrink([false, false]);
        if let Some(o) = self.set.take() { all = all.scroll_offset(vec2(o.x.clamp(0.0, (size.x - area.width()).max(0.0)), o.y.clamp(0.0, (size.y - area.height()).max(0.0)))) }
        let out = all.show_viewport(ui, |ui, seen| self.paint(ui, seen, &tops, size, find, over));
        (self.offset, self.view) = (out.state.clamped_offset(), out.inner_rect.size());
        out.inner
    }

    /// The size: what fits, the wheel with Ctrl, the buttons. What one looks at stays where it is.
    fn resize(&mut self, ctx: &Context, area: Rect, over: bool, now: f64) {
        let top = vec2(self.view.x / 2.0, 0.0);
        let (mut k, mut at, mut to) = (self.k, top, vec2(area.width() / 2.0, 0.0));
        if self.fit != Fit::Free { k = self.fitting(self.fit, area.size()) }
        let wheel = if over { ctx.input(|i| i.zoom_delta()) } else { 1.0 };
        if wheel != 1.0 {
            (k, self.fit, self.before) = (self.k * wheel, Fit::Free, None);
            if let Some(p) = ctx.pointer_hover_pos() { at = p - area.min; to = at }
        }
        if let Some(z) = self.zoom.take() { (k, self.fit, self.before) = (z, Fit::Free, None); at = self.view / 2.0; to = area.size() / 2.0 }
        k = k.clamp(0.1 * UNIT, 8.0 * UNIT);
        if (k / self.k - 1.0).abs() < 1e-4 && (area.size() - self.view).length() < 40.0 { return }
        let s = self.spot(at);
        self.view = area.size();
        self.set = Some(self.offset_for(s, to, k));
        self.changed = now;
        self.k = k;
    }

    /// Where somebody asked to go.
    fn travel(&mut self) {
        let Some(go) = self.go.take() else { return };
        let last = self.shots.sizes.len() - 1;
        let large = |a: &Area| a[2] > a[0] + 4.0 && a[3] > a[1] + 4.0;
        if !matches!(&go, Go::Part(_, a) if large(a)) && let Some((fit, k)) = self.before.take() {
            self.fit = fit;
            self.k = if fit == Fit::Free { k } else { self.fitting(fit, self.view) };
            self.set = Some(self.offset);
        }
        match go {
            Go::Page(p) => { let o = self.set.unwrap_or(self.offset); self.set = Some(vec2(o.x, self.layout(self.k).0[p.min(last)] - EDGE)) }
            Go::Back(p) => {
                self.fit = p.fit;
                self.k = if p.fit == Fit::Free { p.k } else { self.fitting(p.fit, self.view) };
                self.set = Some(self.offset_for(p.spot, vec2(self.view.x / 2.0, 0.0), self.k));
            }
            // A part of a page, as large as it fits. Without a size: from there down.
            Go::Part(p, a) if large(&a) => {
                let room = self.view - Vec2::splat(2.0 * EDGE);
                if self.before.is_none() { self.before = Some((self.fit, self.k)) }
                let most = 5.0 * UNIT;
                let k = (room.x / (a[2] - a[0])).min(room.y / (a[3] - a[1]));
                (self.k, self.fit) = (k.clamp(self.fitting(Fit::Width, self.view).min(most), most), Fit::Free);
                self.set = Some(self.offset_for(Spot { page: p.min(last), x: (a[0] + a[2]) / 2.0, y: (a[1] + a[3]) / 2.0 }, self.view / 2.0, self.k));
            }
            Go::Part(p, a) => {
                let o = self.set.unwrap_or(self.offset);
                self.set = Some(vec2(o.x, self.offset_for(Spot { page: p.min(last), x: 0.0, y: a[1] }, vec2(0.0, EDGE), self.k).y));
            }
            Go::Area(p, a) => {
                let o = self.set.unwrap_or(self.offset);
                let (from, to) = (self.offset_for(Spot { page: p, x: a[0], y: a[1] }, Vec2::ZERO, self.k), self.offset_for(Spot { page: p, x: a[2], y: a[3] }, Vec2::ZERO, self.k));
                // It only moves when the place is not in view already.
                let bring = |o: f32, from: f32, to: f32, view: f32, part: f32| if from < o + 24.0 || to > o + view - 24.0 { from - view * part } else { o };
                self.set = Some(vec2(bring(o.x, from.x, to.x, self.view.x, 0.3), bring(o.y, from.y, to.y, self.view.y, 0.35)));
            }
        }
    }

    fn paint(&mut self, ui: &mut Ui, seen: Rect, tops: &[f32], size: Vec2, find: &Find, over: bool) -> Option<String> {
        let ctx = ui.ctx().clone();
        let dot = ctx.pixels_per_point();
        let (all, _) = ui.allocate_exact_size(size.max(seen.size()), Sense::hover());
        let window = Rect::from_min_size(all.min + seen.min.to_vec2(), seen.size());
        let from = tops.iter().zip(&self.shots.sizes).take_while(|(t, s)| **t + s.y * self.k < seen.min.y).count();
        let pages: Vec<Seen> = (from..tops.len()).take_while(|n| tops[*n] < seen.max.y).map(|n| {
            let at = all.min + vec2(self.left(n, self.k, vec2(all.width(), 0.0)).max(0.0), tops[n]);
            Seen::new(n, self.shots.sizes[n], at, self.k, dot)
        }).collect();
        self.order(&ctx, &pages, window, dot);
        self.blank = self.shots.blank(&pages);
        for s in &pages { self.page_ui(ui, s, window, find) }
        self.shots.trim(&pages);
        self.hands(ui, &pages, window, over)
    }

    fn order(&mut self, ctx: &Context, pages: &[Seen], window: Rect, dot: f32) {
        let (Some(first), Some(last)) = (pages.first(), pages.last()) else { return self.shots.rest() };
        let now = ctx.input(|i| i.time);
        let still = now - self.changed >= STILL;
        if !still { ctx.request_repaint_after(std::time::Duration::from_secs_f64((STILL - (now - self.changed)).clamp(0.01, STILL))) }
        // The page in the middle first, and at the end the ones somebody will see next.
        let mut near = pages.to_vec();
        near.sort_by_key(|s| (s.rect.center().y - window.center().y).abs() as i64);
        let next: Vec<(usize, u32)> = [last.page + 1, first.page.wrapping_sub(1), last.page + 2].into_iter().filter_map(|p| Some((p, (self.shots.sizes.get(p)?.x * self.k * dot).round().max(1.0) as u32))).collect();
        let first = first.page;
        self.shots.order(ctx, &near, window, still, &next, first);
    }

    fn page_ui(&self, ui: &Ui, s: &Seen, window: Rect, find: &Find) {
        let (c, p, size) = (colors(), ui.painter(), self.shots.sizes[s.page]);
        self.shots.paint(p, s, window);
        p.rect_stroke(s.rect, 0.0, Stroke::new(1.0, c.line), StrokeKind::Outside);

        let Some(w) = &self.words[s.page] else { return };
        let on = |a: &Area| { let k = s.rect.width() / size.x; Rect::from_min_max(s.rect.min + vec2(a[0], a[1]) * k, s.rect.min + vec2(a[2], a[3]) * k) };
        // Addresses can be clicked: a line under them says so.
        for l in w.0.links.iter().filter(|l| matches!(l.to, Goal::Url(_)) && l.area[3] - l.area[1] < 30.0) {
            let r = on(&l.area);
            p.line_segment([pos2(r.min.x, r.max.y - r.height() * 0.12), pos2(r.max.x, r.max.y - r.height() * 0.12)], Stroke::new(1.0, c.blue.gamma_multiply(0.7)));
        }
        for (n, r) in find.on(s.page).iter().enumerate() {
            let at = find.at == Some((s.page, n));
            for a in areas(&w.0, r) {
                let r = on(&a).expand(1.0);
                if !r.intersects(window) { continue }
                p.rect_filled(r, 2.0, if at { c.orange.gamma_multiply(0.45) } else { c.amber.gamma_multiply(0.38) });
                if at { p.rect_stroke(r, 2.0, Stroke::new(1.5, c.orange), StrokeKind::Outside); }
            }
        }
        if let Some((a, b)) = self.span() && let Some(r) = self.range(s.page, &w.0, a, b) { for a in areas(&w.0, &r) { p.rect_filled(on(&a), 0.0, c.blue.gamma_multiply(0.32)); } }
    }

    // ------------------------------------------------------------ mouse and keys

    fn hands(&mut self, ui: &mut Ui, pages: &[Seen], window: Rect, over: bool) -> Option<String> {
        let ctx = ui.ctx().clone();
        let r = ui.interact(window, ui.scope_id().with("paper"), Sense::click_and_drag());
        let says = match (pages.first(), pages.last()) { (Some(a), Some(b)) if a.page != b.page => format!("Pages {} to {} of {}", a.page + 1, b.page + 1, self.shots.sizes.len()), (Some(a), _) => format!("Page {} of {}", a.page + 1, self.shots.sizes.len()), _ => "The document".into() };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Document, true, &says));
        let point = |p: Pos2| pages.iter().find(|s| s.rect.contains(p)).map(|s| (s.page, (p - s.rect.min) * (self.shots.sizes[s.page].x / s.rect.width())));
        let link = |p: Pos2| point(p).and_then(|(n, at)| self.words[n].as_ref()?.0.links.iter().find(|l| within(&l.area, at)).map(|l| l.to.clone()));
        let mut open = None;
        let on = r.hover_pos().and_then(link);
        if let Some(g) = &on {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            r.clone().on_hover_text_at_pointer(match g { Goal::Url(u) => u.trim_start_matches("https://").to_string(), Goal::Page(n) | Goal::Part(n, _) => format!("Go to page {}", n + 1) });
        } else if r.hover_pos().and_then(point).is_some_and(|(n, at)| self.words[n].as_ref().is_some_and(|w| w.0.letters.iter().any(|l| within(&l.area, at)))) { ctx.set_cursor_icon(CursorIcon::Text) }

        let (touch, shift, start) = ctx.input(|i| (i.has_touch_screen(), i.modifiers.shift, i.pointer.press_origin()));
        if r.drag_started_by(PointerButton::Primary) && !touch && let Some(l) = start.and_then(|p| self.letter(pages, p, true)) { self.pick = Some((l, l)) }
        if r.dragged_by(PointerButton::Primary) && !touch && let Some(p) = r.interact_pointer_pos() {
            if let (Some((a, _)), Some(l)) = (self.pick, self.letter(pages, p, true)) { self.pick = Some((a, l)) }
            // Held above or below the window: it moves along.
            let far = if p.y < window.min.y { p.y - window.min.y } else { (p.y - window.max.y).max(0.0) };
            if far != 0.0 { self.set = Some(self.offset + vec2(0.0, far.clamp(-60.0, 60.0) * 0.4)); ctx.request_repaint() }
        }
        if r.dragged_by(PointerButton::Middle) { self.set = Some(self.offset - r.drag_delta()); ctx.set_cursor_icon(CursorIcon::Grabbing) }
        if r.clicked() {
            r.request_focus();
            let several = r.double_clicked() || r.triple_clicked();
            let l = r.interact_pointer_pos().and_then(|p| self.letter(pages, p, !several));
            match (&on, l) {
                (Some(Goal::Url(u)), _) => open = Some(u.clone()),
                (Some(Goal::Page(n)), _) => self.go = Some(Go::Page(*n)),
                (Some(Goal::Part(n, a)), _) => self.go = Some(Go::Part(*n, *a)),
                (_, Some(l)) if r.triple_clicked() => self.pick = self.around(l, |c| c == '\n'),
                (_, Some(l)) if r.double_clicked() => self.pick = self.around(l, |c| !c.is_alphanumeric()),
                (_, Some(l)) if shift && self.pick.is_some() => self.pick = self.pick.map(|(a, _)| (a, l)),
                _ => self.pick = None,
            }
            if self.go.is_some() { ctx.request_repaint() }
        }
        if r.secondary_clicked() { self.menu = match &on { Some(Goal::Url(u)) => Some(u.clone()), _ => None } }
        let mut todo = 0;
        kit::menu::context(&r, |ui| {
            use kit::{Icon, menu};
            let key = |k| ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(Modifiers::COMMAND, k));
            let (copy, whole) = (key(Key::C), key(Key::A));
            if let Some(u) = &self.menu {
                if menu::item(ui, Icon::Jump, "Open the link", "").clicked() { todo = 3 }
                if menu::item(ui, Icon::Copy, "Copy the address", "").clicked() { ui.ctx().copy_text(u.clone()) }
                menu::separator(ui);
            }
            if menu::item_with(ui, Icon::Copy, "Copy", &copy, None, if self.picked() { "" } else { "Mark some words with the mouse first" }).clicked() { todo = 1 }
            if menu::item(ui, Icon::None, "Mark everything", &whole).clicked() { todo = 2 }
        });
        if todo == 3 { open = self.menu.clone() }

        // The keys, unless somebody types somewhere.
        let free = !ctx.text_edit_focused() && (over || r.has_focus());
        if (free && self.picked() && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)))) || todo == 1 { ctx.copy_text(self.picked_text()) }
        if (free && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A))) || todo == 2 { self.pick_all() }
        if free { self.keys(ui, window) }
        open
    }
    fn keys(&mut self, ui: &mut Ui, window: Rect) {
        let (page, line) = (window.height() * 0.9, 60.0);
        let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND, Key::Plus) || hit(Modifiers::COMMAND, Key::Equals) { self.zoom_step(true) }
        if hit(Modifiers::COMMAND, Key::Minus) { self.zoom_step(false) }
        if hit(Modifiers::COMMAND, Key::Num0) { self.fit = Fit::Width }
        if hit(Modifiers::NONE, Key::Home) { self.go = Some(Go::Page(0)) }
        if hit(Modifiers::NONE, Key::End) { self.set = Some(vec2(self.offset.x, f32::MAX)) }
        if hit(Modifiers::NONE, Key::Escape) { self.pick = None }
        let mut by = Vec2::ZERO;
        for (m, k, d) in [(Modifiers::SHIFT, Key::Space, vec2(0.0, page)), (Modifiers::NONE, Key::Space, vec2(0.0, -page)), (Modifiers::NONE, Key::PageDown, vec2(0.0, -page)), (Modifiers::NONE, Key::PageUp, vec2(0.0, page)), (Modifiers::NONE, Key::ArrowDown, vec2(0.0, -line)), (Modifiers::NONE, Key::ArrowUp, vec2(0.0, line)), (Modifiers::NONE, Key::ArrowRight, vec2(-line, 0.0)), (Modifiers::NONE, Key::ArrowLeft, vec2(line, 0.0))] { if hit(m, k) { by += d } }
        if by != Vec2::ZERO { ui.scroll_with_delta(by) }
        if self.zoom.is_some() || self.go.is_some() || self.set.is_some() { ui.ctx().request_repaint() }
    }

    // ------------------------------------------------------------ marked words

    /// The letter nearest to a point of the window. `after`: right of its middle, the next one is meant.
    fn letter(&self, pages: &[Seen], p: Pos2, after: bool) -> Option<Letter> {
        let s = pages.iter().min_by(|a, b| a.rect.distance_sq_to_pos(p).total_cmp(&b.rect.distance_sq_to_pos(p)))?;
        let w = &self.words[s.page].as_ref()?.0;
        let at = (p - s.rect.min) * (self.shots.sizes[s.page].x / s.rect.width());
        let far = |a: &Area| { let (x, y) = ((a[0] - at.x).max(at.x - a[2]).max(0.0), (a[1] - at.y).max(at.y - a[3]).max(0.0)); x + 4.0 * y };
        let (n, l) = w.letters.iter().enumerate().min_by(|a, b| far(&a.1.area).total_cmp(&far(&b.1.area)))?;
        Some((s.page, n + (after && at.x > (l.area[0] + l.area[2]) / 2.0) as usize))
    }
    fn span(&self) -> Option<(Letter, Letter)> { self.pick.filter(|(a, b)| a != b).map(|(a, b)| (a.min(b), a.max(b))) }
    /// The marked part of one page, as bytes of its text.
    fn range(&self, page: usize, w: &PageText, a: Letter, b: Letter) -> Option<std::ops::Range<usize>> {
        if page < a.0 || page > b.0 || w.letters.is_empty() { return None }
        let from = if page == a.0 { a.1 } else { 0 };
        let to = if page == b.0 { b.1.min(w.letters.len()) } else { w.letters.len() };
        (from < to).then(|| w.letters[from].from as usize..w.letters[to - 1].to as usize)
    }
    /// The word or the line around a letter.
    fn around(&self, (page, n): Letter, end: impl Fn(char) -> bool) -> Option<(Letter, Letter)> {
        let w = &self.words[page].as_ref()?.0;
        let l = w.letters.get(n.min(w.letters.len().checked_sub(1)?))?;
        let at = l.from as usize;
        let from = w.text[..at].char_indices().rev().find(|(_, c)| end(*c)).map_or(0, |(i, c)| i + c.len_utf8());
        let to = w.text[at..].find(&end).map_or(w.text.len(), |i| at + i);
        let a = w.letters.partition_point(|l| (l.from as usize) < from);
        let b = w.letters.partition_point(|l| (l.from as usize) < to);
        (a < b).then_some(((page, a), (page, b)))
    }
}
fn within(a: &Area, p: Vec2) -> bool { p.x >= a[0] && p.x <= a[2] && p.y >= a[1] && p.y <= a[3] }
