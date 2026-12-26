//! The finished pictures of the pages, and what is drawn next. This side only puts pictures on the screen: what is not
//! drawn yet shows the picture of another size, stretched, until the sharp one is here.
use crate::engine::{CELL, Engine, News, Shot, Strip, high};
use egui::{Align2, Color32, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use kit::theme::small;
use std::collections::HashMap;
use std::path::PathBuf;

/// Pixels of a page that is still drawn in one piece. A larger one is drawn in squares, only where one looks.
const WHOLE: f32 = 8.0e6;
/// All pictures together, in bytes. What was seen longest ago goes first.
const MOST: usize = 200 << 20;
/// What goes to the graphics card in one frame, in bytes.
const A_FRAME: usize = 3 << 20;
/// A new size is drawn sharp once it stands still for this long, in seconds.
pub const STILL: f64 = 0.12;

struct Piece { top: u32, high: u32, bytes: usize, image: Option<egui::ColorImage>, texture: Option<TextureHandle> }
struct Sheet { pieces: Vec<Piece>, used: u64 }
impl Sheet {
    fn new(strips: Vec<Strip>, used: u64) -> Sheet { Sheet { used, pieces: strips.into_iter().map(|s| Piece { top: s.top, high: s.image.height() as u32, bytes: s.image.pixels().len() * 4, image: Some(s.image), texture: None }).collect() } }
    fn ready(&self) -> bool { self.pieces.iter().all(|p| p.texture.is_some()) }
    fn bytes(&self) -> usize { self.pieces.iter().map(|p| p.bytes).sum() }
}

/// A page on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Seen { pub page: usize, pub rect: Rect, /// Pixels across it.
    pub wide: u32 }
impl Seen {
    /// A page of this size with its corner here, on whole pixels: only so it is sharp. `k`: points on the screen for one of the page.
    pub fn new(page: usize, size: Vec2, at: Pos2, k: f32, dot: f32) -> Seen {
        let snap = |v: f32| (v * dot).round() / dot;
        let wide = (size.x * k * dot).round().max(1.0) as u32;
        Seen { page, wide, rect: Rect::from_min_size(pos2(snap(at.x), snap(at.y)), vec2(wide as f32, high(wide, size) as f32) / dot) }
    }
}

pub struct Shots {
    engine: Engine,
    pub sizes: Vec<Vec2>,
    all: HashMap<Shot, Sheet>,
    frame: u64,
    pub dark: bool,
    /// How much memory the pictures use, in bytes.
    pub bytes: usize,
}
impl Shots {
    pub fn open(ctx: &Context, path: PathBuf, turn: i64, dark: bool) -> Shots { Shots { engine: Engine::open(ctx, path, turn), sizes: vec![], all: HashMap::new(), frame: 0, dark, bytes: 0 } }
    /// Once in every frame: takes in what was drawn. The rest of the news is the caller's.
    pub fn news(&mut self) -> Vec<News> {
        self.frame += 1;
        let mut rest = vec![];
        for n in self.engine.news() {
            match n {
                News::Drawn(s, strips) => { self.all.insert(s, Sheet::new(strips, self.frame)); }
                n => { if let News::Open { sizes, .. } = &n { self.sizes = sizes.clone() } rest.push(n) }
            }
        }
        rest
    }
    /// A page in view has no picture yet.
    pub fn blank(&self, pages: &[Seen]) -> bool { pages.iter().any(|s| !self.all.iter().any(|(k, x)| k.page == s.page && k.cell.is_none() && x.ready())) }
    /// Nothing is in view.
    pub fn rest(&mut self) { self.engine.want(vec![], 0) }

    /// Says what has to be drawn, the most important page first, and hands finished pictures to the graphics card, a few
    /// megabytes in a frame. `still`: the size does not change right now. `next`: pages that come into view soon, and how wide.
    pub fn order(&mut self, ctx: &Context, pages: &[Seen], window: Rect, still: bool, next: &[(usize, u32)], near: usize) {
        let dot = ctx.pixels_per_point();
        let mut want: Vec<Shot> = vec![];
        for s in pages {
            // While the size still changes, only a page without any picture gets one.
            if !still && self.all.keys().any(|x| x.page == s.page && x.cell.is_none()) { continue }
            want.push(self.whole(s.page, s.wide));
            if want[want.len() - 1].wide == s.wide { continue }
            let part = window.intersect(s.rect);
            if !still || !part.is_positive() { continue }
            let on = |v: f32, from: f32| ((v - from) * dot).max(0.0) as u32 / CELL;
            for y in on(part.min.y, s.rect.min.y)..=on(part.max.y, s.rect.min.y) { for x in on(part.min.x, s.rect.min.x)..=on(part.max.x, s.rect.min.x) {
                let c = Shot { page: s.page, wide: s.wide, dark: self.dark, cell: Some((x, y)) };
                let a = c.area(self.sizes[s.page]);
                if a[0] < a[2] && a[1] < a[3] { want.push(c) }
            } }
        }
        if still { for (p, wide) in next { want.push(self.whole(*p, *wide)) } }
        let (mut left, frame) = (A_FRAME, self.frame);
        for s in &want {
            let Some(sheet) = self.all.get_mut(s) else { continue };
            sheet.used = frame;
            for p in sheet.pieces.iter_mut().filter(|p| p.image.is_some()) {
                if left == 0 { ctx.request_repaint(); break }
                left = left.saturating_sub(p.bytes);
                p.texture = p.image.take().map(|i| ctx.load_texture("page", i, TextureOptions::LINEAR));
            }
        }
        want.retain(|s| !self.all.contains_key(s));
        self.engine.want(want, near);
    }
    /// The picture of a whole page at this size, or a smaller one when that would be too large.
    fn whole(&self, page: usize, wide: u32) -> Shot {
        let s = self.sizes[page];
        let most = (WHOLE * s.x / s.y).sqrt() as u32;
        Shot { page, wide: if wide <= most { wide } else { (most as f32 * 0.7) as u32 }, dark: self.dark, cell: None }
    }

    /// The paper and what is on it.
    pub fn paint(&self, p: &Painter, s: &Seen, window: Rect) {
        let size = self.sizes[s.page];
        p.rect_filled(s.rect, 0.0, if self.dark { Color32::from_gray(27) } else { Color32::WHITE });
        let exact = Shot { page: s.page, wide: s.wide, dark: self.dark, cell: None };
        // The sharp one, else the nearest size there is, larger ones before smaller ones.
        let best = self.all.get_key_value(&exact).filter(|(_, x)| x.ready()).or_else(|| self.all.iter().filter(|(k, x)| k.page == s.page && k.cell.is_none() && x.ready()).min_by_key(|(k, _)| (k.dark != self.dark, k.wide.abs_diff(s.wide) * if k.wide < s.wide { 2 } else { 1 })));
        let best = best.or_else(|| self.all.get_key_value(&exact));
        let put = |k: &Shot, sheet: &Sheet| {
            let a = k.area(size);
            let (x, y) = (s.rect.width() / k.wide as f32, s.rect.height() / k.high(size) as f32);
            for q in &sheet.pieces {
                let r = Rect::from_min_max(s.rect.min + vec2(a[0] as f32 * x, q.top as f32 * y), s.rect.min + vec2(a[2] as f32 * x, (q.top + q.high) as f32 * y));
                if let Some(t) = q.texture.as_ref().filter(|_| r.intersects(window)) { p.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE); }
            }
        };
        match best {
            Some((k, sheet)) => {
                put(k, sheet);
                if sheet.pieces.is_empty() { p.text(s.rect.center(), Align2::CENTER_CENTER, "This page cannot be drawn. Another program may show it.", small(), Color32::GRAY); }
            }
            None => { let at = window.intersect(s.rect).center(); p.text(at, Align2::CENTER_CENTER, format!("Page {}", s.page + 1), small(), Color32::GRAY); }
        }
        for (k, sheet) in self.all.iter().filter(|(k, x)| k.page == s.page && k.wide == s.wide && k.cell.is_some() && k.dark == self.dark && x.ready()) { put(k, sheet) }
    }

    /// Keeps the memory small.
    pub fn trim(&mut self, pages: &[Seen]) {
        let (dark, frame) = (self.dark, self.frame);
        // A page that is sharp needs no other pictures of itself.
        for s in pages {
            let sharp = self.all.get(&Shot { page: s.page, wide: s.wide, dark, cell: None }).is_some_and(Sheet::ready);
            if sharp { self.all.retain(|k, _| k.page != s.page || (k.wide == s.wide && k.dark == dark && k.cell.is_none())) }
        }
        self.bytes = self.all.values().map(Sheet::bytes).sum();
        while self.bytes > MOST {
            let Some(old) = self.all.iter().filter(|(k, x)| x.used < frame && !(k.cell.is_none() && pages.iter().any(|s| s.page == k.page))).min_by_key(|(_, x)| x.used).map(|(k, _)| *k) else { break };
            if let Some(x) = self.all.remove(&old) { self.bytes -= x.bytes() }
        }
    }
}
