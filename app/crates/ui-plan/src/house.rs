//! The house, room by room. A click on a device shows everything the plan says about it.
use crate::data::{Device, Look, Room, Use, many};
use crate::grid::{HEAD, cut, grid, group_at, plate, put};
use crate::add::{self, New};
use crate::levels::{Edit, Spot};
use c4_area_plan::names::Do;
use crate::shelf::{KINDS, Shelf};
use crate::{Act, Field};
use area::Value;
use egui::{CornerRadius, Key, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use kit::theme::{colors, sizes, small};
use kit::{Icon, Size, controls, menu, pane, split, states};

const ROW: f32 = 25.0;
const LINE: f32 = 21.0;

#[derive(Default)]
pub struct House {
    /// "Kitchen/Cans".
    pub device: Option<String>,
    pub find: String,
    /// Being written: what is missing may still come.
    pub draft: bool,
    /// What is new and still being filled in: the card, and the drivers taken last.
    shelf: Shelf,
    /// The card stands beside this room.
    beside: Option<(String, Option<Rect>)>,
    /// Where names are being typed, and the letters so far.
    typing: Option<(Typing, String)>,
    /// The cursor goes into that field.
    focus: bool,
    /// Which of the guesses Enter takes.
    guess: usize,
    /// The room that is picked, when no device is.
    pub room: Option<String>,
    /// The name that is being changed, right where it stands.
    naming: Edit,
    /// What answers in the house, to choose an address from.
    pub near: Vec<crate::real::Seen>,
    /// This program can look for devices on the network.
    pub scans: bool,
}
/// A field for new names: rooms of a floor, floors, or devices of a room.
#[derive(Clone, PartialEq)]
enum Typing { Rooms(String), Floors, Device(String) }
/// What somebody chose in the menu of new things.
enum Pick { Kind(usize), Find }
fn kinds(ui: &mut Ui) -> Option<Pick> {
    let mut p = None;
    for (n, k) in KINDS.iter().enumerate() { if menu::item(ui, k.icon(), k.word, "").clicked() { p = Some(Pick::Kind(n)) } }
    menu::separator(ui);
    if menu::item(ui, Icon::Search, "Find a driver...", "").clicked() { p = Some(Pick::Find) }
    p
}
/// The room cards of a floor, and the card that makes one more.
enum Cell<'a> { Room(&'a Room, Vec<&'a Device>), More }
const MORE: f32 = 40.0;

fn tall(r: &Room, n: usize, more: bool) -> f32 { HEAD + 5.0 + ROW * (n.max(1) + more as usize) as f32 + if r.uses.is_empty() { 0.0 } else { 7.0 + LINE * r.uses.len() as f32 } + 6.0 }
/// "Watch TV", "Listen to House Receiver".
fn used(u: &Use) -> (Icon, String) {
    let d = &u.device;
    match u.what.as_str() {
        "watch" => (Icon::Tv, format!("Watch {d}")),
        "listen" => (Icon::Music, format!("Listen to {d}")),
        "watch sound" => (Icon::Speaker, format!("TV sound from {d}")),
        "temperature" => (Icon::Thermostat, format!("Temperature: {d}")),
        "security" => (Icon::Security, format!("Alarm: {d}")),
        "screen" => (Icon::Hdmi, format!("Menus on the TV from {d}")),
        w => (Icon::Bind, format!("{}: {d}", kit_word(w))),
    }
}
/// The second click of a double-click. The first one opened the pane at the side and the rooms moved: under the mouse lies something
/// else now, which nobody meant.
fn again(r: &egui::Response) -> bool { r.double_clicked() || r.triple_clicked() }
pub fn kit_word(w: &str) -> String { let mut c = w.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()) }

impl House {
    pub fn show(&mut self, ui: &mut Ui, look: &Look) -> Option<Act> {
        let d = self.device.as_ref().and_then(|d| look.device(d));
        let (mut act, mut new) = (None, None);
        if self.device.is_some() || self.room.as_ref().is_some_and(|r| !look.floors.iter().flat_map(|f| &f.rooms).any(|x| x.name == *r)) { self.room = None }
        let keys = if self.draft { None } else { self.keys(ui, look) };
        let whole = ui.available_rect_before_wrap();
        let mut show = false;
        let placed = d.and_then(|d| look.blueprints.iter().find(|s| s.pins.iter().any(|p| p.full == d.full))).map(|s| s.name.as_str());
        let racked = d.and_then(|d| look.racks.iter().find(|r| r.gear.iter().any(|g| g.full == d.full || g.holds.iter().any(|h| h.full == d.full)))).map(|r| r.name.as_str());
        let mut stands = false;
        split::opens(ui.ctx(), "plan.house", d.is_some());
        if let Some(d) = d {
            let [left, right] = split::columns(ui, "plan.house", [Size::Rest(320.0), Size::Fixed(330.0, 250.0)]);
            pane(ui, left, |ui| new = self.rooms(ui, look));
            pane(ui, right, |ui| act = self.about(ui, look, d, |ui| {
                if let Some(n) = placed && controls::button(ui, Icon::AreaPlan, &format!("Show it on {n}")).clicked() { show = true }
                if let Some(n) = racked && controls::button(ui, Icon::Controller, &format!("Show it in {n}")).clicked() { stands = true }
                if placed.is_some() || racked.is_some() { ui.add_space(6.0) }
            }));
        } else {
            // The same place as with the pane beside it, so that the rooms stay where they were scrolled to.
            ui.advance_cursor_after_rect(whole);
            pane(ui, whole, |ui| new = self.rooms(ui, look));
        }
        if new.is_some() { act = new }
        if let Some(a) = self.card(ui, look, whole) { act = Some(a) }
        if show { act = self.device.clone().map(Act::Place) }
        if stands { act = self.device.clone().map(Act::Rack) }
        if keys.is_some() { act = keys }
        act
    }
    /// F2 and Delete, for what is picked.
    fn keys(&mut self, ui: &Ui, look: &Look) -> Option<Act> {
        if ui.ctx().text_edit_focused() || ui.memory(|m| m.top_modal_layer().is_some()) || self.shelf.busy() { return None }
        let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let device = self.device.as_ref().and_then(|d| look.device(d));
        if device.is_none() && self.room.is_none() { return None }
        if key(Key::F2) { match (device, self.room.clone()) { (Some(d), _) => self.name(Spot::Device(d.full.clone()), &d.name), (_, Some(r)) => self.name(Spot::Room(r.clone()), &r), _ => {} } }
        if key(Key::Delete) { return match (device, self.room.take()) { (Some(d), _) => Some(Act::Names(Do::DeleteDevice(d.full.clone()))), (_, Some(r)) => Some(Act::Names(Do::DeleteRoom(r))), _ => None } }
        None
    }
    fn name(&mut self, s: Spot, now: &str) { self.typing = None; self.naming.begin(s, now.into()) }
    /// The field for another name, where the name stood. An empty one stays open.
    fn named(&mut self, ui: &mut Ui, at: Rect, now: &str) -> Option<String> {
        let read = |t: &str| Some(t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty() && !t.contains(['/', ':']));
        self.naming.field(ui, at, &format!("New name of {now}"), "A name, without / or :", read).filter(|n| n != now)
    }

    /// The card for something new in this room. `own`: the driver that was searched for it.
    pub fn begin(&mut self, k: usize, room: &str, own: Option<(String, String)>, look: &Look) {
        self.typing = None;
        self.shelf.begin(k, room, own, look);
        self.beside = Some((room.into(), None));
    }
    /// The menu "Add" of the bar.
    pub fn adds(&mut self, ui: &mut Ui, look: &Look) {
        let mut pick = None;
        menu::sub(ui, "A device", |ui| for (n, k) in KINDS.iter().enumerate() { if menu::item(ui, k.icon(), k.word, "").clicked() { pick = Some(n) } });
        if let Some(k) = pick { self.begin(k, "", None, look) }
        if menu::item(ui, Icon::Room, "A room...", "").clicked() { self.type_into(Typing::Rooms(look.floors.iter().rfind(|f| !f.name.is_empty()).map_or(String::new(), |f| f.name.clone()))) }
        if menu::item(ui, Icon::Floor, "A floor...", "").clicked() { self.type_into(Typing::Floors) }
    }
    /// The next thing an empty house needs: names of rooms, then a device in the first room.
    pub fn next(&mut self, look: &Look) {
        match look.floors.iter().flat_map(|f| &f.rooms).next() {
            Some(r) => self.type_into(Typing::Device(r.name.clone())),
            None => self.type_into(Typing::Rooms(look.floors.iter().find(|f| !f.name.is_empty()).map_or(String::new(), |f| f.name.clone()))),
        }
    }
    fn type_into(&mut self, t: Typing) { (self.typing, self.focus, self.guess) = (Some((t, String::new())), true, 0); self.find.clear() }
    fn card(&mut self, ui: &mut Ui, look: &Look, whole: Rect) -> Option<Act> {
        if !self.shelf.busy() { self.beside = None; return None }
        if ui.input(|i| i.key_pressed(Key::Escape)) { self.shelf.stop(); return None }
        let beside = self.beside.as_ref().and_then(|b| b.1).filter(|r| whole.intersects(*r));
        let at = beside.map_or(whole.right_top(), |r| r.center_top() + vec2(0.0, 60.0));
        let a = self.shelf.card(ui, whole, beside, at, look)?;
        self.device = Some(a.full());
        Some(Act::New(vec![New::Device(a)]))
    }

    fn rooms(&mut self, ui: &mut Ui, look: &Look) -> Option<Act> {
        let mut act = None;
        if look.floors.iter().all(|f| f.rooms.is_empty()) && (self.draft || look.floors.is_empty()) && self.typing.is_none() {
            if self.draft { states::empty(ui, Icon::Building, "No rooms in this plan yet", "They show up here as soon as the plan has some.") }
            else if states::offer(ui, Icon::Building, "No rooms in this plan yet", "Type their names, or let your AI write the house from a proposal.", &[(Icon::Add, "Add a room")]).is_some() { self.type_into(Typing::Rooms(String::new())) }
            return None;
        }
        let words: Vec<String> = self.find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let hit = |s: &str| { let s = s.to_lowercase(); words.iter().all(|w| s.contains(w)) };
        let mut any = false;
        // Something new is added to the whole house, not to what was found in it.
        let more = words.is_empty() && !self.draft;
        let taken: Vec<&str> = look.floors.iter().flat_map(|f| &f.rooms).map(|r| r.name.as_str()).collect();
        let floors: Vec<&str> = look.floors.iter().map(|f| f.name.as_str()).collect();
        kit::scroll(ui, "plan.rooms", |ui| controls::padded(ui, |ui| {
            for f in &look.floors {
                // A room that was found shows all of its devices, another one only those that were.
                let rooms: Vec<(&Room, Vec<&Device>)> = f.rooms.iter().filter_map(|r| {
                    let whole = words.is_empty() || hit(&r.name);
                    let v: Vec<&Device> = r.devices.iter().filter(|d| whole || hit(&format!("{} {} {} {} {}", r.name, d.name, d.what, d.maker, d.model))).collect();
                    (whole || !v.is_empty()).then_some((r, v))
                }).collect();
                if rooms.is_empty() && !more { continue }
                any = true;
                let n = rooms.iter().map(|r| r.1.len()).sum();
                let title = if f.name.is_empty() { group_at(ui, "Not in the house", "These rooms are missing under the floors of the plan") } else { group_at(ui, &f.name, &if rooms.is_empty() { "No rooms yet".into() } else { format!("{}, {}", many(rooms.len(), "room"), many(n, "device")) }) };
                let spot = Spot::Floor(f.name.clone());
                if self.naming.is(&spot) {
                    let r = title.with_max_x(title.left() + 260.0).expand2(vec2(0.0, 2.0));
                    ui.painter().rect_filled(title.expand(2.0), 0.0, colors().window);
                    if let Some(to) = self.named(ui, r, &f.name) { act = Some(Act::Names(Do::RenameFloor(f.name.clone(), to))) }
                } else if !f.name.is_empty() && !self.draft {
                    let r = ui.interact(title, ui.scope_id().with(("floor", &f.name)), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Floor {}", f.name)));
                    menu::context(&r, |ui| {
                        if menu::item(ui, Icon::Add, "Add a room", "").clicked() { self.type_into(Typing::Rooms(f.name.clone())) }
                        if menu::item(ui, Icon::Rename, "Rename", "").clicked() { self.name(spot, &f.name) }
                    });
                }
                let more = more && !f.name.is_empty();
                let cells: Vec<Cell> = rooms.into_iter().map(|(r, v)| Cell::Room(r, v)).chain(more.then_some(Cell::More)).collect();
                grid(ui, cells, 285.0, |c| match c { Cell::Room(r, v) => tall(r, v.len(), more), Cell::More => MORE }, |ui, at, c| match c {
                    Cell::Room(r, v) => if let Some(a) = self.room(ui, at, r, &v, look, more) { act = Some(a) },
                    Cell::More => if let Some(all) = self.more(ui, at, Typing::Rooms(f.name.clone()), "Add a room", "Names of the new rooms", &taken) { act = Some(Act::New(all.into_iter().map(|n| New::Room(f.name.clone(), n)).collect())) },
                });
                ui.add_space(6.0);
            }
            if more {
                // A plan without a floor gets its first one with its first room.
                let (what, name, has) = if look.floors.is_empty() { (Typing::Rooms(String::new()), "Add a room", &taken) } else { (Typing::Floors, "Add a floor", &floors) };
                let (at, _) = ui.allocate_exact_size(vec2(285.0_f32.min(ui.available_width()), MORE), Sense::hover());
                let first = look.floors.is_empty();
                if let Some(all) = self.more(ui, at, what, name, if first { "Names of the new rooms" } else { "Names of the new floors" }, has) { act = Some(Act::New(all.into_iter().map(|n| if first { New::Room(String::new(), n) } else { New::Floor(n) }).collect())) }
                any = true;
                ui.add_space(20.0);
            }
        }));
        if !any { states::empty(ui, Icon::Search, "Not in this house", "Nothing in this plan has these words.") }
        act
    }

    /// The card that makes one more, and the field it turns into. Answers the names that were typed.
    fn more(&mut self, ui: &mut Ui, at: Rect, what: Typing, text: &str, name: &str, has: &[&str]) -> Option<Vec<String>> {
        let c = colors();
        if self.typing.as_ref().is_none_or(|t| t.0 != what) {
            let resp = ui.interact(at, ui.scope_id().with((name, at.min.x as i32, at.min.y as i32)), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
            ui.painter().rect(at, CornerRadius::same(8), if resp.hovered() { c.row_hover } else { egui::Color32::TRANSPARENT }, egui::Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
            Icon::Add.paint(ui.painter(), pos2(at.left() + 18.0, at.center().y), sizes().icon, c.muted);
            put(ui, at, at.left() + 34.0, text, c.muted, at.width() - 44.0);
            if resp.on_hover_text("Several names go in at once, with commas between them").clicked() { self.type_into(what) }
            return None;
        }
        let mut typed = self.typing.as_ref().map_or(String::new(), |t| t.1.clone());
        let mut done = None;
        let mut stop = false;
        let said = add::names(&typed, has);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at.shrink2(vec2(0.0, 4.0))).id_salt("plan.more"), |ui| {
            let r = controls::named(controls::field(ui, &mut typed, "Bath, Hall, Office", 0.0), name);
            if std::mem::take(&mut self.focus) { r.request_focus(); r.scroll_to_me(None) }
            if r.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter)) { match &said { Ok(v) => done = Some(v.clone()), Err(_) => r.request_focus() } } else { stop = true }
            }
            if let Err(why) = &said && !typed.trim().is_empty() { let g = cut(ui, why, small(), c.warn, at.width() * 0.6); ui.painter().galley(pos2(at.right() - 10.0 - g.size().x, at.center().y - g.size().y / 2.0), g, c.warn); }
        });
        // Enter adds and leaves the field open for the next one.
        if done.is_some() { typed.clear(); self.focus = true }
        if stop { self.typing = None } else if let Some(t) = &mut self.typing { t.1 = typed }
        done
    }

    fn room(&mut self, ui: &mut Ui, at: Rect, r: &Room, devices: &[&Device], look: &Look, more: bool) -> Option<Act> {
        let c = colors();
        let mut act = None;
        if let Some(b) = &mut self.beside && b.0 == r.name { b.1 = Some(at) }
        let count = if devices.is_empty() { String::new() } else { devices.len().to_string() };
        let naming = self.naming.is(&Spot::Room(r.name.clone()));
        plate(ui, at, if r.missing { Icon::Warning } else { Icon::Room }, if naming { "" } else { &r.name }, &count);
        if self.room.as_deref() == Some(&r.name) { ui.painter().rect_stroke(at, CornerRadius::same(8), egui::Stroke::new(1.5, c.accent), egui::StrokeKind::Inside); }
        let head = ui.interact(Rect::from_min_size(at.min, vec2(at.width(), HEAD)), ui.scope_id().with(("room", &r.name)), if self.draft { Sense::hover() } else { Sense::click() });
        head.widget_info(|| WidgetInfo::labeled(Role::Label, true, &r.name));
        let mut pick = None;
        if !self.draft {
            if (head.clicked() && !again(&head)) || (head.secondary_clicked() && self.device.is_none()) { (self.device, self.room) = (None, if head.clicked() && self.room.as_deref() == Some(&r.name) { None } else { Some(r.name.clone()) }) }
            menu::context(&head, |ui| {
                menu::sub(ui, "Add a device", |ui| if let Some(p) = kinds(ui) { pick = Some(p) });
                if menu::item(ui, Icon::Rename, "Rename", "F2").clicked() { self.name(Spot::Room(r.name.clone()), &r.name) }
                if menu::item(ui, Icon::Duplicate, "Copy this room...", "").clicked() { act = Some(Act::CopyRoom(r.name.clone())) }
                menu::separator(ui);
                if menu::danger(ui, Icon::Delete, "Delete", "Del").clicked() { act = Some(Act::Names(Do::DeleteRoom(r.name.clone()))) }
            });
        }
        if naming && let Some(to) = self.named(ui, Rect::from_min_max(at.min + vec2(30.0, 4.0), pos2(at.right() - 70.0, at.top() + HEAD - 5.0)), &r.name) { act = Some(Act::Names(Do::RenameRoom(r.name.clone(), to))) }
        if more {
            let plus = Rect::from_center_size(pos2(at.right() - 12.0 - 9.0 * count.len().max(1) as f32 - 13.0, at.top() + HEAD / 2.0), vec2(24.0, 24.0));
            let r = ui.scope_builder(egui::UiBuilder::new().max_rect(plus).id_salt(("plus", &r.name)), |ui| controls::icon_button(ui, Icon::Add, &format!("Add a device to {}", r.name))).inner;
            egui::Popup::menu(&r).show(|ui| { ui.set_min_width(190.0); ui.spacing_mut().item_spacing.y = 1.0; if let Some(p) = kinds(ui) { pick = Some(p) } });
        }
        match pick { Some(Pick::Kind(k)) => self.begin(k, &r.name, None, look), Some(Pick::Find) => act = Some(Act::Find(r.name.clone())), None => {} }
        let mut y = at.top() + HEAD + 4.0;
        if devices.is_empty() { put(ui, Rect::from_min_size(pos2(at.left(), y), vec2(at.width(), ROW)), at.left() + 14.0, "Nothing in it yet", c.faint, at.width() - 28.0); y += ROW }
        for (i, d) in devices.iter().enumerate() {
            let row = Rect::from_min_size(pos2(at.left() + 4.0, y), vec2(at.width() - 8.0, ROW));
            y += ROW;
            if let Some(a) = self.row(ui, row, d, (&r.name, i), look) { act = Some(a) }
        }
        if more {
            if let Some(a) = self.one_more(ui, Rect::from_min_size(pos2(at.left() + 4.0, y), vec2(at.width() - 8.0, ROW)), r, look) { act = Some(a) }
            y += ROW;
        }
        if r.uses.is_empty() { return act }
        y += 3.0;
        ui.painter().hline(at.x_range().shrink(12.0), y, egui::Stroke::new(1.0, c.line));
        y += 4.0;
        for u in &r.uses {
            let line = Rect::from_min_size(pos2(at.left(), y), vec2(at.width(), LINE));
            let (icon, text) = used(u);
            icon.paint(ui.painter(), pos2(line.left() + 18.0, line.center().y), sizes().icon - 3.0, c.faint);
            let g = cut(ui, &text, small(), c.muted, line.width() - 46.0);
            ui.painter().galley(pos2(line.left() + 34.0, line.center().y - g.size().y / 2.0), g, c.muted);
            y += LINE;
        }
        act
    }

    /// The last row of a room: a click makes it a field, and a few letters are enough for a device.
    fn one_more(&mut self, ui: &mut Ui, at: Rect, r: &Room, look: &Look) -> Option<Act> {
        let c = colors();
        let me = Typing::Device(r.name.clone());
        if self.typing.as_ref().is_none_or(|t| t.0 != me) {
            let resp = ui.interact(at, ui.scope_id().with(("one more", &r.name)), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Add a device in {}", r.name)));
            let ink = if resp.hovered() || resp.has_focus() { c.text } else { c.faint };
            if resp.hovered() { ui.painter().rect_filled(at, CornerRadius::same(5), c.row_hover); }
            Icon::Add.paint(ui.painter(), pos2(at.left() + 14.0, at.center().y), sizes().icon - 3.0, ink);
            put(ui, at, at.left() + 30.0, "Add a device", ink, at.width() - 40.0);
            if resp.clicked() { self.type_into(me) }
            return None;
        }
        let mut typed = self.typing.as_ref().map_or(String::new(), |t| t.1.clone());
        // A comma list, like the Add-a-room field beside it: the items before the last comma go in by their best guess,
        // and the guesses below are for the item after it, the one being typed now.
        let (lead, tail): (Vec<String>, String) = { let (l, t) = add::split(&typed); (l.iter().map(|s| s.to_string()).collect(), t.to_string()) };
        let (times, what) = add::times(&tail);
        let all = add::guesses(&self.shelf, look, &r.name, what);
        // One line more than the guesses: the search for a driver.
        let n = if tail.is_empty() { 0 } else { all.len() + 1 };
        let step = ui.input(|i| i.key_pressed(Key::ArrowDown) as i64 - i.key_pressed(Key::ArrowUp) as i64);
        if n > 0 { self.guess = (self.guess as i64 + step).clamp(0, n as i64 - 1) as usize }
        let (mut take, mut stop) = (None, false);
        let field = ui.scope_builder(egui::UiBuilder::new().max_rect(at).id_salt("plan.one.more"), |ui| {
            let f = controls::named(controls::field(ui, &mut typed, "cans, 3 lamps, keypad, TV...", 0.0), &format!("New device in {}", r.name));
            if std::mem::take(&mut self.focus) { f.request_focus(); f.scroll_to_me(None) }
            if f.changed() { self.guess = 0 }
            f
        }).inner;
        if field.lost_focus() { if ui.input(|i| i.key_pressed(Key::Enter)) { if n > 0 || !lead.is_empty() { take = Some(self.guess) } self.focus = true } else { stop = true } }
        if n > 0 {
            let id = egui::Id::unique("plan.guesses");
            let shown = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(at.left_bottom() + vec2(0.0, 4.0)).constrain(true).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(at.width() - 16.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for i in 0..n {
                        let (icon, text, side) = all.get(i).map_or((Icon::Search, "Find a driver...".to_string(), String::new()), |g| (KINDS[g.kind].icon(), if times > 1 { format!("{times} times {}: {}", g.name, g.text) } else { format!("{}: {}", g.name, g.text) }, g.side.clone()));
                        let (line, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, i == self.guess, &text));
                        if i == self.guess || resp.hovered() { ui.painter().rect_filled(line, CornerRadius::same(5), if i == self.guess { c.select } else { c.row_hover }); }
                        let picked = i == self.guess;
                        icon.paint(ui.painter(), pos2(line.left() + 14.0, line.center().y), sizes().icon - 2.0, if picked { c.select_text } else { icon.hue() });
                        let ink = if picked { c.select_text } else { c.muted };
                        let g = cut(ui, &side, small(), ink, 130.0);
                        let w = g.size().x;
                        ui.painter().galley(pos2(line.right() - 8.0 - w, line.center().y - g.size().y / 2.0), g, ink);
                        put(ui, line, line.left() + 30.0, &text, if i == self.guess { c.select_text } else { c.text }, line.width() - 48.0 - w);
                        if resp.clicked() { take = Some(i) }
                    }
                });
            }).response.rect;
            // A click in the list takes the cursor out of the field: that is no end of it.
            if ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| shown.contains(p)) { stop = false }
        }
        let mut act = None;
        if let Some(i) = take {
            (self.guess, self.focus, stop) = (0, true, false);
            if n > 0 && all.get(i).is_none() && lead.is_empty() {
                // The only item, and the "Find a driver..." row is picked.
                stop = true;
                act = Some(Act::Find(r.name.clone()));
            } else {
                let lead: Vec<&str> = lead.iter().map(String::as_str).collect();
                // The item under the cursor: the chosen guess, or its best one when the search row is picked in a batch.
                let tail = if n > 0 { all.get(i).or(all.first()).map(|g| (g, times)) } else { None };
                let news = add::commit(&mut self.shelf, look, &r.name, &lead, tail);
                if news.is_empty() { stop = true } else { act = Some(Act::New(news)) }
            }
            typed.clear();
        }
        if stop { self.typing = None } else if let Some(t) = &mut self.typing { t.1 = typed }
        act
    }

    fn row(&mut self, ui: &mut Ui, r: Rect, d: &Device, place: (&str, usize), look: &Look) -> Option<Act> {
        let c = colors();
        let resp = ui.interact(r, ui.scope_id().with(("device", place)), Sense::click());
        let on = self.device.as_deref() == Some(&d.full);
        let name = if d.wrong.is_empty() { d.name.clone() } else { format!("{}: {}", d.name, d.wrong.join(", ")) };
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
        if on || resp.hovered() || resp.context_menu_opened() { ui.painter().rect_filled(r, CornerRadius::same(5), if on { c.select } else { c.row_hover }); }
        if resp.has_focus() { ui.painter().rect_stroke(r, CornerRadius::same(5), egui::Stroke::new(1.5, c.focus), egui::StrokeKind::Inside); }
        let bad = !d.wrong.is_empty();
        let icon = if bad { Icon::Warning } else { Icon::named(&d.icon) };
        icon.paint(ui.painter(), pos2(r.left() + 14.0, r.center().y), sizes().icon - 1.0, if on { c.select_text } else if bad { c.warn } else { icon.hue() });
        let ink = if on { c.select_text } else { c.text };
        let mut act = None;
        if !self.draft {
            // Its card stays closed: the rooms must not move away under the menu.
            // The name that is remembered may be gone since a rename was taken back: then no card is open.
            if resp.secondary_clicked() && self.device.as_ref().is_some_and(|o| look.device(o).is_some()) { self.device = Some(d.full.clone()) }
            menu::context(&resp, |ui| act = self.menu(ui, d, look));
        }
        if self.naming.is(&Spot::Device(d.full.clone())) {
            if let Some(to) = self.named(ui, r.with_min_x(r.left() + 26.0), &d.name) { act = Some(Act::Names(Do::RenameDevice(d.full.clone(), to))) }
            return act;
        }
        let end = put(ui, r, r.left() + 30.0, &d.name, ink, (r.width() - 40.0) * if d.what.is_empty() && !bad { 1.0 } else { 0.62 });
        let what = if d.driver.is_empty() { if self.draft { "" } else { "No driver yet" } } else if bad { if d.wrong.iter().all(|w| w.ends_with("is not here")) { "Driver missing" } else { "Look at this" } } else { &d.what };
        let g = cut(ui, what, small(), if on { c.select_text } else if bad { c.warn } else { c.faint }, r.right() - 10.0 - end - 12.0);
        // Two letters and dots say nothing.
        if g.size().x > 26.0 || what.len() < 6 { ui.painter().galley(pos2(r.right() - 10.0 - g.size().x, r.center().y - g.size().y / 2.0), g, c.faint); }
        if resp.clicked() && !again(&resp) { self.device = if on { None } else { Some(d.full.clone()) } }
        let mut tip = d.what.clone();
        if !d.maker.is_empty() { tip.push_str(&format!("\n{} {}", d.maker, d.model)) }
        for w in &d.wrong { tip.push_str(&format!("\n{}", kit_word(w))) }
        if !tip.trim().is_empty() { resp.on_hover_text(tip.trim()); }
        act
    }
    /// What a right-click on a device offers.
    fn menu(&mut self, ui: &mut Ui, d: &Device, look: &Look) -> Option<Act> {
        let mut act = None;
        let me = || d.full.clone();
        if menu::item(ui, Icon::Rename, "Rename", "F2").clicked() { self.name(Spot::Device(me()), &d.name) }
        menu::sub(ui, "Move to", |ui| for r in look.floors.iter().flat_map(|f| &f.rooms).filter(|r| r.name != d.room) { if menu::item(ui, Icon::Room, &r.name, "").clicked() { act = Some(Act::Names(Do::MoveDevice(me(), r.name.clone()))) } });
        if menu::item(ui, Icon::Driver, if d.driver.is_empty() { "Choose a driver..." } else { "Another driver..." }, "").clicked() { act = Some(Act::Choose(vec![me()])) }
        menu::separator(ui);
        if !d.ends.is_empty() && menu::item(ui, Icon::AreaConnections, "Show its connections", "").clicked() { act = Some(Act::Ends(me())) }
        if let Some(s) = look.blueprints.iter().find(|s| s.pins.iter().any(|p| p.full == d.full)) && menu::item(ui, Icon::AreaPlan, &format!("Show it on {}", s.name), "").clicked() { act = Some(Act::Place(me())) }
        if let Some(r) = look.racks.iter().find(|r| r.gear.iter().any(|g| g.full == d.full || g.holds.iter().any(|h| h.full == d.full))) && menu::item(ui, Icon::Controller, &format!("Show it in {}", r.name), "").clicked() { act = Some(Act::Rack(me())) }
        menu::separator(ui);
        if menu::danger(ui, Icon::Delete, "Delete", "Del").clicked() { act = Some(Act::Names(Do::DeleteDevice(me()))) }
        act
    }

    /// Everything the plan says about one device. `top`: what the page adds above it.
    pub fn about(&mut self, ui: &mut Ui, look: &Look, d: &Device, top: impl FnOnce(&mut Ui)) -> Option<Act> {
        let mut act = None;
        let mut close = false;
        controls::pane_title(ui, &d.name, |ui| close = controls::icon_button(ui, Icon::Close, "Close this device").clicked());
        let set = |f: Field, v: String| Some(Act::Set(d.full.clone(), f, v));
        ui.push_id(&d.full, |ui| kit::scroll(ui, "plan.about", |ui| controls::padded(ui, |ui| {
            for w in &d.wrong { states::note(ui, Icon::Warning, &kit_word(w)) }
            top(ui);
            let line = |ui: &mut Ui, name: &str, v: &str| if !v.trim().is_empty() { controls::hint(ui, name); controls::value(ui, v); ui.add_space(3.0); };
            line(ui, "Room", &d.room);
            line(ui, "Driver", &if d.what.is_empty() || d.what == d.driver { d.driver.clone() } else { format!("{}\n{}", d.what, d.driver) });
            if d.driver.is_empty() {
                // No driver says it, so a person can.
                controls::hint(ui, "Maker");
                if let Some(v) = controls::typed(ui, "Maker", &d.maker, "", 0.0) { act = set(Field::Maker, v) }
                controls::hint(ui, "Model");
                if let Some(v) = controls::typed(ui, "Model", &d.model, "As it stands on its label", 0.0) { act = set(Field::Model, v) }
                ui.add_space(3.0);
            } else { line(ui, "Maker and model", &format!("{} {}", d.maker, d.model)) }
            line(ui, "Also called", &d.key);
            ui.horizontal(|ui| {
                if controls::button(ui, Icon::Driver, if d.driver.is_empty() { "Choose a driver..." } else { "Another driver..." }).clicked() { act = Some(Act::Choose(vec![d.full.clone()])) }
                if !d.driver.is_empty() && controls::button(ui, Icon::Book, "Guides").on_hover_text("The maker's guides for this model").clicked() { act = Some(Act::Guides(d.clone())) }
            });
            ui.add_space(6.0);
            controls::hint(ui, "Address (IP or host name)");
            if let Some(v) = controls::typed(ui, "Address", &d.address, "None", 0.0) { act = set(Field::Address, v) }
            if let Some(ip) = crate::real::addresses(ui, d, &self.near) { act = set(Field::Address, ip) }
            // Nothing was looked for yet: the page that does it is one click away.
            if self.near.is_empty() && self.scans && !d.plain && d.address.is_empty() && controls::link(ui, "Look for it on the network").on_hover_text("Opens Network. What the scan finds is offered here afterwards").clicked() { act = Some(Act::Open(vec![area::Msg::Show("net")])) }
            if !d.watts.is_null() {
                controls::hint(ui, "Watts of the load");
                if let Some(v) = controls::typed(ui, "Watts", &d.watts.to_string(), "", 0.0) { act = set(Field::Watts, v) }
            }
            if !d.settings.is_empty() { controls::heading(ui, "Settings of the driver") }
            for s in &d.settings {
                controls::hint(ui, &s.name);
                if s.value == HIDDEN { controls::value(ui, "It is in the plan, and not shown here"); } else if let Some(v) = controls::typed(ui, &s.name, &s.value, "", 0.0) { act = set(Field::Setting(s.name.clone()), v) }
            }
            // What it is plugged into, each a way to that port or outlet.
            for (title, kind, says) in [("Network", crate::wires::NETWORK, &d.plugged.network), ("Power", crate::wires::POWER, &d.plugged.power)] {
                if says.is_empty() { continue }
                controls::hint(ui, title);
                let at = look.ports.gear.iter().flat_map(|g| g.sockets.iter().map(move |s| (g, s))).find(|(_, s)| s.kind == kind && s.from && [&s.far.full, &s.to.full].contains(&&d.full));
                let t = egui::Button::new(egui::RichText::new(says).color(colors().accent_hover)).frame(false).wrap();
                if ui.add(t).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Show it under Ports and Outlets").clicked() { act = Some(at.map_or_else(|| Act::Port(d.full.clone(), String::new()), |(g, s)| Act::Port(g.full.clone(), s.name.clone()))) }
                ui.add_space(3.0);
            }
            if look.ports.gear.iter().any(|g| g.full == d.full && g.sockets.len() > 1) && controls::link(ui, if d.role == "power" { "Show its outlets" } else { "Show its ports" }).clicked() { act = Some(Act::Port(d.full.clone(), String::new())) }
            let ends: Vec<(Icon, String)> = look.joined.iter().filter(|j| !crate::wires::signal(&j.kind).plugged()).filter_map(|j| {
                let name = |full: &str| look.said(full);
                if j.from == d.full { Some((Icon::Right, format!("{} to {}{}", j.out, name(&j.to), if j.into.is_empty() { String::new() } else { format!(", {}", j.into) }))) }
                else if j.to == d.full { Some((Icon::Left, format!("{} from {}, {}", j.into, name(&j.from), j.out))) } else { None }
            }).collect();
            if !ends.is_empty() { controls::heading(ui, "Connections") }
            for (icon, t) in ends { ui.horizontal_top(|ui| { icon.show_with(ui, sizes().icon - 3.0, colors().faint); controls::value(ui, &t); }); }
        })));
        if close { self.device = None }
        act
    }
}
/// What the ops put in the place of a secret.
const HIDDEN: &str = "[hidden]";

/// A field of the plan itself.
pub fn change(plan: &mut Value, full: &str, f: &Field, v: &str) -> bool {
    let Some(d) = plan["devices"].as_array_mut().into_iter().flatten().find(|d| full == format!("{}/{}", d["room"].as_str().unwrap_or("").trim(), d["name"].as_str().unwrap_or("").trim())) else { return false };
    let v = v.trim();
    let text = |v: &str| if v.is_empty() { Value::Null } else { Value::from(v) };
    let (at, new) = match f {
        Field::Driver => ("driver", text(v)),
        Field::Address => ("address", text(v)),
        Field::Maker => ("maker", text(v)),
        Field::Model => ("model", text(v)),
        Field::Watts => ("watts", v.parse::<f64>().map_or(Value::Null, |n| if n.fract() == 0.0 { Value::from(n as i64) } else { Value::from(n) })),
        Field::Setting(s) => { d["settings"][s.as_str()] = Value::from(v); return true }
    };
    if new.is_null() { d.as_object_mut().map(|o| o.remove(at)); } else { d[at] = new }
    true
}
