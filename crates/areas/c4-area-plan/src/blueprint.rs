//! Blueprints: the floor plans of a house, and where on them its rooms and devices are.
//!
//! A drawing (a PDF, a scan, a photo) is kept once, under a name that comes from what is in it: a plan can be copied and
//! renamed, and no step back loses a drawing. A place is a part of the page, `[0.5, 0.5]` is the middle, so it is the
//! same at every size, and an AI that looks at a picture of the page can say it too.

use crate::writer::{list, or, pairs, st};
use c4_area_docs::sheet::{high, Pixels, Sheets};
/// How the files end that can be a blueprint.
pub use c4_area_docs::sheet::ENDS;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub type Spot = [f64; 2];
/// Left, top, right, bottom.
pub type Area = [f64; 4];
pub const ALL: Area = [0.0, 0.0, 1.0, 1.0];
/// The longer side of a picture for an AI: more it does not see.
const SEEN: f64 = 1568.0;

pub fn folder(ctx: &Ctx) -> AreaResult<PathBuf> { Ok(ctx.data_dir(crate::KEY)?.join("blueprints")) }

/// "House Plans (final).PDF" as the beginning of a file name.
fn slug(stem: &str) -> String {
    let s: String = stem.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect()
}

/// Takes a drawing in. Answers with the name a plan calls its file by, and the size of its pages.
pub fn take(dir: &Path, from: &Path) -> AreaResult {
    let name = from.file_name().unwrap_or_default().to_string_lossy().to_string();
    let bad = |e: String| AreaError::bad_request(format!("{name}: {e}"));
    let end = from.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if matches!(end.as_str(), "dwg" | "dxf" | "rvt" | "skp") { return Err(bad("this is the file of a CAD program. Save it there as a PDF first".into())) }
    let bytes = std::fs::read(from).map_err(|e| bad(format!("it could not be read ({e})")))?;
    let mark: String = Sha256::digest(&bytes).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let all = Sheets::load(bytes.clone()).map_err(bad)?;
    let end = if all.pdf().is_some() { "pdf" } else { ENDS.iter().find(|e| **e == end && **e != "pdf").copied().unwrap_or("png") };
    let stem = from.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let file = format!("{}-{mark}.{end}", Some(slug(&stem)).filter(|s| !s.is_empty()).unwrap_or_else(|| "drawing".into()));
    // The same drawing under another name is still the same one.
    let there = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.ends_with(&format!("-{mark}.{end}")));
    let file = match there { Some(n) => n, None => { crate::load::write_private(&dir.join(&file), &bytes)?; file } };
    Ok(json!({ "file": file, "name": stem.replace('_', " ").trim(), "path": dir.join(&file).to_string_lossy(), "pages": all.sizes().iter().map(|(w, h)| json!({ "wide": w, "high": h })).collect::<Vec<_>>() }))
}

/// `[x, y]`, or several of them: a group of lights has one for every lamp.
pub fn spots(v: &Value) -> Option<Vec<Spot>> {
    let one = |v: &Value| match v.as_array()?.as_slice() { [x, y] => Some([x.as_f64()?, y.as_f64()?]).filter(|p| p.iter().all(|n| (0.0..=1.0).contains(n))), _ => None };
    if let Some(p) = one(v) { return Some(vec![p]) }
    let all = v.as_array().filter(|a| !a.is_empty())?;
    all.iter().map(one).collect()
}
/// `[left, top, right, bottom]`.
pub fn area(v: &Value) -> Option<Area> {
    let a: Vec<f64> = v.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
    let a: Area = a.try_into().ok()?;
    (a.iter().all(|n| (0.0..=1.0).contains(n)) && a[0] < a[2] && a[1] < a[3]).then_some(a)
}

/// What is written wrong. A name that is no device any more is no mistake: see [`told`].
pub fn wrong(plan: &Value) -> Vec<String> {
    let mut out = vec![];
    if !plan["blueprints"].is_null() && !plan["blueprints"].is_array() { return vec!["\"blueprints\" is a list".into()] }
    for (i, b) in list(&plan["blueprints"]).iter().enumerate() {
        let me = format!("The blueprint {}", Some(st(b, "name")).filter(|n| !n.is_empty()).map_or_else(|| format!("number {}", i + 1), |n| format!("\"{n}\"")));
        for (k, _) in pairs(b) { if !["name", "file", "page", "turn", "rooms", "places", "switches", "guessed"].contains(&k.as_str()) { out.push(format!("{me}: \"{k}\" is not a part of a blueprint")) } }
        if st(b, "file").is_empty() { out.push(format!("{me} has no \"file\"")) }
        if !b["page"].is_null() && b["page"].as_u64().is_none_or(|n| n == 0) { out.push(format!("{me}: \"page\" is a number from 1 on")) }
        for (k, v) in pairs(&b["places"]) { if spots(v).is_none() { out.push(format!("{me}: the place of \"{k}\" is [across, down], both from 0 to 1, or a list of such places")) } }
        for (k, v) in pairs(&b["switches"]) { if spots(v).is_none() { out.push(format!("{me}: the switch of \"{k}\" is at [across, down], both from 0 to 1, or a list of such places")) } }
        for (k, v) in pairs(&b["rooms"]) { if area(v).is_none() { out.push(format!("{me}: the room \"{k}\" is [left, top, right, bottom], all from 0 to 1")) } }
    }
    out
}

/// The blueprints of a plan, as `look` answers them.
pub fn of(plan: &Value, dir: &Path) -> Vec<Value> {
    let n = crate::look::Names::new(plan);
    told(plan, dir, |d| n.full(d, "").map(str::to_string))
}

/// The blueprints for the page and for an AI. `full`: the whole name of a device.
pub fn told(plan: &Value, dir: &Path, full: impl Fn(&str) -> Option<String>) -> Vec<Value> {
    let rooms: Vec<String> = list(&plan["floors"]).iter().flat_map(|f| list(&f["rooms"])).map(crate::writer::say).collect();
    list(&plan["blueprints"]).iter().enumerate().map(|(i, b)| {
        let unsure: Vec<String> = list(&b["guessed"]).iter().filter_map(Value::as_str).map(str::to_lowercase).collect();
        let (mut pins, mut gone) = (vec![], vec![]);
        // A light has its lamps in one place and its switch in another; either may be missing.
        let names: Vec<&String> = pairs(&b["places"]).map(|x| x.0).chain(pairs(&b["switches"]).map(|x| x.0).filter(|k| !pairs(&b["places"]).any(|p| p.0.eq_ignore_ascii_case(k)))).collect();
        let of = |part: &str, k: &str| pairs(&b[part]).find(|x| x.0.eq_ignore_ascii_case(k)).and_then(|x| spots(x.1)).unwrap_or_default();
        for k in names {
            match full(k) { Some(f) => pins.push(json!({ "full": f, "at": of("places", k), "switch": of("switches", k), "guess": unsure.contains(&k.to_lowercase()), "key": k })), None => gone.push(k.clone()) }
        }
        let boxes: Vec<Value> = pairs(&b["rooms"]).filter_map(|(k, v)| Some(json!({ "name": rooms.iter().find(|r| r.eq_ignore_ascii_case(k)).cloned().unwrap_or_else(|| k.clone()), "area": area(v)?, "known": rooms.iter().any(|r| r.eq_ignore_ascii_case(k)) }))).collect();
        let file = st(b, "file");
        let path = dir.join(Path::new(&file).file_name().unwrap_or_default());
        json!({ "name": or(b, "name", &format!("Blueprint {}", i + 1)), "file": file, "path": path.to_string_lossy(), "here": !file.is_empty() && path.is_file(), "page": b["page"].as_u64().unwrap_or(1), "turn": b["turn"].as_i64().unwrap_or(0), "rooms": boxes, "pins": pins, "gone": gone })
    }).collect()
}

/// What an AI wrote about blueprints, made right: every place it chose is marked as a guess until a person has seen it, and
/// a file goes by the name it has here. `was`: the plan before.
pub fn settle(plan: &mut Value, was: Option<&Value>, dir: &Path) {
    let here: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    for b in plan["blueprints"].as_array_mut().into_iter().flatten() {
        if !b.is_object() { continue }
        let file = st(b, "file");
        if !here.contains(&file) {
            let s = slug(Path::new(&file).file_stem().unwrap_or_default().to_string_lossy().as_ref());
            if let Some(h) = here.iter().find(|h| !s.is_empty() && (h.rsplit_once('-').is_some_and(|x| x.0 == s) || h.rsplit_once('.').is_some_and(|x| x.0 == s))) { b["file"] = json!(h) }
        }
        let old = was.and_then(|w| list(&w["blueprints"]).iter().find(|o| st(o, "name").eq_ignore_ascii_case(&st(b, "name"))));
        let before = |part: &str, k: &str| old.map_or(&Value::Null, |o| &o[part][k]);
        let unsure = old.map_or(&[][..], |o| list(&o["guessed"]));
        let mut mine: Vec<String> = ["places", "switches"].into_iter().flat_map(|part| pairs(&b[part]).filter(move |(k, v)| before(part, k) != *v || unsure.contains(&json!(k))).map(|(k, _)| k.clone())).collect();
        mine.sort();
        mine.dedup();
        if let Some(o) = b.as_object_mut() { if mine.is_empty() { o.remove("guessed"); } else { o.insert("guessed".into(), mine.into()); } }
    }
}

/// One blueprint over another with the same name: places and rooms one by one, null takes one away.
pub fn over(old: &mut Value, new: &Value) {
    for (k, v) in pairs(new) {
        match (&mut old[k.as_str()], v) {
            (Value::Object(have), Value::Object(more)) if ["places", "switches", "rooms"].contains(&k.as_str()) => for (n, v) in more { if v.is_null() { have.remove(n); } else { have.insert(n.clone(), v.clone()); } },
            (have, v) => *have = v.clone(),
        }
    }
}

// ------------------------------------------------------------------ pictures

/// How a picture of a blueprint should be.
pub struct Want { pub part: Area, /** Lines with numbers at every tenth, to read places from. */ pub grid: bool, /** Numbered dots at these places. */ pub marks: Vec<Spot> }

/// A page as a picture for an AI, or a part of it. Nothing when it cannot be drawn.
pub fn picture(all: &Sheets, page: usize, w: &Want) -> Option<Pixels> {
    let size = *all.sizes().get(page)?;
    let [l, t, r, b] = w.part;
    let (across, down) = ((r - l) * size.0 as f64, (b - t) * size.1 as f64);
    let wide = (SEEN / across.max(down) * size.0 as f64).clamp(64.0, 20_000.0) as u32;
    let tall = high(wide, size);
    let on = |v: f64, n: u32| (v * n as f64).round() as u32;
    let from = (on(l, wide), on(t, tall));
    let mut p = all.artist().draw(page, wide, [from.0, from.1, on(r, wide).max(from.0 + 1), on(b, tall).max(from.1 + 1)])?;
    let place = |s: Spot| ((s[0] * wide as f64) as i64 - from.0 as i64, (s[1] * tall as f64) as i64 - from.1 as i64);
    if w.grid {
        let step = if r - l > 0.7 { 0.1 } else { 0.05 };
        let ink = [214, 0, 160];
        for n in 1..(1.0 / step + 0.5) as usize {
            let v = n as f64 * step;
            let (x, y) = place([v, v]);
            let (thick, name) = (if n % 2 == 0 || step > 0.06 { 90 } else { 55 }, if step > 0.06 { format!("{v:.1}") } else { format!("{v:.2}") });
            for i in 0..p.high as i64 { dot(&mut p, x, i, ink, thick) }
            for i in 0..p.wide as i64 { dot(&mut p, i, y, ink, thick) }
            let (w, h) = (p.wide as i64, p.high as i64);
            for at in [4, h - 20] { write(&mut p, x - 14, at, &name, ink) }
            for at in [2, w - 6 * 2 * name.len() as i64 - 4] { write(&mut p, at, y - 8, &name, ink) }
        }
    }
    for (n, s) in w.marks.iter().enumerate() {
        let (x, y) = place(*s);
        for dy in -7i64..=7 { for dx in -7i64..=7 { let d = dx * dx + dy * dy; if d <= 52 { dot(&mut p, x + dx, y + dy, if d > 30 { [255; 3] } else { [0, 90, 220] }, 255) } } }
        write(&mut p, x + 10, y - 7, &(n + 1).to_string(), [0, 60, 190]);
    }
    Some(p)
}

fn dot(p: &mut Pixels, x: i64, y: i64, ink: [u8; 3], strong: u32) {
    if x < 0 || y < 0 || x >= p.wide as i64 || y >= p.high as i64 { return }
    let at = (y as usize * p.wide + x as usize) * 4;
    for c in 0..3 { p.rgba[at + c] = ((p.rgba[at + c] as u32 * (255 - strong) + ink[c] as u32 * strong) / 255) as u8 }
}
/// Numbers on a white ground, 14 pixels high.
fn write(p: &mut Pixels, x: i64, y: i64, text: &str, ink: [u8; 3]) {
    const SHAPES: [[u8; 7]; 11] = [
        [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110], [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100], [0, 0, 0, 0, 0, 0b01100, 0b01100],
    ];
    for dy in -2..16 { for dx in -2..12 * text.len() as i64 { dot(p, x + dx, y + dy, [255; 3], 215) } }
    for (i, c) in text.chars().enumerate() {
        let Some(s) = c.to_digit(10).map(|d| d as usize).or((c == '.').then_some(10)) else { continue };
        for (row, bits) in SHAPES[s].iter().enumerate() { for col in 0..5 { if bits >> (4 - col) & 1 == 1 { for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] { dot(p, x + i as i64 * 12 + col as i64 * 2 + a, y + row as i64 * 2 + b, ink, 255) } } } }
    }
}

/// Which pages of a file are drawings and not letters full of words: large sheets, and pages with few words. A picture always is.
pub fn drawings(all: &Sheets) -> Vec<usize> {
    let Some(pdf) = all.pdf() else { return vec![0] };
    let words = c4_area_docs::pdf::words(pdf);
    all.sizes().iter().zip(&words).enumerate().filter(|(_, (s, w))| s.0.max(s.1) > 1000.0 || w.split_whitespace().count() < 90).map(|x| x.0).collect()
}

/// How many pages of one file an AI gets as pictures.
const PAGES: usize = 14;

/// Pictures of a drawing for an AI, written into its folder: every page that looks like a plan, with lines to read places from.
/// Answers with a line for each: what it shows.
pub fn show_pages(dir: &Path, file: &str, name: &str, to: &Path) -> Vec<String> {
    let Some(all) = std::fs::read(dir.join(file)).ok().and_then(|b| Sheets::load(b).ok()) else { return vec![] };
    let pages = drawings(&all);
    let short = file.rsplit_once('.').map_or(file, |x| x.0);
    pages.iter().take(PAGES).filter_map(|n| {
        let png = picture(&all, *n, &Want { part: ALL, grid: true, marks: vec![] })?.png()?;
        let out = format!("{short}-page-{}.png", n + 1);
        std::fs::write(to.join(&out), png).ok()?;
        Some(format!("{out}: page {} of \"{name}\". In the plan: \"file\": \"{file}\", \"page\": {}", n + 1, n + 1))
    }).collect()
}

/// The blueprints of a plan for an AI: a picture of each with numbered dots where the devices are.
pub fn show_plan(plan: &Value, dir: &Path, to: &Path, full: impl Fn(&str) -> Option<String> + Copy) -> Vec<String> {
    told(plan, dir, full).iter().enumerate().filter_map(|(i, b)| {
        let all = Sheets::load(std::fs::read(b["path"].as_str()?).ok()?).ok()?.turned(b["turn"].as_i64().unwrap_or(0));
        let (marks, names) = numbered(b);
        let png = picture(&all, b["page"].as_u64().unwrap_or(1).max(1) as usize - 1, &Want { part: ALL, grid: true, marks })?.png()?;
        let out = format!("blueprint-{}.png", i + 1);
        std::fs::write(to.join(&out), png).ok()?;
        Some(format!("{out}: the blueprint \"{}\" of the plan{}", st(b, "name"), if names.is_empty() { ", nothing on it yet".into() } else { format!(". The numbers on it: {}", names.join(", ")) }))
    }).collect()
}
/// All places on a blueprint in the order of their numbers, and what each number is: "1 Kitchen/Cans".
pub fn numbered(told: &Value) -> (Vec<Spot>, Vec<String>) {
    let (mut marks, mut names) = (vec![], vec![]);
    for p in list(&told["pins"]) { for (part, what) in [("at", ""), ("switch", ", its switch")] { for s in spots(&p[part]).unwrap_or_default() { marks.push(s); names.push(format!("{} {}{what}", marks.len(), st(p, "full"))) } } }
    (marks, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Value {
        json!({ "floors": [{ "name": "Main", "rooms": ["Kitchen", "Den"] }], "devices": [{ "name": "Cans", "room": "Kitchen" }, { "name": "TV", "room": "Den" }],
            "blueprints": [{ "name": "Main", "file": "a-12345678.pdf", "rooms": { "kitchen": [0.1, 0.1, 0.4, 0.5], "Attic": [0.5, 0.5, 0.6, 0.6] }, "places": { "Kitchen/Cans": [[0.2, 0.2], [0.3, 0.2]], "TV": [0.7, 0.4], "Lamp": [0.1, 0.9] }, "switches": { "kitchen/cans": [0.1, 0.3] }, "guessed": ["TV"] }] })
    }
    fn full(n: &str) -> Option<String> { match n { "Kitchen/Cans" => Some(n.into()), "TV" => Some("Den/TV".into()), _ => None } }

    #[test]
    fn a_blueprint_as_the_page_gets_it() {
        let b = &told(&plan(), Path::new("/nowhere"), full)[0];
        assert_eq!((&b["here"], &b["page"], &b["gone"]), (&json!(false), &json!(1), &json!(["Lamp"])));
        assert_eq!(b["pins"], json!([{ "full": "Kitchen/Cans", "at": [[0.2, 0.2], [0.3, 0.2]], "switch": [[0.1, 0.3]], "guess": false, "key": "Kitchen/Cans" }, { "full": "Den/TV", "at": [[0.7, 0.4]], "switch": [], "guess": true, "key": "TV" }]));
        assert_eq!(b["rooms"][1], json!({ "name": "Kitchen", "area": [0.1, 0.1, 0.4, 0.5], "known": true }));
        assert_eq!(b["rooms"][0]["known"], false);
        assert_eq!(numbered(b).1, ["1 Kitchen/Cans", "2 Kitchen/Cans", "3 Kitchen/Cans, its switch", "4 Den/TV"]);
        assert!(wrong(&plan()).is_empty());
        let bad = json!({ "blueprints": [{ "name": "Up", "places": { "Cans": [4, 2], "TV": [] }, "rooms": { "Den": [0.5, 0.5, 0.4, 0.6] }, "scale": 3, "page": 0 }] });
        assert_eq!(wrong(&bad).len(), 6, "{:?}", wrong(&bad));
    }

    #[test]
    fn what_an_ai_places_is_a_guess_until_somebody_saw_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a-12345678.pdf"), "x").unwrap();
        let was = plan();
        let mut new = plan();
        over(&mut new["blueprints"][0], &json!({ "name": "Main", "file": "A.pdf", "places": { "Kitchen/Cans": [0.5, 0.5], "Lamp": null }, "switches": { "TV": [0.1, 0.1] } }));
        assert_eq!(new["blueprints"][0]["places"], json!({ "Kitchen/Cans": [0.5, 0.5], "TV": [0.7, 0.4] }));
        settle(&mut new, Some(&was), dir.path());
        assert_eq!((&new["blueprints"][0]["guessed"], &new["blueprints"][0]["file"]), (&json!(["Kitchen/Cans", "TV"]), &json!("a-12345678.pdf")));
        // Nothing new, nothing unsure before: nothing to look at.
        let mut same = was.clone();
        same["blueprints"][0].as_object_mut().unwrap().remove("guessed");
        let before = same.clone();
        settle(&mut same, Some(&before), dir.path());
        assert_eq!(same, before);
    }

    #[test]
    fn a_drawing_is_kept_once_and_shown_with_its_grid() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("Lake House (final).PDF");
        std::fs::write(&from, c4_area_docs::sample::pdf(&[&["First floor"], &["Second floor"]])).unwrap();
        let store = dir.path().join("blueprints");
        let t = take(&store, &from).unwrap();
        let file = t["file"].as_str().unwrap().to_string();
        assert!(file.starts_with("lake-house-final-") && file.ends_with(".pdf") && t["name"] == "Lake House (final)" && t["pages"].as_array().unwrap().len() == 2, "{t}");
        std::fs::copy(&from, dir.path().join("again.pdf")).unwrap();
        assert_eq!(take(&store, &dir.path().join("again.pdf")).unwrap()["file"], file);
        assert_eq!(std::fs::read_dir(&store).unwrap().count(), 1);
        let v = show_pages(&store, &file, "Lake House", dir.path());
        assert_eq!(v.len(), 2);
        assert!(v[1].contains("-page-2.png") && v[1].contains("\"page\": 2"), "{v:?}");
        let all = Sheets::load(std::fs::read(store.join(&file)).unwrap()).unwrap();
        let p = picture(&all, 0, &Want { part: [0.5, 0.5, 1.0, 1.0], grid: true, marks: vec![[0.75, 0.75]] }).unwrap();
        // The lower right quarter: the longer side as large as an AI sees it, and the dot in its middle.
        assert!(p.high.abs_diff(1568) < 3 && p.wide.abs_diff(1211) < 3, "{} {}", p.wide, p.high);
        let at = (p.high / 2 * p.wide + p.wide / 2) * 4;
        assert_eq!(p.rgba[at..at + 3], [0, 90, 220]);
        assert!(take(&store, Path::new("/x/house.dwg")).unwrap_err().message.contains("as a PDF"));
    }
}
