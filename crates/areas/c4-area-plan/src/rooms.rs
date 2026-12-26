//! The rooms that a floor plan shows, found without an AI. A PDF says its words and where they stand, so the names of the
//! rooms are known at once. Around each name lies the box whose sides are walls: a wall is two long lines a hand apart, or
//! one thick one, and furniture is neither. How large such a room usually is, or what stands below its name (24'-0" x 20'-0"),
//! decides between a wall and a table. It is a first guess: a person moves the corners that are wrong.

use crate::blueprint::{Area, Spot};
use c4_area_docs::pdf::{Eyes, PageText};
use c4_area_docs::sheet::{Pixels, Sheets};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// A room on a drawing. Places are parts of the page, from the upper left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// "Great Room", the way a person writes it.
    pub name: String,
    pub area: Area,
    /// Where its name stands.
    pub at: Spot,
    /// How well its sides lie on walls: from 2 on it is most likely right.
    pub sure: f64,
}

// ------------------------------------------------------------------ names

/// The words that make a name the name of a room: what it is, all the ways it is written, and how large it usually is in
/// square feet. The first way is the word itself.
const KINDS: &[(&[&str], f64, f64)] = &[
    (&["bedroom", "bed", "br", "bdrm", "bdr", "bedrm", "bunk", "nursery", "suite"], 95.0, 300.0),
    (&["bath", "bathroom", "ba", "bth", "ensuite", "en-suite"], 32.0, 130.0), (&["powder", "pdr", "pwdr"], 16.0, 55.0),
    (&["closet", "cl", "clo", "clos", "closets", "wardrobe"], 5.0, 110.0), (&["wic", "w.i.c", "wi.c"], 22.0, 170.0),
    (&["linen"], 4.0, 40.0), (&["pantry"], 8.0, 110.0), (&["storage", "stor"], 8.0, 250.0), (&["rack"], 8.0, 110.0), (&["mechanical", "mech"], 12.0, 200.0), (&["utility", "util"], 20.0, 200.0),
    (&["great"], 180.0, 800.0), (&["living", "liv", "lr"], 150.0, 700.0), (&["family", "fam"], 150.0, 700.0), (&["media"], 120.0, 600.0), (&["theater", "theatre", "cinema"], 120.0, 600.0), (&["game", "games"], 150.0, 700.0),
    (&["rec", "recreation"], 150.0, 900.0), (&["bonus"], 120.0, 700.0), (&["playroom", "play"], 100.0, 500.0), (&["gym", "exercise", "fitness"], 90.0, 500.0), (&["lounge"], 100.0, 500.0),
    (&["kitchen", "kit"], 80.0, 380.0), (&["scullery"], 40.0, 160.0), (&["dining", "din"], 90.0, 320.0), (&["nook"], 45.0, 170.0), (&["breakfast"], 45.0, 170.0), (&["bar"], 20.0, 200.0), (&["wine"], 15.0, 200.0),
    (&["garage", "gar"], 190.0, 1200.0), (&["carport"], 190.0, 900.0), (&["shop", "workshop"], 90.0, 800.0), (&["laundry", "ldry", "lndry", "laun"], 22.0, 140.0), (&["mudroom", "mud"], 25.0, 160.0),
    (&["entry", "foyer", "entrance", "entryway", "vestibule"], 25.0, 330.0), (&["hall", "hallway", "corridor"], 18.0, 260.0), (&["landing"], 18.0, 260.0), (&["gallery"], 40.0, 400.0), (&["lobby"], 40.0, 600.0), (&["stairs", "stair"], 25.0, 140.0),
    (&["office"], 70.0, 340.0), (&["den"], 70.0, 300.0), (&["study"], 70.0, 300.0), (&["library"], 80.0, 380.0), (&["sitting"], 70.0, 300.0), (&["loft"], 80.0, 500.0), (&["sunroom"], 80.0, 400.0),
    (&["stoop"], 12.0, 90.0), (&["porch"], 25.0, 700.0), (&["patio"], 40.0, 1200.0), (&["deck"], 40.0, 1200.0), (&["terrace"], 40.0, 1200.0), (&["lanai"], 80.0, 1200.0), (&["balcony"], 20.0, 400.0), (&["courtyard"], 80.0, 2000.0),
    (&["yard"], 80.0, 4000.0), (&["pool"], 150.0, 2500.0), (&["cabana"], 80.0, 600.0), (&["driveway"], 200.0, 4000.0), (&["sauna"], 16.0, 90.0), (&["spa"], 30.0, 300.0), (&["attic"], 100.0, 2500.0), (&["basement"], 200.0, 3000.0),
];
/// Words that may stand beside one of those. What is written after the `=` is what they mean.
const BESIDE: &[&str] = &[
    "primary", "master=primary", "mstr=primary", "main=primary", "owner's=primary", "owners=primary", "m=primary", "guest", "kids", "kid's=kids", "boys", "girls", "covered", "front", "rear", "back=rear", "side", "upper", "lower", "screened", "outdoor", "walk-in",
    "walkin=walk-in", "butler's", "butlers=butler's", "car", "2-car", "3-car", "two", "three", "his", "her", "hers=her", "half", "home", "formal", "junior", "jr=junior", "west", "east", "north", "south", "in-law", "sun", "wet", "steam", "tack", "craft", "sewing", "music",
    "room=", "rm=", "area=", "space=", "opt=", "optional=", "full=", "no=", "the=", "open=", "&=", "and=",
];
/// Of these a house has one: a second one on the same sheet is the same room drawn again.
const ONCE: &[&str] = &["kitchen", "great", "living", "family", "dining", "garage", "scullery", "laundry", "mudroom", "theater", "gym"];

/// One word of a name, as it is meant. None: such a word is not in the name of a room.
fn meant(word: &str) -> Option<String> {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    if w.is_empty() { return (word == "&").then(String::new) }
    if w.len() <= 2 && w.chars().all(|c| c.is_ascii_digit()) { return Some(w) }
    if let Some((all, ..)) = KINDS.iter().find(|k| k.0.contains(&w.as_str())) { return Some(all[0].into()) }
    BESIDE.iter().find_map(|b| { let (from, to) = b.split_once('=').unwrap_or((b, b)); (from == w).then(|| to.to_string()) })
}
fn kind(w: &str) -> Option<&'static (&'static [&'static str], f64, f64)> { KINDS.iter().find(|k| k.0[0] == w) }

/// A name as the words it means, to compare: "M. BATH" and "Primary Bathroom" are the same. None: it is not the name of a room.
pub fn sense(name: &str) -> Option<Vec<String>> {
    let mut v: Vec<String> = name.replace('#', " ").split_whitespace().map(meant).collect::<Option<_>>()?;
    v.retain(|w| !w.is_empty());
    // "GUEST ROOM", "KIDS": somebody sleeps there. "MUSIC ROOM" is just a room.
    if !v.iter().any(|w| kind(w).is_some()) {
        let has = |all: &[&str]| v.iter().any(|w| all.contains(&w.as_str()));
        let room = name.split_whitespace().any(|w| matches!(w.trim_end_matches('.').to_lowercase().as_str(), "room" | "rm"));
        if has(&["guest", "kids", "boys", "girls", "in-law"]) { v.push("bedroom".into()) } else if !(room && has(&["music", "craft", "sewing", "sun", "steam", "wet", "tack"])) { return None }
        v.sort();
        return Some(v);
    }
    // "MASTER SUITE" is the bedroom, a "WALK-IN CLOSET" is one thing.
    if let Some(i) = v.iter().position(|w| w == "walk-in") { v.remove(i); if let Some(c) = v.iter_mut().find(|w| *w == "closet") { *c = "wic".into() } else { v.push("wic".into()) } }
    v.sort();
    Some(v)
}
/// The way a person writes it: "GREAT ROOM" is "Great Room", "BR 2" is "Bedroom 2".
fn written(name: &str) -> String {
    let word = |w: &str| {
        let low = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if matches!(low.as_str(), "opt" | "optional") { return String::new() }
        if low == "wic" || low == "w.i.c" || low == "wi.c" { return "Walk-in Closet".into() }
        let short = |k: &(&[&str], f64, f64)| k.0.contains(&low.as_str()) && low != k.0[0] && (low.len() <= 4 && !["bed", "bunk", "play", "game"].contains(&low.as_str()) || low == "lndry" || low == "bedrm");
        let full = KINDS.iter().find(|k| short(k)).map(|k| k.0[0].to_string()).or_else(|| match low.as_str() { "mstr" | "m" => Some("primary".into()), "jr" => Some("junior".into()), "rm" => Some("room".into()), _ => None }).unwrap_or(low);
        full.split('-').map(|p| { let mut c = p.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }).collect::<Vec<_>>().join("-")
    };
    let s = name.replace('#', " ").split_whitespace().map(word).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    s.replace("Walk-In", "Walk-in")
}
/// Between how many square feet such a room usually has.
fn usual(sense: &[String]) -> (f64, f64) {
    let has = |w: &str| sense.iter().any(|x| x == w);
    if has("primary") && has("bedroom") { return (150.0, 480.0) }
    if has("primary") && has("bath") { return (55.0, 260.0) }
    if has("half") && has("bath") { return (16.0, 55.0) }
    // "LAUNDRY CLOSET", "HALL BATH": the smaller one is what it is.
    sense.iter().filter_map(|w| kind(w)).map(|k| (k.1, k.2)).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((30.0, 600.0))
}

/// A name on the drawing: what stands there, and where, in points of the page.
#[derive(Debug, Clone)]
struct Name { text: String, sense: Vec<String>, area: [f64; 4], /** What is written below it: feet across and down. */ feet: Option<(f64, f64)> }
impl Name { fn at(&self) -> [f64; 2] { [(self.area[0] + self.area[2]) / 2.0, (self.area[1] + self.area[3]) / 2.0] } fn high(&self) -> f64 { self.area[3] - self.area[1] } }

struct Word { text: String, area: [f64; 4] }
/// The words of the page, piece by piece: what stands together on a line. `turn`: quarter turns of the page to the right.
fn pieces(t: &PageText, turn: u8) -> Vec<Vec<Word>> {
    let (w, h) = (t.size.0 as f64, t.size.1 as f64);
    let place = |a: [f32; 4]| { let [l, t, r, b] = a.map(|v| v as f64); match turn { 1 => [h - b, l, h - t, r], 2 => [w - r, h - b, w - l, h - t], 3 => [t, w - r, b, w - l], _ => [l, t, r, b] } };
    let (mut out, mut last): (Vec<Vec<Word>>, usize) = (vec![vec![]], 0);
    for l in &t.letters {
        let (gap, text) = (t.text.get(last..l.from as usize).unwrap_or(""), t.text.get(l.from as usize..l.to as usize).unwrap_or(""));
        last = l.to as usize;
        if gap.contains(['\n', '\t']) { out.push(vec![]) }
        let a = place(l.area);
        let Some(p) = out.last_mut() else { continue };
        match p.last_mut().filter(|_| gap.is_empty()) {
            Some(w) => { w.text.push_str(text); w.area = around(w.area, a) }
            None => p.push(Word { text: text.into(), area: a }),
        }
    }
    out.retain(|p| !p.is_empty());
    out
}
fn around(a: [f64; 4], b: [f64; 4]) -> [f64; 4] { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] }

/// `12'-6 1/2"` as feet, and nothing else beside it.
fn length(text: &str) -> Option<f64> {
    let t = text.trim().replace(['’', '′', '‘'], "'").replace(['”', '″', '“'], "\"").replace("''", "\"");
    let (f, i) = t.split_once('\'')?;
    let f: f64 = f.trim().parse::<u32>().ok()?.into();
    let i = i.trim().trim_start_matches(['-', '–', ' ']).trim_end_matches(['"', '\'']).trim();
    let mut inches = 0.0;
    for w in i.split_whitespace() {
        inches += match w.split_once('/') { Some((a, b)) => a.parse::<u32>().ok()? as f64 / Some(b.parse::<u32>().ok()?).filter(|b| *b > 0)? as f64, None => w.parse::<u32>().ok()?.into() };
    }
    (inches < 12.0).then_some(f + inches / 12.0)
}
/// "24'-0\" x 20'-0\"" as feet.
fn feet(text: &str) -> Option<(f64, f64)> {
    let low = text.to_lowercase().replace('×', "x");
    let (a, b) = low.split_once('x')?;
    Some((length(a)?, length(b)?)).filter(|(a, b)| (2.0..90.0).contains(a) && (2.0..90.0).contains(b))
}
/// Points for a foot, from the measures on the drawing: two of them side by side on one line are as far from each other as
/// half of both together. Where there are few, a long one and a part of it count too: they begin or end at the same wall.
/// Three pairs must say the same.
fn measured(all: &[Vec<Word>]) -> Option<f64> {
    let m: Vec<(f64, [f64; 4])> = all.iter().filter_map(|p| Some((length(&p.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).filter(|f| *f >= 1.5)?, p.iter().map(|w| w.area).reduce(around)?))).collect();
    let mut votes: Vec<f64> = vec![];
    for flat in [true, false] {
        // Across first, then the ones that stand on their side.
        let (a, o) = if flat { (0, 1) } else { (1, 0) };
        let mut row: Vec<(f64, f64, f64, f64)> = m.iter().filter(|(_, r)| (r[2] - r[0] > r[3] - r[1]) == flat).map(|(f, r)| ((r[o] + r[o + 2]) / 2.0, (r[a] + r[a + 2]) / 2.0, *f, r[o + 2] - r[o])).collect();
        row.sort_by(|x, y| x.1.total_cmp(&y.1));
        let same = |x: &(f64, f64, f64, f64), y: &(f64, f64, f64, f64)| (y.0 - x.0).abs() < 0.35 * x.3.min(y.3);
        for (i, x) in row.iter().enumerate() {
            if let Some(y) = row[i + 1..].iter().find(|y| same(x, y)) { votes.push((y.1 - x.1) * 2.0 / (x.2 + y.2)) }
            if m.len() <= 14 { for y in row[i + 1..].iter().filter(|y| !same(x, y) && (y.2 - x.2).abs() >= 3.0) { votes.push((y.1 - x.1) * 2.0 / (y.2 - x.2).abs()) } }
        }
    }
    let near = |u: f64| votes.iter().copied().filter(move |v| (v / u - 1.0).abs() < 0.015);
    let best = votes.iter().copied().filter(|u| (3.0..90.0).contains(u)).max_by_key(|u| near(*u).count())?;
    let mut v: Vec<f64> = near(best).collect();
    v.sort_by(f64::total_cmp);
    (v.len() >= 3).then(|| v[v.len() / 2])
}
/// Points for a foot, as it is printed: 1/4" = 1'-0" is 18.
fn printed(all: &[Vec<Word>]) -> Option<f64> {
    let mut v: Vec<i64> = vec![];
    for p in all {
        let s: String = p.iter().map(|w| w.text.as_str()).collect::<String>().replace(['”', '″', '"'], "").replace(['’', '′'], "'");
        for (i, _) in s.match_indices("=1'") {
            let left: String = s[..i].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '/').collect::<String>().chars().rev().collect();
            if let Some((a, b)) = left.split_once('/').and_then(|(a, b)| Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?))) { if b > 0.0 && (4.0..=72.0).contains(&(72.0 * a / b)) { v.push((720.0 * a / b) as i64) } }
        }
    }
    v.iter().max_by_key(|x| v.iter().filter(|y| y == x).count()).map(|x| *x as f64 / 10.0)
}

/// The names of rooms on a page.
fn names(all: &[Vec<Word>]) -> Vec<Name> {
    let mut v: Vec<Name> = vec![];
    for p in all {
        if p.len() > 5 { continue }
        let text = p.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        let area = p.iter().map(|w| w.area).reduce(around).unwrap_or_default();
        // On a drawing they stand upright.
        if area[3] - area[1] > area[2] - area[0] { continue }
        if let Some(sense) = sense(&text) { v.push(Name { text, sense, area, feet: None }) }
    }
    // "PRIMARY" with "BEDROOM" below it is one name.
    let half: Vec<(String, [f64; 4])> = all.iter().filter(|p| p.len() <= 2).map(|p| (p.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), p.iter().map(|w| w.area).reduce(around).unwrap_or_default())).filter(|(t, _)| sense(t).is_none() && t.split_whitespace().all(|w| w.len() > 2 && meant(w).is_some_and(|m| !m.is_empty()) || w.eq_ignore_ascii_case("room"))).collect();
    let close = |a: &[f64; 4], b: &[f64; 4]| { let h = (a[3] - a[1]).max(b[3] - b[1]); b[1] - a[3] > -0.6 * h && b[1] - a[3] < 1.1 * h && ((a[0] + a[2]) - (b[0] + b[2])).abs() / 2.0 < 2.5 * h };
    for n in &mut v {
        if let Some((t, a)) = half.iter().find(|x| close(&x.1, &n.area)) { (n.text, n.area) = (format!("{t} {}", n.text), around(*a, n.area)) }
        else if let Some((t, a)) = half.iter().find(|x| close(&n.area, &x.1)) { (n.text, n.area) = (format!("{} {t}", n.text), around(*a, n.area)) }
        if let Some(s) = sense(&n.text) { n.sense = s }
    }
    // "ISLAND", "PANTRY" on a cabinet: what is written much smaller than the names of the rooms is none.
    let mut high: Vec<f64> = v.iter().filter(|n| usual(&n.sense).0 >= 32.0).map(|n| n.high() / n.text.len().div_ceil(40) as f64).collect();
    high.sort_by(f64::total_cmp);
    if let Some(h) = high.get(high.len() / 2).copied() { v.retain(|n| usual(&n.sense).0 >= 70.0 || n.high() > 0.72 * h) }
    // Names below each other are a table, and not a house.
    let below = |a: &Name, b: &Name| (a.area[0] - b.area[0]).abs() < 3.0 && b.area[1] > a.area[1] && b.area[1] - a.area[1] < 2.6 * a.high();
    let listed: Vec<bool> = v.iter().map(|n| { let (up, down) = (v.iter().any(|o| below(o, n)), v.iter().any(|o| below(n, o))); up && down || v.iter().any(|o| (below(o, n) || below(n, o)) && v.iter().any(|q| below(q, o)) && v.iter().any(|q| below(o, q))) }).collect();
    let mut listed = listed.into_iter();
    v.retain(|_| !listed.next().unwrap_or(false));
    // The size that is printed below a name.
    for p in all {
        let Some(f) = feet(&p.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")) else { continue };
        let a = p.iter().map(|w| w.area).reduce(around).unwrap_or_default();
        if let Some(n) = v.iter_mut().find(|n| a[1] - n.area[3] > -0.4 * n.high() && a[1] - n.area[3] < 2.5 * n.high() && ((a[0] + a[2]) / 2.0 - n.at()[0]).abs() < (n.area[2] - n.area[0]).max(4.0 * n.high())) { n.feet = Some(f) }
    }
    v
}

// ------------------------------------------------------------------ walls

/// One value for every pixel, row by row.
struct Map<T> { wide: usize, high: usize, v: Vec<T> }
impl<T: Copy + Default> Map<T> {
    fn new(wide: usize, high: usize) -> Self { Map { wide, high, v: vec![T::default(); wide * high] } }
    fn at(&self, x: usize, y: usize) -> T { self.v[y * self.wide + x] }
    /// Across becomes down.
    fn over(&self) -> Self {
        let mut o = Map::new(self.high, self.wide);
        for y in 0..self.high { for x in 0..self.wide { o.v[x * self.high + y] = self.v[y * self.wide + x] } }
        o
    }
}

/// Pixels in a row across that is at least so long. A gap of one pixel is none.
fn runs(m: &Map<bool>, least: usize) -> Map<bool> {
    let mut o = Map::new(m.wide, m.high);
    for y in 0..m.high {
        let row = &m.v[y * m.wide..(y + 1) * m.wide];
        let mut x = 0;
        while x < m.wide {
            if !row[x] { x += 1; continue }
            let from = x;
            let mut end = x;
            while x < m.wide && x <= end + 2 { if row[x] { end = x } x += 1 }
            if end + 1 - from >= least { for i in from..=end { o.v[y * m.wide + i] = row[i] } }
            x = end + 2;
        }
    }
    o
}

/// How much of a wall runs across at every pixel: 1 for a real one, a little for a single long line. `foot`: pixels.
fn walls(ink: &Map<bool>, foot: f64) -> Map<f32> {
    let px = |f: f64, least: f64| (f * foot).round().max(least) as usize;
    let (w, h) = (ink.wide, ink.high);
    let line = runs(ink, px(1.3, 6.0));
    // Another long line a wall's thickness above or below. Many lines close together are the hatch of a cabinet or of a floor.
    let (near, far) = (px(0.24, 2.0), px(0.8, 3.0));
    let mut pair: Map<bool> = Map::new(w, h);
    let mut lines: Vec<(usize, usize)> = vec![];
    for x in 0..w {
        lines.clear();
        for y in 0..h {
            if !line.at(x, y) { continue }
            match lines.last_mut() { Some(l) if l.1 + 1 == y => l.1 = y, _ => lines.push((y, y)) }
        }
        for (i, l) in lines.iter().enumerate() {
            let up = lines[..i].iter().rev().take_while(|o| l.0 - o.1 <= far);
            let down = lines[i + 1..].iter().take_while(|o| o.0 - l.1 <= far);
            if up.clone().count().max(down.clone().count()) > 4 { continue }
            if up.map(|o| l.1 - o.0).chain(down.map(|o| o.1 - l.0)).any(|d| d >= near) { for y in l.0..=l.1 { pair.v[y * w + x] = true } }
        }
    }
    // Ink that is thick itself. The letters of a stamp across the sheet are thicker than any wall.
    let (thick, fat) = (px(0.22, 3.0), px(1.7, 8.0));
    let mut solid: Map<bool> = Map::new(w, h);
    for x in 0..w {
        let mut from = None;
        for y in 0..=h {
            let on = y < h && ink.at(x, y);
            match (on, from) { (true, None) => from = Some(y), (false, Some(f)) => { if (thick..=fat).contains(&(y - f)) { for i in f..y { solid.v[i * w + x] = true } } from = None } _ => {} }
        }
    }
    let solid = runs(&solid, px(1.3, 6.0));
    let long = runs(ink, px(3.0, 12.0));
    let mut o = Map::new(w, h);
    for i in 0..w * h { o.v[i] = if line.v[i] && pair.v[i] || solid.v[i] { 1.0 } else if long.v[i] { 0.3 } else { 0.0 } }
    o
}

/// Sums that make the wall along any side, and within any box, a matter of one subtraction.
struct Sums { wide: usize, along: Vec<f32>, within: Vec<u32> }
impl Sums {
    fn new(m: &Map<f32>) -> Self {
        let (w, h) = (m.wide, m.high);
        let mut along = vec![0.0; (w + 1) * h];
        for y in 0..h {
            let mut s = 0.0;
            for x in 0..w {
                // A side may lie a pixel beside its wall.
                let up = if y > 0 { m.at(x, y - 1) } else { 0.0 };
                let down = if y + 1 < h { m.at(x, y + 1) } else { 0.0 };
                s += m.at(x, y).max(up).max(down);
                along[y * (w + 1) + x + 1] = s;
            }
        }
        let mut within = vec![0; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut s = 0;
            for x in 0..w { s += (m.at(x, y) >= 1.0) as u32; within[(y + 1) * (w + 1) + x + 1] = within[y * (w + 1) + x + 1] + s }
        }
        Sums { wide: w, along, within }
    }
    /// How much of the way from `l` to `r` in this row is wall.
    fn side(&self, y: usize, l: usize, r: usize) -> f64 { (self.along[y * (self.wide + 1) + r] - self.along[y * (self.wide + 1) + l]) as f64 / (r - l) as f64 }
    fn inside(&self, l: usize, t: usize, r: usize, b: usize) -> f64 { let at = |x: usize, y: usize| self.within[y * (self.wide + 1) + x] as f64; at(r, b) + at(l, t) - at(r, t) - at(l, b) }
}

// ------------------------------------------------------------------ boxes

/// One box around a name: its sides in pixels, and how good it is.
#[derive(Clone, Copy)]
struct Box4 { l: usize, t: usize, r: usize, b: usize, good: f64 }
impl Box4 {
    fn size(&self) -> f64 { ((self.r - self.l) * (self.b - self.t)) as f64 }
    fn shared(&self, o: &Box4) -> f64 { (self.r.min(o.r) as f64 - self.l.max(o.l) as f64).max(0.0) * (self.b.min(o.b) as f64 - self.t.max(o.t) as f64).max(0.0) }
}

/// Where a wall lies near a name, in one direction: the strongest ones. `band`: how much wall crosses the space before the name, step by step.
fn strongest(band: &[f32], least: f32) -> Vec<usize> {
    let top = |i: usize| band[i.saturating_sub(2)..(i + 3).min(band.len())].iter().copied().fold(0.0, f32::max);
    let mut v: Vec<usize> = (0..band.len()).filter(|i| band[*i] >= least && band[*i] >= top(*i)).collect();
    v.sort_by(|a, b| band[*b].total_cmp(&band[*a]));
    let mut out: Vec<usize> = vec![];
    for i in v { if out.iter().all(|o| o.abs_diff(i) > 2) { out.push(i) } if out.len() == 16 { break } }
    out
}

/// The best boxes for every name when a foot is so many pixels, and how good they are together. `ink`: across, and turned over.
fn boxes(all: &[Name], ink: &[Map<bool>; 2], k: f64, foot: f64) -> (Vec<Option<Box4>>, f64) {
    let flat = walls(&ink[0], foot);
    let tall = walls(&ink[1], foot);
    let (fs, ts) = (Sums::new(&flat), Sums::new(&tall));
    let (w, h) = (flat.wide, flat.high);
    let at: Vec<[f64; 2]> = all.iter().map(|n| n.at().map(|v| v * k)).collect();
    let (far, near) = (32.0 * foot, 5.0 * foot);
    let clip = |v: f64, top: usize| (v.max(0.0) as usize).min(top);
    // How much wall crosses the space beside the name, for every row (or column).
    let band = |m: &Map<f32>, from: usize, to: usize, a: usize, b: usize| -> Vec<f32> { (from..to).map(|y| m.v[y * m.wide + a..y * m.wide + b].iter().sum()).collect() };
    let mut best: Vec<Vec<Box4>> = vec![];
    for (i, n) in all.iter().enumerate() {
        let [x, y] = at[i];
        let least = foot as f32;
        let lines = |m: &Map<f32>, c: f64, o: f64| -> [Vec<usize>; 2] {
            let (a, b) = (clip(o - near, m.wide), clip(o + near, m.wide));
            let (lo, mid, mid2, hi) = (clip(c - far, m.high), clip(c - 2.0, m.high), clip(c + 3.0, m.high), clip(c + far, m.high));
            [strongest(&band(m, lo, mid.max(lo), a, b), least).into_iter().map(|v| v + lo).collect(), strongest(&band(m, mid2, hi.max(mid2), a, b), least).into_iter().map(|v| v + mid2).collect()]
        };
        let [mut top, mut low] = lines(&flat, y, x);
        let [mut left, mut right] = lines(&tall, x, y);
        // Rooms that are open to each other meet halfway between their names.
        for (j, [ox, oy]) in at.iter().copied().enumerate() {
            let (dx, dy) = (ox - x, oy - y);
            if i == j || dx.abs() > far || dy.abs() > far { continue }
            if dx.abs() > dy.abs() * 0.6 { if dx < 0.0 { &mut left } else { &mut right }.push(((ox + x) / 2.0) as usize) }
            if dy.abs() > dx.abs() * 0.6 { if dy < 0.0 { &mut top } else { &mut low }.push(((oy + y) / 2.0) as usize) }
        }
        let (small, large) = usual(&n.sense);
        let long = n.sense.iter().any(|s| ["hall", "porch", "stoop", "deck", "closet", "balcony", "stairs", "gallery"].contains(&s.as_str()));
        let edge = (0.35 * foot).max(2.0) as usize;
        let mut mine: Vec<Box4> = vec![];
        for &l in &left { for &r in &right {
            if r >= w || ((r - l) as f64) < 2.0 * foot { continue }
            for &t in &top { for &b in &low {
                if b >= h || ((b - t) as f64) < 2.0 * foot { continue }
                let (bw, bh) = ((r - l) as f64, (b - t) as f64);
                let sides = [ts.side(l, t, b), ts.side(r, t, b), fs.side(t, l, r), fs.side(b, l, r)];
                let mut good = sides.iter().map(|s| s.min(0.8)).sum::<f64>() + 0.7 * sides.iter().copied().fold(1.0, f64::min);
                if bw > 2.5 * edge as f64 && bh > 2.5 * edge as f64 { good -= 1.5 * (fs.inside(l + edge, t + edge, r - edge, b - edge) + ts.inside(t + edge, l + edge, b - edge, r - edge)) / 2.0 / (bw + bh) }
                let area = bw * bh / foot / foot;
                good -= (small / area).max(1.0).ln() + 0.9 * (area / large).max(1.0).ln() + 0.35 * ((bw / bh).max(bh / bw) - if long { 4.5 } else { 2.2 }).max(0.0);
                if let Some((a, b)) = n.feet { let (fw, fh) = (bw / foot, bh / foot); let off = |a: f64, b: f64| (fw / a).ln().abs() + (fh / b).ln().abs(); good -= 3.0 * (off(a, b).min(0.15 + off(b, a)) - 0.12).max(0.0) }
                // Somebody else's name in it: a closet is no harm, a room is.
                for (j, [ox, oy]) in at.iter().enumerate() { if i != j && (l as f64) < *ox && *ox < r as f64 && (t as f64) < *oy && *oy < b as f64 { good -= if usual(&all[j].sense).0 <= 22.0 && small > 22.0 { 0.25 } else { 1.0 } } }
                mine.push(Box4 { l, t, r, b, good });
            } }
        } }
        mine.sort_by(|a, b| b.good.total_cmp(&a.good));
        mine.truncate(3000);
        best.push(mine);
    }
    // The surest first; the others keep out of it.
    let mut out: Vec<Option<Box4>> = vec![None; all.len()];
    let mut sum = 0.0;
    loop {
        let mut pick: Option<(usize, Box4)> = None;
        for (i, mine) in best.iter().enumerate().filter(|(i, _)| out[*i].is_none()) {
            for c in mine {
                if pick.as_ref().is_some_and(|p| c.good <= p.1.good) { break }
                let good = c.good - out.iter().flatten().map(|d| 1.8 * c.shared(d) / c.size().min(d.size())).sum::<f64>();
                if pick.as_ref().is_none_or(|p| good > p.1.good) { pick = Some((i, Box4 { good, ..*c })) }
            }
        }
        let Some((i, c)) = pick else { break };
        sum += c.good;
        out[i] = Some(c);
    }
    (out, sum)
}

/// What is drawn, without the words: twice as fine a picture made smaller, so that no thin line gets lost. `light`: how light
/// ink may be. Colors are hatches, notes and stamps.
fn ink(p: &Pixels, words: &[Vec<Word>], k: f64, from: [f64; 2], light: i32) -> Map<bool> {
    let mut m = Map::new(p.wide / 2, p.high / 2);
    for y in 0..m.high * 2 {
        for (x, c) in p.rgba[y * p.wide * 4..][..m.wide * 8].chunks_exact(4).enumerate() {
            let (a, b) = (c[0].max(c[1]).max(c[2]) as i32, c[0].min(c[1]).min(c[2]) as i32);
            if a + b < 2 * light && a - b < 70 { m.v[y / 2 * m.wide + x / 2] = true }
        }
    }
    for w in words.iter().flatten().filter(|w| (w.area[3] - w.area[1]).min(w.area[2] - w.area[0]) < 30.0) {
        let at = |v: f64, from: f64| ((v - from) * k).max(0.0) as usize;
        let [l, t, r, b] = [at(w.area[0], from[0]), at(w.area[1], from[1]), at(w.area[2], from[0]), at(w.area[3], from[1])];
        for y in t..(b + 1).min(m.high) { for x in l..(r + 1).min(m.wide) { m.v[y * m.wide + x] = false } }
    }
    m
}

/// Where something is written on a page, as parts of it. Numbers alone do not count.
pub fn printed_on(all: &Sheets, page: usize, turn: u8) -> Vec<[f64; 4]> {
    let (Some(text), Some(size)) = (all.pdf().map(|p| Eyes::new(p).words(page)), all.sizes().get(page).copied()) else { return vec![] };
    let (w, h) = (size.0 as f64, size.1 as f64);
    pieces(&text, turn).iter().filter(|p| p.iter().flat_map(|w| w.text.chars()).filter(|c| c.is_alphabetic()).count() >= 3)
        .filter_map(|p| p.iter().map(|w| w.area).reduce(around)).map(|a| [a[0] / w, a[1] / h, a[2] / w, a[3] / h]).collect()
}

/// The rooms of one page. Nothing: it is a scan or a photo, whose words nobody has read.
pub fn find(all: &Sheets, page: usize, turn: u8) -> Vec<Found> {
    let Some(text) = all.pdf().map(|p| Eyes::new(p).words(page)) else { return vec![] };
    let words = pieces(&text, turn);
    let names = names(&words);
    let Some(size) = all.sizes().get(page).map(|s| (s.0 as f64, s.1 as f64)).filter(|_| !names.is_empty()) else { return vec![] };
    // The scale: as the measures on the drawing say it, or as it is printed (a sheet is often printed at half its size). Or
    // else the one with which the walls fit best, and most houses are drawn at 1/4" for a foot.
    let scales: Vec<(f64, f64)> = match (measured(&words), printed(&words)) { (Some(u), _) => vec![(u, 0.0)], (_, Some(u)) => vec![(u, 0.05), (u / 2.0, 0.0)], _ => vec![(18.0, 0.15), (9.0, 0.1), (13.5, 0.05), (6.75, 0.0), (4.5, 0.0), (27.0, 0.0)] };
    // Only the part with the house.
    let around = names.iter().map(|n| n.area).reduce(around).unwrap_or_default();
    let more = 34.0 * scales.iter().map(|s| s.0).fold(0.0, f64::max);
    let part = [(around[0] - more).max(0.0), (around[1] - more).max(0.0), (around[2] + more).min(size.0), (around[3] + more).min(size.1)];
    // Ten pixels or more for a foot are enough for a wall.
    let k = (1800.0 / (part[2] - part[0]).max(part[3] - part[1])).clamp(0.5, 2.5).max((12.0 / scales[0].0).min(1.5));
    let wide = (size.0 * k * 2.0).round();
    let k = wide / 2.0 / size.0;
    let edge = part.map(|v| (v * k * 2.0) as u32 / 2 * 2);
    let Some(p) = all.artist().draw(page, wide as u32, edge) else { return vec![] };
    let from = [edge[0] as f64 / 2.0 / k, edge[1] as f64 / 2.0 / k];
    let names: Vec<Name> = names.into_iter().map(|mut n| { n.area = [n.area[0] - from[0], n.area[1] - from[1], n.area[2] - from[0], n.area[3] - from[1]]; n }).collect();
    // Dark lines first. Where the house is drawn in gray, under the work of an electrician, those count as well.
    let look = |light: i32, scales: &[(f64, f64)]| {
        let flat = ink(&p, &words, k, from, light);
        let both = { let tall = flat.over(); [flat, tall] };
        let all: Vec<(f64, f64, Vec<Option<Box4>>)> = std::thread::scope(|t| {
            let (both, names) = (&both, &names);
            let run: Vec<_> = scales.iter().map(|&(s, more)| t.spawn(move || { let (found, sum) = boxes(names, both, k, s * k); (sum / names.len() as f64 + more, s, found) })).collect();
            run.into_iter().filter_map(|r| r.join().ok()).collect()
        });
        all.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))
    };
    if cfg!(test) && std::env::var("BLIND").is_ok() { for s in [27.0, 18.0, 13.5, 9.0, 6.75, 4.5] { println!("  at {s}: {:.2}", look(150, &[(s, 0.0)]).map_or(0.0, |l| l.0)) } }
    let Some(dark) = look(150, &scales) else { return vec![] };
    let (_, _, found) = match look(208, &[(dark.1, 0.0)]) { Some(gray) if gray.0 > dark.0 + 0.1 => gray, _ => dark };
    let mut out: Vec<(Vec<String>, Found)> = vec![];
    for (n, b) in names.iter().zip(found) {
        let Some(b) = b.filter(|b| b.good > 0.6) else { continue };
        let part = |x: f64, from: f64, whole: f64| ((x / k + from) / whole).clamp(0.0, 1.0);
        out.push((n.sense.clone(), Found { name: written(&n.text), area: [part(b.l as f64, from[0], size.0), part(b.t as f64, from[1], size.1), part(b.r as f64, from[0], size.0), part(b.b as f64, from[1], size.1)], at: [(n.at()[0] + from[0]) / size.0, (n.at()[1] + from[1]) / size.1], sure: b.good }));
    }
    out.sort_by(|a, b| b.1.sure.total_cmp(&a.1.sure));
    // The same room twice is another drawing on the same sheet. Two baths are two baths.
    let mut have: Vec<(Vec<String>, Found)> = vec![];
    for (s, mut f) in out {
        let same = have.iter().filter(|h| h.0 == s).count();
        if same > 0 { if s.iter().any(|w| ONCE.contains(&w.as_str()) || w == "primary" || w.parse::<u32>().is_ok()) { continue } f.name = format!("{} {}", f.name, same + 1) }
        have.push((s, f));
    }
    let mut v: Vec<Found> = have.into_iter().map(|h| h.1).collect();
    // From the top down, as somebody reads.
    v.sort_by(|a, b| ((a.area[1] * 8.0) as i64, a.area[0]).partial_cmp(&((b.area[1] * 8.0) as i64, b.area[0])).unwrap_or(std::cmp::Ordering::Equal));
    v
}

type Seen = HashMap<(PathBuf, usize, i64), Arc<Vec<Found>>>;
/// The same for a file, looked at once: it never changes under its name.
pub fn of(path: &Path, page: usize, turn: i64) -> Arc<Vec<Found>> {
    static SEEN: OnceLock<Mutex<Seen>> = OnceLock::new();
    let key = (path.to_path_buf(), page, turn.rem_euclid(360));
    let seen = SEEN.get_or_init(Default::default);
    if let Some(v) = seen.lock().ok().and_then(|s| s.get(&key).cloned()) { return v }
    let v = Arc::new(std::fs::read(path).ok().and_then(|b| Sheets::load(b).ok()).map(|s| find(&s.turned(turn), page, (turn.rem_euclid(360) / 90) as u8)).unwrap_or_default());
    if let Ok(mut s) = seen.lock() { s.insert(key, v.clone()); }
    v
}

/// Which room of the plan each one is. None: the plan does not have it.
pub fn known(found: &[Found], rooms: &[String]) -> Vec<Option<String>> {
    let said: Vec<Option<Vec<String>>> = rooms.iter().map(|r| sense(r)).collect();
    let mut out: Vec<Option<String>> = vec![None; found.len()];
    let free = |out: &[Option<String>], r: &str| !out.iter().flatten().any(|o| o == r);
    // The same words first, then the same meaning, then the only one that it can be: "Bedroom" for the "Guest Bedroom".
    for step in 0..3 {
        for (i, f) in found.iter().enumerate() {
            if out[i].is_some() { continue }
            let me = sense(&f.name).unwrap_or_default();
            let fits: Vec<&String> = rooms.iter().zip(&said).filter(|(r, s)| free(&out, r) && match step { 0 => r.eq_ignore_ascii_case(&f.name), 1 => s.as_ref() == Some(&me), _ => s.as_ref().is_some_and(|s| !me.is_empty() && (me.iter().all(|w| s.contains(w)) || s.iter().all(|w| me.contains(w)))) }).map(|x| x.0).collect();
            // As long as another name on the drawing could be the same room, nobody knows.
            let alone = step < 2 || fits.len() == 1 && found.iter().enumerate().filter(|(j, o)| *j != i && out[*j].is_none() && sense(&o.name).is_some_and(|o| me.iter().filter(|w| kind(w).is_some()).any(|w| o.contains(w)))).count() == 0;
            if let Some(r) = fits.first().filter(|_| alone) { out[i] = Some(r.to_string()) }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_same_however_it_is_written() {
        let same = |a: &str, b: &str| assert_eq!(sense(a), sense(b), "{a} and {b}");
        same("M. BATH", "Primary Bathroom");
        same("MASTER SUITE", "Main Bedroom");
        same("BR #2", "Bedroom 2");
        same("W.I.C.", "Walk-in Closet");
        same("GUEST ROOM", "Guest Bedroom");
        same("LIVING", "Living Room");
        same("FOYER", "Entry");
        for no in ["OPEN TO BELOW", "ROOM", "FLOOR IN BATHROOMS TO BE TILE", "SCALE", "UP", "2", "DW", "GUEST ENTRANCE SIGN"] { assert_eq!(sense(no), None, "{no}") }
        assert_eq!(["GREAT ROOM", "BR 2", "CL.", "W.I.C.", "2-CAR GARAGE", "BUTLER'S PANTRY", "PDR", "MSTR BATH", "BEDROOM 2 OPT."].map(written), ["Great Room", "Bedroom 2", "Closet", "Walk-in Closet", "2-Car Garage", "Butler's Pantry", "Powder", "Primary Bath", "Bedroom 2"]);
    }

    #[test]
    fn sizes_and_scales_as_they_are_printed() {
        assert_eq!(["24'-0\" x 20'-6\"", "8' x 4'", "12’-6” X 14’-0”", "10 x 12", "24'-0\""].map(feet), [Some((24.0, 20.5)), Some((8.0, 4.0)), Some((12.5, 14.0)), None, None]);
        let line = |s: &str| s.split(' ').map(|t| Word { text: t.into(), area: [0.0; 4] }).collect::<Vec<_>>();
        assert_eq!(printed(&[line("SCALE: 3/16\" = 1'-0\""), line("1/4\" = 1'-0\""), line("1/4\"=1'-0\"")]), Some(18.0));
        assert_eq!(printed(&[line("NOT TO SCALE")]), None);
        assert_eq!(["12'-6 1/2\"", "5' - 10 1/2\"", "8'", "3’ – 0”", "1/4\" = 1'-0\"", "12.-11\"", "R 3'-0\"", "4'-14\""].map(|t| length(t).map(|f| (f * 24.0).round())), [Some(301.0), Some(141.0), Some(192.0), Some(72.0), None, None, None, None]);
        // A row of measures: 12 feet, 8 feet and 10 feet, at 9 points for a foot. The last one stands alone.
        let at = |t: &str, x: f64, y: f64| vec![Word { text: t.into(), area: [x - 10.0, y - 4.0, x + 10.0, y + 4.0] }];
        let row = [at("12'-0\"", 54.0, 20.0), at("8'-0\"", 144.0, 20.0), at("10'-0\"", 225.0, 20.0), at("6'-0\"", 297.0, 20.0), at("30'-0\"", 135.0, 60.0)];
        assert_eq!(measured(&row).map(|u| (u * 10.0).round()), Some(90.0));
        assert_eq!(measured(&row[..3]), None);
    }

    /// The example house is drawn by a program that knows where its rooms are.
    #[test]
    fn the_rooms_of_the_example_house() {
        let file = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/example/example-house-plans.pdf"));
        let main: &[(&str, Area)] = &[("Dining Room", [0.1373, 0.2323, 0.302, 0.4073]), ("Kitchen", [0.302, 0.2323, 0.5078, 0.471]), ("Living Room", [0.5078, 0.2323, 0.7549, 0.5505]), ("Rack", [0.2196, 0.4073, 0.302, 0.471]),
            ("Garage", [0.1373, 0.471, 0.3637, 0.821]), ("Entry", [0.3637, 0.471, 0.5284, 0.821]), ("Office", [0.5284, 0.5505, 0.7549, 0.7891])];
        let up: &[(&str, Area)] = &[("Primary Bedroom", [0.5078, 0.2323, 0.7549, 0.5027]), ("Primary Bath", [0.3637, 0.2323, 0.5078, 0.4073]), ("Guest Room", [0.5284, 0.5823, 0.7549, 0.7891])];
        for (page, rooms) in [(0, main), (1, up)] {
            let found = of(file, page, 0);
            for (name, a) in rooms {
                let f = found.iter().find(|f| sense(&f.name) == sense(name)).unwrap_or_else(|| panic!("{name} is not in {found:?}"));
                // A foot is 0.0103 across and 0.0159 down.
                let off = (0..4).map(|i| (f.area[i] - a[i]).abs() / if i % 2 == 0 { 0.0103 } else { 0.0159 }).fold(0.0, f64::max);
                // (Below ENTRY stands that it is 14 feet wide, and it is 16.)
                assert!(off < 2.7, "{name}: {off:.1} feet off, {:?} for {a:?}", f.area);
            }
        }
    }

    /// Any drawing, by hand: ROOMS="plan.pdf:3" cargo test -p c4-area-plan --lib by_hand -- --ignored --nocapture
    #[test]
    #[ignore]
    fn by_hand() {
        for one in std::env::var("ROOMS").unwrap_or_default().split(' ').filter(|s| !s.is_empty()) {
            let (file, page) = one.rsplit_once(':').unwrap();
            let page = page.parse::<usize>().unwrap() - 1;
            if std::env::var("WORDS").is_ok() {
                let s = Sheets::load(std::fs::read(file).unwrap()).unwrap();
                let w = pieces(&Eyes::new(s.pdf().unwrap()).words(page), 0);
                for p in &w { let t = p.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "); if t.to_lowercase().contains("room") || t.to_lowercase().contains("bath") { println!("  {t:?} {:?}", p[0].area.map(|v| v as i64)) } }
                for n in names(&w) { println!("  = {:?} {:?} {:?}", n.text, n.sense, n.area.map(|v| v as i64)) }
            }
            let t = std::time::Instant::now();
            let all = of(Path::new(file), page, 0);
            println!("{one} {:.1} s", t.elapsed().as_secs_f64());
            if let Some(s) = std::fs::read(file).ok().and_then(|b| Sheets::load(b).ok()) { let w = pieces(&Eyes::new(s.pdf().unwrap()).words(page), 0); println!("  measured {:?}, printed {:?}, page {:?}", measured(&w), printed(&w), s.sizes()[page]) }
            for f in all.iter() { println!("  {:<24} {:.1}  {:.4} {:.4} {:.4} {:.4}", f.name, f.sure, f.area[0], f.area[1], f.area[2], f.area[3]) }
        }
    }

    #[test]
    fn a_room_of_the_plan_is_known_by_another_name() {
        let f = |n: &str| Found { name: n.into(), area: [0.0; 4], at: [0.0; 2], sure: 3.0 };
        let rooms: Vec<String> = ["Living Room", "Main Bedroom", "Guest Bedroom", "Hall Bath", "Kitchen"].map(String::from).into();
        let found = [f("Living"), f("Primary Bedroom"), f("Bath"), f("Kitchen"), f("Pantry")];
        assert_eq!(known(&found, &rooms).iter().map(|k| k.as_deref()).collect::<Vec<_>>(), [Some("Living Room"), Some("Main Bedroom"), Some("Hall Bath"), Some("Kitchen"), None]);
        // Two baths on the drawing: which one is the bath in the hall?
        assert_eq!(known(&[f("Bath"), f("Bath 2")], &rooms), [None, None]);
    }
}
