//! A small writer of PDF files: letters, lines, boxes, circles, symbols and pictures, and places to click that lead to
//! another page. Sizes are in points, and `y` grows downwards, as on a screen.
use crate::glyphs::GLYPHS;
use c4_area_docs::sheet::Pixels;
use flate2::{write::ZlibEncoder, Compression};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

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
pub fn width(text: &str, size: f32, bold: bool) -> f32 { text.chars().map(|c| WIDE[bold as usize][(letter(c).1 - 32) as usize] as f32).sum::<f32>() * size / 1000.0 }
/// The text on several lines, none wider than `wide`. A word that is too long is cut.
pub fn wrap(text: &str, size: f32, bold: bool, wide: f32) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for part in text.lines() {
        let mut now = String::new();
        for w in part.split_whitespace() {
            let next = if now.is_empty() { w.to_string() } else { format!("{now} {w}") };
            if width(&next, size, bold) <= wide { now = next; continue }
            if !now.is_empty() { out.push(std::mem::take(&mut now)) }
            // A long number of a model is parted behind a dash, and only then in the middle.
            for part in w.split_inclusive(['-', '/', '_']) {
                if width(&format!("{now}{part}"), size, bold) <= wide { now += part; continue }
                if !now.is_empty() && width(part, size, bold) <= wide { out.push(std::mem::replace(&mut now, part.into())); continue }
                for c in part.chars() { if width(&format!("{now}{c}"), size, bold) > wide && !now.is_empty() { out.push(std::mem::take(&mut now)) } now.push(c) }
            }
        }
        out.push(now);
    }
    if out.is_empty() { out.push(String::new()) }
    out
}

/// What somebody sees who is led to a place.
#[derive(Clone, Copy, PartialEq)]
pub enum View { /** The page as wide as the screen, from here down. */ From(f32), /** The whole page. */ Page, /** Only this part of it. */ Part([f32; 4]) }
/// One page while it is drawn. `spots`: places that somebody can be led to. `links`: what leads there.
pub struct Page { pub wide: f32, pub high: f32, fine: f32, draw: String, pictures: Vec<usize>, glyphs: Vec<usize>, spots: Vec<(String, View)>, links: Vec<([f32; 4], String)> }
#[derive(Default)]
pub struct Print { pub pages: Vec<Page>, pictures: Vec<(String, Vec<u8>)> }
/// A picture that is in the file: it can be shown more than once.
#[derive(Clone, Copy)]
pub struct Shown(usize);

impl Print {
    pub fn page(&mut self, wide: f32, high: f32) -> &mut Page { self.pages.push(Page { wide, high, fine: 1.0, draw: String::new(), pictures: vec![], glyphs: vec![], spots: vec![], links: vec![] }); self.pages.last_mut().expect("just added") }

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
            [b"<< /Title ".as_slice(), &string(title), b" /Producer (Composer) >>"].concat(),
        ];
        let mut spots: HashMap<&str, String> = HashMap::new();
        for (i, p) in self.pages.iter().enumerate() {
            for (k, v) in &p.spots {
                let how = match v { View::From(y) => format!("/FitH {:.0}", (p.high - y + 6.0).min(p.high)), View::Page => "/Fit".into(), View::Part([x, y, w, h]) => format!("/FitR {:.1} {:.1} {:.1} {:.1}", x.max(0.0), (p.high - y - h).max(0.0), (x + w).min(p.wide), (p.high - y).min(p.high)) };
                spots.entry(k.as_str()).or_insert_with(|| format!("[{} 0 R {how}]", first + 2 * i));
            }
        }
        let stream = |dict: &str, data: &[u8]| [format!("<< {dict} /Length {} >>\nstream\n", data.len()).as_bytes(), data, b"\nendstream"].concat();
        for (i, p) in self.pages.iter().enumerate() {
            let mut own: Vec<String> = p.pictures.iter().map(|k| format!("/P{k} {} 0 R", pics + k)).chain(p.glyphs.iter().filter_map(|g| Some(format!("/G{g} {} 0 R", glyphs + used.binary_search(g).ok()?)))).collect();
            own.sort();
            own.dedup();
            let own = if own.is_empty() { String::new() } else { format!(" /XObject << {} >>", own.join(" ")) };
            let links: Vec<String> = p.links.iter().filter_map(|([x, y, w, h], to)| { Some(format!("<< /Type /Annot /Subtype /Link /Rect [{x:.1} {:.1} {:.1} {:.1}] /Border [0 0 0] /Dest {} >>", p.high - y - h, x + w, p.high - y, spots.get(to.as_str())?)) }).collect();
            let links = if links.is_empty() { String::new() } else { format!(" /Annots [{}]", links.join(" ")) };
            o.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /R 3 0 R /B 4 0 R >>{own} >> /Contents {} 0 R{links} >>", p.wide, p.high, first + 2 * i + 1).into_bytes());
            o.push(stream("/Filter /FlateDecode", &pack(&latin(&p.draw))));
        }
        for g in used { o.push(stream("/Type /XObject /Subtype /Form /BBox [0 0 1000 1000] /Resources << >> /Filter /FlateDecode", &pack(format!("{} f", GLYPHS[g].1).as_bytes()))) }
        for (dict, data) in &self.pictures { o.push(stream(dict, data)) }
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
        let t: String = string(text).into_iter().map(char::from).collect();
        let _ = writeln!(self.draw, "BT /{} {size:.2} Tf {} rg {x:.2} {:.2} Td {t} Tj ET", if bold { "B" } else { "R" }, rgb(ink), self.up(y));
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
