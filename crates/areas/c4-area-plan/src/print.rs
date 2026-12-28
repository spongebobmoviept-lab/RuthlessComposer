//! A small writer of PDF files: letters, lines, boxes, circles, symbols and pictures, and places to click that lead to
//! another page. Sizes are in points, and `y` grows downwards, as on a screen.
use crate::glyphs::GLYPHS;
use c4_area_docs::sheet::Pixels;
use c4_letters::{Face, Part, Put};
use flate2::{write::ZlibEncoder, Compression};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;

pub type Ink = [f32; 3];
pub const BLACK: Ink = [0.1, 0.1, 0.12];
pub const GREY: Ink = [0.42, 0.43, 0.46];
pub const LINE: Ink = [0.82, 0.83, 0.85];
pub const WHITE: Ink = [1.0; 3];

/// Widths of the letters from the space on, in thousandths of the size: Helvetica, and the bold one.
const WIDE: [[u16; 95]; 2] = [
    [278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584],
    [278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584],
];
/// The byte of a letter in the encoding of the page, and one of the same width among the plain ones.
fn letter(c: char) -> (u8, u8) {
    let other = match c { '\u{2018}' => (0x91, b'\''), '\u{2019}' => (0x92, b'\''), '\u{201c}' => (0x93, b'"'), '\u{201d}' => (0x94, b'"'), '\u{2022}' => (0x95, b'('), '\u{2013}' => (0x96, b'0'), '\u{2014}' => (0x97, b'M'), '\u{2026}' => (0x85, b'M'), '\u{20ac}' => (0x80, b'0'), '\u{2122}' => (0x99, b'M'), '\u{2192}' => (b'>', b'>'), _ => (0, 0) };
    if other.0 != 0 { return other }
    match c as u32 {
        n @ 32..=126 => (n as u8, n as u8),
        n @ 0xa0..=0xff => (n as u8, match n { 0xa0 => b' ', 0xb0 => b'*', 0xc0..=0xc6 => b'A', 0xc7 => b'C', 0xc8..=0xcb => b'E', 0xcc..=0xcf => b'I', 0xd1 => b'N', 0xd2..=0xd6 | 0xd8 => b'O', 0xd9..=0xdc => b'U', 0xe7 => b'c', 0xec..=0xef => b'i', 0xe0..=0xff => b'a', _ => b'0' }),
        _ => (b'?', b'?'),
    }
}
/// Helvetica has this letter, or one that says the same.
fn known(c: char) -> bool { letter(c).0 != b'?' || c == '?' }
/// All of it can be written with Helvetica, as every text could before: then nothing is put into the file. A tab or the like
/// is no reason to look for a font.
fn plain(text: &str) -> bool { text.chars().all(|c| known(c) || c.is_control()) }
pub fn width(text: &str, size: f32, bold: bool) -> f32 {
    if plain(text) { return simple(text, size, bold) }
    c4_letters::line(text, bold, known).iter().map(|p| match p { Part::Plain(t) => simple(t, size, bold), Part::Set(_, v) => v.iter().map(|p| p.wide).sum::<f32>() * size / 1000.0 }).sum()
}
fn simple(text: &str, size: f32, bold: bool) -> f32 { text.chars().map(|c| WIDE[bold as usize][(letter(c).1 - 32) as usize] as f32).sum::<f32>() * size / 1000.0 }
/// Does not begin a line: an accent goes with its letter, and a full stop or a closing bracket with the word before it, also
/// in Japanese and Chinese, where a line ends in the middle of a sentence.
fn stays(c: char) -> bool { !c.is_ascii() && (c4_letters::joins(c) || "\u{3001}\u{3002}\u{ff0c}\u{ff0e}\u{ff1a}\u{ff1b}\u{ff01}\u{ff1f}\u{300d}\u{300f}\u{ff09}\u{3011}\u{30fc}\u{3063}\u{30c3}".contains(c)) }
/// The text on several lines, none wider than `wide`. A word that is too long is cut.
pub fn wrap(text: &str, size: f32, bold: bool, wide: f32) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for part in text.lines() {
        let first = out.len();
        let mut now = String::new();
        for w in part.split_whitespace() {
            let next = if now.is_empty() { w.to_string() } else { format!("{now} {w}") };
            if width(&next, size, bold) <= wide { now = next; continue }
            if !now.is_empty() { out.push(std::mem::take(&mut now)) }
            // A long number of a model is parted behind a dash, and only then in the middle.
            for part in w.split_inclusive(['-', '/', '_']) {
                if width(&format!("{now}{part}"), size, bold) <= wide { now += part; continue }
                if !now.is_empty() && width(part, size, bold) <= wide { out.push(std::mem::replace(&mut now, part.into())); continue }
                for c in part.chars() { if !stays(c) && width(&format!("{now}{c}"), size, bold) > wide && !now.is_empty() { out.push(std::mem::take(&mut now)) } now.push(c) }
            }
        }
        out.push(now);
        if !plain(part) { for l in &mut out[first..] { *l = c4_letters::as_in(part, std::mem::take(l)) } }
    }
    if out.is_empty() { out.push(String::new()) }
    out
}

/// What somebody sees who is led to a place.
#[derive(Clone, Copy, PartialEq)]
pub enum View { /** The page as wide as the screen, from here down. */ From(f32), /** The whole page. */ Page, /** Only this part of it. */ Part([f32; 4]) }
/// The letters of a page that Helvetica does not have. A page can be made in one print and moved to another, so they get their
/// numbers in the file at the very end. Until then a sign that no text has stands for each of them in what is drawn: `FONT` and
/// on for the fonts, `LETTER` and on for the letters.
#[derive(Default)]
struct Own { faces: Vec<Arc<Face>>, letters: Vec<(usize, u32, String)>, at: HashMap<(usize, u32, String), usize> }
const FONT: u32 = 0xE000;
const LETTER: u32 = 0xF0000;
impl Own {
    fn font(&mut self, f: &Arc<Face>) -> usize { self.faces.iter().position(|x| Arc::ptr_eq(x, f)).unwrap_or_else(|| { self.faces.push(f.clone()); self.faces.len() - 1 }) }
    fn letter(&mut self, font: usize, p: &Put) -> char {
        let key = (font, p.id, p.text.clone());
        let n = *self.at.entry(key.clone()).or_insert_with(|| { self.letters.push(key); self.letters.len() - 1 });
        char::from_u32(LETTER + n as u32).unwrap_or('\u{f0000}')
    }
    /// What was drawn, with the numbers of the file, and which of its fonts are on this page.
    fn settle(&self, draw: &str, fonts: &mut Vec<Kept>) -> (String, Vec<usize>) {
        if self.faces.is_empty() { return (draw.into(), vec![]) }
        let all: Vec<usize> = self.faces.iter().map(|face| fonts.iter().position(|f| Arc::ptr_eq(&f.face, face)).unwrap_or_else(|| { fonts.push(Kept { face: face.clone(), letters: vec![], at: HashMap::new() }); fonts.len() - 1 })).collect();
        let numbers: Vec<u16> = self.letters.iter().map(|(f, id, text)| fonts[all[*f]].number(*id, text)).collect();
        let mut out = String::with_capacity(draw.len());
        for c in draw.chars() {
            let _ = match c as u32 { n @ LETTER.. => write!(out, "<{:04X}>", numbers[(n - LETTER) as usize]), n @ FONT..=0xF8FF => write!(out, "/F{}", all[(n - FONT) as usize]), _ => { out.push(c); Ok(()) } };
        }
        (out, all)
    }
}
/// A font that goes into the file, with the letters that were used so far. The same drawing is there once for everything it
/// stands for: that way the text can be searched and copied.
struct Kept { face: Arc<Face>, letters: Vec<(u32, String)>, at: HashMap<(u32, String), u16> }
impl Kept {
    fn number(&mut self, id: u32, text: &str) -> u16 {
        let key = (id, text.to_string());
        if let Some(n) = self.at.get(&key) { return *n }
        if self.letters.len() >= 60_000 { return 0 }
        self.letters.push(key.clone());
        let n = self.letters.len() as u16;
        self.at.insert(key, n);
        n
    }
    /// Five objects from number `first` on: the font for the page, the letters behind it, what they measure, their drawings, and what they say.
    fn objects(&self, first: usize) -> [Vec<u8>; 5] {
        let ids: Vec<u32> = self.letters.iter().map(|l| l.0).collect();
        let (file, edge) = c4_letters::embed(&self.face, &ids);
        // Six letters before the name say that this is not the whole font.
        let mut n = first + ids.len() * 31;
        let tag: String = (0..6).map(|_| { let c = (b'A' + (n % 26) as u8) as char; n = n / 26 + 7; c }).collect();
        let name = format!("{tag}+{}", self.face.name);
        let wide: Vec<String> = ids.iter().map(|i| format!("{:.0}", self.face.wide(*i))).collect();
        let says: Vec<String> = self.letters.iter().enumerate().filter(|(_, l)| !l.1.is_empty()).map(|(i, l)| format!("<{:04X}> <{}>\n", i + 1, l.1.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())).collect();
        let says: String = says.chunks(100).map(|c| format!("{} beginbfchar\n{}endbfchar\n", c.len(), c.concat())).collect();
        let says = format!("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n{says}endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        [
            format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>", first + 1, first + 4).into_bytes(),
            format!("<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /DW 1000 /W [1 [{}]] >>", first + 2, wide.join(" ")).into_bytes(),
            format!("<< /Type /FontDescriptor /FontName /{name} /Flags 4 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight 700 /StemV 80 /FontFile3 {} 0 R >>", edge[0], edge[1], edge[2], edge[3], edge[3], edge[1], first + 3).into_bytes(),
            stream("/Subtype /CIDFontType0C /Filter /FlateDecode", &pack(&file)),
            stream("/Filter /FlateDecode", &pack(says.as_bytes())),
        ]
    }
}
fn stream(dict: &str, data: &[u8]) -> Vec<u8> { [format!("<< {dict} /Length {} >>\nstream\n", data.len()).as_bytes(), data, b"\nendstream"].concat() }
/// One page while it is drawn. `spots`: places that somebody can be led to. `links`: what leads there.
pub struct Page { own: Own, pub wide: f32, pub high: f32, fine: f32, draw: String, pictures: Vec<usize>, glyphs: Vec<usize>, spots: Vec<(String, View)>, links: Vec<([f32; 4], String)> }
#[derive(Default)]
pub struct Print { pub pages: Vec<Page>, pictures: Vec<(String, Vec<u8>)> }
/// A picture that is in the file: it can be shown more than once.
#[derive(Clone, Copy)]
pub struct Shown(usize);

impl Print {
    pub fn page(&mut self, wide: f32, high: f32) -> &mut Page { self.pages.push(Page { own: Own::default(), wide, high, fine: 1.0, draw: String::new(), pictures: vec![], glyphs: vec![], spots: vec![], links: vec![] }); self.pages.last_mut().expect("just added") }

    /// Takes a picture in. Photographs and colors are kept as JPEG, black and white drawings stay sharp.
    pub fn take(&mut self, p: &Pixels, photo: bool) -> Option<Shown> {
        let color = p.rgba.chunks_exact(4).step_by(7).any(|c| c[0].abs_diff(c[1]) > 14 || c[1].abs_diff(c[2]) > 14);
        let size = format!("/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8", p.wide, p.high);
        self.pictures.push(if photo || color {
            p.jpeg(if photo { 84 } else { 92 }).map(|b| (format!("{size} /ColorSpace /DeviceRGB /Filter /DCTDecode"), b))?
        } else {
            (format!("{size} /ColorSpace /DeviceGray /Filter /FlateDecode"), pack(&p.rgba.chunks_exact(4).map(|c| c[1]).collect::<Vec<_>>()))
        });
        Some(Shown(self.pictures.len() - 1))
    }
    /// A picture over a part of the last page.
    pub fn picture(&mut self, p: &Pixels, photo: bool, at: [f32; 4]) { if let (Some(s), Some(page)) = (self.take(p, photo), self.pages.last_mut()) { page.show(s, at, at, 0.0) } }

    pub fn finish(self, title: &str) -> Vec<u8> {
        let n = self.pages.len();
        // The symbols that are used, once each.
        let mut used: Vec<usize> = self.pages.iter().flat_map(|p| p.glyphs.iter().copied()).collect();
        used.sort_unstable();
        used.dedup();
        let first = 6;
        let (glyphs, pics) = (first + 2 * n, first + 2 * n + used.len());
        let mut o: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!("<< /Type /Pages /Count {n} /Kids [{}] >>", (0..n).map(|i| format!("{} 0 R", first + 2 * i)).collect::<Vec<_>>().join(" ")).into_bytes(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
            [b"<< /Title ".as_slice(), &name(title), b" /Producer (Composer) >>"].concat(),
        ];
        let mut spots: HashMap<&str, String> = HashMap::new();
        for (i, p) in self.pages.iter().enumerate() {
            for (k, v) in &p.spots {
                let how = match v { View::From(y) => format!("/FitH {:.0}", (p.high - y + 6.0).min(p.high)), View::Page => "/Fit".into(), View::Part([x, y, w, h]) => format!("/FitR {:.1} {:.1} {:.1} {:.1}", x.max(0.0), (p.high - y - h).max(0.0), (x + w).min(p.wide), (p.high - y).min(p.high)) };
                spots.entry(k.as_str()).or_insert_with(|| format!("[{} 0 R {how}]", first + 2 * i));
            }
        }
        // The fonts come last: a file without them is the same as ever.
        let mut fonts: Vec<Kept> = vec![];
        let sets = pics + self.pictures.len();
        for (i, p) in self.pages.iter().enumerate() {
            let mut own: Vec<String> = p.pictures.iter().map(|k| format!("/P{k} {} 0 R", pics + k)).chain(p.glyphs.iter().filter_map(|g| Some(format!("/G{g} {} 0 R", glyphs + used.binary_search(g).ok()?)))).collect();
            own.sort();
            own.dedup();
            let own = if own.is_empty() { String::new() } else { format!(" /XObject << {} >>", own.join(" ")) };
            let links: Vec<String> = p.links.iter().filter_map(|([x, y, w, h], to)| { Some(format!("<< /Type /Annot /Subtype /Link /Rect [{x:.1} {:.1} {:.1} {:.1}] /Border [0 0 0] /Dest {} >>", p.high - y - h, x + w, p.high - y, spots.get(to.as_str())?)) }).collect();
            let links = if links.is_empty() { String::new() } else { format!(" /Annots [{}]", links.join(" ")) };
            let (draw, set) = p.own.settle(&p.draw, &mut fonts);
            let set: String = set.iter().map(|k| format!(" /F{k} {} 0 R", sets + 5 * k)).collect();
            o.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /R 3 0 R /B 4 0 R{set} >>{own} >> /Contents {} 0 R{links} >>", p.wide, p.high, first + 2 * i + 1).into_bytes());
            o.push(stream("/Filter /FlateDecode", &pack(&latin(&draw))));
        }
        for g in used { o.push(stream("/Type /XObject /Subtype /Form /BBox [0 0 1000 1000] /Resources << >> /Filter /FlateDecode", &pack(format!("{} f", GLYPHS[g].1).as_bytes()))) }
        for (dict, data) in &self.pictures { o.push(stream(dict, data)) }
        for (k, f) in fonts.iter().enumerate() { o.extend(f.objects(sets + 5 * k)) }
        let mut out = b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut at = vec![];
        for (i, b) in o.iter().enumerate() { at.push(out.len()); out.extend(format!("{} 0 obj\n", i + 1).bytes()); out.extend(b); out.extend(b"\nendobj\n"); }
        let x = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", o.len() + 1).bytes());
        for a in at { out.extend(format!("{a:010} 00000 n \n").bytes()) }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{x}\n%%EOF\n", o.len() + 1).bytes());
        out
    }
}
fn pack(b: &[u8]) -> Vec<u8> { let mut z = ZlibEncoder::new(vec![], Compression::default()); let _ = z.write_all(b); z.finish().unwrap_or_default() }
/// What was drawn is kept as text, with one letter for every byte of the page.
fn latin(s: &str) -> Vec<u8> { s.chars().map(|c| c as u32 as u8).collect() }
/// What the file is called: with letters of all the world where Helvetica's are not enough.
fn name(t: &str) -> Vec<u8> { if plain(t) { string(t) } else { format!("<FEFF{}>", t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>()).into_bytes() } }
fn string(t: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in t.chars() { let b = letter(c).0; if matches!(b, b'(' | b')' | b'\\') { out.push(b'\\') } out.push(b) }
    out.push(b')');
    out
}

/// Where a text begins.
#[derive(Clone, Copy, PartialEq)]
pub enum Side { Left, Middle, Right }

impl Page {
    fn up(&self, y: f32) -> f32 { self.high / self.fine - y }
    /// Everything that `add` draws comes out so much smaller, and everything it says about places counts in these smaller
    /// points: with 0.5 a page 400 points wide has room for 800.
    pub fn finer(&mut self, k: f32, add: impl FnOnce(&mut Page)) {
        let _ = writeln!(self.draw, "q {k} 0 0 {k} 0 0 cm");
        self.fine *= k;
        add(self);
        self.fine /= k;
        self.draw.push_str("Q\n");
    }
    /// `y` is the line the letters stand on.
    pub fn text(&mut self, x: f32, y: f32, text: &str, size: f32, bold: bool, ink: Ink, side: Side) {
        if text.is_empty() { return }
        let w = width(text, size, bold);
        let x = match side { Side::Left => x, Side::Middle => x - w / 2.0, Side::Right => x - w };
        if !plain(text) { return self.set(x, y, text, size, bold, ink) }
        let t: String = string(text).into_iter().map(char::from).collect();
        let _ = writeln!(self.draw, "BT /{} {size:.2} Tf {} rg {x:.2} {:.2} Td {t} Tj ET", if bold { "B" } else { "R" }, rgb(ink), self.up(y));
    }
    /// A text with letters that Helvetica does not have: every piece at its own place, in its own font.
    fn set(&mut self, mut x: f32, y: f32, text: &str, size: f32, bold: bool, ink: Ink) {
        let up = self.up(y);
        let _ = write!(self.draw, "q BT {} rg ", rgb(ink));
        for part in c4_letters::line(text, bold, known).iter() {
            let _ = write!(self.draw, "1 0 0 1 {x:.2} {up:.2} Tm ");
            match part {
                Part::Plain(t) => {
                    let s: String = string(t).into_iter().map(char::from).collect();
                    let _ = write!(self.draw, "/{} {size:.2} Tf {s} Tj ", if bold { "B" } else { "R" });
                    x += simple(t, size, bold);
                }
                Part::Set(face, puts) => {
                    let k = self.own.font(face);
                    let _ = write!(self.draw, "{} {size:.2} Tf ", char::from_u32(FONT + k as u32).unwrap_or('\u{e000}'));
                    if face.fat { let _ = write!(self.draw, "2 Tr {:.3} w {} RG ", size * 0.03, rgb(ink)); }
                    // `off`: how far the pen is from where the next letter begins. A step to the left is a positive number here.
                    let (mut off, mut high) = (0.0f32, 0.0f32);
                    self.draw.push('[');
                    for p in puts {
                        if (p.y - high).abs() > 0.5 { high = p.y; let _ = write!(self.draw, "] TJ {:.2} Ts [", high * size / 1000.0); }
                        let step = (off + p.x).round();
                        if step != 0.0 { let _ = write!(self.draw, "{}", -step); }
                        let l = self.own.letter(k, p);
                        self.draw.push(l);
                        off += p.wide - face.wide(p.id).round() - step;
                    }
                    self.draw.push_str("] TJ ");
                    if high != 0.0 { self.draw.push_str("0 Ts ") }
                    if face.fat { self.draw.push_str("0 Tr ") }
                    x += puts.iter().map(|p| p.wide).sum::<f32>() * size / 1000.0;
                }
            }
        }
        self.draw.push_str("ET Q\n");
    }
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], wide: f32, ink: Ink, broken: bool) {
        let _ = writeln!(self.draw, "q {} RG {wide:.2} w {} {:.2} {:.2} m {:.2} {:.2} l S Q", rgb(ink), if broken { format!("[{:.2} {:.2}] 0 d", wide * 4.0, wide * 3.0) } else { String::new() }, a[0], self.up(a[1]), b[0], self.up(b[1]));
    }
    /// A box with round corners.
    pub fn plate(&mut self, at: [f32; 4], r: f32, fill: Option<Ink>, line: Option<(f32, Ink)>) { let path = self.round(at, r); self.shape(&path, fill, line) }
    fn round(&self, [x, y, w, h]: [f32; 4], r: f32) -> String {
        let (l, b, t, e, k) = (x, self.up(y + h), self.up(y), x + w, r * 0.448);
        if r <= 0.0 { format!("{l:.2} {b:.2} {w:.2} {h:.2} re") } else {
            format!("{:.2} {b:.2} m {:.2} {b:.2} l {:.2} {b:.2} {e:.2} {:.2} {e:.2} {:.2} c {e:.2} {:.2} l {e:.2} {:.2} {:.2} {t:.2} {:.2} {t:.2} c {:.2} {t:.2} l {:.2} {t:.2} {l:.2} {:.2} {l:.2} {:.2} c {l:.2} {:.2} l {l:.2} {:.2} {:.2} {b:.2} {:.2} {b:.2} c h",
                l + r, e - r, e - k, b + k, b + r, t - r, t - k, e - k, e - r, l + r, l + k, t - k, t - r, b + r, b + k, l + k, l + r)
        }
    }
    /// A symbol of the program, as `kit` calls it, in the middle of `x`, `y`.
    pub fn glyph(&mut self, key: &str, x: f32, y: f32, size: f32, ink: Ink) {
        let Some(g) = GLYPHS.iter().position(|g| g.0 == key).or_else(|| GLYPHS.iter().position(|g| g.0 == "device")) else { return };
        self.glyphs.push(g);
        let k = size / 1000.0;
        let _ = writeln!(self.draw, "q {} rg {k:.5} 0 0 {k:.5} {:.2} {:.2} cm /G{g} Do Q", rgb(ink), x - size / 2.0, self.up(y + size / 2.0));
    }
    /// A picture that is in the file already, over `at`. Only what lies in `part` of the page shows, with round corners.
    pub fn show(&mut self, p: Shown, [x, y, w, h]: [f32; 4], part: [f32; 4], round: f32) {
        self.pictures.push(p.0);
        let clip = if part == [x, y, w, h] && round <= 0.0 { String::new() } else { format!("{} W n ", self.round(part, round)) };
        let _ = writeln!(self.draw, "q {clip}{w:.2} 0 0 {h:.2} {x:.2} {:.2} cm /P{} Do Q", self.up(y + h), p.0);
    }
    /// Somebody can be led to this place. When two have the same name, the first one is it.
    pub fn spot(&mut self, name: &str, view: View) {
        let k = self.fine;
        self.spots.push((name.into(), match view { View::From(y) => View::From(y * k), View::Page => View::Page, View::Part(p) => View::Part(p.map(|v| v * k)) }))
    }
    /// A click here leads to the place with this name, on whatever page it is.
    pub fn link(&mut self, at: [f32; 4], to: &str) { self.links.push((at.map(|v| v * self.fine), to.into())) }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, fill: Option<Ink>, line: Option<(f32, Ink)>) { self.plate([x - r, y - r, 2.0 * r, 2.0 * r], r, fill, line) }
    fn shape(&mut self, path: &str, fill: Option<Ink>, line: Option<(f32, Ink)>) {
        let mut s = String::from("q ");
        if let Some(f) = fill { s += &format!("{} rg ", rgb(f)) }
        if let Some((w, l)) = line { s += &format!("{} RG {w:.2} w ", rgb(l)) }
        let _ = writeln!(self.draw, "{s}{path} {} Q", match (fill, line) { (Some(_), Some(_)) => "B", (Some(_), None) => "f", (None, Some(_)) => "S", _ => "n" });
    }
}
fn rgb(i: Ink) -> String { format!("{:.3} {:.3} {:.3}", i[0], i[1], i[2]) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_can_be_read_again() {
        let mut p = Print::default();
        let g = p.page(400.0, 300.0);
        g.text(20.0, 40.0, "Kitchen (main) \u{2013} Entr\u{e9}e", 12.0, true, BLACK, Side::Left);
        g.dot(200.0, 150.0, 40.0, Some([1.0, 0.0, 0.0]), None);
        g.plate([300.0, 200.0, 50.0, 50.0], 6.0, None, Some((2.0, BLACK)));
        p.picture(&Pixels { wide: 2, high: 1, rgba: vec![0, 0, 0, 255, 255, 255, 255, 255] }, false, [0.0, 250.0, 100.0, 50.0]);
        let b = p.finish("A \"title\"");
        let pdf = c4_area_docs::pdf::load(b.clone()).unwrap();
        assert!(c4_area_docs::pdf::words(&pdf)[0].contains("Kitchen (main)"));
        let s = c4_area_docs::sheet::Sheets::load(b).unwrap();
        let i = s.artist().draw(0, 400, [0, 0, 400, 300]).unwrap();
        let at = |x: usize, y: usize| { let k = (y * 400 + x) * 4; [i.rgba[k], i.rgba[k + 1], i.rgba[k + 2]] };
        // The dot stands where it was put, counted from above; the left half of the picture is black.
        assert_eq!((at(200, 150), at(200, 100), at(20, 275), at(80, 275)), ([255, 0, 0], [255; 3], [0; 3], [255; 3]));
    }

    /// What a house can be called, and whether a computer without fonts of its own can print it: ours are in the program.
    const WORLD: [(&str, bool); 11] = [
        ("Kitchen \u{2013} Entr\u{e9}e (main) \u{2192} 21\u{b0}", true),
        ("Sypialnia g\u{142}\u{f3}wna, \u{141}azienka, Ta\u{15b}ma \u{17b}yrandol 2x4", true),
        ("Ob\u{fd}vac\u{ed} pokoj, \u{160}atna, P\u{159}edz\u{ed}\u{148}, K\u{16f}lna", true),
        ("\u{39a}\u{3bf}\u{3c5}\u{3b6}\u{3af}\u{3bd}\u{3b1}, \u{3a5}\u{3c0}\u{3bd}\u{3bf}\u{3b4}\u{3c9}\u{3bc}\u{3ac}\u{3c4}\u{3b9}\u{3bf}", true),
        ("\u{41a}\u{443}\u{445}\u{43d}\u{44f}, \u{413}\u{43e}\u{441}\u{442}\u{438}\u{43d}\u{430}\u{44f} TV", true),
        ("\u{30ea}\u{30d3}\u{30f3}\u{30b0}\u{306e}\u{7167}\u{660e} (Living Room)\u{3001}\u{53f0}\u{6240}", false),
        ("\u{5ba2}\u{5385}\u{7535}\u{89c6} \u{4e3b}\u{5367}\u{5ba4} HDMI 2", false),
        ("\u{ac70}\u{c2e4} \u{c870}\u{ba85} \u{cf1c}\u{ae30}", false),
        ("\u{645}\u{637}\u{628}\u{62e} (12) TV \u{63a}\u{631}\u{641}\u{629} \u{627}\u{644}\u{62c}\u{644}\u{648}\u{633}", false),
        ("\u{5de}\u{5d8}\u{5d1}\u{5d7} (12) TV \u{5e1}\u{5dc}\u{5d5}\u{5df}", false),
        ("\u{e2b}\u{e49}\u{e2d}\u{e07}\u{e19}\u{e31}\u{e48}\u{e07}\u{e40}\u{e25}\u{e48}\u{e19} \u{e17}\u{e35}\u{e48}", false),
    ];
    #[test]
    fn letters_that_helvetica_does_not_have_go_into_the_file() {
        let mut p = Print::default();
        let g = p.page(400.0, 300.0);
        for (i, (t, _)) in WORLD.iter().enumerate() {
            let y = 22.0 + 24.0 * i as f32;
            g.text(20.0, y, t, 13.0, false, BLACK, Side::Left);
            g.text(390.0, y + 9.0, t, 6.0, true, GREY, Side::Right);
        }
        let b = p.finish("Dom \u{141}\u{f3}d\u{17a}");
        if let Ok(to) = std::env::var("PRINTED_TO") { std::fs::write(to, &b).unwrap() }
        let text = String::from_utf8_lossy(&b).into_owned();
        assert!(text.contains("/Title <FEFF0044006F006D00200141"), "the name of the file");
        // Ours are whole fonts of 400 KB each; here are the few letters of this page.
        assert!(b.len() < 250_000, "{}", b.len());
        let pdf = c4_area_docs::pdf::load(b.clone()).unwrap();
        assert_eq!(c4_area_docs::pdf::title(&pdf).as_deref(), Some("Dom \u{141}\u{f3}d\u{17a}"));
        let words = c4_area_docs::pdf::words(&pdf)[0].clone();
        for (t, ours) in WORLD {
            // Which way round a reader gives a line from right to left is its own business.
            let first = t.split([' ', ',']).next().unwrap();
            let there = words.contains(first) || words.contains(&first.chars().rev().collect::<String>());
            assert!(there || !(ours || cfg!(target_os = "macos")), "{first}: {words}");
        }
        // It can be seen, too, and stands where the page thinks it does.
        let s = c4_area_docs::sheet::Sheets::load(b).unwrap();
        let i = s.artist().draw(0, 800, [0, 0, 800, 600]).unwrap();
        for (n, (t, ours)) in WORLD.iter().enumerate() {
            if !(*ours || cfg!(target_os = "macos")) { continue }
            let y = (22 + 24 * n) * 2;
            let dark: Vec<usize> = (0..800).filter(|x| (y - 22..y + 2).any(|y| i.rgba[(y * 800 + x) * 4] < 128)).collect();
            let (from, to) = (dark[0] as f32 / 2.0, dark[dark.len() - 1] as f32 / 2.0);
            assert!((from - 20.0).abs() < 4.0 && (to - 20.0 - width(t, 13.0, false)).abs() < 4.0, "{t}: {from} to {to}, {}", width(t, 13.0, false));
        }
    }
    /// The first page of the papers is made last, by itself, and goes in front of the others.
    #[test]
    fn a_page_can_move_to_another_print() {
        let one = |t: &str| { let mut p = Print::default(); p.page(300.0, 100.0).text(20.0, 40.0, t, 12.0, false, BLACK, Side::Left); p };
        let (mut a, b) = (one("Sypialnia g\u{142}\u{f3}wna"), one("\u{41a}\u{443}\u{445}\u{43d}\u{44f} \u{141}\u{f3}d\u{17a}"));
        a.pages.splice(0..0, b.pages);
        a.pages[0].text(20.0, 80.0, "Pi\u{119}tro", 12.0, false, BLACK, Side::Left);
        let f = a.finish("Two");
        assert_eq!(String::from_utf8_lossy(&f).matches("/FontFile3").count(), 1, "one font for both");
        let w = c4_area_docs::pdf::words(&c4_area_docs::pdf::load(f).unwrap());
        assert!(w[0].contains("\u{41a}\u{443}\u{445}\u{43d}\u{44f} \u{141}\u{f3}d\u{17a}") && w[0].contains("Pi\u{119}tro") && w[1].contains("Sypialnia g\u{142}\u{f3}wna"), "{w:?}");
    }
    #[test]
    fn a_page_in_a_western_language_is_as_small_as_ever() {
        let mut p = Print::default();
        p.page(400.0, 300.0).text(20.0, 40.0, "K\u{fc}che \u{2013} Entr\u{e9}e \u{2026} \u{201c}21\u{b0}\u{201d} \u{20ac} \u{2192} ?", 12.0, true, BLACK, Side::Left);
        let b = p.finish("Stra\u{df}e");
        let text = String::from_utf8_lossy(&b).into_owned();
        assert!(!text.contains("/FontFile") && !text.contains("/F0") && text.contains("/Title (Stra") && b.len() < 1200, "{}", b.len());
    }
    #[test]
    fn a_line_ends_where_it_may() {
        // Japanese has no spaces: the line ends anywhere, but the next one does not begin with a full stop or a small letter.
        let v = wrap(&"\u{7167}\u{660e}\u{3092}\u{6d88}\u{3059}\u{3002}".repeat(6), 10.0, false, 61.0);
        // How many lines depends on the fonts of the computer.
        assert!(v.len() > 2 && v.iter().all(|l| !l.starts_with('\u{3002}')) && v.concat() == "\u{7167}\u{660e}\u{3092}\u{6d88}\u{3059}\u{3002}".repeat(6), "{v:?}");
        let v = wrap("\u{141}azienka g\u{142}\u{f3}wna, \u{15b}wiat\u{142}o przy lustrze", 10.0, false, 90.0);
        assert!(v.len() == 3 || v.len() == 2, "{v:?}");
        assert!(v.iter().all(|l| width(l, 10.0, false) <= 90.0));
        // An English sentence with Hebrew words is read as an English one in every line.
        let v = wrap("Turns the \u{5d0}\u{5d1}\u{5d2} \u{5d3}\u{5d4} lights on", 10.0, false, 50.0);
        assert!(v.len() > 1 && v.iter().any(|l| l.starts_with('\u{200e}')) && v.iter().all(|l| width(l, 10.0, false) <= 50.0), "{v:?}");
    }

    #[test]
    fn a_click_leads_to_another_page() {
        let mut p = Print::default();
        let g = p.page(400.0, 300.0);
        g.glyph("light", 100.0, 100.0, 80.0, [0.0, 0.0, 1.0]);
        g.glyph("light", 300.0, 100.0, 40.0, [0.0, 0.0, 1.0]);
        g.link([60.0, 60.0, 80.0, 80.0], "K1");
        g.link([0.0, 0.0, 9.0, 9.0], "nowhere");
        let pic = p.take(&Pixels { wide: 1, high: 1, rgba: vec![0, 0, 0, 255] }, false).unwrap();
        let g = p.page(200.0, 200.0);
        g.spot("K1", View::From(80.0));
        g.spot("K1", View::Page);
        g.show(pic, [0.0, 0.0, 200.0, 200.0], [50.0, 50.0, 100.0, 100.0], 10.0);
        let b = p.finish("Two pages");
        let text = String::from_utf8_lossy(&b).into_owned();
        // The second page is the object after the first one and what is drawn on it. The other link leads nowhere, and is not there.
        assert!(text.contains("/Rect [60.0 160.0 140.0 240.0] /Border [0 0 0] /Dest [8 0 R /FitH 126]") && text.matches("/Subtype /Link").count() == 1);
        // A symbol is in the file once, however often it is shown.
        assert_eq!(text.matches("/Subtype /Form").count(), 1);
        let s = c4_area_docs::sheet::Sheets::load(b).unwrap();
        let (a, i) = (s.artist().draw(0, 400, [0, 0, 400, 300]).unwrap(), s.artist().draw(1, 200, [0, 0, 200, 200]).unwrap());
        let at = |p: &Pixels, x: usize, y: usize| { let k = (y * p.wide + x) * 4; [p.rgba[k], p.rgba[k + 1], p.rgba[k + 2]] };
        assert_eq!((at(&a, 100, 90), at(&a, 300, 95), at(&a, 200, 100)), ([0, 0, 255], [0, 0, 255], [255; 3]));
        assert_eq!((at(&i, 100, 100), at(&i, 30, 100), at(&i, 51, 51)), ([0; 3], [255; 3], [255; 3]));
    }

    #[test]
    fn long_texts_go_on_the_next_line() {
        let v = wrap("Turn off the room Living Room, then Sconces to 20% over 2 seconds", 9.0, false, 120.0);
        assert!(v.len() == 3 && v.iter().all(|l| width(l, 9.0, false) <= 120.0), "{v:?}");
        assert!(wrap("averyveryverylongfilename_without_spaces.c4z", 9.0, true, 60.0).len() > 2);
        assert_eq!(wrap("Araknis AN-310-SW-24-POE", 8.8, false, 80.0), ["Araknis", "AN-310-SW-24-", "POE"]);
        assert_eq!(wrap("", 9.0, false, 60.0), [""]);
    }
}
