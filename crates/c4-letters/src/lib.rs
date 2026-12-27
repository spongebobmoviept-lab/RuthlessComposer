//! Letters for a printed page. Every PDF reader has Helvetica with the letters of Western Europe. For all others (Polish,
//! Greek, Cyrillic, Japanese, Chinese, Korean, Arabic, Hebrew, Thai, ...) a font has to go into the file, and only the
//! letters that are used: a whole Japanese font has 5 MB and more.
//!
//! Our own font comes first, then the fonts of this computer. Nothing is looked for before such a letter is printed. A font
//! that says it may not be put into a file is passed over, and a broken one never ends the program: the letter is a "?" then.
use find::Speaks;
use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use unicode_script::{Script, UnicodeScript};

mod cff;
mod face;
mod find;
pub use cff::embed;
pub use face::Face;

/// The text font of the program. The window has it from here too, so that it is in the program once.
pub static REGULAR: &[u8] = include_bytes!("../../../app/assets/fonts/Inter-Regular.ttf");
pub static SEMIBOLD: &[u8] = include_bytes!("../../../app/assets/fonts/Inter-SemiBold.ttf");

/// One letter in its place. Sizes are thousandths of the size of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Put { /** Its number in the font. */ pub id: u32, /** What it stands for, for searching and copying. */ pub text: String, /** How far it is to the next one. */ pub wide: f32, pub x: f32, pub y: f32 }
/// A piece of a line, from left to right as it is seen.
#[derive(Clone)]
pub enum Part { /** Helvetica has it all. */ Plain(String), Set(Arc<Face>, Vec<Put>) }

/// The line from left to right. `plain` says which letters Helvetica has; the same one every time.
pub fn line(text: &str, bold: bool, plain: fn(char) -> bool) -> Arc<Vec<Part>> {
    static KEPT: OnceLock<Mutex<HashMap<(String, bool, Speaks), Arc<Vec<Part>>>>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let speaks = find::speaks(text).or(HOUSE.get());
    let key = (text.to_string(), bold, speaks);
    if let Some(l) = open(kept).get(&key) { return l.clone() }
    let made = Arc::new(catch_unwind(AssertUnwindSafe(|| set(text, bold, plain, speaks, &mut open(book())))).unwrap_or_else(|_| vec![Part::Plain(text.chars().map(|c| if plain(c) { c } else { '?' }).collect())]));
    let mut k = open(kept);
    // A page is measured many times over with the same words; a long book must not fill the memory.
    if k.len() > 20_000 { k.clear() }
    k.insert(key, made.clone());
    made
}
thread_local! { static HOUSE: Cell<Speaks> = const { Cell::new(Speaks::Unsaid) }; }
/// Everything that is said in this house, before its pages are drawn (on this thread). A Japanese room can have a name that
/// could be Chinese too; the other names tell which one it is, and all of them come from one font.
pub fn house(text: &str) { HOUSE.set(find::speaks(text)) }
fn open<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn book() -> &'static Mutex<find::Book> { static BOOK: OnceLock<Mutex<find::Book>> = OnceLock::new(); BOOK.get_or_init(|| Mutex::new(find::Book::new(true))) }

/// Belongs to the letter before it: an accent, a sign that joins, a sign that picks a form.
pub fn joins(c: char) -> bool { matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}') || c.script() == Script::Inherited || unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::NSM }
/// Has no picture of its own.
fn hidden(c: char) -> bool { c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}') }
/// Which way a text is read: by its first letter. `None`: only numbers and signs.
fn back(text: &str) -> Option<bool> { match unicode_bidi::get_base_direction(text) { unicode_bidi::Direction::Rtl => Some(true), unicode_bidi::Direction::Ltr => Some(false), _ => None } }
/// A line of a longer text is read the way the text is, also when it begins with a word that goes the other way: a sign that
/// nobody sees in front of it says so.
pub fn as_in(text: &str, line: String) -> String {
    match (back(text), back(&line)) { (Some(a), b) if a != b.unwrap_or(false) => format!("{}{line}", if a { '\u{200f}' } else { '\u{200e}' }), _ => line }
}
fn common(c: char) -> bool { matches!(c.script(), Script::Common | Script::Inherited | Script::Unknown) }

#[derive(Clone)]
enum Pick { Plain, Font(Arc<Face>), /** Nobody has it. */ None }
fn same(a: &Pick, b: &Pick) -> bool { match (a, b) { (Pick::Font(a), Pick::Font(b)) => Arc::ptr_eq(a, b), (Pick::Font(_), _) | (_, Pick::Font(_)) => false, _ => true } }

fn set(text: &str, bold: bool, plain: fn(char) -> bool, speaks: Speaks, book: &mut find::Book) -> Vec<Part> {
    let own = book.own(bold);
    // One Polish letter: the whole line in our font, and not a word of two fonts. A line with Japanese in it keeps Helvetica
    // for what is Western.
    let ours = text.chars().any(|c| !plain(c) && (c.is_alphabetic() || joins(c)) && !hidden(c) && own.has(c));
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let bidi = unicode_bidi::BidiInfo::new(&clean, None);
    let mut out: Vec<Part> = vec![];
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for run in runs {
            let back = levels[run.start].is_rtl();
            let mut pieces = part(&clean[run], |c| back || !plain(c), |c, before| {
                if ours && own.has(c) { return Pick::Font(own.clone()) }
                if let (true, Some(Pick::Font(f))) = (joins(c), before) { if f.has(c) { return Pick::Font(f.clone()) } }
                if plain(c) { return Pick::Plain }
                if own.has(c) { return Pick::Font(own.clone()) }
                book.find(c, bold, speaks).map_or(Pick::None, Pick::Font)
            });
            if back { pieces.reverse() }
            for (pick, t) in pieces {
                match pick {
                    Pick::Font(f) => { let puts = f.set(&t, back); match out.last_mut() { Some(Part::Set(l, v)) if Arc::ptr_eq(l, &f) => v.extend(puts), _ => out.push(Part::Set(f, puts)) } }
                    _ => {
                        let t: String = if back { t.chars().rev().map(turned).collect() } else { t };
                        match out.last_mut() { Some(Part::Plain(s)) => s.push_str(&t), _ => out.push(Part::Plain(t)) }
                    }
                }
            }
        }
    }
    out
}
/// Pieces of one font and one script, in the order they are read.
fn part(run: &str, moves: impl Fn(char) -> bool, mut pick: impl FnMut(char, Option<&Pick>) -> Pick) -> Vec<(Pick, String)> {
    let mut all: Vec<(char, Pick)> = vec![];
    for c in run.chars() {
        // Without a picture it only matters to the font of the letter before it; elsewhere it would be a "?".
        if hidden(c) { if let Some((_, Pick::Font(f))) = all.last() { let f = f.clone(); all.push((c, Pick::Font(f))) } continue }
        let p = pick(c, all.last().map(|a| &a.1));
        all.push((c, p));
    }
    // A full stop of Japanese comes from the font of its sentence. From right to left a space or a bracket does too: that
    // font knows how it is turned.
    for i in 0..all.len() {
        if !common(all[i].0) || !moves(all[i].0) { continue }
        let near = all[..i].iter().rev().chain(&all[i + 1..]).find(|a| !common(a.0)).map(|a| a.1.clone());
        if let Some(Pick::Font(f)) = near { if f.draws(all[i].0) { all[i].1 = Pick::Font(f) } }
    }
    let mut out: Vec<(Pick, String, Option<Script>)> = vec![];
    for (c, p) in all {
        let s = (!common(c)).then(|| c.script());
        let c = if matches!(p, Pick::None) { '?' } else { c };
        match out.last_mut() {
            Some((l, t, was)) if same(l, &p) && (!matches!(p, Pick::Font(_)) || s.is_none() || was.is_none() || *was == s) => { t.push(c); *was = was.or(s) }
            _ => out.push((p, c.into(), s)),
        }
    }
    out.into_iter().map(|(p, t, _)| (p, t)).collect()
}
fn turned(c: char) -> char { match c { '(' => ')', ')' => '(', '[' => ']', ']' => '[', '{' => '}', '}' => '{', '<' => '>', '>' => '<', '\u{ab}' => '\u{bb}', '\u{bb}' => '\u{ab}', c => c } }

#[cfg(test)]
mod tests;
