//! Everything that is engraved in the house on one page, worked like a spreadsheet: type from one
//! button to the next, paste a column, give many devices the same finish and size.
use crate::data::*;
use crate::detail::Want;
use crate::dialogs::count;
use area::{Cx, Value, json};
use egui::{Event, Id, Key, Margin, Modifiers, RichText, ScrollArea, TextEdit, Ui, vec2};
use kit::{Icon, colors, controls, sizes, states};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// A text: the device, and the button or the device itself.
type Spot = (i64, Option<i64>);
/// The label of the changes of texts.
pub const TEXTS: &str = "Engraving";
const STYLE: [(&str, &str, &str); 3] = [("FINISH", "Button Finish", "Several finishes"), ("TEXT_SIZE", "Engraving Size", "Several sizes"), ("ENGRAVING_ALIGNMENT", "Engraving Alignment", "Several alignments")];

#[derive(Default)]
pub struct Plates { /** Nothing can be changed: the system is marked look only. */ look: bool,
    find: String,
    only: Only,
    ticked: BTreeSet<i64>,
    /// What was typed, until the controller says the same.
    typed: HashMap<Spot, String>,
    /// What is on its way to the controller, so nothing is sent twice.
    sent: HashMap<Spot, String>,
    seen: Option<Arc<Engraved>>,
    /// The text with the cursor, and the one it goes to next.
    at: Option<Spot>,
    go: Option<Spot>,
    /// The order file is being looked at, and the question where it goes.
    ordering: bool,
    save: Option<kit::Files<String>>,
}
/// Which texts are listed.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Only { #[default] All, Blank, Wrong }
enum Line<'a> { Device(&'a Plate), Text(&'a Plate, &'a Mark) }

/// A column that was copied from a spreadsheet, line by line. Of a whole table the last column counts.
fn column(text: &str) -> Vec<String> { text.trim_end_matches(['\r', '\n']).lines().map(|l| l.rsplit('\t').next().unwrap_or("").trim().trim_matches('"').to_string()).collect() }

/// The upper and the lower line of a text. The project keeps them as one, with a | between them.
pub fn halves(text: &str) -> (String, String) { text.split_once(" | ").or_else(|| text.split_once('|')).map_or_else(|| (text.to_string(), String::new()), |(a, b)| (a.to_string(), b.to_string())) }
/// The same as one text again. Nothing is trimmed: somebody may be typing a space.
pub fn whole(upper: &str, lower: &str) -> String { if lower.is_empty() { upper.to_string() } else { format!("{upper} | {lower}") } }
/// What is wrong with a text, while it is typed.
pub fn wrong(text: &str, size: &str, takes: &str) -> Option<String> { if text.trim().is_empty() { return None } c4_area_system::engraving_problem(text, size, takes) }
pub fn mark(ui: &mut Ui, why: &str) { let c = colors(); Icon::Warning.show_with(ui, 15.0, c.warn); ui.add(egui::Label::new(RichText::new(why).font(kit::theme::small()).color(c.warn)).truncate()); }
/// Its name could stand on it: not on Down / Up, and "Rocker Top Button" is no text for a rocker.
pub fn can_stand(name: &str, takes: &str) -> bool { !name.is_empty() && takes != "icon" && !name.starts_with("Rocker ") && c4_area_system::engraving_problem(name, "", "line").is_none() }
/// The one command that engraves names, on a keypad and here. It never writes over a text.
pub const FILL: &str = "Fill empty engravings with the names";
pub const FILL_HELP: &str = "Composer calls this Copy Name to Engraving. Text that is already there stays.";
pub const FULL: &str = "Every button has an engraving";

impl Plates {
    pub fn reset(&mut self) { self.ticked.clear(); self.typed.clear(); self.sent.clear(); (self.at, self.go) = (None, None) }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, saving: bool) -> Option<Want> {
        let reply = cx.ops.read::<Engraved>("system", "engraving", if item.kind == "project" { json!({}) } else { json!({ "id": item.id }) });
        let late = reply.busy;
        let all = reply.show(ui, cx.ops, "Reading what is engraved...")?;
        if all.devices.is_empty() {
            let why = match all.keypads { 0 => "There is no keypad here.".to_string(), 1 => "The keypad here cannot be engraved. Its driver has no engraving.".into(), n => format!("The {n} keypads here cannot be engraved. Their drivers have no engraving.") };
            states::empty(ui, Icon::Keypad, "Nothing is engraved here", &why);
            return None
        }
        if !late && !saving && !self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, &all)) {
            // What was typed stands there now, or was refused. The one being typed stays.
            let (at, there) = (self.at, |k: &Spot| all.devices.iter().find(|d| d.id == k.0)?.texts.iter().find(|m| m.button == k.1).map(|m| m.text.as_str()));
            self.typed.retain(|k, t| Some(*k) == at && there(k).is_some_and(|now| now != t));
            self.ticked.retain(|id| all.devices.iter().any(|d| d.id == *id));
            self.sent.clear();
            self.seen = Some(all.clone());
        }
        self.look = crate::look_only(cx);
        if self.look { controls::padded(ui, |ui| kit::states::note(ui, Icon::Lock, crate::LOOK_ONLY)) }
        let mut want = None;
        let low = self.find.to_lowercase();
        let left = |m: &Mark| match self.only { Only::All => true, Only::Blank => m.text.is_empty(), Only::Wrong => m.problem.is_some() };
        let hit = |d: &Plate, m: &Mark| low.split_whitespace().all(|w| format!("{} {} {} {}", d.name, d.room.as_deref().unwrap_or(""), m.name, m.text).to_lowercase().contains(w));
        let mut lines = vec![];
        for d in &all.devices {
            let texts: Vec<&Mark> = d.texts.iter().filter(|m| left(m) && hit(d, m)).collect();
            if texts.is_empty() && (self.only != Only::All || !hit(d, &Mark::default())) { continue }
            lines.push(Line::Device(d));
            lines.extend(texts.into_iter().map(|m| Line::Text(d, m)));
        }
        self.bars(ui, cx, &all, &lines, &mut want);
        if self.ordering { self.order(ui, cx, item) }
        if let Some((xml, paths)) = kit::Files::show(&mut self.save, ui.ctx()) && let Some(p) = paths.first() {
            match std::fs::write(p, xml) { Ok(()) => cx.ok(format!("Saved {}", p.display())), Err(e) => cx.error(&area::AreaError::new(500, "file", format!("{} could not be written: {e}", p.display()))) }
        }
        if lines.is_empty() { states::empty(ui, Icon::Search, "No text matches", ""); return want }
        self.list(ui, cx, &all, &lines, &mut want);
        want
    }

    /// What is ordered from Control4, and the file for it. It is the one that Composer makes.
    fn order(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) {
        let r = cx.ops.read::<Value>("system", "engraving_order", if item.kind == "project" { json!({}) } else { json!({ "id": item.id }) });
        let (mut save, mut shut) = (false, false);
        let there = r.value.as_ref().filter(|v| v["keypads"].as_i64().unwrap_or(0) > 0);
        let open = kit::dialog::show(ui.ctx(), "Order engraved keys", 520.0, |ui| {
            match (&r.value, &r.error) {
                (_, Some(e)) => { states::note(ui, Icon::Warning, &e.message); return }
                (None, _) => return states::busy(ui),
                (Some(v), _) if there.is_none() => { let _ = v; states::note(ui, Icon::Info, "Nothing here has keys that Control4 engraves."); return }
                _ => {}
            }
            let v = r.value.as_ref().map(|v| (**v).clone()).unwrap_or_default();
            controls::hint(ui, "Control4 engraves the keys from this file. Send it with the order. It is the same file that Composer saves.");
            ui.add_space(4.0);
            for m in v["mixed"].as_array().into_iter().flatten() {
                let used: Vec<&str> = m["used"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                states::note(ui, Icon::Warning, &format!("{} are not the same everywhere: {}. Is that meant?", m["what"].as_str().unwrap_or(""), used.join(", ")));
            }
            controls::heading(ui, &count(v["keypads"].as_i64().unwrap_or(0) as usize, "device in the order", "devices in the order"));
            let rows: Vec<(String, String)> = v["order"].as_array().into_iter().flatten().map(|o| (o["sku"].as_str().unwrap_or("").to_string(), o["count"].to_string())).collect();
            for (sku, n) in rows { controls::row(ui, &sku, |ui| { ui.label(n); }) }
        }, |ui| {
            save = controls::button_with(ui, Icon::Save, "Save...", controls::Tone::Primary, there.is_some(), "There is nothing to order").clicked();
            shut = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if save && let Some(v) = there { self.save = Some(kit::Files::save("Save the engraving order", v["file"].as_str().unwrap_or("Engraving Order.xml"), v["xml"].as_str().unwrap_or("").to_string()).kind("Engraving order", &["xml"])) }
        if save || shut || !open { self.ordering = false }
    }

    fn bars(&mut self, ui: &mut Ui, cx: &mut Cx, all: &Engraved, lines: &[Line], want: &mut Option<Want>) {
        let shown: Vec<&Plate> = lines.iter().filter_map(|l| if let Line::Device(d) = l { Some(*d) } else { None }).collect();
        controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if controls::button(ui, Icon::Copy, "Copy as a table").on_hover_text("For a spreadsheet or the engraver. A column of texts can be pasted back: click the first text and paste.").clicked() {
                let mut t = String::from("Room\tDevice\tButton Finish\tEngraving Size\tEngraving Alignment\tButton\tEngraving\n");
                for d in &shown { for m in &d.texts { t += &[d.room.as_deref().unwrap_or(""), &d.name, d.is(all, "FINISH"), d.is(all, "TEXT_SIZE"), d.is(all, "ENGRAVING_ALIGNMENT"), &m.name, &m.text].map(|c| c.replace(['\t', '\n'], " ")).join("\t"); t.push('\n') } }
                ui.ctx().copy_text(t);
                cx.ok(format!("Copied the texts of {}. Paste them into a spreadsheet", count(shown.len(), "device", "devices")));
            }
            if controls::button(ui, Icon::Export, "Order...").on_hover_text("The file that orders these keys from Control4, as Composer makes it").clicked() { cx.ops.refresh("system/engraving_order"); self.ordering = true }
            let wrong = all.devices.iter().flat_map(|d| &d.texts).filter(|m| m.problem.is_some()).count();
            let all_wrong = format!("To look at ({wrong})");
            controls::choice(ui, "Show", &mut self.only, &[(Only::All, "All texts"), (Only::Blank, "Without a text"), (Only::Wrong, &all_wrong)], 130.0);
            controls::search(ui, &mut self.find, "Find a device or a text", 0.0);
        }); });
        // On a narrow page what can be done with the ticked ones stands below their settings.
        let narrow = ui.available_width() < 800.0;
        let ways = |ui: &mut Ui, ticked: &BTreeSet<i64>, want: &mut Option<Want>| {
            if controls::button(ui, Icon::None, "Defaults...").on_hover_text("Gives them the finish, the text size and the colors that are set for the project").clicked() { *want = Some(Want::Defaults(ticked.clone())) }
            let blank: Vec<Value> = all.devices.iter().filter(|d| ticked.contains(&d.id)).flat_map(|d| d.texts.iter().filter(|m| m.plain && m.text.is_empty() && can_stand(&m.name, &m.takes)).map(|m| json!({ "id": d.id, "button": m.button, "text": m.name }))).collect();
            if controls::button_with(ui, Icon::None, FILL, controls::Tone::Normal, !blank.is_empty(), FULL).on_hover_text(FILL_HELP).clicked() { *want = Some(Want::Many("set_engraving", json!({ "texts": blank }), TEXTS.into())) }
        };
        controls::toolbar(ui, |ui| {
            let mut every = !shown.is_empty() && shown.iter().all(|d| self.ticked.contains(&d.id));
            if controls::named(ui.add_enabled(!self.look, egui::Checkbox::new(&mut every, "")), "Tick every device").changed() { if every { self.ticked.extend(shown.iter().map(|d| d.id)) } else { self.ticked.clear() } }
            if self.ticked.is_empty() { controls::hint(ui, &kit::keys::named("Tick devices to give them another finish, size or alignment. Enter goes to the next text. A | goes to the lower line.")); return }
            let on: Vec<&Plate> = all.devices.iter().filter(|d| self.ticked.contains(&d.id)).collect();
            controls::hint(ui, &count(on.len(), "device", "devices"));
            for (tag, name, several) in STYLE {
                let have: BTreeSet<&str> = on.iter().filter_map(|d| d.style.get(tag)).map(String::as_str).collect();
                if have.is_empty() { continue }
                // Lux devices have sizes of their own: only what at least one of them takes is offered.
                let fits = |v: &str| tag != "TEXT_SIZE" || on.iter().any(|d| d.lux == ["4", "5"].contains(&v));
                let mut now = if have.len() == 1 { have.first().unwrap().to_string() } else { String::new() };
                let mut list: Vec<(String, &str)> = all.choices.get(tag).into_iter().flatten().filter(|c| fits(&c.value) || c.value == now).map(|c| (c.value.clone(), c.label.as_str())).collect();
                if now.is_empty() { list.insert(0, (String::new(), several)) }
                if controls::choice(ui, name, &mut now, &list, 122.0) && !now.is_empty() {
                    let ids: Vec<i64> = on.iter().filter(|d| d.style.contains_key(tag)).map(|d| d.id).collect();
                    *want = Some(Want::Many("set_many", json!({ "ids": ids, "what": "setup", "key": format!("*.{tag}"), "value": now }), name.into()));
                }
            }
            if !narrow { ways(ui, &self.ticked, want) }
        });
        if narrow && !self.ticked.is_empty() { controls::toolbar(ui, |ui| ways(ui, &self.ticked, want)) }
    }

    fn list(&mut self, ui: &mut Ui, cx: &mut Cx, all: &Engraved, lines: &[Line], want: &mut Option<Want>) {
        let spots: Vec<(usize, Spot, &Mark)> = lines.iter().enumerate().filter_map(|(i, l)| if let Line::Text(d, m) = l { Some((i, (d.id, m.button), *m)) } else { None }).collect();
        let place = |s: Spot| spots.iter().position(|x| x.1 == s);
        let mut send: Vec<(Spot, String)> = vec![];
        // A column from a spreadsheet goes down from the text with the cursor.
        if let Some(first) = self.at.and_then(place) {
            let mut lots = None;
            ui.input_mut(|i| i.events.retain(|e| if let Event::Paste(t) = e && column(t).len() > 1 { lots = Some(column(t)); false } else { true }));
            for (t, (_, spot, _)) in lots.into_iter().flatten().zip(&spots[first..]) { send.push((*spot, t)) }
        }
        // Nothing is typed here yet: Ctrl+Z means the text before, which is saved already.
        if self.at.is_some_and(|s| place(s).is_some_and(|p| self.typed.get(&s).is_none_or(|t| *t == spots[p].2.text))) {
            for (keys, what) in [(Modifiers::COMMAND | Modifiers::SHIFT, "app.redo"), (Modifiers::COMMAND, "app.undo")] {
                if ui.input_mut(|i| i.consume_key(keys, Key::Z)) { cx.publish(area::Msg::Run(what.into())) }
            }
        }
        let step = sizes().control + 5.0;
        let mut area = ScrollArea::vertical().id_salt("engraving").auto_shrink([false, false]);
        // The next one may be out of sight, and what is out of sight is not drawn.
        if let Some(i) = self.go.and_then(place).map(|p| spots[p].0) {
            let (top, high) = (ui.data(|d| d.get_temp::<f32>(Id::unique("engraving.top"))).unwrap_or(0.0), ui.available_height());
            let y = i as f32 * step;
            if y < top || y + 2.0 * step > top + high { area = area.vertical_scroll_offset((y - high / 2.0).max(0.0)) }
        }
        let at = std::mem::take(&mut self.at);
        ui.spacing_mut().item_spacing.y = 0.0;
        let out = area.show_rows(ui, step, lines.len(), |ui, range| for l in &lines[range] {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), step), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_height(step);
                ui.add_space(12.0);
                match l {
                    Line::Device(d) => self.device(ui, all, d, want),
                    Line::Text(d, m) => self.text(ui, d, m, at, &mut send),
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(Id::unique("engraving.top"), out.state.clamped_offset().y));
        // Where Enter, Tab and the arrows go from here.
        if let Some(from) = self.at.and_then(place) {
            let (down, up) = ui.input(|i| { let k = |k| i.key_pressed(k); let s = i.modifiers.shift; ((k(Key::Enter) || k(Key::Tab)) && !s || k(Key::ArrowDown), (k(Key::Enter) || k(Key::Tab)) && s || k(Key::ArrowUp)) });
            let to = if down { spots[from + 1..].iter().find(|s| s.2.plain) } else if up { spots[..from].iter().rev().find(|s| s.2.plain) } else { None };
            if let Some(t) = to { self.go = Some(t.1); ui.ctx().request_repaint() }
        }
        send.retain(|(s, t)| self.sent.get(s) != Some(t) && place(*s).is_some_and(|p| spots[p].2.text != *t));
        if !send.is_empty() {
            self.sent.extend(send.iter().cloned());
            self.typed.extend(send.iter().cloned());
            let texts: Vec<Value> = send.iter().map(|((id, b), t)| json!({ "id": id, "button": b, "text": t })).collect();
            *want = Some(Want::Many("set_engraving", json!({ "texts": texts }), TEXTS.into()));
        }
    }
    fn device(&mut self, ui: &mut Ui, all: &Engraved, d: &Plate, want: &mut Option<Want>) {
        let mut on = self.ticked.contains(&d.id);
        if controls::named(ui.add_enabled(!self.look, egui::Checkbox::new(&mut on, "")), &format!("Tick {}", d.name)).changed() { if on { self.ticked.insert(d.id); } else { self.ticked.remove(&d.id); } }
        if controls::link(ui, &d.name).on_hover_text("Show this device").clicked() { *want = Some(Want::Open(if d.row > 0 { d.row } else { d.id })) }
        let style: Vec<&str> = STYLE.iter().map(|(t, _, _)| d.is(all, t)).filter(|t| !t.is_empty()).collect();
        controls::hint(ui, &d.room.iter().map(String::as_str).chain(style).collect::<Vec<_>>().join(", "));
    }
    fn text(&mut self, ui: &mut Ui, d: &Plate, m: &Mark, at: Option<Spot>, send: &mut Vec<(Spot, String)>) {
        let spot = (d.id, m.button);
        let what = if m.button.is_some() { m.name.as_str() } else { "Engraving" };
        ui.add_space(24.0);
        let (r, _) = ui.allocate_exact_size(vec2(170.0, sizes().control), egui::Sense::hover());
        ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center))).add(egui::Label::new(RichText::new(if what.is_empty() { "Button without a name" } else { what }).color(colors().muted)).truncate());
        let name = format!("Text of {what}, {}", d.name);
        if !m.plain { controls::named(ui.add_enabled(false, TextEdit::singleline(&mut m.text.clone()).desired_width(250.0)), &name).on_disabled_hover_text("It holds something that would be lost when it is written here"); return }
        let id = Id::unique(("engraving", spot));
        let mut now = self.typed.get(&spot).unwrap_or(&m.text).clone();
        if self.go == Some(spot) {
            ui.memory_mut(|x| x.request_focus(id));
            // What is typed now replaces what stands there, as in a spreadsheet.
            let mut s = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text_selection::CCursorRange::select_all_str(&now)));
            s.store(ui.ctx(), id);
            self.go = None;
        }
        // Tab goes to the next text, not to the link beside it. A key of a keypad has an upper and a lower line.
        let two = !matches!(m.takes.as_str(), "line" | "icon");
        let (mut upper, mut lower) = if two { halves(&now) } else { (now.clone(), String::new()) };
        let low = Id::unique(("engraving, lower line", spot));
        let line = |ui: &mut Ui, t: &mut String, id: Id, hint: &str, name: &str, wide: f32, on: bool| controls::named(ui.add_enabled(on, TextEdit::singleline(t).id(id).hint_text(hint).lock_focus(true).margin(Margin::symmetric(8, 3)).align(egui::Align2::LEFT_CENTER).desired_width(wide).min_size(vec2(wide + 16.0, sizes().control))), name);
        let wide = if two { 150.0 } else { 250.0 };
        let r = line(ui, &mut upper, id, if two { "Upper line" } else { "" }, &name, wide, !self.look);
        let l = two.then(|| line(ui, &mut lower, low, "Lower line", &format!("Lower line of {what}, {}", d.name), wide, !self.look));
        if r.changed() || l.as_ref().is_some_and(|l| l.changed()) {
            // Who types the | goes on in the lower line, as he would on paper.
            if two && upper.contains('|') { let (a, b) = halves(&upper); (upper, lower) = (a.trim_end().to_string(), format!("{}{lower}", b)); ui.memory_mut(|x| x.request_focus(low)); }
            now = whole(&upper, &lower);
            self.typed.insert(spot, now.clone());
        }
        // Asked of the memory: another window in front is no reason to write half a text.
        let here = ui.memory(|x| x.has_focus(id) || x.has_focus(low));
        let lost = r.lost_focus() || l.as_ref().is_some_and(|l| l.lost_focus());
        let leaves = lost && !here || here && ui.input(|i| i.key_pressed(Key::Tab) || i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp));
        if (here || lost) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.typed.remove(&spot); r.surrender_focus(); if let Some(l) = &l { l.surrender_focus() } return }
        if here || lost && ui.input(|i| i.key_pressed(Key::Enter)) { self.at = Some(spot) }
        if (leaves || at == Some(spot) && !here) && self.typed.get(&spot).is_some_and(|t| t.trim() != m.text) { send.push((spot, now.trim().into())) }
        if now.is_empty() && can_stand(&m.name, &m.takes) && ui.add_enabled_ui(!self.look, |ui| controls::link(ui, "Use the name").clicked()).inner { send.push((spot, m.name.clone())) }
        if let Some(why) = wrong(&now, d.style.get("TEXT_SIZE").map_or("", String::as_str), &m.takes) { mark(ui, &why) }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn a_text_has_an_upper_and_a_lower_line() {
        use super::{halves, whole};
        for t in ["Good | Night", "Lamp", ""] { let (a, b) = halves(t); assert_eq!(whole(&a, &b), t) }
        assert_eq!(halves("Good|Night"), ("Good".into(), "Night".into()));
        assert_eq!(whole("All ", ""), "All ", "a space that was just typed stays");
    }
    #[test]
    fn a_column_keeps_its_empty_cells() {
        assert_eq!(super::column("Evening\r\n\r\n\"All off\"\r\n"), ["Evening", "", "All off"]);
        assert_eq!(super::column("Hall\tKeypad\tAway\nHall\tKeypad\tHome"), ["Away", "Home"]);
        assert_eq!(super::column("One line"), ["One line"]);
    }
}
