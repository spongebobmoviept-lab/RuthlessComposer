//! The racks of the house, for those who want to draw them: which piece of gear stands in which space.
//!
//! At the left is what stands in none yet, and the parts a rack is built with. Drag one into the rack, or click it and then
//! click a space; a double click finds a good place for it. What cannot be screwed to the rails goes on a shelf. Nothing
//! else needs a rack, and nothing of it goes into the project: it is for whoever builds it.
use crate::Act;
use crate::data::{Device, Gear, Look, Rack, many};
use crate::grid::{cut, put};
use crate::house::House;
use area::{Value, json};
use c4_area_plan::racks::{self, Block, Fit, Mark, PARTS, Part, Tone};
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Key as Press, Painter, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use kit::drag::{self, Held};
use kit::theme::{colors, medium, sizes, small};
use kit::{Ask, Icon, Size, controls, menu, pane, split, states};
use std::collections::HashSet;

/// What is carried on this page.
const KIND: &str = "rack";
pub(crate) const ROW: f32 = 25.0;
/// Below this the list, the rack and what is picked do not fit beside each other.
const SMALL: f32 = 185.0 + 330.0 + 235.0 + 2.0;
/// As many things fit side by side on a shelf.
const SIDE: usize = 5;

/// One piece in a rack, found again by where it stands and what it is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct At { pub at: i64, pub back: bool, pub what: String }
impl At {
    pub fn of(g: &Gear) -> At { At { at: g.at, back: g.back, what: if g.part.is_empty() { g.key.clone() } else { g.part.clone() } } }
    fn find(&self, rack: &Value) -> Option<usize> {
        rack["gear"].as_array()?.iter().position(|g| g["at"].as_i64() == Some(self.at) && (g["back"] == true) == self.back && match g["device"].as_str() { Some(d) => d == self.what, None => g["is"].as_str().and_then(racks::part).is_some_and(|p| p.key == self.what) })
    }
}

/// A change of the racks of a plan. The first number says which rack.
#[derive(Debug, Clone, PartialEq)]
pub enum Put {
    /// One rack more. `true`: with the gear of its room in it.
    New(bool),
    /// Everything of its room that stands nowhere yet.
    Fill(usize),
    /// Plates over the spaces that are free.
    Plates(usize),
    /// A device, where it goes best.
    Good(usize, String),
    /// Something new: its lowest space, and whether it is at the back.
    Device(usize, String, i64, bool), Part(usize, &'static str, i64, bool),
    /// A device without ears brings a shelf.
    Shelf(usize, String, i64, bool),
    On(usize, At, String), Off(usize, At, usize),
    To(usize, At, i64, bool), Copy(usize, At, i64, bool), Size(usize, At, i64), Name(usize, At, String), Gone(usize, At),
    /// A part that is only drawn gets its ports or outlets: it is a device from then on.
    Ports(usize, At),
    /// Somebody looked at the heights that were a guess, and they are right.
    Sure(usize, Vec<(At, i64)>),
    /// `name` and `room` of the rack itself.
    Set(usize, &'static str, String),
    High(usize, i64),
    Remove(usize),
}

/// What it is called for Undo when a part gets its ports or outlets.
pub fn gives(part: &str) -> String { if part == "patch panel" { "ports for the patch panel".into() } else { format!("outlets for the {}", racks::part(part).map_or(part, |p| p.name).to_lowercase()) } }
/// Writes the changes into a plan. False: there was nothing to do.
pub fn change(plan: &mut Value, all: &[Put], gear: &[racks::Gear]) -> bool { all.iter().fold(false, |did, p| one(plan, p, gear) || did) }
fn one(plan: &mut Value, p: &Put, gear: &[racks::Gear]) -> bool {
    let i = match p {
        Put::New(full) => { let i = racks::new(plan, gear); if *full { racks::settle(plan, gear, i); } return true }
        Put::Fill(i) => return racks::settle(plan, gear, *i).0 > 0,
        Put::Plates(i) => { let now = racks::of(plan, gear); return now.get(*i).is_some_and(|r| racks::close(plan, r, *i) > 0) }
        Put::Good(i, full) => {
            let now = racks::of(plan, gear);
            let (Some(r), Some(g)) = (now.get(*i), gear.iter().find(|g| g.full == *full)) else { return false };
            return racks::fill(&mut plan["racks"][*i], &[g], &racks::blocks(r)).is_empty()
        }
        Put::Remove(i) => {
            let Some(all) = plan["racks"].as_array_mut().filter(|a| *i < a.len()) else { return false };
            all.remove(*i);
            if all.is_empty() && let Some(o) = plan.as_object_mut() { o.remove("racks"); }
            return true
        }
        Put::Ports(i, at) => { let Some(n) = plan["racks"].get(*i).and_then(|r| at.find(r)) else { return false }; return racks::with_ports(plan, *i, n).is_some() }
        Put::High(i, n) => { lower(plan, *i, *n, gear); return true }
        Put::Device(i, ..) | Put::Part(i, ..) | Put::Shelf(i, ..) | Put::On(i, ..) | Put::Off(i, ..) | Put::To(i, ..) | Put::Copy(i, ..) | Put::Size(i, ..) | Put::Name(i, ..) | Put::Gone(i, _) | Put::Sure(i, _) | Put::Set(i, ..) => *i,
    };
    let Some(r) = plan["racks"].as_array_mut().and_then(|a| a.get_mut(i)) else { return false };
    if !r["gear"].is_array() { r["gear"] = json!([]) }
    let here = match p { Put::On(_, a, _) | Put::Off(_, a, _) | Put::To(_, a, ..) | Put::Copy(_, a, ..) | Put::Size(_, a, _) | Put::Name(_, a, _) | Put::Gone(_, a) => match a.find(r) { Some(n) => n, None => return false }, _ => 0 };
    let place = |mut v: Value, at: i64, back: bool| { v["at"] = json!(at); match (back, v.as_object_mut()) { (true, Some(o)) => { o.insert("back".into(), json!(true)); } (false, Some(o)) => { o.remove("back"); } _ => {} } v };
    if let Put::Set(_, k, v) = p { if v.trim().is_empty() { r.as_object_mut().map(|o| o.remove(*k)); } else { r[*k] = json!(v.trim()) } return true }
    let sure: Vec<(usize, i64)> = if let Put::Sure(_, all) = p { all.iter().filter_map(|(a, n)| Some((a.find(r)?, *n))).collect() } else { vec![] };
    let Some(g) = r["gear"].as_array_mut() else { return false };
    match p {
        Put::Device(_, d, at, back) => g.push(place(json!({ "device": d }), *at, *back)),
        Put::Part(_, k, at, back) => g.push(place(json!({ "is": k }), *at, *back)),
        Put::Shelf(_, d, at, back) => g.push(place(json!({ "is": "shelf", "holds": [d] }), *at, *back)),
        Put::On(_, _, d) => { if !g[here]["holds"].is_array() { g[here]["holds"] = json!([]) } if let Some(h) = g[here]["holds"].as_array_mut() { h.push(json!(d)) } }
        Put::Off(_, _, n) => if let Some(h) = g[here]["holds"].as_array_mut().filter(|h| *n < h.len()) { h.remove(*n); },
        Put::To(_, _, at, back) => { let v = g[here].take(); g[here] = place(v, *at, *back) }
        // What was named or stands on it is there only once.
        Put::Copy(_, _, at, back) => { let mut v = g[here].clone(); if let Some(o) = v.as_object_mut() { o.remove("holds"); } g.push(place(v, *at, *back)) }
        Put::Size(_, _, n) => g[here]["size"] = json!(n),
        Put::Name(_, _, v) => if v.trim().is_empty() { g[here].as_object_mut().map(|o| o.remove("name")); } else { g[here]["name"] = json!(v.trim()) },
        Put::Gone(..) => { g.remove(here); }
        _ => for (n, size) in sure { g[n]["size"] = json!(size) },
    }
    g.sort_by_key(|x| -x["at"].as_i64().unwrap_or(0));
    true
}
/// Another height. What stood above the new top goes to the next free place below, and out of the rack when there is none.
fn lower(plan: &mut Value, i: usize, spaces: i64, gear: &[racks::Gear]) {
    let now = racks::of(plan, gear);
    let Some(me) = now.get(i) else { return };
    let all = racks::blocks(me);
    let (mut stay, over): (Vec<(usize, Block)>, Vec<(usize, Block)>) = all.into_iter().enumerate().partition(|(_, b)| b.at + b.size - 1 <= spaces);
    let mut out = vec![];
    let r = &mut plan["racks"][i];
    r["spaces"] = json!(spaces);
    for (n, b) in over {
        let taken: Vec<Block> = stay.iter().map(|s| s.1).collect();
        match racks::near(&taken, Block { at: spaces - b.size + 1, ..b }, spaces, spaces) { Some(at) => { r["gear"][n]["at"] = json!(at); stay.push((n, Block { at, ..b })) } None => out.push(n) }
    }
    let Some(g) = r["gear"].as_array_mut() else { return };
    for n in out.into_iter().rev() { g.remove(n); }
    g.sort_by_key(|x| -x["at"].as_i64().unwrap_or(0));
}

/// What can go into a rack, for the functions that fill one.
pub fn gear(look: &Look) -> Vec<racks::Gear> { look.devices().filter_map(|d| Some(racks::Gear { full: d.full.clone(), room: d.room.clone(), fit: d.rack.clone()? })).collect() }

/// What the hand has.
#[derive(Debug, Clone, PartialEq)]
enum Hand {
    /// A device that stands in no rack yet.
    Device(String),
    Part(&'static str),
    /// A piece that is in the rack: its spaces, and how far above its lower edge it was taken.
    Piece(At, i64, f32),
    /// Something that stands on a shelf: which shelf, which one, its name.
    Kept(At, usize, String),
}
/// Where it goes when the hand lets go.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Goal { Space(i64, i64), Shelf(usize) }

enum About { Name(usize), Remove(usize) }
/// What the page wants done.
pub enum Want { Put(String, Vec<Put>), Act(Act) }

#[derive(Default)]
pub struct Racks {
    /// Somebody went over to the floor plans.
    pub floors: bool,
    shown: usize,
    back: bool,
    picked: Option<At>,
    /// The next click on a space puts it there.
    armed: Option<Hand>,
    ask: Option<Ask<About>>,
    /// Also the small boxes in other rooms.
    more: bool,
    /// What was written and is not read back yet.
    now: Option<Vec<Rack>>,
}

/// The spaces of a rack on the screen.
struct Frame { area: Rect, h: f32 }
impl Frame {
    fn rect(&self, at: i64, size: i64) -> Rect { Rect::from_min_max(pos2(self.area.left(), self.area.bottom() - (at + size - 1) as f32 * self.h), pos2(self.area.right(), self.area.bottom() - (at - 1) as f32 * self.h)) }
    /// How many spaces above the bottom this is.
    fn up(&self, y: f32) -> f32 { (self.area.bottom() - y) / self.h }
}

impl Racks {
    pub fn forget(&mut self) { *self = Racks::default() }
    /// The plan was written and is not read back yet: this is what it says.
    pub fn is(&mut self, plan: Option<&Value>, look: Option<&Look>) { self.now = plan.zip(look).map(|(p, l)| racks::of(p, &gear(l)).into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect()) }
    fn all<'a>(&'a self, look: &'a Look) -> &'a [Rack] { self.now.as_deref().unwrap_or(&look.racks) }
    /// Where a device stands: the name of the rack, and the piece that it is or stands on.
    pub fn has(&self, look: &Look, full: &str) -> Option<(String, i64)> { self.all(look).iter().find_map(|r| Some((r.name.clone(), r.gear.iter().find(|g| g.full == full || g.holds.iter().any(|h| h.full == full))?.at))) }
    /// Show this device where it stands.
    pub fn seek(&mut self, look: &Look, full: &str) -> bool {
        let Some((i, a)) = self.all(look).iter().enumerate().find_map(|(i, r)| Some((i, At::of(r.gear.iter().find(|g| g.full == full || g.holds.iter().any(|h| h.full == full))?)))) else { return false };
        (self.shown, self.back, self.picked, self.armed) = (i, a.back, Some(a), None);
        true
    }

    pub fn show(&mut self, ui: &mut Ui, look: &Look, house: &mut House) -> Option<Want> {
        let mut want = None;
        let all: Vec<Rack> = self.all(look).to_vec();
        if let Some((a, typed)) = Ask::show(&mut self.ask, ui.ctx()) {
            let name = |i: usize| all.get(i).map_or(String::new(), |r| r.name.clone());
            want = Some(match a { About::Name(i) => Want::Put(format!("name of the rack {}", name(i)), vec![Put::Set(i, "name", typed)]), About::Remove(i) => Want::Put(format!("removing the rack {}", name(i)), vec![Put::Remove(i)]) });
        }
        self.floors = false;
        if all.is_empty() {
            controls::toolbar(ui, |ui| self.floors = !crate::blueprint::drawings(ui, true));
            let some = look.devices().any(|d| d.rack.is_some());
            let ways: &[(Icon, &str)] = if some { &[(Icon::Controller, "Fill one for me"), (Icon::Add, "Start with an empty one")] } else { &[(Icon::Add, "Start with an empty one")] };
            if let Some(n) = states::offer(ui, Icon::Controller, "No rack yet", "Draw which gear stands where in the rack, if you like. It goes into the installer printouts. The controller does not need it.", ways) { want = Some(self.new(some && n == 0)) }
            return want;
        }
        let i = self.shown.min(all.len() - 1);
        self.shown = i;
        let r = &all[i];
        if let Some(w) = self.bar(ui, &all, i) { want = Some(w) }
        // A part that got its ports is another thing at the same place: it stays picked.
        if let Some(p) = self.picked.clone().filter(|p| !r.gear.iter().any(|g| At::of(g) == *p)) {
            let same = r.gear.iter().find(|g| (g.at, g.back) == (p.at, p.back) && racks::part(&p.what).is_some() && !g.key.is_empty()).map(At::of);
            if same.is_some() || self.now.is_some() { self.picked = same }
        }
        // Too narrow for three beside each other: the list and what is picked share the part at the right.
        let [list, paper, side] = if ui.available_width() < SMALL {
            let [paper, right] = split::columns(ui, "plan.racks.small", [Size::Rest(330.0), Size::Fixed(270.0, 235.0)]);
            let mut right = ui.new_child(egui::UiBuilder::new().max_rect(right).id_salt("plan.racks.right"));
            let [list, side] = split::rows(&mut right, "plan.racks.right", [Size::Fixed(190.0, 110.0), Size::Rest(170.0)]);
            [list, paper, side]
        } else { split::columns(ui, "plan.racks", [Size::Fixed(240.0, 185.0), Size::Rest(330.0), Size::Fixed(290.0, 235.0)]) };
        pane(ui, list, |ui| if let Some(w) = self.list(ui, look, &all, i, &house.find) { want = Some(w) });
        pane(ui, paper, |ui| if let Some(w) = self.paper(ui, look, r, i) { want = Some(w) });
        let g = self.picked.as_ref().and_then(|p| r.gear.iter().find(|g| At::of(g) == *p)).cloned();
        pane(ui, side, |ui| if let Some(w) = match &g { Some(g) => self.piece(ui, look, r, i, g, house), None => self.rack(ui, look, r, i) } { want = Some(w) });
        want
    }
    fn new(&mut self, full: bool) -> Want {
        // It comes last, and that is the one to look at then.
        (self.shown, self.picked, self.armed, self.back) = (usize::MAX, None, None, false);
        Want::Put("a new rack".into(), vec![Put::New(full)])
    }

    // ------------------------------------------------------------ above the rack
    fn bar(&mut self, ui: &mut Ui, all: &[Rack], i: usize) -> Option<Want> {
        let mut want = None;
        controls::toolbar(ui, |ui| {
            self.floors = !crate::blueprint::drawings(ui, true);
            let mut now = i;
            let names: Vec<(usize, &str)> = all.iter().enumerate().map(|(n, r)| (n, r.name.as_str())).collect();
            let changed = if all.len() <= 4 { controls::segments(ui, &mut now, &names) } else { controls::choice(ui, "Rack shown", &mut now, &names, 180.0) };
            if changed { (self.shown, self.picked, self.armed) = (now, None, None) }
            if controls::icon_button(ui, Icon::Add, "One more rack").clicked() { want = Some(self.new(false)) }
            let m = controls::icon_button(ui, Icon::More, "More for this rack");
            egui::Popup::menu(&m).show(|ui| {
                ui.set_min_width(190.0);
                if menu::item(ui, Icon::Rename, "Rename...", "").clicked() { self.ask = Some(Ask::text("Rename the rack", "New name", &all[i].name, "Rename", About::Name(i))) }
                menu::separator(ui);
                if menu::danger(ui, Icon::Delete, "Remove...", "").clicked() { self.ask = Some(Ask::danger("Remove this rack?", format!("The drawing of \"{}\" leaves the plan. The devices in it stay.", all[i].name), "Remove", About::Remove(i))) }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = all[i].gear.iter().filter(|g| g.back).count();
                let back = if n > 0 { format!("Back ({n})") } else { "Back".into() };
                let mut side = self.back;
                // The bar goes from right to left here.
                if controls::segments(ui, &mut side, &[(true, &back), (false, "Front")]) { (self.back, self.picked) = (side, None) }
            });
        });
        want
    }

    // ------------------------------------------------------------ what stands nowhere yet, and the parts
    fn list(&mut self, ui: &mut Ui, look: &Look, all: &[Rack], i: usize, find: &str) -> Option<Want> {
        let mut want = None;
        let r = &all[i];
        let there: HashSet<&str> = all.iter().flat_map(|r| &r.gear).flat_map(|g| std::iter::once(g.full.as_str()).chain(g.holds.iter().map(|h| h.full.as_str()))).collect();
        let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let fits = |d: &&Device| { let s = format!("{} {}", d.full, d.what).to_lowercase(); words.iter().all(|w| s.contains(w)) };
        let free: Vec<&Device> = look.devices().filter(|d| !there.contains(d.full.as_str())).filter(fits).collect();
        let here = |d: &Device| !r.room.is_empty() && d.room.eq_ignore_ascii_case(&r.room);
        // By its nature it goes into a rack, wherever its room is. A small box may as well stand below the TV.
        let gear = |d: &Device| d.rack.as_ref().is_some_and(|f| f.kind != "box");
        let mine: Vec<&Device> = free.iter().copied().filter(|d| here(d) && d.rack.is_some()).collect();
        let away: Vec<&Device> = free.iter().copied().filter(|d| !here(d) && gear(d)).collect();
        let rest: Vec<&Device> = free.iter().copied().filter(|d| !(d.rack.is_some() && here(d)) && !gear(d) && (d.rack.is_some() || !words.is_empty())).collect();
        controls::pane_title(ui, "Not in a rack yet", |ui| if !mine.is_empty() && controls::icon_button(ui, Icon::Controller, "Fill it for me: puts everything of its room where it goes best").clicked() { want = Some(fill(r, i)) });
        // Something from the rack comes back here.
        let area = ui.available_rect_before_wrap();
        if let Some(o) = drag::target(ui, area, |h| match h.data::<Hand>() { Some(Hand::Piece(..) | Hand::Kept(..)) => Ok(()), _ => Err(String::new()) }) && o.dropped && let Some(h) = o.held.data::<Hand>() { want = self.out(look, h, r, i) }
        kit::scroll(ui, "plan.racks.list", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            if free.is_empty() && !words.is_empty() { controls::padded(ui, |ui| controls::hint(ui, "Nothing without a place has these words.")); }
            else if mine.is_empty() && away.is_empty() && words.is_empty() { controls::padded(ui, |ui| controls::hint(ui, "Everything that belongs into a rack stands in one.")); }
            for (title, v) in [(if r.room.is_empty() { "" } else { r.room.as_str() }, &mine), ("In other rooms", &away)] {
                if v.is_empty() { continue }
                head(ui, title);
                for d in v { if let Some(w) = self.device(ui, d, r, i, title != r.room) { want = Some(w) } }
                ui.add_space(4.0);
            }
            if !rest.is_empty() {
                if self.more || !words.is_empty() { head(ui, "Elsewhere in the house"); for d in &rest { if let Some(w) = self.device(ui, d, r, i, true) { want = Some(w) } } }
                if words.is_empty() { let t = if self.more { "Show less".into() } else { format!("{} more in the house", rest.len()) }; ui.horizontal(|ui| { ui.add_space(12.0); if controls::link(ui, &t).clicked() { self.more = !self.more } }); }
                ui.add_space(4.0);
            }
            if words.is_empty() {
                head(ui, "Parts");
                for p in &PARTS { if let Some(w) = self.part(ui, p, r, i) { want = Some(w) } }
            }
            ui.add_space(8.0);
        });
        want
    }
    fn device(&mut self, ui: &mut Ui, d: &Device, r: &Rack, i: usize, whole: bool) -> Option<Want> {
        let mut want = None;
        let icon = Icon::named(&d.icon);
        let me = Hand::Device(d.full.clone());
        let on = self.armed.as_ref() == Some(&me);
        let fit = d.rack.clone().unwrap_or_default();
        let side = if !fit.ears { "on a shelf".into() } else if fit.known { format!("{}U", fit.size) } else { format!("{}U?", fit.size) };
        let name = if whole { d.said() } else { d.name.clone() };
        let resp = line(ui, ("gear", &d.full), &name, &side, on, 38.0, |p, r| icon.paint(p, pos2(r.left() + 22.0, r.center().y), sizes().icon - 1.0, icon.hue()));
        if resp.drag_started() { self.armed = None; drag::lift(ui.ctx(), Held::new(KIND, vec![0], &d.said(), icon).with(me.clone())) }
        if controls::twice(&resp) { self.armed = None; want = Some(Want::Put(format!("{} in {}", d.said(), r.name), vec![Put::Good(i, d.full.clone())])) } else if resp.clicked() { self.armed = (!on).then_some(me) }
        resp.clone().on_hover_text("Drag it into the rack, or click it and then a space. A double click finds a good place").on_hover_cursor(CursorIcon::Grab).context_menu(|ui| {
            ui.set_min_width(200.0);
            if menu::item(ui, Icon::Controller, "Put it where it goes best", "").clicked() { want = Some(Want::Put(format!("{} in {}", d.said(), r.name), vec![Put::Good(i, d.full.clone())])) }
        });
        want
    }
    fn part(&mut self, ui: &mut Ui, p: &'static Part, r: &Rack, i: usize) -> Option<Want> {
        let me = Hand::Part(p.key);
        let on = self.armed.as_ref() == Some(&me);
        let resp = line(ui, ("part", p.key), p.name, &format!("{}U", p.size), on, 84.0, |paint, row| {
            let h = 9.0;
            plate(paint, Rect::from_center_size(pos2(row.left() + 43.0, row.center().y), vec2(64.0, h * p.size as f32)), h, p.key, p.size);
        });
        if resp.drag_started() { self.armed = None; drag::lift(ui.ctx(), Held::new(KIND, vec![0], p.name, Icon::None).with(me.clone())) }
        let mut want = None;
        if controls::twice(&resp) {
            self.armed = None;
            // What is heavy goes to the bottom, everything else to the top.
            let from = if matches!(p.key, "battery" | "power") { 1 } else { r.spaces };
            if let Some(at) = racks::near(&blocks(r, None), Block { at: from, size: p.size, back: self.back }, r.spaces, r.spaces) { self.picked = Some(At { at, back: self.back, what: p.key.into() }); want = Some(Want::Put(format!("{} in {}", p.name, r.name), vec![Put::Part(i, p.key, at, self.back)])) }
        } else if resp.clicked() { self.armed = (!on).then_some(me) }
        resp.on_hover_text(p.about).on_hover_cursor(CursorIcon::Grab);
        want
    }
    /// Takes something out of the rack.
    fn out(&mut self, look: &Look, h: &Hand, r: &Rack, i: usize) -> Option<Want> {
        Some(match h {
            Hand::Piece(a, ..) => { self.picked = None; let g = r.gear.iter().find(|g| At::of(g) == *a)?; Want::Put(format!("{} out of {}", g.name, r.name), vec![Put::Gone(i, a.clone())]) }
            Hand::Kept(a, n, name) => Want::Put(format!("{} out of {}", look.said(name), r.name), vec![Put::Off(i, a.clone(), *n)]),
            _ => return None,
        })
    }

    // ------------------------------------------------------------ the rack
    fn paper(&mut self, ui: &mut Ui, look: &Look, r: &Rack, i: usize) -> Option<Want> {
        let mut want = None;
        let view = ui.available_rect_before_wrap();
        let (top, h) = (22.0, ((view.height() - 48.0) / r.spaces as f32).clamp(21.0, 33.0).floor());
        // As wide as it is in real life, but never so narrow that the names have no room.
        let wide = (h * 10.86).clamp(310.0, 370.0).min(view.width() - 92.0).max(180.0);
        let hand = drag::held(ui.ctx()).and_then(|h| h.data::<Hand>().cloned());
        kit::scroll(ui, "plan.rack", |ui| {
            let (all, ground) = ui.allocate_exact_size(vec2(ui.available_width(), (h * r.spaces as f32 + 2.0 * top).max(view.height() - 1.0)), Sense::click());
            let f = Frame { area: Rect::from_min_size(pos2((all.center().x - wide / 2.0).round(), all.top() + top), vec2(wide, h * r.spaces as f32)), h };
            if ground.clicked() { (self.armed, self.picked) = (None, None) }
            let paint = ui.painter().clone();
            cabinet(&paint, &f, r.spaces);
            let mine: Vec<(usize, &Gear)> = r.gear.iter().enumerate().filter(|(_, g)| g.back == self.back).collect();
            let taken = blocks(r, None);
            let empty = if self.back { "Nothing at the back" } else { "Still empty" };
            // It has a name for those who do not see it, and lies below the spaces: it is in nobody's way.
            if mine.is_empty() { ui.interact(Rect::from_center_size(f.area.center(), vec2(190.0, 40.0)), ui.scope_id().with("rack.empty"), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, empty)); }
            // The free spaces first, the gear lies over them.
            for n in 1..=r.spaces {
                if !racks::free(&taken, Block { at: n, size: 1, back: self.back }, r.spaces) { continue }
                let resp = ui.interact(f.rect(n, 1), ui.scope_id().with(("space", n)), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Space {n}")));
                if resp.clicked() && self.armed.is_none() { self.picked = None }
                if resp.hovered() && self.armed.is_none() && hand.is_none() { paint.rect_filled(f.rect(n, 1).shrink2(vec2(1.0, 0.5)), CornerRadius::same(2), Color32::from_white_alpha(9)); }
                resp.context_menu(|ui| if let Some(w) = self.choose(ui, look, r, i, n) { want = Some(w) });
            }
            for (_, g) in &mine { if let Some(w) = self.gear(look, ui, &paint, &f, r, i, g, hand.as_ref()) { want = Some(w) } }
            if mine.is_empty() && hand.is_none() && self.armed.is_none() {
                let at = f.area.center();
                paint.text(at - vec2(0.0, 9.0), Align2::CENTER_CENTER, empty, kit::theme::body_medium(), INK);
                paint.text(at + vec2(0.0, 9.0), Align2::CENTER_CENTER, "Drag something in from the left", small(), QUIET);
            }
            if let Some(w) = self.hands(ui, &paint, &f, look, r, i) { want = Some(w) }
        });
        if want.is_none() { want = self.keys(look, ui, r, i) }
        want
    }
    /// One piece in the rack.
    fn gear(&mut self, look: &Look, ui: &mut Ui, paint: &Painter, f: &Frame, r: &Rack, i: usize, g: &Gear, hand: Option<&Hand>) -> Option<Want> {
        let c = colors();
        let mut want = None;
        let (at, rect) = (At::of(g), f.rect(g.at, g.size));
        let resp = ui.interact(rect, ui.scope_id().with(("piece", g.at, g.back, &at.what)), Sense::click_and_drag());
        let on = self.picked.as_ref() == Some(&at);
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &g.name));
        let mut p = paint.clone();
        if matches!(hand, Some(Hand::Piece(a, ..)) if *a == at) && !drag::copying(ui.ctx()) { p.set_opacity(0.3) }
        piece(ui, &p, rect, f.h, g);
        let line = |color: Color32, w: f32| paint.rect_stroke(rect.shrink(0.5), CornerRadius::same(2), Stroke::new(w, color), StrokeKind::Inside);
        if on { line(c.accent, 2.0); } else if !g.clash.is_empty() { line(c.danger, 1.5); } else if g.gone { line(c.warn, 1.5); } else if resp.hovered() && hand.is_none() { line(Color32::from_white_alpha(70), 1.0); }
        // What stands on a shelf can be taken from it.
        let mut on_shelf = false;
        for (n, (b, k)) in boxes(rect, f.h, g.holds.len()).into_iter().zip(&g.holds).enumerate() {
            let one = ui.interact(b, ui.scope_id().with(("kept", g.at, g.back, n)), Sense::click_and_drag());
            one.widget_info(|| WidgetInfo::labeled(Role::Button, true, &k.name));
            if one.hovered() && hand.is_none() { paint.rect_stroke(b, CornerRadius::same(3), Stroke::new(1.0, Color32::from_white_alpha(90)), StrokeKind::Inside); }
            if one.drag_started() { on_shelf = true; drag::lift(ui.ctx(), Held::new(KIND, vec![0], &k.name, Icon::None).with(Hand::Kept(at.clone(), n, if k.full.is_empty() { k.name.clone() } else { k.full.clone() }))) }
            if one.clicked() && self.armed.is_none() { self.picked = Some(at.clone()) }
            one.on_hover_text(if k.full.is_empty() { format!("{}: not a device of the plan", k.name) } else { k.name.clone() });
        }
        if resp.drag_started() && !on_shelf && let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            self.armed = None;
            drag::lift(ui.ctx(), Held::new(KIND, vec![0], &g.name, Icon::None).with(Hand::Piece(at.clone(), g.size, f.up(p.y) - (g.at - 1) as f32)));
        }
        if resp.clicked() && self.armed.is_none() { self.picked = Some(at.clone()) }
        resp.clone().context_menu(|ui| {
            ui.set_min_width(190.0);
            if menu::item(ui, Icon::Up, "Up to the next free place", "Up").clicked() { want = self.step(r, i, g, 1) }
            if menu::item(ui, Icon::Down, "Down to the next free place", "Down").clicked() { want = self.step(r, i, g, -1) }
            if menu::item(ui, Icon::Sync, if g.back { "To the front" } else { "To the back" }, "").clicked() { want = self.turn(r, i, g) }
            menu::separator(ui);
            if menu::danger(ui, Icon::Delete, "Take it out", "Del").clicked() { want = self.out(look, &Hand::Piece(at.clone(), g.size, 0.0), r, i) }
        });
        if hand.is_none() {
            let mut tip = vec![if g.size > 1 { format!("{}, spaces {} to {}", g.name, g.at, g.at + g.size - 1) } else { format!("{}, space {}", g.name, g.at) }];
            if !g.clash.is_empty() { tip.push(g.clash.clone()) }
            if g.gone { tip.push("The plan has no such device".into()) }
            if g.guess { tip.push("How high it is, is a guess. Click it to say it".into()) }
            resp.on_hover_text(tip.join("\n"));
        }
        want
    }
    /// What is held over the rack, and what a click puts there.
    fn hands(&mut self, ui: &mut Ui, paint: &Painter, f: &Frame, look: &Look, r: &Rack, i: usize) -> Option<Want> {
        let c = colors();
        let wide = f.area.expand2(vec2(46.0, 14.0));
        let y = ui.input(|i| i.pointer.latest_pos()).filter(|p| wide.contains(*p) && ui.rect_contains_pointer(wide)).map(|p| p.y);
        let carried = drag::held(ui.ctx()).and_then(|h| h.data::<Hand>().cloned());
        let goal = y.and_then(|y| Some(aim(carried.as_ref().or(self.armed.as_ref())?, f.up(y), look, r, self.back)));
        let o = drag::over(ui, wide, |h| match (&goal, h.data::<Hand>()) { (Some(Ok(_)), Some(_)) => Ok(()), (Some(Err(e)), Some(_)) => Err(e.clone()), _ => Err("This does not go into a rack".into()) });
        let hand = o.as_ref().and_then(|o| o.held.data::<Hand>().cloned()).or_else(|| self.armed.clone().filter(|_| carried.is_none()))?;
        if self.armed.is_some() && carried.is_none() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let g = ui.painter().layout_no_wrap(format!("Click where {} goes. Esc stops", called(&hand, r, look)), small(), c.strong);
            // It stays in sight while the rack scrolls.
            let at = Rect::from_center_size(pos2(f.area.center().x, ui.clip_rect().top() + 12.0), g.size() + vec2(14.0, 6.0));
            let over = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.scope_id().with("rack.says")));
            over.rect(at, CornerRadius::same(4), c.raised, Stroke::new(1.0, c.line_strong), StrokeKind::Outside);
            over.galley(at.min + vec2(7.0, 3.0), g, c.strong);
        }
        match goal? {
            Ok(goal) => {
                match goal {
                    Goal::Space(at, size) => {
                        let rect = f.rect(at, size);
                        let mut p = paint.clone();
                        p.set_opacity(0.85);
                        piece(ui, &p, rect, f.h, &ghost(&hand, at, size, look, r));
                        paint.rect_stroke(rect.shrink(0.5), CornerRadius::same(2), Stroke::new(2.0, c.accent), StrokeKind::Inside);
                    }
                    Goal::Shelf(n) => { let g = &r.gear[n]; paint.rect(f.rect(g.at, g.size).shrink(0.5), CornerRadius::same(2), c.accent_soft, Stroke::new(2.0, c.accent), StrokeKind::Inside); }
                }
                let click = carried.is_none() && ui.input(|i| i.pointer.primary_clicked()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| wide.contains(p));
                if click || o.as_ref().is_some_and(|o| o.dropped) {
                    // A part is often needed more than once: with Shift held the next click is one more.
                    if !(matches!(hand, Hand::Part(_)) && ui.input(|i| i.modifiers.shift)) { self.armed = None }
                    return Some(self.set(hand, goal, look, r, i, o.is_some_and(|o| o.copy)));
                }
            }
            Err(e) => if let Some(y) = y {
                let at = (f.up(y).ceil() as i64).clamp(1, r.spaces);
                paint.rect(f.rect(at, 1), CornerRadius::same(2), c.danger_soft, Stroke::new(1.5, c.danger), StrokeKind::Inside);
                if carried.is_none() { paint.text(f.rect(at, 1).center(), Align2::CENTER_CENTER, e, small(), INK); }
            }
        }
        None
    }
    /// Puts what the hand has to where it was let go.
    fn set(&mut self, h: Hand, goal: Goal, look: &Look, r: &Rack, i: usize, copy: bool) -> Want {
        let back = self.back;
        let name = called(&h, r, look);
        let new = |full: String, at: i64| if ears(look, &full) { (Put::Device(i, full.clone(), at, back), At { at, back, what: full }) } else { (Put::Shelf(i, full, at, back), At { at, back, what: "shelf".into() }) };
        let (all, picked) = match (h, goal) {
            (Hand::Device(d), Goal::Space(at, _)) => { let (p, a) = new(d, at); (vec![p], a) }
            (Hand::Device(d), Goal::Shelf(n)) => { let a = At::of(&r.gear[n]); (vec![Put::On(i, a.clone(), d)], a) }
            (Hand::Part(k), Goal::Space(at, _)) => (vec![Put::Part(i, k, at, back)], At { at, back, what: k.into() }),
            (Hand::Part(k), Goal::Shelf(n)) => { let a = At::of(&r.gear[n]); (vec![Put::On(i, a.clone(), racks::part(k).map_or(k, |p| p.name).into())], a) }
            (Hand::Piece(a, ..), Goal::Space(at, _)) => { let to = At { at, back, what: a.what.clone() }; (vec![if copy && racks::part(&a.what).is_some() { Put::Copy(i, a, at, back) } else { Put::To(i, a, at, back) }], to) }
            (Hand::Piece(a, ..), Goal::Shelf(_)) => (vec![], a),
            // First off the old shelf. It stands where it stood, so it is found again.
            (Hand::Kept(a, n, d), Goal::Space(at, _)) => { let (p, to) = new(d, at); (vec![Put::Off(i, a, n), p], to) }
            (Hand::Kept(a, n, d), Goal::Shelf(m)) => { let to = At::of(&r.gear[m]); (vec![Put::Off(i, a, n), Put::On(i, to.clone(), d)], to) }
        };
        self.picked = Some(picked);
        Want::Put(format!("place of {name} in {}", r.name), all)
    }
    /// The next free place above or below.
    fn step(&mut self, r: &Rack, i: usize, g: &Gear, by: i64) -> Option<Want> {
        let (me, all) = (At::of(g), blocks(r, Some(&At::of(g))));
        let at = (1..=r.spaces).map(|n| g.at + n * by).take_while(|at| *at >= 1 && *at <= r.spaces).find(|at| racks::free(&all, Block { at: *at, size: g.size, back: g.back }, r.spaces))?;
        self.picked = Some(At { at, ..me.clone() });
        Some(Want::Put(format!("place of {} in {}", g.name, r.name), vec![Put::To(i, me, at, g.back)]))
    }
    /// To the other side of the rack.
    fn turn(&mut self, r: &Rack, i: usize, g: &Gear) -> Option<Want> {
        let me = At::of(g);
        let at = racks::near(&blocks(r, None), Block { at: g.at, size: g.size, back: !g.back }, r.spaces, r.spaces)?;
        (self.back, self.picked) = (!g.back, Some(At { at, back: !g.back, what: me.what.clone() }));
        Some(Want::Put(format!("{} to the {}", g.name, if g.back { "front" } else { "back" }), vec![Put::To(i, me, at, !g.back)]))
    }
    fn keys(&mut self, look: &Look, ui: &Ui, r: &Rack, i: usize) -> Option<Want> {
        if ui.ctx().text_edit_focused() || ui.memory(|m| m.top_modal_layer().is_some()) || drag::held(ui.ctx()).is_some() || self.ask.is_some() { return None }
        let key = |k: Press| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if key(Press::Escape) { if self.armed.is_some() { self.armed = None } else { self.picked = None } return None }
        let g = self.picked.as_ref().and_then(|p| r.gear.iter().find(|g| At::of(g) == *p))?;
        if key(Press::Delete) || key(Press::Backspace) { return self.out(look, &Hand::Piece(At::of(g), g.size, 0.0), r, i) }
        if key(Press::ArrowUp) { return self.step(r, i, g, 1) }
        if key(Press::ArrowDown) { return self.step(r, i, g, -1) }
        None
    }
    /// The menu of a free space, for those who would rather not drag.
    fn choose(&mut self, ui: &mut Ui, look: &Look, r: &Rack, i: usize, n: i64) -> Option<Want> {
        let mut want = None;
        ui.set_min_width(200.0);
        let there: HashSet<&str> = self.all(look).iter().flat_map(|r| &r.gear).flat_map(|g| std::iter::once(g.full.as_str()).chain(g.holds.iter().map(|h| h.full.as_str()))).collect();
        let near = |d: &&Device| d.rack.is_some() && !there.contains(d.full.as_str()) && (r.room.is_empty() || d.room.eq_ignore_ascii_case(&r.room));
        let all: Vec<Hand> = look.devices().filter(near).take(12).map(|d| Hand::Device(d.full.clone())).collect();
        let parts = PARTS.iter().map(|p| Hand::Part(p.key));
        let some = !all.is_empty();
        for (k, h) in all.into_iter().chain(parts).enumerate() {
            if some && matches!(h, Hand::Part("shelf")) && k > 0 { menu::separator(ui) }
            let icon = match &h { Hand::Device(d) => look.device(d).map_or(Icon::Device, |d| Icon::named(&d.icon)), _ => Icon::None };
            let goal = aim(&h, n as f32 - 0.5, look, r, self.back);
            if menu::item_with(ui, icon, &called(&h, r, look), "", None, goal.as_ref().err().map_or("", |e| e.as_str())).clicked() && let Ok(g) = goal { want = Some(self.set(h, g, look, r, i, false)) }
        }
        want
    }

    // ------------------------------------------------------------ at the right: what is picked, or the rack itself
    fn piece(&mut self, ui: &mut Ui, look: &Look, r: &Rack, i: usize, g: &Gear, house: &mut House) -> Option<Want> {
        let mut want = None;
        if let Some(d) = look.device(&g.full) {
            let was = house.device.replace(d.full.clone());
            let act = house.about(ui, look, d, |ui| want = self.here(ui, look, r, i, g));
            if house.device.is_none() { self.picked = None } else if was.is_none() { house.device = was }
            return want.or(act.map(Want::Act));
        }
        controls::pane_title(ui, &g.name, |ui| if controls::icon_button(ui, Icon::Close, "Close this").clicked() { self.picked = None });
        ui.push_id(("part", g.at, g.back), |ui| kit::scroll(ui, "plan.rack.part", |ui| controls::padded(ui, |ui| {
            if g.gone { states::note(ui, Icon::Warning, &format!("The plan has no device \"{}\" any more.", g.name)) } else {
                controls::hint(ui, "Name");
                let p = racks::part(&g.part).map_or("", |p| p.name);
                if let Some(v) = controls::typed(ui, "Name of the part", &g.own, p, 0.0) { want = Some(Want::Put(format!("name of {}", g.name), vec![Put::Name(i, At::of(g), v)])) }
                ui.add_space(4.0);
            }
            if let Some(w) = self.here(ui, look, r, i, g) { want = Some(w) }
        })));
        want
    }
    /// Where a piece stands, how high it is, and what is on it.
    fn here(&mut self, ui: &mut Ui, look: &Look, r: &Rack, i: usize, g: &Gear) -> Option<Want> {
        let c = colors();
        let mut want = None;
        let me = At::of(g);
        if !g.clash.is_empty() { states::note(ui, Icon::Warning, &format!("{}.", g.clash)) }
        controls::hint(ui, "In the rack");
        controls::value(ui, &if g.size > 1 { format!("Spaces {} to {} of {}", g.at, g.at + g.size - 1, r.name) } else { format!("Space {} of {}", g.at, r.name) });
        ui.add_space(4.0);
        controls::hint(ui, "Height");
        ui.horizontal(|ui| {
            let all = blocks(r, Some(&me));
            // It grows up, or down when there is something above.
            let room = [g.at, g.at - 1].into_iter().find(|at| racks::free(&all, Block { at: *at, size: g.size + 1, back: g.back }, r.spaces));
            let size = |n: i64, at: i64| { let mut v = vec![Put::Size(i, me.clone(), n)]; if at != g.at { v.push(Put::To(i, me.clone(), at, g.back)) } Some(Want::Put(format!("height of {}", g.name), v)) };
            if controls::button_with(ui, Icon::Remove, "", controls::Tone::Normal, g.size > 1, "One space is the least").on_hover_text("One space lower").clicked() { want = size(g.size - 1, g.at) }
            controls::value(ui, &many(g.size as usize, "space"));
            if controls::button_with(ui, Icon::Add, "", controls::Tone::Normal, room.is_some(), "There is no room around it").on_hover_text("One space higher").clicked() && let Some(at) = room { self.picked = Some(At { at, ..me.clone() }); want = size(g.size + 1, at) }
            if g.guess { controls::badge(ui, "A guess", c.warn).on_hover_text("We do not know this model. Look at the device or its data sheet"); if controls::link(ui, "It is right").clicked() { want = size(g.size, g.at) } }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut back = g.back;
            if controls::segments(ui, &mut back, &[(false, "At the front"), (true, "At the back")]) { want = self.turn(r, i, g) }
        });
        if matches!(g.part.as_str(), "patch panel" | "power" | "battery") {
            let panel = g.part == "patch panel";
            ui.add_space(6.0);
            if controls::button(ui, if panel { Icon::Ethernet } else { Icon::Outlet }, if panel { "Give it ports" } else { "Give it outlets" }).clicked() { want = Some(Want::Put(gives(&g.part), vec![Put::Ports(i, me.clone())])) }
            controls::hint(ui, "Then you can say what is plugged into it.");
        }
        if g.part == "shelf" {
            controls::heading(ui, "On this shelf");
            for (n, k) in g.holds.iter().enumerate() {
                ui.horizontal(|ui| {
                    let icon = look.device(&k.full).map_or(Icon::Device, |d| Icon::named(&d.icon));
                    icon.show(ui);
                    if k.full.is_empty() { controls::value(ui, &k.name).on_hover_text("Not a device of the plan"); } else if controls::link(ui, &k.name).on_hover_text("Show this device").clicked() { want = Some(Want::Act(Act::Device(k.full.clone()))) }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if controls::icon_button(ui, Icon::Close, &format!("Take {} from the shelf", k.name)).clicked() { want = self.out(look, &Hand::Kept(me.clone(), n, k.name.clone()), r, i) });
                });
            }
            if g.holds.is_empty() { controls::hint(ui, "Nothing yet. Drag something onto it, or say here what stands there."); }
            if g.holds.len() < SIDE { if let Some(v) = controls::typed(ui, "Something else on the shelf", "", "Something else, a modem for example", 0.0) && !v.trim().is_empty() { want = Some(Want::Put(format!("{} on a shelf", v.trim()), vec![Put::On(i, me.clone(), v.trim().into())])) } } else { controls::hint(ui, "This shelf is full."); }
        }
        ui.add_space(6.0);
        if controls::button(ui, Icon::Delete, "Take it out of the rack").clicked() { want = self.out(look, &Hand::Piece(me, g.size, 0.0), r, i) }
        ui.add_space(6.0);
        want
    }
    /// The rack itself.
    fn rack(&mut self, ui: &mut Ui, look: &Look, r: &Rack, i: usize) -> Option<Want> {
        let mut want = None;
        controls::pane_title(ui, &r.name, |_| {});
        ui.push_id(("rack", i), |ui| kit::scroll(ui, "plan.rack.about", |ui| controls::padded(ui, |ui| {
            controls::hint(ui, "Name");
            if let Some(v) = controls::typed(ui, "Name of the rack", &r.name, "", 0.0) && !v.trim().is_empty() { want = Some(Want::Put(format!("name of the rack {}", r.name), vec![Put::Set(i, "name", v)])) }
            ui.add_space(4.0);
            controls::hint(ui, "Room");
            let mut room = r.room.clone();
            let mut rooms: Vec<(String, &str)> = look.floors.iter().flat_map(|f| &f.rooms).map(|x| (x.name.clone(), x.name.as_str())).collect();
            rooms.insert(0, (String::new(), "None"));
            if !rooms.iter().any(|x| x.0 == room) { rooms.push((r.room.clone(), &r.room)) }
            if controls::choice(ui, "Room of the rack", &mut room, &rooms, 0.0) { want = Some(Want::Put(format!("room of {}", r.name), vec![Put::Set(i, "room", room)])) }
            ui.add_space(4.0);
            controls::hint(ui, "Height (U)");
            let high = |n: i64| Some(Want::Put(format!("height of {}", r.name), vec![Put::High(i, n)]));
            ui.scope(|ui| { ui.spacing_mut().item_spacing = vec2(4.0, 4.0); ui.horizontal_wrapped(|ui| for n in racks::USUAL { if controls::chip(ui, &n.to_string(), r.spaces == n).clicked() && r.spaces != n { want = high(n) } }); });
            ui.add_space(3.0);
            if let Some(v) = controls::typed(ui, "Height of the rack", &r.spaces.to_string(), "", 70.0) && let Some(n) = v.trim().trim_end_matches(['U', 'u']).trim().parse::<i64>().ok().filter(|n| (1..=racks::MOST).contains(n)) { want = high(n) }
            ui.add_space(6.0);
            controls::value(ui, &if r.free == 0 { "No space is free at the front.".to_string() } else { format!("{} of {} are free at the front.", r.free, many(r.spaces as usize, "space")) });
            ui.add_space(6.0);
            let there: HashSet<&str> = self.all(look).iter().flat_map(|r| &r.gear).flat_map(|g| std::iter::once(g.full.as_str()).chain(g.holds.iter().map(|h| h.full.as_str()))).collect();
            let wait = look.devices().filter(|d| d.rack.is_some() && !there.contains(d.full.as_str()) && d.room.eq_ignore_ascii_case(&r.room)).count();
            if wait > 0 && controls::button(ui, Icon::Controller, "Fill it for me").on_hover_text(format!("Puts the {} of {} that stand nowhere yet where they go best: the network on top, heavy things at the bottom", many(wait, "device"), r.room)).clicked() { want = Some(fill(r, i)) }
            if r.free > 0 && !r.gear.is_empty() && controls::button(ui, Icon::Table, "Add Blank Plates").on_hover_text("Closes the free spaces, with vented plates beside what gets warm").clicked() { want = Some(Want::Put(format!("plates in {}", r.name), vec![Put::Plates(i)])) }
            let bad: Vec<&Gear> = r.gear.iter().filter(|g| !g.clash.is_empty() || g.gone).collect();
            ui.spacing_mut().interact_size.y = 20.0;
            ui.spacing_mut().item_spacing.y = 2.0;
            if !bad.is_empty() { controls::heading(ui, "Look at this") }
            for g in bad { if controls::link(ui, &format!("{}: {}", g.name, if g.gone { "no such device in the plan" } else { &g.clash })).clicked() { (self.picked, self.back) = (Some(At::of(g)), g.back) } }
            let guess: Vec<&Gear> = r.gear.iter().filter(|g| g.guess && !g.gone).collect();
            if !guess.is_empty() {
                controls::heading(ui, "Heights that are a guess");
                for g in &guess { if controls::link(ui, &format!("{}: {}", g.name, many(g.size as usize, "space"))).clicked() { (self.picked, self.back) = (Some(At::of(g)), g.back) } }
                ui.add_space(3.0);
                if controls::button(ui, Icon::Check, "Confirm All").clicked() { want = Some(Want::Put(format!("heights in {}", r.name), vec![Put::Sure(i, guess.iter().map(|g| (At::of(g), g.size)).collect())])) }
            }
        })));
        want
    }
}
fn fill(r: &Rack, i: usize) -> Want { Want::Put(format!("filling {}", r.name), vec![Put::Fill(i)]) }
fn blocks(r: &Rack, but: Option<&At>) -> Vec<Block> { r.gear.iter().filter(|g| but.is_none_or(|b| At::of(g) != *b)).map(|g| Block { at: g.at, size: g.size, back: g.back }).collect() }
fn ears(look: &Look, full: &str) -> bool { look.device(full).is_some_and(|d| d.rack.as_ref().is_some_and(|f| f.ears)) }
fn called(h: &Hand, r: &Rack, look: &Look) -> String {
    match h {
        Hand::Device(d) | Hand::Kept(_, _, d) => look.said(d),
        Hand::Part(k) => racks::part(k).map_or(*k, |p| p.name).into(),
        Hand::Piece(a, ..) => r.gear.iter().find(|g| At::of(g) == *a).map_or(a.what.clone(), |g| g.name.clone()),
    }
}

/// Where this goes when it is let go so many spaces above the bottom.
fn aim(h: &Hand, up: f32, look: &Look, r: &Rack, back: bool) -> Result<Goal, String> {
    let (size, grab, shelf, me) = match h {
        Hand::Device(d) => { let f = look.device(d).and_then(|d| d.rack.clone()).unwrap_or(Fit { size: 1, ..Default::default() }); if f.ears { (f.size, None, false, None) } else { (2, None, true, None) } }
        Hand::Part(k) => (racks::part(k).map_or(1, |p| p.size), None, *k == "other", None),
        Hand::Piece(a, size, grab) => (*size, Some(*grab), false, Some(a)),
        Hand::Kept(_, _, d) => if ears(look, d) { (look.device(d).and_then(|d| d.rack.as_ref()).map_or(1, |f| f.size), None, false, None) } else { (2, None, true, None) },
    };
    // What has no ears goes onto the shelf that is there.
    if shelf && let Some(n) = r.gear.iter().position(|g| g.part == "shelf" && g.back == back && up >= (g.at - 1) as f32 && up < (g.at + g.size - 1) as f32) {
        let same = matches!(h, Hand::Kept(a, ..) if *a == At::of(&r.gear[n]));
        return if r.gear[n].holds.len() < SIDE || same { Ok(Goal::Shelf(n)) } else { Err("This shelf is full".into()) };
    }
    let at = ((up - grab.unwrap_or(size as f32 / 2.0)).round() as i64 + 1).clamp(1, (r.spaces - size + 1).max(1));
    racks::near(&blocks(r, me), Block { at, size, back }, r.spaces, size.max(2)).map(|at| Goal::Space(at, size)).ok_or_else(|| "There is no room for it here".into())
}
/// How it will look there.
fn ghost(h: &Hand, at: i64, size: i64, look: &Look, r: &Rack) -> Gear {
    let kept = |d: &str| Gear { at, size, part: "shelf".into(), kind: "shelf".into(), holds: vec![crate::data::Kept { name: look.said(d), full: d.into() }], ..Default::default() };
    match h {
        Hand::Piece(a, ..) => Gear { at, size, ..r.gear.iter().find(|g| At::of(g) == *a).cloned().unwrap_or_default() },
        Hand::Part(k) => Gear { at, size, part: (*k).into(), kind: (*k).into(), name: racks::part(k).map_or(*k, |p| p.name).into(), ..Default::default() },
        Hand::Device(d) | Hand::Kept(_, _, d) => match look.device(d).and_then(|d| d.rack.clone()).filter(|f| f.ears) { Some(f) => Gear { at, size, kind: f.kind, name: look.said(d), full: d.clone(), ..Default::default() }, None => kept(d) },
    }
}

// ------------------------------------------------------------------ how it is drawn

// A rack is dark metal in every theme.
const INSIDE: Color32 = Color32::from_rgb(15, 16, 18);
const CASE: Color32 = Color32::from_rgb(38, 40, 44);
const RAIL: Color32 = Color32::from_rgb(56, 59, 64);
const PLATE: Color32 = Color32::from_rgb(45, 47, 52);
const SHINE: Color32 = Color32::from_rgb(68, 71, 78);
const SEAM: Color32 = Color32::from_rgb(9, 10, 11);
const INK: Color32 = Color32::from_rgb(228, 230, 234);
const QUIET: Color32 = Color32::from_rgb(146, 151, 160);
/// How wide a rail is.
const RAILS: f32 = 13.0;

fn tone(t: Tone) -> Color32 {
    match t { Tone::Dark => Color32::from_rgb(14, 15, 17), Tone::Edge => Color32::from_rgb(29, 31, 34), Tone::Metal => Color32::from_rgb(96, 101, 110), Tone::Glow => Color32::from_rgb(86, 142, 190), Tone::Lamp => Color32::from_rgb(84, 200, 124) }
}
/// The empty rack: its case, the two rails with their holes, and the numbers beside them.
fn cabinet(p: &Painter, f: &Frame, spaces: i64) {
    let a = f.area;
    p.rect(a.expand2(vec2(7.0, 8.0)), CornerRadius::same(6), CASE, Stroke::new(1.0, SEAM), StrokeKind::Outside);
    p.rect_filled(a, CornerRadius::ZERO, INSIDE);
    let number = FontId::proportional((f.h * 0.44).clamp(9.0, 11.0));
    for x in [a.left(), a.right() - RAILS] { p.rect_filled(Rect::from_min_size(pos2(x, a.top()), vec2(RAILS, a.height())), CornerRadius::ZERO, RAIL); }
    for n in 1..=spaces {
        let r = f.rect(n, 1);
        for x in [a.left() + RAILS / 2.0, a.right() - RAILS / 2.0] { for y in [0.17, 0.5, 0.83] { p.rect_filled(Rect::from_center_size(pos2(x, r.top() + y * f.h), vec2(3.2, 3.2)), CornerRadius::ZERO, INSIDE); } }
        if n > 1 { p.hline(a.left() + RAILS..=a.right() - RAILS, r.bottom(), Stroke::new(1.0, Color32::from_white_alpha(10))); }
        for (x, side) in [(a.left() - 13.0, Align2::RIGHT_CENTER), (a.right() + 13.0, Align2::LEFT_CENTER)] { p.text(pos2(x, r.center().y), side, n.to_string(), number.clone(), colors().faint); }
    }
}
/// The front of a piece without its name.
fn plate(p: &Painter, r: Rect, h: f32, kind: &str, size: i64) {
    if kind == "shelf" {
        // Seen from the front a shelf is a tray, with room above it.
        let (t, ear) = ((h * 0.2).max(2.0), (r.width() * RAILS / 330.0).max(2.5));
        for x in [r.left(), r.right() - ear] {
            let e = Rect::from_min_max(pos2(x, r.bottom() - (h - 1.0).min(r.height())), pos2(x + ear, r.bottom() - 0.5));
            p.rect(e, CornerRadius::same(2), PLATE, Stroke::new(1.0, if h < 14.0 { PLATE } else { SEAM }), StrokeKind::Inside);
            if h >= 14.0 { p.circle(pos2(e.center().x, e.top() + h * 0.42), 2.4, tone(Tone::Metal), Stroke::new(0.8, SEAM)); }
        }
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - t), r.max - vec2(0.0, 0.5)), CornerRadius::same(1), SHINE);
        return;
    }
    let small = h < 14.0;
    let fill = if matches!(kind, "blank" | "vent" | "brush" | "patch panel") { PLATE.gamma_multiply(0.86) } else { PLATE };
    p.rect(r.shrink2(vec2(0.0, 0.5)), CornerRadius::same(if small { 1 } else { 2 }), fill, Stroke::new(1.0, SEAM), StrokeKind::Inside);
    if !small {
        p.hline(r.left() + 2.0..=r.right() - 2.0, r.top() + 1.5, Stroke::new(1.0, SHINE));
        // The screws in its ears.
        let far = if size > 1 { vec![r.top() + h * 0.3, r.bottom() - h * 0.3] } else { vec![r.center().y] };
        for x in [r.left() + RAILS / 2.0, r.right() - RAILS / 2.0] { for y in &far { p.circle(pos2(x, *y), 2.4, tone(Tone::Metal), Stroke::new(0.8, SEAM)); } }
    }
    // The marks have the part between the rails.
    let edge = if small { 1.0 } else { RAILS };
    let (left, wide) = (r.left() + edge, r.width() - 2.0 * edge);
    for m in racks::front(kind, size) {
        match m {
            Mark::Box([x, y, w, t], c) => { p.rect_filled(Rect::from_min_size(pos2(left + x * wide, r.top() + y * h), vec2((w * wide).max(0.7), (t * h).max(1.0))), CornerRadius::same(u8::from(!small && w * wide > 6.0)), tone(c)); }
            Mark::Dot(x, y, d, c) => { let at = pos2(left + x * wide, r.top() + y * h); p.circle_filled(at, d * h, tone(c)); if c == Tone::Metal && d * h > 4.0 { p.circle_stroke(at, d * h, Stroke::new(1.0, SEAM)); p.line_segment([at, at + vec2(0.55, -0.6) * d * h], Stroke::new(1.5, INK)); } }
        }
    }
}
/// A piece with its name, and with what stands on it.
fn piece(ui: &Ui, p: &Painter, r: Rect, h: f32, g: &Gear) {
    plate(p, r, h, &g.kind, g.size);
    let font = FontId::new((h * 0.5).clamp(10.0, 12.5), medium());
    if g.part == "shelf" {
        for (b, k) in boxes(r, h, g.holds.len()).into_iter().zip(&g.holds) {
            p.rect(b, CornerRadius::same(3), PLATE, Stroke::new(1.0, SHINE), StrokeKind::Inside);
            let t = cut(ui, &k.name, font.clone(), INK, b.width() - 10.0);
            p.galley(b.center() - t.size() / 2.0, t, INK);
        }
        if g.holds.is_empty() { p.text(r.center(), Align2::CENTER_CENTER, if g.own.is_empty() { "Shelf" } else { &g.own }, font, QUIET); }
        return;
    }
    // A plate that only closes a space says nothing, unless somebody gave it a name.
    if matches!(g.kind.as_str(), "blank" | "vent" | "brush") && g.own.is_empty() { return }
    let part = match g.kind.as_str() { "patch panel" => 0.35, "vent" | "brush" => 0.9, "drawer" => 0.7, "blank" => 0.95, _ => racks::NAMED };
    let left = r.left() + RAILS + 7.0;
    let wide = (r.width() - 2.0 * RAILS) * part - 10.0;
    let ask = if g.guess && !g.gone { " ?" } else { "" };
    let t = cut(ui, &format!("{}{ask}", g.name), font, if g.gone { colors().warn } else { INK }, wide);
    p.galley(pos2(left, r.center().y - t.size().y / 2.0), t, INK);
}
/// The things on a shelf stand side by side.
fn boxes(r: Rect, h: f32, n: usize) -> Vec<Rect> {
    if n == 0 { return vec![] }
    let (left, right, low) = (r.left() + RAILS + 3.0, r.right() - RAILS - 3.0, r.bottom() - (h * 0.2).max(2.0) - 0.5);
    let w = (right - left - 4.0 * (n - 1) as f32) / n as f32;
    // As high as a small box is, but not into what stands above.
    let tall = (low - r.top() - 3.0).min(h * 1.35);
    (0..n).map(|k| Rect::from_min_max(pos2(left + k as f32 * (w + 4.0), low - tall), pos2(left + k as f32 * (w + 4.0) + w, low))).collect()
}

pub(crate) fn head(ui: &mut Ui, text: &str) {
    if text.is_empty() { return }
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW + 3.0), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    put(ui, r, r.left() + 12.0, text, colors().muted, r.width() - 24.0);
}
/// One line of the list: something at its left, the name, and a quiet word at its right.
pub(crate) fn line(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, name: &str, side: &str, on: bool, left: f32, paint: impl FnOnce(&Painter, Rect)) -> Response {
    let c = colors();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let row = r.shrink2(vec2(4.0, 0.0));
    let resp = ui.interact(row, ui.scope_id().with(id), Sense::click_and_drag());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    if on || resp.hovered() { ui.painter().rect_filled(row, CornerRadius::same(5), if on { c.select } else { c.row_hover }); }
    if resp.has_focus() { ui.painter().rect_stroke(row, CornerRadius::same(5), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
    paint(ui.painter(), row);
    let ink = if on { c.select_text } else { c.faint };
    let s = cut(ui, side, small(), ink, row.width() * 0.4);
    let at: Pos2 = pos2(row.right() - 8.0 - s.size().x, row.center().y - s.size().y / 2.0);
    let wide = at.x - row.left() - left - 8.0;
    ui.painter().galley(at, s, ink);
    put(ui, row, row.left() + left, name, if on { c.select_text } else { c.text }, wide);
    resp
}
