//! The papers of a job as one PDF, for the people who put it in: the floor plans with everything marked on them, every
//! keypad as it is engraved, the lights, the devices, the cables, and what is left to do in the house.
//!
//! Everything has its number: L3 is the same light on the floor plan, in the lists and beside a key. It is the `key` of a
//! device in the plan. Once papers were made it stays with the device, so what somebody wrote on a cable last week is
//! still right on the papers of today.

use crate::blueprint::{spots, Area, Spot, ALL};
use crate::look::whole;
use crate::print::{width, wrap, Ink, Page, Print, Side, BLACK, GREY, LINE, WHITE};
use crate::ports::{self, Gear, Ports, Socket};
use crate::racks::{self, Mark, Tone};
use crate::writer::{list, say, st, KEY_IS};
use c4_area_docs::sheet::{high, Pixels, Sheets};
use c4_ctx::{json, Value};
use std::collections::{HashMap, HashSet};

/// What the marks of a floor plan are sorted by, the icons that belong to each, and its color. The last one takes the rest.
/// The page Blueprints of the program sorts them the same way.
pub(crate) const GROUPS: [(&str, &[&str], Ink); 8] = [
    ("Lights", &["light", "dimmer", "switch", "outlet"], [0.60, 0.37, 0.0]), ("Keypads", &["keypad", "grid", "touchscreen", "remote"], [0.42, 0.24, 0.70]),
    ("Audio and video", &["tv", "projector", "receiver", "amplifier", "speaker", "music", "media-player", "disc", "tuner", "satellite", "film"], [0.05, 0.40, 0.70]), ("Shades", &["blinds"], [0.0, 0.46, 0.44]),
    ("Comfort", &["thermostat", "fan", "fireplace", "pool", "water", "sprinkler"], [0.76, 0.29, 0.07]), ("Security", &["security", "lock", "unlock", "motion", "sensor", "camera", "doorstation", "garage", "contact"], [0.12, 0.48, 0.24]),
    ("Network", &["network", "wifi", "controller", "hub", "zigbee", "power"], [0.18, 0.27, 0.60]), ("Other", &[], [0.36, 0.37, 0.41]),
];
pub(crate) fn group(icon: &str) -> usize { GROUPS.iter().position(|g| g.1.contains(&icon)).unwrap_or(GROUPS.len() - 1) }

/// What a number begins with, and what that means.
const LETTERS: [(&str, &str, &[&str]); 26] = [
    ("L", "Light", &["light", "dimmer", "switch", "outlet"]), ("K", "Keypad", &["keypad", "grid"]), ("TS", "Touch screen", &["touchscreen"]), ("RC", "Remote", &["remote"]), ("TV", "TV", &["tv"]), ("PJ", "Projector", &["projector"]),
    ("SP", "Speaker", &["speaker"]), ("AV", "Audio and video", &["receiver", "amplifier", "music", "media-player", "disc", "tuner", "satellite", "film"]), ("SH", "Shade", &["blinds"]), ("T", "Thermostat", &["thermostat"]), ("F", "Fan", &["fan"]),
    ("FP", "Fireplace", &["fireplace"]), ("CAM", "Camera", &["camera"]), ("DS", "Door station", &["doorstation"]), ("DL", "Door lock", &["lock", "unlock"]), ("GD", "Garage door", &["garage"]), ("SN", "Sensor", &["motion", "sensor", "contact"]),
    ("AL", "Alarm", &["security"]), ("DM", "Dimmer module", &["module"]), ("AP", "Access point", &["wifi"]), ("N", "Network and control", &["network", "hub", "zigbee", "controller", "power"]),
    // By what they are in the network, and before the icon: see `letters`.
    ("SW", "Network switch", &["network"]), ("RT", "Router", &["network"]), ("PW", "Power", &["power"]), ("PP", "Patch panel", &["network"]), ("X", "Other", &[]),
];
/// The kind of a device. What dims lights from the rack is not one of them.
pub(crate) fn icon(d: &Value) -> &str { match d["icon"].as_str().unwrap_or("") { i if group(i) == 0 && d["module"] == true => "module", i => i } }
fn letters(d: &Value) -> &'static str { match d["role"].as_str() { Some("switch") => "SW", Some("router") => "RT", Some("power") => "PW", Some("patch panel") => "PP", _ => by_icon(icon(d)) } }
fn by_icon(icon: &str) -> &'static str { LETTERS.iter().find(|l| l.2.contains(&icon)).map_or("X", |l| l.0) }

/// The kinds of connections that are something in the wall, and what people call them. All others only exist in the program.
const WIRES: [(&str, &str); 26] = [
    ("HDMI", "HDMI"), ("HDBASET", "HDBaseT"), ("COMPONENT", "Component video"), ("COMPOSITE", "Composite video"), ("SVIDEO", "S-Video"), ("VGA", "VGA"), ("DVI", "DVI"), ("RF_CABLE", "Coax"), ("RF_UHF_VHF", "Coax, antenna"), ("RF_SKY", "Coax, satellite"),
    ("RF_DISH", "Coax, satellite"), ("RF_DIRECTV", "Coax, satellite"), ("RF_FM", "Antenna, radio"), ("RF_AM", "Antenna, radio"), ("STEREO", "Stereo audio"), ("MULTI_STEREO", "Audio, several channels"), ("DIGITAL_COAX", "Digital audio, coax"),
    ("DIGITAL_OPTICAL", "Digital audio, optical"), ("SPEAKER", "Speaker wire"), ("RS_232", "Serial, RS-232"), ("485_BUS", "Serial, RS-485"), ("IR_OUT", "Infrared"), ("IR_IN", "Infrared"), ("RELAY", "Relay, two wires"), ("CONTACT_SENSOR", "Contact, two wires"), ("LUX_AUXILIARY_LINK", "Auxiliary keypad, traveler"),
];
/// What people call a kind of connection that is a cable in the wall. None: it only exists in the program.
pub fn wire(kind: &str) -> Option<&'static str> { match ports::Kind::of(kind) { Some(ports::Kind::Network) => Some("Network"), Some(ports::Kind::Power) => Some("Power"), None => pulled(kind) } }
/// The same for the connections of a driver: what goes into ports and outlets is no matter of theirs.
pub(crate) fn pulled(kind: &str) -> Option<&'static str> { WIRES.iter().find(|w| w.0.eq_ignore_ascii_case(kind)).map(|w| w.1).or_else(|| kind.to_uppercase().starts_with("PANEL_").then_some("Light circuit")) }

/// The kind of cable that the name of a connection speaks of: "HDMI Output 1".
pub(crate) fn meant(name: &str) -> Option<&'static str> { let n = name.to_uppercase(); WIRES.iter().find(|w| n.contains(w.0)).map(|w| w.0) }

// ------------------------------------------------------------------ numbers

fn rooms(look: &Value) -> impl Iterator<Item = (&Value, &Value)> { list(&look["floors"]).iter().flat_map(|f| list(&f["rooms"]).iter().map(move |r| (f, r))) }
fn devices(look: &Value) -> impl Iterator<Item = &Value> { rooms(look).flat_map(|(_, r)| list(&r["devices"])) }

/// Numbers that are not taken yet: `L4` after `L1` and `L3`.
struct Free { used: HashMap<String, usize>, last: HashMap<String, u32> }
impl Free {
    fn new<'a>(keys: impl Iterator<Item = &'a str>) -> Free {
        let mut f = Free { used: HashMap::new(), last: HashMap::new() };
        for k in keys.map(str::to_uppercase).filter(|k| !k.is_empty()) {
            let word: String = k.chars().take_while(|c| c.is_alphabetic()).collect();
            if let Ok(n) = k[word.len()..].trim_start_matches(['-', ' ', '.', '#']).parse::<u32>() { let l = f.last.entry(word).or_default(); *l = n.max(*l) }
            *f.used.entry(k).or_default() += 1;
        }
        f
    }
    /// Good for a mark on a drawing: only one device has it, and it is short.
    fn good(&self, key: &str) -> bool { !key.is_empty() && key.chars().count() <= 7 && self.used.get(&key.to_uppercase()) == Some(&1) }
    fn next(&mut self, word: &str) -> String { let n = self.last.entry(word.into()).or_default(); *n += 1; format!("{word}{n}") }
}

/// The number of every device, by its full name, and of every cable, by its place among the connections.
pub struct Numbers { device: HashMap<String, String>, cable: HashMap<usize, String>, /** Given just now: the full name of a device, and which of the plan's cables. */ new: (Vec<(String, String)>, Vec<(usize, String)>) }
impl Numbers {
    pub fn of(look: &Value) -> Numbers {
        let key = |v: &Value| v["key"].as_str().unwrap_or("").trim().to_string();
        let mut out = Numbers { device: HashMap::new(), cable: HashMap::new(), new: Default::default() };
        let keys: Vec<String> = devices(look).map(key).collect();
        let mut free = Free::new(keys.iter().map(String::as_str));
        for d in devices(look) {
            let (full, k) = (st(d, "full"), key(d));
            if free.good(&k) { out.device.insert(full, k); continue }
            let n = free.next(letters(d));
            if k.is_empty() { out.new.0.push((full.clone(), n.clone())) }
            out.device.insert(full, n);
        }
        let wires = || list(&look["joined"]).iter().enumerate().filter(|(_, j)| j["room"] != true && wire(&st(j, "kind")).is_some());
        let keys: Vec<String> = wires().map(|(_, j)| key(j)).collect();
        let mut free = Free::new(keys.iter().map(String::as_str));
        for (i, j) in wires() {
            let k = key(j);
            if free.good(&k) { out.cable.insert(i, k); continue }
            let n = free.next("W");
            if let (true, Some(c)) = (k.is_empty(), j["cable"].as_u64()) { out.new.1.push((c as usize, n.clone())) }
            out.cable.insert(i, n);
        }
        out
    }
    /// Of one of the connections, by its place among them.
    pub(crate) fn wire(&self, i: usize) -> Option<&str> { self.cable.get(&i).map(String::as_str) }
    pub(crate) fn get(&self, full: &str) -> &str { self.device.get(full).map_or("", String::as_str) }
    /// Writes them into the plan, so that they stay as they are. Answers how many it did not have yet.
    pub fn keep(&self, plan: &mut Value) -> usize {
        let mut n = 0;
        let mut give = |v: &mut Value, k: &str| if v["key"].as_str().unwrap_or("").trim().is_empty() && v.is_object() { v["key"] = json!(k); n += 1 };
        for d in plan["devices"].as_array_mut().into_iter().flatten() {
            let full = format!("{}/{}", st(d, "room"), st(d, "name"));
            if let Some((_, k)) = self.new.0.iter().find(|x| x.0 == full) { give(d, k) }
        }
        for (i, k) in &self.new.1 { if let Some(c) = plan["cables"].get_mut(*i) { give(c, k) } }
        n
    }
}
/// "K2" before "K10".
pub(crate) fn order(number: &str) -> (String, u32, String) {
    let word: String = number.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let digits: String = number[word.len()..].chars().take_while(char::is_ascii_digit).collect();
    (word, digits.parse().unwrap_or(0), number.into())
}

// ------------------------------------------------------------------ pages

const M: f32 = 36.0;
/// Sizes of the paper for the lists and for the floor plans.
pub(crate) type Size = (f32, f32);
pub(crate) fn paper(country: &str) -> (Size, Size) {
    if ["", "US", "USA", "CA", "MX", "PR"].contains(&country.trim().to_uppercase().as_str()) { ((612.0, 792.0), (1224.0, 792.0)) } else { ((595.3, 841.9), (1190.6, 841.9)) }
}
fn many(n: usize, w: &str) -> String { format!("{n} {w}{}", if n == 1 { "" } else { "s" }) }
/// On one line, and what is too long ends in dots.
pub(crate) fn cut(text: &str, size: f32, bold: bool, wide: f32) -> String {
    if width(text, size, bold) <= wide { return text.into() }
    let mut s: String = text.into();
    while !s.is_empty() && width(&format!("{s}\u{2026}"), size, bold) > wide { s.pop(); }
    format!("{}\u{2026}", s.trim_end())
}

/// How a number is drawn: a lamp is round and light, the dimmer of a light square and light, everything else is filled.
#[derive(Clone, Copy, PartialEq)]
enum Shape { Lamp, Switch, Thing }
fn shape(g: usize) -> Shape { if g == 0 { Shape::Lamp } else { Shape::Thing } }
pub(crate) fn extent(text: &str, size: f32) -> [f32; 2] { let h = size * 1.95; [(width(text, size, true) + size * 0.95).max(h), h] }
/// The number in the middle of `x`, `y`.
fn mark(p: &mut Page, x: f32, y: f32, text: &str, size: f32, ink: Ink, s: Shape) {
    let [w, h] = extent(text, size);
    let r = match s { Shape::Lamp => h / 2.0, Shape::Switch => 0.8, Shape::Thing => size * 0.42 };
    let (fill, line, letters) = if s == Shape::Thing { (ink, (0.9, WHITE), WHITE) } else { (WHITE, (1.1, ink), ink.map(|c| c * 0.72)) };
    p.plate([x - w / 2.0, y - h / 2.0, w, h], r, Some(fill), Some(line));
    p.text(x, y + size * 0.355, text, size, true, letters, Side::Middle);
}

/// Pages that are filled from the top to the bottom.
struct Flow { out: Print, size: Size, y: f32, /** Where the text begins: beside a drawing it is further in. */ left: f32, title: String, contents: Vec<(String, usize)> }
impl Flow {
    fn new(size: Size) -> Flow { Flow { out: Print::default(), size, y: 0.0, left: M, title: String::new(), contents: vec![] } }
    fn wide(&self) -> f32 { self.size.0 - M - self.left }
    fn end(&self) -> f32 { self.size.1 - M - 16.0 }
    fn page(&mut self) -> &mut Page { self.out.pages.last_mut().expect("a chapter has begun") }
    fn begin(&mut self, title: &str) { self.contents.push((title.into(), self.out.pages.len())); self.title = title.into(); self.next("") }
    fn next(&mut self, more: &str) {
        let title = format!("{}{more}", self.title);
        self.out.page(self.size.0, self.size.1).text(M, M + 14.0, &title, 17.0, true, BLACK, Side::Left);
        (self.y, self.left) = (M + 30.0, M);
    }
    /// Goes on with a new page when so much does not fit on this one. True when it did.
    fn room(&mut self, high: f32) -> bool { if self.y + high <= self.end() { return false } self.next(", continued"); true }
    fn heading(&mut self, text: &str) {
        self.room(46.0);
        self.y += 20.0;
        let (x, y) = (self.left, self.y);
        self.page().text(x, y, text, 11.5, true, BLACK, Side::Left);
        self.y += 7.0;
    }
    /// A line of text that may go on below, behind a dot or a box to tick.
    fn point(&mut self, tick: bool, text: &str, more: &str) {
        let wide = self.wide() - 16.0;
        let (a, b) = (wrap(text, 9.5, false, wide), if more.is_empty() { vec![] } else { wrap(more, 8.6, false, wide) });
        self.room(a.len() as f32 * 12.5 + b.len() as f32 * 11.0 + 4.0);
        let (x, y) = (self.left, self.y + 12.0);
        let p = self.page();
        if tick { p.plate([x, y - 7.6, 8.4, 8.4], 1.2, None, Some((0.8, GREY))) } else { p.dot(x + 3.5, y - 3.2, 1.5, Some(GREY), None) }
        for (i, l) in a.iter().enumerate() { p.text(x + 16.0, y + i as f32 * 12.5, l, 9.5, false, BLACK, Side::Left) }
        let from = y + a.len() as f32 * 12.5 - 1.0;
        for (i, l) in b.iter().enumerate() { p.text(x + 16.0, from + i as f32 * 11.0, l, 8.6, false, GREY, Side::Left) }
        self.y = from + b.len() as f32 * 11.0 - 8.5;
    }
}

#[derive(Clone)]
enum Cell { Text(String), Bold(String), Grey(String), /** A number, the way the floor plans show it. */ Mark(String, usize), /** Something to tick with a pen. */ Tick, /** What it is, and more about it below in grey. */ Both(String, Vec<String>), /** Free for a pen: its column stays. */ Free }
#[derive(Clone)]
enum Row { Head(String), Cells(Vec<Cell>) }
#[derive(Clone)]
struct Col(&'static str, f32, Side);
const LETTER: f32 = 8.8;

fn table(f: &mut Flow, mut cols: Vec<Col>, mut rows: Vec<Row>) {
    // A column with nothing in it only takes the place of the others.
    for i in (0..cols.len()).rev() {
        let empty = |r: &Row| match r { Row::Head(_) => true, Row::Cells(c) => matches!(&c[i], Cell::Text(t) | Cell::Bold(t) | Cell::Grey(t) if t.is_empty()) };
        if rows.iter().all(empty) { cols.remove(i); for r in &mut rows { if let Row::Cells(c) = r { c.remove(i); } } }
    }
    let (cols, rows) = (&cols[..], &rows[..]);
    let wide = f.wide();
    let k = wide / cols.iter().map(|c| c.1).sum::<f32>();
    let lines = |c: &Cell, i: usize| match c { Cell::Both(t, more) => std::iter::once(t).chain(more).flat_map(|t| wrap(t, LETTER, false, cols[i].1 * k - 7.0)).collect(), Cell::Text(t) | Cell::Grey(t) => wrap(t, LETTER, false, cols[i].1 * k - 7.0), Cell::Bold(t) => wrap(t, LETTER, true, cols[i].1 * k - 7.0), _ => vec![] };
    let tall = |r: &Row| match r { Row::Head(_) => 19.0, Row::Cells(c) => c.iter().enumerate().map(|(i, c)| lines(c, i).len()).max().unwrap_or(1).max(1) as f32 * 10.8 + 7.0 };
    let place = |x: f32, c: &Col| match c.2 { Side::Left => x, Side::Middle => x + c.1 * k / 2.0, Side::Right => x + c.1 * k - 7.0 };
    let top = |f: &mut Flow| {
        let (y, left) = (f.y, f.left);
        let (p, mut x) = (f.page(), left);
        for c in cols { p.text(place(x, c), y + 9.0, c.0, 7.4, true, GREY, c.2); x += c.1 * k }
        p.line([left, y + 14.0], [left + wide, y + 14.0], 0.9, GREY, false);
        f.y += 14.0;
    };
    let head = |f: &mut Flow, t: &str| {
        let (y, left) = (f.y, f.left);
        let p = f.page();
        p.plate([left, y + 3.0, wide, 15.0], 0.0, Some([0.94, 0.945, 0.955]), None);
        p.text(left + 5.0, y + 13.8, t, 9.2, true, BLACK, Side::Left);
        f.y += 19.0;
    };
    f.room(14.0 + rows.iter().take(2).map(&tall).sum::<f32>());
    top(f);
    let mut within = "";
    for (n, r) in rows.iter().enumerate() {
        let need = tall(r) + if matches!(r, Row::Head(_)) { rows.get(n + 1).map_or(0.0, &tall) } else { 0.0 };
        if f.room(need) { top(f); if let (Row::Cells(_), false) = (r, within.is_empty()) { head(f, &format!("{within}, continued")) } }
        match r {
            Row::Head(t) => { within = t; head(f, t) }
            Row::Cells(c) => {
                let (y, h, left) = (f.y, tall(r), f.left);
                let (p, mut x) = (f.page(), left);
                for (i, c) in c.iter().enumerate() {
                    let at = place(x, &cols[i]);
                    match c {
                        Cell::Mark(t, g) => { let w = extent(t, 6.8)[0]; mark(p, x + w / 2.0, y + 8.6, t, 6.8, GROUPS[*g].2, shape(*g)) }
                        Cell::Tick => p.plate([at - 4.2, y + 4.4, 8.4, 8.4], 1.2, None, Some((0.8, GREY))),
                        // Black for the first of them, grey for what follows.
                        Cell::Both(t, _) => { let own = wrap(t, LETTER, false, cols[i].1 * k - 7.0).len(); for (n, l) in lines(c, i).iter().enumerate() { p.text(at, y + 11.6 + n as f32 * 10.8, l, LETTER, false, if n < own { BLACK } else { GREY }, cols[i].2) } }
                        c => for (k, l) in lines(c, i).iter().enumerate() { p.text(at, y + 11.6 + k as f32 * 10.8, l, LETTER, matches!(c, Cell::Bold(_)), if matches!(c, Cell::Grey(_)) { GREY } else { BLACK }, cols[i].2) },
                    }
                    x += cols[i].1 * k;
                }
                p.line([left, y + h], [left + wide, y + h], 0.4, LINE, false);
                f.y += h;
            }
        }
    }
    f.y += 8.0;
}

// ------------------------------------------------------------------ what is in them

/// What a device is, for a person: the name of its driver, or that nobody knows yet.
fn what(d: &Value) -> String {
    let (maker, model, name) = (st(d, "maker"), st(d, "model"), st(d, "what"));
    if d["plain"] == true { return if model.to_lowercase().starts_with(&maker.to_lowercase()) { model } else { format!("{maker} {model}").trim().to_string() } }
    // "C4-APD120, C4-APD240, C4-APD277" is every size it comes in, not what hangs here.
    let model = if model.contains(',') || model.len() > 28 { String::new() } else { model };
    let known = |a: &str, b: &str| a.to_lowercase().contains(&b.to_lowercase());
    let mut t = if name.is_empty() { model.clone() } else { name };
    if !model.is_empty() && !known(&t, &model) { t = format!("{t}, {model}") }
    if !maker.is_empty() && !known(&t, &maker) { t = format!("{maker} {t}") }
    if t.is_empty() { "Model not known yet".into() } else { t }
}

/// Which lamps belong on one line: from each to the nearest one that is on it already.
pub(crate) fn chain(p: &[[f32; 2]]) -> Vec<(usize, usize)> {
    let far = |a: usize, b: usize| (p[a][0] - p[b][0]).powi(2) + (p[a][1] - p[b][1]).powi(2);
    let (mut on, mut rest, mut out) = (vec![0], (1..p.len()).collect::<Vec<_>>(), vec![]);
    while !rest.is_empty() {
        let Some((a, k)) = on.iter().flat_map(|a| (0..rest.len()).map(move |k| (*a, k))).min_by(|x, y| far(x.0, rest[x.1]).total_cmp(&far(y.0, rest[y.1]))) else { break };
        let b = rest.swap_remove(k);
        out.push((a, b));
        on.push(b);
    }
    out
}

/// The part of a sheet that the house is on.
pub(crate) fn used(b: &Value) -> Area {
    let mut x: Vec<Spot> = list(&b["rooms"]).iter().filter_map(|r| crate::blueprint::area(&r["area"])).flat_map(|a| [[a[0], a[1]], [a[2], a[3]]]).collect();
    for p in list(&b["pins"]) { for k in ["at", "switch"] { x.extend(spots(&p[k]).unwrap_or_default()) } }
    let box_ = x.iter().fold([1.0, 1.0, 0.0, 0.0], |b: Area, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    if box_[2] - box_[0] < 0.15 || box_[3] - box_[1] < 0.15 { ALL } else {
        // The outer walls, and a room beside them that nothing is in, stand outside of the outermost marks.
        let (x, y) = ((0.15 * (box_[2] - box_[0])).max(0.05), (0.15 * (box_[3] - box_[1])).max(0.05));
        [box_[0] - x, box_[1] - y, box_[2] + x, box_[3] + y].map(|v| v.clamp(0.0, 1.0))
    }
}
/// The same, as wide and as high as the place for it: the margins of the drawing stay away.
pub(crate) fn crop(b: &Value, size: Size, room: Size) -> Area {
    let mut a = used(b);
    // What is too narrow or too low for its place shows more of the sheet around it.
    let wanted = room.0 as f64 / room.1 as f64 * size.1 as f64 / size.0 as f64;
    let (w, h) = (a[2] - a[0], a[3] - a[1]);
    let (k, more) = if w / h < wanted { (0, h * wanted) } else { (1, w / wanted) };
    let more = more.min(1.0);
    let from = ((a[k] + a[k + 2]) / 2.0 - more / 2.0).clamp(0.0, 1.0 - more);
    (a[k], a[k + 2]) = (from, from + more);
    a
}

/// A sheet the way it is turned, with its drawing. `words`: where something is written on it.
pub(crate) struct Sheet { all: Sheets, page: usize, pub size: Size, pub photo: bool, pub words: Vec<Area> }
pub(crate) fn sheet(b: &Value) -> Option<Sheet> {
    let turn = b["turn"].as_i64().unwrap_or(0);
    let all = std::fs::read(st(b, "path")).ok().and_then(|f| Sheets::load(f).ok())?.turned(turn);
    let page = b["page"].as_u64().unwrap_or(1).max(1) as usize - 1;
    let size = *all.sizes().get(page)?;
    Some(Sheet { size, photo: matches!(all, Sheets::Picture(_)), words: crate::rooms::printed_on(&all, page, (turn.rem_euclid(360) / 90) as u8), all, page })
}
impl Sheet {
    /// A part of it, so many points wide on the paper, with `dpi` dots for an inch. A little lighter than it is, so that
    /// marks stand out: `ink` is how much of a hundred stays.
    pub(crate) fn draw(&self, part: Area, wide: f32, dpi: f64, ink: u32) -> Option<Pixels> {
        let across = ((wide as f64 / 72.0 * dpi) / (part[2] - part[0])).clamp(200.0, 20_000.0) as u32;
        let down = high(across, self.size);
        let px = [part[0] * across as f64, part[1] * down as f64, part[2] * across as f64, part[3] * down as f64].map(|v| v.round() as u32);
        let mut p = self.all.artist().draw(self.page, across, [px[0], px[1], px[2].max(px[0] + 1), px[3].max(px[1] + 1)])?;
        for c in p.rgba.chunks_exact_mut(4) { for v in &mut c[..3] { *v = 255 - ((255 - *v as u32) * ink / 100) as u8 } }
        Some(p)
    }
}

struct Thing { number: String, group: usize, name: String, lamps: Vec<Spot>, switch: Vec<Spot>, guess: bool }

/// One floor with everything on it. Answers how many of its places nobody has looked at yet.
fn floor(out: &mut Print, size: Size, house: &str, b: &Value, by: &HashMap<String, &Value>, numbers: &Numbers) -> usize {
    const SIDE: f32 = 232.0;
    let (wide, tall) = size;
    let mut things: Vec<Thing> = list(&b["pins"]).iter().filter_map(|p| {
        let (full, d) = (st(p, "full"), by.get(p["full"].as_str()?)?);
        Some(Thing { number: numbers.get(&full).into(), group: group(icon(d)), name: whole(Some(*d), &full), lamps: spots(&p["at"]).unwrap_or_default(), switch: spots(&p["switch"]).unwrap_or_default(), guess: p["guess"] == true })
    }).collect();
    things.sort_by_key(|t| (t.group, order(&t.number)));
    let guesses = things.iter().filter(|t| t.guess).count();
    let page = out.page(wide, tall);
    page.text(M, M + 14.0, &st(b, "name"), 19.0, true, BLACK, Side::Left);
    page.text(M + width(&st(b, "name"), 19.0, true) + 12.0, M + 14.0, house, 11.0, false, GREY, Side::Left);
    let (x, y, w, h) = (M, M + 28.0, wide - 2.0 * M - SIDE - 16.0, tall - 2.0 * M - 28.0 - 16.0);
    let sheet = sheet(b);
    let drawn = sheet.as_ref().and_then(|s| { let part = crop(b, s.size, (w, h)); Some((s.draw(part, w, 200.0, 58)?, part)) });
    let page = match &drawn {
        Some((p, part)) => {
            // As large as it fits: a sheet that is not as wide as its place leaves some of it free.
            let k = (w / p.wide as f32).min(h / p.high as f32);
            let (dw, dh) = (p.wide as f32 * k, p.high as f32 * k);
            let (dx, dy) = (x + (w - dw) / 2.0, y + (h - dh) / 2.0);
            out.picture(p, sheet.as_ref().is_some_and(|s| s.photo), [dx, dy, dw, dh]);
            let page = out.pages.last_mut().expect("begun above");
            marks(page, &things, [dx, dy, dw, dh], *part);
            page
        }
        None => { let page = out.pages.last_mut().expect("begun above"); page.text(x + w / 2.0, y + h / 2.0, "The drawing of this floor is not on this computer.", 12.0, false, GREY, Side::Middle); page }
    };
    page.plate([x, y, w, h], 0.0, None, Some((0.6, GREY)));
    // What is on it, beside it.
    let (left, right) = (wide - M - SIDE, wide - M);
    let groups = things.iter().map(|t| t.group).collect::<HashSet<_>>().len();
    let legend = 62.0;
    let line = ((h - legend - groups as f32 * 8.0) / (things.len() + groups).max(1) as f32).clamp(8.4, 14.5);
    let letter = (line * 0.64).min(8.8);
    let (mut at, mut last, mut shown) = (y, usize::MAX, 0);
    for t in &things {
        if at + line * 2.0 + 8.0 > y + h - legend { page.text(left, at + line * 0.7, &format!("and {} more: see the list of devices", things.len() - shown), letter, false, GREY, Side::Left); break }
        if t.group != last { at += if last == usize::MAX { 0.0 } else { 8.0 }; page.text(left, at + line * 0.62, GROUPS[t.group].0, letter + 0.6, true, GROUPS[t.group].2, Side::Left); page.line([left, at + line * 0.86], [right, at + line * 0.86], 0.5, LINE, false); at += line; last = t.group }
        let size = (line * 0.46).min(6.6);
        mark(page, left + extent(&t.number, size)[0] / 2.0, at + line / 2.0, &t.number, size, GROUPS[t.group].2, shape(t.group));
        let note = match (t.group, t.lamps.len()) { (0, n) if n > 1 => many(n, "lamp"), _ => String::new() };
        let edge = right - width(&note, letter, false) - 6.0;
        page.text(left + 34.0, at + line * 0.5 + letter * 0.35, &cut(&t.name, letter, false, edge - left - 34.0), letter, false, BLACK, Side::Left);
        page.text(right, at + line * 0.5 + letter * 0.35, &note, letter, false, GREY, Side::Right);
        at += line;
        shown += 1;
    }
    // How to read it.
    let foot = y + h - legend + 14.0;
    page.line([left, foot - 8.0], [right, foot - 8.0], 0.5, LINE, false);
    let mut row = foot + 4.0;
    for (s, t) in [(Shape::Lamp, "A lamp. Lamps with one number are one group"), (Shape::Switch, "The dimmer or switch of these lamps, in the wall")] { mark(page, left + 8.0, row, "L1", 6.2, GROUPS[0].2, s); page.text(left + 22.0, row + 2.8, t, 8.0, false, GREY, Side::Left); row += 15.0 }
    if guesses > 0 { page.text(left + 8.0, row + 3.0, "?", 11.0, true, BLACK, Side::Middle); page.text(left + 22.0, row + 2.8, "Nobody has looked at this place yet: check it first", 8.0, true, BLACK, Side::Left) }
    guesses
}

/// Everything that stands on a drawing. `part`: what of the sheet is shown.
fn marks(p: &mut Page, things: &[Thing], [x, y, w, h]: [f32; 4], part: Area) {
    const SIZE: f32 = 6.6;
    let at = |s: &Spot| [x + ((s[0] - part[0]) / (part[2] - part[0])) as f32 * w, y + ((s[1] - part[1]) / (part[3] - part[1])) as f32 * h];
    let inside = |a: &[f32; 2]| a[0] >= x && a[0] <= x + w && a[1] >= y && a[1] <= y + h;
    // The lines first, so that they go under the marks.
    for t in things {
        let l: Vec<[f32; 2]> = t.lamps.iter().map(&at).collect();
        let ink = GROUPS[t.group].2;
        if t.group == 0 { for (a, b) in chain(&l) { p.line(l[a], l[b], 0.9, ink, true) } }
        for s in t.switch.iter().map(&at) { if let Some(n) = l.iter().min_by(|a, b| ((a[0] - s[0]).powi(2) + (a[1] - s[1]).powi(2)).total_cmp(&((b[0] - s[0]).powi(2) + (b[1] - s[1]).powi(2)))) { p.line(s, *n, 0.9, ink, true) } }
    }
    let mut taken: Vec<[f32; 4]> = vec![];
    let hits = |t: &[[f32; 4]], r: [f32; 4]| t.iter().any(|o| r[0] < o[2] && o[0] < r[2] && r[1] < o[3] && o[1] < r[3]);
    // Lamps lie where they are. What else is too close to another mark steps aside, and a line shows where it belongs.
    for lamps in [true, false] {
        for t in things {
            let text = format!("{}{}", t.number, if t.guess { "?" } else { "" });
            let [mw, mh] = extent(&text, SIZE);
            let ink = GROUPS[t.group].2;
            let mine = t.lamps.iter().map(|s| (s, shape(t.group))).chain(t.switch.iter().map(|s| (s, Shape::Switch))).filter(|m| (m.1 == Shape::Lamp) == lamps);
            for (s, sh) in mine {
                let [cx, cy] = at(s);
                if !inside(&[cx, cy]) { continue }
                let around = |o: [f32; 2]| [cx + o[0] - mw / 2.0 - 0.8, cy + o[1] - mh / 2.0 - 0.8, cx + o[0] + mw / 2.0 + 0.8, cy + o[1] + mh / 2.0 + 0.8];
                let (dx, dy) = (mw + 3.0, mh + 2.5);
                let near = [[0.0, 0.0], [0.0, -dy], [0.0, dy], [dx, 0.0], [-dx, 0.0], [dx, -dy], [-dx, -dy], [dx, dy], [-dx, dy], [0.0, -2.0 * dy], [0.0, 2.0 * dy], [2.0 * dx, 0.0], [-2.0 * dx, 0.0]];
                let o = if lamps { [0.0; 2] } else { near.into_iter().find(|o| !hits(&taken, around(*o)) && inside(&[cx + o[0], cy + o[1]])).unwrap_or([0.0; 2]) };
                if o != [0.0; 2] { p.line([cx, cy], [cx + o[0], cy + o[1]], 0.9, ink, false); p.dot(cx, cy, 1.7, Some(ink), Some((0.5, WHITE))) }
                mark(p, cx + o[0], cy + o[1], &text, SIZE, ink, sh);
                taken.push(around(o));
            }
        }
    }
}

/// Every keypad as it looks on the wall, and what each of its buttons does.
fn keypads(f: &mut Flow, look: &Value, by: &HashMap<String, &Value>, numbers: &Numbers) {
    const PLATE: [f32; 2] = [70.0, 116.0];
    let all = list(&look["keypads"]);
    if all.is_empty() { return }
    f.begin("Keypads");
    let wide = (f.wide() - 22.0) / 2.0;
    let (top, mut col, mut y) = (f.y, 0, f.y);
    for k in all {
        let full = st(k, "full");
        let d = by.get(&full).copied().unwrap_or(&Value::Null);
        // The words beside it: the name on the button, and what it does with which lights.
        let mut words: Vec<(String, Vec<String>)> = vec![];
        for b in list(&k["keys"]) {
            let lights: Vec<&str> = list(&b["lights"]).iter().filter_map(Value::as_str).map(|l| numbers.get(l)).filter(|n| !n.is_empty()).collect();
            let which = match lights.len() { 0 => String::new(), 1..=6 => format!(" ({})", lights.join(", ")), n => format!(" ({n} lights)") };
            let when = match b["when"].as_str().unwrap_or("") { "" => String::new(), w if w == KEY_IS[1] => String::new(), w => format!(" when it is {w}") };
            let does = st(b, "does");
            let does = match (b["lights"].as_array().map_or(0, Vec::len), list(&b["lines"]).is_empty() && !does.starts_with("Scene ")) { (1, true) if does.ends_with(" on") || does.ends_with(" off") => format!("Turns {does}"), (1, true) => format!("Turns {does} on and off"), _ => does };
            words.push((st(b, "name"), wrap(&format!("{does}{which}{when}"), 8.0, false, wide - PLATE[0] - 14.0)));
        }
        let beside: f32 = words.iter().map(|w| 11.0 + w.1.len() as f32 * 9.6 + 4.0).sum();
        let tall = 32.0 + beside.max(PLATE[1]) + 20.0;
        if y + tall > f.end() { if col == 0 && y > top { (col, y) = (1, top) } else if y > top { f.next(", continued"); (col, y) = (0, top) } }
        let x = M + col as f32 * (wide + 22.0);
        let p = f.page();
        let n = numbers.get(&full).to_string();
        let w = extent(&n, 7.6)[0];
        if !n.is_empty() { mark(p, x + w / 2.0, y + 9.0, &n, 7.6, GROUPS[1].2, Shape::Thing) }
        let from = if n.is_empty() { x } else { x + w + 6.0 };
        p.text(from, y + 9.0, &cut(&whole(Some(d), &full), 10.5, true, x + wide - from), 10.5, true, BLACK, Side::Left);
        p.text(from, y + 19.5, &cut(&what(d), 7.8, false, x + wide - from), 7.8, false, GREY, Side::Left);
        plate(p, [x, y + 30.0, PLATE[0], PLATE[1]], list(&k["keys"]), k["places"].as_i64().unwrap_or(1).max(1));
        let mut at = y + 30.0;
        for (name, does) in &words {
            p.text(x + PLATE[0] + 14.0, at + 8.6, &cut(name, 8.6, true, wide - PLATE[0] - 14.0), 8.6, true, BLACK, Side::Left);
            for (i, l) in does.iter().enumerate() { p.text(x + PLATE[0] + 14.0, at + 18.4 + i as f32 * 9.6, l, 8.0, false, GREY, Side::Left) }
            at += 11.0 + does.len() as f32 * 9.6 + 4.0;
        }
        y += tall;
    }
    f.y = f.end();
}
/// An engraved line without its icons: the paper has no pictures of them, and says so in words.
/// The lines of an engraving, the way they were typed. None: there is none.
pub(crate) fn cut_in(key: &Value) -> Vec<String> { st(key, "engraving").split(" | ").map(bare).filter(|l| !l.is_empty()).collect() }
fn bare(line: &str) -> String {
    let mut t = line.to_string();
    while let Some((a, rest)) = t.clone().split_once("[icon ") { let Some((n, z)) = rest.split_once(']') else { break }; t = format!("{a}(icon {}){z}", n.trim()) }
    t.trim().to_string()
}
fn plate(p: &mut Page, [x, y, w, h]: [f32; 4], keys: &[Value], places: i64) {
    p.plate([x, y, w, h], 5.0, Some(WHITE), Some((1.0, GREY)));
    let (l, t, iw, ih) = (x + 9.0, y + 10.0, w - 18.0, h - 20.0);
    let one = ih / places as f32;
    let mut at = t;
    for k in keys {
        let tall = one * k["size"].as_i64().unwrap_or(1).max(1) as f32;
        p.plate([l, at + 0.9, iw, tall - 1.8], 2.0, Some([0.985, 0.985, 0.99]), Some((0.7, [0.6, 0.61, 0.64])));
        // The engraving as large as it fits, on two lines where the button is high enough.
        // What was typed as the engraving stands as it was typed: an upper and a lower line.
        let own = cut_in(k);
        let name = st(k, "name");
        let mut size = 7.0f32;
        let lines = loop { let v: Vec<String> = if own.is_empty() { wrap(&name, size, false, iw - 5.0) } else { own.clone() }; if own.iter().any(|l| width(l, size, false) > iw - 5.0) && size > 3.6 { size -= 0.3; continue } if (v.len() as f32 * size * 1.12 <= tall - 3.0 && v.len() <= 2) || size <= 3.6 { break v } size -= 0.3 };
        let from = at + tall / 2.0 - (lines.len() as f32 - 1.0) * size * 0.56 + size * 0.35;
        for (i, s) in lines.iter().take(2).enumerate() { p.text(l + iw / 2.0, from + i as f32 * size * 1.12, s, size, false, BLACK, Side::Middle) }
        at += tall;
    }
}

/// A rack in its true proportions, and beside it what stands where. The back has a page of its own when something is there.
fn rack(f: &mut Flow, r: &Value, by: &HashMap<String, &Value>, numbers: &Numbers) {
    const FACE: Ink = [0.955, 0.96, 0.967];
    const RIM: Ink = [0.42, 0.44, 0.47];
    let ink = |t: Tone| match t { Tone::Dark => [0.36, 0.38, 0.41], Tone::Edge => [0.74, 0.755, 0.775], Tone::Metal => [0.80, 0.815, 0.83], Tone::Glow => [0.62, 0.77, 0.90], Tone::Lamp => [0.30, 0.66, 0.43] };
    let (name, spaces) = (st(r, "name"), r["spaces"].as_i64().unwrap_or(racks::HIGH).max(1));
    let title = if name.to_lowercase().contains("rack") { name } else { format!("Rack: {name}") };
    let num = |g: &Value, k: &str| g[k].as_i64().unwrap_or(1);
    let mut first = true;
    for back in [false, true] {
        let mut all: Vec<&Value> = list(&r["gear"]).iter().filter(|g| (g["back"] == true) == back && num(g, "at") <= spaces).collect();
        if all.is_empty() { continue }
        all.sort_by_key(|g| -num(g, "at"));
        f.begin(&if back { format!("{title}, from the back") } else { title.clone() });
        let line = [Some(st(r, "room")).filter(|r| !r.is_empty()), Some(many(spaces as usize, "space")), Some("counted from the bottom".to_string())].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let y = f.y + 2.0;
        f.page().text(M, y, &line, 9.2, false, GREY, Side::Left);
        // 19 inches wide, 1.75 inches for a space.
        let top = f.y + 18.0;
        let u = ((f.end() - top - 4.0) / spaces as f32).min(17.5);
        let (x, w, bottom) = (M + 19.0, u * 19.0 / 1.75, top + u * spaces as f32);
        let rail = w * 0.04;
        let p = f.page();
        p.plate([x - 3.5, top - 3.5, w + 7.0, bottom - top + 7.0], 3.0, Some(WHITE), Some((1.1, RIM)));
        for side in [x, x + w - rail] { p.plate([side, top, rail, bottom - top], 0.0, Some([0.90, 0.905, 0.915]), None) }
        for n in 1..=spaces {
            let y = bottom - n as f32 * u;
            for side in [x + rail / 2.0, x + w - rail / 2.0] { for k in [0.18, 0.5, 0.82] { p.dot(side, y + k * u, 0.75, Some([0.62, 0.64, 0.67]), None) } }
            if n < spaces { p.line([x + rail, y], [x + w - rail, y], 0.3, [0.88, 0.885, 0.895], false) }
            for (at, side) in [(x - 7.0, Side::Right), (x + w + 7.0, Side::Left)] { p.text(at, y + u / 2.0 + 2.3, &n.to_string(), 6.4, false, GREY, side) }
        }
        let mut rows = vec![];
        for g in &all {
            let (at, size, kind) = (num(g, "at"), num(g, "size"), st(g, "kind"));
            let (y, h) = (bottom - (at + size - 1) as f32 * u, size as f32 * u);
            let letter = (u * 0.47).min(7.4);
            let guess = g["guess"] == true;
            let where_ = if size > 1 { format!("{at}-{}", at + size - 1) } else { at.to_string() };
            let held = list(&g["holds"]);
            if kind == "shelf" {
                let t = u * 0.18;
                p.plate([x, bottom - (at - 1) as f32 * u - t, w, t], 0.4, Some([0.70, 0.715, 0.735]), Some((0.5, RIM)));
                let one = (w - 2.0 * rail - 6.0 - 3.0 * held.len().saturating_sub(1) as f32) / held.len().max(1) as f32;
                let tall = (h - t - 2.0).min(u * 1.3);
                for (n, k) in held.iter().enumerate() {
                    let left = x + rail + 3.0 + n as f32 * (one + 3.0);
                    p.plate([left, bottom - (at - 1) as f32 * u - t - tall, one, tall], 1.4, Some(FACE), Some((0.6, RIM)));
                    p.text(left + one / 2.0, bottom - (at - 1) as f32 * u - t - tall / 2.0 + letter * 0.35, &cut(&st(k, "name"), letter, true, one - 4.0), letter, true, BLACK, Side::Middle);
                }
            } else {
                p.plate([x, y + 0.5, w, h - 1.0], 1.2, Some(FACE), Some((0.7, RIM)));
                for m in racks::front(&kind, size) {
                    match m {
                        Mark::Box([a, b, c, d], t) => p.plate([x + rail + a * (w - 2.0 * rail), y + b * u, c * (w - 2.0 * rail), d * u], 0.0, Some(ink(t)), None),
                        Mark::Dot(a, b, d, t) => p.dot(x + rail + a * (w - 2.0 * rail), y + b * u, d * u, Some(ink(t)), (t == Tone::Metal).then_some((0.5, RIM))),
                    }
                }
                // Its number first: that is what the other lists call it.
                let (n, own) = (numbers.get(&st(g, "full")).to_string(), st(g, "own"));
                let plain = matches!(kind.as_str(), "blank" | "vent" | "brush") && own.is_empty();
                let mut left = x + rail + 4.0;
                if !n.is_empty() { let e = extent(&n, letter * 0.84)[0]; mark(p, left + e / 2.0, y + h / 2.0, &n, letter * 0.84, GROUPS[by.get(&st(g, "full")).map_or(GROUPS.len() - 1, |d| group(icon(d)))].2, Shape::Thing); left += e + 3.5 }
                let part = match kind.as_str() { "patch panel" => 0.35, "vent" | "brush" | "blank" => 0.95, "drawer" => 0.7, _ => racks::NAMED };
                if !plain { p.text(left, y + h / 2.0 + letter * 0.35, &cut(&format!("{}{}", st(g, "name"), if guess { " ?" } else { "" }), letter, true, x + rail + (w - 2.0 * rail) * part - left - 2.0), letter, true, BLACK, Side::Left) }
            }
            // Plates stand below, all together.
            if matches!(kind.as_str(), "blank" | "vent") && st(g, "own").is_empty() { continue }
            let what_is = |full: &str| by.get(full).map_or(String::new(), |d| what(d));
            let no = |full: &str| { let n = numbers.get(full); if n.is_empty() { Cell::Text(String::new()) } else { Cell::Mark(n.into(), by.get(full).map_or(GROUPS.len() - 1, |d| group(icon(d)))) } };
            let full = st(g, "full");
            let high = format!("{size}U{}", if guess { "?" } else { "" });
            rows.push(Row::Cells(vec![Cell::Text(where_), no(&full), Cell::Bold(st(g, "name")), Cell::Grey(if g["gone"] == true { "Not in the plan".into() } else { what_is(&full) }), Cell::Text(high), Cell::Tick]));
            for k in held { let full = st(k, "full"); rows.push(Row::Cells(vec![Cell::Text(String::new()), no(&full), Cell::Text(format!("- {}", st(k, "name"))), Cell::Grey(what_is(&full)), Cell::Text(String::new()), Cell::Tick])) }
        }
        let guess = all.iter().any(|g| g["guess"] == true);
        (f.left, f.y) = (x + w + 34.0, top - 6.0);
        if !rows.is_empty() { table(f, vec![Col("Space", 34.0, Side::Left), Col("No.", 30.0, Side::Left), Col("What", 84.0, Side::Left), Col("Maker and model", 96.0, Side::Left), Col("High", 25.0, Side::Left), Col("In", 18.0, Side::Middle)], rows) }
        // What has to be brought along, front and back together.
        if first {
            let mut parts: Vec<(usize, i64, usize)> = vec![];
            for g in list(&r["gear"]) { if let Some(i) = racks::PARTS.iter().position(|p| p.key == st(g, "part")) { if racks::PARTS[i].key == "other" { continue } let size = num(g, "size"); match parts.iter_mut().find(|p| (p.0, p.1) == (i, size)) { Some(p) => p.2 += 1, None => parts.push((i, size, 1)) } } }
            parts.sort();
            if !parts.is_empty() {
                f.heading("Parts to bring");
                for (i, size, n) in parts {
                    // One of them, or several.
                    let name = match (racks::PARTS[i].key, n) { ("shelf", 1) => "shelf".into(), ("shelf", _) => "shelves".into(), ("fan", 1) => "fan unit".into(), ("fan", _) => "fan units".into(), (_, 1) => racks::PARTS[i].name.to_lowercase(), _ => format!("{}s", racks::PARTS[i].name.to_lowercase()) };
                    f.point(true, &format!("{n} {name}, {size}U"), "")
                }
            }
        }
        if guess { f.y += 10.0; f.point(false, "With a question mark: nobody has said yet how high it is.", "Look at the device before the rack is built.") }
        first = false;
    }
}

/// A table that is torn apart only when it is longer than a page: the ports of one device are read together.
fn together(f: &mut Flow, cols: Vec<Col>, rows: Vec<Row>) {
    let mut alone = Flow::new(f.size);
    alone.begin("");
    let top = alone.y;
    table(&mut alone, cols.clone(), rows.clone());
    if alone.out.pages.len() == 1 && f.y > top { f.room(alone.y - top); }
    table(f, cols, rows);
}
/// What is plugged in where: the ports, the outlets, and a list of the labels for both ends of every cable. Each only when
/// the plan has something of it.
fn sockets(f: &mut Flow, look: &Value, by: &HashMap<String, &Value>, numbers: &Numbers) {
    let Ok(all) = serde_json::from_value::<Ports>(look["ports"].clone()) else { return };
    let has = |k: ports::Kind| all.papers.iter().any(|p| p == k.code());
    let (net, power) = (ports::Kind::Network.code(), ports::Kind::Power.code());
    let head = |g: &Gear, count: usize, guess: bool, word: &str| {
        let count = format!("{count} {word}{}{}", if count == 1 { "" } else { "s" }, if guess { "?" } else { "" });
        Row::Head([format!("{}  {}", g.number, g.name).trim().to_string(), g.room.clone(), g.model.clone(), count].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "))
    };
    // "Kitchen TV", and below it "through Patch Panel 12".
    let on = |s: &Socket| {
        let at = [", through ", ", with nothing ", ", which nothing "].iter().filter_map(|w| s.says.find(w)).min().unwrap_or(s.says.len());
        (s.says[..at].to_string(), Some(s.says[at..].trim_start_matches(", ").to_string()).filter(|m| !m.is_empty()))
    };
    let text = |t: &str| if t.is_empty() { Cell::Free } else { Cell::Text(t.into()) };
    let label = |t: &str| if t.is_empty() { Cell::Free } else { Cell::Bold(t.into()) };
    // What is wrong with one of them, and what to say about a number that is a guess.
    let mut told: HashSet<(String, String)> = HashSet::new();
    let mut after = |f: &mut Flow, g: &Gear, kind: &str, guess: bool| {
        told.insert((g.full.clone(), kind.into()));
        let mine: Vec<&ports::Problem> = all.problems.iter().filter(|p| p.kind == kind && p.full == g.full).collect();
        if guess || !mine.is_empty() { f.y -= 2.0 }
        if guess { f.point(false, "With a question mark: nobody has said yet how many it has.", "Look at the device before you label it.") }
        for p in &mine { f.point(true, &p.text, "") }
        if guess || !mine.is_empty() { f.y += 14.0 }
    };

    if has(ports::Kind::Network) {
        // Access points stand in the tables of the switches.
        let of = |g: &&Gear| match g.role.as_str() { "modem" | "router" | "switch" => true, "" => g.sockets.iter().filter(|s| s.kind == net && s.way != "in").count() > 1, _ => false };
        let (hands, panels): (Vec<&Gear>, Vec<&Gear>) = (all.gear.iter().filter(of).collect(), all.gear.iter().filter(|g| g.role == "patch panel").collect());
        if !hands.is_empty() || !panels.is_empty() { f.begin("Network ports") }
        for g in hands {
            let rows = std::iter::once(head(g, g.ports, g.guess_ports, "port")).chain(g.sockets.iter().filter(|s| s.kind == net).map(|s| {
                let (what, more) = on(s);
                let more: Vec<String> = more.into_iter().chain(Some(s.note.clone()).filter(|n| !n.is_empty())).collect();
                Row::Cells(vec![Cell::Text(if s.short.is_empty() { s.name.clone() } else { s.short.clone() }), label(&s.label), if what.is_empty() { Cell::Free } else { Cell::Both(what, more) }, text(&s.far.room), text(&s.wire), Cell::Tick])
            })).collect();
            together(f, vec![Col("Port", 38.0, Side::Left), Col("Label", 128.0, Side::Left), Col("What", 184.0, Side::Left), Col("Where", 96.0, Side::Left), Col("Cable", 44.0, Side::Left), Col("Done", 32.0, Side::Middle)], rows);
            after(f, g, net, g.guess_ports);
        }
        for g in panels {
            let mut rows = vec![head(g, g.ports, g.guess_ports, "port")];
            for p in g.sockets.chunks(2).filter(|p| p.len() == 2) {
                let (come, go) = (&p[0], &p[1]);
                let (what, more) = on(go);
                let more: Vec<String> = more.into_iter().chain([&go.note, &come.note].into_iter().filter(|n| !n.is_empty()).cloned()).collect();
                let wires: Vec<&str> = [come.wire.as_str(), go.wire.as_str()].into_iter().filter(|w| !w.is_empty()).collect();
                rows.push(Row::Cells(vec![Cell::Text(come.short.clone()), label(&go.label), if what.is_empty() && more.is_empty() { Cell::Free } else { Cell::Both(what, more) }, text(&go.far.room), text(if come.free { "" } else { &come.text }), text(&wires.join(", ")), Cell::Tick]));
            }
            together(f, vec![Col("Port", 38.0, Side::Left), Col("Label", 112.0, Side::Left), Col("What", 144.0, Side::Left), Col("Where", 82.0, Side::Left), Col("Fed by", 62.0, Side::Left), Col("Cable", 56.0, Side::Left), Col("Done", 32.0, Side::Middle)], rows);
            after(f, g, net, g.guess_ports);
        }
    }

    if has(ports::Kind::Power) && all.gear.iter().any(|g| g.outlets > 0) {
        f.begin("Power outlets");
        for g in all.gear.iter().filter(|g| g.outlets > 0) {
            let rows = std::iter::once(head(g, g.outlets, g.guess_outlets, "outlet")).chain(g.sockets.iter().filter(|s| s.kind == power).map(|s| {
                let (what, more) = on(s);
                let with: Vec<String> = s.restarts.iter().skip(1).map(|r| whole(by.get(r).copied(), r)).collect();
                let more: Vec<String> = more.into_iter().chain(Some(s.note.clone()).filter(|n| !n.is_empty())).chain((!with.is_empty()).then(|| format!("Restarts with it: {}", with.join(", ")))).collect();
                Row::Cells(vec![Cell::Text(s.short.clone()), label(&s.label), if what.is_empty() { Cell::Free } else { Cell::Both(what, more) }, text(&s.far.room), text(&s.wire), Cell::Tick])
            })).collect();
            together(f, vec![Col("Outlet", 38.0, Side::Left), Col("Label", 128.0, Side::Left), Col("What", 184.0, Side::Left), Col("Where", 96.0, Side::Left), Col("Cable", 44.0, Side::Left), Col("Done", 32.0, Side::Middle)], rows);
            after(f, g, power, g.guess_outlets);
        }
    }

    // Every cable once, in the order of the gear and its ports: so they can be typed or printed one after the other.
    let mut seen: HashSet<usize> = HashSet::new();
    let mut rows = vec![];
    for g in &all.gear {
        let mine: Vec<&Socket> = g.sockets.iter().filter(|s| s.from && s.cable.is_some_and(|c| seen.insert(c))).collect();
        if !mine.is_empty() { rows.push(Row::Head(format!("{}  {}", g.number, g.name).trim().to_string())) }
        rows.extend(mine.iter().map(|s| Row::Cells(vec![Cell::Text(s.wire.clone()), Cell::Bold(s.label.clone()), Cell::Bold(s.label_there.clone()), Cell::Tick])));
    }
    // Those that found no port are pulled too.
    let mut lost = vec![];
    for (i, j) in list(&look["joined"]).iter().enumerate().filter(|(_, j)| ports::Kind::of(&st(j, "kind")).is_some() && j["cable"].as_u64().is_some_and(|c| !seen.contains(&(c as usize)))) {
        lost.push(Row::Cells(vec![Cell::Text(numbers.wire(i).unwrap_or("").into()), Cell::Bold(list(&j["labels"]).first().map(say).unwrap_or_default()), Cell::Bold(list(&j["labels"]).get(1).map(say).unwrap_or_default()), Cell::Tick]));
    }
    if !lost.is_empty() { rows.push(Row::Head("Without a port or an outlet of their own".into())); rows.extend(lost) }
    // What is wrong and stands under no table: between two things that have none.
    let rest: Vec<&ports::Problem> = all.problems.iter().filter(|p| !told.contains(&(p.full.clone(), p.kind.clone()))).collect();
    if rows.is_empty() && rest.is_empty() { return }
    f.begin("Labels");
    if !rows.is_empty() {
        table(f, vec![Col("Cable", 44.0, Side::Left), Col("On the port or outlet", 210.0, Side::Left), Col("At the other end", 210.0, Side::Left), Col("Done", 32.0, Side::Middle)], rows);
    }
    if !rest.is_empty() { f.heading("Look at this first"); for p in rest { f.point(true, &p.text, "") } }
}

/// The day, the way it is written there.
pub fn today(country: &str) -> String { chrono::Local::now().format(if paper(country).0 .0 == 612.0 { "%B %-d, %Y" } else { "%-d %B %Y" }).to_string() }

/// The papers of a plan. `look`: what the op of that name answers. Answers with the file, and what is on which page.
pub fn draw(look: &Value, country: &str, day: &str, numbers: &Numbers) -> (Vec<u8>, Vec<(String, usize)>) {
    c4_letters::house(&look.to_string());
    let (lists, plans) = paper(country);
    let house = st(look, "house");
    let by: HashMap<String, &Value> = devices(look).map(|d| (st(d, "full"), d)).collect();
    let of = |d: &Value| group(icon(d));
    let mut f = Flow::new(lists);
    let mut guesses = 0;
    for b in list(&look["blueprints"]) {
        f.contents.push((format!("Floor plan: {}", st(b, "name")), f.out.pages.len()));
        guesses += floor(&mut f.out, plans, &house, b, &by, numbers);
    }
    keypads(&mut f, look, &by, numbers);

    // Every light with its lamps, and the keypads that are about it: a button for the whole house is not.
    let mut lamps: HashMap<String, (usize, bool)> = HashMap::new();
    for p in list(&look["blueprints"]).iter().flat_map(|b| list(&b["pins"])) { let e = lamps.entry(st(p, "full")).or_default(); e.0 += list(&p["at"]).len(); e.1 |= !list(&p["switch"]).is_empty() }
    let mut lights: Vec<&Value> = devices(look).filter(|d| of(d) == 0).collect();
    lights.sort_by_key(|d| order(numbers.get(&st(d, "full"))));
    if !lights.is_empty() {
        f.begin("Lights");
        let rows: Vec<Row> = lights.iter().map(|d| {
            let full = st(d, "full");
            let mut keys: Vec<&str> = list(&look["keypads"]).iter().filter(|k| list(&k["keys"]).iter().any(|b| { let l = list(&b["lights"]); l.len() <= 5 && l.iter().any(|x| x.as_str() == Some(&full)) })).map(|k| numbers.get(k["full"].as_str().unwrap_or(""))).collect();
            keys.sort_by_key(|k| order(k));
            let (n, wall) = lamps.get(&full).copied().unwrap_or_default();
            Row::Cells(vec![Cell::Mark(numbers.get(&full).into(), 0), Cell::Bold(whole(Some(*d), &full)), Cell::Text(if n > 0 { n.to_string() } else { String::new() }), Cell::Text(d["watts"].as_i64().map_or(String::new(), |w| w.to_string())), Cell::Grey(what(d)), Cell::Text(if wall { "On the plan".into() } else { String::new() }), Cell::Text(keys.join(", ")), Cell::Tick, Cell::Tick])
        }).collect();
        table(&mut f, vec![Col("No.", 30.0, Side::Left), Col("Light", 122.0, Side::Left), Col("Lamps", 34.0, Side::Right), Col("Watts", 36.0, Side::Right), Col("Dimmer", 128.0, Side::Left), Col("Its switch", 52.0, Side::Left), Col("Keypads", 62.0, Side::Left), Col("Wired", 34.0, Side::Middle), Col("Tested", 36.0, Side::Middle)], rows);
    }

    f.begin("Devices by room");
    let mut rows = vec![];
    for (_, r) in rooms(look) {
        let here = list(&r["devices"]);
        if here.is_empty() { continue }
        rows.push(Row::Head(st(r, "name")));
        for d in here { rows.push(Row::Cells(vec![Cell::Mark(numbers.get(&st(d, "full")).into(), of(d)), Cell::Bold(st(d, "name")), Cell::Grey(what(d)), Cell::Text(st(d, "address")), Cell::Tick, Cell::Tick, Cell::Tick])) }
    }
    table(&mut f, vec![Col("No.", 34.0, Side::Left), Col("Device", 122.0, Side::Left), Col("What it is", 178.0, Side::Left), Col("Address", 84.0, Side::Left), Col("Mounted", 40.0, Side::Middle), Col("Wired", 38.0, Side::Middle), Col("Tested", 38.0, Side::Middle)], rows);

    for r in list(&look["racks"]) { rack(&mut f, r, &by, numbers) }
    sockets(&mut f, look, &by, numbers);

    let mut wires: Vec<(usize, &Value)> = list(&look["joined"]).iter().enumerate().filter(|(i, _)| numbers.cable.contains_key(i)).collect();
    wires.sort_by_key(|(i, _)| order(&numbers.cable[i]));
    if !wires.is_empty() {
        f.begin("Cables");
        let end = |full: String| { let n = numbers.get(&full); let name = whole(by.get(&full).copied(), &full); if n.is_empty() { name } else { format!("{n}  {name}") } };
        // Both sides of a port of a patch panel are one port.
        let hole = |full: &str, name: String| if by.get(full).is_some_and(|d| d["role"] == "patch panel") { name.trim_end_matches(" in").trim_end_matches(" out").to_string() } else { name };
        let rows: Vec<Row> = wires.iter().map(|(i, j)| Row::Cells(vec![Cell::Bold(numbers.cable[i].clone()), Cell::Text(end(st(j, "from"))), Cell::Grey(hole(&st(j, "from"), st(j, "out"))), Cell::Text(end(st(j, "to"))), Cell::Grey(hole(&st(j, "to"), st(j, "into"))), Cell::Text(wire(&st(j, "kind")).unwrap_or("").into()), Cell::Tick, Cell::Tick])).collect();
        table(&mut f, vec![Col("No.", 30.0, Side::Left), Col("From", 110.0, Side::Left), Col("Output", 72.0, Side::Left), Col("To", 110.0, Side::Left), Col("Input", 72.0, Side::Left), Col("Cable", 70.0, Side::Left), Col("Pulled", 36.0, Side::Middle), Col("Tested", 36.0, Side::Middle)], rows);
    }

    // The first page says what is where: so it is written last, and once more when it needed more than one page.
    let mut ahead = 1;
    let front = loop {
        let front = first(look, lists, &house, day, &f.contents, ahead, guesses, numbers);
        if front.out.pages.len() == ahead { break front }
        ahead = front.out.pages.len();
    };
    let mut contents = vec![("Overview".to_string(), 1)];
    contents.extend(f.contents.iter().map(|(t, n)| (t.clone(), n + ahead + 1)));
    let mut out = f.out;
    out.pages.splice(0..0, front.out.pages);
    let n = out.pages.len();
    for (i, p) in out.pages.iter_mut().enumerate() {
        let y = p.high - M + 10.0;
        p.text(M, y, &format!("{house}, {day}"), 7.8, false, GREY, Side::Left);
        p.text(p.wide - M, y, &format!("{} of {n}", i + 1), 7.8, false, GREY, Side::Right);
    }
    (out.finish(&format!("{house}: papers for the job")), contents)
}

#[allow(clippy::too_many_arguments)]
fn first(look: &Value, size: Size, house: &str, day: &str, contents: &[(String, usize)], ahead: usize, guesses: usize, numbers: &Numbers) -> Flow {
    let mut f = Flow::new(size);
    f.title = house.into();
    let wide = f.wide();
    let p = f.out.page(size.0, size.1);
    p.text(M, M + 22.0, &cut(house, 25.0, true, wide), 25.0, true, BLACK, Side::Left);
    let count = |k: &str, w: &str| look["counts"][k].as_u64().filter(|n| *n > 0).map(|n| many(n as usize, w));
    let line: Vec<String> = [Some(st(look, "city")).filter(|c| !c.is_empty()), Some(day.to_string())].into_iter().flatten().collect();
    p.text(M, M + 40.0, &line.join(", "), 10.5, false, GREY, Side::Left);
    p.text(M, M + 55.0, &[count("rooms", "room"), count("devices", "device"), count("keypads", "keypad"), count("scenes", "scene")].into_iter().flatten().collect::<Vec<_>>().join(", "), 10.5, false, GREY, Side::Left);
    f.y = M + 58.0;
    // Whose house it is, and where the van has to go.
    let to: Vec<String> = [["customer", "phone"].map(|k| st(&look["for"], k)).into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "), st(&look["for"], "address")].into_iter().filter(|t| !t.is_empty()).collect();
    for l in to.iter().flat_map(|t| wrap(t, 11.5, true, wide)) { let y = f.y + 13.0; f.page().text(M, y, &l, 11.5, true, BLACK, Side::Left); f.y += 15.0 }
    f.heading("In here");
    for (t, n) in contents {
        f.room(16.0);
        let y = f.y;
        let p = f.page();
        p.text(M, y + 11.5, &cut(t, 9.8, false, wide - 40.0), 9.8, false, BLACK, Side::Left);
        p.text(M + wide, y + 11.5, &(n + ahead + 1).to_string(), 9.8, true, BLACK, Side::Right);
        p.line([M, y + 16.0], [M + wide, y + 16.0], 0.4, LINE, false);
        f.y += 16.0;
    }
    // What the numbers begin with, of those that are used here.
    let used: HashSet<String> = numbers.device.values().map(|n| order(n).0).collect();
    let mut x = M;
    f.heading("The numbers");
    f.room(20.0);
    for (l, name, icons) in LETTERS.iter().filter(|l| used.contains(l.0)) {
        let g = icons.first().map_or(GROUPS.len() - 1, |i| group(i));
        let (m, w) = (extent(l, 6.8)[0], width(name, 9.2, false));
        if x + m + w + 6.0 > M + wide { x = M; f.y += 17.0; }
        let y = f.y;
        let p = f.page();
        mark(p, x + m / 2.0, y + 11.0, l, 6.8, GROUPS[g].2, shape(g));
        p.text(x + m + 5.0, y + 14.2, name, 9.2, false, BLACK, Side::Left);
        x += m + w + 20.0;
    }
    f.y += 18.0;
    let known = crate::look::devices(look);
    let waiting: Vec<String> = list(&look["waiting"]).iter().filter_map(Value::as_str).map(|n| whole(known.get(n).copied(), n)).collect();
    let todo = list(&look["todo"]);
    if !waiting.is_empty() || !todo.is_empty() || guesses > 0 {
        f.heading("To do");
        if guesses > 0 { f.point(true, &format!("{} on the floor plans nobody has looked at yet. They have a question mark.", if guesses == 1 { "One place".into() } else { format!("{guesses} places") }), "") }
        if !waiting.is_empty() { f.point(true, "Find out the exact model of these, and choose their drivers", &waiting.join(", ")) }
        for t in todo { let with: Vec<String> = list(&t["with"]).iter().map(|n| { let n = say(n); whole(known.get(n.as_str()).copied(), &n) }).collect(); f.point(true, &st(t, "what"), &with.join(", ")) }
    }
    let notes = st(look, "notes");
    if !notes.trim().is_empty() {
        f.heading("Notes");
        for l in notes.lines().map(str::trim).filter(|l| !l.is_empty()) { f.point(false, l, "") }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_look() -> Value {
        let d = |full: &str, key: &str, icon: &str| json!({ "full": full, "name": full.split('/').nth(1), "key": key, "icon": icon, "maker": "", "model": "", "what": "Thing", "address": "" });
        json!({ "house": "Test House", "city": "", "notes": "One thing.\nAnother.", "counts": { "rooms": 2 }, "waiting": ["Den/TV"], "todo": [{ "kind": "address", "what": "Give them their address", "with": ["Den/Player"] }],
            "floors": [{ "name": "Main", "rooms": [{ "name": "Kitchen", "devices": [d("Kitchen/Cans", "", "light"), d("Kitchen/Pendants", "L1", "light"), d("Kitchen/Keypad", "", "keypad")] }, { "name": "Den", "devices": [d("Den/TV", "TV-3", "tv"), d("Den/Player", "", "media-player"), d("Den/Second TV", "", "tv")] }] }],
            "joined": [{ "from": "Den/Player", "out": "HDMI Out", "to": "Den/TV", "into": "HDMI 1", "kind": "HDMI", "room": false, "key": "", "cable": 0 }, { "from": "Kitchen/Keypad", "out": "Cans", "to": "Kitchen/Cans", "into": "Toggle", "kind": "BUTTON_LINK", "room": false }],
            "keypads": [{ "full": "Kitchen/Keypad", "name": "Keypad", "room": "Kitchen", "places": 3, "keys": [{ "name": "Cans", "size": 1, "does": "Cans", "lights": ["Kitchen/Cans"], "when": "" }, { "name": "Welcome Home", "engraving": "Hello | House", "size": 2, "does": "Scene Welcome", "lights": ["Kitchen/Cans", "Kitchen/Pendants"], "when": "tapped" }] }],
            "blueprints": [{ "name": "Main Floor", "path": "/nowhere.pdf", "page": 1, "turn": 0, "rooms": [], "pins": [{ "full": "Kitchen/Cans", "at": [[0.2, 0.2], [0.4, 0.2]], "switch": [], "guess": true }] }] })
    }

    #[test]
    fn a_number_stays_with_its_device() {
        let mut look = a_look();
        let n = Numbers::of(&look);
        // What has a number keeps it, and the others get the next free ones.
        assert_eq!(["Kitchen/Cans", "Kitchen/Pendants", "Kitchen/Keypad", "Den/TV", "Den/Player", "Den/Second TV"].map(|d| n.get(d)), ["L2", "L1", "K1", "TV-3", "AV1", "TV4"]);
        assert_eq!((n.cable.len(), n.cable[&0].as_str()), (1, "W1"));
        let mut plan = json!({ "devices": [{ "name": "Cans", "room": "Kitchen" }, { "name": "Pendants", "room": "Kitchen", "key": "L1" }], "cables": [{ "from": "Player", "to": "TV" }] });
        assert_eq!(n.keep(&mut plan), 2);
        assert_eq!((&plan["devices"][0]["key"], &plan["devices"][1]["key"], &plan["cables"][0]["key"]), (&json!("L2"), &json!("L1"), &json!("W1")));
        assert_eq!(n.keep(&mut plan), 0);
        // A dimmer module in the rack is no lamp.
        look["floors"][0]["rooms"][1]["devices"][1] = json!({ "full": "Den/Module", "name": "Module", "icon": "light", "module": true });
        assert_eq!(Numbers::of(&look).get("Den/Module"), "DM1");
        // A number that two devices have says nothing.
        look["floors"][0]["rooms"][0]["devices"][0]["key"] = json!("L1");
        let n = Numbers::of(&look);
        assert_eq!([n.get("Kitchen/Cans"), n.get("Kitchen/Pendants")], ["L2", "L3"]);
    }

    // A reader of the text layer (an AI, or a plain text taker) must see each room heading right before the devices
    // under it, never grouped away from them, so it can tell which room a device belongs to.
    #[test]
    fn each_room_heading_comes_before_its_devices() {
        let mut look = a_look();
        let d = |full: &str, name: &str| json!({ "full": full, "name": name, "key": "", "icon": "tv", "maker": "", "model": "", "what": "Thing", "address": "" });
        let room = |name: &str, devs: &[&str]| json!({ "name": name, "devices": devs.iter().map(|n| d(&format!("{name}/{n}"), n)).collect::<Vec<_>>() });
        // Enough rooms and devices that several rooms share one "Devices by room" page.
        look["floors"][0]["rooms"] = json!([room("Kitchen", &["Toaster", "Blender"]), room("Den", &["Sofa", "Lamp"]), room("Living", &["Couch", "Rug"]), room("Bedroom", &["Bed", "Nightstand"])]);
        let (pdf, _) = draw(&look, "US", "December 23, 2026", &Numbers::of(&look));
        let words = c4_area_docs::pdf::words(&c4_area_docs::pdf::load(pdf).unwrap());
        let page = words.iter().find(|w| w.contains("Devices by room") && w.contains("What it is")).expect("the devices-by-room page");
        // Each heading stands immediately before its own devices, in top-to-bottom order.
        let order = ["Kitchen", "Toaster", "Blender", "Den", "Sofa", "Lamp", "Living", "Couch", "Rug", "Bedroom", "Bed", "Nightstand"];
        let mut at = 0;
        for word in order { let i = page[at..].find(word).map(|k| at + k).unwrap_or_else(|| panic!("{word} not after the one before it in: {page}")); at = i + word.len(); }
    }

    #[test]
    fn everything_is_on_the_papers() {
        let look = a_look();
        let (pdf, contents) = draw(&look, "US", "December 23, 2026", &Numbers::of(&look));
        let read = c4_area_docs::pdf::load(pdf).unwrap();
        let words = c4_area_docs::pdf::words(&read);
        assert_eq!(contents.iter().map(|c| (c.0.as_str(), c.1)).collect::<Vec<_>>(), [("Overview", 1), ("Floor plan: Main Floor", 2), ("Keypads", 3), ("Lights", 4), ("Devices by room", 5), ("Cables", 6)]);
        assert_eq!(words.len(), 6);
        for (page, text) in [(0, "Another."), (0, "One place on the floor plans"), (1, "not on this computer"), (2, "when it is tapped"), (2, "(L2, L1)"), (2, "Turns Cans on and off (L2)"), (3, "Kitchen Pendants"), (4, "TV-3"), (5, "HDMI Out"), (5, "6 of 6")] { assert!(words[page].contains(text), "{page} {text}: {}", words[page]) }
        // The keypad stands as it is engraved, not as its buttons are called.
        assert!(words[2].contains("Hello") && words[2].contains("House"), "{}", words[2]);
        // Whose house it is stands on the first page, when somebody said it.
        assert!(!words[0].contains("Lakeview"));
        let mut told = a_look();
        told["for"] = json!({ "customer": "Pat Example", "phone": "555-0100", "address": "12 Lakeview Road, Springfield" });
        let first = &c4_area_docs::pdf::words(&c4_area_docs::pdf::load(draw(&told, "US", "December 23, 2026", &Numbers::of(&told)).0).unwrap())[0];
        assert!(first.contains("Pat Example, 555-0100") && first.contains("12 Lakeview Road, Springfield"), "{first}");
        // A link between a key and a light is no cable.
        assert!(!words[5].contains("Toggle"));
    }

    #[test]
    fn a_rack_with_its_list() {
        let mut look = a_look();
        let g = |at: i64, size: i64, kind: &str, part: &str, name: &str, full: &str| json!({ "at": at, "size": size, "kind": kind, "part": part, "name": name, "full": full, "own": "", "holds": [], "back": false, "guess": full.ends_with("TV") });
        let mut shelf = g(8, 2, "shelf", "shelf", "Shelf", "");
        shelf["holds"] = json!([{ "name": "Player", "full": "Den/Player" }, { "name": "Modem", "full": "" }]);
        let mut strip = g(3, 1, "power", "power", "Strip", "");
        strip["back"] = json!(true);
        look["racks"] = json!([{ "name": "Main", "room": "Den", "spaces": 10, "gear": [g(10, 1, "patch panel", "patch panel", "Patch panel", ""), shelf, g(4, 3, "receiver", "", "TV", "Den/TV"), g(7, 1, "vent", "vent", "Vent plate", ""), g(3, 1, "vent", "vent", "Vent plate", ""), strip] }]);
        let (pdf, contents) = draw(&look, "US", "today", &Numbers::of(&look));
        assert_eq!(contents.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["Overview", "Floor plan: Main Floor", "Keypads", "Lights", "Devices by room", "Rack: Main", "Rack: Main, from the back", "Cables"]);
        let text = c4_area_docs::pdf::words(&c4_area_docs::pdf::load(pdf).unwrap())[contents[5].1 - 1].clone();
        for t in ["Den, 10 spaces", "4-6", "TV ?", "3U?", "- Player", "Modem", "AV1", "1 patch panel, 1U", "2 vent plates, 1U", "1 power strip, 1U", "1 shelf, 2U"] { assert!(text.contains(t), "{t} is not in {text}") }
        // A plan without a rack has no such page.
        assert!(!draw(&a_look(), "US", "today", &Numbers::of(&look)).1.iter().any(|c| c.0.contains("Rack")));
    }

    #[test]
    fn a_house_fills_its_place() {
        let b = json!({ "rooms": [{ "area": [0.4, 0.4, 0.6, 0.6] }], "pins": [] });
        let a = crop(&b, (1000.0, 1000.0), (800.0, 400.0));
        // Twice as wide as high, and the house still in the middle of it.
        assert!(((a[2] - a[0]) / (a[3] - a[1]) - 2.0).abs() < 0.01 && (a[0] + a[2] - 1.0).abs() < 0.01 && a[1] < 0.4 && a[3] > 0.6, "{a:?}");
        assert_eq!(crop(&json!({ "rooms": [], "pins": [] }), (1000.0, 500.0), (800.0, 400.0)), ALL);
        // #52: the marks reach to 0.2 and 0.8, and the outer wall around them stands on the paper too.
        let b = json!({ "rooms": [{ "area": [0.2, 0.2, 0.8, 0.8] }], "pins": [] });
        for (sheet, room) in [((1000.0, 1000.0), (800.0, 800.0)), ((1000.0, 700.0), (500.0, 500.0)), ((700.0, 1000.0), (800.0, 400.0))] {
            let a = crop(&b, sheet, room);
            assert!(a[0] <= 0.12 && a[1] <= 0.12 && a[2] >= 0.88 && a[3] >= 0.88 && a.iter().all(|v| (0.0..=1.0).contains(v)), "{a:?}");
        }
    }
}
