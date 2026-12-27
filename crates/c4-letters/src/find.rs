//! Which font has a letter: ours, then what the system itself takes for this script, then every font there is.
use crate::face::Face;
use fontique::{Attributes, Collection, CollectionOptions, FallbackKey, FontStyle, FontWeight, FontWidth, GenericFamily, Language, Query, QueryFamily, QueryFont, QueryStatus, SourceCache, SourceCacheOptions};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use unicode_script::{Script, UnicodeScript};

/// Japanese, Chinese and Korean write many of the same signs a little differently. What else is in the line tells whose they are.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Speaks { Japanese, Korean, Unsaid }
pub(crate) fn speaks(text: &str) -> Speaks {
    let mut korean = false;
    for c in text.chars() { match c.script() { Script::Hiragana | Script::Katakana => return Speaks::Japanese, Script::Hangul => korean = true, _ => {} } }
    if korean { Speaks::Korean } else { Speaks::Unsaid }
}
impl Speaks { pub(crate) fn or(self, other: Speaks) -> Speaks { if self == Speaks::Unsaid { other } else { self } } }
/// Good ones by name, for a system that has no answer of its own.
const GOOD: [&str; 14] = ["Hiragino Sans", "Hiragino Sans GB", "Heiti SC", "Apple SD Gothic Neo", "Yu Gothic", "Meiryo", "Microsoft YaHei", "Microsoft JhengHei", "Malgun Gothic", "Noto Sans CJK JP", "Noto Sans CJK SC", "Segoe UI", "Arial Unicode MS", "Arial"];

struct System { all: Collection, read: SourceCache, here: Option<Language> }
pub(crate) struct Book {
    own: [Arc<Face>; 2],
    system: Option<System>,
    /// Not looked yet, or its fonts are so broken that they are left alone.
    ask: bool,
    fonts: HashMap<(u64, u32, bool), Option<Arc<Face>>>,
    /// What was taken for a script comes first the next time: a word is not made of three fonts.
    taken: HashMap<(Script, bool, Speaks), Vec<Arc<Face>>>,
    found: HashMap<(char, bool, Speaks), Option<Arc<Face>>>,
}

impl Book {
    pub(crate) fn new(ask: bool) -> Book {
        let own = |b: &'static [u8], n: &str| Arc::new(Face::new(b.into(), 0, &[], false, true, n).expect("our own font can be read"));
        Book { own: [own(crate::REGULAR, "Inter-Regular"), own(crate::SEMIBOLD, "Inter-SemiBold")], system: None, ask, fonts: HashMap::new(), taken: HashMap::new(), found: HashMap::new() }
    }
    pub(crate) fn own(&self, bold: bool) -> Arc<Face> { self.own[bold as usize].clone() }
    pub(crate) fn find(&mut self, c: char, bold: bool, speaks: Speaks) -> Option<Arc<Face>> {
        let key = (c, bold, speaks);
        if let Some(f) = self.found.get(&key) { return f.clone() }
        let script = match c.script() { Script::Hiragana | Script::Katakana => Script::Han, s => s };
        let before = self.taken.get(&(script, bold, speaks)).and_then(|v| v.iter().find(|f| f.draws(c)).cloned());
        let f = before.or_else(|| {
            // Icons have places without a letter of their own.
            if !self.ask || matches!(c, '\u{e000}'..='\u{f8ff}') || c.is_control() { return None }
            let f = catch_unwind(AssertUnwindSafe(|| self.look(c, script, bold, speaks))).unwrap_or_else(|_| { self.ask = false; self.system = None; None })?;
            self.taken.entry((script, bold, speaks)).or_default().push(f.clone());
            Some(f)
        });
        self.found.insert(key, f.clone());
        f
    }
    fn look(&mut self, c: char, script: Script, bold: bool, speaks: Speaks) -> Option<Arc<Face>> {
        let Book { system, fonts, .. } = self;
        let s = system.get_or_insert_with(|| System { all: Collection::new(CollectionOptions { shared: false, system_fonts: true }), read: SourceCache::new(SourceCacheOptions::default()), here: sys_locale::get_locale().and_then(|l| Language::parse(&l).ok()) });
        let wish = Attributes::new(FontWidth::NORMAL, FontStyle::Normal, if bold { FontWeight::BOLD } else { FontWeight::NORMAL });
        // A typewriter font only when there is no other.
        let spare = std::cell::RefCell::new(None);
        let mut face = |f: &QueryFont| {
            let a = fonts.entry((f.blob.id(), f.index, bold)).or_insert_with(|| take(f)).clone().filter(|a| a.draws(c))?;
            if a.even() { spare.borrow_mut().get_or_insert(a); None } else { Some(a) }
        };
        let mut first = |q: &mut Query<'_>| { q.set_attributes(wish); let mut got = None; q.matches_with(|f| { got = face(f); if got.is_some() { QueryStatus::Stop } else { QueryStatus::Continue } }); got };
        let known = |l: &str| Language::parse(l).ok();
        // Whose signs these are comes first, then what this computer speaks.
        let mut tongues: Vec<Option<Language>> = vec![];
        match speaks { Speaks::Japanese => tongues.push(known("ja")), Speaks::Korean => tongues.push(known("ko")), Speaks::Unsaid => {} }
        let han = script == Script::Han;
        // Signs that nobody claims are Chinese on a computer that speaks none of the three.
        if !han || s.here.is_some_and(|l| ["ja", "ko", "zh"].contains(&l.language())) { tongues.push(s.here) }
        if han || script == Script::Common { tongues.extend(["zh-CN", "ja", "zh-TW", "ko"].map(known)) }
        let asked = if common(script) { Script::Han } else if han && speaks == Speaks::Japanese { Script::Hiragana } else { script };
        // A sign that belongs to no script: the plain fonts of the system may have it. A letter goes to the font for its script.
        if common(script) {
            let mut q = s.all.query(&mut s.read);
            q.set_families([GenericFamily::SansSerif, GenericFamily::SystemUi, GenericFamily::Math].map(QueryFamily::Generic));
            if let Some(f) = first(&mut q) { return Some(f) }
        }
        let scripts = if asked == Script::Hiragana { vec![asked, Script::Han] } else { vec![asked] };
        for t in &tongues {
            // Linux answers "Chinese" with a Japanese font (fontconfig knows zh-cn, not zh-Hans). The common one there has a
            // name for each country.
            if han { if let Some(n) = t.as_ref().and_then(|t| match (t.language(), t.as_str()) { ("ja", _) => Some("Noto Sans CJK JP"), ("ko", _) => Some("Noto Sans CJK KR"), ("zh", "zh-TW" | "zh-HK" | "zh-Hant") => Some("Noto Sans CJK TC"), ("zh", _) => Some("Noto Sans CJK SC"), _ => None }) {
                let mut q = s.all.query(&mut s.read);
                q.set_families([QueryFamily::Named(n)]);
                if let Some(f) = first(&mut q) { return Some(f) }
            } }
            for a in &scripts {
                let Ok(a) = fontique::Script::parse(a.short_name()) else { continue };
                let mut q = s.all.query(&mut s.read);
                q.set_fallbacks(FallbackKey::new(a, t.as_ref()));
                if let Some(f) = first(&mut q) { return Some(f) }
            }
        }
        let mut q = s.all.query(&mut s.read);
        q.set_families([GenericFamily::SansSerif, GenericFamily::SystemUi].map(QueryFamily::Generic).into_iter().chain(GOOD.map(QueryFamily::Named)));
        if let Some(f) = first(&mut q) { return Some(f) }
        drop(q);
        if let Some(f) = spare.take() { return Some(f) }
        // The last resort: whoever has it. Not the fonts that only show that a letter is missing, and not the system's hidden ones.
        let mut names: Vec<String> = s.all.family_names().filter(|n| !n.starts_with('.') && !["last", "blank", "notdef", "fallback"].iter().any(|w| n.to_lowercase().contains(w))).map(str::to_string).collect();
        names.sort_unstable();
        names.sort_by_key(|n| !n.contains("Sans"));
        let found = names.iter().find_map(|n| { let mut q = s.all.query(&mut s.read); q.set_families([QueryFamily::Named(n)]); first(&mut q) });
        found.or_else(|| spare.take())
    }
}
fn common(s: Script) -> bool { matches!(s, Script::Common | Script::Inherited | Script::Unknown) }
fn take(f: &QueryFont) -> Option<Arc<Face>> {
    let (data, _) = f.blob.clone().into_raw_parts();
    let name = harfrust::Font::new(harfrust::font::Blob::from(data.clone()), f.index)?.names().get(read_fonts::types::NameId::POSTSCRIPT_NAME).and_then(|n| n.english_or_first()).map(|n| n.name().chars().collect::<String>()).unwrap_or_default();
    Face::new(harfrust::font::Blob::from(data), f.index, f.synthesis.variation_settings(), f.synthesis.embolden(), false, &name).map(Arc::new)
}
