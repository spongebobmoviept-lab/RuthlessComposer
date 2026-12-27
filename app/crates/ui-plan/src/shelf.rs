//! New things, put straight onto the drawing. Along its lower edge stands what there is to put down: click one, then click
//! where it goes, or drag it there. A small card asks for the rest, and most of it is known already: the room from the
//! place, the driver from the others of its kind, the output from the modules in the rack.
use crate::blueprint::Spot;
use crate::data::{Device, Look, many, called};
use area::Cx;
use egui::text::{CCursor, CCursorRange};
use egui::{Align2, CornerRadius, CursorIcon, FontId, Id, Key as Press, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use kit::drag::{self, Held};
use kit::theme::{colors, sizes, small};
use kit::{Icon, controls};
use std::collections::BTreeMap;

/// What is carried from the shelf: the number of a kind.
pub const NEW: &str = "place.new";
/// Whether the shelf is put away, from one day to the next.
const AWAY: &str = "plan.shelf.away";
const CELL: Vec2 = vec2(66.0, 45.0);

/// Something that can be put on a drawing. `is`: how the plan calls it. `drivers`: what Control4 itself has for it, the usual one first.
/// `plain`: it needs no driver.
pub struct Kind { pub is: &'static str, pub word: &'static str, icon: &'static str, pub names: &'static [&'static str], drivers: &'static [(&'static str, &'static str)], plain: bool }
const fn kind(is: &'static str, word: &'static str, icon: &'static str, names: &'static [&'static str], drivers: &'static [(&'static str, &'static str)], plain: bool) -> Kind { Kind { is, word, icon, names, drivers, plain } }
pub static KINDS: [Kind; 16] = [
    kind("light", "Light", "light", &["Cans", "Pendants", "Chandelier", "Sconces", "Lamps", "Under Cabinet", "Vanity", "Strip Light"], &[
        ("control4_lux_universal_dimmer.c4z", "Lux Universal Dimmer"), ("control4_lux_switch.c4z", "Lux Switch"), ("control4_lux_keypad_dimmer_switch.c4z", "Lux Keypad Dimmer Switch"),
        ("panel_dimmable_light.c4i", "Dimmed by a module in the rack"), ("panel_nondimmable_light.c4i", "Switched by a module in the rack")], false),
    kind("keypad", "Keypad", "keypad", &["Keypad"], &[("control4_lux_configurable_keypad.c4z", "Lux Configurable Keypad"), ("control4_lux_wired_keypad.c4z", "Lux Wired Keypad")], false),
    kind("touch screen", "Touch Screen", "touchscreen", &["Touch Screen"], &[
        ("uidevice_ts_t5_inwall8.c4i", "T5 8\" In-Wall Touch Screen"), ("uidevice_ts_t5_inwall11.c4i", "T5 11\" In-Wall Touch Screen"),
        ("uidevice_ts_t4_inwall8.c4i", "T4 8\" In-Wall Touch Screen"), ("uidevice_ts_t4_inwall10.c4i", "T4 10\" In-Wall Touch Screen")], false),
    kind("tv", "TV", "tv", &["TV"], &[], false),
    kind("speaker", "Speaker", "speaker", &["Speakers", "Subwoofer", "Soundbar"], &[], true),
    kind("shade", "Shade", "blinds", &["Shades", "Blinds", "Curtains"], &[], false),
    kind("thermostat", "Climate", "thermostat", &["Thermostat"], &[("control4_thermostat_c4therm.c4z", "Residential Thermostat V2")], false),
    kind("fan", "Fan", "fan", &["Fan"], &[("control4_lux_variable_speed_controller.c4z", "Lux Variable Speed Controller")], false),
    kind("camera", "Camera", "camera", &["Camera"], &[("Luma_IP_Camera_x20.c4z", "Luma IP Camera X20")], false),
    kind("lock", "Lock", "lock", &["Door Lock"], &[("yale-control4-3.c4z", "Yale Smart Locks")], false),
    kind("door station", "Doorbell", "doorstation", &["Door Station"], &[("control4_doorstation_ds2.c4z", "Control4 DS2 Door Station")], false),
    kind("sensor", "Sensor", "motion", &["Motion Sensor", "Door Contact", "Window Contact", "Water Sensor"], &[
        ("contactsingle_motionsensor_c4.c4i", "Motion Sensor"), ("contactsingle_doorcontactsensor_c4.c4i", "Door Contact"),
        ("contactsingle_windowcontactsensor_c4.c4i", "Window Contact"), ("contactsingle_watersensor_c4.c4i", "Water Sensor")], false),
    kind("garage door", "Garage", "garage", &["Garage Door"], &[("relaycontact_garagedoor_c4.c4i", "Garage Door")], false),
    kind("access point", "Wi-Fi", "wifi", &["Access Point"], &[], true),
    kind("rack", "Rack", "controller", &["Rack"], &[("control4_core5.c4i", "Control4 CORE 5"), ("control4_core3.c4i", "Control4 CORE 3"), ("control4_core1.c4i", "Control4 CORE 1")], true),
    kind("other", "Other", "device", &[], &[], false),
];
impl Kind {
    /// Other words dealers have for it.
    pub fn also(&self) -> &'static str {
        match self.is {
            "light" => "dimmer switch load lamp fixture", "keypad" => "button", "touch screen" => "touchscreen", "tv" => "television", "shade" => "roller drapes", "thermostat" => "thermostat heating hvac",
            "camera" => "cctv", "lock" => "deadbolt", "door station" => "intercom", "access point" => "ap", "rack" => "core controller", _ => "",
        }
    }
    pub fn icon(&self) -> Icon { Icon::named(self.icon) }
    /// "light", "TV".
    fn said(&self) -> &'static str { match self.is { "tv" => "TV", "other" => "device", s => s } }
}

/// A new device as it goes into the plan. `driver`: a file, `none`, or nothing while it is still to be chosen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Added { pub name: String, pub room: String, pub is: String, pub driver: String, /** The module it hangs on, and which of its outputs. */ pub on: Option<(String, usize)>, pub at: Vec<Spot> }
impl Added { pub fn full(&self) -> String { format!("{}/{}", self.room.trim(), self.name.trim()) } }

/// What is being put down right now.
struct Making {
    kind: usize, at: Vec<Spot>, name: String, room: String, driver: String, on: Option<(String, usize)>,
    /// A room that the plan does not have yet is typed.
    typed: bool,
    /// The name is written over at the first letter.
    focus: bool,
    /// It was dragged here: after it, nothing more of its kind.
    once: bool,
    /// The driver that was searched for this one: its file, and its name.
    own: Option<(String, String)>,
}
#[derive(Default)]
pub struct Shelf {
    tool: Option<usize>,
    making: Option<Making>,
    /// The driver that was taken last for a kind: the next one is made with the same.
    last: BTreeMap<usize, String>,
    room: String,
    /// Written, and not read back yet.
    fresh: Vec<(Device, Option<(String, usize)>)>,
    /// It was opened by hand where the drawing is low.
    open: bool,
}
/// What comes next in a list of choices when nothing of it fits.
const NEW_ROOM: &str = "Another room...";
pub const NONE: &str = "none";

impl Shelf {
    /// A kind is in the hand, or a card is open: a click on the drawing is for them.
    pub fn busy(&self) -> bool { self.tool.is_some() || self.making.is_some() }
    pub fn stop(&mut self) { (self.tool, self.making) = (None, None) }
    /// One step back: first the card, then the kind in the hand.
    pub fn back(&mut self) { if self.making.take().is_none_or(|m| m.once) { self.tool = None } }
    pub fn spots(&self) -> Option<(Icon, &[Spot])> { self.making.as_ref().map(|m| (KINDS[m.kind].icon(), &m.at[..])) }
    pub fn tool(&self) -> Option<usize> { self.tool }
    /// A device that is in the plan, though the page has not read it back yet.
    pub fn fresh(&self, full: &str) -> Option<&Device> { self.fresh.iter().map(|f| &f.0).find(|d| d.full == full) }
    /// What a click does next.
    pub fn says(&self) -> Option<String> {
        let k = &KINDS[self.tool?];
        Some(match &self.making {
            Some(m) if k.is == "light" => format!("{}. Click where the next one of this group is", many(m.at.len(), "lamp")),
            _ => format!("Click where the {} goes. Esc stops", k.said()),
        })
    }

    /// Something was put down at a place. `room`: the one that is marked there. `marked`: rooms are marked on this drawing, so a place outside of them is asked about.
    pub fn put(&mut self, k: usize, at: Spot, room: Option<&str>, marked: bool, once: bool, look: &Look) -> Option<Added> {
        if let Some(m) = &mut self.making && m.kind == k && KINDS[k].is == "light" && !once { m.at.push(at); m.focus = true; return None }
        // What is open is done with a click on the next place, when nothing is missing.
        let done = self.making.is_some().then(|| self.finish(look)).flatten();
        if self.making.is_some() { if let Some(m) = &mut self.making { m.at = vec![at]; if let Some(r) = room { m.room = r.into() } m.focus = true } return None }
        let room = room.map_or_else(|| if marked { String::new() } else { self.room.clone() }, str::to_string);
        let drivers = self.drivers(look, k);
        let driver = self.last.get(&k).filter(|f| drivers.iter().any(|d| d.0 == **f)).cloned().unwrap_or_else(|| drivers.first().map_or(String::new(), |d| d.0.clone()));
        let name = self.free_name(look, k, &room);
        let on = self.outputs(look, &driver).into_iter().next();
        self.tool = Some(k);
        self.making = Some(Making { kind: k, at: vec![at], name, room, driver, on, typed: false, focus: true, once, own: None });
        done
    }

    /// The card for something new in this room, without a place on a drawing. `own`: the driver that was searched for it, and its name.
    pub fn begin(&mut self, k: usize, room: &str, own: Option<(String, String)>, look: &Look) {
        self.making = None;
        self.room = room.into();
        self.put(k, [0.0, 0.0], (!room.is_empty()).then_some(room), true, true, look);
        self.tool = None;
        if let Some(m) = &mut self.making {
            m.at.clear();
            if let Some((file, name)) = own { m.driver = file.clone(); m.on = None; m.name = name.clone(); m.own = Some((file, name)) }
        }
    }
    /// One that needs no card: everything about it is known.
    pub fn quick(&mut self, look: &Look, room: &str, g: &crate::add::Guess) -> Added {
        let on = self.outputs(look, &g.driver).into_iter().next();
        let add = Added { name: g.name.clone(), room: room.trim().into(), is: KINDS[g.kind].is.into(), driver: g.driver.clone(), on, at: vec![] };
        self.remember(look, g.kind, &add);
        add
    }
    /// Written now and read back later: until then it is known here.
    fn remember(&mut self, look: &Look, k: usize, add: &Added) {
        let plain = add.driver == NONE;
        self.fresh.retain(|f| look.device(&f.0.full).is_none());
        self.fresh.push((Device { name: add.name.clone(), full: add.full(), icon: KINDS[k].icon.into(), driver: if plain { String::new() } else { add.driver.clone() }, plain, ..Default::default() }, add.on.clone()));
    }

    fn taken(&self, look: &Look, room: &str, name: &str) -> bool {
        let full = format!("{}/{}", room.trim(), name.trim());
        look.devices().any(|d| d.full.eq_ignore_ascii_case(&full)) || self.fresh.iter().any(|f| f.0.full.eq_ignore_ascii_case(&full))
    }
    /// This name, or with the next number when the room has it already.
    pub fn numbered(&self, look: &Look, room: &str, name: &str) -> String { if !self.taken(look, room, name) { return name.into() } (2..100).map(|i| format!("{name} {i}")).find(|n| !self.taken(look, room, n)).unwrap_or_default() }
    /// "Cans", or the next name of its kind that the room has not got yet, or "Keypad 2".
    pub fn free_name(&self, look: &Look, k: usize, room: &str) -> String {
        let names = KINDS[k].names;
        if let Some(n) = names.iter().find(|n| !self.taken(look, room, n)) { return n.to_string() }
        let Some(first) = names.first() else { return String::new() };
        (2..100).map(|i| format!("{first} {i}")).find(|n| !self.taken(look, room, n)).unwrap_or_default()
    }
    /// The drivers of this kind that the house uses already, the most used one first: file, name, how often.
    pub fn used(&self, look: &Look, k: usize) -> Vec<(String, String, usize)> {
        let kind = &KINDS[k];
        let mut used: Vec<(String, String, usize)> = vec![];
        for d in look.devices().chain(self.fresh.iter().map(|f| &f.0)).filter(|d| d.icon == kind.icon && !d.driver.is_empty() && (kind.is != "light" || !d.module)) {
            match used.iter_mut().find(|u| u.0 == d.driver) { Some(u) => u.2 += 1, None => used.push((d.driver.clone(), if d.what.is_empty() { d.driver.clone() } else { d.what.clone() }, 1)) }
        }
        used.sort_by_key(|u| std::cmp::Reverse(u.2));
        used
    }
    /// The drivers of the house that belong to no kind of the shelf, such as a receiver: file, name, what it is, how often.
    pub fn others(&self, look: &Look) -> Vec<(String, String, String, usize)> {
        let mut out: Vec<(String, String, String, usize)> = vec![];
        for d in look.devices().filter(|d| !d.driver.is_empty() && !KINDS.iter().any(|k| k.icon == d.icon && k.is != "other")) {
            match out.iter_mut().find(|u| u.0 == d.driver) { Some(u) => u.3 += 1, None => out.push((d.driver.clone(), if d.what.is_empty() { d.driver.clone() } else { d.what.clone() }, format!("{} {}", if d.icon == "device" { "" } else { &d.icon }, d.name), 1)) }
        }
        out
    }
    /// What it can be made with: first what the house has already, then what Control4 has.
    pub fn drivers(&self, look: &Look, k: usize) -> Vec<(String, String)> {
        let kind = &KINDS[k];
        let mut out: Vec<(String, String)> = self.used(look, k).into_iter().map(|u| (u.0, u.1)).collect();
        if kind.plain { out.insert(0, (NONE.into(), "Needs no driver".into())) }
        for (f, n) in kind.drivers { if !out.iter().any(|o| o.0.eq_ignore_ascii_case(f)) { out.push((f.to_string(), n.to_string())) } }
        out.push((String::new(), "Choose the driver later".into()));
        out
    }
    /// The outputs a light with this driver can hang on: the first free one of every module.
    fn outputs(&self, look: &Look, driver: &str) -> Vec<(String, usize)> {
        let given = |m: &str, n: usize| self.fresh.iter().any(|f| f.1.as_ref().is_some_and(|(a, b)| a == m && *b == n));
        look.modules.iter().filter(|m| m.fits.iter().any(|f| f.eq_ignore_ascii_case(driver))).filter_map(|m| Some((m.full.clone(), *m.free.iter().find(|n| !given(&m.full, **n))?))).collect()
    }
    /// What is still missing before it can go into the plan.
    fn missing(&self, look: &Look, m: &Making) -> Option<String> {
        let (name, room) = (m.name.trim(), m.room.trim());
        if name.is_empty() { return Some("It needs a name".into()) }
        if room.is_empty() { return Some("Which room is it in?".into()) }
        if [name, room].iter().any(|t| t.contains(['/', ':'])) { return Some("No / or : in a name".into()) }
        self.taken(look, room, name).then(|| format!("{} is in the plan already", called(room, name)))
    }
    fn finish(&mut self, look: &Look) -> Option<Added> {
        if self.making.as_ref().is_none_or(|m| self.missing(look, m).is_some()) { return None }
        let m = self.making.take()?;
        let kind = &KINDS[m.kind];
        if m.once { self.tool = None }
        self.last.insert(m.kind, m.driver.clone());
        self.room = m.room.trim().into();
        let add = Added { name: m.name.trim().into(), room: m.room.trim().into(), is: kind.is.into(), driver: m.driver, on: m.on, at: m.at };
        self.remember(look, m.kind, &add);
        Some(add)
    }

    fn away(cx: &Cx) -> bool { cx.settings.get(AWAY).and_then(area::Value::as_bool).unwrap_or(false) }
    /// One row, or two when the drawing is narrow: how many stand in one, and how many there are.
    fn rows(wide: f32) -> (usize, usize) {
        let per = (((wide - 60.0) / CELL.x) as usize).clamp(4, KINDS.len());
        let rows = KINDS.len().div_ceil(per);
        (KINDS.len().div_ceil(rows), rows)
    }
    /// How much of the drawing it covers.
    pub fn tall(&self, cx: &Cx, area: Vec2) -> f32 { if self.folded(cx, area) { 52.0 } else { Self::whole(area.x) } }
    fn whole(wide: f32) -> f32 { Self::rows(wide).1 as f32 * CELL.y + 28.0 }
    /// It would cover a third of the drawing, and with that the device that was just chosen.
    fn tight(area: Vec2) -> bool { Self::whole(area.x) > area.y * 0.3 }
    /// Only its button is there: it was put away, or the drawing is low and nobody opened it.
    fn folded(&self, cx: &Cx, area: Vec2) -> bool { Self::away(cx) || Self::tight(area) && !self.open && !self.busy() }

    /// The shelf itself.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, area: Rect) {
        let c = colors();
        if !Self::tight(area.size()) { self.open = false }
        if self.folded(cx, area.size()) {
            let r = Rect::from_center_size(area.center_bottom() - vec2(0.0, 28.0), vec2(154.0, 34.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("plan.shelf.away"));
            if controls::button_with(&mut ui, Icon::Add, "Put something new", controls::Tone::Primary, true, "").on_hover_text("Lights, keypads, TVs, speakers: straight onto the drawing").clicked() { self.open = true; if Self::away(cx) { cx.settings.set(AWAY, false) } }
            return;
        }
        let (per, rows) = Self::rows(area.width());
        let size = vec2(per as f32 * CELL.x + 8.0 + 24.0, rows as f32 * CELL.y + 8.0);
        let r = Rect::from_center_size(area.center_bottom() - vec2(0.0, 12.0 + size.y / 2.0), size);
        // Nothing of the drawing is touched through it.
        ui.interact(r, ui.scope_id().with("plan.shelf"), Sense::click_and_drag());
        let paint = ui.painter_at(area);
        paint.rect_filled(r.translate(vec2(0.0, 3.0)), CornerRadius::same(11), c.shade.gamma_multiply(0.5));
        paint.rect(r, CornerRadius::same(10), c.raised, Stroke::new(1.0, c.line_strong), StrokeKind::Outside);
        for (n, k) in KINDS.iter().enumerate() {
            let cell = Rect::from_min_size(r.min + vec2(4.0 + (n % per) as f32 * CELL.x, 4.0 + (n / per) as f32 * CELL.y), CELL).shrink(1.0);
            let resp = ui.interact(cell, ui.scope_id().with(("shelf", k.is)), Sense::click_and_drag());
            let on = self.tool == Some(n);
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("New {}", k.said())));
            if on || resp.hovered() { paint.rect_filled(cell, CornerRadius::same(7), if on { c.select } else { c.row_hover }); }
            if resp.has_focus() { paint.rect_stroke(cell, CornerRadius::same(7), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
            k.icon().paint(&paint, pos2(cell.center().x, cell.top() + 15.0), sizes().icon + 1.0, if on { c.select_text } else { k.icon().hue() });
            paint.text(pos2(cell.center().x, cell.bottom() - 9.5), Align2::CENTER_CENTER, k.word, FontId::new(10.5, small().family), if on { c.select_text } else { c.text });
            if resp.drag_started() { self.stop(); drag::lift(ui.ctx(), Held::new(NEW, vec![0], &format!("New {}", k.said()), k.icon()).with(n)) }
            if resp.clicked() { self.making = None; self.tool = if on { None } else { Some(n) } }
            resp.on_hover_text(format!("Click it and then click where the {} goes, or drag it there", k.said())).on_hover_cursor(CursorIcon::Grab);
        }
        let x = Rect::from_center_size(pos2(r.right() - 13.0, r.center().y), vec2(20.0, r.height() - 8.0));
        let resp = ui.interact(x, ui.scope_id().with("shelf.away"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Put this bar away"));
        if resp.hovered() { paint.rect_filled(x, CornerRadius::same(6), c.row_hover); }
        if resp.has_focus() { paint.rect_stroke(x, CornerRadius::same(6), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
        Icon::Collapse.paint(&paint, x.center(), 12.0, c.muted);
        if resp.on_hover_text("Put this bar away").clicked() {
            self.stop();
            // Where the drawing is low it is away by itself; that says nothing about other days.
            if Self::tight(area.size()) { self.open = false } else { cx.settings.set(AWAY, true) }
        }
    }

    /// The card. `beside`: the room, when it is marked: it stands right next to it. Without one it goes to the side that is
    /// farther from `at`, because the next lamp is seldom far from the last one.
    pub fn card(&mut self, ui: &mut Ui, area: Rect, beside: Option<Rect>, at: Pos2, look: &Look) -> Option<Added> {
        const WIDE: f32 = 272.0;
        self.making.as_ref()?;
        let top = area.top() + 44.0;
        let far = pos2(if at.x < area.center().x { area.right() - WIDE - 12.0 } else { area.left() + 12.0 }, top);
        let from = beside.map_or(far, |r| {
            let y = (at.y - 60.0).clamp(top, (area.bottom() - 380.0).max(top));
            if r.right() + WIDE + 24.0 < area.right() { pos2(r.right() + 12.0, y) } else if r.left() - WIDE - 24.0 > area.left() { pos2(r.left() - WIDE - 12.0, y) } else { far }
        });
        let mut drivers = self.making.as_ref().map(|m| self.drivers(look, m.kind)).unwrap_or_default();
        if let Some(o) = self.making.as_ref().and_then(|m| m.own.clone()) && !drivers.iter().any(|d| d.0.eq_ignore_ascii_case(&o.0)) { drivers.insert(0, o) }
        let outs = self.making.as_ref().map(|m| self.outputs(look, &m.driver)).unwrap_or_default();
        let wrong = self.making.as_ref().and_then(|m| self.missing(look, m));
        let rooms: Vec<String> = look.floors.iter().flat_map(|f| &f.rooms).filter(|r| !r.missing).map(|r| r.name.clone()).collect();
        let names: Vec<&str> = self.making.as_ref().map(|m| KINDS[m.kind].names.iter().copied().filter(|n| !self.taken(look, &m.room, n)).collect()).unwrap_or_default();
        let (mut yes, mut no) = (false, false);
        let mut moved = false;
        let m = self.making.as_mut()?;
        let kind = &KINDS[m.kind];
        egui::Area::new(Id::unique("plan.new")).order(egui::Order::Middle).constrain_to(area.shrink(6.0)).fixed_pos(from).show(ui.ctx(), |ui| {
            let c = colors();
            egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line_strong)).corner_radius(CornerRadius::same(10)).shadow(ui.style().visuals.popup_shadow).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(WIDE - 24.0);
                ui.horizontal(|ui| {
                    kind.icon().show(ui);
                    ui.label(egui::RichText::new(format!("New {}", kind.said())).font(kit::theme::body_medium()).color(c.strong));
                    if kind.is == "light" && !m.at.is_empty() { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(many(m.at.len(), "lamp")).color(c.muted))); }
                });
                ui.add_space(5.0);
                controls::hint(ui, "Name");
                let r = controls::named(controls::field(ui, &mut m.name, "Name", 0.0), "Name of the new device");
                if std::mem::take(&mut m.focus) {
                    r.request_focus();
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                        st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(m.name.chars().count()))));
                        st.store(ui.ctx(), r.id);
                    }
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Press::Enter)) { yes = true }
                if names.len() > 1 {
                    ui.add_space(4.0);
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    ui.horizontal_wrapped(|ui| for n in &names {
                        if controls::chip(ui, n, m.name == *n).clicked() {
                            m.name = n.to_string();
                            // A door contact is made with the driver of a door contact.
                            if let Some(d) = kind.drivers.iter().find(|d| d.1 == *n) { m.driver = d.0.into(); moved = true }
                        }
                    });
                }
                ui.add_space(6.0);
                controls::hint(ui, "Room");
                if m.typed || rooms.is_empty() {
                    ui.horizontal(|ui| {
                        controls::named(controls::field(ui, &mut m.room, "Name of the room", if rooms.is_empty() { 0.0 } else { WIDE - 24.0 - 34.0 }), "Name of the new room");
                        if !rooms.is_empty() && controls::icon_button(ui, Icon::Close, "Choose one of the rooms").clicked() { m.typed = false; m.room.clear() }
                    });
                } else {
                    let mut now = rooms.iter().position(|r| r.eq_ignore_ascii_case(&m.room)).unwrap_or(usize::MAX);
                    let mut all: Vec<(usize, &str)> = rooms.iter().enumerate().map(|(i, r)| (i, r.as_str())).collect();
                    all.push((rooms.len(), NEW_ROOM));
                    if now == usize::MAX { all.insert(0, (usize::MAX, "Choose the room")) }
                    if controls::choice(ui, "Room of the new device", &mut now, &all, 0.0) { if now == rooms.len() { m.typed = true; m.room.clear() } else if let Some(r) = rooms.get(now) { m.room = r.clone(); m.typed = false } }
                }
                ui.add_space(6.0);
                controls::hint(ui, "Driver");
                let all: Vec<(String, &str)> = drivers.iter().map(|d| (d.0.clone(), d.1.as_str())).collect();
                moved |= controls::choice(ui, "Driver of the new device", &mut m.driver, &all, 0.0);
                if m.driver.starts_with("panel_") || !outs.is_empty() {
                    ui.add_space(6.0);
                    controls::hint(ui, "Hangs on");
                    if outs.is_empty() { controls::value(ui, "No output is free on a module. It goes in without one"); } else {
                        let text: Vec<String> = outs.iter().map(|(d, n)| format!("{}, output {n}", d.split_once('/').map_or(d.as_str(), |x| x.1))).collect();
                        let mut all: Vec<(Option<(String, usize)>, &str)> = outs.iter().zip(&text).map(|(o, t)| (Some(o.clone()), t.as_str())).collect();
                        all.push((None, "Choose it later"));
                        controls::choice(ui, "Output of the new light", &mut m.on, &all, 0.0);
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if controls::button_with(ui, Icon::Check, "Add", controls::Tone::Primary, wrong.is_none(), wrong.as_deref().unwrap_or("")).clicked() { yes = true }
                    if controls::button_with(ui, Icon::None, "Cancel", controls::Tone::Quiet, true, "").clicked() { no = true }
                });
                if let Some(w) = &wrong { ui.add_space(4.0); controls::hint(ui, w); }
            });
        });
        // Another driver may hang on another module, or on none.
        if moved { let d = m.driver.clone(); let on = self.outputs(look, &d).into_iter().next(); if let Some(m) = &mut self.making { m.on = on } }
        if no { self.back(); return None }
        if !yes { return None }
        let done = self.finish(look);
        if done.is_none() && let Some(m) = &mut self.making { m.focus = true }
        done
    }
}
