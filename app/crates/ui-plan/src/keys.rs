//! What the buttons of a keypad do, changed where one sees them: beside the drawing, and on the Keypads tab.
//!
//! The quick way: "Add a button", then click a light on the drawing. The button is there, with the name of the light.
use crate::data::{Device, Key, Keypad, Look};
use area::{Value, json};
use egui::{CornerRadius, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use kit::theme::{body_medium, colors, small};
use kit::{Icon, Size, controls, pane, split};

/// So many places has a keypad of Control4.
pub const PLACES: i64 = 6;

/// How a button does one thing, as the plan writes it, and in words.
const WAYS: [(&str, &str); 7] = [
    ("toggle", "Turns a light on and off"), ("on", "Turns a light on"), ("off", "Turns a light off"),
    ("scene", "Starts a scene"), ("scene off", "Switches a scene off"), ("scene toggle", "Switches a scene on and off"), ("", "Nothing yet"),
];
fn scene(how: &str) -> bool { how.starts_with("scene") }

/// What one button of a keypad becomes.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// A new one below the others: its name, how it does it, and the light (`Room/Name`) or the scene.
    New(String, &'static str, String),
    Name(usize, String),
    /// What stands on it, on two lines where it is high enough. Both empty: its name.
    Engrave(usize, String, String),
    Does(usize, &'static str, String),
    /// What the client reads about it. Empty: what the program says by itself.
    Words(usize, String),
    Size(usize, i64),
    /// This one and the next change places.
    Down(usize),
    Gone(usize),
}
/// A change of one keypad: what the plan calls it, its whole name, and what is changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit { pub key: String, pub full: String, pub to: To }

/// Writes a change into a plan. A name that scripts know a button by changes there too.
pub fn change(plan: &mut Value, e: &Edit) -> bool {
    let was = plan.clone();
    // The room and the name as the plan has them: both may have a slash in them.
    let text = |d: &Value, k: &str| d[k].as_str().unwrap_or("").to_string();
    let (room, own) = plan["devices"].as_array().into_iter().flatten().map(|d| (text(d, "room"), text(d, "name"))).find(|(r, n)| e.full.eq_ignore_ascii_case(&format!("{r}/{n}"))).unwrap_or_else(|| e.full.split_once('/').map_or((String::new(), e.full.clone()), |(r, n)| (r.into(), n.into())));
    // A light of the same room goes by its short name, as somebody would write it.
    let called = |how: &str, what: &str| if scene(how) { what.to_string() } else { what.strip_prefix(&format!("{room}/")).unwrap_or(what).to_string() };
    if !plan["keypads"].is_object() { plan["keypads"] = json!({}) }
    let Some(all) = plan["keypads"].as_object_mut() else { return false };
    let key = all.keys().find(|k| k.eq_ignore_ascii_case(&e.key)).or_else(|| all.keys().find(|k| k.eq_ignore_ascii_case(&e.full))).cloned().unwrap_or_else(|| e.full.clone());
    let list = all.entry(key.clone()).or_insert_with(|| json!([]));
    let Some(keys) = list.as_array_mut() else { return false };
    let mut renamed = None;
    let size = |b: &Value| b["size"].as_i64().unwrap_or(1).max(1);
    let resize = |b: &mut Value, n: i64| if n > 1 { b["size"] = json!(n) } else if let Some(o) = b.as_object_mut() { o.remove("size"); };
    match &e.to {
        To::New(name, how, what) => {
            // On a full keypad the lowest of the tallest buttons gets smaller. (Two clicks can be quicker than the plan is read back, so this is asked here.)
            if keys.iter().map(size).sum::<i64>() >= PLACES {
                let Some(b) = keys.iter_mut().max_by_key(|b| size(b)).filter(|b| size(b) > 1) else { return false };
                let n = size(b) - 1;
                resize(b, n);
            }
            let mut b = json!({ "name": name.trim() });
            if !how.is_empty() { b[*how] = json!(called(how, what)) }
            keys.push(b)
        }
        To::Name(n, name) => if let Some(b) = keys.get_mut(*n) { let name = name.trim(); if name.is_empty() { return false } renamed = b["name"].as_str().map(|o| (o.to_string(), name.to_string())); b["name"] = json!(name) },
        To::Engrave(n, up, low) => if let Some(b) = keys.get_mut(*n).and_then(Value::as_object_mut) { let t = joined(up, low); if t.is_empty() { b.remove("engraving"); } else { b.insert("engraving".into(), json!(t)); } },
        To::Does(n, how, what) => if let Some(b) = keys.get_mut(*n).and_then(Value::as_object_mut) {
            for (k, _) in WAYS { b.remove(k); }
            // Steps of its own go with the way they were started.
            for k in ["do", "when", "in words"] { b.remove(k); }
            if *how == "do" { b.insert("do".into(), json!([])); } else if !how.is_empty() { b.insert(how.to_string(), json!(called(how, what))); }
        },
        To::Words(n, text) => if let Some(b) = keys.get_mut(*n).and_then(Value::as_object_mut) { if text.trim().is_empty() { b.remove("in words"); } else { b.insert("in words".into(), json!(text.trim())); } },
        To::Size(n, size) => if let Some(b) = keys.get_mut(*n) {
            resize(b, *size);
            // One place has room for one line.
            if *size < 2 && let Some((up, low)) = b["engraving"].as_str().map(lines) && !low.is_empty() { b["engraving"] = json!(format!("{up} {low}").trim()) }
        },
        To::Down(n) => if n + 1 < keys.len() { keys.swap(*n, n + 1) },
        To::Gone(n) => if *n < keys.len() { keys.remove(*n); },
    }
    if keys.is_empty() { all.remove(&key); }
    if all.is_empty() && let Some(p) = plan.as_object_mut() { p.remove("keypads"); }
    if let Some((old, new)) = renamed { follow(plan, &[key.as_str(), e.full.as_str(), own.as_str()], &old, &new) }
    *plan != was
}
/// The upper and the lower line of an engraving.
pub fn lines(engraving: &str) -> (String, String) { engraving.split_once('|').map_or((engraving.trim().into(), String::new()), |(u, l)| (u.trim().into(), l.trim().into())) }
fn joined(up: &str, low: &str) -> String { let (up, low) = (up.replace('|', " ").trim().to_string(), low.replace('|', " ").trim().to_string()); if low.is_empty() { up } else { format!("{up} | {low}") } }
/// What a new button takes a place away from on a keypad that is full: its name, and how high it is afterwards. As [`change`] does it.
pub fn shrinks(k: &Keypad) -> Option<(&str, i64)> {
    if k.places < PLACES { return None }
    k.keys.iter().max_by_key(|b| b.size.max(1)).filter(|b| b.size > 1).map(|b| (b.name.as_str(), b.size - 1))
}
/// `{ "key": old, "on": keypad }` wherever it stands.
fn follow(v: &mut Value, keypad: &[&str], old: &str, new: &str) {
    match v {
        Value::Array(a) => for x in a { follow(x, keypad, old, new) },
        Value::Object(o) => {
            let mine = o.get("on").and_then(Value::as_str).is_some_and(|k| keypad.iter().any(|m| m.eq_ignore_ascii_case(k)));
            if mine && o.get("key").and_then(Value::as_str).is_some_and(|k| k.eq_ignore_ascii_case(old)) { o.insert("key".into(), json!(new)); }
            for (_, x) in o.iter_mut() { follow(x, keypad, old, new) }
        }
        _ => {}
    }
}

/// What the next click on the drawing is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    /// The light that is clicked gets a new button on this keypad.
    More(String),
    /// The light that is clicked is what this button is for.
    Button(String, usize),
    /// The keypad that is clicked gets a button for this light.
    Light(String),
}

#[derive(Default)]
pub struct Keys {
    /// The button that is open: of which keypad, and which.
    pub open: Option<(String, usize)>,
    pub link: Option<Link>,
}

/// Whether the plan says what the buttons of this device do. Keypads of some other makers bring their own.
pub fn ours(d: &Device, look: &Look) -> bool {
    look.keypads.iter().any(|k| k.full == d.full) || d.icon == "keypad" && (d.driver.is_empty() || ["control4_", "configurable_keypad", "combo_dimmer", "keypad_", "pretend_"].iter().any(|s| d.driver.to_lowercase().starts_with(s)))
}
/// The keypad as the plan has it. One without a button is not in the list of keypads yet.
pub fn of(look: &Look, d: &Device) -> Keypad {
    look.keypads.iter().find(|k| k.full == d.full).cloned().unwrap_or_else(|| Keypad { name: d.name.clone(), room: d.room.clone(), full: d.full.clone(), key: d.full.clone(), ..Default::default() })
}
/// Whether one more button fits: a place is free, or a button that is taller than one can give one away.
fn fits(k: &Keypad) -> bool { k.places < PLACES || k.keys.iter().any(|b| b.size > 1) }
fn last(k: &Keypad) -> bool { k.keys.len() as i64 + 1 >= PLACES }
pub fn light(d: &Device) -> bool { matches!(d.icon.as_str(), "light" | "dimmer" | "switch") && !d.module }
/// What a button for this light is called on a keypad: its name, with the room when that is another one.
fn name(k: &Keypad, look: &Look, light: &str) -> String { let (room, name) = look.parts(light); if room == k.room { name.into() } else { crate::data::called(room, name) } }

impl Keys {
    pub fn stop(&mut self) -> bool { self.link.take().is_some() }
    /// What stands above the drawing while a click is awaited.
    pub fn says(&self, look: &Look) -> Option<String> {
        Some(match self.link.as_ref()? {
            Link::More(k) => format!("Click a light, and {} gets a button for it. Esc stops", look.said(k)),
            Link::Button(k, n) => format!("Click the light for the button {}. Esc stops", look.keypads.iter().find(|x| x.full == *k).and_then(|x| x.keys.get(*n)).map_or("", |b| &b.name)),
            Link::Light(l) => format!("Click the keypad that gets a button for {}. Esc stops", look.said(l)),
        })
    }
    /// Whether a click on this one would do something now.
    pub fn takes(&self, d: &Device, look: &Look) -> bool {
        match &self.link { None => false, Some(Link::Light(_)) => ours(d, look) && fits(&of(look, d)), Some(_) => light(d) }
    }
    /// It was clicked on the drawing.
    pub fn clicked(&mut self, d: &Device, look: &Look) -> Option<(String, Edit)> {
        if !self.takes(d, look) { return None }
        match self.link.clone()? {
            Link::More(k) => {
                let k = of(look, look.device(&k)?);
                // The next light is the next button, until the keypad is full.
                if last(&k) { self.link = None }
                Some(new(&k, look, &d.full))
            }
            Link::Button(k, n) => {
                self.link = None;
                let k = look.keypads.iter().find(|x| x.full == k)?;
                let how = WAYS.iter().find(|w| w.0 == k.keys.get(n).map_or("", |b| &b.how) && !w.0.is_empty() && !scene(w.0)).map_or("toggle", |w| w.0);
                Some(edit(k, format!("button {} of {}", k.keys.get(n)?.name, look.said(&k.full)), To::Does(n, how, d.full.clone())))
            }
            Link::Light(l) => { self.link = None; Some(new(&of(look, d), look, &l)) }
        }
    }

    /// The buttons of a keypad with what they do. The open one can be changed. `drawing`: lights can be clicked beside it.
    /// `steps`: draws the steps of a button that has its own, where they can be changed.
    pub fn show(&mut self, ui: &mut Ui, look: &Look, k: &Keypad, drawing: bool, over: &mut Option<usize>, mut steps: Option<&mut dyn FnMut(&mut Ui, usize)>) -> Option<(String, Edit)> {
        let mut out = None;
        controls::heading(ui, "Its buttons");
        if self.open.as_ref().is_some_and(|o| o.0 != k.full || o.1 >= k.keys.len()) { self.open = None }
        for (n, b) in k.keys.iter().enumerate() {
            let on = self.open.as_ref().is_some_and(|o| o.1 == n);
            if row(ui, n, b, on, over).clicked() { self.link = None; self.open = (!on).then(|| (k.full.clone(), n)); }
            if on && let Some(to) = self.body(ui, look, k, n, b, drawing, steps.take()) { out = Some(edit(k, format!("button {} of {}", b.name, look.said(&k.full)), to)) }
        }
        if k.keys.is_empty() { controls::hint(ui, "None yet."); }
        ui.add_space(5.0);
        let adding = self.link == Some(Link::More(k.full.clone()));
        if adding {
            controls::hint(ui, if drawing { "Click a light on the drawing, or choose one here." } else { "What is it for?" });
            // The lights of the room first, then the scenes: most buttons are for one of these.
            let has = |f: &str| k.keys.iter().any(|b| b.what == f);
            let near: Vec<&Device> = look.devices().filter(|d| light(d) && d.room == k.room && !has(&d.full)).collect();
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.horizontal_wrapped(|ui| {
                    for d in &near { if controls::chip(ui, &d.name, false).clicked() { out = Some(new(k, look, &d.full)) } }
                    for s in look.scenes.iter().filter(|s| !has(&s.name)) { if controls::chip(ui, &format!("Scene {}", s.name), false).clicked() { out = Some(edit(k, format!("button {} of {}", s.name, look.said(&k.full)), To::New(s.name.clone(), "scene", s.name.clone()))) } }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::None, "One without a light", controls::Tone::Quiet, true, "").clicked() { out = Some(edit(k, format!("a button of {}", look.said(&k.full)), To::New(format!("Button {}", k.keys.len() + 1), "", String::new()))) }
                if controls::button_with(ui, Icon::None, "Done", controls::Tone::Quiet, true, "").clicked() { self.link = None }
            });
            if out.is_some() && last(k) { self.link = None }
        } else if !fits(k) { controls::hint(ui, "All six places are taken."); } else {
            let r = controls::button(ui, Icon::Add, "Add a button");
            let r = if k.places >= PLACES { r.on_hover_text("The tallest button gets smaller to make room") } else { r };
            if r.clicked() { (self.open, self.link) = (None, Some(Link::More(k.full.clone()))) }
        }
        ui.add_space(6.0);
        out
    }

    /// What can be changed of one button.
    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, ui: &mut Ui, look: &Look, k: &Keypad, n: usize, b: &Key, drawing: bool, steps: Option<&mut dyn FnMut(&mut Ui, usize)>) -> Option<To> {
        let mut out = None;
        let c = colors();
        egui::Frame::new().fill(c.window).corner_radius(CornerRadius::same(7)).inner_margin(9.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.push_id(("key", &k.full, n), |ui| {
                controls::hint(ui, "Name");
                if let Some(v) = controls::typed(ui, "Name of the button", &b.name, "", 0.0) { out = Some(To::Name(n, v)) }
                ui.add_space(3.0);
                controls::hint(ui, "Engraving, two lines").on_hover_text("What stands on the button. Leave both empty and its name is engraved. A button of two places or more has room for a lower line.");
                let (up, low) = lines(&b.engraving);
                if let Some(v) = controls::typed(ui, "Engraving, upper line", &up, &b.name, 0.0) { out = Some(To::Engrave(n, v, low.clone())) }
                ui.add_enabled_ui(b.size > 1 || !low.is_empty(), |ui| if let Some(v) = controls::typed(ui, "Engraving, lower line", &low, if b.size > 1 { "Nothing on the lower line" } else { "Height 2 has room for it" }, 0.0) { out = Some(To::Engrave(n, up.clone(), v)) });
                ui.add_space(3.0);
                controls::hint(ui, "What it does");
                let mut how = b.how.clone();
                let mut ways: Vec<(String, &str)> = WAYS.iter().map(|w| (w.0.to_string(), w.1)).collect();
                ways.insert(ways.len() - 1, ("do".into(), "Runs its own steps"));
                // What it is for stays, as long as it is still a light, or still a scene.
                if controls::choice(ui, "What the button does", &mut how, &ways, 0.0) && let Some(w) = WAYS.iter().copied().chain([("do", "")]).find(|w| w.0 == how) {
                    let first = if scene(w.0) { look.scenes.first().map(|s| s.name.clone()) } else { b.lights.first().cloned().or_else(|| lights(look, &k.room).first().map(|d| d.full.clone())) };
                    let what = if scene(&b.how) == scene(w.0) && !b.what.is_empty() { Some(b.what.clone()) } else { first };
                    if w.0 == "do" { out = Some(To::Does(n, w.0, String::new())) } else if w.0.is_empty() || what.is_some() { out = Some(To::Does(n, w.0, what.unwrap_or_default())) }
                }
                let way = WAYS.iter().find(|w| w.0 == b.how && !w.0.is_empty()).map(|w| w.0);
                if let Some(w) = way {
                    ui.add_space(3.0);
                    controls::hint(ui, if scene(w) { "Scene" } else { "Light" });
                    let mut what = b.what.clone();
                    let mut all: Vec<(String, String)> = if scene(w) { look.scenes.iter().map(|s| (s.name.clone(), s.name.clone())).collect() } else { lights(look, &k.room).into_iter().map(|d| (d.full.clone(), name(k, look, &d.full))).collect() };
                    if !all.iter().any(|a| a.0.eq_ignore_ascii_case(&what)) { all.insert(0, (what.clone(), format!("{what} (not in the plan)"))) }
                    let all: Vec<(String, &str)> = all.iter().map(|a| (a.0.clone(), a.1.as_str())).collect();
                    if controls::choice(ui, if scene(w) { "Scene of the button" } else { "Light of the button" }, &mut what, &all, 0.0) { out = Some(To::Does(n, w, what)) }
                } else if b.how == "do" {
                    ui.add_space(3.0);
                    if let Some(s) = steps { s(ui, n); ui.add_space(4.0) } else {
                        for l in b.lines.iter().take(8) { crate::words::step(ui, l) }
                        controls::hint(ui, "Its steps are changed on the tab Keypads.");
                    }
                }
                if drawing && way.is_none_or(|w| !scene(w)) && b.how != "do" {
                    let waits = self.link == Some(Link::Button(k.full.clone(), n));
                    ui.add_space(3.0);
                    if controls::button_with(ui, Icon::Target, if waits { "Click the light now" } else { "Click the light on the drawing" }, controls::Tone::Quiet, true, "").clicked() { self.link = (!waits).then(|| Link::Button(k.full.clone(), n)) }
                }
                if !b.says.is_empty() || !b.words.is_empty() {
                    ui.add_space(3.0);
                    controls::hint(ui, "What the customer reads").on_hover_text("In the customer home guide, under Save or print. Empty it to get the program's own words back.");
                    let own = b.says.iter().map(|s| if s.is.is_empty() { s.text.clone() } else { format!("{}: {}", s.is, s.text) }).collect::<Vec<_>>().join(" ");
                    if let Some(t) = controls::typed_lines(ui, "What the customer reads", if b.words.is_empty() { &own } else { &b.words }, "In your own words", 2) { out = Some(To::Words(n, t)) }
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let mut size = b.size.max(1);
                    // It can grow into the places that are free.
                    let most = (PLACES - k.places + size).clamp(size, 3);
                    if most > 1 {
                        let text: Vec<(i64, String)> = (1..=most).map(|s| (s, s.to_string())).collect();
                        let text: Vec<(i64, &str)> = text.iter().map(|t| (t.0, t.1.as_str())).collect();
                        ui.label(egui::RichText::new("Height").color(c.muted));
                        if controls::segments(ui, &mut size, &text) { out = Some(To::Size(n, size)) }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, Icon::Delete, "Take this button away").clicked() { out = Some(To::Gone(n)); self.open = None }
                        if n + 1 < k.keys.len() && controls::icon_button(ui, Icon::Down, "One place down").clicked() { out = Some(To::Down(n)); self.open = Some((k.full.clone(), n + 1)) }
                        if n > 0 && controls::icon_button(ui, Icon::Up, "One place up").clicked() { out = Some(To::Down(n - 1)); self.open = Some((k.full.clone(), n - 1)) }
                    });
                });
            });
        });
        ui.add_space(4.0);
        out
    }

    /// For a light: the buttons that are about it, and one more.
    pub fn about(&mut self, ui: &mut Ui, look: &Look, d: &Device, drawing: bool, go: &mut Option<(String, usize)>) -> Option<(String, Edit)> {
        let mut out = None;
        controls::heading(ui, "On these buttons");
        let mut any = false;
        for k in &look.keypads {
            for (n, b) in k.keys.iter().enumerate().filter(|(_, b)| b.lights.contains(&d.full)) {
                any = true;
                let mut over = None;
                let said = Key { name: format!("{}: {}", look.said(&k.full), b.name), ..b.clone() };
                if row(ui, n, &said, false, &mut over).on_hover_text("Show this button").clicked() { *go = Some((k.full.clone(), n)) }
            }
        }
        if !any { controls::hint(ui, "None. Not every light needs one."); }
        ui.add_space(5.0);
        // Its own room first.
        let mut free: Vec<Keypad> = look.devices().filter(|x| ours(x, look)).map(|x| of(look, x)).filter(fits).collect();
        free.sort_by_key(|k| k.room != d.room);
        let waits = self.link == Some(Link::Light(d.full.clone()));
        if waits {
            controls::hint(ui, if drawing { "Click the keypad on the drawing, or choose it here." } else { "Which keypad?" });
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.horizontal_wrapped(|ui| for k in free.iter().take(8) { if controls::chip(ui, &look.said(&k.full), false).clicked() { out = Some(new(k, look, &d.full)) } });
            });
            if controls::button_with(ui, Icon::None, "Cancel", controls::Tone::Quiet, true, "").clicked() || out.is_some() { self.link = None }
        } else if controls::button_with(ui, Icon::Keypad, "Put it on a keypad...", controls::Tone::Normal, !free.is_empty(), "No keypad of the plan has a free place").clicked() { self.link = Some(Link::Light(d.full.clone())) }
        ui.add_space(6.0);
        out
    }
}

/// The Keypads tab: every keypad the way it hangs on the wall, and at the right the one that is being changed.
#[derive(Default)]
pub struct Pads { one: Option<String>, keys: Keys, /** The steps of a button that has its own. */ hand: crate::hand::Hand }
/// What a click on the tab Keypads changes.
pub enum Did { Key(String, Edit), Hand(crate::hand::Did) }
impl Pads {
    /// Open this keypad, at one of its buttons.
    pub fn open(&mut self, full: &str, button: Option<usize>) { self.one = Some(full.into()); self.keys.link = None; self.keys.open = button.map(|n| (full.into(), n)) }
    /// Whether there is a keypad to show, with buttons or without.
    pub fn any(look: &Look) -> bool { !look.keypads.is_empty() || look.devices().any(|d| d.icon == "keypad") }
    /// `plan`: the newest there is, for the steps of a button.
    pub fn show(&mut self, ui: &mut Ui, cx: &area::Cx, plan_name: &str, plan: &Value, look: &Look) -> Option<Did> {
        // Those without a button stand there too: they wait for one.
        let all: Vec<Keypad> = look.keypads.iter().cloned().chain(look.devices().filter(|d| ours(d, look) && !look.keypads.iter().any(|k| k.full == d.full)).map(|d| of(look, d))).collect();
        let k = self.one.as_ref().and_then(|o| all.iter().find(|k| k.full == *o));
        let rest = ui.available_rect_before_wrap();
        split::opens(ui.ctx(), "plan.pads", k.is_some());
        let [left, side] = if k.is_some() { split::columns(ui, "plan.pads", [Size::Rest(400.0), Size::Fixed(300.0, 240.0)]) } else { ui.advance_cursor_after_rect(rest); [rest, Rect::NOTHING] };
        let mut out = None;
        let on = self.one.clone().map(|o| (o, self.keys.open.as_ref().map(|x| x.1)));
        // Not without a word: these are keypads too.
        let theirs: Vec<String> = look.devices().filter(|d| d.icon == "keypad" && !ours(d, look)).map(|d| d.said()).collect();
        let mut opened: Option<(String, crate::words::Pick)> = None;
        // First, so that it stays the same list, and where it was scrolled to, when the pane beside it opens.
        pane(ui, left, |ui| { if !theirs.is_empty() { kit::states::note(ui, Icon::Info, &format!("{}: the driver brings its own buttons. Set them up after loading.", theirs.join(", "))) } if let Some((full, p)) = crate::words::keypads(ui, &all, on.as_ref().map(|o| (o.0.as_str(), o.1))) {
            opened = Some((full, p));
        } });
        if let Some(k) = k {
            pane(ui, side, |ui| {
                let mut close = false;
                controls::pane_title(ui, &look.said(&k.full), |ui| close = controls::icon_button(ui, Icon::Close, "Close this keypad").clicked());
                ui.push_id(&k.full, |ui| kit::scroll(ui, "plan.pad", |ui| controls::padded(ui, |ui| {
                    let (mut did, hand) = (None, &mut self.hand);
                    let mut steps = |ui: &mut Ui, n: usize| {
                        let list = format!("/keypads/{}/{n}", k.key.replace('~', "~0").replace('/', "~1"));
                        let Some(b) = plan.pointer(&list) else { return };
                        let name = b["name"].as_str().unwrap_or("the button");
                        did = hand.steps(ui, cx, plan_name, plan, look, &format!("{list}/do"), &k.room, "Its steps", &format!("the button {name}"));
                    };
                    out = self.keys.show(ui, look, k, false, &mut None, Some(&mut steps)).map(|(w, e)| Did::Key(w, e));
                    out = did.map(Did::Hand).or(out.take());
                })));
                if close { self.one = None }
            });
        }
        if let Some((full, p)) = opened {
            self.one = Some(full.clone());
            match p {
                crate::words::Pick::Pad => { self.keys.link = None; self.keys.open = None; }
                crate::words::Pick::Button(n) => { self.keys.link = None; self.keys.open = Some((full, n)); }
                // Straight into adding its first button.
                crate::words::Pick::Add => { self.keys.open = None; self.keys.link = Some(Link::More(full)); }
            }
        }
        out
    }
}

fn edit(k: &Keypad, what: String, to: To) -> (String, Edit) { (what, Edit { key: k.key.clone(), full: k.full.clone(), to }) }
fn new(k: &Keypad, look: &Look, light: &str) -> (String, Edit) { let n = name(k, look, light); edit(k, format!("button {n} of {}", look.said(&k.full)), To::New(n, "toggle", light.into())) }
/// Every light, those of this room first.
fn lights<'a>(look: &'a Look, near: &str) -> Vec<&'a Device> {
    let mut all: Vec<&Device> = look.devices().filter(|d| light(d)).collect();
    all.sort_by_key(|d| d.room != near);
    all
}

/// One button: its name, and below it what it does.
fn row(ui: &mut Ui, n: usize, b: &Key, on: bool, over: &mut Option<usize>) -> egui::Response {
    let c = colors();
    let text = &match b.how.as_str() { "toggle" => format!("{} on and off", b.does), _ if b.does.is_empty() => "Nothing yet".into(), _ => b.does.clone() };
    let g = ui.painter().layout(text.to_string(), small(), if on { c.select_text } else { c.muted }, ui.available_width() - 20.0);
    // A long name goes on in the next line: "Main Bedroom Bed Keypad: Goodnight".
    let name = ui.painter().layout(b.name.clone(), body_medium(), if on { c.select_text } else { c.text }, ui.available_width() - 16.0);
    let below = (4.0 + name.size().y).max(20.0);
    let (r, resp): (Rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), below + 4.0 + g.size().y), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{}: {text}", b.name)));
    if resp.hovered() || on { if resp.hovered() || over.is_none() { *over = Some(n) } ui.painter().rect_filled(r, CornerRadius::same(5), if on { c.select } else { c.row_hover }); }
    if resp.has_focus() { ui.painter().rect_stroke(r, CornerRadius::same(5), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
    ui.painter().galley(r.min + vec2(8.0, 4.0), name, c.text);
    ui.painter().galley(r.min + vec2(8.0, below), g, c.muted);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Value {
        json!({ "keypads": { "Keypad": [{ "name": "Cans", "size": 2, "toggle": "Cans" }, { "name": "Away", "do": [{ "set": "Away", "to": "yes" }], "when": "tapped" }] },
            "scripts": [{ "when": { "key": "away", "on": "Kitchen/Keypad", "is": "tapped twice" }, "do": [] }, { "when": { "key": "Away", "on": "Hall/Other" }, "do": [] }] })
    }
    fn go(p: &mut Value, to: To) -> bool { change(p, &Edit { key: "Keypad".into(), full: "Kitchen/Keypad".into(), to }) }

    #[test]
    fn buttons_come_change_and_go() {
        let mut p = plan();
        assert!(go(&mut p, To::New("Pendants".into(), "toggle", "Kitchen/Pendants".into())));
        assert!(go(&mut p, To::New("Hall Cans".into(), "on", "Hall/Cans".into())));
        assert_eq!(p["keypads"]["Keypad"][2], json!({ "name": "Pendants", "toggle": "Pendants" }));
        assert_eq!(p["keypads"]["Keypad"][3], json!({ "name": "Hall Cans", "on": "Hall/Cans" }));
        // Another light, a scene, nothing at all: never two of them at once.
        assert!(go(&mut p, To::Does(1, "scene", "Goodnight".into())));
        assert_eq!(p["keypads"]["Keypad"][1], json!({ "name": "Away", "scene": "Goodnight" }));
        assert!(go(&mut p, To::Does(0, "", String::new())));
        assert_eq!(p["keypads"]["Keypad"][0], json!({ "name": "Cans", "size": 2 }));
        assert!(go(&mut p, To::Size(0, 1)) && p["keypads"]["Keypad"][0].get("size").is_none());
        assert!(go(&mut p, To::Down(0)) && p["keypads"]["Keypad"][1]["name"] == "Cans");
        assert!(!go(&mut p, To::Down(3)), "the last one stays the last one");
        for _ in 0..4 { assert!(go(&mut p, To::Gone(0))); }
        assert!(p.get("keypads").is_none(), "a keypad without buttons is not in the way");
    }
    #[test]
    fn a_tall_button_makes_room() {
        let mut p = json!({ "keypads": { "Keypad": [{ "name": "A", "size": 2 }, { "name": "B", "size": 3 }, { "name": "C" }] } });
        for n in 1..4 { assert!(go(&mut p, To::New(format!("New {n}"), "toggle", "Kitchen/Cans".into())), "{n}"); }
        let sizes: Vec<_> = p["keypads"]["Keypad"].as_array().unwrap().iter().map(|b| b["size"].as_i64().unwrap_or(1)).collect();
        assert_eq!(sizes, [1, 1, 1, 1, 1, 1]);
        assert!(!go(&mut p, To::New("One too many".into(), "", String::new())));
    }
    #[test]
    fn a_new_name_is_known_to_the_scripts() {
        let mut p = plan();
        assert!(go(&mut p, To::Name(1, " Leaving ".into())));
        assert_eq!((&p["keypads"]["Keypad"][1]["name"], &p["scripts"][0]["when"]["key"], &p["scripts"][1]["when"]["key"]), (&json!("Leaving"), &json!("Leaving"), &json!("Away")));
        assert!(!go(&mut p, To::Name(1, "  ".into())));
        // An upper and a lower engraving; one place keeps both words on one line.
        assert!(go(&mut p, To::Engrave(0, "Cans".into(), " Island ".into())) && p["keypads"]["Keypad"][0]["engraving"] == "Cans | Island");
        assert_eq!(lines("Cans | Island"), ("Cans".to_string(), "Island".to_string()));
        assert!(go(&mut p, To::Size(0, 1)) && p["keypads"]["Keypad"][0]["engraving"] == "Cans Island");
        assert!(go(&mut p, To::Engrave(0, " ".into(), String::new())) && p["keypads"]["Keypad"][0].get("engraving").is_none());
        // What the client reads about it goes with what it does.
        assert!(go(&mut p, To::Words(1, " Press it when you leave. ".into())) && p["keypads"]["Keypad"][1]["in words"] == "Press it when you leave.");
        assert!(go(&mut p, To::Words(1, " ".into())) && p["keypads"]["Keypad"][1].get("in words").is_none());
    }
    #[test]
    fn a_keypad_that_has_none_gets_its_first_button() {
        let mut p = json!({ "devices": [] });
        assert!(change(&mut p, &Edit { key: "Hall/Keypad".into(), full: "Hall/Keypad".into(), to: To::New("Cans".into(), "toggle", "Hall/Cans".into()) }));
        assert_eq!(p["keypads"], json!({ "Hall/Keypad": [{ "name": "Cans", "toggle": "Cans" }] }));
    }
}
