//! A help topic or the manual inside a driver: HTML, Markdown or plain text, laid out with the program's own fonts.
//! Reading the file and unpacking its pictures happens on another thread.
use crate::find::Find;
use c4_area_docs::pdf::Chapter;
use c4_area_docs::search::Plain;
use kit::doc::{Doc, Look};
use egui::{Context, Frame, Key, Margin, Modifiers, ScrollArea, Ui, Vec2, vec2};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

struct Loaded { doc: Doc, plain: Vec<Plain>, heads: Vec<Chapter> }

pub struct Page {
    news: Receiver<Result<Loaded, String>>,
    doc: Option<Doc>,
    plain: Vec<Plain>,
    failed: Option<String>,
    /// The headings. Their page is the number of the paragraph.
    pub chapters: Vec<Chapter>,
    pub zoom: f32,
    go: Option<(usize, f32)>,
    /// The paragraph at the upper edge, and how much of it is above the edge.
    pub top: usize,
    into: f32,
    /// How far down it stands, and how much further it has to go before it is drawn again.
    down: f32,
    on: f32,
}

/// Read and unpack a page on another thread.
fn load(ctx: &Context, path: PathBuf, format: String) -> Receiver<Result<Loaded, String>> {
    let (out, news) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let r = std::fs::read(&path).map_err(|_| "The file is not on this computer any more. Open the guide again.".to_string()).map(|b| {
            let text = String::from_utf8_lossy(&b);
            let mut doc = match format.as_str() { "html" => Doc::html(&text), "markdown" => Doc::markdown(&text), _ => Doc::plain(&text) };
            doc.unpack();
            let least = doc.heads().iter().map(|h| h.0).min().unwrap_or(1);
            let heads = doc.heads().into_iter().map(|(l, title, page)| Chapter { depth: (l - least) as usize, title, page }).collect();
            Loaded { plain: doc.words().iter().map(|w| Plain::new(w)).collect(), heads, doc }
        });
        let _ = out.send(r);
        ctx.request_repaint();
    });
    news
}

impl Page {
    pub fn open(ctx: &Context, path: PathBuf, format: String, zoom: f32, back: Option<(usize, f32)>) -> Page {
        let (top, into) = back.unwrap_or_default();
        Page { news: load(ctx, path, format), doc: None, plain: vec![], failed: None, chapters: vec![], zoom, go: None, top, into, down: 0.0, on: 0.0 }
    }
    /// Where one reads, to come back to. It stays right in another size and another width.
    pub fn place(&self) -> (usize, f32) { (self.top, self.into) }
    /// The file is a new one. The old page stays until the new one is ready.
    pub fn again(&mut self, ctx: &Context, path: PathBuf, format: String) { self.news = load(ctx, path, format) }
    pub fn go_to(&mut self, block: usize) { self.go = Some((block, 0.0)) }
    pub fn zoom_by(&mut self, by: f32) { self.zoom = (self.zoom * by).clamp(0.7, 2.6) }

    pub fn show(&mut self, ui: &mut Ui, find: &mut Find) -> Option<String> {
        let mut new = false;
        if let Ok(r) = self.news.try_recv() {
            match r { Ok(l) => { (self.doc, self.plain, self.chapters) = (Some(l.doc), l.plain, l.heads); new = true } Err(e) => self.failed = Some(e) }
        }
        if let Some(why) = &self.failed { kit::states::empty(ui, kit::Icon::Warning, "This document cannot be shown here", why); return None }
        let Some(doc) = &mut self.doc else { kit::states::loading(ui, "Opening the document..."); return None };
        if doc.is_empty() { kit::states::empty(ui, kit::Icon::File, "Nothing is written here", "This document has no text in it."); return None }
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap();
        let over = ui.rect_contains_pointer(area);
        if over { let z = ctx.input(|i| i.zoom_delta()); if z != 1.0 { self.zoom = (self.zoom * z).clamp(0.7, 2.6) } }
        if find.step(self.plain.len(), self.top, |n| self.plain.get(n)) { ctx.request_repaint() }
        let mut all = ScrollArea::vertical().id_salt("page").auto_shrink([false, false]);
        // A new page starts at its beginning, or where it was left.
        if new { all = all.vertical_scroll_offset(0.0); if (self.top, self.into) != (0, 0.0) && self.go.is_none() { self.go = Some((self.top, self.into)) } }
        else if self.on != 0.0 { all = all.vertical_scroll_offset(self.down + self.on) }
        let mut look = Look { marks: find.parts(), at: find.at, reveal: find.moved, go: self.go.take(), zoom: self.zoom, hand_links: true, ..Default::default() };
        let out = all.show(ui, |ui| {
            if over && !ctx.text_edit_focused() {
                let page = area.height() * 0.9;
                let mut by = Vec2::ZERO;
                for (m, k, d) in [(Modifiers::SHIFT, Key::Space, page), (Modifiers::NONE, Key::Space, -page), (Modifiers::NONE, Key::PageDown, -page), (Modifiers::NONE, Key::PageUp, page), (Modifiers::NONE, Key::ArrowDown, -60.0), (Modifiers::NONE, Key::ArrowUp, 60.0), (Modifiers::NONE, Key::Home, 1e9), (Modifiers::NONE, Key::End, -1e9)] { if ui.input_mut(|i| i.consume_key(m, k)) { by.y += d } }
                if by != Vec2::ZERO { ui.scroll_with_delta(by) }
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Plus) || i.consume_key(Modifiers::COMMAND, Key::Equals)) { self.zoom = (self.zoom * 1.1).min(2.6) }
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Minus)) { self.zoom = (self.zoom / 1.1).max(0.7) }
                if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Num0)) { self.zoom = 1.0 }
            }
            Frame::new().inner_margin(Margin::symmetric(22, 16)).show(ui, |ui| { doc.read(ui, &mut look); ui.add_space(24.0); ui.allocate_space(vec2(1.0, 1.0)) });
        });
        (self.down, self.on) = (out.state.clamped_offset().y, look.scroll);
        (self.top, self.into) = (look.top, look.into);
        let clicked = look.clicked.take();
        find.moved = false;
        clicked
    }
}
