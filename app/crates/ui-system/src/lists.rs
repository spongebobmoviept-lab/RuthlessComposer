//! What a device keeps as a list: the lights of a load group, the zones of an alarm panel, the
//! touch screens that show a partition, and the week of a thermostat.
use crate::data::*;
use crate::detail::text;
use crate::detail::{Edit, Want};
use area::{Cx, Value, json};
use egui::Ui;
use kit::{Column, Icon, Table, Tone, controls, menu, states};

#[derive(Default)]
pub struct Lists { group: Table, zones: Table, screens: Table, day: i64 }

/// A field that says what was typed when it is left, if that is something new. Escape takes it back.
pub fn typed(ui: &mut Ui, name: &str, now: &str, size: egui::Vec2) -> Option<String> {
    let id = ui.scope_id().with(("typed", name));
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.to_string());
    let r = controls::named(ui.add_sized(size, egui::TextEdit::singleline(&mut t).margin(egui::Margin::symmetric(8, 1)).align(egui::Align2::LEFT_CENTER).desired_width(size.x - 16.0)), name);
    if r.has_focus() { ui.data_mut(|d| { d.insert_temp(id, t.clone()); }); }
    if !r.lost_focus() { return None }
    ui.data_mut(|d| d.remove::<String>(id));
    let t = t.trim();
    (t != now && !ui.input(|i| i.key_pressed(egui::Key::Escape))).then(|| t.to_string())
}
/// The same with several lines: Enter starts a new one.
pub fn typed_lines(ui: &mut Ui, name: &str, now: &str, size: egui::Vec2) -> Option<String> {
    let id = ui.scope_id().with(("typed", name));
    let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| now.to_string());
    let r = controls::named(egui::ScrollArea::vertical().id_salt(name).max_height(size.y + 2.0).max_width(size.x).auto_shrink([false, true]).show(ui, |ui| ui.add(egui::TextEdit::multiline(&mut t).desired_rows(1).margin(egui::Margin::symmetric(8, 4)).desired_width(size.x - 16.0).min_size(size - egui::vec2(0.0, 8.0)))).inner, name);
    if r.has_focus() { ui.data_mut(|d| { d.insert_temp(id, t.clone()); }); }
    if !r.lost_focus() { return None }
    ui.data_mut(|d| d.remove::<String>(id));
    let t = t.trim_end();
    (t != now && !ui.input(|i| i.key_pressed(egui::Key::Escape))).then(|| t.to_string())
}
/// How many there are, at the right end of a toolbar, with a search in front of it.
fn end(ui: &mut Ui, n: usize, one: &str, many: &str, find: Option<(&mut String, &str)>) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        controls::hint(ui, &format!("{n} {}", if n == 1 { one } else { many }));
        if let Some((text, hint)) = find { controls::search(ui, text, hint, 0.0); }
    });
}
const DAYS: [(&str, &str); 7] = [("Sunday", "Sun"), ("Monday", "Mon"), ("Tuesday", "Tue"), ("Wednesday", "Wed"), ("Thursday", "Thu"), ("Friday", "Fri"), ("Saturday", "Sat")];
/// "18:05" as people in the house read it.
pub fn clock(time: &str, whole_day: bool) -> String {
    let Some((h, m)) = time.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m))).filter(|_| !whole_day) else { return time.into() };
    format!("{}:{m} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}
/// The entries of the other days that have to change so that they are like this one.
pub fn alike(week: &[Entrance], day: i64, to: &[i64]) -> Vec<Value> {
    let like = |e: &Entrance| (e.time.clone(), e.on, e.heat, e.cool);
    let from: Vec<&Entrance> = week.iter().filter(|e| e.day == day).collect();
    week.iter().filter(|e| e.day != day && to.contains(&e.day)).filter_map(|e| { let f = from.iter().find(|f| f.entry == e.entry)?; (like(f) != like(e)).then(|| json!({ "day": e.day, "entry": e.entry, "time": f.time, "on": f.on, "heat": f.heat, "cool": f.cool })) }).collect()
}

/// A thermostat has its own clock and its own degrees. When they are not those of the house: that, and one click to change them.
pub fn unlike(ui: &mut Ui, cx: &Cx, item: &Item, off: bool) -> Option<Want> {
    let mine = |end: &str| item.setup.iter().find(|s| s.key.ends_with(end)).map(|s| (s.key.clone(), text(&s.value)));
    let (hours, scale) = (mine(".time_mode"), mine(".scale"));
    if hours.is_none() && scale.is_none() { return None }
    let p = cx.ops.read::<Project>("system", "project", json!({})).value?;
    let mut want = None;
    let house = p.data.get("use_24hour_clock").map(text).filter(|v| !v.is_empty()).map(|v| if v.eq_ignore_ascii_case("true") || v == "1" { "HOUR_24" } else { "HOUR_12" });
    let words = |v: &str| match v { "HOUR_24" => "24-hour times", "HOUR_12" => "12-hour times", "CELSIUS" => "Celsius", _ => "Fahrenheit" };
    for (it, should) in [(hours, house.map(String::from)), (scale, p.data.get("scale").map(text).filter(|v| !v.is_empty()))] {
        let (Some((key, now)), Some(should)) = (it, should) else { continue };
        if now.is_empty() || now.eq_ignore_ascii_case(&should) { continue }
        let should = should.to_uppercase();
        ui.horizontal_wrapped(|ui| {
            Icon::Warning.show(ui);
            ui.label(format!("This thermostat shows {}, the project says {}.", words(&now.to_uppercase()), words(&should)));
            if controls::button_with(ui, Icon::None, &format!("Set it to {}", words(&should)), Tone::Quiet, !off, crate::LOOK_ONLY).clicked() { want = Some(Want::Edit(Edit { op: "set_setup", key: key.clone(), label: format!("{} of {}", if key.ends_with("scale") { "Scale" } else { "Time Format" }, item.name), args: json!({ "id": item.id, "key": key, "value": should }) })) }
        });
    }
    want
}

impl Lists {
    pub fn group(&mut self, ui: &mut Ui, item: &Item, all: &[Lamp], look: bool) -> Option<Want> {
        const COLS: &[Column] = &[Column::new("name", "Light", 240.0).grow(), Column::new("room", "Room", 220.0)];
        let mut want = None;
        let without = |gone: &[i64]| { let left: Vec<i64> = all.iter().map(|l| l.id).filter(|id| !gone.contains(id)).collect(); Some(Want::Do("set_group", json!({ "id": item.id, "lights": left }), if gone.len() == 1 { "Removed from the group".into() } else { format!("{} lights removed from the group", gone.len()) })) };
        let sel: Vec<i64> = all.iter().map(|l| l.id).filter(|id| self.group.selected.contains(id)).collect();
        controls::toolbar(ui, |ui| {
            if controls::button_with(ui, Icon::Edit, "Choose lights...", Tone::Normal, !look, crate::LOOK_ONLY).clicked() { want = Some(Want::Group) }
            if controls::button_with(ui, Icon::Delete, "Remove from Group", Tone::Quiet, !look && !sel.is_empty(), if look { crate::LOOK_ONLY } else { "Select a light first" }).on_hover_text("Only out of the group: the light itself stays").clicked() { want = without(&sel) }
            end(ui, all.len(), "light", "lights", None);
        });
        let out = self.group.view(COLS, all.len(), |r| all[r].id).empty("This group works no lights yet")
            .text(|r, c| if c == 0 { all[r].name.as_str().into() } else { all[r].room.as_deref().unwrap_or("").into() })
            .icon(|_| (Icon::Light, None)).show(ui);
        if let Some(id) = out.activated { want = Some(Want::Control(id)) }
        out.menu(|ui, id| {
            if menu::item(ui, Icon::Jump, "Go to the light", "").clicked() { want = Some(Want::Open(id)) }
            if menu::item_with(ui, Icon::Delete, "Remove from Group", "", None, if look { crate::LOOK_ONLY } else { "" }).clicked() { want = without(&[id]) }
        });
        want
    }

    pub fn zones(&mut self, ui: &mut Ui, cx: &Cx, item: &Item, busy: &impl Fn(&str) -> bool) -> Option<Want> {
        const COLS: &[Column] = &[Column::new("zone", "Zone Number", 96.0).right(), Column::new("name", "Zone Name", 150.0).grow(), Column::new("type", "Zone Type", 150.0), Column::new("chime", "Chime", 62.0), Column::new("hidden", "Hidden", 66.0), Column::new("controllable", "Can Control", 92.0), Column::new("pulse", "Pulse", 58.0), Column::new("open", "Now", 66.0)];
        let (all, mut want) = (&item.zones, None);
        controls::toolbar(ui, |ui| {
            // Open and closed change by themselves; this list does not. So it says how old it is.
            let read = cx.ops.read::<Item>("system", "item", json!({ "id": item.id }));
            if controls::icon_button(ui, Icon::Refresh, "Read the zones again").clicked() { cx.ops.refresh("system/item") }
            if let Some(age) = read.age() { controls::hint(ui, &if age.as_secs() < 5 { "Open and closed: as they are now.".to_string() } else { format!("Open and closed: as they were {} ago.", kit::when::lasts(age.as_secs_f64())) }); ui.ctx().request_repaint_after(std::time::Duration::from_secs(5)) }
            controls::hint(ui, "Hidden: not on touch screens and phones. Can Control: it can be opened and closed from there.");
            end(ui, all.len(), "zone", "zones", Some((&mut self.zones.filter, "Filter the zones")));
        });
        let kinds: Vec<(i64, &str)> = item.zone_types.iter().map(|k| (k.value, k.label.as_str())).collect();
        let kind = |z: &ZoneRow| kinds.iter().find(|k| k.0 == z.kind).map_or("", |k| k.1);
        let set = |z: &ZoneRow, field: &str, value: Value| Some(Want::Edit(Edit { op: "set_zone", key: format!("zone.{}.{field}", z.zone), label: format!("Zone {}", z.name), args: json!({ "id": item.id, "zone": z.zone, "field": field, "value": value }) }));
        self.zones.view(COLS, all.len(), |r| all[r].zone).empty("The panel has no zones yet. It tells them itself when it is connected.").single()
            .text(|r, c| { let z = &all[r]; match c { 0 => z.zone.to_string().into(), 1 => z.name.as_str().into(), 2 => kind(z).into(), 7 => if z.open { "Open" } else { "Closed" }.into(), c => if [z.chime, z.hidden, z.controllable, z.pulse][c - 3] { "On" } else { "" }.into() } })
            .cell(|ui, r, c| {
                let z = &all[r];
                let name = if z.name.is_empty() { format!("zone {}", z.zone) } else { z.name.clone() };
                let field = COLS[c].key;
                if busy(&format!("zone.{}.{field}", z.zone)) { ui.disable() }
                // A little lower than the row, so that the lines do not touch.
                let size = ui.available_size() - egui::vec2(0.0, 4.0);
                ui.spacing_mut().interact_size.y = size.y;
                ui.spacing_mut().button_padding.y = 0.0;
                match c {
                    1 => { if let Some(t) = typed(ui, &format!("Name of {name}"), &z.name, size) { want = set(z, field, json!(t)) } }
                    2 => { let mut v = z.kind; if controls::choice(ui, &format!("Zone Type of {name}"), &mut v, &kinds, size.x) { want = set(z, field, json!(v)) } }
                    3..=6 => { let mut on = [z.chime, z.hidden, z.controllable, z.pulse][c - 3]; if controls::switch_named(ui, &mut on, "", &format!("{name}: {}", COLS[c].title.to_lowercase())).changed() { want = set(z, field, json!(on)) } }
                    _ => return false,
                }
                true
            }).show(ui);
        want
    }

    /// The touch screens that show an alarm partition, and the chimes they play.
    pub fn screens(&mut self, ui: &mut Ui, item: &Item, all: &[ScreenRow], busy: &impl Fn(&str) -> bool) -> Option<Want> {
        const COLS: &[Column] = &[Column::new("name", "Touch screen", 220.0).grow(), Column::new("room", "Room", 180.0), Column::new("panel", "Shows it", 90.0), Column::new("entry_chime", "Entry and exit chime", 160.0), Column::new("chime", "Zone chime", 110.0)];
        let mut want = None;
        controls::toolbar(ui, |ui| { controls::hint(ui, "Which touch screens show this partition when something happens, and what they play."); end(ui, all.len(), "touch screen", "touch screens", None) });
        let out = self.screens.view(COLS, all.len(), |r| all[r].id).empty("There is no T4 or T5 touch screen in this project").single()
            .text(|r, c| { let s = &all[r]; match c { 0 => s.name.as_str().into(), 1 => s.room.as_deref().unwrap_or("").into(), c => if [s.panel, s.entry_chime, s.chime][c - 2] { "On" } else { "" }.into() } })
            .icon(|_| (Icon::Touchscreen, None))
            .cell(|ui, r, c| {
                if c < 2 { return false }
                let (s, field) = (&all[r], COLS[c].key);
                let key = format!("screen.{}.{field}", s.id);
                if busy(&key) { ui.disable() }
                let mut on = [s.panel, s.entry_chime, s.chime][c - 2];
                if controls::switch_named(ui, &mut on, "", &format!("{}: {}", s.name, COLS[c].title.to_lowercase())).changed() { want = Some(Want::Edit(Edit { op: "set_panel_screen", key, label: s.name.clone(), args: json!({ "id": item.id, "screen": s.id, "field": field, "value": on }) })) }
                true
            }).show(ui);
        if let Some(id) = out.activated { want = Some(Want::Open(id)) }
        want
    }

    /// One day of a thermostat at a time; what is right for one goes to the others with one click.
    pub fn week(&mut self, ui: &mut Ui, cx: &Cx, item: &Item, week: &Week, busy: bool, look: bool) -> Option<Want> {
        let mut want = None;
        let day = DAYS[self.day.clamp(0, 6) as usize].0;
        let send = |changes: Vec<Value>, label: String| Some(Want::Edit(Edit { op: "set_schedule", key: "week".into(), label, args: json!({ "id": item.id, "changes": changes }) }));
        controls::toolbar(ui, |ui| {
            let all: Vec<(i64, &str)> = DAYS.iter().enumerate().map(|(i, d)| (i as i64, d.1)).collect();
            controls::segments(ui, &mut self.day, &all);
            if busy { states::busy(ui) }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add_enabled_ui(!busy && !look, |ui| menu::button(ui, Icon::Copy, "Copy this day to", |ui| for (name, to) in [("Monday to Friday", &[1, 2, 3, 4, 5][..]), ("Saturday and Sunday", &[0, 6]), ("Every day", &[0, 1, 2, 3, 4, 5, 6])] {
                let changes = alike(&week.entries, self.day, to);
                if menu::item_with(ui, Icon::None, name, "", None, if changes.is_empty() { "They are the same already" } else { "" }).clicked() { want = send(changes, format!("{day} for {name}")) }
            })));
        });
        let whole_day = item.setup.iter().any(|s| s.key.ends_with(".time_mode") && s.value == "HOUR_24");
        let unit = if week.unit == "C" { "°C" } else { "°F" };
        let size = |w: f32| egui::vec2(w, kit::sizes().control);
        kit::scroll(ui, "week", |ui| controls::padded(ui, |ui| {
            if let Some(w) = unlike(ui, cx, item, busy || look) { want = Some(w) }
            ui.add_enabled_ui(!busy && !look, |ui| for e in week.entries.iter().filter(|e| e.day == self.day) { ui.push_id((e.day, e.entry), |ui| ui.horizontal(|ui| {
                let set = |field: &str, value: Value| send(vec![json!({ "day": e.day, "entry": e.entry, field: value })], format!("{} on {day}", e.name));
                let mut on = e.on;
                // All names equally wide, so that the fields stand below each other.
                ui.allocate_ui_with_layout(size(170.0), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.set_min_width(170.0); if controls::switch(ui, &mut on, &e.name).changed() { want = set("on", json!(on)) } });
                ui.add_enabled_ui(e.on, |ui| {
                    controls::hint(ui, "at");
                    if let Some(t) = typed(ui, &format!("{} at", e.name), &clock(&e.time, whole_day), size(88.0)) { want = set("time", json!(t)) }
                    for (field, label, now) in [("heat", "heat to", e.heat), ("cool", "cool to", e.cool)] {
                        ui.add_space(8.0);
                        controls::hint(ui, label);
                        if let Some(t) = typed(ui, &format!("{} {label}", e.name), &now.to_string(), size(58.0)) { want = set(field, t.parse::<f64>().map_or(json!(t), |n| json!(n))) }
                        controls::hint(ui, unit);
                    }
                });
            })); });
            ui.add_space(6.0);
            controls::hint(ui, "At each time the thermostat goes to these temperatures and keeps them until the next one. What is off is skipped.");
        }));
        want
    }
}
