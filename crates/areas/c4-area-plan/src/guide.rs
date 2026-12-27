//! The home guide: what the people who live in the house get. Where everything is, every keypad as it hangs on the wall with
//! what each button does beside it, which button is for a light, what a scene does and what is in every room. In plain
//! words, with nothing about drivers, cables or programming.
//!
//! It is a PDF, because that opens on every phone, and everything in it can be tapped: a keypad on the floor plan leads to
//! its buttons, and back. All pages are as wide as half a sheet of paper: a phone makes the widest page as wide as its
//! screen, and this way the words are large enough to read. A printer makes them as large as its paper.

use crate::blueprint::Spot;
use crate::look::parted;
use crate::papers::{chain, crop, cut, extent, group, icon, order, paper, sheet, used, Numbers, Size, GROUPS};
use crate::print::{width, wrap, Ink, Page, Print, Shown, Side, View, LINE, WHITE};
use crate::writer::{list, say, st};
use c4_ctx::Value;
use std::collections::{BTreeSet, HashMap};

/// What can be in it: the key, the title, and what somebody finds there.
pub const PARTS: [(&str, &str, &str); 6] = [
    ("plans", "Floor plans", "Where everything is"), ("keypads", "Keypads", "What each button does"), ("lights", "Lights", "Which button is for which light"),
    ("scenes", "Scenes", "Several lights with one press"), ("rooms", "Rooms", "What is in every room"), ("alone", "By itself", "What happens without a button"),
];
/// `parts`: keys of [`PARTS`]. `from`: who to ask, as it should stand on the first page.
pub struct Wish { pub parts: Vec<String>, pub from: String }
/// `pages`: what is on which page. `notes`: what whoever sends it should know first.
pub struct Made { pub pdf: Vec<u8>, pub pages: Vec<(String, usize)>, pub notes: Vec<String> }

const EDGE: f32 = 22.0;
const BAR: f32 = 24.0;
const INK: Ink = [0.09, 0.11, 0.16];
const SOFT: Ink = [0.40, 0.43, 0.49];
const TINT: Ink = [0.955, 0.96, 0.97];
const KEYPAD: Ink = GROUPS[1].2;
/// A lamp on the drawing, the bulb in it, and its switch in the wall.
const LAMP: Ink = [0.98, 0.76, 0.25];
const BULB: Ink = [0.30, 0.19, 0.0];
const WALL: Ink = [0.80, 0.53, 0.05];
/// The support desks that these go through take 10 MB at most.
const HEAVY: usize = 9_500_000;

/// Things that work out of sight: nobody looks for them on a floor plan.
fn hidden(d: &Value) -> bool {
    let full = st(d, "full").to_lowercase();
    if full.contains("contact") && icon(d) == "sensor" { return true }
    let room = parted(Some(d), &full).0.to_lowercase();
    let away = ["rack", "equipment", "mechanical", "server", "utility"].iter().any(|w| room.contains(w));
    matches!(icon(d), "module" | "controller" | "hub" | "network" | "power" | "wifi" | "zigbee" | "contact" | "relay" | "table" | "driver" | "serial" | "ir") || away && matches!(icon(d), "receiver" | "amplifier" | "media-player" | "disc" | "satellite" | "tuner" | "music" | "device")
}
/// "Kitchen" for its only keypad, "Kitchen, by the door" for the one with a name of its own.
fn whose(full: &str, d: Option<&Value>) -> (String, String) {
    let (room, name) = parted(d, full);
    let own = name.to_lowercase().replace("keypad", " ");
    let own = own.replace(&room.to_lowercase(), " ");
    (if room.is_empty() { name.into() } else { room.into() }, if own.trim_matches(|c: char| !c.is_alphanumeric()).is_empty() { String::new() } else { name.trim().to_string() })
}

struct Book<'a> { out: Print, size: Size, y: f32, bar: Vec<(&'a str, &'a str)>, now: &'a str, pages: Vec<(String, usize)> }
impl<'a> Book<'a> {
    fn wide(&self) -> f32 { self.size.0 - 2.0 * EDGE }
    fn page(&mut self) -> &mut Page { self.out.pages.last_mut().expect("a part has begun") }
    /// A new page, with the way to every part on top.
    fn sheet(&mut self, size: Size, now: &'a str) {
        self.now = now;
        let bar = self.bar.clone();
        let p = self.out.page(size.0, size.1);
        p.plate([0.0, 0.0, size.0, BAR], 0.0, Some(TINT), None);
        let mut x = EDGE;
        for (key, word) in bar {
            let w = width(word, 8.6, key == now);
            p.text(x, 15.6, word, 8.6, key == now, if key == now { INK } else { SOFT }, Side::Left);
            if key != now { p.link([x - 6.0, 0.0, w + 12.0, BAR], key) }
            x += w + 13.0;
        }
        self.y = BAR + 12.0;
    }
    fn part(&mut self, key: &'a str) {
        let (_, title, about) = PARTS.into_iter().find(|p| p.0 == key).expect("one of the parts");
        let size = self.size;
        self.pages.push((title.into(), self.out.pages.len() + 1));
        self.sheet(size, key);
        let p = self.page();
        p.spot(key, View::From(0.0));
        p.text(EDGE, 55.0, title, 20.0, true, INK, Side::Left);
        p.text(EDGE, 69.0, about, 9.4, false, SOFT, Side::Left);
        self.y = 78.0;
    }
    /// Goes on with a new page when so much does not fit on this one.
    fn room(&mut self, high: f32) { if self.y + high > self.size.1 - 26.0 { let (size, now) = (self.size, self.now); self.sheet(size, now) } }
    /// The name of a floor or a room, with a line under it.
    fn heading(&mut self, text: &str, spot: &str, need: f32) {
        self.room(26.0 + need);
        self.y += 18.0;
        let (y, wide) = (self.y, self.wide());
        let p = self.page();
        if !spot.is_empty() { p.spot(spot, View::From(y - 16.0)) }
        p.text(EDGE, y, text, 11.4, true, INK, Side::Left);
        p.line([EDGE, y + 5.0], [EDGE + wide, y + 5.0], 0.7, LINE, false);
        self.y += 8.0;
    }
}

/// Something small to tap: a number, and what stands on the button.
struct Chip { mark: String, text: String, to: String }
const CHIP: f32 = 15.0;
fn chip_wide(c: &Chip) -> f32 { width(&c.mark, 8.0, true) + if c.text.is_empty() { 0.0 } else { width(&c.text, 8.4, false) + 4.0 } + 11.0 }
/// One after the other, on as many lines as they need. Answers how high that is. Without a page it only measures.
fn chips(mut p: Option<&mut Page>, x: f32, y: f32, wide: f32, all: &[Chip]) -> f32 {
    let (mut cx, mut cy) = (x, y);
    for c in all {
        let w = chip_wide(c).min(wide);
        if cx > x && cx + w > x + wide { cx = x; cy += CHIP + 3.5 }
        if let Some(p) = p.as_deref_mut() {
            p.plate([cx, cy, w, CHIP], 3.6, Some([0.965, 0.95, 0.99]), Some((0.7, [0.72, 0.62, 0.88])));
            p.text(cx + 5.5, cy + 10.6, &c.mark, 8.0, true, KEYPAD, Side::Left);
            let from = cx + 9.5 + width(&c.mark, 8.0, true);
            if !c.text.is_empty() { p.text(from, cy + 10.6, &cut(&c.text, 8.4, false, cx + w - from - 3.0), 8.4, false, INK, Side::Left) }
            p.link([cx - 1.5, cy - 1.5, w + 3.0, CHIP + 3.0], &c.to);
        }
        cx += w + 4.5;
    }
    if all.is_empty() { 0.0 } else { cy + CHIP - y }
}

#[derive(Clone)]
struct Pin<'v> { full: String, room: String, name: String, number: String, icon: &'v str, group: usize, lamps: Vec<[f32; 2]>, switch: Vec<[f32; 2]> }

struct House<'v> { look: &'v Value, by: HashMap<String, &'v Value>, numbers: &'v Numbers, parts: Vec<&'static str> }
impl<'v> House<'v> {
    fn has(&self, part: &str) -> bool { self.parts.contains(&part) }
    fn rooms(&self) -> impl Iterator<Item = (&'v Value, &'v Value)> { let l = self.look; list(&l["floors"]).iter().flat_map(|f| list(&f["rooms"]).iter().map(move |r| (f, r))) }
    /// The keypads of which it is known what their buttons do.
    fn keypads(&self) -> Vec<&'v Value> {
        let mut v: Vec<&Value> = list(&self.look["keypads"]).iter().filter(|k| !list(&k["keys"]).is_empty()).collect();
        v.sort_by_key(|k| order(self.numbers.get(&st(k, "full"))));
        v
    }
    fn is_light(d: &Value) -> bool { group(icon(d)) == 0 && icon(d) != "outlet" }
    fn on_a_plan(&self, full: &str) -> bool { self.has("plans") && self.sheets().iter().any(|b| list(&b["pins"]).iter().any(|p| p["full"] == full)) }
    /// The floor plans whose drawing is here.
    fn sheets(&self) -> Vec<&'v Value> { list(&self.look["blueprints"]).iter().filter(|b| b["here"] == true).collect() }
    /// The buttons that a light has, and the scenes and other buttons that it is a part of.
    fn reach(&self, full: &str) -> (Vec<Chip>, Vec<String>) {
        let (mut own, mut also): (Vec<Chip>, Vec<(String, Vec<String>)>) = (vec![], vec![]);
        for k in self.keypads() {
            let (pad, number) = (st(k, "full"), self.numbers.get(k["full"].as_str().unwrap_or("")).to_string());
            for b in list(&k["keys"]).iter().filter(|b| list(&b["lights"]).iter().any(|l| l == full)) {
                // Its own button is about nothing else.
                if b["what"] == full || list(&b["lights"]).len() == 1 && list(&b["lines"]).len() == 1 { own.push(Chip { mark: number.clone(), text: st(b, "name"), to: format!("k:{pad}") }); continue }
                let name = st(b, "name");
                match also.iter_mut().find(|a| a.0 == name) { Some(a) => if !a.1.contains(&number) { a.1.push(number.clone()) }, None => also.push((name, vec![number.clone()])) }
            }
        }
        (own, also.into_iter().map(|(n, k)| format!("{n} ({})", k.join(", "))).collect())
    }
}

// ------------------------------------------------------------------ the floor plans

const SIZE: f32 = 8.4;
/// Where the name of something can stand beside its mark, the best place first.
fn beside(m: [f32; 4], w: f32, h: f32) -> [[f32; 2]; 8] {
    let (cx, cy) = (m[0] + m[2] / 2.0, m[1] + m[3] / 2.0);
    let (l, r, t, b) = (m[0] - w - 1.5, m[0] + m[2] + 1.5, m[1] - h - 1.2, m[1] + m[3] + 1.2);
    [[cx - w / 2.0, b], [cx - w / 2.0, t], [r, cy - h / 2.0], [l, cy - h / 2.0], [r, b - 3.0], [l, b - 3.0], [r, t + 3.0], [l, t + 3.0]]
}
fn hits(a: &[f32; 4], b: &[f32; 4]) -> bool { a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3] }

/// Everything that stands on a drawing, and where a tap on it leads. `area`: where the drawing is. `words`: what is
/// printed on it, which stays readable where there is another place. `near`: how far around something one sees when one is
/// led to it. Answers how many names did not find a good place.
fn pins(p: &mut Page, all: &[Pin], area: [f32; 4], words: &[[f32; 4]], seen: f32, h: &House) -> usize {
    let inside = |r: &[f32; 4]| r[0] >= area[0] && r[1] >= area[1] && r[0] + r[2] <= area[0] + area[2] && r[1] + r[3] <= area[1] + area[3];
    let near = |a: [f32; 2], to: &[[f32; 2]]| to.iter().copied().min_by(|x, y| ((x[0] - a[0]).powi(2) + (x[1] - a[1]).powi(2)).total_cmp(&((y[0] - a[0]).powi(2) + (y[1] - a[1]).powi(2))));
    // The lines between lamps that go together lie under everything.
    for t in all.iter().filter(|t| t.group == 0) {
        for (a, b) in chain(&t.lamps) { p.line(t.lamps[a], t.lamps[b], 1.0, [0.93, 0.77, 0.45], false) }
        for s in &t.switch { if let Some(n) = near(*s, &t.lamps) { p.line(*s, n, 0.8, [0.93, 0.77, 0.45], true) } }
    }
    let round = |c: [f32; 2], r: f32| [c[0] - r, c[1] - r, 2.0 * r, 2.0 * r];
    let mut taken: Vec<[f32; 4]> = vec![];
    // Lamps lie where they are, everything else steps aside when its place is taken, and a line shows where it belongs.
    for t in all.iter().filter(|t| t.group == 0) { for l in &t.lamps { taken.push(round(*l, 5.0)) } }
    let mut marks: Vec<(usize, [f32; 4])> = vec![];
    for (i, t) in all.iter().enumerate() {
        let ink = GROUPS[t.group].2;
        let to = match t.group { 1 if h.has("keypads") => format!("k:{}", t.full), 0 if h.has("lights") => format!("l:{}", t.full), _ => format!("r:{}", t.room) };
        for l in &t.lamps {
            let keypad = t.group == 1 && !t.number.is_empty();
            let [w, high] = if keypad { extent(&t.number, SIZE) } else if t.group == 0 { [10.0; 2] } else { [13.6; 2] };
            let at = |o: [f32; 2]| [l[0] + o[0] - w / 2.0, l[1] + o[1] - high / 2.0, w, high];
            let mut r = at([0.0; 2]);
            if t.group != 0 {
                let (dx, dy) = (w + 1.5, high + 1.0);
                let free = [[0.0, 0.0], [0.0, -dy], [0.0, dy], [dx, 0.0], [-dx, 0.0], [dx, -dy], [-dx, -dy], [dx, dy], [-dx, dy], [0.0, -2.0 * dy], [0.0, 2.0 * dy], [2.0 * dx, 0.0], [-2.0 * dx, 0.0]].into_iter().map(at).find(|r| inside(r) && !taken.iter().any(|t| hits(t, r)));
                if let Some(f) = free { r = f }
                let c = [r[0] + w / 2.0, r[1] + high / 2.0];
                if (c[0] - l[0]).abs() + (c[1] - l[1]).abs() > 1.0 { p.line(*l, c, 1.0, ink, false); p.dot(l[0], l[1], 1.8, Some(ink), Some((0.5, WHITE))) }
                taken.push(r);
            }
            let c = [r[0] + w / 2.0, r[1] + high / 2.0];
            if keypad { p.plate(r, 3.6, Some(ink), Some((1.0, WHITE))); p.text(c[0], c[1] + SIZE * 0.355, &t.number, SIZE, true, WHITE, Side::Middle) }
            else if t.group == 0 { p.dot(c[0], c[1], 5.0, Some(LAMP), Some((0.7, WHITE))); p.glyph(t.icon, c[0], c[1], 7.0, BULB) }
            else { p.dot(c[0], c[1], 6.8, Some(ink), Some((0.8, WHITE))); p.glyph(t.icon, c[0], c[1], 9.4, WHITE) }
            p.link([r[0] - 2.5, r[1] - 2.5, w + 5.0, high + 5.0], &to);
            p.spot(&format!("p:{}", t.full), View::Part([c[0] - seen, c[1] - seen * 0.73, 2.0 * seen, seen * 1.46]));
            marks.push((i, r));
        }
        for s in &t.switch {
            p.plate([s[0] - 3.4, s[1] - 3.4, 6.8, 6.8], 1.2, Some(WHITE), Some((1.1, WALL)));
            p.dot(s[0], s[1], 1.3, Some(WALL), None);
            taken.push(round(*s, 3.6));
        }
    }
    let mut bad = 0;
    // The names, each once: where nothing else is, and rather not over what the drawing says.
    for (i, t) in all.iter().enumerate().filter(|(_, t)| t.group != 1 || t.number.is_empty()) {
        let own: Vec<[f32; 4]> = marks.iter().filter(|m| m.0 == i).map(|m| m.1).collect();
        bad += 3;
        for (i, size) in [7.0, 6.0, 5.2].into_iter().enumerate() {
            let (w, high) = (width(&t.name, size, false) + 5.0, size + 3.4);
            // The middle one of several lamps first.
            let mid = own.len() / 2;
            let mut from: Vec<usize> = (0..own.len()).collect();
            from.sort_by_key(|k| k.abs_diff(mid));
            let best = from.iter().enumerate().flat_map(|(n, k)| beside(own[*k], w, high).into_iter().enumerate().map(move |(j, o)| (n, j, [o[0], o[1], w, high])))
                .filter(|(_, _, r)| inside(r) && !taken.iter().any(|t| hits(t, r))).min_by_key(|(n, j, r)| words.iter().filter(|o| hits(o, r)).count() * 100 + n.min(&5) * 3 + j);
            let Some((_, _, r)) = best else { continue };
            bad = bad + i + usize::from(words.iter().any(|o| hits(o, &r))) - 3;
            p.plate(r, 2.2, Some(WHITE), Some((0.5, [0.80, 0.81, 0.84])));
            p.text(r[0] + w / 2.0, r[1] + high / 2.0 + size * 0.35, &t.name, size, false, INK, Side::Middle);
            p.link(r, &match t.group { 0 if h.has("lights") => format!("l:{}", t.full), _ => format!("r:{}", t.room) });
            taken.push(r);
            break;
        }
    }
    bad
}

/// On a floor plan everything is drawn smaller, as large as it can be without one thing lying on the other. Who wants to see
/// more makes it larger with two fingers. The page itself is as wide as all the others, or a phone would show those half as large.
const FINE: [f32; 7] = [0.85, 0.75, 0.65, 0.56, 0.48, 0.4, 0.33];
const SIDE: f32 = 11.0;

/// The page of one floor. Answers its picture, for the first page, with how wide and high that is.
fn floor(b: &mut Book, plan: &Value, h: &House, dpi: f64, first: bool) -> Option<(Shown, f32, f32)> {
    let mut all: Vec<Pin> = list(&plan["pins"]).iter().filter_map(|p| {
        let d = *h.by.get(p["full"].as_str()?)?;
        if hidden(d) { return None }
        let (full, spots) = (st(p, "full"), |k: &str| crate::blueprint::spots(&p[k]).unwrap_or_default());
        let put = |v: Vec<Spot>| v.into_iter().map(|s| [s[0] as f32, s[1] as f32]).collect();
        let (room, name) = parted(Some(d), &full);
        Some(Pin { room: room.into(), name: name.into(), number: h.numbers.get(&full).into(), icon: icon(d), group: group(icon(d)), lamps: put(spots("at")), switch: put(spots("switch")), full })
    }).collect();
    // The keypads take their places first.
    all.sort_by_key(|t| (t.group != 1, t.group, order(&t.number)));
    let name = st(plan, "name");
    let full = sheet(plan)?;
    // What the marks mean, of those that are used here.
    let mut kinds: Vec<(&str, usize, &str)> = vec![];
    for t in &all {
        let says = match t.icon { "keypad" | "grid" => "Keypad", "light" | "dimmer" | "switch" | "outlet" => "Light", "touchscreen" => "Touch screen", "tv" => "TV", "speaker" => "Speaker", "blinds" => "Shade", "thermostat" => "Thermostat", "camera" => "Camera", "doorstation" => "Doorbell", "lock" | "unlock" => "Lock",
            "motion" => "Motion sensor", "sensor" => "Sensor", "garage" => "Garage door", "fan" => "Fan", "fireplace" => "Fireplace", "security" => "Alarm", "projector" => "Projector", "receiver" | "amplifier" => "Sound system", "media-player" | "disc" | "satellite" | "film" => "Player", _ => continue };
        if !kinds.iter().any(|k| k.2 == says) { kinds.push((t.icon, t.group, says)) }
    }
    if all.iter().any(|t| !t.switch.is_empty()) { kinds.push(("", 0, "Wall switch")) }
    let wide = b.size.0;
    let mut legend: Vec<(f32, f32)> = vec![];
    let (mut x, mut y) = (SIDE, 0.0);
    for (_, _, says) in &kinds { let w = 24.0 + width(says, 8.0, false); if x > SIDE && x + w > wide - SIDE + 9.0 { x = SIDE; y += 14.0 } legend.push((x, y)); x += w }
    // The page is as high as the house on it needs.
    let (u, top, below) = (used(plan), 52.0, y + 14.0 + 26.0);
    let like = (u[3] - u[1]) * full.size.1 as f64 / ((u[2] - u[0]) * full.size.0 as f64).max(1e-6);
    let tall = ((wide - 2.0 * SIDE) * like as f32).clamp(150.0, b.size.1 - top - below);
    let size = (wide, top + tall + below);
    b.pages.push((name.clone(), b.out.pages.len() + 1));
    b.sheet(size, "plans");
    let p = b.page();
    if first { p.spot("plans", View::Page) }
    p.spot(&format!("plan:{name}"), View::Page);
    let hint = match (h.has("keypads"), h.has("lights")) { (true, true) => "Tap a keypad or a light to see more about it.", (true, false) => "Tap a keypad to see its buttons.", (false, true) => "Tap a light to see what turns it on.", _ => "" };
    let title = cut(&name, 15.0, true, wide - 2.0 * SIDE - width(hint, 8.4, false) - 12.0);
    p.text(SIDE, 43.0, &title, 15.0, true, INK, Side::Left);
    p.text(wide - SIDE, 42.6, hint, 8.4, false, SOFT, Side::Right);
    let area = [SIDE, top, wide - 2.0 * SIDE, tall];
    let part = crop(plan, full.size, (area[2], area[3]));
    // Sharp enough to be made four times as large.
    let pic = full.draw(part, area[2] * 2.0, dpi, 46)?;
    let shown = b.out.take(&pic, full.photo)?;
    // The same drawing and what stands on it, `f` times smaller than the page.
    let put = |p: &mut Page, f: f32| {
        let k = (area[2] / pic.wide as f32).min(area[3] / pic.high as f32) / f;
        let (dw, dh) = (pic.wide as f32 * k, pic.high as f32 * k);
        let at = [(area[0] + area[2] / 2.0) / f - dw / 2.0, (area[1] + area[3] / 2.0) / f - dh / 2.0, dw, dh];
        let on = |s: &[f32; 2]| [at[0] + ((s[0] as f64 - part[0]) / (part[2] - part[0])) as f32 * dw, at[1] + ((s[1] as f64 - part[1]) / (part[3] - part[1])) as f32 * dh];
        let within = |l: &[f32; 2]| l[0] >= at[0] && l[0] <= at[0] + dw && l[1] >= at[1] && l[1] <= at[1] + dh;
        let there: Vec<Pin> = all.iter().map(|t| Pin { lamps: t.lamps.iter().map(on).filter(within).collect(), switch: t.switch.iter().map(on).filter(within).collect(), ..t.clone() }).collect();
        let words: Vec<[f32; 4]> = full.words.iter().map(|w| { let (a, c) = (on(&[w[0] as f32, w[1] as f32]), on(&[w[2] as f32, w[3] as f32])); [a[0], a[1], c[0] - a[0], c[1] - a[1]] }).collect();
        let mut bad = 0;
        p.finer(f, |p| { p.show(shown, at, at, 0.0); bad = pins(p, &there, at, &words, 66.0 / f, h); p.plate(area.map(|v| v / f), 0.0, None, Some((0.4 / f, [0.80, 0.81, 0.84]))) });
        bad
    };
    let fine = FINE.into_iter().find(|f| put(Print::default().page(size.0, size.1), *f) * 14 <= all.len()).unwrap_or(FINE[6]);
    let p = b.page();
    put(p, fine);
    for ((icon, g, says), (x, y)) in kinds.iter().zip(legend) {
        let (cx, cy) = (x + 5.5, top + tall + 13.0 + y);
        match g {
            1 => { p.plate([x, cy - 5.0, 11.0, 10.0], 2.6, Some(KEYPAD), None); p.text(cx, cy + 2.4, "K", 6.6, true, WHITE, Side::Middle) }
            0 if icon.is_empty() => { p.plate([cx - 3.4, cy - 3.4, 6.8, 6.8], 1.2, Some(WHITE), Some((1.1, WALL))); p.dot(cx, cy, 1.3, Some(WALL), None) }
            0 => { p.dot(cx, cy, 5.0, Some(LAMP), None); p.glyph("light", cx, cy, 7.0, BULB) }
            _ => { p.dot(cx, cy, 5.4, Some(GROUPS[*g].2), None); p.glyph(icon, cx, cy, 7.4, WHITE) }
        }
        p.text(x + 14.0, cy + 2.8, says, 8.0, false, SOFT, Side::Left);
    }
    Some((shown, pic.wide as f32, pic.high as f32))
}

// ------------------------------------------------------------------ the keypads

const FACE: Ink = [0.115, 0.125, 0.15];
const KEY: Ink = [0.20, 0.215, 0.25];
/// "00ff00" as it looks when it is lit.
fn led(hex: &str) -> Option<Ink> { let n = u32::from_str_radix(hex.trim_start_matches('#').get(..6)?, 16).ok()?; (n != 0).then(|| [16, 8, 0].map(|s| ((n >> s) & 255) as f32 / 255.0 * 0.6 + 0.4)) }
/// What stands on a button, as large as it fits, on two lines when there is room for them.
/// What stands on a key: its engraving with the lines it was typed with, or its name. The number of an icon says nothing to who lives there.
fn on_key(b: &Value) -> Vec<String> {
    crate::papers::cut_in(b).into_iter().filter_map(|mut l| {
        while let Some((a, z)) = l.split_once("(icon ").and_then(|(a, r)| Some((a, r.split_once(')')?.1))) { l = format!("{a}{z}") }
        Some(l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty())
    }).collect()
}
fn engraved(p: &mut Page, key: &Value, [x, y, w, h]: [f32; 4], ink: Ink) {
    let (own, name) = (on_key(key), st(key, "name"));
    let mut size = 8.4f32;
    let lines = loop { let v: Vec<String> = if own.is_empty() { wrap(&name, size, true, w) } else { own.iter().flat_map(|l| wrap(l, size, true, w)).collect() }; if v.len() <= 2 && v.len() as f32 * size * 1.14 <= h || size <= 4.4 { break v } size -= 0.3 };
    let from = y + h / 2.0 - (lines.len().min(2) as f32 - 1.0) * size * 0.57 + size * 0.35;
    for (i, l) in lines.iter().take(2).enumerate() { p.text(x + w / 2.0, from + i as f32 * size * 1.14, l, size, true, ink, Side::Middle) }
}
/// Which symbol goes with what a button does.
fn sign<'v>(b: &'v Value, h: &House<'v>) -> (&'v str, Ink) {
    let how = b["how"].as_str().unwrap_or("");
    if how.starts_with("scene") { return ("scene", [0.42, 0.24, 0.70]) }
    let one = |full: &str| h.by.get(full).map(|d| (icon(d), GROUPS[group(icon(d))].2));
    if let Some(x) = one(b["what"].as_str().unwrap_or("")) { return x }
    if let ([l], true) = (list(&b["lights"]), list(&b["lines"]).len() <= 1) { if let Some(x) = one(l.as_str().unwrap_or("")) { return x } }
    if how.is_empty() { ("", SOFT) } else { ("scene", [0.42, 0.24, 0.70]) }
}
type Said = Vec<(bool, String)>;
/// What a button does, broken into lines. True: how it is pressed, when that is not simply once.
fn said(b: &Value, wide: f32) -> Said {
    let mut v = vec![];
    for s in list(&b["says"]) {
        let is = st(s, "is");
        if !is.is_empty() { v.push((true, is)) }
        v.extend(wrap(&st(s, "text"), 9.4, false, wide).into_iter().map(|l| (false, l)));
    }
    v
}

fn keypads(b: &mut Book, h: &House) {
    b.part("keypads");
    let all = h.keypads();
    let mut last = String::new();
    let floors: HashMap<String, String> = h.rooms().map(|(f, r)| (st(r, "name"), st(f, "name"))).collect();
    let place: HashMap<&str, usize> = h.rooms().enumerate().map(|(i, (_, r))| (r["name"].as_str().unwrap_or(""), i)).collect();
    let mut all: Vec<(String, &Value)> = all.into_iter().map(|k| (floors.get(&st(k, "room")).cloned().unwrap_or_default(), k)).collect();
    // Floor by floor, in the order of the house, and by number on each.
    let rank: Vec<String> = h.rooms().map(|(f, _)| st(f, "name")).collect();
    all.sort_by_key(|(f, k)| (rank.iter().position(|r| r == f).unwrap_or(usize::MAX), order(h.numbers.get(&st(k, "full"))), place.get(k["room"].as_str().unwrap_or("")).copied()));
    for (at, k) in all {
        let (full, keys) = (st(k, "full"), list(&k["keys"]));
        let count = keys.iter().map(|b| b["number"].as_u64().unwrap_or(0) as usize).max().unwrap_or(0).max(keys.len());
        let two = count > 6;
        let wide = b.wide();
        let (pw, text) = if two { (138.0, wide - 138.0 - 34.0) } else { (104.0, wide - 104.0 - 34.0) };
        let words: Vec<Said> = keys.iter().map(|b| said(b, text)).collect();
        let tall = |w: &Said| w.len().max(1) as f32 * 11.8 + 9.0;
        let high: Vec<f32> = keys.iter().zip(&words).map(|(b, w)| if two { tall(w).max(22.0) } else { tall(w).max(21.0 * b["size"].as_i64().unwrap_or(1).max(1) as f32) }).collect();
        let list_high: f32 = high.iter().sum();
        let rows = count.div_ceil(2);
        let plate = if two { (rows as f32 * 29.0 + 16.0).max(60.0) } else { list_high + 16.0 };
        let need = 38.0 + plate.max(list_high) + 14.0;
        if at != last && !at.is_empty() { b.heading(&at, "", need) } else { b.room(need) }
        last = at;
        let top = b.y + 8.0;
        let on_plan = h.on_a_plan(&full);
        let p = b.page();
        p.spot(&format!("k:{full}"), View::From(top - 6.0));
        // Its number, where it is, and the way back to the drawing.
        let (n, (room, own)) = (h.numbers.get(&full).to_string(), whose(&full, h.by.get(&full).copied()));
        let mut x = EDGE;
        if !n.is_empty() { let [w, t] = extent(&n, 10.0); p.plate([x, top, w, t], 4.0, Some(KEYPAD), None); p.text(x + w / 2.0, top + t / 2.0 + 3.55, &n, 10.0, true, WHITE, Side::Middle); x += w + 7.0 }
        p.text(x, top + 13.6, &room, 13.0, true, INK, Side::Left);
        if !own.is_empty() { let from = x + width(&room, 13.0, true) + 7.0; p.text(from, top + 13.6, &cut(&own, 9.6, false, EDGE + wide - from - 80.0), 9.6, false, SOFT, Side::Left) }
        if on_plan { let w = width("On the plan", 8.8, false); p.text(EDGE + wide, top + 13.0, "On the plan", 8.8, false, GROUPS[2].2, Side::Right); p.glyph("site", EDGE + wide - w - 8.0, top + 9.8, 10.0, GROUPS[2].2); p.link([EDGE + wide - w - 18.0, top - 3.0, w + 22.0, 24.0], &format!("p:{full}")) }
        let y = top + 27.0;
        p.plate([EDGE, y, pw, plate], 8.0, Some(FACE), None);
        let mut at = y + 8.0;
        for (i, ((b, w), t)) in keys.iter().zip(&words).zip(&high).enumerate() {
            let idle = b["how"] == "";
            let number = b["number"].as_u64().map_or(i, |n| n.max(1) as usize - 1);
            let from = if two {
                // Down on the left, then down on the right. The numbers lead to the words beside it.
                let (c, r) = (number / rows, number % rows);
                let face = [EDGE + 8.0 + c as f32 * 62.0, y + 8.0 + r as f32 * 29.0 + 1.3, 60.0, 26.4];
                p.plate(face, 3.0, Some(KEY), None);
                p.text(face[0] + 4.0, face[1] + 8.4, &(number + 1).to_string(), 5.6, true, [0.62, 0.65, 0.72], Side::Left);
                engraved(p, b, [face[0] + 9.0, face[1] + 2.0, 47.0, 22.4], if idle { [0.55, 0.57, 0.62] } else { WHITE });
                p.dot(EDGE + pw + 16.0, at + 11.0, 7.0, Some(TINT), None);
                p.text(EDGE + pw + 16.0, at + 13.8, &(number + 1).to_string(), 8.0, true, INK, Side::Middle);
                at + 14.4
            } else {
                p.plate([EDGE + 8.0, at + 1.2, pw - 16.0, t - 2.4], 3.4, Some(KEY), None);
                engraved(p, b, [EDGE + 12.0, at + 2.0, pw - 30.0, t - 4.0], if idle { [0.55, 0.57, 0.62] } else { WHITE });
                if let Some(c) = led(b["on"].as_str().unwrap_or("")) { p.dot(EDGE + pw - 13.0, at + t / 2.0, 1.6, Some(c), None) }
                let (g, ink) = sign(b, h);
                if !g.is_empty() { p.glyph(g, EDGE + pw + 16.0, at + t / 2.0, 12.0, ink) }
                at + t / 2.0 - (w.len() as f32 - 1.0) * 5.9 + 3.3
            };
            for (j, (how, l)) in w.iter().enumerate() { p.text(EDGE + pw + 29.0, from + j as f32 * 11.8, l, 9.4, *how, if idle { SOFT } else { INK }, Side::Left) }
            at += t;
            if i + 1 < keys.len() { p.line([EDGE + pw + 29.0, at], [EDGE + wide, at], 0.4, LINE, false) }
        }
        b.y = y + plate.max(list_high) + 14.0;
    }
}

// ------------------------------------------------------------------ the lists

fn lights(b: &mut Book, h: &House) {
    b.part("lights");
    for (_, r) in h.rooms() {
        let here: Vec<&Value> = list(&r["devices"]).iter().filter(|d| House::is_light(d)).collect();
        for (i, d) in here.iter().enumerate() {
            let (full, wide) = (st(d, "full"), b.wide());
            let (own, also) = h.reach(&full);
            // A light that hangs on a module in the rack has nothing on the wall.
            let wall = !d["driver"].as_str().unwrap_or("").to_lowercase().starts_with("panel_") && d["plain"] != true && !st(d, "driver").is_empty();
            let mut more: Vec<String> = vec![];
            if !also.is_empty() { more.push(format!("Also with {}", also.join(", "))) }
            if own.is_empty() && also.is_empty() { more.push(if wall { "On its own switch on the wall, and in the app" } else { "In the app" }.into()) }
            let more: Vec<String> = more.iter().flat_map(|m| wrap(m, 8.6, false, wide - 20.0)).collect();
            // The buttons stand beside the name when they fit there.
            let name = st(d, "name");
            let from = EDGE + 20.0 + width(&name, 10.4, true).max(84.0) + 10.0;
            let line: f32 = own.iter().map(|c| chip_wide(c) + 4.5).sum();
            let same = from + line <= EDGE + wide - 16.0;
            let tall = if same { 0.0 } else { chips(None, 0.0, 0.0, wide - 20.0, &own) + 3.0 };
            let need = 21.0 + if own.is_empty() || same { 0.0 } else { tall } + more.len() as f32 * 10.6 + 4.0;
            if i == 0 { b.heading(&st(r, "name"), "", need) } else { b.room(need) }
            let y = b.y;
            let on_plan = h.on_a_plan(&full);
            let p = b.page();
            p.spot(&format!("l:{full}"), View::From(y - 40.0));
            p.dot(EDGE + 7.0, y + 11.0, 6.4, Some(LAMP), None);
            p.glyph(icon(d), EDGE + 7.0, y + 11.0, 9.0, BULB);
            p.text(EDGE + 20.0, y + 14.6, &name, 10.4, true, INK, Side::Left);
            if on_plan { p.glyph("site", EDGE + wide - 6.0, y + 11.0, 11.0, GROUPS[2].2); p.link([EDGE + wide - 18.0, y - 1.0, 24.0, 23.0], &format!("p:{full}")) }
            let mut at = y + 21.0;
            if same { chips(Some(p), from, y + 3.4, wide, &own); } else { at += 1.0 + chips(Some(p), EDGE + 20.0, at + 1.0, wide - 20.0, &own) + 2.0 }
            for l in &more { p.text(EDGE + 20.0, at + 6.6, l, 8.6, false, SOFT, Side::Left); at += 10.6 }
            b.y = at + 4.0;
            let y = b.y;
            if i + 1 < here.len() { b.page().line([EDGE + 20.0, y], [EDGE + wide, y], 0.4, LINE, false) }
        }
    }
}

fn scenes(b: &mut Book, h: &House) {
    b.part("scenes");
    b.y += 6.0;
    for s in list(&h.look["scenes"]) {
        let (name, wide) = (st(s, "name"), b.wide());
        let text = wrap(&st(s, "says"), 9.4, false, wide - 22.0);
        let keys: Vec<Chip> = h.keypads().into_iter().flat_map(|k| { let (full, n) = (st(k, "full"), h.numbers.get(&st(k, "full")).to_string()); list(&k["keys"]).iter().filter(|b| list(&b["scenes"]).iter().any(|s| say(s).eq_ignore_ascii_case(&name))).map(|b| Chip { mark: n.clone(), text: if st(b, "name").eq_ignore_ascii_case(&name) { whose(&full, h.by.get(&full).copied()).0 } else { format!("{}: {}", whose(&full, h.by.get(&full).copied()).0, st(b, "name")) }, to: format!("k:{full}") }).collect::<Vec<_>>() }).collect();
        let tall = chips(None, 0.0, 0.0, wide - 22.0, &keys);
        b.room(22.0 + text.len() as f32 * 11.8 + tall + 12.0);
        let y = b.y;
        let p = b.page();
        p.spot(&format!("s:{name}"), View::From(y - 10.0));
        p.dot(EDGE + 8.0, y + 10.0, 8.0, Some([0.93, 0.89, 0.985]), None);
        p.glyph("scene", EDGE + 8.0, y + 10.0, 11.0, KEYPAD);
        p.text(EDGE + 22.0, y + 13.8, &name, 11.0, true, INK, Side::Left);
        let mut at = y + 20.0;
        for l in &text { p.text(EDGE + 22.0, at + 7.6, l, 9.4, false, INK, Side::Left); at += 11.8 }
        if !keys.is_empty() { at += 3.0 + chips(Some(p), EDGE + 22.0, at + 3.0, wide - 22.0, &keys) }
        b.y = at + 9.0;
        let y = b.y - 3.0;
        b.page().line([EDGE, y], [EDGE + wide, y], 0.4, LINE, false);
    }
}

fn rooms(b: &mut Book, h: &House) {
    b.part("rooms");
    let mut last = String::new();
    for (f, r) in h.rooms() {
        let (name, wide) = (st(r, "name"), b.wide());
        let here: Vec<&Value> = list(&r["devices"]).iter().filter(|d| !hidden(d)).collect();
        if here.is_empty() { continue }
        // The keypads as something to tap, and everything else by its kind.
        let known: BTreeSet<String> = h.keypads().iter().map(|k| st(k, "full")).collect();
        let keys: Vec<Chip> = here.iter().filter(|d| matches!(icon(d), "keypad" | "grid")).map(|d| { let full = st(d, "full"); let (_, own) = whose(&full, Some(d)); Chip { mark: h.numbers.get(&full).into(), text: if own.is_empty() { "Keypad".into() } else { own }, to: if known.contains(&full) && h.has("keypads") { format!("k:{full}") } else { format!("p:{full}") } } }).collect();
        let mut lines: Vec<(&str, usize, Vec<String>)> = vec![];
        for (g, _) in GROUPS.iter().enumerate() {
            let v: Vec<&&Value> = here.iter().filter(|d| group(icon(d)) == g && !matches!(icon(d), "keypad" | "grid")).collect();
            if v.is_empty() { continue }
            let mut names: Vec<String> = v.iter().map(|d| st(d, "name")).collect();
            names.dedup();
            lines.push((icon(v[0]), g, wrap(&names.join(", "), 9.4, false, wide - 24.0)));
        }
        let need = 22.0 + chips(None, 0.0, 0.0, wide - 24.0, &keys) + lines.iter().map(|l| l.2.len() as f32 * 11.6 + 4.0).sum::<f32>() + 14.0;
        let floor = st(f, "name");
        if floor != last && !floor.is_empty() { b.heading(&floor, "", need) } else { b.room(need) }
        last = floor;
        let y = b.y;
        let p = b.page();
        p.spot(&format!("r:{name}"), View::From(y - 8.0));
        p.text(EDGE, y + 14.6, &name, 11.4, true, INK, Side::Left);
        let mut at = y + 20.0;
        if !keys.is_empty() { p.glyph("keypad", EDGE + 7.0, at + 8.6, 11.0, KEYPAD); at += 1.0 + chips(Some(p), EDGE + 22.0, at + 1.0, wide - 24.0, &keys) + 3.0 }
        for (icon, g, text) in &lines {
            p.glyph(icon, EDGE + 7.0, at + 7.0, 11.0, GROUPS[*g].2);
            for l in text { p.text(EDGE + 22.0, at + 10.2, l, 9.4, false, INK, Side::Left); at += 11.6 }
            at += 4.0;
        }
        b.y = at + 5.0;
        let y = b.y;
        b.page().line([EDGE, y], [EDGE + wide, y], 0.4, LINE, false);
        b.y += 2.0;
    }
}

fn alone(b: &mut Book, h: &House) {
    b.part("alone");
    b.y += 6.0;
    for a in list(&h.look["alone"]) {
        let wide = b.wide();
        let (when, text) = (wrap(&st(a, "when"), 10.0, true, wide - 22.0), wrap(&st(a, "text"), 9.4, false, wide - 22.0));
        b.room(when.len() as f32 * 12.4 + text.len() as f32 * 11.8 + 14.0);
        let y = b.y;
        let p = b.page();
        let (key, ink) = match h.by.get(a["full"].as_str().unwrap_or("")) { Some(d) => (icon(d), GROUPS[group(icon(d))].2), None => ("clock", GROUPS[2].2) };
        p.glyph(key, EDGE + 8.0, y + 9.4, 13.0, ink);
        let mut at = y + 13.0;
        for l in &when { p.text(EDGE + 22.0, at, l, 10.0, true, INK, Side::Left); at += 12.4 }
        for l in &text { p.text(EDGE + 22.0, at, l, 9.4, false, INK, Side::Left); at += 11.8 }
        b.y = at - 1.0;
        let y = b.y;
        b.page().line([EDGE, y], [EDGE + wide, y], 0.4, LINE, false);
        b.y += 3.0;
    }
}

// ------------------------------------------------------------------ the whole of it

/// The first page: what this is, what is in it and how it works.
fn start(b: &mut Book, h: &House, day: &str, from: &str, guesses: usize, picture: Option<(Shown, f32, f32)>, pages: &[(String, usize)]) {
    let size = b.size;
    b.sheet(size, "start");
    let wide = b.wide();
    let p = b.page();
    p.spot("start", View::From(0.0));
    let house = st(h.look, "house");
    let mut big = 27.0;
    while big > 15.0 && width(&house, big, true) > wide { big -= 1.0 }
    p.text(EDGE, 64.0, &cut(&house, big, true, wide), big, true, INK, Side::Left);
    p.text(EDGE, 81.0, "Your guide to the lights, the buttons and the rooms", 10.4, false, SOFT, Side::Left);
    p.text(EDGE, 95.0, day, 9.0, false, SOFT, Side::Left);
    if guesses > 0 { let t = "Preliminary: places can still change"; let w = width(t, 8.4, true) + 12.0; p.plate([EDGE + wide - w, 85.5, w, 14.0], 3.5, Some([1.0, 0.95, 0.83]), None); p.text(EDGE + wide - 6.0, 95.4, t, 8.4, true, [0.55, 0.35, 0.0], Side::Right) }
    let mut y = 108.0;
    for (key, title, about) in PARTS.iter().filter(|x| h.has(x.0)) {
        let page = match *key { "plans" => h.sheets().first().and_then(|s| pages.iter().find(|p| p.0 == st(s, "name"))), _ => pages.iter().find(|p| p.0 == *title) }.map_or(0, |p| p.1);
        p.plate([EDGE, y, wide, 27.0], 5.0, Some(TINT), None);
        let g = match *key { "plans" => "floor", "keypads" => "keypad", "lights" => "light", "scenes" => "scene", "rooms" => "room", _ => "clock" };
        p.glyph(g, EDGE + 15.0, y + 13.5, 14.0, GROUPS[match *key { "lights" => 0, "keypads" | "scenes" => 1, "plans" => 2, "rooms" => 5, _ => 4 }].2);
        p.text(EDGE + 29.0, y + 17.2, title, 11.0, true, INK, Side::Left);
        p.text(EDGE + 104.0, y + 17.0, about, 9.2, false, SOFT, Side::Left);
        p.text(EDGE + wide - 9.0, y + 17.0, &page.to_string(), 9.4, true, SOFT, Side::Right);
        p.link([EDGE, y, wide, 27.0], key);
        y += 31.0;
    }
    // How the buttons work: only what is so in this house.
    let keys: Vec<&Value> = h.keypads().into_iter().flat_map(|k| list(&k["keys"])).collect();
    let mut tips: Vec<String> = vec![];
    if h.has("keypads") && h.has("plans") { let n = h.keypads().first().map(|k| h.numbers.get(&st(k, "full")).to_string()).unwrap_or_default(); tips.push(format!("Every keypad has a number, like {n}. Tap it on the floor plan to see what its buttons do.")) }
    if h.has("keypads") && keys.iter().any(|b| list(&b["says"]).iter().any(|s| say(&s["text"]).contains("Hold to dim"))) { tips.push("Press a button to turn its light on or off. Hold it to make the light brighter or darker.".into()) }
    if h.has("keypads") && keys.iter().any(|b| b["how"].as_str().is_some_and(|x| x.starts_with("scene"))) { tips.push("Some buttons set a scene: several lights at once, each as bright as it should be.".into()) }
    if !tips.is_empty() {
        y += 16.0;
        p.text(EDGE, y, "Good to know", 11.4, true, INK, Side::Left);
        y += 6.0;
        for t in &tips { p.dot(EDGE + 3.0, y + 7.0, 1.6, Some(KEYPAD), None); for l in wrap(t, 9.4, false, wide - 12.0) { p.text(EDGE + 12.0, y + 10.0, &l, 9.4, false, INK, Side::Left); y += 12.0 } y += 2.5 }
    }
    let end = size.1 - 28.0;
    let asks = wrap(from, 9.4, false, wide - 60.0);
    let foot = if from.trim().is_empty() { 0.0 } else { asks.len() as f32 * 12.0 + 14.0 };
    // The house itself, when there is room for it.
    if let Some((pic, w, t)) = picture {
        let room = end - foot - y - 12.0;
        if room >= 110.0 {
            let high = room.min(wide * 0.62);
            let k = (wide / w).max(high / t);
            let at = [EDGE + (wide - w * k) / 2.0, y + 10.0 + (high - t * k) / 2.0, w * k, t * k];
            let part = [EDGE, y + 10.0, wide, high];
            p.show(pic, at, part, 7.0);
            p.plate(part, 7.0, None, Some((0.7, [0.80, 0.81, 0.84])));
            p.link(part, "plans");
        }
    }
    if foot > 0.0 { p.text(EDGE, end - foot + 16.0, "Questions?", 9.4, true, INK, Side::Left); for (i, l) in asks.iter().enumerate() { p.text(EDGE + 58.0, end - foot + 16.0 + i as f32 * 12.0, l, 9.4, false, INK, Side::Left) } }
}

/// Which parts this house has something for.
pub fn parts(look: &Value) -> Vec<&'static str> {
    let any = |f: &dyn Fn(&Value) -> bool| list(&look["floors"]).iter().flat_map(|f| list(&f["rooms"])).flat_map(|r| list(&r["devices"])).any(f);
    PARTS.iter().map(|p| p.0).filter(|p| match *p {
        "plans" => list(&look["blueprints"]).iter().any(|b| b["here"] == true && !list(&b["pins"]).is_empty()),
        "keypads" => list(&look["keypads"]).iter().any(|k| !list(&k["keys"]).is_empty()),
        "lights" => any(&House::is_light), "rooms" => any(&|d| !hidden(d)),
        "scenes" => !list(&look["scenes"]).is_empty(), _ => !list(&look["alone"]).is_empty(),
    }).collect()
}

/// The guide of a house. `look`: what the op of that name answers.
pub fn draw(look: &Value, country: &str, day: &str, numbers: &Numbers, wish: &Wish) -> Made {
    c4_letters::house(&look.to_string());
    let mut made = Made { pdf: vec![], pages: vec![], notes: vec![] };
    for dpi in [250.0, 170.0, 120.0, 80.0] { made = once(look, country, day, numbers, wish, dpi); if made.pdf.len() <= HEAVY { break } }
    made
}
fn once(look: &Value, country: &str, day: &str, numbers: &Numbers, wish: &Wish, dpi: f64) -> Made {
    let there = parts(look);
    let h = House { look, by: list(&look["floors"]).iter().flat_map(|f| list(&f["rooms"])).flat_map(|r| list(&r["devices"])).map(|d| (st(d, "full"), d)).collect(), numbers, parts: there.iter().copied().filter(|p| wish.parts.iter().any(|w| w == p)).collect() };
    let (letter, _) = paper(country);
    let small = (letter.1 / 2.0, letter.0);
    let bar: Vec<(&str, &str)> = std::iter::once(("start", "Start")).chain(PARTS.iter().filter(|p| h.has(p.0)).map(|p| (p.0, p.1))).collect();
    let mut b = Book { out: Print::default(), size: small, y: 0.0, bar: bar.clone(), now: "start", pages: vec![] };
    let (mut notes, mut picture, mut guesses) = (vec![], None, 0);
    if h.has("plans") {
        for (i, s) in h.sheets().into_iter().enumerate() {
            guesses += list(&s["pins"]).iter().filter(|p| p["guess"] == true && h.by.get(p["full"].as_str().unwrap_or("")).is_some_and(|d| !hidden(d))).count();
            let pic = floor(&mut b, s, &h, dpi, i == 0);
            if pic.is_none() { notes.push(format!("The drawing of {} could not be read.", st(s, "name"))) }
            picture = picture.or(pic);
        }
        let gone: Vec<String> = list(&look["blueprints"]).iter().filter(|b| b["here"] != true).map(|b| st(b, "name")).collect();
        if !gone.is_empty() { notes.push(format!("Without a floor plan, because the drawing is not on this computer: {}.", gone.join(", "))) }
    }
    let drawn = b.out.pages.len();
    if h.has("keypads") { keypads(&mut b, &h) }
    if h.has("lights") { lights(&mut b, &h) }
    if h.has("scenes") { scenes(&mut b, &h) }
    if h.has("rooms") { rooms(&mut b, &h) }
    if h.has("alone") { alone(&mut b, &h) }
    // The first page says what is where, so it is written last.
    let pages: Vec<(String, usize)> = b.pages.iter().map(|(t, n)| (t.clone(), n + 1)).collect();
    let count = b.out.pages.len();
    start(&mut b, &h, day, &wish.from, guesses, picture, &pages);
    let front = b.out.pages.split_off(count);
    b.out.pages.splice(0..0, front);
    let (house, n) = (st(look, "house"), b.out.pages.len());
    for (i, p) in b.out.pages.iter_mut().enumerate() {
        let y = p.high - 11.0;
        let edge = if (1..=drawn).contains(&i) { SIDE } else { EDGE };
        p.text(edge, y, &format!("{house}, {day}{}", if guesses > 0 { ", preliminary" } else { "" }), 7.4, false, SOFT, Side::Left);
        p.text(p.wide - edge, y, &format!("{} of {n}", i + 1), 7.4, false, SOFT, Side::Right);
    }
    if guesses > 0 { notes.push(format!("It says \"Preliminary\", because nobody has looked at {} on the floor plans yet. On the Blueprints tab, \"They are all right\" settles that.", if guesses == 1 { "one place".into() } else { format!("{guesses} places") })) }
    let empty: BTreeSet<String> = h.by.values().filter(|d| matches!(icon(d), "keypad" | "grid")).map(|d| st(d, "full")).filter(|f| !h.keypads().iter().any(|k| k["full"] == f.as_str())).map(|f| crate::look::whole(h.by.get(&f).copied(), &f)).collect();
    if wish.parts.iter().any(|p| p == "keypads") && !empty.is_empty() {
        let who = if empty.len() > 4 { format!("{} keypads", empty.len()) } else { empty.into_iter().collect::<Vec<_>>().join(", ") };
        notes.push(format!("Nobody has said yet what the buttons of {who} do."))
    }
    let mut all = vec![("Start".to_string(), 1)];
    all.extend(pages);
    Made { pdf: b.out.finish(&format!("{house}: your guide")), pages: all, notes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c4_area_docs::pdf::{self, Goal};
    use c4_ctx::json;

    fn all() -> Vec<String> { PARTS.iter().map(|p| p.0.to_string()).collect() }

    #[test]
    fn a_tap_on_the_plan_leads_to_the_buttons_and_back() {
        // A drawing of one room.
        let mut d = Print::default();
        d.page(600.0, 400.0).plate([60.0, 40.0, 480.0, 300.0], 0.0, None, Some((4.0, INK)));
        let file = std::env::temp_dir().join(format!("guide-{}.pdf", std::process::id()));
        std::fs::write(&file, d.finish("A room")).unwrap();
        let d = |full: &str, icon: &str, driver: &str| json!({ "full": full, "name": full.split('/').nth(1), "icon": icon, "driver": driver });
        let mut look = json!({ "house": "Test House", "floors": [{ "name": "Main", "rooms": [{ "name": "Kitchen", "devices": [d("Kitchen/Cans", "light", "dimmer.c4z"), d("Kitchen/Sink", "light", "panel_dimmable_light.c4i"), d("Kitchen/Keypad", "keypad", "keypad.c4z"), d("Kitchen/Side Keypad", "keypad", "keypad.c4z"), d("Kitchen/Controller", "controller", "core1.c4i")] }] }],
            "scenes": [{ "name": "Dinner", "says": "Sets the Kitchen Cans to 40%." }],
            "keypads": [{ "full": "Kitchen/Keypad", "room": "Kitchen", "places": 2, "keys": [{ "name": "Cans", "size": 1, "how": "toggle", "what": "Kitchen/Cans", "lights": ["Kitchen/Cans"], "lines": [], "says": [{ "is": "", "text": "Turns the Cans on and off. Hold to dim." }] }, { "name": "Eat", "size": 1, "how": "scene", "what": "Dinner", "scenes": ["Dinner"], "lights": ["Kitchen/Cans"], "lines": [], "says": [{ "is": "", "text": "Sets the Cans to 40%." }] }] }, { "full": "Kitchen/Side Keypad", "room": "Kitchen", "places": 0, "keys": [] }],
            "blueprints": [{ "name": "Main Floor", "path": file, "here": true, "page": 1, "turn": 0, "rooms": [], "pins": [{ "full": "Kitchen/Cans", "at": [[0.3, 0.3], [0.6, 0.3]], "switch": [] }, { "full": "Kitchen/Keypad", "at": [[0.2, 0.6]], "switch": [], "guess": true }, { "full": "Kitchen/Controller", "at": [[0.8, 0.8]], "switch": [] }] }] });
        assert_eq!(parts(&look), ["plans", "keypads", "lights", "scenes", "rooms"], "nothing happens by itself here");
        let make = |look: &Value, parts: Vec<String>| { let m = draw(look, "US", "today", &Numbers::of(look), &Wish { parts, from: "Ana, 555-0100".into() }); let p = pdf::load(m.pdf).unwrap(); (m.pages, m.notes, (0..p.pages().len()).map(|n| pdf::page(&p, n)).collect::<Vec<_>>()) };
        let (contents, notes, pages) = make(&look, all());
        assert_eq!(contents.iter().map(|(t, n)| format!("{n} {t}")).collect::<Vec<_>>(), ["1 Start", "2 Main Floor", "3 Keypads", "4 Lights", "5 Scenes", "6 Rooms"]);
        // A phone makes the widest page as wide as its screen: they are all alike.
        assert!(pages.iter().all(|p| p.size.0 == 396.0), "{:?}", pages.iter().map(|p| p.size).collect::<Vec<_>>());
        let text: Vec<&str> = pages.iter().map(|p| p.text.as_str()).collect();
        assert!(text[0].contains("Ana, 555-0100") && text[0].contains("Preliminary") && text[2].contains("Hold to dim."), "{text:?}");
        // A light on a module has no switch on the wall, and the one button of a light is not told twice.
        assert!(text[3].contains("In the app") && text[3].contains("Also with Eat (K1)") && !text[3].contains("Also with Cans"), "{}", text[3]);
        assert!(!text.concat().to_lowercase().contains("controller") && !text.concat().contains(".c4"), "{text:?}");
        // From the mark on the plan to its buttons, and from there to that part of the plan.
        let to = |page: usize, want: usize| pages[page].links.iter().filter(|l| matches!(l.to, Goal::Part(p, _) | Goal::Page(p) if p == want)).count();
        assert_eq!((to(1, 2), to(2, 1)), (2, 2), "the bar on top and the keypad");
        assert!(pages[2].links.iter().any(|l| matches!(l.to, Goal::Part(1, a) if a[2] - a[0] > 50.0)));
        assert_eq!(notes.len(), 2, "one place is a guess, and one keypad has no buttons yet: {notes:?}");
        // Only what somebody wants in it.
        look["blueprints"][0]["here"] = json!(false);
        let (contents, _, pages) = make(&look, vec!["keypads".into(), "plans".into()]);
        assert_eq!((contents.len(), pages.len()), (2, 2));
        assert!(!pages[0].text.contains("Lights") && !pages[1].text.contains("On the plan"));
        let _ = std::fs::remove_file(file);
    }
}
