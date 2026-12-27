//! What a PDF says: the words of every page with the place of each letter, its links and its
//! contents list. The search, an AI and the reader on the screen all use this one, so what is
//! found is the same everywhere.

pub use hayro_interpret::hayro_syntax::Pdf;

use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::object::{Array, Dict, Name, Object, ObjectIdentifier, Rect as Box4, String as Text};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::kurbo::{Affine, BezPath, Point, Rect, Shape};
use hayro_interpret::util::TransformExt;
use hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, RenderContent, SoftMask};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Left, top, right, bottom in points, from the top left corner of the page.
pub type Area = [f32; 4];

/// Where one letter (or a joined pair like "fi") stands on the page and in the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Letter {
    pub area: Area,
    pub from: u32,
    pub to: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Goal {
    Url(String),
    /// A page of this document, from 0.
    Page(usize),
    /// A part of a page: left, top, right, bottom in points. Without a size it is the page from there down.
    Part(usize, Area),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub area: Area,
    pub to: Goal,
}

/// One page as words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PageText {
    pub size: (f32, f32),
    pub text: String,
    /// In the order of the text.
    pub letters: Vec<Letter>,
    pub links: Vec<Link>,
    /// Where photos and other pictures stand, as far as they can be seen.
    pub pictures: Vec<Area>,
}

/// One line of the contents list a PDF carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub depth: usize,
    pub title: String,
    pub page: usize,
}

/// Open a document. The error is a sentence for a person.
pub fn load(bytes: Vec<u8>) -> Result<Pdf, String> {
    quiet(|| Pdf::new(bytes).map_err(|e| if format!("{e}").contains("decrypt") { "This document is locked with a password.".to_string() } else { "This file is damaged or is not a PDF.".to_string() }))
        .unwrap_or_else(|| Err("This file is damaged or is not a PDF.".into()))
        .and_then(|p| if p.pages().is_empty() { Err("This document has no pages.".into()) } else { Ok(p) })
}

/// Run something that reads a foreign file. A file so broken that the reader gives up is an answer, not a crash.
pub fn quiet<T>(work: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
}

/// Reads one page after the other without looking the fonts of the document up again.
pub struct Eyes<'a> {
    pdf: &'a Pdf,
    cache: InterpreterCache<'a>,
    pages: Places,
}
impl<'a> Eyes<'a> {
    pub fn new(pdf: &'a Pdf) -> Self {
        Eyes { pdf, cache: InterpreterCache::new(), pages: quiet(|| places(pdf)).unwrap_or_default() }
    }
    /// The words of a page and their places, without links.
    pub fn words(&self, number: usize) -> PageText {
        self.pdf.pages().get(number).and_then(|p| quiet(|| letters(p, &self.cache))).unwrap_or_default()
    }
    /// Everything about a page.
    pub fn page(&self, number: usize) -> PageText {
        let mut out = self.words(number);
        out.links = self.pdf.pages().get(number).and_then(|p| quiet(|| links(self.pdf, p, &self.pages))).unwrap_or_default();
        written(&mut out);
        out
    }
}

/// The words of every page, in order.
pub fn words(pdf: &Pdf) -> Vec<String> {
    let eyes = Eyes::new(pdf);
    (0..pdf.pages().len()).map(|n| eyes.words(n).text).collect()
}

/// Everything about one page.
pub fn page(pdf: &Pdf, number: usize) -> PageText {
    Eyes::new(pdf).page(number)
}

/// The title the document gives itself, when it is a real one.
pub fn title(pdf: &Pdf) -> Option<String> {
    let t = decode(pdf.metadata().title.as_deref()?);
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = t.to_lowercase();
    let file = [".indd", ".doc", ".docx", ".pdf", ".ai", ".qxd", ".pub"].iter().any(|e| low.ends_with(e));
    (t.chars().filter(|c| c.is_alphabetic()).count() > 3 && !file && !low.contains("untitled") && !low.starts_with("microsoft word")).then_some(t)
}

// ---------------------------------------------------------------- letters

struct Pen {
    size: (f32, f32),
    cap: f32,
    out: Vec<Drawn>,
    seen: HashSet<(String, i32, i32)>,
    pictures: Vec<Area>,
    /// What can be seen inside the frames around this place.
    clips: Vec<Area>,
}
/// The part two areas share.
fn shared(a: Area, b: Area) -> Area {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}
fn around(r: Rect) -> Area {
    [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]
}
/// A letter as it is drawn: where it starts and ends on its line, which way the line runs, how high it is.
struct Drawn {
    text: String,
    start: Point,
    end: Point,
    way: (f64, f64),
    high: f64,
    area: Area,
}

impl<'a> Device<'a> for Pen {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, c: &ClipPath) {
        self.push_clip_rect(&c.path.bounding_box());
    }
    fn push_clip_rect(&mut self, r: &Rect) {
        let all = self.clips.last().copied().unwrap_or([0.0, 0.0, self.size.0, self.size.1]);
        self.clips.push(shared(all, around(*r)));
    }
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, i: Image<'a, '_>, props: ImageDrawProps<'a>) {
        // A stencil is ink: a scanned line, a logo in one color.
        if matches!(i, Image::Stencil(_)) || self.pictures.len() > 4000 {
            return;
        }
        let r = props.transform.transform_rect_bbox(Rect::new(0.0, 0.0, i.width() as f64, i.height() as f64));
        let a = shared(around(r), self.clips.last().copied().unwrap_or([0.0, 0.0, self.size.0, self.size.1]));
        if a[2] - a[0] > 4.0 && a[3] - a[1] > 4.0 {
            self.pictures.push(a);
        }
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn pop_transparency_group(&mut self) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for g in run.glyphs() {
            if self.out.len() as f32 > self.cap {
                return;
            }
            let text = match g.as_unicode() {
                Some(BfString::Char(c)) => plain(c),
                Some(BfString::String(s)) => s.chars().map(plain).collect(),
                None => continue,
            };
            if text.is_empty() {
                continue;
            }
            let t: Affine = props.transform * g.transform();
            let wide = match &**g {
                Glyph::Outline(o) => o.advance_width(),
                Glyph::Type3(o) => o.advance_width(),
            };
            let wide = wide.filter(|w| *w > 0.0).unwrap_or(500.0) as f64;
            let (start, end, up) = (t * Point::new(0.0, 0.0), t * Point::new(wide, 0.0), t * Point::new(0.0, 1000.0));
            let run = end - start;
            let long = run.hypot();
            let high = (up - start).hypot();
            if !(long.is_finite() && high.is_finite()) || high < 0.5 {
                continue;
            }
            let way = if long > 1e-6 { (run.x / long, run.y / long) } else { (1.0, 0.0) };
            let corners = [t * Point::new(0.0, -220.0), t * Point::new(wide, -220.0), t * Point::new(0.0, 780.0), t * Point::new(wide, 780.0)];
            let (mut a, mut b) = (corners[0], corners[0]);
            for c in corners {
                a = Point::new(a.x.min(c.x), a.y.min(c.y));
                b = Point::new(b.x.max(c.x), b.y.max(c.y));
            }
            // What stands beside the paper is not on the page.
            if b.x < 0.0 || b.y < 0.0 || a.x > self.size.0 as f64 || a.y > self.size.1 as f64 {
                continue;
            }
            // Bold is often made by drawing the same word twice, a hair apart.
            let spot = (start.x * 2.0 / high.max(1.0) * 6.0, start.y * 2.0 / high.max(1.0) * 6.0);
            let cell = (spot.0.round() as i32, spot.1.round() as i32);
            if !text.trim().is_empty() {
                let again = (-1..=1).any(|x| (-1..=1).any(|y| self.seen.contains(&(text.clone(), cell.0 + x, cell.1 + y))));
                if again {
                    continue;
                }
                self.seen.insert((text.clone(), cell.0, cell.1));
            }
            self.out.push(Drawn { text, start, end, way, high, area: [a.x as f32, a.y as f32, b.x as f32, b.y as f32] });
        }
    }
}

/// Joined letters become the letters they are; marks nobody can type are dropped.
fn plain(c: char) -> String {
    match c {
        '\u{fb00}' => "ff".into(),
        '\u{fb01}' => "fi".into(),
        '\u{fb02}' => "fl".into(),
        '\u{fb03}' => "ffi".into(),
        '\u{fb04}' => "ffl".into(),
        '\u{fb05}' | '\u{fb06}' => "st".into(),
        '\u{a0}' | '\t' | '\r' | '\n' => " ".into(),
        c if c.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&c) || matches!(c, '\u{feff}' | '\u{200b}' | '\u{ad}' | '\u{fffd}') => String::new(),
        c => c.to_string(),
    }
}

fn letters<'a>(page: &'a Page<'a>, cache: &InterpreterCache<'a>) -> PageText {
    let size = page.render_dimensions();
    let mut pen = Pen { size, cap: 200_000.0, out: Vec::new(), seen: HashSet::new(), pictures: Vec::new(), clips: Vec::new() };
    let settings = InterpreterSettings { render_content: RenderContent::PAGE, ..Default::default() };
    let mut context = Context::new(page.initial_transform(true).to_kurbo(), Rect::new(0.0, 0.0, size.0 as f64, size.1 as f64), cache, page.xref(), settings);
    interpret_page(page, &mut context, &mut pen);
    let mut out = PageText { size, pictures: std::mem::take(&mut pen.pictures), ..Default::default() };
    // A space counts only between two words of one line; the places decide that.
    pen.out.retain(|d| !d.text.trim().is_empty());
    let mut last: Option<&Drawn> = None;
    for d in in_order(&pen.out).into_iter().flat_map(|r| &pen.out[r]) {
        if let Some(l) = last {
            let high = l.high.max(d.high);
            let (same, gap, off) = follows(l, d);
            if !same {
                // A wide step down is a new paragraph.
                out.text.push_str(if off > 1.9 * high && off < 40.0 * high { "\n\n" } else { "\n" });
            } else if gap > 1.6 * high {
                out.text.push('\t');
            } else if gap > 0.14 * high {
                out.text.push(' ');
            }
        }
        let from = out.text.len() as u32;
        out.text.push_str(&d.text);
        out.letters.push(Letter { area: d.area, from, to: out.text.len() as u32 });
        last = Some(d);
    }
    out
}

/// Does this letter stand on the same line as the one before it? And how far to the right, and how far off the line.
fn follows(l: &Drawn, d: &Drawn) -> (bool, f64, f64) {
    let high = l.high.max(d.high);
    let v = d.start - l.end;
    let gap = v.x * l.way.0 + v.y * l.way.1;
    let off = (d.start - l.start).cross(hayro_interpret::kurbo::Vec2::new(l.way.0, l.way.1)).abs();
    (l.way.0 * d.way.0 + l.way.1 * d.way.1 > 0.95 && off < 0.5 * high && gap > -0.7 * high, gap, off)
}

/// Text that was drawn from top to bottom in one go: a column, or a label in a drawing.
struct Block {
    letters: Range<usize>,
    area: Area,
    lines: usize,
}

/// The parts of a page in the order one reads them. Within a column a file has its lines in the right order, but it may
/// draw the columns in any order. Only columns change places: what is small stays behind the column it was drawn after.
fn in_order(all: &[Drawn]) -> Vec<Range<usize>> { headings_first(all, columns(all)) }

/// Some programs draw what stands out last: every heading of a page after all that stands under them. A line that was
/// drawn after what stands close under it goes back in front of it.
fn headings_first(all: &[Drawn], order: Vec<Range<usize>>) -> Vec<Range<usize>> {
    struct Line { letters: Range<usize>, area: Area, high: f32, alone: bool }
    let mut lines: Vec<Line> = Vec::new();
    for r in order.iter().cloned() {
        let mut from = r.start;
        for n in r.start + 1..=r.end {
            if n < r.end && follows(&all[n - 1], &all[n]).0 { continue }
            let area = all[from..n].iter().map(|d| d.area).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or_default();
            // Only level lines: a turned one has no "under".
            let level = all[from].way.0 > 0.95;
            lines.push(Line { letters: from..n, area, high: if level { all[from..n].iter().map(|d| d.high).fold(0.0, f64::max) as f32 } else { 0.0 }, alone: true });
            from = n;
        }
    }
    if lines.len() < 2 || lines.len() > 1500 { return order }
    // With nothing beside it, a short heading reaches over what is set in further than it is long.
    for n in 0..lines.len() {
        let a = lines[n].area;
        lines[n].alone = !lines.iter().enumerate().any(|(m, l)| m != n && l.area[0] >= a[2] && l.area[1].max(a[1]) < l.area[3].min(a[3]) - 0.3 * (a[3] - a[1]));
    }
    let under = |a: &Line, b: &Line| b.high > 0.0 && b.area[1] >= a.area[3] - 0.35 * a.high && b.area[1] - a.area[3] < 5.0 * a.high.max(b.high);
    let over = |a: &Line, b: &Line| b.area[0] < a.area[2] && b.area[2] > a.area[0];
    let mut moved = false;
    for _ in 0..8 {
        let mut again = false;
        let mut n = lines.len();
        while n > 1 {
            n -= 1;
            if lines[n].high <= 0.0 { continue }
            let me = &lines[n];
            let nearest = |wide: bool| lines.iter().enumerate().filter(|(m, l)| *m != n && under(me, l) && if wide { l.area[2] > me.area[0] } else { over(me, l) }).min_by(|a, b| a.1.area[1].total_cmp(&b.1.area[1]).then(a.0.cmp(&b.0))).map(|x| x.0);
            let Some(to) = nearest(false).or_else(|| if me.alone { nearest(true) } else { None }) else { continue };
            if to < n {
                let l = lines.remove(n);
                lines.insert(to, l);
                (again, moved) = (true, true);
            }
        }
        if !again { break }
    }
    if !moved { return order }
    let mut out: Vec<Range<usize>> = Vec::new();
    for l in lines { match out.last_mut().filter(|o| o.end == l.letters.start) { Some(o) => o.end = l.letters.end, None => out.push(l.letters) } }
    out
}

fn columns(all: &[Drawn]) -> Vec<Range<usize>> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut from = 0;
    let mut top = 0.0;
    for n in 1..=all.len() {
        if n < all.len() && follows(&all[n - 1], &all[n]).0 {
            continue;
        }
        let line = &all[from..n];
        let high = line.iter().map(|d| d.high).fold(0.0, f64::max) as f32;
        let area = line.iter().map(|d| d.area).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or_default();
        let goes_on = blocks.last().is_some_and(|b| {
            let under = area[1] > top - 3.0 * high && area[1] < b.area[3] + 12.0 * high;
            let wider = b.lines > 2 && area[2] - area[0] > 1.5 * (b.area[2] - b.area[0]);
            under && !wider && area[0] < b.area[2] && area[2] > b.area[0]
        });
        match blocks.last_mut().filter(|_| goes_on && line[0].way.0 > 0.95) {
            Some(b) => {
                b.area = [b.area[0].min(area[0]), b.area[1].min(area[1]), b.area[2].max(area[2]), b.area[3].max(area[3])];
                (b.letters.end, b.lines) = (n, b.lines + 1);
            }
            None => blocks.push(Block { letters: from..n, area, lines: 1 }),
        }
        (from, top) = (n, area[1]);
    }
    let tall: Vec<usize> = (0..blocks.len()).filter(|n| blocks[*n].lines > 5).collect();
    if tall.len() < 2 || tall.len() > 60 {
        return vec![0..all.len()];
    }
    // Two columns share a part of the width: the upper one first. Beside each other: the left one, unless something wide
    // stands between them. Over each other: as the file has it.
    let part = |a: Area, b: Area, k: usize| (a[k + 2].min(b[k + 2]) - a[k].max(b[k])) / (a[k + 2] - a[k]).min(b[k + 2] - b[k]).max(1.0);
    let before = |a: usize, b: usize| {
        let (x, y) = (blocks[a].area, blocks[b].area);
        match (part(x, y, 0) > 0.15, part(x, y, 1) > 0.15) {
            (true, true) => a < b,
            (true, false) => x[1] < y[1],
            _ => x[0] < y[0] && !tall.iter().any(|c| { let z = blocks[*c].area; *c != a && *c != b && part(x, z, 0) > 0.15 && part(z, y, 0) > 0.15 && z[1] >= y[3] - 1.0 && z[3] <= x[1] + 1.0 }),
        }
    };
    let mut left = tall.clone();
    let mut order = Vec::new();
    while !left.is_empty() {
        let next = left.iter().position(|b| !left.iter().any(|a| a != b && before(*a, *b))).unwrap_or(0);
        order.push(left.remove(next));
    }
    // Each tall block takes along what was drawn after it.
    let end = |t: usize| tall.iter().find(|n| **n > t).map_or(all.len(), |n| blocks[*n].letters.start);
    let first = blocks[tall[0]].letters.start;
    std::iter::once(0..first).chain(order.into_iter().map(|t| blocks[t].letters.start..end(t))).filter(|r| !r.is_empty()).collect()
}

// ---------------------------------------------------------------- links and contents

type Places = HashMap<ObjectIdentifier, usize>;

fn places(pdf: &Pdf) -> Places {
    pdf.pages().iter().enumerate().filter_map(|(n, p)| Some((p.raw().obj_id()?, n))).collect()
}
fn root(pdf: &Pdf) -> Option<Dict<'_>> {
    pdf.xref().get::<Dict<'_>>(pdf.xref().root_id())
}

fn links(pdf: &Pdf, page: &Page<'_>, pages: &Places) -> Vec<Link> {
    let Some(all) = page.raw().get::<Array<'_>>(b"Annots") else { return Vec::new() };
    let t = page.initial_transform(true).to_kurbo();
    let mut out = Vec::new();
    for a in all.iter::<Dict<'_>>().take(2000) {
        if a.get::<Name<'_>>(b"Subtype").is_none_or(|n| n.as_str() != "Link") {
            continue;
        }
        let Some(r) = a.get::<Box4>(b"Rect") else { continue };
        let (p, q) = (t * Point::new(r.x0, r.y0), t * Point::new(r.x1, r.y1));
        let area = [p.x.min(q.x) as f32, p.y.min(q.y) as f32, p.x.max(q.x) as f32, p.y.max(q.y) as f32];
        if let Some(to) = goal(pdf, &a, pages) {
            out.push(Link { area, to });
        }
    }
    out
}

/// Where a link or a line of the contents leads.
fn goal(pdf: &Pdf, d: &Dict<'_>, pages: &Places) -> Option<Goal> {
    if let Some(a) = d.get::<Dict<'_>>(b"A") {
        let what = a.get::<Name<'_>>(b"S").map(|n| n.as_str().to_string()).unwrap_or_default();
        return match what.as_str() {
            "URI" => a.get::<Text<'_>>(b"URI").map(|u| Goal::Url(decode(u.as_bytes()).trim().to_string())).filter(|g| *g != Goal::Url(String::new())),
            "GoTo" => dest(pdf, a.get::<Object<'_>>(b"D")?, pages, 0),
            _ => None,
        };
    }
    dest(pdf, d.get::<Object<'_>>(b"Dest")?, pages, 0)
}

fn dest(pdf: &Pdf, o: Object<'_>, pages: &Places, deep: usize) -> Option<Goal> {
    if deep > 4 {
        return None;
    }
    match o {
        Object::Array(a) => {
            let first = a.raw_iter().next()?;
            let page = match first.as_obj_ref() {
                Some(r) => pages.get(&r.into()).copied(),
                // Some writers put the number of the page instead of the page.
                None => a.iter::<i32>().next().and_then(|n| usize::try_from(n).ok()).filter(|n| *n < pages.len()),
            }?;
            Some(part(pdf, page, &a).map_or(Goal::Page(page), |at| Goal::Part(page, at)))
        }
        Object::Dict(d) => dest(pdf, d.get::<Object<'_>>(b"D")?, pages, deep + 1),
        Object::Name(n) => named(pdf, n.as_str().as_bytes(), pages, deep),
        Object::String(s) => named(pdf, s.as_bytes(), pages, deep),
        _ => None,
    }
}

/// Which part of the page is meant: `[page /FitR left bottom right top]`, `[page /XYZ left top zoom]`, `[page /FitH top]`.
fn part(pdf: &Pdf, page: usize, a: &Array<'_>) -> Option<Area> {
    let mut rest = a.iter::<Object<'_>>().skip(1);
    let how = match rest.next()? {
        Object::Name(n) => n.as_str().to_string(),
        _ => return None,
    };
    let n: Vec<Option<f64>> = rest.take(5).map(|o| if let Object::Number(n) = o { Some(n.as_f64()) } else { None }).collect();
    let n = |i: usize| n.get(i).copied().flatten();
    let t = pdf.pages().get(page)?.initial_transform(true).to_kurbo();
    let on = |x: f64, y: f64| { let p = t * Point::new(x, y); [p.x as f32, p.y as f32] };
    // The upper edge of a page is the page itself.
    let down = |[x, y]: [f32; 2]| (y > 6.0).then_some([x, y, x, y]);
    match how.as_str() {
        "FitR" => {
            let (a, b) = (on(n(0)?, n(1)?), on(n(2)?, n(3)?));
            Some([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])])
        }
        "XYZ" => down(on(n(0).unwrap_or(0.0), n(1)?)),
        "FitH" | "FitBH" => down(on(0.0, n(0)?)),
        _ => None,
    }
}

fn named(pdf: &Pdf, name: &[u8], pages: &Places, deep: usize) -> Option<Goal> {
    let r = root(pdf)?;
    if let Some(d) = r.get::<Dict<'_>>(b"Dests").and_then(|d| d.get::<Object<'_>>(name)) {
        return dest(pdf, d, pages, deep + 1);
    }
    let tree = r.get::<Dict<'_>>(b"Names")?.get::<Dict<'_>>(b"Dests")?;
    let mut todo = vec![tree];
    let mut steps = 0;
    while let Some(n) = todo.pop() {
        steps += 1;
        if steps > 4000 {
            return None;
        }
        if let Some(pairs) = n.get::<Array<'_>>(b"Names") {
            let list: Vec<Object<'_>> = pairs.iter::<Object<'_>>().collect();
            for p in list.chunks(2) {
                if let [Object::String(k), v] = p {
                    if k.as_bytes() == name {
                        return dest(pdf, v.clone(), pages, deep + 1);
                    }
                }
            }
        }
        if let Some(kids) = n.get::<Array<'_>>(b"Kids") {
            todo.extend(kids.iter::<Dict<'_>>());
        }
    }
    None
}

/// The contents list the document carries (many manuals do).
pub fn chapters(pdf: &Pdf) -> Vec<Chapter> {
    quiet(|| {
        let mut out = Vec::new();
        let pages = places(pdf);
        let first = root(pdf).and_then(|r| r.get::<Dict<'_>>(b"Outlines")).and_then(|o| o.get::<Dict<'_>>(b"First"));
        if let Some(f) = first {
            walk(pdf, f, 0, &pages, &mut out);
        }
        out
    })
    .unwrap_or_default()
}
fn walk(pdf: &Pdf, first: Dict<'_>, depth: usize, pages: &Places, out: &mut Vec<Chapter>) {
    let mut now = Some(first);
    let mut steps = 0;
    while let Some(d) = now {
        steps += 1;
        if steps > 1000 || out.len() > 2000 || depth > 6 {
            return;
        }
        let title = d.get::<Text<'_>>(b"Title").map(|t| decode(t.as_bytes())).unwrap_or_default();
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if let (false, Some(Goal::Page(page) | Goal::Part(page, _))) = (title.is_empty(), goal(pdf, &d, pages)) {
            out.push(Chapter { depth, title, page });
        }
        if let Some(kid) = d.get::<Dict<'_>>(b"First") {
            walk(pdf, kid, depth + 1, pages, out);
        }
        now = d.get::<Dict<'_>>(b"Next");
    }
}

/// The text of a PDF string: UTF-16, UTF-8 or the one of its own.
fn decode(b: &[u8]) -> String {
    match b {
        [0xfe, 0xff, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xff, 0xfe, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xef, 0xbb, 0xbf, r @ ..] => String::from_utf8_lossy(r).to_string(),
        b => match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => b
                .iter()
                .map(|c| match c {
                    0x80 => '•',
                    0x84 => '—',
                    0x85 => '–',
                    0x8d => '“',
                    0x8e => '”',
                    0x8f => '‘',
                    0x90 => '’',
                    0x92 => '™',
                    0x93 => 'ﬁ',
                    0x94 => 'ﬂ',
                    c => *c as char,
                })
                .collect(),
        },
    }
}

/// Addresses that are only printed ("ctrl4.co/z2io-ig") lead somewhere too.
fn written(p: &mut PageText) {
    for (range, url) in crate::links::addresses(&p.text) {
        let areas = areas(p, &range);
        let there = |a: &Area| p.links.iter().any(|l| l.area[0] < a[2] && l.area[2] > a[0] && l.area[1] < a[3] && l.area[3] > a[1]);
        if areas.iter().any(there) {
            continue;
        }
        p.links.extend(areas.into_iter().map(|area| Link { area, to: Goal::Url(url.clone()) }));
    }
}

/// The places of a piece of the text: one area for each line it runs over.
pub fn areas(p: &PageText, range: &Range<usize>) -> Vec<Area> {
    let first = p.letters.partition_point(|l| (l.to as usize) <= range.start);
    let mut out: Vec<Area> = Vec::new();
    let mut end = 0usize;
    for l in p.letters[first..].iter().take_while(|l| (l.from as usize) < range.end) {
        let line = out.last().is_some_and(|a| !p.text[end..l.from as usize].contains('\n') && !p.text[end..l.from as usize].contains('\t') && l.area[1] < a[3] && l.area[3] > a[1]);
        match out.last_mut() {
            Some(a) if line => *a = [a[0].min(l.area[0]), a[1].min(l.area[1]), a[2].max(l.area[2]), a[3].max(l.area[3])],
            _ => out.push(l.area),
        }
        end = l.to as usize;
    }
    out
}

/// A page for the evening, in place: paper becomes dark and ink light, every color keeps its hue.
/// `px` is red, green, blue, alpha; `photos` are places in pixels. A photo stays as it is, and so
/// does a code to scan; a drawing or a scanned page turns like the rest.
pub fn night(px: &mut [u8], wide: usize, photos: &[[usize; 4]]) {
    if wide == 0 {
        return;
    }
    let high = px.len() / 4 / wide;
    let keep: Vec<[usize; 4]> = photos.iter().map(|p| [p[0].min(wide), p[1].min(high), p[2].min(wide), p[3].min(high)]).filter(|p| p[0] < p[2] && p[1] < p[3] && is_photo(px, wide, *p)).collect();
    // From the paper color of a dark window to a soft white.
    let mut to = [0u8; 256];
    for (i, v) in to.iter_mut().enumerate() {
        *v = (27 + i * 209 / 255) as u8;
    }
    let turn = |row: &mut [u8]| {
        for p in row.chunks_exact_mut(4) {
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            let flip = 255 - r.max(g).max(b) - r.min(g).min(b);
            for c in &mut p[..3] {
                *c = to[(*c as i32 + flip).clamp(0, 255) as usize];
            }
        }
    };
    for (y, row) in px.chunks_exact_mut(wide * 4).enumerate() {
        let mut gaps: Vec<(usize, usize)> = keep.iter().filter(|k| (k[1]..k[3]).contains(&y)).map(|k| (k[0], k[2])).collect();
        gaps.sort_unstable();
        let mut x = 0;
        for (from, to) in gaps {
            if from > x {
                turn(&mut row[x * 4..from * 4]);
            }
            x = x.max(to);
        }
        turn(&mut row[x * 4..]);
    }
}
fn is_photo(px: &[u8], wide: usize, [x0, y0, x1, y1]: [usize; 4]) -> bool {
    let step = (((x1 - x0) * (y1 - y0)) as f32 / 4000.0).sqrt().max(1.0) as usize;
    let (mut all, mut ink, mut paper) = (0u32, 0u32, 0u32);
    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let p = &px[(y * wide + x) * 4..][..3];
            let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            all += 1;
            ink += (hi < 70) as u32;
            paper += (lo > 225) as u32;
        }
    }
    let share = |n: u32| n as f32 / all.max(1) as f32;
    let square = (x1 - x0).abs_diff(y1 - y0) * 12 < x1 - x0;
    let code = square && share(ink) > 0.28 && share(paper) > 0.28 && share(ink + paper) > 0.8;
    code || share(ink + paper) < 0.86
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn words_lines_columns_and_links() {
        let pdf = load(sample::pdf(&[&["Example Keypad", "Press the top button four times.", "Volts\t120", "More at ctrl4.co/example-ig"], &["Second page: reset"]])).unwrap();
        assert_eq!(words(&pdf), ["Example Keypad\nPress the top button four times.\n\nVolts\t120\n\nMore at ctrl4.co/example-ig", "Second page: reset"]);
        let p = page(&pdf, 0);
        assert_eq!(p.size, (612.0, 792.0));
        assert_eq!(p.links.len(), 1);
        assert_eq!(p.links[0].to, Goal::Url("https://ctrl4.co/example-ig".into()));
        // The word "button" is where it was drawn: the second line, after "Press the top ".
        let at = p.text.find("button").unwrap();
        let a = areas(&p, &(at..at + 6));
        assert_eq!(a.len(), 1);
        assert!(a[0][0] > 100.0 && a[0][2] > a[0][0] + 20.0, "{a:?}");
        assert!(a[0][1] > 72.0 && a[0][3] < 120.0, "{a:?}");
        // A piece over two lines has two places.
        let from = p.text.find("Keypad").unwrap();
        assert_eq!(areas(&p, &(from..at)).len(), 2);
    }

    #[test]
    fn a_link_can_lead_to_a_part_of_a_page() {
        let pdf = load(sample::pdf(&[&["Contents", "Reset [to 2 from 300]", "Wiring [to 2 part 100 200 300 260]", "Page two [to 2]", "Its top [to 2 from 2]"], &["Second page"]])).unwrap();
        let to: Vec<Goal> = page(&pdf, 0).links.into_iter().map(|l| l.to).collect();
        assert_eq!(to, [Goal::Part(1, [0.0, 300.0, 0.0, 300.0]), Goal::Part(1, [100.0, 200.0, 300.0, 260.0]), Goal::Page(1), Goal::Page(1)]);
    }

    #[test]
    fn columns_come_in_the_order_one_reads_them() {
        // Lines of ten letters, each 5 wide and 10 high.
        let mut all: Vec<Drawn> = Vec::new();
        let mut line = |name: char, x: f64, y: f64| {
            for n in 0..10 {
                let (a, b) = (x + n as f64 * 5.0, x + n as f64 * 5.0 + 5.0);
                all.push(Drawn { text: name.to_string(), start: Point::new(a, y), end: Point::new(b, y), way: (1.0, 0.0), high: 10.0, area: [a as f32, y as f32 - 8.0, b as f32, y as f32 + 2.0] });
            }
        };
        // The file draws the third column first, then a label in it, then the first and the second.
        (0..8).for_each(|n| line('c', 300.0, 100.0 + n as f64 * 12.0));
        line('d', 420.0, 90.0);
        (0..9).for_each(|n| line('a', 20.0, 60.0 + n as f64 * 12.0));
        (0..7).for_each(|n| line('b', 160.0, 90.0 + n as f64 * 12.0));
        let read = |all: &[Drawn]| { let mut s: Vec<String> = in_order(all).into_iter().flat_map(|r| &all[r]).map(|d| d.text.clone()).collect(); s.dedup(); s.concat() };
        assert_eq!(read(&all), "abcd");
        // One column, or labels only: as the file has them.
        assert_eq!(read(&all[..90]), "cd");
        assert_eq!(read(&[]), "");
    }

    /// #5: a proposal whose program draws the headings of its rooms last, with the numbers in a column of their own.
    #[test]
    fn a_heading_comes_before_what_stands_under_it() {
        let read = |lines: &[&str]| words(&load(sample::pdf(&[lines])).unwrap()).remove(0).split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(read(&["Proposal", "Kitchen [late]", "Dimmer\t4", "Keypad\t1", "Den [late]", "Television\t1", "Speaker\t2", "Hall [late]", "Floor 2 [late]", "Switch\t3"]),
            "Proposal Kitchen Dimmer 4 Keypad 1 Den Television 1 Speaker 2 Hall Floor 2 Switch 3");
        // Long enough to be columns of their own, and headings that stand further left than what is under them.
        let rooms = ["Kitchen [late]", "\tDimmer A", "\tDimmer B", "\tDimmer C", "\tDimmer D", "Den [late]", "\tDimmer E", "\tDimmer F", "\tDimmer G", "\tDimmer H"];
        assert_eq!(read(&[&["Proposal"][..], &rooms].concat()), "Proposal Kitchen Dimmer A Dimmer B Dimmer C Dimmer D Den Dimmer E Dimmer F Dimmer G Dimmer H");
        // What is in order stays as it is.
        assert_eq!(read(&["Proposal", "Kitchen", "Dimmer\t4", "Den", "Television\t1"]), "Proposal Kitchen Dimmer 4 Den Television 1");
    }

    #[test]
    fn a_broken_file_is_an_answer() {
        for b in [&b""[..], b"%PDF-1.4", b"<html>", &[0u8; 400]] {
            assert!(load(b.to_vec()).is_err());
        }
    }

    #[test]
    fn a_dark_page_keeps_colors_and_photos() {
        // White paper with a red, a black and a photo part.
        let (w, h) = (40, 30);
        let mut px = vec![255u8; w * h * 4];
        let mut set = |x: usize, y: usize, c: [u8; 3]| px[(y * w + x) * 4..][..3].copy_from_slice(&c);
        set(1, 0, [200, 0, 0]);
        set(2, 0, [0, 0, 0]);
        for y in 10..20 {
            for x in 10..30 {
                set(x, y, [90 + x as u8, 120, 100]);
            }
        }
        night(&mut px, w, &[[10, 10, 30, 20], [0, 0, 8, 8]]);
        let at = |x: usize, y: usize| [px[(y * w + x) * 4], px[(y * w + x) * 4 + 1], px[(y * w + x) * 4 + 2]];
        assert_eq!((at(0, 0), at(2, 0)), ([27, 27, 27], [236, 236, 236]));
        let red = at(1, 0);
        assert!(red[0] > 200 && red[1] < 90 && red[1] == red[2], "{red:?}");
        assert_eq!(at(12, 12), [102, 120, 100]);
        assert_eq!(at(35, 15), [27, 27, 27]);
        // Nothing here can go out of bounds.
        night(&mut px[..w * 4], w, &[[0, 0, 900, 900]]);
        night(&mut [], 0, &[]);
    }

    #[test]
    fn strings_of_every_kind() {
        assert_eq!(decode(b"\xfe\xff\x00W\x00i\x00r"), "Wir");
        assert_eq!(decode(b"\xef\xbb\xbfWir\xc3\xa9"), "Wiré");
        assert_eq!(decode(b"A \x8dB\x8e"), "A “B”");
    }
}
