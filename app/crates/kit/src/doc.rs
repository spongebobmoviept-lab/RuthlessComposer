//! A page to read: Markdown or simple HTML, the way drivers carry their manuals. It is drawn with the program's own
//! fonts and colors. Pictures come out of the page itself (`data:`); nothing is ever fetched.
//!
//! [`Doc::show`] draws it as it is. A reader uses [`Doc::read`]: marks on what was found, a place to go to, a larger
//! size, and links handed back instead of opened in the browser.
use crate::theme::{body, colors, mono, semibold, sizes, small};
use base64::Engine;
use egui::text::{LayoutJob, TextFormat};
use egui::text_selection::LabelSelectionState;
use egui::{ColorImage, CornerRadius, FontId, Frame, Galley, Label, Margin, OpenUrl, Rect, RichText, Sense, Stroke, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long one frame may spend on learning how high the paragraphs are that nobody sees yet.
const LEARN: Duration = Duration::from_millis(3);

/// A few words that look the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span { pub text: String, pub bold: bool, pub italic: bool, pub code: bool, pub link: String }
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// 1 to 6.
    Head(u8, Vec<Span>),
    Text(Vec<Span>),
    /// How deep, and what stands before it: a dot or a number.
    Item(usize, String, Vec<Span>),
    Code(String),
    /// Rows of cells. The first row is the heading.
    Table(Vec<Vec<Vec<Span>>>),
    /// The address (`data:...`) and what the page says it shows.
    Picture(String, String),
    Rule,
}
enum Shown { Ready(ColorImage), Here(TextureHandle), Missing }

/// What a reader adds to a page.
#[derive(Default)]
pub struct Look<'a> {
    /// For every block, where in its words ([`Doc::words`]) something was found.
    pub marks: &'a [Option<Vec<Range<usize>>>],
    /// The one that is looked at: block, and which of that block.
    pub at: Option<(usize, usize)>,
    /// Bring that one into view.
    pub reveal: bool,
    /// Bring this block to the upper edge, with this part of it (0 to 1) already above.
    pub go: Option<(usize, f32)>,
    /// 1.0 is the size of the program's own text.
    pub zoom: f32,
    /// Links come back in `clicked` instead of opening the browser.
    pub hand_links: bool,
    pub clicked: Option<String>,
    /// The block at the upper edge, for a contents list, and how much of it is above the edge (0 to 1).
    pub top: usize,
    pub into: f32,
    /// Scroll on by this before the next frame. Either what lies above the edge is higher now, and then nothing moves
    /// for the eye, or it is the way to `go` or `reveal`.
    pub scroll: f32,
}

#[derive(Default)]
pub struct Doc { pub blocks: Vec<Block>, seen: HashMap<usize, Shown>, /// How high each block is, for a width and a size of the text. A guess until it is known.
    high: Vec<f32>, known: Vec<bool>, high_for: (f32, f32, f32) }
impl Doc {
    pub fn markdown(text: &str) -> Doc { Doc { blocks: markdown(text), ..Default::default() } }
    pub fn html(text: &str) -> Doc { Doc { blocks: html(text), ..Default::default() } }
    /// Text as it is, line by line.
    pub fn plain(text: &str) -> Doc { Doc { blocks: text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).map(|p| Block::Text(vec![Span { text: p.into(), ..Default::default() }])).collect(), ..Default::default() } }
    pub fn is_empty(&self) -> bool { self.blocks.is_empty() }

    /// The words of every block: what [`Look::marks`] counts in. Cells of a table stand one after the other.
    pub fn words(&self) -> Vec<String> {
        let join = |s: &[Span]| s.iter().map(|s| s.text.as_str()).collect::<String>();
        self.blocks.iter().map(|b| match b {
            Block::Head(_, s) | Block::Text(s) | Block::Item(_, _, s) => join(s),
            Block::Code(t) => t.clone(),
            Block::Table(rows) => rows.iter().flatten().fold(String::new(), |t, c| t + &join(c) + "\n"),
            Block::Picture(..) | Block::Rule => String::new(),
        }).collect()
    }
    /// The headings: how deep, the words, the block.
    pub fn heads(&self) -> Vec<(u8, String, usize)> { self.blocks.iter().enumerate().filter_map(|(n, b)| match b { Block::Head(l, s) => Some((*l, s.iter().map(|s| s.text.trim()).collect::<Vec<_>>().join(" "), n)), _ => None }).collect() }
    /// Unpack the pictures now. Meant for another thread: the page is then ready when it is shown.
    pub fn unpack(&mut self) {
        for (n, b) in self.blocks.iter().enumerate() { if let Block::Picture(from, _) = b { self.seen.insert(n, picture(from).map_or(Shown::Missing, Shown::Ready)); } }
    }

    /// The page, as wide as there is room but never wider than one reads comfortably.
    pub fn show(&mut self, ui: &mut Ui) { self.read(ui, &mut Look { zoom: 1.0, ..Default::default() }) }

    /// The page for a reader. Only what is seen is laid out at once. How high the rest is, is learned a little in each
    /// frame, so that the longest page opens without a stop.
    pub fn read(&mut self, ui: &mut Ui, look: &mut Look) {
        let zoom = if look.zoom > 0.0 { look.zoom } else { 1.0 };
        ui.set_max_width(ui.available_width().min(780.0 * zoom));
        ui.spacing_mut().item_spacing.y = 6.0;
        let width = ui.available_width();
        let now = (width.round(), zoom, sizes().font);
        if self.high.len() != self.blocks.len() {
            self.high = self.blocks.iter().enumerate().map(|(n, b)| guess(b, self.seen.get(&n), width, zoom)).collect();
            self.known = vec![false; self.blocks.len()];
        } else if self.high_for != now { self.known.fill(false) } // the old heights are good guesses
        self.high_for = now;
        let edge = ui.clip_rect();
        let window = edge.expand(200.0);
        let sure = !self.known.contains(&false);
        let (mut top, mut way, mut out) = (None, None, Out::default());
        // One picture in a frame: each is some megabytes for the graphics card.
        let mut fresh = 0;
        look.scroll = 0.0;
        for (n, b) in self.blocks.iter().enumerate() {
            let (from, old, known) = (ui.cursor().min.y, self.high[n], self.known[n]);
            if top.is_none() && from + old > edge.min.y + 12.0 { (top, look.into) = (Some(n), ((edge.min.y - from) / old).clamp(0.0, 1.0)) }
            let go = look.go.filter(|g| g.0 == n);
            let shown = look.reveal && look.at.is_some_and(|a| a.0 == n);
            // What is far outside of the window only takes its room. What nobody knows yet is not laid out above the
            // window: it would push away what one reads.
            let outside = from > window.max.y || from + old < if known { window.min.y } else { edge.min.y };
            if outside && go.is_none() && !shown { ui.allocate_space(vec2(1.0, old)); continue }
            let marks = Marks { list: look.marks.get(n).and_then(Option::as_deref).unwrap_or_default(), at: look.at.filter(|a| a.0 == n).map(|a| a.1), from: 0, hand: look.hand_links };
            let high = paint(ui, n, b, &mut self.seen, zoom, &marks, &mut out, &mut fresh);
            // The paragraph at the edge is another height now: stay at the same part of it.
            if !known && top == Some(n) && from < edge.min.y { look.scroll += (high - old) * (edge.min.y - from) / old }
            (self.high[n], self.known[n]) = (high, true);
            if let Some((_, part)) = go { way = Some(from + part * high - if part > 0.0 { 0.0 } else { 6.0 } - edge.min.y) }
            else if shown && let Some(h) = out.hit.take() {
                // Some lines around what was found are seen too.
                let (above, below) = (h.min.y - 60.0 - edge.min.y, h.max.y + 60.0 - edge.max.y);
                way = Some(if above < 0.0 { above } else { below.max(0.0) });
            }
        }
        look.top = top.unwrap_or(0);
        look.clicked = out.clicked;
        if sure { if let Some(y) = way.filter(|y| *y != 0.0) { ui.scroll_with_delta(vec2(0.0, -y)) } return }
        // Not everything is known yet: be there at once, and draw it again before anybody sees the place in between.
        if let Some(y) = way { look.scroll = y; if y != 0.0 { ui.ctx().request_discard("a jump in a page") } ui.ctx().request_repaint(); return }
        let start = Instant::now();
        // First what comes next, then what is above. A picture that is still packed waits until somebody comes to it.
        for n in (look.top..self.blocks.len()).chain((0..look.top).rev()) {
            if self.known[n] || matches!(self.blocks[n], Block::Picture(..)) && !self.seen.contains_key(&n) { continue }
            if start.elapsed() > LEARN { ui.ctx().request_repaint(); break }
            let mut aside = ui.new_child(UiBuilder::new().id_salt("aside").max_rect(Rect::from_min_size(pos2(ui.min_rect().min.x, window.max.y), vec2(width, 10_000.0))).invisible());
            let high = paint(&mut aside, n, &self.blocks[n], &mut self.seen, zoom, &Marks::default(), &mut Out::default(), &mut fresh);
            if n < look.top { look.scroll += high - self.high[n] }
            (self.high[n], self.known[n]) = (high, true);
        }
    }
}

/// Draw one block and say how high it is. In an area that is not visible it only takes its room.
#[allow(clippy::too_many_arguments)]
fn paint(ui: &mut Ui, n: usize, b: &Block, seen: &mut HashMap<usize, Shown>, zoom: f32, marks: &Marks, out: &mut Out, fresh: &mut usize) -> f32 {
    let (c, z) = (colors(), sizes());
    let drawn = ui.push_id(("doc", n), |ui| ui.vertical(|ui| match b {
        Block::Head(level, s) => {
            if n > 0 { ui.add_space(if *level < 3 { 12.0 } else { 6.0 }) }
            let size = match level { 1 => z.title + 2.0, 2 => z.title, 3 => z.font + 1.0, _ => z.font };
            line(ui, s, Some(FontId::new(size * zoom, semibold())), zoom, marks, out);
        }
        Block::Text(s) => line(ui, s, None, zoom, marks, out),
        Block::Item(depth, mark, s) => {
            let left = (10.0 + 18.0 * *depth as f32) * zoom;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(left);
                let w = if mark.chars().count() > 2 { 28.0 } else { 18.0 } * zoom;
                ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::left_to_right(egui::Align::TOP), |ui| { ui.set_min_width(w); if ui.is_visible() { ui.add(Label::new(RichText::new(mark).font(larger(body(), zoom)).color(c.muted)).selectable(false)); } });
                ui.vertical(|ui| line(ui, s, None, zoom, marks, out));
            });
        }
        Block::Code(t) => { Frame::new().fill(c.input).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(5)).inner_margin(Margin::same(8)).show(ui, |ui| { ui.set_min_width(ui.available_width()); line(ui, &[Span { text: t.clone(), ..Default::default() }], Some(larger(mono(), zoom)), zoom, marks, out) }); }
        Block::Table(rows) => table(ui, rows, zoom, marks, out),
        Block::Picture(from, says) => {
            let t = seen.entry(n).or_insert_with(|| picture(from).map_or(Shown::Missing, Shown::Ready));
            if let Shown::Ready(i) = t && ui.is_visible() && (*fresh == 0 || i.pixels().len() < 40_000) {
                *fresh += 1;
                let i = std::mem::take(i);
                *t = Shown::Here(ui.ctx().load_texture(format!("doc-{n}"), i, egui::TextureOptions::LINEAR));
            }
            let room = t.room(ui.available_width(), zoom);
            match t {
                Shown::Here(t) if ui.is_visible() => { ui.add(egui::Image::new((t.id(), room)).corner_radius(CornerRadius::same(4)).alt_text(if says.is_empty() { "Picture" } else { says })).on_hover_text(if says.is_empty() { "Picture" } else { says }); }
                Shown::Here(_) | Shown::Ready(_) => { ui.allocate_space(room); if ui.is_visible() { ui.ctx().request_repaint() } }
                Shown::Missing => { let why = if from.starts_with("http") { "a picture that is not on this computer yet" } else { "a picture that is not in the driver file" }; let l = Label::new(RichText::new(if says.is_empty() { format!("({why})") } else { format!("(picture: {says})") }).font(larger(small(), zoom)).color(c.muted)); if ui.is_visible() { ui.add(l); } else { l.layout_in_ui(ui); } }
            }
        }
        Block::Rule => { ui.add(egui::Separator::default().spacing(10.0)); }
    }));
    drawn.response.rect.height().max(1.0)
}
impl Shown {
    /// The room a picture takes: its own size, never wider than the page.
    fn room(&self, width: f32, zoom: f32) -> Vec2 {
        let size = match self { Shown::Ready(i) => vec2(i.width() as f32, i.height() as f32), Shown::Here(t) => t.resolution_vec2(), Shown::Missing => return Vec2::ZERO } * zoom;
        size * (width / size.x.max(1.0)).min(1.0)
    }
}
/// About how high a block is going to be: whole points, or everything below would tremble when the real height comes.
fn guess(b: &Block, shown: Option<&Shown>, width: f32, zoom: f32) -> f32 {
    let size = sizes().font * zoom;
    let line = (size * 1.42).round();
    let rows = |s: &[Span], width: f32| (s.iter().map(|s| s.text.chars().count()).sum::<usize>() as f32 * size * 0.5 / width.max(size)).ceil().max(1.0) * line;
    let high = match b {
        Block::Head(l, s) => rows(s, width) * 1.2 + if *l < 3 { 12.0 } else { 6.0 },
        Block::Text(s) => rows(s, width),
        Block::Item(depth, _, s) => rows(s, width - (28.0 + 18.0 * *depth as f32) * zoom),
        Block::Code(t) => t.lines().count().max(1) as f32 * line + 16.0,
        Block::Table(t) => 16.0 + t.iter().map(|r| r.iter().map(|s| rows(s, width / r.len() as f32)).fold(line, f32::max) + 6.0).sum::<f32>(),
        Block::Picture(..) => shown.map_or(0.0, |s| s.room(width, zoom).y).max(line),
        Block::Rule => 10.0,
    };
    high.round()
}
fn larger(f: FontId, zoom: f32) -> FontId { FontId::new(f.size * zoom, f.family) }

/// What was found in one block.
#[derive(Default)]
struct Marks<'a> { list: &'a [Range<usize>], at: Option<usize>, /// Where these words start in the words of the block.
    from: usize, hand: bool }
/// What comes back from drawing: a link that was clicked, and where the words are that are looked at.
#[derive(Default)]
struct Out { clicked: Option<String>, hit: Option<Rect> }

/// One text that wraps, with its bold words, its links and what was found in it. It can be marked and copied.
fn line(ui: &mut Ui, spans: &[Span], font: Option<FontId>, zoom: f32, marks: &Marks, out: &mut Out) {
    let c = colors();
    let head = font.is_some();
    let mut job = LayoutJob::default();
    // Links and marks, as places in the letters of the whole text.
    let (mut links, mut found): (Vec<(Range<usize>, &str)>, Vec<Range<usize>>) = (vec![], vec![]);
    let (mut bytes, mut letters) = (marks.from, 0);
    for s in spans {
        let goes = ["http://", "https://", "mailto:"].iter().any(|p| s.link.starts_with(p));
        let mut f = TextFormat::simple(match (&font, s.code, s.bold) { (Some(f), ..) => f.clone(), (None, true, _) => larger(mono(), zoom), (None, false, true) => FontId::new(sizes().font * zoom, semibold()), _ => larger(body(), zoom) }, if goes { c.accent_hover } else if head || s.bold { c.strong } else { c.text });
        f.italics = s.italic;
        f.line_height = Some((f.font_id.size * 1.42).round());
        if s.code && !head { f.background = c.input }
        if goes { f.underline = Stroke::new(1.0, c.accent_hover.gamma_multiply(0.6)); links.push((letters..letters + s.text.chars().count(), &s.link)) }
        // Cut where something found begins or ends.
        let mut cuts = vec![0, s.text.len()];
        for m in marks.list.iter().filter(|m| m.start < bytes + s.text.len() && m.end > bytes) { cuts.extend([m.start.saturating_sub(bytes), (m.end - bytes).min(s.text.len())]) }
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let Some(t) = s.text.get(w[0]..w[1]) else { continue };
            let hit = marks.list.iter().position(|m| m.start <= bytes + w[0] && m.end >= bytes + w[1] && w[0] < w[1]);
            let mut f = f.clone();
            if let Some(h) = hit { f.background = if marks.at == Some(h) { c.orange.gamma_multiply(0.55) } else { c.mark } }
            let n = t.chars().count();
            if hit.is_some() && hit == marks.at { found.push(letters..letters + n) }
            job.append(t, 0.0, f);
            letters += n;
        }
        bytes += s.text.len();
    }
    let (at, galley, r) = Label::new(job).wrap().selectable(true).layout_in_ui(ui);
    if !ui.is_visible() { return }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, galley.text()));
    if ui.is_rect_visible(r.rect) { LabelSelectionState::label_text_selection(ui, &r, at, galley.clone(), c.text, Stroke::NONE) }
    if let Some(b) = found.first().and_then(|f| boxes(&galley, f).first().copied()) { out.hit = Some(b.translate(at.to_vec2())) }
    for (n, (part, to)) in links.iter().enumerate() {
        let mut r: Option<egui::Response> = None;
        for (k, b) in boxes(&galley, part).into_iter().enumerate() {
            let one = ui.interact(b.translate(at.to_vec2()), ui.scope_id().with(("link", marks.from, n, k)), Sense::click());
            r = Some(match r { Some(r) => r.union(one), None => one });
        }
        let Some(r) = r else { continue };
        let name: String = galley.text().chars().skip(part.start).take(part.len()).collect();
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &name));
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(*to);
        if r.clicked() { if marks.hand { out.clicked = Some(to.to_string()) } else { ui.ctx().open_url(OpenUrl::new_tab(*to)) } }
        r.context_menu(|ui| if crate::menu::item(ui, crate::Icon::Copy, "Copy the address", "").clicked() { ui.ctx().copy_text(to.to_string()) });
    }
}
/// The places of some letters of a text, one for each row they run over.
fn boxes(g: &Galley, part: &Range<usize>) -> Vec<Rect> {
    let (mut out, mut n) = (vec![], 0);
    for row in &g.rows {
        let len = row.char_count_excluding_newline().0;
        let (a, b) = (part.start.max(n), part.end.min(n + len));
        if a < b { let r = row.rect(); out.push(Rect::from_min_max(pos2(r.min.x + row.x_offset((a - n).into()), r.min.y), pos2(r.min.x + row.x_offset((b - n).into()), r.max.y))) }
        n += row.char_count_including_newline().0;
    }
    out
}

fn table(ui: &mut Ui, rows: &[Vec<Vec<Span>>], zoom: f32, marks: &Marks, out: &mut Out) {
    let (c, cols) = (colors(), rows.iter().map(Vec::len).max().unwrap_or(0));
    if cols == 0 { return }
    // Columns get room by the length of what is in them, none less than a tenth.
    let weight: Vec<f32> = (0..cols).map(|k| rows.iter().filter_map(|r| r.get(k)).map(|s| s.iter().map(|s| s.text.chars().count()).sum::<usize>()).max().unwrap_or(0).clamp(6, 60) as f32).collect();
    let all = ui.available_width() - 16.0 - 12.0 * (cols as f32 - 1.0);
    let sum: f32 = weight.iter().sum();
    // Short tables stay narrow.
    let k = (all / sum).min(8.5 * zoom);
    let mut from = 0;
    Frame::new().stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(5)).inner_margin(Margin::same(8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
        for (y, r) in rows.iter().enumerate() {
            ui.horizontal_top(|ui| {
                for (x, w) in weight.iter().enumerate() {
                    ui.allocate_ui_with_layout(vec2(w * k, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(w * k);
                        let Some(s) = r.get(x) else { return };
                        let m = Marks { from, ..*marks };
                        if y == 0 { line(ui, &s.iter().cloned().map(|s| Span { bold: true, ..s }).collect::<Vec<_>>(), None, zoom, &m, out) } else { line(ui, s, None, zoom, &m, out) }
                        from += s.iter().map(|s| s.text.len()).sum::<usize>() + 1;
                    });
                }
            });
        }
    });
}

/// A picture that is inside the page: `data:image/png;base64,...`.
pub fn picture(from: &str) -> Option<ColorImage> {
    let (_, b) = from.strip_prefix("data:")?.split_once(";base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b.trim()).ok()?;
    let i = image::load_from_memory(&bytes).ok()?;
    let i = if i.width().max(i.height()) > 1600 { i.thumbnail(1600, 1600) } else { i }.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i))
}

// ---------------------------------------------------------------- Markdown

fn markdown(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut para = String::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    let end = |para: &mut String, out: &mut Vec<Block>| if !para.trim().is_empty() { flow(std::mem::take(para).trim(), out, Block::Text) } else { para.clear() };
    while i < lines.len() {
        let (raw, l) = (lines[i], lines[i].trim());
        i += 1;
        if let Some(fence) = ["```", "~~~"].iter().find(|f| l.starts_with(**f)) {
            end(&mut para, &mut out);
            let mut code = vec![];
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) { code.push(lines[i]); i += 1 }
            i += 1;
            out.push(Block::Code(code.join("\n")));
            continue;
        }
        if l.is_empty() { end(&mut para, &mut out); continue }
        // Pages mix HTML in: a comment is nothing, a tag that only lays out is nothing.
        if l.starts_with("<!--") { while !lines[i - 1].contains("-->") && i < lines.len() { i += 1 } continue }
        let marks = l.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&marks) && l[marks..].starts_with([' ', '\t']) || (1..=6).contains(&marks) && l.len() > marks && !l[marks..].starts_with('#') && l.as_bytes()[marks].is_ascii_alphabetic() {
            end(&mut para, &mut out);
            out.push(Block::Head(marks as u8, spans(l[marks..].trim().trim_end_matches('#').trim())));
            continue;
        }
        // A line of - or = under a line of text makes that line a heading.
        if !para.is_empty() && !para.contains('\n') && l.len() > 2 && (l.chars().all(|c| c == '=') || l.chars().all(|c| c == '-')) {
            let level = if l.starts_with('=') { 1 } else { 2 };
            out.push(Block::Head(level, spans(std::mem::take(&mut para).trim())));
            continue;
        }
        if l.len() > 2 && ['-', '*', '_'].iter().any(|m| l.chars().all(|c| c == *m || c == ' ') && l.matches(*m).count() > 2) { end(&mut para, &mut out); out.push(Block::Rule); continue }
        if l.starts_with('|') || (l.contains('|') && i < lines.len() && divider(lines[i])) {
            end(&mut para, &mut out);
            let mut rows = vec![];
            let mut at = i - 1;
            while at < lines.len() && lines[at].contains('|') { if !divider(lines[at]) { rows.push(cells(lines[at])) } at += 1 }
            i = at;
            // A picture in a one-cell table is a picture.
            if rows.iter().all(|r| r.len() == 1) { for r in rows { flow(&r[0], &mut out, Block::Text) } } else { out.push(Block::Table(rows.into_iter().map(|r| r.iter().map(|c| spans(c)).collect()).collect())) }
            continue;
        }
        if let Some((mark, rest)) = bullet(l) {
            end(&mut para, &mut out);
            let depth = (raw.len() - raw.trim_start().len()) / 2;
            let depth = match out.last() { Some(Block::Item(d, ..)) => depth.min(d + 1), _ => 0 };
            let mut text = rest.to_string();
            // Lines that go on under the bullet belong to it.
            while i < lines.len() && !lines[i].trim().is_empty() && bullet(lines[i].trim()).is_none() && !lines[i].trim_start().starts_with(['#', '|']) && !lines[i].trim_start().starts_with("```") { join(&mut text, lines[i]); i += 1 }
            flow(&text, &mut out, |s| Block::Item(depth.min(5), mark.clone(), s));
            continue;
        }
        if let Some(q) = l.strip_prefix('>') { join(&mut para, q.trim_start()) } else { join(&mut para, raw) }
    }
    end(&mut para, &mut out);
    out
}
/// Lines of one paragraph run on; two spaces or a backslash at the end break the line.
fn join(to: &mut String, l: &str) {
    let hard = to.ends_with("  ") || to.ends_with('\\');
    let kept = to.trim_end().trim_end_matches('\\').len();
    if !to.is_empty() { to.truncate(kept); to.push(if hard { '\n' } else { ' ' }) }
    to.push_str(l.trim_start());
}
fn divider(l: &str) -> bool { let l = l.trim(); l.contains('-') && l.contains('|') && l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t')) }
fn cells(l: &str) -> Vec<String> { l.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(|c| c.trim().to_string()).collect() }
fn bullet(l: &str) -> Option<(String, &str)> {
    if let Some(r) = ["- ", "* ", "+ ", "• "].iter().find_map(|m| l.strip_prefix(m)) { return Some(("•".into(), r.trim_start())) }
    let digits = l.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) && let Some(r) = l[digits..].strip_prefix(". ").or_else(|| l[digits..].strip_prefix(") ")) { return Some((format!("{}.", &l[..digits]), r.trim_start())) }
    None
}
/// Text with pictures in it: the pictures become blocks of their own, the text around them stays in order.
fn flow(text: &str, out: &mut Vec<Block>, make: impl Fn(Vec<Span>) -> Block) {
    let mut rest = text;
    let put = |t: &str, out: &mut Vec<Block>| if !t.trim().is_empty() { let s = spans(t.trim()); if !s.is_empty() { out.push(make(s)) } };
    while let Some(at) = rest.find("![") {
        let Some((says, more)) = rest[at + 2..].split_once("](") else { break };
        let Some((from, more)) = more.split_once(')') else { break };
        put(&rest[..at], out);
        out.push(Block::Picture(from.split_whitespace().next().unwrap_or("").to_string(), says.to_string()));
        rest = more;
    }
    put(rest, out);
}

/// `**bold**`, `*italic*`, `` `code` ``, `[text](address)`, `<br>` and `&amp;`.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out: Vec<Span> = vec![];
    let mut now = Span::default();
    let c: Vec<char> = text.chars().collect();
    let mut i = 0;
    let push = |now: &mut Span, out: &mut Vec<Span>| if !now.text.is_empty() { let s = Span { text: entities(&std::mem::take(&mut now.text)), ..now.clone() }; match out.last_mut() { Some(l) if (l.bold, l.italic, l.code, &l.link) == (s.bold, s.italic, s.code, &s.link) => l.text.push_str(&s.text), _ => out.push(s) } };
    let find = |from: usize, what: &str| { let w: Vec<char> = what.chars().collect(); (from..c.len().saturating_sub(w.len() - 1)).find(|n| c[*n..*n + w.len()] == w[..]) };
    while i < c.len() {
        let two: String = c[i..(i + 2).min(c.len())].iter().collect();
        match c[i] {
            '\\' if i + 1 < c.len() && c[i + 1].is_ascii_punctuation() => { now.text.push(c[i + 1]); i += 2 }
            '`' => { if let Some(e) = find(i + 1, "`") { push(&mut now, &mut out); let t: String = c[i + 1..e].iter().collect(); if !t.is_empty() { out.push(Span { text: t, code: true, bold: now.bold, italic: now.italic, link: now.link.clone() }) } i = e + 1 } else { now.text.push('`'); i += 1 } }
            '*' | '_' if two == "**" || two == "__" => { if now.bold || find(i + 2, &two).is_some() { push(&mut now, &mut out); now.bold = !now.bold } else { now.text.push_str(&two) } i += 2 }
            m @ ('*' | '_') => {
                // Only around words: 2 * 3 and a_name_like_this stay as they are.
                let (before, after) = (i.checked_sub(1).map(|n| c[n]), c.get(i + 1).copied());
                let opens = !now.italic && after.is_some_and(|a| !a.is_whitespace()) && (m == '*' || before.is_none_or(|b| !b.is_alphanumeric())) && find(i + 1, &m.to_string()).is_some();
                let closes = now.italic && before.is_some_and(|b| !b.is_whitespace()) && (m == '*' || after.is_none_or(|a| !a.is_alphanumeric()));
                if opens || closes { push(&mut now, &mut out); now.italic = !now.italic } else { now.text.push(m) }
                i += 1
            }
            '[' if now.link.is_empty() => {
                let mid = find(i, "](");
                let e = mid.and_then(|m| find(m + 2, ")"));
                match (mid, e) {
                    (Some(m), Some(e)) if !c[i + 1..m].contains(&'[') => {
                        push(&mut now, &mut out);
                        let to: String = c[m + 2..e].iter().collect();
                        let inner: String = c[i + 1..m].iter().collect();
                        for s in spans(&inner) { out.push(Span { link: to.split_whitespace().next().unwrap_or("").to_string(), bold: s.bold || now.bold, italic: s.italic || now.italic, ..s }) }
                        i = e + 1
                    }
                    _ => { now.text.push('['); i += 1 }
                }
            }
            '<' => {
                let e = find(i, ">");
                let tag: String = e.map(|e| c[i + 1..e].iter().collect()).unwrap_or_default();
                let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("").to_lowercase();
                if tag.starts_with("http") { push(&mut now, &mut out); out.push(Span { text: tag.clone(), link: tag, ..Default::default() }); i = e.unwrap_or(i) + 1 }
                else if matches!(name.as_str(), "br") { now.text.push('\n'); i = e.unwrap_or(i) + 1 }
                else if matches!(name.as_str(), "b" | "strong") { push(&mut now, &mut out); now.bold = !tag.starts_with('/'); i = e.unwrap_or(i) + 1 }
                else if matches!(name.as_str(), "i" | "em") { push(&mut now, &mut out); now.italic = !tag.starts_with('/'); i = e.unwrap_or(i) + 1 }
                else if matches!(name.as_str(), "a" | "p" | "div" | "span" | "u" | "font" | "center" | "sup" | "sub" | "small" | "img" | "table" | "tr" | "td" | "th" | "tbody" | "thead" | "ul" | "ol" | "li" | "style") { i = e.unwrap_or(i) + 1 }
                else { now.text.push('<'); i += 1 }
            }
            'h' if now.link.is_empty() && (c[i..].starts_with(&['h', 't', 't', 'p', ':', '/', '/']) || c[i..].starts_with(&['h', 't', 't', 'p', 's', ':', '/', '/'])) => {
                let e = (i..c.len()).find(|n| c[*n].is_whitespace() || matches!(c[*n], '<' | '>' | '"' | ')' | ']' | '*')).unwrap_or(c.len());
                let mut t: String = c[i..e].iter().collect();
                while t.ends_with(['.', ',', ';', ':']) { t.pop(); }
                push(&mut now, &mut out);
                i += t.chars().count();
                out.push(Span { text: t.clone(), link: t, bold: now.bold, italic: now.italic, code: false });
            }
            ch => { now.text.push(ch); i += 1 }
        }
    }
    push(&mut now, &mut out);
    out
}
fn entities(s: &str) -> String {
    if !s.contains('&') { return s.to_string() }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest[1..].split_once(';').map(|x| x.0).filter(|n| !n.is_empty() && n.len() < 9 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '#'));
        let is = name.and_then(|n| match n {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''), "nbsp" => Some(' '), "copy" => Some('©'), "reg" => Some('®'), "trade" => Some('™'), "deg" => Some('°'),
            "ndash" => Some('–'), "mdash" => Some('—'), "lsquo" => Some('‘'), "rsquo" => Some('’'), "ldquo" => Some('“'), "rdquo" => Some('”'), "hellip" => Some('…'), "bull" => Some('•'), "rarr" => Some('→'), "larr" => Some('←'), "times" => Some('×'),
            n => n.strip_prefix("#x").or_else(|| n.strip_prefix("#X")).and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok())).and_then(char::from_u32).map(|c| if c == '\u{a0}' { ' ' } else { c }),
        });
        match (is, name) { (Some(ch), Some(n)) => { out.push(ch); rest = &rest[n.len() + 2..] } _ => { out.push('&'); rest = &rest[1..] } }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------- HTML

/// What a page of HTML says: headings, paragraphs, lists, tables, pictures and links. Its own colors and fonts are left out.
fn html(text: &str) -> Vec<Block> {
    #[derive(Default)]
    struct Page { out: Vec<Block>, now: Vec<Span>, style: Span, lists: Vec<Option<usize>>, item: Option<(usize, String)>, head: u8, pre: bool, rows: Option<Vec<Vec<Vec<Span>>>>, cell: bool }
    impl Page {
        fn say(&mut self, t: &str) {
            let t = if self.pre { entities(t) } else {
                let mut s = String::new();
                for ch in t.chars() { if ch.is_whitespace() { if !s.ends_with(' ') { s.push(' ') } } else { s.push(ch) } }
                entities(&s)
            };
            let fresh = self.now.last().is_none_or(|l| l.text.ends_with([' ', '\n']));
            let t = if fresh && !self.pre { t.trim_start() } else { &t };
            if t.is_empty() { return }
            match self.now.last_mut() { Some(l) if (l.bold, l.italic, l.code, &l.link) == (self.style.bold, self.style.italic, self.style.code, &self.style.link) => l.text.push_str(t), _ => self.now.push(Span { text: t.into(), ..self.style.clone() }) }
        }
        fn end(&mut self) {
            // Paragraphs in a cell of a table stand below each other.
            if self.cell { if let Some(l) = self.now.last_mut() && !l.text.ends_with('\n') { l.text.truncate(l.text.trim_end().len()); l.text.push('\n') } return }
            let mut s = std::mem::take(&mut self.now);
            if let Some(l) = s.last_mut() { l.text.truncate(l.text.trim_end().len()) }
            s.retain(|s| !s.text.is_empty());
            if s.is_empty() { return }
            if self.pre { self.out.push(Block::Code(s.into_iter().map(|s| s.text).collect())); return }
            self.out.push(match (self.head, self.item.take()) { (0, Some((d, m))) => Block::Item(d, m, s), (0, None) => match self.lists.len() { 0 => Block::Text(s), d => Block::Item(d - 1, String::new(), s) }, (h, _) => Block::Head(h, s) });
        }
    }
    let mut p = Page::default();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        p.say(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("<!--") { rest = rest.find("-->").map_or("", |e| &rest[e + 3..]); continue }
        let Some(e) = tag_end(rest) else { p.say("<"); rest = &rest[1..]; continue };
        let tag = &rest[1..e];
        rest = &rest[e + 1..];
        let closing = tag.starts_with('/');
        let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
        match name.as_str() {
            "style" | "script" | "head" | "title" | "noscript" | "svg" if !closing => { let stop = format!("</{name}"); let low = rest.to_ascii_lowercase(); rest = low.find(&stop).and_then(|n| rest[n..].find('>').map(|m| &rest[n + m + 1..])).unwrap_or("") }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => { p.end(); p.head = if closing { 0 } else { name.as_bytes()[1] - b'0' } }
            "p" | "div" | "section" | "article" | "body" | "blockquote" | "dt" | "dd" | "dl" | "header" | "footer" | "center" => p.end(),
            "br" => match p.now.last_mut() { Some(l) => l.text.push('\n'), None => {} },
            "hr" => { p.end(); p.out.push(Block::Rule) }
            "ul" | "ol" => { p.end(); if closing { p.lists.pop(); } else { p.lists.push((name == "ol").then(|| attribute(tag, "start").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1).saturating_sub(1))) } }
            "li" => { p.end(); p.item = None; if !closing { let d = p.lists.len().saturating_sub(1); let mark = match p.lists.last_mut() { Some(Some(n)) => { *n += 1; format!("{n}.") } _ => "•".into() }; if p.cell { let s = format!("{mark} "); let style = p.style.clone(); p.now.push(Span { text: s, ..style }) } else { p.item = Some((d.min(5), mark)) } } }
            "b" | "strong" => p.style.bold = !closing,
            "i" | "em" => p.style.italic = !closing,
            "code" | "tt" | "kbd" => p.style.code = !closing && !p.pre,
            "pre" => { if closing { p.end(); p.pre = false } else { p.end(); p.pre = true } }
            "a" => p.style.link = if closing { String::new() } else { attribute(tag, "href").unwrap_or_default() },
            "img" => { let was = p.cell; p.cell = false; if !was { p.end() } if let Some(from) = attribute(tag, "src") { p.out.push(Block::Picture(from, attribute(tag, "alt").unwrap_or_default())) } p.cell = was }
            "table" => { if closing { if let Some(r) = p.rows.take() { let r: Vec<_> = r.into_iter().filter(|r| r.iter().any(|c| !c.is_empty())).collect(); if r.iter().all(|r| r.len() < 2) { for c in r.into_iter().flatten() { p.out.push(Block::Text(c)) } } else { p.out.push(Block::Table(r)) } } } else { p.end(); p.rows = Some(vec![]) } }
            "tr" if !closing => if let Some(r) = &mut p.rows { r.push(vec![]) },
            "td" | "th" => if p.rows.is_some() {
                if closing { let mut s = std::mem::take(&mut p.now); if let Some(l) = s.last_mut() { l.text.truncate(l.text.trim_end().len()) } if let Some(r) = p.rows.as_mut().and_then(|r| r.last_mut()) { r.push(s) } p.cell = false } else { p.now.clear(); p.cell = true }
            },
            _ => {}
        }
    }
    p.say(rest);
    p.end();
    p.out
}
/// Where a tag ends: a `>` inside quotes does not end it.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, ch) in s.char_indices() { match (quote, ch) { (None, '>') => return Some(i), (None, '"' | '\'') => quote = Some(ch), (Some(q), c) if c == q => quote = None, _ => {} } }
    None
}
fn attribute(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = low[from..].find(name).map(|n| n + from) {
        from = at + name.len();
        if !low[..at].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'') { continue }
        let Some(v) = tag[from..].trim_start().strip_prefix('=') else { continue };
        let v = v.trim_start();
        return Some(entities(match v.chars().next() { Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""), _ => v.split(|c: char| c.is_whitespace()).next().unwrap_or("").trim_end_matches('/') }));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Span { Span { text: s.into(), ..Default::default() } }

    #[test]
    fn markdown_as_drivers_write_it() {
        let d = markdown("# Keypad Driver\nThe driver contains firmware version **5.30.25**.\n\nSee [Installation Guide](https://example.com/a) for\nmore.\n\n- Click *Add Device* button\n  and go on\n- Two\n  1. Inner\n\n![BEG](./img/a.png)\n\n| Name | What |\n|---|:-:|\n| A_b_c | 2 * 3 |\n\n```\nx < 1\n```\n---\n");
        assert_eq!(d[0], Block::Head(1, vec![t("Keypad Driver")]));
        assert_eq!(d[1], Block::Text(vec![t("The driver contains firmware version "), Span { text: "5.30.25".into(), bold: true, ..Default::default() }, t(".")]));
        assert_eq!(d[2], Block::Text(vec![t("See "), Span { text: "Installation Guide".into(), link: "https://example.com/a".into(), ..Default::default() }, t(" for more.")]));
        assert_eq!(d[3], Block::Item(0, "•".into(), vec![t("Click "), Span { text: "Add Device".into(), italic: true, ..Default::default() }, t(" button and go on")]));
        assert_eq!((&d[4], &d[5]), (&Block::Item(0, "•".into(), vec![t("Two")]), &Block::Item(1, "1.".into(), vec![t("Inner")])));
        assert_eq!(d[6], Block::Picture("./img/a.png".into(), "BEG".into()));
        assert_eq!(d[7], Block::Table(vec![vec![vec![t("Name")], vec![t("What")]], vec![vec![t("A_b_c")], vec![t("2 * 3")]]]));
        assert_eq!((&d[8], &d[9], d.len()), (&Block::Code("x < 1".into()), &Block::Rule, 10));
    }

    #[test]
    fn html_as_drivers_write_it() {
        let d = html("<html><head><title>No</title><style>p{}</style></head><body><h2>Set&nbsp;up</h2><p>Press <b>ID</b> four\n times.<br/>Then wait &#8211; done.</p><ol><li>One</li><li>Two <a href=\"https://example.com/x?a=1&amp;b=2\">here</a></li></ol><img alt='A picture' src=\"data:image/png;base64,AA==\"><table><tr><th>Key</th><th>What</th></tr><tr><td>1</td><td>On &gt; off</td></tr></table></body></html>");
        assert_eq!(d[0], Block::Head(2, vec![t("Set up")]));
        assert_eq!(d[1], Block::Text(vec![t("Press "), Span { text: "ID".into(), bold: true, ..Default::default() }, t(" four times.\nThen wait – done.")]));
        assert_eq!(d[2], Block::Item(0, "1.".into(), vec![t("One")]));
        assert_eq!(d[3], Block::Item(0, "2.".into(), vec![t("Two "), Span { text: "here".into(), link: "https://example.com/x?a=1&b=2".into(), ..Default::default() }]));
        assert_eq!(d[4], Block::Picture("data:image/png;base64,AA==".into(), "A picture".into()));
        assert_eq!(d[5], Block::Table(vec![vec![vec![t("Key")], vec![t("What")]], vec![vec![t("1")], vec![t("On > off")]]]));
        assert_eq!(d.len(), 6);
    }

    #[test]
    fn odd_text_never_breaks_it() {
        for s in ["", "**", "*", "[", "[a](", "![x](y", "<", "<b", "&", "&;", "&#;", "`", "a ** b", "|", "| |", "---", "###", "#", "- ", "1. ", "\\", "<table><td>x", "</ul></li>", "é ß 中 **ü**", "<a href=>x</a>", "<!--", "<!-- x"] { markdown(s); html(s); spans(s); }
    }
}
