//! One font: which letters it has, how they stand beside each other, and what they look like.
use harfrust::font::glyph::outline::{DrawMemory, DrawOptions, PathElement};
use harfrust::{Buffer, Direction, Feature, Font, GlyphId, ShapeOptions, ShaperFont, Tag};
use read_fonts::TableProvider;

pub struct Face { /** For the file: letters, digits and dashes. */ pub name: String, /** The font has no bold of its own: the letters are drawn a little fatter. */ pub fat: bool, font: Font, own: bool }

impl Face {
    /// `None`: this is no font, or it says that it may not be put into a file.
    pub(crate) fn new(blob: harfrust::font::Blob, index: u32, vary: &[(Tag, f32)], fat: bool, own: bool, name: &str) -> Option<Face> {
        let mut font = Font::new(blob, index)?;
        if !free(font.tables().os2().ok().map(|t| t.fs_type())) { return None }
        if !vary.is_empty() { font = font.instance_builder().variations(vary.iter().copied()).build() }
        let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
        Some(Face { name: if name.is_empty() { "Font".into() } else { name }, fat, font, own })
    }
    fn id(&self, c: char) -> Option<GlyphId> { self.font.charmap().map_unicode(c).filter(|g| g.to_u32() != 0) }
    pub fn has(&self, c: char) -> bool { self.id(c).is_some() }
    /// It has the letter, and a drawing of it. Some fonts only have a small picture, as for a colored face.
    pub(crate) fn draws(&self, c: char) -> bool { self.id(c).is_some_and(|g| c.is_whitespace() || self.path(g.to_u32()).iter().any(|e| !matches!(e, PathElement::MoveTo { .. } | PathElement::Close))) }
    /// Like a typewriter: every letter is as wide as the others.
    pub(crate) fn even(&self) -> bool { matches!((self.id('i'), self.id('W')), (Some(a), Some(b)) if self.wide(a.to_u32()) == self.wide(b.to_u32())) }
    fn scale(&self) -> f32 { 1000.0 / self.font.units_per_em().max(1) as f32 }
    /// How far it is from this letter to the next one, in thousandths of the size.
    pub fn wide(&self, id: u32) -> f32 { self.font.glyph_metrics().h_advance(GlyphId::new(id)) * self.scale() }
    /// Its drawing, in thousandths of the size. Nothing for a space, and nothing for one that cannot be read.
    pub(crate) fn path(&self, id: u32) -> Vec<PathElement> {
        let mut v: Vec<PathElement> = vec![];
        let k = self.scale();
        let Some(g) = self.font.outline_glyphs().get(GlyphId::new(id)) else { return v };
        // A font can be broken in one place only: that letter is empty then, and the page is printed.
        if !matches!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.draw(&DrawOptions::new(), DrawMemory::default(), &mut v).is_ok())), Ok(true)) { return vec![] }
        for e in &mut v {
            match e {
                PathElement::MoveTo { x, y } | PathElement::LineTo { x, y } => { *x *= k; *y *= k }
                PathElement::QuadTo { cx0, cy0, x, y } => for n in [cx0, cy0, x, y] { *n *= k },
                PathElement::CurveTo { cx0, cy0, cx1, cy1, x, y } => for n in [cx0, cy0, cx1, cy1, x, y] { *n *= k },
                PathElement::Close => {}
            }
        }
        v
    }
    /// The letters of a piece from left to right as it is seen: joined in Arabic, with the signs over and under them in Thai.
    pub(crate) fn set(&self, text: &str, back: bool) -> Vec<crate::Put> {
        let mut b = Buffer::new();
        b.push_str(text);
        b.guess_segment_properties();
        b.set_direction(if back { Direction::RightToLeft } else { Direction::LeftToRight });
        // In a list of parts "2x4" stays a "2x4": no signs made out of several letters.
        let quiet: Vec<Feature> = if self.own { ["-calt", "-liga"].iter().filter_map(|f| f.parse().ok()).collect() } else { vec![] };
        if harfrust::shape(&ShaperFont::new(&self.font), &mut b, ShapeOptions::new().features(&quiet)).is_err() { return vec![] }
        let k = self.scale();
        let mut puts: Vec<(usize, crate::Put)> = b.glyph_infos().iter().zip(b.glyph_positions()).map(|(i, p)| (i.cluster as usize, crate::Put { id: i.glyph_id, text: String::new(), wide: p.x_advance as f32 * k, x: p.x_offset as f32 * k, y: p.y_offset as f32 * k })).collect();
        // Which letters stand for which part of the text.
        let mut from: Vec<usize> = puts.iter().map(|p| p.0).collect();
        from.sort_unstable();
        from.dedup();
        let mut i = 0;
        while i < puts.len() {
            let n = puts[i..].iter().take_while(|p| p.0 == puts[i].0).count();
            let at = puts[i].0;
            let end = from.iter().copied().find(|f| *f > at).unwrap_or(text.len());
            let says: Vec<char> = text.get(at..end).unwrap_or("").chars().collect();
            if says.len() == n { for (j, p) in puts[i..i + n].iter_mut().enumerate() { p.1.text = says[if back { n - 1 - j } else { j }].into() } }
            else { puts[i].1.text = says.into_iter().collect() }
            // A bracket is drawn the other way round here, and a reader goes by what it sees.
            if back { for p in &mut puts[i..i + n] { let mut c = p.1.text.chars(); if let (Some(one), None) = (c.next(), c.next()) { p.1.text = crate::turned(one).into() } } }
            i += n;
        }
        puts.into_iter().map(|p| p.1).collect()
    }
}
/// What a font says about going into a file (OS/2, fsType). 2: never. 0x100: only the whole font. 0x200: only its small
/// pictures. A font that says nothing is free. Bits 4 and 8 allow more than bit 2 forbids.
pub(crate) fn free(says: Option<u16>) -> bool { says.is_none_or(|s| s & 0x300 == 0 && (s & 2 == 0 || s & 0xc != 0)) }
