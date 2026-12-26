//! The last hand on every picture before it is painted: blends behind the panes, and Demo Mode.
//!
//! Both work on the finished shapes, so no screen has to know about them and none can forget.
//! Nothing here asks for another picture (except once, when a letter is drawn for the first time),
//! so a window at rest stays at rest.
use crate::themes::Blend;
use aho_corasick::{AhoCorasick, MatchKind};
use area::Value;
use egui::{Color32, Context, CornerRadius, FullOutput, Mesh, Pos2, Rect, Shape, Stroke, pos2};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Default)]
pub struct State { pub blend: Option<Blend>, pub names: Option<Arc<Names>>, drawn: HashSet<String> }
/// Add it to the window once, as a plugin.
pub struct Veil(pub Arc<Mutex<State>>);

impl egui::plugin::Plugin for Veil {
    fn debug_name(&self) -> &'static str { "veil" }
    fn output_hook(&mut self, ctx: &Context, out: &mut FullOutput) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.blend.is_none() && s.names.is_none() { return }
        let (blend, names) = (s.blend, s.names.clone());
        let window = ctx.content_rect();
        let mut fresh = false;
        for c in &mut out.shapes { let clip = &mut c.clip_rect; walk(&mut c.shape, &mut |shape| {
            if let Some(b) = &blend { shade(shape, b, window) }
            if let Some(n) = &names {
                let was = right_end(shape);
                fresh |= rename(ctx, shape, n, &mut s.drawn);
                widen(clip, was, right_end(shape));
            }
        }) }
        if let Some(n) = &names && let Some(u) = &mut out.platform_output.accesskit_update {
            for (_, node) in &mut u.nodes {
                if let Some(t) = node.label().and_then(|t| n.hide(t)) { node.set_label(t) }
                if let Some(t) = node.value().and_then(|t| n.hide(t)) { node.set_value(t) }
                if let Some(t) = node.description().and_then(|t| n.hide(t)) { node.set_description(t) }
            }
        }
        // A letter that was never drawn reaches the graphics card with the next picture.
        if fresh { ctx.request_repaint() }
    }
}
fn walk(s: &mut Shape, f: &mut impl FnMut(&mut Shape)) { if let Shape::Vec(v) = s { for s in v { walk(s, f) } } else { f(s) } }

/// A pane or the window: a blend over the whole window, of which this rectangle shows its part.
fn shade(s: &mut Shape, b: &Blend, all: Rect) {
    let Shape::Rect(r) = s else { return };
    if r.corner_radius != CornerRadius::ZERO || r.stroke != Stroke::NONE || r.blur_width != 0.0 || r.brush.is_some() { return }
    let ends = if r.fill == b.pane[0] { b.pane } else if r.fill == b.window[0] { b.window } else { return };
    let at = |p: Pos2| { let t = ((p.x - all.left()) / all.width().max(1.0) + (p.y - all.top()) / all.height().max(1.0)) / 2.0; ends[0].lerp_to_gamma(ends[1], t.clamp(0.0, 1.0)) };
    let mut m = Mesh::default();
    for p in [r.rect.left_top(), r.rect.right_top(), r.rect.right_bottom(), r.rect.left_bottom()] { m.colored_vertex(p, at(p)) }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    *s = Shape::mesh(m);
}
fn rename(ctx: &Context, s: &mut Shape, names: &Names, drawn: &mut HashSet<String>) -> bool {
    let Shape::Text(t) = s else { return false };
    let Some(new) = names.hide(&t.galley.job.text) else { return false };
    let fresh = drawn.len() < 20_000 && drawn.insert(new.clone());
    let mut job = (*t.galley.job).clone();
    job.sections.truncate(1);
    if let Some(s) = job.sections.first_mut() { s.byte_range = egui::text::ByteIndex(0)..egui::text::ByteIndex(new.len()) }
    job.text = new;
    let old = t.galley.size();
    let g = ctx.fonts_mut(|f| f.layout_job(job));
    // A single line that stood in the middle of something stays in the middle.
    if t.galley.rows.len() == 1 && g.rows.len() == 1 && centred(t.pos, old, ctx.content_rect()) { t.pos.x += (old.x - g.size().x) / 2.0 }
    t.galley = g;
    fresh
}
fn right_end(s: &Shape) -> Option<f32> { if let Shape::Text(t) = s { Some(t.pos.x + t.galley.size().x) } else { None } }
/// The text of a box is cut off right behind the real text: with a longer stand-in half a digit was missing. The cut
/// moves along; one further to the right (the edge of a pane) stays.
fn widen(clip: &mut Rect, was: Option<f32>, now: Option<f32>) {
    if let (Some(was), Some(now)) = (was, now) && now > was && (clip.right() - was).abs() < 4.0 { clip.max.x += now - was }
}
/// The project name in the title bar is the one name that is centred.
fn centred(p: Pos2, size: egui::Vec2, all: Rect) -> bool { p.y < all.top() + 34.0 && (pos2(p.x + size.x / 2.0, 0.0).x - all.center().x).abs() < 2.0 }

// ---------------------------------------------------------------- names

/// Real names and what is shown instead. The same name always gets the same stand-in.
pub struct Names { find: Option<AhoCorasick>, stand_in: Vec<String>, seen: Mutex<HashMap<String, Option<String>>> }
/// Words of the program itself. A device that is called like this gives nobody away, and hiding the
/// word would garble the menus.
const WORDS: &[&str] = &["system", "connections", "media", "agents", "programming", "tools", "drivers", "properties", "actions", "events", "lights", "light", "room", "rooms", "device", "devices", "project", "settings", "name", "type", "on", "off", "yes", "no", "add", "remove", "edit", "file", "view", "go", "help", "driver", "scene", "scenes", "variables", "timer", "music", "video", "audio", "tv", "home", "house", "main", "camera", "cameras", "remote", "controller", "network", "address", "status", "level", "version", "connect", "color", "colour", "search", "find", "script", "account", "log", "demo", "none", "all", "script", "theme", "text", "close", "cancel"];
const ROOMS: &[&str] = &["Family Room", "Kitchen", "Theater", "Primary Bedroom", "Office", "Patio", "Garage", "Equipment Rack", "Dining Room", "Guest Room", "Hallway", "Laundry", "Gym", "Pool House", "Library", "Mudroom", "Wine Room", "Nursery", "Sunroom", "Studio"];
static NUMBERS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| [
    (r"\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b", "192.0.2.10"),
    (r"(?i)\b(?:[0-9a-f]{2}[:-]){5,}[0-9a-f]{2}\b", "00:00:5e:00:53:01"),
    (r"(?i)\b[\w.+-]+@[\w-]+\.[\w.-]+\b", "someone@example.com"),
    (r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b", "00000000-0000-0000-0000-000000000000"),
    (r"(?i)\b[a-z0-9]+_[a-z0-9]+_[0-9a-f]{12}\b", "controller_000000000000"),
    (r"(?i)\b[0-9a-f]{12,}\b", "000000000000"),
    (r"(?i)\b[\w-]+\.(?:local|lan|home)\b", "device.local"),
    (r"(?:\+?\d[ -]?)?\(?\b\d{3}\)?[ -]\d{3}[ -]\d{4}\b", "555-0100"),
].into_iter().map(|(r, t)| (Regex::new(r).expect("rule"), t)).collect());

#[derive(Default)]
pub struct Collect { names: BTreeMap<String, String>, count: BTreeMap<String, usize> }
impl Collect {
    fn number(&mut self, base: &str) -> usize { let n = self.count.entry(base.into()).or_default(); *n += 1; *n }
    pub fn put(&mut self, kind: &str, icon: &str, name: &str) {
        let name = name.trim();
        if name.chars().count() < 2 || self.names.contains_key(name) || WORDS.contains(&name.to_lowercase().as_str()) || name.chars().all(|c| c.is_ascii_digit()) { return }
        let new = match kind {
            "project" => "Demo Project".to_string(),
            "site" => "Demo Home".into(),
            "building" => { let n = self.number("Building"); if n == 1 { "Main House".into() } else { format!("Building {n}") } }
            "floor" => { let n = self.number("Floor"); format!("Floor {n}") }
            "room" => { let n = self.number("Room"); let r = ROOMS[(n - 1) % ROOMS.len()]; if n <= ROOMS.len() { r.into() } else { format!("{r} {}", (n - 1) / ROOMS.len() + 1) } }
            _ => {
                let base = match icon { "" | "device" | "driver" | "proxy" | "other" | "unknown" => if matches!(kind, "device" | "") { "Device".to_string() } else { cap(kind) }, "tv" => "Display".into(), i => cap(i) };
                let n = self.number(&base);
                format!("{base} {n}")
            }
        };
        self.names.insert(name.into(), new);
    }
    /// Everything with an id, a name and a kind, however deep.
    pub fn tree(&mut self, v: &Value) {
        match v {
            Value::Object(o) => {
                let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("");
                // Rooms and places first, their names stand inside other names.
                if !s("name").is_empty() && s("kind") != "agent" { self.put(s("kind"), s("icon"), s("name")) }
                for v in o.values() { self.tree(v) }
            }
            Value::Array(a) => for v in a { self.tree(v) },
            _ => {}
        }
    }
    /// A list of one kind of thing (scenes, variables): every `name` in it.
    pub fn list(&mut self, kind: &str, v: &Value) {
        match v { Value::Object(o) => { if let Some(n) = o.get("name").and_then(Value::as_str) { self.put(kind, "", n) } for v in o.values() { self.list(kind, v) } } Value::Array(a) => for v in a { self.list(kind, v) }, _ => {} }
    }
    /// Where the house stands, from the settings of the project.
    pub fn place(&mut self, v: &Value) {
        let Some(o) = v["data"].as_object() else { return };
        for (k, v) in o {
            let (v, least, new) = (v.as_str().unwrap_or("").trim(), if matches!(k.as_str(), "latitude" | "longitude" | "zipcode") { 4 } else { 3 }, match k.as_str() { "city_name" => "Springfield", "zipcode" => "00000", "latitude" => "40.00", "longitude" => "-90.00", "project_info" => "Demo", k if ["address", "phone", "email", "customer", "street"].iter().any(|w| k.contains(w)) => "Demo", _ => continue });
            if v.len() >= least && !self.names.contains_key(v) { self.names.insert(v.into(), new.into()); }
        }
    }
    pub fn done(self) -> Names {
        // A stand-in must not be a real name of this house at another place.
        let (real, stand_in): (Vec<String>, Vec<String>) = self.names.into_iter().unzip();
        Names { find: AhoCorasick::builder().match_kind(MatchKind::LeftmostLongest).ascii_case_insensitive(true).build(&real).ok().filter(|_| !real.is_empty()), stand_in, seen: Mutex::default() }
    }
}
fn cap(s: &str) -> String { let mut s = s.replace(['-', '_'], " "); if let Some(f) = s.get_mut(..1) { f.make_ascii_uppercase() } s }

impl Names {
    /// The text to show instead, or `None` when nothing in it is private.
    pub fn hide(&self, text: &str) -> Option<String> {
        if text.len() < 2 { return None }
        if let Some(r) = self.seen.lock().unwrap_or_else(|e| e.into_inner()).get(text) { return r.clone() }
        let new = self.work_out(text);
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() > 20_000 { seen.clear() }
        seen.insert(text.into(), new.clone());
        new
    }
    fn work_out(&self, text: &str) -> Option<String> {
        let mut out = String::with_capacity(text.len());
        let (mut from, mut done) = (0, 0);
        while let Some(m) = self.find.as_ref().and_then(|f| f.find(aho_corasick::Input::new(text).range(from..))) {
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            if edge(text[..m.start()].chars().next_back()) && edge(text[m.end()..].chars().next()) {
                out += &text[done..m.start()];
                out += &self.stand_in[m.pattern().as_usize()];
                (from, done) = (m.end(), m.end());
            } else { from = m.start() + text[m.start()..].chars().next().map_or(1, char::len_utf8) }
        }
        out += &text[done..];
        for (r, to) in NUMBERS.iter() { if let std::borrow::Cow::Owned(n) = r.replace_all(&out, *to) { out = n } }
        (out != text).then_some(out)
    }
}

/// A colour halfway along a blend, for the swatches.
pub fn between(a: Color32, b: Color32) -> Color32 { a.lerp_to_gamma(b, 0.5) }

#[cfg(test)]
mod tests {
    use super::*;
    use area::json;
    fn names() -> Names {
        let mut c = Collect::default();
        c.tree(&json!({ "tree": [{ "id": 1, "kind": "project", "name": "Zanzibar Residence", "children": [{ "id": 8, "kind": "room", "name": "Quagga Den", "children": [{ "id": 31, "kind": "device", "icon": "light", "name": "Quagga Den Lamp" }, { "id": 32, "kind": "device", "icon": "light", "name": "Media" }] }] }] }));
        c.list("scene", &json!({ "scenes": [{ "scene_id": 1, "name": "Zed Evening" }] }));
        c.place(&json!({ "data": { "city_name": "Oldtown", "zipcode": "98765", "latitude": "12.3456", "uuid": "x" } }));
        c.done()
    }
    #[test]
    fn real_names_never_reach_the_picture() {
        let n = names();
        for (was, is) in [("Quagga Den", "Family Room"), ("Turn on Quagga Den Lamp", "Turn on Light 1"), ("Zanzibar Residence > quagga den", "Demo Project > Family Room"), ("Oldtown 98765, 12.3456", "Springfield 00000, 40.00"), ("Zed Evening (4 lights)", "Scene 1 (4 lights)"), ("Connected to 10.9.8.7", "Connected to 192.0.2.10"), ("00:0f:ff:11:22:33 a@b.example", "00:00:5e:00:53:01 someone@example.com"), ("control4_ea1_000fff112233", "controller_000000000000")] {
            assert_eq!(n.hide(was).as_deref(), Some(is), "{was}");
        }
        for same in ["Media", "Properties", "Quaggarium", "light_v2.c4i", "12:30 PM", "OS 3.4.2", ""] { assert_eq!(n.hide(same), None, "{same}") }
    }
    #[test]
    fn five_thousand_names_are_quick() {
        let mut c = Collect::default();
        for i in 0..5000 { c.put("device", "light", &format!("Zone {i} Pendant")) }
        let (n, t) = (c.done(), std::time::Instant::now());
        for i in 0..200 { assert!(n.hide(&format!("Turn on Zone {i} Pendant")).is_some()) }
        assert!(t.elapsed().as_millis() < 200, "{:?}", t.elapsed());
    }
    #[test]
    fn a_longer_stand_in_is_not_cut_in_half() {
        let r = |right: f32| Rect::from_min_max(pos2(0.0, 0.0), pos2(right, 20.0));
        for (right, was, now, after) in [(41.0, 40.0, 46.0, 47.0), (300.0, 40.0, 46.0, 300.0), (41.0, 40.0, 30.0, 41.0)] { let mut c = r(right); widen(&mut c, Some(was), Some(now)); assert_eq!(c.right(), after) }
    }
}
