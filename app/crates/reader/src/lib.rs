//! A reader for manuals: a PDF, an HTML or a Markdown page, shown with this program's own means. No other program and
//! no internet is needed. Pages are drawn on threads of their own, so scrolling never waits for them.
//!
//! ```ignore
//! self.reader.open(ui.ctx(), &Paper { id, title, path, format, stamp });   // every frame is fine
//! if let Some(link) = self.reader.show(ui) { .. }                          // a link was clicked
//! ```
pub mod drawing;
mod engine;
mod find;
pub mod outside;
mod page;
mod sheets;
mod shots;

use c4_area_docs::pdf::Chapter;
use egui::{Context, Key, Response, RichText, Ui, vec2};
use find::Find;
use kit::theme::{colors, small};
use kit::{Files, Icon, Size, icon_button, icon_toggle, menu, toast};
use sheets::{Fit, Sheets};
use std::collections::HashMap;
use std::path::PathBuf;

/// A document on this computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paper {
    /// Its name in the program. The reader remembers where you were in it.
    pub id: String,
    /// What it is called. A copy gets this name.
    pub title: String,
    pub path: PathBuf,
    /// `pdf`, `html`, `markdown` or `text`.
    pub format: String,
    /// Changes when the file does. The document is then read again.
    pub stamp: i64,
}

enum Body { Pdf(Box<Sheets>), Page(Box<page::Page>) }
#[derive(Clone, Copy)]
enum Back { Pdf(sheets::Place), Page((usize, f32)) }

#[derive(Default)]
pub struct Reader {
    paper: Option<Paper>,
    body: Option<Body>,
    find: Find,
    /// Where you were in the documents of this session.
    places: HashMap<String, Back>,
    contents: bool,
    ask: Option<Files<Paper>>,
    /// The page number while somebody types it.
    typed: Option<String>,
    to_find: bool,
    /// Dark paper with light ink. Whoever shows the reader may keep it between two starts.
    pub dark: bool,
    zoom: f32,
}

impl Reader {
    /// Show this document. Nothing happens when it is open already.
    pub fn open(&mut self, ctx: &Context, paper: &Paper) {
        if self.paper.as_ref() == Some(paper) { return }
        self.keep_place();
        let same = self.paper.as_ref().is_some_and(|p| p.id == paper.id);
        // The same page with more pictures in it: the old one stays until the new one is ready.
        if let (true, Some(Body::Page(p))) = (same && paper.format != "pdf", &mut self.body) { p.again(ctx, paper.path.clone(), paper.format.clone()); self.paper = Some(paper.clone()); return }
        // Another document: what was looked for in the last one is not looked for in this one.
        if !same { self.find = Find::default(); self.contents = false }
        if self.zoom == 0.0 { self.zoom = 1.0 }
        let back = self.places.get(&paper.id).copied();
        self.body = Some(if paper.format == "pdf" { Body::Pdf(Box::new(Sheets::open(ctx, paper.path.clone(), match back { Some(Back::Pdf(p)) => Some(p), _ => None }, self.dark))) }
            else { Body::Page(Box::new(page::Page::open(ctx, paper.path.clone(), paper.format.clone(), self.zoom, match back { Some(Back::Page(o)) => Some(o), _ => None }))) });
        self.typed = None;
        self.paper = Some(paper.clone());
    }
    pub fn close(&mut self) { self.keep_place(); (self.paper, self.body) = (None, None) }
    /// The document that is open.
    pub fn paper(&self) -> Option<&Paper> { self.paper.as_ref() }
    /// Mark these words, and go to the first of them from this page on (the first page is 1).
    pub fn seek(&mut self, words: &str, page: usize) { self.find.ask(words, page.saturating_sub(1)) }
    /// Go to a page (the first one is 1).
    pub fn go_to(&mut self, page: usize) { if let Some(Body::Pdf(s)) = &mut self.body { s.go_to(page.saturating_sub(1)) } }
    /// Put the cursor into the field that finds words.
    pub fn start_find(&mut self) { self.to_find = true }
    /// Where the reader stands, as a text that changes with it. For measuring.
    #[doc(hidden)]
    pub fn place(&self) -> String { match &self.body { Some(Body::Pdf(s)) => format!("{:?}", s.place()), Some(Body::Page(p)) => format!("{:?}", p.place()), None => String::new() } }
    /// A page in view has no picture yet. For measuring.
    #[doc(hidden)]
    pub fn blank(&self) -> bool { matches!(&self.body, Some(Body::Pdf(s)) if s.blank) }
    /// Memory the pictures of the pages take, in bytes.
    pub fn bytes(&self) -> usize { match &self.body { Some(Body::Pdf(s)) => s.bytes(), _ => 0 } }

    fn keep_place(&mut self) {
        let Some(p) = &self.paper else { return };
        let back = match &self.body { Some(Body::Pdf(s)) => s.place().map(Back::Pdf), Some(Body::Page(p)) => Some(Back::Page(p.place())), None => None };
        if let Some(b) = back { self.places.insert(p.id.clone(), b); }
    }

    /// The document with its tools above it, in what is left of `ui`. Gives back the address of a link that was
    /// clicked: it may be a guide of the program itself.
    pub fn show(&mut self, ui: &mut Ui) -> Option<String> { self.show_with(ui, |_| {}) }
    /// The same, with more entries in the menu at the right (`kit::menu::item`).
    pub fn show_with(&mut self, ui: &mut Ui, more: impl FnOnce(&mut Ui)) -> Option<String> {
        self.body.as_ref()?;
        self.tools(ui, more);
        self.saving(ui.ctx());
        if !self.contents || self.chapters().len() < 2 { return self.sheet(ui) }
        let [side, rest] = kit::split::columns(ui, "reader", [Size::Fixed(210.0, 120.0), Size::Rest(200.0)]);
        kit::pane(ui, side, |ui| self.contents_ui(ui));
        kit::pane(ui, rest, |ui| self.sheet(ui))
    }
    fn sheet(&mut self, ui: &mut Ui) -> Option<String> {
        ui.push_id("sheet", |ui| match &mut self.body {
            Some(Body::Pdf(s)) => { s.dark = self.dark; ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, colors().window); s.show(ui, &mut self.find) }
            Some(Body::Page(p)) => { ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, colors().pane); let r = p.show(ui, &mut self.find); self.zoom = p.zoom; r }
            None => None,
        }).inner
    }
    fn chapters(&self) -> &[Chapter] { match &self.body { Some(Body::Pdf(s)) => &s.chapters, Some(Body::Page(p)) => &p.chapters, None => &[] } }

    fn contents_ui(&mut self, ui: &mut Ui) {
        let now = match &self.body { Some(Body::Pdf(s)) => s.page(), Some(Body::Page(p)) => p.top, None => 0 };
        let all = self.chapters().to_vec();
        // The chapter one is in: the last that begins here or before.
        let on = all.iter().rposition(|c| c.page <= now);
        let mut go = None;
        let id = self.paper.as_ref().map(|p| p.id.clone()).unwrap_or_default();
        kit::scroll(ui, &format!("contents of {id}"), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            for (n, c) in all.iter().enumerate() { if chapter(ui, c, on == Some(n)).clicked() { go = Some(c.page) } }
        });
        if let Some(p) = go { match &mut self.body { Some(Body::Pdf(s)) => s.go_to(p), Some(Body::Page(x)) => x.go_to(p), None => {} } ui.ctx().request_repaint() }
    }

    // ------------------------------------------------------------ the row of tools

    fn tools(&mut self, ui: &mut Ui, more: impl FnOnce(&mut Ui)) {
        let c = colors();
        ui.painter().rect_filled(egui::Rect::from_min_size(ui.available_rect_before_wrap().min, vec2(ui.available_width(), kit::sizes().bar)), 0.0, c.raised);
        let narrow = ui.available_width() < 620.0;
        kit::toolbar(ui, |ui| {
            if self.chapters().len() > 1 && icon_toggle(ui, Icon::Sidebar, "Contents of this document", self.contents).clicked() { self.contents = !self.contents }
            match &mut self.body {
                Some(Body::Pdf(s)) if s.is_open() => {
                    let (now, all) = (s.page() + 1, s.pages());
                    if all > 1 {
                        if !narrow && icon_button(ui, Icon::Left, "The page before").clicked() { s.go_to(now.saturating_sub(2)) }
                        let mut t = self.typed.clone().unwrap_or_else(|| now.to_string());
                        let r = kit::field(ui, &mut t, "Page", if all > 99 { 46.0 } else { 38.0 });
                        if r.gained_focus() { self.typed = Some(now.to_string()) }
                        if r.changed() { self.typed = Some(t.clone()) }
                        if r.lost_focus() { if ui.input(|i| i.key_pressed(Key::Enter)) && let Ok(n) = t.trim().parse::<usize>() { s.go_to(n.clamp(1, all) - 1) } self.typed = None }
                        ui.label(RichText::new(format!("of {all}")).color(c.muted));
                        if !narrow && icon_button(ui, Icon::Right, "The next page").clicked() { s.go_to(now.min(all - 1)) }
                        ui.add_space(6.0);
                    }
                    if icon_button(ui, Icon::Remove, "Smaller").clicked() { s.zoom_step(false) }
                    let r = kit::button(ui, Icon::None, &format!("{} %", s.percent())).on_hover_text(kit::keys::named("How large the pages are. The wheel with Ctrl changes it too"));
                    egui::Popup::menu(&r).show(|ui| {
                        ui.set_min_width(170.0);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if menu::item_with(ui, Icon::None, "As wide as the window", "", Some(s.fit == Fit::Width), "").clicked() { s.fit = Fit::Width }
                        if menu::item_with(ui, Icon::None, "The whole page", "", Some(s.fit == Fit::Page), "").clicked() { s.fit = Fit::Page }
                        menu::separator(ui);
                        for p in [50.0, 75.0, 100.0, 125.0, 150.0, 200.0, 300.0, 400.0] { if menu::item(ui, Icon::None, &format!("{p} %"), "").clicked() { s.zoom_to(p) } }
                    });
                    if icon_button(ui, Icon::Add, "Larger").clicked() { s.zoom_step(true) }
                    if icon_toggle(ui, Icon::Moon, "Dark paper. In drawings black and white change places: look at wire colors on white paper", self.dark).clicked() { self.dark = !self.dark }
                }
                Some(Body::Page(p)) => {
                    if icon_button(ui, Icon::Remove, "Smaller text").clicked() { p.zoom_by(1.0 / 1.1) }
                    if icon_button(ui, Icon::Add, "Larger text").clicked() { p.zoom_by(1.1) }
                }
                _ => {}
            }
            // Its own identity: what appears at the left must not take the cursor out of the field.
            let id = ui.scope_id().with("find");
            ui.scope_builder(egui::UiBuilder::new().scope_id(id).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.more(ui, more);
                self.find_ui(ui);
            });
        });
    }

    /// From the right edge inwards. Nothing moves while one types: the count stands left of the field.
    fn find_ui(&mut self, ui: &mut Ui) {
        let c = colors();
        let (all, done) = (self.find.total(), self.find.done());
        let mut turn = |ui: &mut Ui, icon, tip: &str, back| if ui.add_enabled_ui(all > 0, |ui| icon_button(ui, icon, tip).clicked()).inner { self.find.turn(back) };
        turn(ui, Icon::Down, &kit::keys::named("The next place (Enter)"), false);
        turn(ui, Icon::Up, &kit::keys::named("The place before (Shift+Enter)"), true);
        let wide = (ui.available_width() - 62.0).min(210.0);
        if wide < 60.0 { return }
        let r = kit::search(ui, &mut self.find.text, "Find in this document", wide);
        if std::mem::take(&mut self.to_find) { r.request_focus(); }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { let back = ui.input(|i| i.modifiers.shift); self.find.turn(back); r.request_focus(); }
        if !self.find.is_on() { return }
        let t = match (all, done) { (0, true) => "not here".into(), (0, false) => "...".into(), (n, true) => format!("{} of {n}", self.find.number()), (n, false) => format!("{} of {n}+", self.find.number()) };
        ui.label(RichText::new(t).font(small()).color(if all == 0 && done { c.warn } else { c.muted }));
    }

    fn more(&mut self, ui: &mut Ui, more: impl FnOnce(&mut Ui)) {
        let Some(p) = self.paper.clone() else { return };
        let r = icon_button(ui, Icon::More, "More for this document");
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(200.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            if menu::item(ui, Icon::Save, "Save a copy...", "").clicked() { self.save_copy() }
            if menu::item(ui, Icon::Jump, "Open in another program", "").clicked() && let Err(e) = outside::open(&p.path.display().to_string()) { toast::error(ui.ctx(), e) }
            more(ui);
        });
    }
    /// Ask where a copy of the open document should go.
    pub fn save_copy(&mut self) {
        let Some(p) = self.paper.clone() else { return };
        let end = p.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        self.ask = Some(Files::save("Save a copy", &outside::file_name(&p.title, &p.path), p).kind("This kind of document", &[&end]));
    }
    fn saving(&mut self, ctx: &Context) {
        if let Some((p, to)) = Files::show(&mut self.ask, ctx) {
            match std::fs::copy(&p.path, &to[0]) { Ok(_) => toast::ok(ctx, format!("Saved as {}", to[0].display())), Err(e) => toast::error(ctx, format!("{} could not be written: {e}", to[0].display())) }
        }
    }
}

/// One line of the contents list.
fn chapter(ui: &mut Ui, c: &Chapter, on: bool) -> Response {
    let (k, z) = (colors(), kit::sizes());
    let left = 12.0 + 12.0 * c.depth.min(5) as f32;
    let ink = if on { k.strong } else if c.depth == 0 { k.text } else { k.muted };
    let g = ui.painter().layout(c.title.clone(), kit::theme::body(), ink, (ui.available_width() - left - 8.0).max(40.0));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (g.size().y + 8.0).max(z.row - 2.0)), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &c.title));
    if on { ui.painter().rect_filled(r, 0.0, k.accent_soft); } else if resp.hovered() { ui.painter().rect_filled(r, 0.0, k.row_hover); }
    ui.painter().galley(egui::pos2(r.min.x + left, r.center().y - g.size().y / 2.0), g, ink);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
