//! Pages to look at: those of a PDF, or one picture. Any part of a page, at any size, as pixels.
//! The reader shows guides with it, the plans show blueprints with it, and an AI gets its pictures from here.
use crate::pdf::{self, Pdf};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::kurbo::Affine;
use hayro::vello_cpu::{color::palette::css::WHITE, Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{render_into, RenderCache, RenderSettings};
use image::{imageops, DynamicImage, ImageDecoder, ImageReader, RgbImage};

/// The files that can be shown, by their endings.
pub const ENDS: [&str; 9] = ["pdf", "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"];
/// A picture with more pixels than this is made smaller when it is opened.
const MOST: u64 = 60_000_000;
/// Pixels of a scan for one inch of paper. Only the percentages somebody reads depend on it.
const DPI: f32 = 150.0;

pub enum Sheets {
    /// With its quarter turns to the right.
    Pdf(Box<Pdf>, u8),
    Picture(RgbImage),
}

/// Red, green, blue and alpha, row by row. Always on white paper.
pub struct Pixels {
    pub wide: usize,
    pub high: usize,
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// As a JPEG file, for photographs.
    pub fn jpeg(&self, quality: u8) -> Option<Vec<u8>> {
        let rgb: Vec<u8> = self.rgba.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, self.wide as u32, self.high as u32, image::ExtendedColorType::Rgb8).ok()?;
        Some(out)
    }
    /// As a PNG file.
    pub fn png(self) -> Option<Vec<u8>> {
        let i = image::RgbaImage::from_raw(self.wide as u32, self.high as u32, self.rgba)?;
        let mut out = std::io::Cursor::new(vec![]);
        DynamicImage::from(i).into_rgb8().write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(out.into_inner())
    }
}

impl Sheets {
    /// The error is a sentence for a person.
    pub fn load(bytes: Vec<u8>) -> Result<Sheets, String> {
        // Some PDFs begin with a few other bytes.
        if bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%PDF-") || bytes.is_empty() {
            return pdf::load(bytes).map(|p| Sheets::Pdf(Box::new(p), 0));
        }
        let Ok(reader) = ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format() else { return Err("This file cannot be read.".into()) };
        if reader.format().is_none() {
            return Err("This is neither a PDF nor a picture. Save a drawing of a CAD program as a PDF first.".into());
        }
        let bad = |_| "This picture is damaged, or of a kind that cannot be shown here.".to_string();
        pdf::quiet(|| {
            let mut from = reader.into_decoder().map_err(bad)?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(2 << 30);
            from.set_limits(limits).map_err(|_| "This picture is too large.".to_string())?;
            // A photo of a plan lies as the phone was held.
            let turned = from.orientation().ok();
            let mut i = DynamicImage::from_decoder(from).map_err(bad)?;
            if let Some(t) = turned {
                i.apply_orientation(t)
            }
            let all = i.width() as u64 * i.height() as u64;
            if all == 0 {
                return Err("This picture is empty.".into());
            }
            if all > MOST {
                let k = (MOST as f64 / all as f64).sqrt();
                i = i.thumbnail((i.width() as f64 * k) as u32, (i.height() as f64 * k) as u32);
            }
            Ok(Sheets::Picture(on_paper(i)))
        })
        .unwrap_or_else(|| Err("This picture is damaged.".into()))
    }
    /// All pages turned to the right by so many degrees: a scan often lies on its side.
    pub fn turned(self, degrees: i64) -> Sheets {
        let n = degrees.div_euclid(90).rem_euclid(4) as u8;
        match self {
            Sheets::Pdf(p, m) => Sheets::Pdf(p, (m + n) % 4),
            Sheets::Picture(i) => Sheets::Picture(match n { 1 => imageops::rotate90(&i), 2 => imageops::rotate180(&i), 3 => imageops::rotate270(&i), _ => i }),
        }
    }
    pub fn pdf(&self) -> Option<&Pdf> {
        match self {
            Sheets::Pdf(p, _) => Some(p),
            Sheets::Picture(_) => None,
        }
    }
    /// The size of every page in points, 72 to an inch.
    pub fn sizes(&self) -> Vec<(f32, f32)> {
        let some = |v: f32| v.clamp(1.0, 20_000.0);
        match self {
            Sheets::Pdf(p, turn) => p.pages().iter().map(|p| { let (w, h) = p.render_dimensions(); if turn % 2 == 1 { (some(h), some(w)) } else { (some(w), some(h)) } }).collect(),
            Sheets::Picture(i) => vec![(some(i.width() as f32 * 72.0 / DPI), some(i.height() as f32 * 72.0 / DPI))],
        }
    }
    pub fn artist(&self) -> Artist<'_> {
        Artist { of: self, cache: RenderCache::new(), drawn: 0 }
    }
}
/// What was see-through becomes white.
fn on_paper(i: DynamicImage) -> RgbImage {
    if !i.color().has_alpha() {
        return i.into_rgb8();
    }
    let i = i.into_rgba8();
    let (w, h) = i.dimensions();
    let px = i.pixels().flat_map(|p| { let a = p[3] as u32; [p[0], p[1], p[2]].map(|c| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8) }).collect();
    RgbImage::from_raw(w, h, px).unwrap_or_default()
}

/// How high a page is when it is so wide.
pub fn high(wide: u32, size: (f32, f32)) -> u32 {
    ((wide as f64 * size.1 as f64 / size.0.max(1.0) as f64).round() as u32).max(1)
}

/// Draws one page after the other without reading the fonts again.
pub struct Artist<'a> {
    of: &'a Sheets,
    cache: RenderCache<'a>,
    drawn: usize,
}
impl Artist<'_> {
    /// A part of a page that is `wide` pixels across: left, top, right and bottom in those pixels.
    /// Nothing comes back when the page cannot be drawn.
    pub fn draw(&mut self, page: usize, wide: u32, part: [u32; 4]) -> Option<Pixels> {
        // Every letter shape ever drawn is kept in there: start over before that gets big.
        self.drawn += 1;
        if self.drawn % 80 == 0 {
            self.cache = RenderCache::new()
        }
        let out = pdf::quiet(|| self.now(page, wide, part)).flatten();
        if out.is_none() {
            self.cache = RenderCache::new()
        }
        out
    }
    /// A whole page.
    pub fn page(&mut self, page: usize, wide: u32) -> Option<Pixels> {
        let size = *self.of.sizes().get(page)?;
        self.draw(page, wide, [0, 0, wide, high(wide, size)])
    }
    fn now(&self, page: usize, wide: u32, part: [u32; 4]) -> Option<Pixels> { self.with(page, wide, part, (false, false)) }
    /// `store`: letter shapes are drawn once and used again, moved to whole pixels. `hint`: their lines are pulled to whole pixels.
    /// Both are off for a page: the library cuts the top row off letters that were pulled, and moved ones stand wrong. Without
    /// them a page takes up to twice as long to draw, and every letter is as in a large drawing (`small_letters_are_whole`).
    fn with(&self, page: usize, wide: u32, [x0, y0, x1, y1]: [u32; 4], (store, hint): (bool, bool)) -> Option<Pixels> {
        let (w, h) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
        match self.of {
            Sheets::Picture(i) => {
                let k = i.width() as f64 / wide.max(1) as f64;
                Some(Pixels { wide: w as usize, high: h as usize, rgba: sample(i, [x0 as f64 * k, y0 as f64 * k], k, w as usize, h as usize) })
            }
            Sheets::Pdf(p, turn) => {
                let k = wide as f64 / self.of.sizes().get(page)?.0 as f64;
                let page = p.pages().get(page)?;
                let (pw, ph) = page.render_dimensions();
                let (pw, ph) = (pw as f64, ph as f64);
                // To the right, and back into view.
                let turn = match turn { 1 => Affine::new([0.0, 1.0, -1.0, 0.0, ph, 0.0]), 2 => Affine::new([-1.0, 0.0, 0.0, -1.0, pw, ph]), 3 => Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, pw]), _ => Affine::IDENTITY };
                let mut c = RenderContext::new(u16::try_from(w).ok()?, u16::try_from(h).ok()?);
                let t = Affine::translate((-(x0 as f64), -(y0 as f64))) * Affine::scale(k) * turn * page.initial_transform(true).to_kurbo();
                render_into(page, &self.cache, &InterpreterSettings::default(), &RenderSettings { glyph_caching: store, hinting: hint, ..Default::default() }, &mut c, t);
                c.flush();
                let mut px = Pixmap::new(w as u16, h as u16);
                c.render_with(&mut px, &mut Resources::default(), RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() });
                Some(Pixels { wide: w as usize, high: h as usize, rgba: px.data_as_u8_slice().to_vec() })
            }
        }
    }
}

/// Which pixels of a row make one new pixel, and how much of each.
fn shares(from: f64, k: f64, n: usize, all: usize) -> Vec<(usize, Vec<f32>)> {
    (0..n)
        .map(|i| {
            // Smaller: everything the new pixel covers. Larger: from one to the next.
            let (a, b) = (from + i as f64 * k, from + (i + 1) as f64 * k);
            let (a, b) = if k >= 1.0 { (a, b) } else { let m = (a + b) / 2.0; (m - 0.5, m + 0.5) };
            let first = a.floor().max(0.0) as usize;
            let first = first.min(all - 1);
            let last = (b.ceil() as i64 - 1).clamp(first as i64, all as i64 - 1) as usize;
            let mut v: Vec<f32> = (first..=last).map(|p| ((b.min(p as f64 + 1.0) - a.max(p as f64)).max(0.0)) as f32).collect();
            let sum: f32 = v.iter().sum();
            if sum > 0.0 { v.iter_mut().for_each(|x| *x /= sum) } else { v = vec![1.0] }
            (first, v)
        })
        .collect()
}
/// A piece of a picture in another size. `k`: so many of its pixels for one new one.
fn sample(i: &RgbImage, from: [f64; 2], k: f64, w: usize, h: usize) -> Vec<u8> {
    let (sw, sh) = (i.width() as usize, i.height() as usize);
    let (across, down) = (shares(from[0], k, w, sw), shares(from[1], k, h, sh));
    let src = i.as_raw();
    let mut out = vec![255u8; w * h * 4];
    // Rows that are already as wide as asked for, by their number: two new rows often need the same one.
    let mut kept: std::collections::VecDeque<(usize, Vec<f32>)> = Default::default();
    for (y, (first, part)) in down.iter().enumerate() {
        while kept.front().is_some_and(|r| r.0 < *first) {
            kept.pop_front();
        }
        for n in *first..first + part.len() {
            if kept.iter().any(|r| r.0 == n) {
                continue;
            }
            let row = &src[n * sw * 3..(n + 1) * sw * 3];
            let mut line = vec![0f32; w * 3];
            for (x, (at, part)) in across.iter().enumerate() {
                let mut s = [0f32; 3];
                for (j, f) in part.iter().enumerate() {
                    let p = (at + j) * 3;
                    s[0] += row[p] as f32 * f;
                    s[1] += row[p + 1] as f32 * f;
                    s[2] += row[p + 2] as f32 * f;
                }
                line[x * 3..x * 3 + 3].copy_from_slice(&s);
            }
            kept.push_back((n, line));
        }
        let mut sum = vec![0f32; w * 3];
        for (j, f) in part.iter().enumerate() {
            if let Some(r) = kept.iter().find(|r| r.0 == first + j) {
                sum.iter_mut().zip(&r.1).for_each(|(s, v)| *s += v * f)
            }
        }
        for (x, p) in out[y * w * 4..(y + 1) * w * 4].chunks_exact_mut(4).enumerate() {
            for c in 0..3 {
                p[c] = (sum[x * 3 + c] + 0.5) as u8
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, Rgba, RgbaImage};

    fn png(i: DynamicImage) -> Vec<u8> {
        let mut b = std::io::Cursor::new(vec![]);
        i.write_to(&mut b, image::ImageFormat::Png).unwrap();
        b.into_inner()
    }
    fn at(p: &Pixels, x: usize, y: usize) -> [u8; 3] {
        let n = (y * p.wide + x) * 4;
        [p.rgba[n], p.rgba[n + 1], p.rgba[n + 2]]
    }

    #[test]
    fn a_picture_is_a_page_like_any_other() {
        // Left half red, right half blue, 300 by 150: two inches by one.
        let i = RgbImage::from_fn(300, 150, |x, _| if x < 150 { Rgb([200, 0, 0]) } else { Rgb([0, 0, 200]) });
        let s = Sheets::load(png(i.into())).unwrap();
        assert_eq!(s.sizes(), [(144.0, 72.0)]);
        let mut a = s.artist();
        for wide in [300, 90, 1200] {
            let p = a.page(0, wide).unwrap();
            assert_eq!((p.wide, p.high), (wide as usize, wide as usize / 2));
            assert_eq!((at(&p, 1, 1), at(&p, p.wide - 2, p.high - 2)), ([200, 0, 0], [0, 0, 200]), "{wide}");
        }
        // Two pieces beside each other are the same as the whole.
        let whole = a.page(0, 700).unwrap();
        let (l, r) = (a.draw(0, 700, [0, 0, 350, 350]).unwrap(), a.draw(0, 700, [350, 0, 700, 350]).unwrap());
        assert!((0..350).all(|x| at(&l, x, 40) == at(&whole, x, 40) && at(&r, x, 40) == at(&whole, x + 350, 40)));
    }

    /// A page with the same words at many heights, so that the letters fall between the pixels in every way.
    fn words() -> Vec<u8> {
        let lines: String = (0..60).map(|i| format!("BT /F 9 Tf 20 {:.2} Td (Light Thermostat Control4 4Sight Notes little) Tj ET\n", 780.0 - i as f32 * 12.13)).collect();
        let parts = ["<< /Type /Catalog /Pages 2 0 R >>".to_string(), "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 800] /Contents 4 0 R /Resources << /Font << /F 5 0 R >> >> >>".into(), format!("<< /Length {} >>\nstream\n{lines}endstream", lines.len()), "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into()];
        let (mut out, mut at) = ("%PDF-1.4\n".to_string(), vec![]);
        for (i, p) in parts.iter().enumerate() { at.push(out.len()); out += &format!("{} 0 obj\n{p}\nendobj\n", i + 1) }
        let x = out.len();
        out += &format!("xref\n0 6\n0000000000 65535 f \n{}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", at.iter().map(|a| format!("{a:010} 00000 n \n")).collect::<String>());
        out.into_bytes()
    }
    /// How far the worst pixel is from the same page drawn four times as large and put together again, and how many are far off.
    fn off(p: &Pixels, large: &Pixels) -> (i32, usize) {
        let n = large.wide / p.wide;
        let all: Vec<i32> = (0..p.wide * p.high).map(|i| {
            let (x, y) = (i % p.wide * n, i / p.wide * n);
            let sum: usize = (0..n * n).map(|j| large.rgba[((y + j / n) * large.wide + x + j % n) * 4] as usize).sum();
            (p.rgba[i * 4] as i32 - (sum / (n * n)) as i32).abs()
        }).collect();
        (*all.iter().max().unwrap(), all.iter().filter(|d| **d > 70).count())
    }
    #[test]
    fn small_letters_are_whole() {
        let s = Sheets::load(words()).unwrap();
        let a = s.artist();
        for wide in [200, 300, 620] {
            let part = [0, 0, wide, high(wide, (300.0, 800.0))];
            let large = a.with(0, wide * 4, part.map(|v| v * 4), (false, false)).unwrap();
            let (stored, now) = (off(&a.with(0, wide, part, (true, true)).unwrap(), &large), off(&a.now(0, wide, part).unwrap(), &large));
            assert!(now.1 < 100 && stored.1 > 3000, "{wide} wide: {now:?}, with the store {stored:?}");
        }
        // Two pieces are the same as the whole, small as well.
        let (all, right) = (a.now(0, 201, [0, 0, 201, 536]).unwrap(), a.now(0, 201, [77, 31, 201, 90]).unwrap());
        assert!((0..124).all(|x| (0..59).all(|y| at(&right, x, y) == at(&all, x + 77, y + 31))));
    }

    #[test]
    fn what_is_see_through_is_white_and_what_is_no_picture_says_so() {
        let i = RgbaImage::from_fn(10, 10, |x, _| Rgba([0, 0, 0, if x < 5 { 0 } else { 255 }]));
        let s = Sheets::load(png(i.into())).unwrap();
        let p = s.artist().page(0, 10).unwrap();
        assert_eq!((at(&p, 1, 5), at(&p, 8, 5)), ([255; 3], [0; 3]));
        assert!(Sheets::load(b"AC1032 a drawing of a CAD program".to_vec()).err().unwrap().contains("as a PDF"));
        assert!(Sheets::load(b"%PDF-1.4".to_vec()).err().unwrap().contains("damaged"));
        let half = &png(RgbImage::new(200, 200).into())[..120];
        assert!(Sheets::load(half.to_vec()).err().unwrap().contains("damaged"));
    }

    #[test]
    fn a_page_of_a_pdf_in_pieces() {
        let s = Sheets::load(crate::sample::pdf(&[&["Example"], &["Two"]])).unwrap();
        assert_eq!(s.sizes().len(), 2);
        let mut a = s.artist();
        let p = a.page(1, 612).unwrap();
        // The blue box of the sample: from 72, 90 up, 160 by 60.
        assert!(at(&p, 100, 792 - 120)[2] > 180 && at(&p, 100, 792 - 60) == [255; 3]);
        assert!(a.page(7, 100).is_none());
        // On its side: what was at the left is above, what was below is at the left.
        let s = Sheets::load(crate::sample::pdf(&[&["Example"]])).unwrap().turned(90);
        assert_eq!(s.sizes(), [(792.0, 612.0)]);
        let p = s.artist().page(0, 792).unwrap();
        assert!(at(&p, 120, 100)[2] > 180 && at(&p, 60, 100) == [255; 3], "{:?}", at(&p, 120, 100));
        let p = s.turned(180).artist().page(0, 792).map(|p| at(&p, 792 - 120, 612 - 100)).unwrap();
        assert!(p[2] > 180);
        let i = RgbImage::from_fn(300, 150, |x, _| if x < 150 { Rgb([200, 0, 0]) } else { Rgb([0, 0, 200]) });
        let p = Sheets::load(png(i.into())).unwrap().turned(90).artist().page(0, 150).map(|p| (p.high, at(&p, 75, 10))).unwrap();
        assert_eq!(p, (300, [200, 0, 0]));
    }
}
