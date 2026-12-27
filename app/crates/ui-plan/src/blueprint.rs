//! The floor plans of the house, with every light, keypad and TV where it goes.
//!
//! What has no place yet stands at the left: drag it onto the drawing, or click it and then click where it is. A round mark
//! is where something is. A hollow one is a guess that nobody has looked at yet. Nothing of this goes into the project: it is
//! for the people who build the house, and for whoever wants to know which light that is.
use crate::data::{Device, Key, Look, Mark, Pin, Sheet, called, many};
use crate::grid::put;
use crate::house::House;
use crate::keys::{self, Keys};
use crate::shelf::{self, Added, KINDS, Shelf};
use area::{Cx, Value, json};
use egui::epaint::QuadraticBezierShape;
use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Key as Press, Painter, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use kit::drag::{self, Held};
use kit::theme::{colors, sizes, small};
use kit::{Ask, Files, Icon, Size, controls, dialog, menu, pane, split, states};
use reader::drawing::{Drawing, Pages, View};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

pub type Spot = [f64; 2];
/// What is carried from the list: devices of the plan.
const KIND: &str = "place";
const ROW: f32 = 25.0;

/// A change of the blueprints of a plan. The first number says which one.
#[derive(Debug, Clone, PartialEq)]
pub enum Put {
    New(Vec<Value>),
    /// Where a device is, as the plan calls it: all of its places. None: off the drawing. `true`: a guess.
    At(usize, String, Vec<Spot>, bool),
    /// Where the dimmer of a light sits in the wall.
    Switch(usize, String, Vec<Spot>),
    /// Somebody looked, and it is right.
    Sure(usize, Vec<String>),
    /// Where a room is. None: no longer marked.
    Room(usize, String, Option<[f64; 4]>),
    /// A room that the plan does not have yet, and where it is.
    NewRoom(usize, String, [f64; 4]),
    /// A new device, with its place.
    Device(usize, Added),
    /// What a button of a keypad does.
    Button(keys::Edit),
    Name(usize, String),
    /// A quarter to the right.
    Turn(usize),
    Remove(usize),
}

/// Writes the changes into a plan. False: there was nothing to do.
pub fn change(plan: &mut Value, all: &[Put]) -> bool {
    let round = |v: f64| Value::from((v.clamp(0.0, 1.0) * 10_000.0).round() / 10_000.0);
    let spot = |s: &Spot| json!([round(s[0]), round(s[1])]);
    let was = plan.clone();
    for p in all {
        if let Put::New(v) = p {
            if !plan["blueprints"].is_array() { plan["blueprints"] = json!([]) }
            if let Some(a) = plan["blueprints"].as_array_mut() { a.extend(v.iter().cloned()) }
            continue;
        }
        match p {
            Put::NewRoom(i, name, area) => { room(plan, *i, name); change(plan, &[Put::Room(*i, name.clone(), Some(*area))]); continue }
            Put::Button(e) => { keys::change(plan, e); continue }
            Put::Device(i, d) => { device(plan, *i, d); change(plan, &[Put::At(*i, d.full(), d.at.clone(), false)]); continue }
            _ => {}
        }
        let (Put::At(i, ..) | Put::Switch(i, ..) | Put::Sure(i, _) | Put::Room(i, ..) | Put::Name(i, _) | Put::Turn(i) | Put::Remove(i)) = p else { continue };
        let Some(sheets) = plan["blueprints"].as_array_mut().filter(|a| *i < a.len()) else { continue };
        if matches!(p, Put::Remove(_)) { sheets.remove(*i); continue }
        let b = &mut sheets[*i];
        let mut unsure: Vec<String> = b["guessed"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        match p {
            Put::At(_, name, at, _) | Put::Switch(_, name, at) => {
                let part = if matches!(p, Put::At(..)) { "places" } else { "switches" };
                unsure.retain(|u| !same(u, name));
                if let Some(o) = b[part].as_object_mut() { o.retain(|k, _| !same(k, name)) }
                if let [one] = &at[..] { b[part][name.as_str()] = spot(one) } else if !at.is_empty() { b[part][name.as_str()] = at.iter().map(spot).collect() }
                if matches!(p, Put::At(.., true)) && !at.is_empty() { unsure.push(name.clone()) }
            }
            Put::Sure(_, names) => unsure.retain(|u| !names.iter().any(|n| same(u, n))),
            Put::Room(_, name, area) => {
                if let Some(o) = b["rooms"].as_object_mut() { o.retain(|k, _| !same(k, name)) }
                if let Some([l, t, r, d]) = area { b["rooms"][name.as_str()] = json!([round(*l), round(*t), round(*r), round(*d)]) }
            }
            Put::Name(_, n) => b["name"] = json!(n),
            Put::Turn(_) => {
                b["turn"] = json!((b["turn"].as_i64().unwrap_or(0) + 90).rem_euclid(360));
                // The sheet turns, and everything on it stays where it was.
                let turned = |v: &Value| match (v[0].as_f64(), v[1].as_f64()) { (Some(x), Some(y)) => spot(&[1.0 - y, x]), _ => v.clone() };
                for part in ["places", "switches"] { for v in b[part].as_object_mut().into_iter().flat_map(|o| o.values_mut()) { *v = if v[0].is_array() { v.as_array().into_iter().flatten().map(turned).collect() } else { turned(v) } } }
                for v in b["rooms"].as_object_mut().into_iter().flat_map(|o| o.values_mut()) { if let [Some(l), Some(t), Some(r), Some(d)] = [0, 1, 2, 3].map(|i| v[i].as_f64()) { *v = json!([round(1.0 - d), round(l), round(1.0 - t), round(r)]) } }
            }
            _ => {}
        }
        if let Some(o) = b.as_object_mut() {
            if unsure.is_empty() { o.remove("guessed"); } else { unsure.sort(); unsure.dedup(); o.insert("guessed".into(), json!(unsure)); }
            for k in ["places", "switches", "rooms"] { if o.get(k).is_some_and(|v| v.is_null() || v.as_object().is_some_and(|m| m.is_empty())) { o.remove(k); } }
        }
    }
    *plan != was
}

/// Puts a room into the plan that it does not have yet: on the floor that this blueprint shows.
fn room(plan: &mut Value, sheet: usize, name: &str) {
    let same = |v: &Value, n: &str| v.as_str().is_some_and(|v| v.trim().eq_ignore_ascii_case(n.trim()));
    let rooms = |f: &Value| f["rooms"].as_array().cloned().unwrap_or_default();
    if !plan["floors"].is_array() { plan["floors"] = json!([]) }
    if plan["floors"].as_array().into_iter().flatten().any(|f| rooms(f).iter().any(|r| same(r, name))) { return }
    let b = &plan["blueprints"][sheet];
    let title = b["name"].as_str().unwrap_or("Main Floor").to_string();
    let marked: Vec<String> = b["rooms"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
    let Some(floors) = plan["floors"].as_array_mut() else { return };
    let on = |f: &Value| rooms(f).iter().filter(|r| marked.iter().any(|m| same(r, m))).count();
    let n = floors.iter().position(|f| same(&f["name"], &title)).or_else(|| (0..floors.len()).filter(|i| on(&floors[*i]) > 0).max_by_key(|i| on(&floors[*i]))).unwrap_or_else(|| { floors.push(json!({ "name": title, "rooms": [] })); floors.len() - 1 });
    if !floors[n]["rooms"].is_array() { floors[n]["rooms"] = json!([]) }
    if let Some(a) = floors[n]["rooms"].as_array_mut() { a.push(json!(name.trim())) }
}
/// Puts a new device into the plan, and the cable from its module.
pub(crate) fn device(plan: &mut Value, sheet: usize, d: &Added) {
    room(plan, sheet, &d.room);
    let mut new = json!({ "name": d.name.trim(), "room": d.room.trim() });
    if !d.driver.is_empty() { new["driver"] = json!(d.driver) }
    // What it is says the driver, when it has one.
    if d.driver.is_empty() || d.driver == shelf::NONE { new["kind"] = json!(d.is) }
    let mut put = |part: &str, v: Value| { if !plan[part].is_array() { plan[part] = json!([]) } if let Some(a) = plan[part].as_array_mut() { a.push(v) } };
    put("devices", new);
    if let Some((module, n)) = &d.on { put("cables", json!({ "from": format!("{module}:{n}"), "to": d.full() })) }
}

/// Kinds of things that can be hidden, and the icons that belong to them. The last one takes the rest.
const LAYERS: [(&str, &[&str]); 8] = [
    ("Lights", &["light", "dimmer", "switch", "outlet"]), ("Keypads", &["keypad", "grid", "touchscreen", "remote"]),
    ("Audio and video", &["tv", "projector", "receiver", "amplifier", "speaker", "music", "media-player", "disc", "tuner", "satellite", "film"]), ("Shades", &["blinds"]),
    ("Comfort", &["thermostat", "fan", "fireplace", "pool", "water", "sprinkler"]), ("Security", &["security", "lock", "unlock", "motion", "sensor", "camera", "doorstation", "garage", "contact"]),
    ("Network", &["network", "wifi", "controller", "hub", "zigbee"]), ("Other", &[]),
];
fn layer(icon: &str) -> usize { LAYERS.iter().position(|l| l.1.contains(&icon)).unwrap_or(LAYERS.len() - 1) }

/// So many places spread over an area, in rows.
fn spread(n: usize, [l, t, r, d]: [f64; 4]) -> Vec<Spot> {
    let cols = ((n as f64 * ((r - l) / (d - t).max(1e-6)).clamp(0.2, 5.0)).sqrt().ceil() as usize).clamp(1, n.max(1));
    let rows = n.div_ceil(cols).max(1);
    (0..n).map(|i| [l + (r - l) * ((i % cols) as f64 + 1.0) / (cols as f64 + 1.0), t + (d - t) * ((i / cols) as f64 + 1.0) / (rows as f64 + 1.0)]).collect()
}
/// The two kinds of drawing a plan has, first in the bar of both. Answers whether the rack is the one to show.
pub fn drawings(ui: &mut Ui, rack: bool) -> bool {
    let mut now = rack;
    controls::segments(ui, &mut now, &[(false, "Floor plans"), (true, "Rack")]);
    ui.add_space(6.0);
    now
}
fn inside(a: &[f64; 4], p: Spot) -> bool { p[0] >= a[0] && p[0] <= a[2] && p[1] >= a[1] && p[1] <= a[3] }
/// The room at a place: the smallest one that is marked there.
fn room_at(s: &Sheet, p: Spot) -> Option<&Mark> { s.rooms.iter().filter(|r| inside(&r.area, p)).min_by(|a, b| size(&a.area).total_cmp(&size(&b.area))) }
fn size(a: &[f64; 4]) -> f64 { (a[2] - a[0]) * (a[3] - a[1]) }
/// The same for a device: its own room wins where two of them overlap, as they do along a wall.
fn stands<'a>(s: &'a Sheet, p: Spot, room: &str) -> Option<&'a Mark> { s.rooms.iter().find(|r| r.name == room && inside(&r.area, p)).or_else(|| room_at(s, p)) }
fn part(v: &View, p: Pos2) -> Spot { v.part(p).map(|x| (x as f64).clamp(0.0, 1.0)) }
fn at(v: &View, s: Spot) -> Pos2 { v.at(s.map(|x| x as f32)) }

/// Pages of a file that came in, of which somebody chooses the floor plans.
struct Adding { file: String, name: String, path: PathBuf, count: usize, pages: Pages, on: BTreeSet<usize>, names: BTreeMap<usize, String> }
enum About { Name(usize), Remove(usize) }
/// A mark that is being moved: the device, which of its places, and all of them with Shift. `switch`: it is its dimmer in the wall.
struct Moving { full: String, switch: bool, lamp: usize, all: bool, from: Vec<Spot>, by: Vec2, now: Vec<Spot>, /** The pane at the right was open when it was taken up. */ aside: bool }
/// The next click on the drawing puts this device there, or its switch.
#[derive(Clone, Default)]
struct Armed { full: String, more: bool, switch: bool }

#[derive(Default)]
pub struct Blueprints {
    /// Somebody went over to the rack.
    pub rack: bool,
    /// The name of the one that is shown.
    shown: Option<String>,
    drawing: Drawing,
    hidden: BTreeSet<usize>,
    /// Rooms are shown, and marked by drawing across them.
    rooms: bool,
    armed: Option<Armed>,
    moving: Option<Moving>,
    /// A room that is being marked: where it began.
    boxing: Option<Spot>,
    /// It is drawn, and waits for its name.
    boxed: Option<([f64; 4], Pos2)>,
    /// A corner of a marked room in the hand: the room, its box now, and which sides move.
    corner: Option<(String, [f64; 4], [bool; 2])>,
    /// The button of a keypad the pointer is on, at the right, or the open one.
    key: Option<usize>,
    keys: Keys,
    pick: Option<Files<()>>,
    adding: Option<Adding>,
    ask: Option<Ask<About>>,
    /// A place to go to as soon as the drawing is there.
    seek: Option<Spot>,
    /// The blueprints as they are written right now, before they are read back.
    now: Option<Vec<Sheet>>,
    /// What new there is to put down.
    shelf: Shelf,
    /// The name of a new room that is being typed.
    room: String,
}

/// What the page wants done.
pub enum Want {
    /// Change the plan: what it is called for Undo, and how.
    Put(String, Vec<Put>),
    /// Take these files in.
    Take(Vec<PathBuf>),
    /// Something of the device at the right.
    Act(crate::Act),
    /// Ask the AI for the rest.
    Ai(String),
}

/// Whether the paper is dark, from one day to the next.
const DARK: &str = "plan.dark";
const FOR_AI: &str = "Look at the blueprints. Put every device that has no place yet where it belongs, and mark every room that is not marked. Leave the places that are there already, and change nothing else in the plan.";

impl Blueprints {
    pub fn forget(&mut self) { *self = Blueprints { hidden: std::mem::take(&mut self.hidden), ..Default::default() } }
    /// The plan was written and is not read back yet: this is what it says.
    pub fn is(&mut self, plan: Option<&Value>, folder: &str) { self.now = plan.map(|p| c4_area_plan::blueprint::of(p, Path::new(folder)).into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()) }
    pub fn open(&mut self) { self.pick = Some(Files::many("Add a blueprint", "Add", ()).kind("Floor plans", &c4_area_plan::blueprint::ENDS)) }

    /// A file was taken in: `{ file, name, path, pages }`.
    pub fn arrived(&mut self, v: &Value, look: &Look) -> Option<Want> {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let count = v["pages"].as_array().map_or(0, Vec::len);
        let free = self.free(look);
        if count == 1 {
            // The name of the file says which floor it is, or else it is the next one.
            let low = text("name").to_lowercase();
            let first = look.floors.iter().all(|f| f.rooms.is_empty()) && self.sheets(look).is_empty();
            let name = free.iter().find(|f| low.contains(&f.to_lowercase())).or(free.first()).cloned().unwrap_or_else(|| if first { "Main Floor".into() } else { text("name") });
            self.shown = Some(name.clone());
            return Some(Want::Put(format!("blueprint {name}"), vec![Put::New(vec![json!({ "name": name, "file": text("file"), "page": 1 })])]));
        }
        self.adding = Some(Adding { file: text("file"), name: text("name"), path: text("path").into(), count, pages: Pages::default(), on: BTreeSet::new(), names: BTreeMap::new() });
        None
    }
    /// The floors that have no blueprint yet.
    fn free(&self, look: &Look) -> Vec<String> {
        let has: Vec<&str> = self.sheets(look).iter().map(|s| s.name.as_str()).collect::<Vec<_>>();
        look.floors.iter().map(|f| f.name.clone()).filter(|n| !n.is_empty() && !has.iter().any(|h| h.eq_ignore_ascii_case(n))).collect()
    }
    fn sheets<'a>(&'a self, look: &'a Look) -> &'a [Sheet] { self.now.as_deref().unwrap_or(&look.blueprints) }
    /// Show this device where it is.
    pub fn seek(&mut self, look: &Look, full: &str) -> bool {
        let Some((name, spot)) = self.sheets(look).iter().find_map(|s| Some((s.name.clone(), *s.pins.iter().find(|p| p.full == full)?.at.first()?))) else { return false };
        (self.shown, self.seek) = (Some(name), Some(spot));
        true
    }
    pub fn has(&self, look: &Look, full: &str) -> Option<String> { self.sheets(look).iter().find(|s| s.pins.iter().any(|p| p.full == full)).map(|s| s.name.clone()) }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, look: &Look, house: &mut House, ai: bool) -> Option<Want> {
        let mut want = None;
        self.rack = false;
        if let Some((_, paths)) = Files::show(&mut self.pick, ui.ctx()) { want = Some(Want::Take(paths)) }
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() { want = Some(Want::Take(dropped)) }
        if let Some(w) = self.choose(ui, look) { want = Some(w) }
        let sheets: Vec<Sheet> = self.sheets(look).to_vec();
        if let Some((a, typed)) = Ask::show(&mut self.ask, ui.ctx()) {
            let name = |i: usize| sheets.get(i).map_or(String::new(), |s| s.name.clone());
            match a {
                About::Name(i) => { self.shown = Some(typed.clone()); want = Some(Want::Put(format!("name of the blueprint {}", name(i)), vec![Put::Name(i, typed)])) }
                About::Remove(i) => want = Some(Want::Put(format!("removing the blueprint {}", name(i)), vec![Put::Remove(i)])),
            }
        }
        if sheets.is_empty() {
            controls::toolbar(ui, |ui| self.rack = drawings(ui, false));
            if states::offer(ui, Icon::AreaPlan, "No blueprint yet", &format!("Add the floor plan of the house: a PDF, a scan or a photo{}. Then every light, keypad and TV gets its place on it.", if kit::files::drops() { ", or drop it here" } else { "" }), &[(Icon::Add, "Add a blueprint...")]).is_some() { self.open() }
            return want;
        }
        self.drawing.dark = cx.settings.get(DARK).and_then(Value::as_bool).unwrap_or(false);
        let i = self.shown.as_ref().and_then(|n| sheets.iter().position(|s| s.name == *n)).unwrap_or(0);
        if let Some(w) = self.bar(ui, cx, &sheets, i, look) { want = Some(w) }
        let sheet = &sheets[i];
        let placed: HashSet<&str> = sheets.iter().flat_map(|s| &s.pins).map(|p| p.full.as_str()).collect();
        let picked = house.device.as_ref().and_then(|d| look.device(d)).cloned();
        // The list takes room only while something has no place.
        let left = look.devices().any(|d| !placed.contains(d.full.as_str()));
        let [list, rest] = if left { split::columns(ui, "plan.blueprints", [Size::Fixed(225.0, 170.0), Size::Rest(520.0)]) } else { [Rect::NOTHING, ui.available_rect_before_wrap()] };
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rest).id_salt("plan.paper"));
        // Something in the hand: the drawing stays where it is until it is let go, or it would slide away under the mouse.
        let aside = picked.is_some() && self.moving.as_ref().is_none_or(|m| m.aside);
        split::opens(ui.ctx(), "plan.blueprint", aside);
        let [paper, side] = if aside { split::columns(&mut inner, "plan.blueprint", [Size::Rest(300.0), Size::Fixed(300.0, 240.0)]) } else { [rest, Rect::NOTHING] };
        if left { pane(ui, list, |ui| if let Some(w) = self.waiting(ui, look, i, &sheets, &placed, &house.find, ai) { want = Some(w) }) }
        // What the keys of the picked keypad do is drawn on the plan, so the pane at the right comes first.
        let (mut key, mut go) = (None, None);
        if let Some(d) = picked.as_ref().filter(|_| aside) {
            let act = pane(ui, side, |ui| house.about(ui, look, d, |ui| self.here(ui, look, sheet, i, d, &mut key, &mut go, &mut want)));
            if let Some(a) = act { want = Some(Want::Act(a)) }
        } else { self.keys.stop(); }
        self.key = key;
        if go.is_some() { house.device = go }
        pane(ui, paper, |ui| if let Some(w) = self.paper(ui, cx, look, sheet, i, house) { want = Some(w) });
        want
    }

    // ------------------------------------------------------------ above the drawing
    fn bar(&mut self, ui: &mut Ui, cx: &mut Cx, sheets: &[Sheet], i: usize, look: &Look) -> Option<Want> {
        let mut want = None;
        controls::toolbar(ui, |ui| {
            self.rack = drawings(ui, false);
            let mut now = i;
            let names: Vec<(usize, &str)> = sheets.iter().enumerate().map(|(n, s)| (n, s.name.as_str())).collect();
            // A few floors stand side by side, many go into a list.
            let changed = if sheets.len() <= 4 { controls::segments(ui, &mut now, &names) } else { controls::choice(ui, "Blueprint", &mut now, &names, 180.0) };
            if changed { self.shown = Some(sheets[now].name.clone()); self.stop() }
            let tip = if kit::files::drops() { "The floor plan of another floor: a PDF, a scan or a photo. Or drop the file on this page" } else { "The floor plan of another floor: a PDF, a scan or a photo" };
            if (if ui.available_width() > 520.0 { controls::button(ui, Icon::Upload, "Add a blueprint...").on_hover_text(tip) } else { controls::icon_button(ui, Icon::Upload, "Add a blueprint...") }).clicked() { self.open() }
            // In a small window the bin, Rooms and Dark paper stand in the menu only: the buttons would lie on each other.
            let tight = ui.available_width() < 9.0 * (kit::theme::sizes().control + 8.0) + 24.0;
            let mut gone = !tight && controls::icon_button(ui, Icon::Delete, "Remove this blueprint...").clicked();
            let (mut dark, mut rooms) = (false, false);
            let r = controls::icon_button(ui, Icon::More, "More for this blueprint");
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(190.0);
                if menu::item(ui, Icon::Rename, "Rename...", "").clicked() { self.ask = Some(Ask::text("Rename the blueprint", "New name", &sheets[i].name, "Rename", About::Name(i))) }
                if menu::item(ui, Icon::Refresh, "Turn it to the right", "").clicked() { want = Some(Want::Put(format!("turning {}", sheets[i].name), vec![Put::Turn(i)])) }
                if tight {
                    menu::separator(ui);
                    rooms = menu::check(ui, "Rooms", self.rooms).clicked();
                    dark = menu::check(ui, "Dark paper", self.drawing.dark).clicked();
                }
                menu::separator(ui);
                if menu::danger(ui, Icon::Delete, "Remove...", "").clicked() { gone = true }
            });
            if gone { self.ask = Some(Ask::danger("Remove this blueprint?", format!("\"{}\" and the places on it leave the plan. The devices stay, and so does the file of the drawing.", sheets[i].name), "Remove", About::Remove(i))) }
            ui.add_space(8.0);
            let mut there = [false; LAYERS.len()];
            for p in &sheets[i].pins { if let Some(d) = look.device(&p.full) { there[layer(&d.icon)] = true } }
            ui.spacing_mut().item_spacing.x = 5.0;
            // The buttons at the right keep their place. What does not fit before them goes into a menu.
            let right = if tight { 3.0 } else { 5.0 } * (kit::theme::sizes().control + 5.0) + 8.0;
            let wide: f32 = LAYERS.iter().enumerate().filter(|(n, _)| there[*n]).map(|(_, (name, _))| ui.painter().layout_no_wrap(name.to_string(), kit::theme::body_medium(), Color32::WHITE).size().x + 25.0).sum();
            if wide > ui.available_width() - right {
                // In the smallest window not even the word fits.
                let word = ui.painter().layout_no_wrap("Layers".into(), kit::theme::body_medium(), Color32::WHITE).size().x + 44.0;
                let r = if word > ui.available_width() - right { controls::icon_button(ui, Icon::Eye, "Layers") } else { controls::button(ui, Icon::Eye, "Layers") };
                egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_min_width(170.0);
                    for (n, (name, _)) in LAYERS.iter().enumerate().filter(|(n, _)| there[*n]) {
                        if menu::check(ui, name, !self.hidden.contains(&n)).clicked() && !self.hidden.remove(&n) { self.hidden.insert(n); }
                    }
                });
            } else { for (n, (name, _)) in LAYERS.iter().enumerate().filter(|(n, _)| there[*n]) {
                let on = !self.hidden.contains(&n);
                if controls::chip(ui, name, on).on_hover_text(if on { "Click to hide them" } else { "Click to show them" }).clicked() && !self.hidden.remove(&n) { self.hidden.insert(n); }
            } }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if controls::icon_button(ui, Icon::Target, "Zoom to Fit. Once more for the whole sheet").clicked() { self.drawing.home = home(&sheets[i]); self.drawing.fit() }
                if controls::icon_button(ui, Icon::Add, "Zoom In").clicked() { self.drawing.zoom_by(1.4) }
                if controls::icon_button(ui, Icon::Remove, "Zoom Out").clicked() { self.drawing.zoom_by(1.0 / 1.4) }
                dark |= !tight && controls::icon_toggle(ui, Icon::Moon, "Dark paper", self.drawing.dark).clicked();
                rooms |= !tight && controls::icon_toggle(ui, Icon::Room, "Rooms: see where they are, and mark one by drawing across it", self.rooms).clicked();
            });
            if dark { self.drawing.dark = !self.drawing.dark; cx.settings.set(DARK, self.drawing.dark) }
            if rooms { self.rooms = !self.rooms; self.stop() }
        });
        want
    }
    fn stop(&mut self) { self.shelf.stop(); (self.armed, self.moving, self.boxing, self.boxed, self.corner) = (None, None, None, None, None) }

    // ------------------------------------------------------------ what has no place yet
    fn waiting(&mut self, ui: &mut Ui, look: &Look, i: usize, sheets: &[Sheet], placed: &HashSet<&str>, find: &str, ai: bool) -> Option<Want> {
        let mut want = None;
        let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let left: Vec<(&str, Vec<&Device>)> = look.floors.iter().flat_map(|f| &f.rooms).map(|r| (r.name.as_str(), r.devices.iter().filter(|d| !placed.contains(d.full.as_str())).filter(|d| { let s = format!("{} {}", d.full, d.what).to_lowercase(); words.iter().all(|w| s.contains(w)) }).collect::<Vec<_>>())).filter(|r| !r.1.is_empty()).collect();
        let n: usize = left.iter().map(|r| r.1.len()).sum();
        // Whatever stands in a room that is marked somewhere can go there in one step.
        let marked = |room: &str| sheets.iter().enumerate().map(|(n, s)| ((n + sheets.len() - i) % sheets.len(), n, s)).filter_map(|(near, n, s)| Some((near, n, s.rooms.iter().find(|m| m.name == room)?.area))).min_by_key(|x| x.0).map(|x| (x.1, x.2));
        let into = |rooms: &[(&str, Vec<&Device>)]| -> Vec<Put> { rooms.iter().filter_map(|(r, v)| Some((marked(r)?, v))).flat_map(|((s, a), v)| spread(v.len(), a).into_iter().zip(v.iter()).map(move |(p, d)| Put::At(s, d.full.clone(), vec![p], true)).collect::<Vec<_>>()).collect() };
        controls::pane_title(ui, "Not on a blueprint yet", |ui| {
            if n == 0 { return }
            if ai && controls::icon_button(ui, Icon::Ai, "Let the AI place them...").clicked() { want = Some(Want::Ai(FOR_AI.into())) }
            let all = into(&left);
            if !all.is_empty() && controls::icon_button(ui, Icon::Room, "Put them all into their rooms, as a guess").clicked() { want = Some(Want::Put(format!("places of {}", many(all.len(), "device")), all)) }
        });
        if n == 0 { states::empty(ui, Icon::Search, "Nothing here", "Nothing without a place has these words."); return want }
        kit::scroll(ui, "plan.waiting", |ui| {
            let c = colors();
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            for (room, v) in &left {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW + 3.0), Sense::hover());
                let head = ui.interact(r, ui.scope_id().with(("room", room)), Sense::click_and_drag());
                head.widget_info(|| WidgetInfo::labeled(Role::Label, true, *room));
                if head.hovered() { ui.painter().rect_filled(r.shrink2(vec2(4.0, 1.0)), CornerRadius::same(5), c.row_hover); }
                put(ui, r, r.left() + 12.0, room, c.muted, r.width() - 50.0);
                let names: Vec<String> = v.iter().map(|d| d.full.clone()).collect();
                if head.drag_started() { drag::lift(ui.ctx(), Held::new(KIND, vec![0; v.len()], &format!("{room}: {}", v[0].name), Icon::Room).with(names.clone())) }
                head.on_hover_text("Drag it onto the drawing to put down everything of this room").context_menu(|ui| {
                    ui.set_min_width(200.0);
                    let can = marked(room).is_some();
                    if menu::item_with(ui, Icon::Room, "Put them into their room", "", None, if can { "" } else { "This room is not marked on a drawing yet" }).clicked() { let all = into(&[(*room, v.clone())]); want = Some(Want::Put(format!("places in {room}"), all)) }
                });
                for d in v {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                    let row = r.shrink2(vec2(4.0, 0.0));
                    let resp = ui.interact(row, ui.scope_id().with(("wait", &d.full)), Sense::click_and_drag());
                    let on = self.armed.as_ref().is_some_and(|a| a.full == d.full);
                    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &d.name));
                    if on || resp.hovered() { ui.painter().rect_filled(row, CornerRadius::same(5), if on { c.select } else { c.row_hover }); }
                    if resp.has_focus() { ui.painter().rect_stroke(row, CornerRadius::same(5), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
                    let icon = Icon::named(&d.icon);
                    icon.paint(ui.painter(), pos2(row.left() + 22.0, row.center().y), sizes().icon - 1.0, if on { c.select_text } else { icon.hue() });
                    put(ui, row, row.left() + 38.0, &d.name, if on { c.select_text } else { c.text }, row.width() - 46.0);
                    if resp.drag_started() { self.stop(); drag::lift(ui.ctx(), Held::new(KIND, vec![0], &look.said(&d.full), icon).with(vec![d.full.clone()])) }
                    if resp.clicked() { self.stop(); if !on { self.armed = Some(Armed { full: d.full.clone(), ..Default::default() }) } }
                    resp.on_hover_text("Drag it to where it is, or click it and then click there").on_hover_cursor(CursorIcon::Grab);
                }
                ui.add_space(4.0);
            }
        });
        want
    }

    // ------------------------------------------------------------ the device at the right
    /// Where the picked device is, and what the buttons of a keypad do.
    fn here(&mut self, ui: &mut Ui, look: &Look, s: &Sheet, i: usize, d: &Device, key: &mut Option<usize>, go: &mut Option<String>, want: &mut Option<Want>) {
        let what = look.said(&d.full);
        match s.pins.iter().find(|p| p.full == d.full) {
            Some(p) => {
                if p.guess {
                    states::note(ui, Icon::Pin, "Nobody has looked at its place yet.");
                    if controls::button_with(ui, Icon::Check, "It is right here", controls::Tone::Primary, true, "").clicked() { *want = Some(Want::Put(format!("place of {what}"), vec![Put::Sure(i, vec![p.key.clone()])])) }
                    ui.add_space(6.0);
                }
                let room = p.at.first().and_then(|a| stands(s, *a, &d.room)).map(|m| m.name.as_str());
                if let Some(r) = room.filter(|r| *r != d.room) { controls::hint(ui, "Where it is"); controls::value(ui, &format!("In {r}, on {}", s.name));
                    // The place on the drawing and the room in the project are two things: the room is the one that goes to the controller.
                    if look.floors.iter().flat_map(|f| &f.rooms).any(|x| x.name == r) {
                        controls::hint(ui, &format!("In the project it is still in {}.", d.room));
                        if controls::button(ui, Icon::Room, &format!("Move it to {r}")).clicked() { *want = Some(Want::Act(crate::Act::Names(c4_area_plan::names::Do::MoveDevice(d.full.clone(), r.to_string())))) }
                    }
                    ui.add_space(3.0) }
            }
            None => { controls::hint(ui, "Where it is"); controls::value(ui, &self.has(look, &d.full).map_or("Not on a blueprint yet".into(), |n| format!("On {n}"))); ui.add_space(3.0) }
        }
        let mut to = None;
        let new = if keys::ours(d, look) { self.keys.show(ui, look, &keys::of(look, d), true, key, None) } else if keys::light(d) { self.keys.about(ui, look, d, true, &mut to) } else { None };
        // From a light to one of its buttons.
        if let Some((k, n)) = to { *go = Some(k.clone()); self.keys.open = Some((k, n)) }
        if let Some((what, e)) = new { *want = Some(Want::Put(what, vec![Put::Button(e)])) }
    }

    // ------------------------------------------------------------ the drawing
    fn paper(&mut self, ui: &mut Ui, cx: &mut Cx, look: &Look, s: &Sheet, i: usize, house: &mut House) -> Option<Want> {
        let mut want = None;
        if !s.here {
            let why = format!("This plan came from somewhere else, and the file {} did not come along. Add it again and it finds its place.", s.file);
            if states::offer(ui, Icon::Warning, "The drawing is not on this computer", &why, &[(Icon::Add, "Add it...")]).is_some() { self.open() }
            return None;
        }
        if self.drawing.open(ui.ctx(), Path::new(&s.path), s.page.max(1) - 1, s.turn) { self.drawing.home = home(s) }
        let carried = drag::held(ui.ctx()).filter(|h| h.kind == KIND || h.kind == shelf::NEW);
        let busy = self.moving.is_some() || self.boxing.is_some() || self.corner.is_some() || carried.is_some();
        self.drawing.below = if self.rooms { 0.0 } else { self.shelf.tall(cx, ui.available_width()) };
        let v = self.drawing.show(ui, busy)?;
        if let Some(p) = self.seek.take() { self.drawing.go_to(p.map(|x| x as f32)) }
        let c = colors();
        let paint = ui.painter_at(v.area);
        let over = ui.input(|i| i.pointer.latest_pos()).filter(|p| v.area.contains(*p) && ui.rect_contains_pointer(v.area));
        if ui.input(|i| i.key_pressed(Press::Escape)) && !self.keys.stop() { if self.shelf.busy() { self.shelf.back() } else if self.armed.is_some() || busy { self.stop() } }

        // The rooms: always the one something is held over, all of them when they are asked for.
        let holds = carried.is_some() || self.armed.is_some() || self.moving.is_some() || self.shelf.busy();
        let under = over.filter(|_| holds).and_then(|p| room_at(s, part(&v, p))).map(|m| m.name.clone());
        for m in &s.rooms {
            let area = match &self.corner { Some((n, a, _)) if *n == m.name => *a, _ => m.area };
            let r = Rect::from_min_max(at(&v, [area[0], area[1]]), at(&v, [area[2], area[3]]));
            let on = under.as_ref() == Some(&m.name);
            if !(self.rooms || on) || !r.intersects(v.area) { continue }
            let ink = if m.known { c.accent } else { c.warn };
            paint.rect(r, CornerRadius::same(4), ink.gamma_multiply(if on { 0.16 } else { 0.08 }), Stroke::new(if on { 2.0 } else { 1.5 }, ink), StrokeKind::Inside);
            tag(&paint, r.left_top() + vec2(5.0, 5.0), Align2::LEFT_TOP, &m.name, c.strong);
            if self.rooms && let Some(w) = self.sides(ui, &v, look, s, i, m, r) { want = Some(w) }
        }

        // Lines from a keypad to its lights, under the marks.
        let picked = house.device.clone();
        if let Some(d) = &picked { self.wires(&paint, &v, look, s, d) }

        // Everything that is on the drawing.
        let words: Vec<String> = house.find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let radius = (8.5 + 2.5 * (v.zoom - 1.0)).clamp(8.5, 14.0);
        // While something waits for a click, the marks that are there already let it through.
        let links = self.keys.link.is_some();
        let sense = if self.armed.is_some() || self.shelf.busy() { Sense::hover() } else if links { Sense::click() } else { Sense::click_and_drag() };
        let mut names: Vec<(Pos2, String, bool)> = vec![];
        // Where the keyboard is.
        let mut keyboard: Option<Rect> = None;
        let mut taken: Vec<Rect> = vec![];
        for p in &s.pins {
            let new = self.shelf.fresh(&p.full).cloned();
            let Some(d) = look.device(&p.full).or(new.as_ref()) else { continue };
            if self.hidden.contains(&layer(&d.icon)) && picked.as_ref() != Some(&p.full) { continue }
            let icon = Icon::named(&d.icon);
            let mine = self.moving.as_ref().filter(|m| m.full == p.full && !m.switch).map(|m| m.now.clone());
            let spots = mine.as_ref().unwrap_or(&p.at);
            let found = !words.is_empty() && { let t = format!("{} {}", d.full, d.what).to_lowercase(); words.iter().all(|w| t.contains(w)) };
            let on = picked.as_ref() == Some(&p.full) || found;
            // While a button waits for its light, only what can be clicked for it stands out.
            let faint = !words.is_empty() && !found || links && !on && !self.keys.takes(d, look);
            let points: Vec<Pos2> = spots.iter().map(|s| at(&v, *s)).collect();
            for (a, b) in joined(&points) { paint.line_segment([points[a], points[b]], Stroke::new(1.2, icon.hue().gamma_multiply(if faint { 0.15 } else { 0.55 }))); }
            for (n, q) in points.iter().enumerate() {
                // An id of its own, not one of the pane: the keyboard stays on it when the pane at the right opens.
                if !v.area.expand(20.0).contains(*q) { continue }
                let resp = ui.interact(Rect::from_center_size(*q, Vec2::splat(radius * 2.0 + 3.0)), Id::unique(("plan.pin", &p.full, n)), sense);
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, look.said(&p.full)));
                mark(&paint, *q, radius, icon, p.guess && mine.is_none(), on, resp.hovered() || mine.is_some(), faint);
                if resp.has_focus() { keyboard = Some(Rect::from_center_size(*q, Vec2::splat(radius * 2.0))) }
                taken.push(Rect::from_center_size(*q, Vec2::splat(radius * 2.0)));
                if resp.drag_started() && self.armed.is_none() {
                    let from = resp.interact_pointer_pos().map_or(Vec2::ZERO, |m| *q - m);
                    self.moving = Some(Moving { full: p.full.clone(), switch: false, lamp: n, all: ui.input(|i| i.modifiers.shift), from: p.at.clone(), by: from, now: p.at.clone(), aside: picked.is_some() });
                    house.device = Some(p.full.clone());
                }
                if resp.clicked() {
                    if links { if let Some((what, e)) = self.keys.clicked(d, look) { want = Some(Want::Put(what, vec![Put::Button(e)])) } } else { house.device = if picked.as_ref() == Some(&p.full) { None } else { Some(p.full.clone()) } }
                }
                resp.context_menu(|ui| if let Some(w) = self.menu(look, ui, p, n, i, layer(&d.icon) == 0, house) { want = Some(w) });
                if self.moving.is_none() { resp.on_hover_cursor(CursorIcon::Grab).on_hover_text(format!("{}{}", look.said(&p.full), if p.guess { "\nNobody has looked at its place yet" } else { "" })); }
            }
            // The dimmer in the wall, with its line to the lamps the way an electrician draws it.
            let held = self.moving.as_ref().filter(|m| m.full == p.full && m.switch).map(|m| m.now.clone());
            for (n, q) in held.as_ref().unwrap_or(&p.switch).iter().map(|s| at(&v, *s)).enumerate().collect::<Vec<_>>() {
                if let Some(to) = points.iter().min_by(|a, b| a.distance_sq(q).total_cmp(&b.distance_sq(q))) { paint.extend(Shape::dashed_line(&[q, *to], Stroke::new(1.3, dark(icon.hue(), 0.8).gamma_multiply(if faint { 0.2 } else { 0.8 })), 5.0, 4.0)) }
                let r = Rect::from_center_size(q, Vec2::splat(radius * 1.55));
                let resp = ui.interact(r.expand(2.0), Id::unique(("plan.switch", &p.full, n)), sense);
                let name = format!("{}, its switch", look.said(&p.full));
                resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
                paint.rect(r, CornerRadius::same(4), if p.guess { Color32::WHITE } else { icon.hue() }.gamma_multiply(if faint { 0.25 } else { 1.0 }), Stroke::new(if on || resp.hovered() { 2.5 } else { 1.5 }, if on || resp.hovered() { c.accent } else if p.guess { dark(icon.hue(), 0.75) } else { Color32::WHITE }), StrokeKind::Outside);
                paint.text(q, Align2::CENTER_CENTER, "S", egui::FontId::new(radius * 1.25, kit::theme::semibold()), Color32::from_gray(24));
                if resp.has_focus() { keyboard = Some(r) }
                taken.push(r);
                if resp.drag_started() && self.armed.is_none() {
                    self.moving = Some(Moving { full: p.full.clone(), switch: true, lamp: n, all: false, from: p.switch.clone(), by: resp.interact_pointer_pos().map_or(Vec2::ZERO, |m| q - m), now: p.switch.clone(), aside: picked.is_some() });
                    house.device = Some(p.full.clone());
                }
                if resp.clicked() { house.device = Some(p.full.clone()) }
                resp.context_menu(|ui| {
                    ui.set_min_width(200.0);
                    if menu::item(ui, Icon::Delete, "Take this switch away", "").clicked() { let mut all = p.switch.clone(); all.remove(n); want = Some(Want::Put(format!("switch of {}", look.said(&p.full)), vec![Put::Switch(i, p.key.clone(), all)])) }
                });
                if self.moving.is_none() { resp.on_hover_cursor(CursorIcon::Grab).on_hover_text(name); }
            }
            if !faint && let Some(q) = points.first() { names.push((*q, d.name.clone(), on)) }
        }
        // A name for every mark that has room for one. Nearer, there is room for more.
        names.sort_by_key(|n| !n.2);
        for (q, name, on) in names {
            let g = paint.layout_no_wrap(name, small(), if on { c.strong } else { c.text });
            let wide = g.size() + vec2(8.0, 2.0);
            for off in [vec2(0.0, radius + wide.y / 2.0 + 2.0), vec2(radius + wide.x / 2.0 + 3.0, 0.0), vec2(0.0, -radius - wide.y / 2.0 - 2.0), vec2(-radius - wide.x / 2.0 - 3.0, 0.0)] {
                let r = Rect::from_center_size(q + off, wide);
                if !v.area.contains_rect(r) || !on && taken.iter().any(|t| t.intersects(r)) { continue }
                paint.rect_filled(r, CornerRadius::same(3), c.raised.gamma_multiply(0.88));
                paint.galley(r.min + vec2(4.0, 1.0), g.clone(), c.text);
                taken.push(r);
                break;
            }
        }

        // Above the marks beside it, which can stand close.
        if let Some(r) = keyboard { reached(&paint, r) }

        // Under the hands: what is held over it does not go through.
        let hands = self.hands(ui, &v, look, s, i, house, over, &paint);
        if hands.is_some() { want = hands }
        if !self.rooms { self.shelf.show(ui, cx, v.area) }
        let guesses: Vec<String> = s.pins.iter().filter(|p| p.guess).map(|p| p.key.clone()).collect();
        if guesses.len() > 1 && self.armed.is_none() && !busy && !links && !self.rooms && !self.shelf.busy() {
            let r = Rect::from_min_size(v.area.left_top() + vec2(12.0, 10.0), vec2(v.area.width() - 24.0, 40.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("plan.guesses"));
            egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin { left: 12, right: 5, top: 4, bottom: 4 }).show(&mut ui, |ui| ui.horizontal(|ui| {
                ui.label(format!("{} are guesses. Move what is wrong", many(guesses.len(), "place")));
                if controls::button(ui, Icon::Check, "Confirm All").clicked() { want = Some(Want::Put(format!("{} looked at", many(guesses.len(), "place")), vec![Put::Sure(i, guesses.clone())])) }
            }));
        }
        want
    }

    /// Everything the hand is doing: moving a mark, putting something down, marking a room.
    fn hands(&mut self, ui: &mut Ui, v: &View, look: &Look, s: &Sheet, i: usize, house: &mut House, over: Option<Pos2>, paint: &Painter) -> Option<Want> {
        let c = colors();
        let mut want = None;
        let up = !ui.input(|i| i.pointer.primary_down());
        // A mark in the hand.
        if let Some(m) = &mut self.moving {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                let to = part(v, p + m.by);
                let by = [to[0] - m.from[m.lamp][0], to[1] - m.from[m.lamp][1]];
                m.now = m.from.iter().enumerate().map(|(n, f)| if n == m.lamp || m.all { [f[0] + by[0], f[1] + by[1]].map(|x| x.clamp(0.0, 1.0)) } else { *f }).collect();
            }
            if up {
                let m = self.moving.take()?;
                let key = s.pins.iter().find(|p| p.full == m.full).map_or(m.full.clone(), |p| p.key.clone());
                if m.now != m.from { want = Some(if m.switch { Want::Put(format!("switch of {}", look.said(&m.full)), vec![Put::Switch(i, key, m.now)]) } else { Want::Put(format!("place of {}", look.said(&m.full)), vec![Put::At(i, key, m.now, false)]) }) }
            }
            return want;
        }
        // Something from the list, or from the shelf.
        let o = drag::over(ui, v.area, |h| if h.kind == KIND || h.kind == shelf::NEW { Ok(()) } else { Err("This does not go on a drawing".into()) });
        if let Some(o) = &o && let (Some(p), Some(k)) = (over, o.held.data::<usize>()) {
            mark(paint, p, 10.0, KINDS[*k].icon(), false, false, true, false);
            if o.dropped { let to = part(v, p); self.shelf.put(*k, to, room_at(s, to).map(|m| m.name.as_str()), !s.rooms.is_empty(), true, look); }
            return None;
        }
        if let Some(o) = o && let (Some(p), Some(all)) = (over, o.held.data::<Vec<String>>()) {
            let to = part(v, p);
            // One goes where it is let go. Several spread around that spot, or over their room when it is marked there.
            let spots = if all.len() == 1 { vec![to] } else { room_at(s, to).filter(|m| all.first().is_some_and(|f| look.parts(f).0 == m.name)).map_or_else(|| { let w = 0.09; spread(all.len(), [(to[0] - w).max(0.0), (to[1] - w).max(0.0), (to[0] + w).min(1.0), (to[1] + w).min(1.0)]) }, |m| spread(all.len(), m.area)) };
            for (f, q) in all.iter().zip(&spots) { if let Some(d) = look.device(f) { mark(paint, at(v, *q), 10.0, Icon::named(&d.icon), all.len() > 1, false, true, false) } }
            if o.dropped {
                if let [one] = &all[..] { house.device = Some(one.clone()) }
                let what = if let [one] = &all[..] { format!("place of {}", look.said(one)) } else { format!("places of {}", many(all.len(), "device")) };
                return Some(Want::Put(what, all.iter().zip(spots).map(|(f, q)| Put::At(i, f.clone(), vec![q], all.len() > 1)).collect()));
            }
        }
        if self.shelf.busy() { return self.new(ui, v, look, s, i, over, paint) }
        // A click puts it there.
        if let Some(a) = self.armed.clone() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let d = look.device(&a.full);
            if let (Some(p), Some(d)) = (over, d) { mark(paint, p, 10.0, Icon::named(&d.icon), false, false, true, false) }
            tag(paint, v.area.center_top() + vec2(0.0, 10.0), Align2::CENTER_TOP, &if a.switch { format!("Click where the switch of {} is. Esc stops", look.said(&a.full)) } else { format!("Click where {} is. Esc stops", look.said(&a.full)) }, c.strong);
            if v.ground.clicked() && let Some(p) = v.ground.interact_pointer_pos() {
                let old = s.pins.iter().find(|p| p.full == a.full);
                let mut spots = old.filter(|_| a.more).map_or(vec![], |p| if a.switch { p.switch.clone() } else { p.at.clone() });
                spots.push(part(v, p));
                house.device = Some(a.full.clone());
                // With Shift held the next click is one more lamp of the same group.
                self.armed = ui.input(|i| i.modifiers.shift).then(|| Armed { full: a.full.clone(), more: true, switch: a.switch });
                let key = old.map_or(a.full.clone(), |p| p.key.clone());
                return Some(if a.switch { Want::Put(format!("switch of {}", look.said(&a.full)), vec![Put::Switch(i, key, spots)]) } else { Want::Put(format!("place of {}", look.said(&a.full)), vec![Put::At(i, key, spots, false)]) });
            }
            return None;
        }
        if self.rooms { return self.boxes(ui, v, look, s, i, paint) }
        // A button waits for its light: a click beside one is no reason to stop.
        if let Some(t) = self.keys.says(look) { tag(paint, v.area.center_top() + vec2(0.0, 10.0), Align2::CENTER_TOP, &t, c.strong); return None }
        if v.ground.clicked() { house.device = None }
        // For those who would rather not drag: a click with the other button.
        let waiting: Vec<&Device> = look.devices().filter(|d| !s.pins.iter().any(|p| p.full == d.full)).collect();
        let spot = v.ground.interact_pointer_pos().map(|p| part(v, p));
        let id = Id::unique("plan.ground");
        if v.ground.secondary_clicked() && let Some(p) = spot { ui.data_mut(|d| d.insert_temp(id, p)); }
        v.ground.context_menu(|ui| {
            ui.set_min_width(200.0);
            let Some(p) = ui.data(|d| d.get_temp::<Spot>(id)) else { return };
            let room = room_at(s, p).map(|m| m.name.clone());
            let mine: Vec<&&Device> = waiting.iter().filter(|d| room.as_deref() == Some(d.room.as_str())).collect();
            if waiting.is_empty() { menu::item_with(ui, Icon::Ok, "Everything has its place", "", None, "Nothing is left to put here"); return }
            let mut place = |ui: &mut Ui, d: &Device, name: &str| if menu::item(ui, Icon::named(&d.icon), name, "").clicked() { house.device = Some(d.full.clone()); want = Some(Want::Put(format!("place of {}", d.said()), vec![Put::At(i, d.full.clone(), vec![p], false)])) };
            for d in &mine { place(ui, d, &format!("Put {} here", d.name)) }
            if !mine.is_empty() { menu::separator(ui) }
            menu::sub(ui, if mine.is_empty() { "Put here" } else { "Something else" }, |ui| { egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| for d in waiting.iter().filter(|d| !mine.iter().any(|m| m.full == d.full)) { place(ui, d, &look.said(&d.full)) }); });
        });
        want
    }

    /// Something new is in the hand: the mark under the pointer, those of the device in the making, and its card.
    #[allow(clippy::too_many_arguments)]
    fn new(&mut self, ui: &mut Ui, v: &View, look: &Look, s: &Sheet, i: usize, over: Option<Pos2>, paint: &Painter) -> Option<Want> {
        let c = colors();
        let mut done = None;
        if let Some(k) = self.shelf.tool() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if let Some(p) = over { mark(paint, p, 10.0, KINDS[k].icon(), false, false, true, false) }
            if v.ground.clicked() && let Some(p) = v.ground.interact_pointer_pos() {
                let to = part(v, p);
                done = self.shelf.put(k, to, room_at(s, to).map(|m| m.name.as_str()), !s.rooms.is_empty(), false, look);
            }
        }
        if let Some(t) = self.shelf.says() {
            tag(paint, v.area.center_top() + vec2(0.0, 10.0), Align2::CENTER_TOP, &t, c.strong);
            ui.interact(Rect::from_center_size(v.area.center_top(), vec2(1.0, 1.0)), ui.scope_id().with("plan.says"), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, &t));
        }
        let (mut beside, mut last) = (None, Pos2::ZERO);
        if let Some((icon, spots)) = self.shelf.spots() {
            let points: Vec<Pos2> = spots.iter().map(|q| at(v, *q)).collect();
            for (a, b) in joined(&points) { paint.line_segment([points[a], points[b]], Stroke::new(1.4, icon.hue())); }
            for q in &points { mark(paint, *q, 11.0, icon, false, true, false, false) }
            // It stays where it is while more lamps are put down.
            last = points.first().copied().unwrap_or_default();
            beside = spots.first().and_then(|p| room_at(s, *p)).map(|m| Rect::from_points(&points).expand(18.0).union(Rect::from_min_max(at(v, [m.area[0], m.area[1]]), at(v, [m.area[2], m.area[3]]))));
        }
        let card = self.shelf.card(ui, v.area, beside, last, look);
        let all: Vec<Added> = done.into_iter().chain(card).collect();
        let what = match &all[..] { [] => return None, [one] => format!("new device {}", called(&one.room, &one.name)), v => format!("{} new devices", v.len()) };
        Some(Want::Put(what, all.into_iter().map(|a| Put::Device(i, a)).collect()))
    }

    /// The corners of a marked room, and its menu.
    fn sides(&mut self, ui: &mut Ui, v: &View, look: &Look, s: &Sheet, i: usize, m: &Mark, r: Rect) -> Option<Want> {
        let mut want = None;
        let c = colors();
        let head = ui.interact(Rect::from_min_size(r.min, vec2(90.0_f32.min(r.width()), 24.0)), ui.scope_id().with(("mark", &m.name)), Sense::click());
        head.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Room {}", m.name)));
        head.context_menu(|ui| {
            ui.set_min_width(190.0);
            menu::sub(ui, "It is another room", |ui| for n in unmarked(look, s) { if menu::item(ui, Icon::Room, &n, "").clicked() { want = Some(Want::Put(format!("room {n}"), vec![Put::Room(i, m.name.clone(), None), Put::Room(i, n, Some(m.area))])) } });
            if menu::danger(ui, Icon::Delete, "Unmark this room", "").clicked() { want = Some(Want::Put(format!("room {}", m.name), vec![Put::Room(i, m.name.clone(), None)])) }
        });
        for (n, p) in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].into_iter().enumerate() {
            let q = Rect::from_center_size(p, Vec2::splat(12.0));
            let resp = ui.interact(q, ui.scope_id().with(("corner", &m.name, n)), Sense::drag());
            if resp.hovered() || self.corner.as_ref().is_some_and(|x| x.0 == m.name) { ui.painter_at(v.area).rect(q.shrink(2.0), CornerRadius::same(2), c.raised, Stroke::new(1.5, c.accent), StrokeKind::Inside); }
            if resp.drag_started() { self.corner = Some((m.name.clone(), m.area, [n % 2 == 1, n > 1])) }
            resp.on_hover_cursor(if n == 0 || n == 3 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw });
        }
        want
    }

    /// Marking rooms: a box drawn across one, and the question which one it is.
    fn boxes(&mut self, ui: &mut Ui, v: &View, look: &Look, s: &Sheet, i: usize, paint: &Painter) -> Option<Want> {
        let c = colors();
        let pointer = ui.input(|i| i.pointer.latest_pos()).map(|p| part(v, p));
        let up = !ui.input(|i| i.pointer.primary_down());
        if let (Some((_, a, side)), Some(p)) = (&mut self.corner, pointer) {
            a[if side[0] { 2 } else { 0 }] = p[0];
            a[if side[1] { 3 } else { 1 }] = p[1];
        }
        if self.corner.is_some() {
            if !up { return None }
            let (n, a, _) = self.corner.take()?;
            let a = square(a);
            return (a[2] - a[0] > 0.004 && a[3] - a[1] > 0.004).then(|| Want::Put(format!("room {n}"), vec![Put::Room(i, n.clone(), Some(a))]));
        }
        if v.ground.drag_started() && ui.input(|i| i.pointer.primary_down()) && let Some(p) = ui.input(|i| i.pointer.press_origin()) { (self.boxing, self.boxed) = (Some(part(v, p)), None) }
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        if self.boxed.is_none() && self.boxing.is_none() { tag(paint, v.area.center_top() + vec2(0.0, 10.0), Align2::CENTER_TOP, "Draw across a room to mark it. The middle button moves the drawing", c.strong); }
        if let (Some(a), Some(b)) = (self.boxing, pointer) {
            let a = square([a[0], a[1], b[0], b[1]]);
            let r = Rect::from_min_max(at(v, [a[0], a[1]]), at(v, [a[2], a[3]]));
            paint.rect(r, CornerRadius::same(4), c.accent.gamma_multiply(0.14), Stroke::new(1.5, c.accent), StrokeKind::Inside);
            if up { self.boxing = None; if r.width() > 14.0 && r.height() > 14.0 { self.boxed = Some((a, r.center())) } }
        }
        let (a, _) = self.boxed?;
        let r = Rect::from_min_max(at(v, [a[0], a[1]]), at(v, [a[2], a[3]]));
        paint.rect(r, CornerRadius::same(4), c.accent.gamma_multiply(0.14), Stroke::new(1.5, c.accent), StrokeKind::Inside);
        let mut want = None;
        let name = &mut self.room;
        let open = dialog::show(ui.ctx(), "Which room is this?", 320.0, |ui| {
            let free = unmarked(look, s);
            let has = look.floors.iter().flat_map(|f| &f.rooms).any(|r| r.name.eq_ignore_ascii_case(name.trim()));
            ui.horizontal(|ui| {
                let r = controls::named(controls::field(ui, name, "The name of a new room", ui.available_width() - 92.0), "Name of the new room");
                if free.is_empty() && ui.memory(|m| m.focused().is_none()) { r.request_focus() }
                let ready = !name.trim().is_empty() && !has && !name.contains(['/', ':']);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Press::Enter));
                if (controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, ready, if has { "There is a room with this name" } else { "Type its name" }).clicked() || enter) && ready { want = Some(Want::Put(format!("new room {}", name.trim()), vec![Put::NewRoom(i, name.trim().into(), a)])) }
            });
            if !free.is_empty() { ui.add_space(6.0); controls::hint(ui, "Or one of the plan:"); }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| for n in free { if menu::item(ui, Icon::Room, &n, "").clicked() { want = Some(Want::Put(format!("room {n}"), vec![Put::Room(i, n, Some(a))])) } });
        }, |_| ());
        if want.is_some() || !open { self.boxed = None; self.room.clear() }
        want
    }

    fn menu(&mut self, look: &Look, ui: &mut Ui, p: &Pin, n: usize, i: usize, light: bool, house: &mut House) -> Option<Want> {
        let mut want = None;
        ui.set_min_width(200.0);
        let what = format!("place of {}", look.said(&p.full));
        if p.guess && menu::item(ui, Icon::Check, "It is right here", "").clicked() { want = Some(Want::Put(what.clone(), vec![Put::Sure(i, vec![p.key.clone()])])) }
        if menu::item(ui, Icon::Info, "Show what the plan says about it", "").clicked() { house.device = Some(p.full.clone()) }
        if menu::item(ui, Icon::Add, "One more place", "").on_hover_text("For a group of lights: one mark for every lamp").clicked() { self.armed = Some(Armed { full: p.full.clone(), more: true, switch: false }) }
        if light && menu::item(ui, Icon::Switch, "Its switch in the wall is...", "").on_hover_text("Then click where the dimmer or switch of this light sits").clicked() { self.armed = Some(Armed { full: p.full.clone(), more: true, switch: true }) }
        menu::separator(ui);
        if p.at.len() > 1 && menu::item(ui, Icon::Remove, "Take this mark away", "").clicked() { let mut at = p.at.clone(); at.remove(n); want = Some(Want::Put(what.clone(), vec![Put::At(i, p.key.clone(), at, p.guess)])) }
        if menu::item(ui, Icon::Delete, "Take it off the drawing", "").clicked() { want = Some(Want::Put(what, vec![Put::At(i, p.key.clone(), vec![], false), Put::Switch(i, p.key.clone(), vec![])])) }
        want
    }

    /// Lines from a keypad to the lights it reaches, or from a light to its keypads.
    fn wires(&self, paint: &Painter, v: &View, look: &Look, s: &Sheet, full: &str) {
        let c = colors();
        let place = |f: &str| s.pins.iter().find(|p| p.full == f).map(|p| match &self.moving { Some(m) if m.full == f => &m.now, _ => &p.at });
        // For every end: how strongly it is meant. A button for the whole house stays quiet until the pointer is on it.
        let quiet = |b: &Key| b.lights.len() > 5;
        let mut lines: Vec<(Pos2, Pos2, bool)> = vec![];
        for k in &look.keypads {
            let Some(from) = place(&k.full).and_then(|a| a.first()).map(|a| at(v, *a)) else { continue };
            let mut ends: BTreeMap<&str, bool> = BTreeMap::new();
            for (n, b) in k.keys.iter().enumerate() {
                let strong = self.key.map_or(!quiet(b), |x| x == n);
                for l in b.lights.iter().filter(|l| k.full == full || *l == full) { *ends.entry(l).or_default() |= strong }
            }
            // One line for a group of lamps: to the nearest one.
            for (l, strong) in ends { if let Some(to) = place(l).into_iter().flatten().map(|q| at(v, *q)).min_by(|a, b| a.distance_sq(from).total_cmp(&b.distance_sq(from))) { lines.push((from, to, strong)) } }
        }
        lines.sort_by_key(|l| l.2);
        for (a, b, strong) in lines {
            let bend = (b - a).rot90() * 0.14;
            paint.add(Shape::QuadraticBezier(QuadraticBezierShape::from_points_stroke([a, a + (b - a) / 2.0 + bend, b], false, Color32::TRANSPARENT, Stroke::new(if strong { 1.8 } else { 1.0 }, c.accent.gamma_multiply(if strong { 0.95 } else { 0.25 })))));
        }
    }

    /// "Which pages are floor plans?"
    fn choose(&mut self, ui: &mut Ui, look: &Look) -> Option<Want> {
        let free = self.free(look);
        let a = self.adding.as_mut()?;
        a.pages.open(ui.ctx(), &a.path);
        let (mut yes, mut no) = (false, false);
        let ready = std::cell::Cell::new(false);
        let open = dialog::show(ui.ctx(), "Which pages are floor plans?", 660.0, |ui| {
            controls::hint(ui, &format!("{} has {}. Choose one page for every floor: the one that shows the lights and switches when there are several.", a.name, many(a.count, "page")));
            ui.add_space(4.0);
            let was = a.on.clone();
            a.pages.show(ui, 380.0, &mut a.on);
            // The floors in the order in which the pages were chosen.
            for n in a.on.difference(&was) { let name = free.iter().find(|f| !a.names.values().any(|x| x == *f)).cloned().unwrap_or_else(|| format!("Page {}", n + 1)); a.names.insert(*n, name); }
            for n in was.difference(&a.on) { a.names.remove(n); }
            if !a.names.is_empty() { ui.add_space(8.0); }
            for (n, name) in a.names.iter_mut() { controls::row(ui, &format!("Page {} is", n + 1), |ui| controls::named(controls::field(ui, name, "Name of the floor", 260.0), &format!("Name of page {}", n + 1))); ui.add_space(3.0); }
            ready.set(!a.names.is_empty() && a.names.values().all(|n| !n.trim().is_empty()));
        }, |ui| {
            yes = controls::button_with(ui, Icon::Add, "Add them", controls::Tone::Primary, ready.get(), "Choose a page first").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        let mut want = None;
        if yes {
            let new: Vec<Value> = a.names.iter().map(|(n, name)| json!({ "name": name.trim(), "file": a.file, "page": n + 1 })).collect();
            self.shown = a.names.values().next().map(|n| n.trim().to_string());
            want = Some(Want::Put(if new.len() == 1 { "a blueprint".into() } else { many(new.len(), "blueprint") }, vec![Put::New(new)]));
        }
        if yes || no || !open { self.adding = None }
        want
    }
}

/// The lamps of a group, joined the way a cable would go: each to the nearest one that is joined already.
fn joined(p: &[Pos2]) -> Vec<(usize, usize)> {
    let mut rest: Vec<usize> = (1..p.len()).collect();
    let mut on = vec![0];
    let mut out = vec![];
    while !rest.is_empty() {
        let Some((a, k)) = on.iter().flat_map(|a| (0..rest.len()).map(move |k| (*a, k))).min_by(|x, y| p[x.0].distance_sq(p[rest[x.1]]).total_cmp(&p[y.0].distance_sq(p[rest[y.1]]))) else { break };
        let b = rest.swap_remove(k);
        out.push((a, b));
        on.push(b);
    }
    out
}

/// The part of the sheet with something on it, and a little around it.
fn home(s: &Sheet) -> Option<[f32; 4]> {
    let all = s.rooms.iter().flat_map(|r| [[r.area[0], r.area[1]], [r.area[2], r.area[3]]]).chain(s.pins.iter().flat_map(|p| p.at.iter().chain(&p.switch).copied()));
    let b = all.fold([1.0, 1.0, 0.0, 0.0], |b: [f64; 4], p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    // One or two marks do not say where the house is.
    (b[2] - b[0] > 0.15 && b[3] - b[1] > 0.15).then(|| [b[0] - 0.02, b[1] - 0.03, b[2] + 0.02, b[3] + 0.03].map(|v| v.clamp(0.0, 1.0) as f32))
}

/// The corners in their order: left, top, right, bottom.
fn square(a: [f64; 4]) -> [f64; 4] { [a[0].min(a[2]), a[1].min(a[3]), a[0].max(a[2]), a[1].max(a[3])] }
fn unmarked(look: &Look, s: &Sheet) -> Vec<String> { look.floors.iter().flat_map(|f| &f.rooms).map(|r| r.name.clone()).filter(|n| !s.rooms.iter().any(|m| m.name == *n)).collect() }

/// Words on a drawing, readable on any paper.
fn tag(paint: &Painter, at: Pos2, align: Align2, text: &str, ink: Color32) {
    let g = paint.layout_no_wrap(text.to_string(), small(), ink);
    let r = align.anchor_size(at, g.size() + vec2(12.0, 5.0));
    paint.rect(r, CornerRadius::same(4), colors().raised, Stroke::new(1.0, colors().line), StrokeKind::Outside);
    paint.galley(r.min + vec2(6.0, 2.5), g, ink);
}

/// Where the keyboard is on the drawing. With a dark edge, for the drawing can be white or dark.
fn reached(paint: &Painter, r: Rect) {
    let (r, round) = (r.expand(6.0), CornerRadius::same(7));
    paint.rect_stroke(r, round, Stroke::new(6.0, Color32::from_gray(24)), StrokeKind::Middle);
    paint.rect_stroke(r, round, Stroke::new(2.0, colors().focus), StrokeKind::Middle);
}
/// A device on the drawing. A full mark is right, a hollow one is a guess.
#[allow(clippy::too_many_arguments)]
fn mark(paint: &Painter, at: Pos2, r: f32, icon: Icon, guess: bool, on: bool, hot: bool, faint: bool) {
    let c = colors();
    let hue = icon.hue();
    let f = if faint { 0.25 } else { 1.0 };
    let r = if hot { r + 1.5 } else { r };
    if on { paint.circle(at, r + 4.5, c.accent.gamma_multiply(0.35), Stroke::new(2.0, c.accent)); } else if !faint { paint.circle_filled(at + vec2(0.0, 1.5), r + 1.5, Color32::from_black_alpha(60)); }
    if guess {
        paint.circle_filled(at, r, Color32::WHITE.gamma_multiply(f));
        // A broken ring: ten strokes around it.
        for i in 0..10 { let a = |k: f32| Vec2::angled((i as f32 + k) * std::f32::consts::TAU / 10.0) * (r - 0.6); paint.line_segment([at + a(0.0), at + a(0.58)], Stroke::new(1.8, dark(hue, 0.75).gamma_multiply(f))); }
        icon.paint_filled(paint, at, r * 1.15, dark(hue, 0.62).gamma_multiply(f));
    } else {
        paint.circle(at, r, hue.gamma_multiply(f), Stroke::new(1.5, Color32::WHITE.gamma_multiply(f)));
        let light = 0.299 * hue.r() as f32 + 0.587 * hue.g() as f32 + 0.114 * hue.b() as f32 > 140.0;
        icon.paint_filled(paint, at, r * 1.25, if light { Color32::from_gray(24) } else { Color32::WHITE }.gamma_multiply(f));
    }
}
fn dark(c: Color32, f: f32) -> Color32 { Color32::from_rgb((c.r() as f32 * f) as u8, (c.g() as f32 * f) as u8, (c.b() as f32 * f) as u8) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_of_a_blueprint() {
        let mut p = json!({ "house": "X" });
        assert!(change(&mut p, &[Put::New(vec![json!({ "name": "Main", "file": "a.pdf", "page": 1 })])]));
        assert!(change(&mut p, &[Put::At(0, "Kitchen/Cans".into(), vec![[0.123456, 0.5], [0.2, 0.5]], true), Put::At(0, "Den/TV".into(), vec![[0.9, 1.4]], false), Put::Room(0, "Kitchen".into(), Some([0.1, 0.2, 0.3, 0.4]))]));
        assert_eq!(p["blueprints"][0], json!({ "name": "Main", "file": "a.pdf", "page": 1, "places": { "Kitchen/Cans": [[0.1235, 0.5], [0.2, 0.5]], "Den/TV": [0.9, 1.0] }, "guessed": ["Kitchen/Cans"], "rooms": { "Kitchen": [0.1, 0.2, 0.3, 0.4] } }));
        // The same name written another way is still the same device, and a person who puts it somewhere is sure of it.
        assert!(change(&mut p, &[Put::At(0, "kitchen/cans".into(), vec![[0.2, 0.3]], false)]));
        assert_eq!((&p["blueprints"][0]["places"], &p["blueprints"][0]["guessed"]), (&json!({ "kitchen/cans": [0.2, 0.3], "Den/TV": [0.9, 1.0] }), &Value::Null));
        assert!(change(&mut p, &[Put::Switch(0, "Kitchen/Cans".into(), vec![[0.4, 0.6]])]) && p["blueprints"][0]["switches"] == json!({ "Kitchen/Cans": [0.4, 0.6] }));
        // Four quarters are none.
        let was = p.clone();
        assert!(change(&mut p, &[Put::Turn(0)]));
        assert_eq!((&p["blueprints"][0]["turn"], &p["blueprints"][0]["places"]["kitchen/cans"], &p["blueprints"][0]["rooms"]["Kitchen"]), (&json!(90), &json!([0.7, 0.2]), &json!([0.6, 0.1, 0.8, 0.3])));
        for _ in 0..3 { change(&mut p, &[Put::Turn(0)]); }
        p["blueprints"][0].as_object_mut().unwrap().remove("turn");
        assert_eq!(p, was);
        assert!(!change(&mut p, &[Put::Sure(0, vec!["Den/TV".into()]), Put::Name(7, "No".into())]));
        assert!(change(&mut p, &[Put::At(0, "Den/TV".into(), vec![], false), Put::At(0, "Kitchen/Cans".into(), vec![], false), Put::Remove(0)]));
        assert_eq!(p["blueprints"], json!([]));
    }

    #[test]
    fn things_spread_over_a_room() {
        assert_eq!(spread(1, [0.0, 0.0, 1.0, 0.5]), [[0.5, 0.25]]);
        for n in 1..30 { let v = spread(n, [0.2, 0.2, 0.6, 0.4]); assert_eq!(v.len(), n); assert!(v.iter().all(|p| inside(&[0.2, 0.2, 0.6, 0.4], *p))); for (i, a) in v.iter().enumerate() { assert!(v[..i].iter().all(|b| a != b)) } }
    }
}
