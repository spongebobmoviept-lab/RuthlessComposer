//! Finding words in the document that is open. A long one is looked through in small steps, so that typing stays quick.
use c4_area_docs::search::Plain;
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long one frame may look.
const STEP: Duration = Duration::from_millis(3);

#[derive(Default)]
pub struct Find {
    pub text: String,
    asked: String,
    /// For every page or paragraph: not looked at yet, or the places where it was found.
    parts: Vec<Option<Vec<Range<usize>>>>,
    from: usize,
    /// Begin at this page and not at the one in view.
    start: Option<usize>,
    /// The one that is looked at: page, and which of that page.
    pub at: Option<(usize, usize)>,
    /// `at` is new: bring it into view.
    pub moved: bool,
}

impl Find {
    /// Look on, from the page in view to the end and then from the start. True: come back in the next frame.
    pub fn step<'a>(&mut self, pages: usize, in_view: usize, get: impl Fn(usize) -> Option<&'a Plain>) -> bool {
        if self.asked != self.text.trim() || self.parts.len() != pages {
            let from = self.start.take().unwrap_or(in_view).min(pages.saturating_sub(1));
            *self = Find { asked: self.text.trim().to_string(), text: std::mem::take(&mut self.text), parts: vec![None; pages], from, ..Default::default() };
        }
        if self.asked.is_empty() || pages == 0 { return false }
        let (t, mut more) = (Instant::now(), false);
        let order = |from: usize| (0..pages).map(move |i| (from + i) % pages);
        for n in order(self.from) {
            if self.parts[n].is_some() { continue }
            if t.elapsed() > STEP { more = true; break }
            if let Some(p) = get(n) { self.parts[n] = Some(p.find(&self.asked)) }
        }
        // The first one from here on, as soon as nothing before it is unknown.
        if self.at.is_none() {
            for n in order(self.from) {
                match &self.parts[n] { None => break, Some(h) if !h.is_empty() => { (self.at, self.moved) = (Some((n, 0)), true); break } _ => {} }
            }
        }
        more
    }
    pub fn is_on(&self) -> bool { !self.asked.is_empty() }
    /// Every page was looked at.
    pub fn done(&self) -> bool { self.parts.iter().all(Option::is_some) }
    pub fn total(&self) -> usize { self.parts.iter().flatten().map(Vec::len).sum() }
    /// "3" of "3 of 17".
    pub fn number(&self) -> usize { self.at.map_or(0, |(p, n)| self.parts[..p].iter().flatten().map(Vec::len).sum::<usize>() + n + 1) }
    /// All pages at once.
    pub fn parts(&self) -> &[Option<Vec<Range<usize>>>] { &self.parts }
    pub fn on(&self, page: usize) -> &[Range<usize>] { self.parts.get(page).and_then(Option::as_deref).unwrap_or_default() }
    /// The next one, or the one before. After the last comes the first.
    pub fn turn(&mut self, back: bool) {
        let (n, all) = (self.parts.len(), self.total());
        if all == 0 { return }
        let (p, i) = self.at.unwrap_or((self.from, 0));
        self.moved = true;
        self.at = if back && i > 0 { Some((p, i - 1)) } else if !back && i + 1 < self.on(p).len() { Some((p, i + 1)) } else {
            (1..=n).map(|s| if back { (p + n * 2 - s) % n } else { (p + s) % n }).find(|q| !self.on(*q).is_empty()).map(|q| (q, if back { self.on(q).len() - 1 } else { 0 }))
        };
    }
    /// The place of the one that is looked at.
    pub fn place(&self) -> Option<(usize, Range<usize>)> { let (p, n) = self.at?; Some((p, self.on(p).get(n)?.clone())) }
    /// Look for these words, from this page on.
    pub fn ask(&mut self, text: &str, page: usize) { *self = Find { text: text.into(), start: Some(page), ..Default::default() } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_here_on_and_around() {
        let pages: Vec<Plain> = ["reset it", "nothing", "Reset, then re-\nset", "no"].iter().map(|t| Plain::new(t)).collect();
        let mut f = Find { text: "reset ".into(), ..Default::default() };
        // The words of page 3 are not known yet: nothing is chosen before they are.
        assert!(!f.step(4, 1, |n| (n != 2).then(|| &pages[n])));
        assert_eq!((f.at, f.total(), f.done()), (None, 1, false));
        assert!(!f.step(4, 1, |n| Some(&pages[n])));
        assert_eq!((f.at, f.total(), f.number(), f.moved, f.done()), (Some((2, 0)), 3, 2, true, true));
        assert_eq!(f.place(), Some((2, 0..5)));
        for want in [(2, 1), (0, 0), (2, 0)] { f.turn(false); assert_eq!(f.at, Some(want)) }
        for want in [(0, 0), (2, 1)] { f.turn(true); assert_eq!(f.at, Some(want)) }
        f.text = "zebra".into();
        f.step(4, 0, |n| Some(&pages[n]));
        assert_eq!((f.at, f.total(), f.number()), (None, 0, 0));
        f.turn(false);
        f.ask("reset", 2);
        f.step(4, 0, |n| Some(&pages[n]));
        assert_eq!(f.at, Some((2, 0)));
        f.text.clear();
        assert!(!f.step(4, 0, |n| Some(&pages[n])) && !f.is_on());
        f.step(0, 0, |_| None);
    }
}
