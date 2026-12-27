//! Typing a line: what is typed becomes a list of lines, Enter takes one.
use crate::data::{Found, Line};
use area::{Cx, Msg, Value, json};
use egui::{Align2, Event, Key, Sense, Ui, pos2, vec2};
use kit::{colors, controls, sizes};
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Default)]
pub struct Suggest {
    pub text: String,
    at: usize,
    /// What was asked for, and since when it did not change.
    asked: String,
    since: (String, f64),
    found: Option<(String, Arc<Found>)>,
    /// Enter was pressed before the answer was there.
    waiting: bool,
    pub focus: bool,
    /// Ctrl+Z (or, true, Ctrl+Y and Ctrl+Shift+Z) in the empty field: it means the script.
    undo: Option<bool>,
    /// A row was chosen with the arrow keys, where several fit equally well.
    chosen: bool,
    marked: bool,
    /// The field had the keyboard a frame ago: Escape takes it away before anybody is asked.
    had: bool,
    /// Where the rows were drawn.
    area: Option<egui::Rect>,
    /// Escape in the empty field: nothing is selected any more.
    pub leave: bool,
    /// A page to go to, from what was said about the words.
    go: Option<String>,
    /// Something to add that the typed line needs.
    make: Option<&'static str>,
    /// What is known about the timer that is added.
    timer: Value,
    /// The window for a timer was opened from these words: they go once there is one.
    sent: Option<String>,
    /// Lines that were finished with Enter before the first of them was understood, in the order they were typed.
    ready: VecDeque<String>,
    /// The first of them was not clear and stands in the field again. The others wait for it.
    halted: bool,
    /// What stood in the field then, not finished yet.
    rest: String,
    /// Keys that came in the same frame behind an Enter: they belong to the next line.
    held: Vec<Event>,
    /// When the last key came.
    key: f64,
    /// When Enter was pressed on words that are no line yet.
    refused: Option<f64>,
    /// The event the lines are for.
    whose: Option<(i64, i64)>,
}
/// So long nobody types before what was not understood comes back into the field.
const PAUSE: f64 = 0.7;
fn plain_enter(e: &Event) -> bool { matches!(e, Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none()) }
/// Only the keys up to the first Enter are for this frame. A slow picture gets several lines of a fast hand at once.
fn in_turn(held: &mut Vec<Event>, events: &mut Vec<Event>) {
    if held.is_empty() && !events.iter().position(plain_enter).is_some_and(|n| events[n + 1..].iter().any(|e| matches!(e, Event::Text(_) | Event::Key { pressed: true, .. }))) { return }
    let (keys, mut others): (Vec<Event>, Vec<Event>) = events.drain(..).partition(|e| matches!(e, Event::Text(_) | Event::Key { .. } | Event::Paste(_) | Event::Copy | Event::Cut | Event::Ime(_)));
    held.extend(keys);
    let later = held.iter().position(plain_enter).map_or(vec![], |n| held.split_off(n + 1));
    others.append(held);
    (*held, *events) = (later, others);
}
/// The lines the words could mean.
fn lines_of(f: &Found, tests: bool) -> Vec<Line> { f.lines.iter().filter(|l| !tests || l.is_test()).take(5).cloned().collect() }
impl Suggest {
    pub fn ready() -> Suggest { Suggest { focus: true, ..Default::default() } }
    pub fn clear(&mut self) { *self = Suggest { focus: self.focus, ..Default::default() } }
    /// The words in the field became a line, or were given up. What was typed behind them stays.
    fn done(&mut self) { *self = Suggest { focus: self.focus, ready: std::mem::take(&mut self.ready), rest: std::mem::take(&mut self.rest), held: std::mem::take(&mut self.held), key: self.key, whose: self.whose, ..Default::default() } }
    /// The words stand in the field, with the keyboard behind them.
    fn put_back(&mut self, text: String) { self.done(); self.text = text; self.focus = true }
    /// The first line that waits comes into the field. What stands there comes back when all of them are done.
    fn halt(&mut self) {
        let Some(first) = self.ready.pop_front() else { return };
        let now = std::mem::take(&mut self.text);
        if self.waiting && !now.trim().is_empty() { self.ready.push_back(now) } else if self.rest.is_empty() { self.rest = now }
        self.put_back(first);
        self.halted = true;
    }
    /// The window for a timer closed again. `made`: there is one, and the words are used up.
    pub fn timer_is(&mut self, made: bool) {
        let Some(t) = self.sent.take() else { return };
        if made && t == self.text { self.done() }
        self.focus = true;
    }
    pub fn id(ui: &Ui, name: &str) -> egui::Id { ui.scope_id().with(("typed line", name)) }

    /// The field, and under it what the words could mean. `tests`: only conditionals. `at`: the event whose script it is
    /// for. `busy`: the line before is still on its way, so nobody knows yet where the next one goes.
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx, name: &str, hint: &str, tests: bool, at: Option<(i64, i64)>, busy: bool) -> Option<Line> {
        let (c, z) = (colors(), sizes());
        let id = Self::id(ui, name);
        let mut take = None;
        // Before the field sees them.
        let has = ui.memory(|m| m.has_focus(id));
        let (mut enter, mut step, mut wrote) = (false, 0i32, false);
        let now = ui.input(|i| i.time);
        // Another script was opened: nothing goes into that one by itself.
        if self.whose != at { if !self.halted { self.halt() } self.whose = at }
        if !self.halted && self.ready.is_empty() && self.text.is_empty() && !self.rest.is_empty() { let t = std::mem::take(&mut self.rest); self.put_back(t) }
        if has || self.focus {
            ui.input_mut(|i| in_turn(&mut self.held, &mut i.events));
            if !self.held.is_empty() { ui.ctx().request_repaint() }
            let first = ui.input(|i| i.events.iter().find_map(|e| if let Event::Text(t) = e { Some(t.clone()) } else { None }));
            if ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Text(_) | Event::Key { pressed: true, .. }))) { self.key = now }
            // Typed on behind an Enter: that is the next line. Who says more about words that were not clear begins with a space, or looks first.
            let next = self.waiting || self.refused.is_some_and(|t| now - t < PAUSE) && first.as_ref().is_some_and(|t| !t.starts_with(' '));
            if next && first.is_some() && !self.text.trim().is_empty() {
                let t = std::mem::take(&mut self.text);
                if self.halted { self.ready.push_front(t) } else { self.ready.push_back(t) }
                (self.halted, self.waiting, self.chosen, self.at) = (false, false, false, 0);
                let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(0))));
                st.store(ui.ctx(), id);
            }
            if first.is_some() { self.refused = None }
        } else { self.held.clear() }
        // The field is about to get the keyboard: what is typed until then belongs into it already.
        if self.focus && !has {
            ui.input_mut(|i| i.events.retain(|e| match e {
                Event::Text(t) => { self.text.push_str(t); wrote = true; false }
                Event::Key { key, pressed: true, modifiers, .. } if modifiers.is_none() && (*key == Key::Backspace || cfg!(target_os = "macos") && *key == Key::Delete) => { self.text.pop(); wrote = true; false }
                _ => true,
            }));
        }
        if has || self.focus {
            ui.input_mut(|i| {
                enter = i.consume_key(egui::Modifiers::NONE, Key::Enter);
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) { step = 1 }
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) { step = -1 }
                if self.text.is_empty() {
                    if i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z) || i.consume_key(egui::Modifiers::COMMAND, Key::Y) { self.undo = Some(true) }
                    if i.consume_key(egui::Modifiers::COMMAND, Key::Z) { self.undo = Some(false) }
                }
            });
        }
        let r = ui.add_sized(vec2(ui.available_width(), z.control), egui::TextEdit::singleline(&mut self.text).id(id).hint_text(hint).margin(egui::Margin::symmetric(9, 4)).align(egui::Align2::LEFT_CENTER));
        controls::named(r.clone(), name);
        if std::mem::take(&mut self.focus) {
            // On with typing behind what is there.
            r.request_focus();
            let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(self.text.chars().count()))));
            st.store(ui.ctx(), id);
        }
        if r.changed() || wrote { self.at = 0; self.waiting = false; self.chosen = false }
        if step != 0 { self.chosen = true }
        if (has || self.had) && ui.input(|i| i.key_pressed(Key::Escape)) {
            // First the words go, and the keyboard stays. In the empty field it lets go of the selected line.
            let (some, halted) = (!self.text.is_empty(), self.halted);
            self.done();
            // The one that waited behind it is next. It is looked at before it goes in.
            if halted { self.halt() }
            (self.focus, self.leave) = (some, !some);
            return None
        }
        self.had = ui.memory(|m| m.has_focus(id));
        let ask = |text: &str| {
            let q = if tests && !text.starts_with("if ") && !text.starts_with("while ") { format!("if {text}") } else { text.to_string() };
            cx.ops.read::<Found>("programming", "suggest", at.map_or_else(|| json!({ "text": q }), |(d, e)| json!({ "text": q, "device": d, "event": e })))
        };
        // The lines that were finished already, one after the other. One that is not clear stops those behind it: they
        // may belong into it.
        if !self.halted && let Some(first) = self.ready.front() {
            let l = ask(first.trim());
            let sure = l.value.as_ref().map(|f| { let l = lines_of(f, tests); if f.several && l.len() > 1 { None } else { l.into_iter().next().filter(|l| !l.guessed) } });
            match sure {
                Some(Some(line)) if !busy => { self.ready.pop_front(); return Some(line) }
                Some(Some(_)) => {}
                None if l.error.is_none() => {}
                _ if now - self.key > PAUSE => { self.halt(); ui.ctx().request_repaint(); return None }
                _ => ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((PAUSE - (now - self.key)).max(0.02))),
            }
        }
        if self.halted && !self.ready.is_empty() { controls::hint(ui, &format!("Then: {}", self.ready.iter().map(|t| format!("\"{}\"", t.trim())).collect::<Vec<_>>().join(", "))); }
        let text = self.text.trim().to_string();
        if text.is_empty() { self.found = None; self.waiting = false; return None }

        // Ask when the typing pauses for a moment.
        if self.since.0 != text { self.since = (text.clone(), now) }
        if now - self.since.1 > 0.09 || enter { self.asked = text.clone() } else { ui.ctx().request_repaint_after(std::time::Duration::from_millis(95)) }
        if self.asked == text {
            let l = ask(&text);
            if let Some(v) = l.value { self.found = Some((text.clone(), v)) } else if let Some(e) = l.error { controls::hint(ui, &e.message); }
        }
        let fresh = self.found.as_ref().is_some_and(|f| f.0 == text);
        let lines: Vec<Line> = self.found.as_ref().map(|f| lines_of(&f.1, tests)).unwrap_or_default();
        // A click elsewhere puts the list away; the words stay.
        let lines = if has || r.has_focus() || self.focus || self.area.is_some_and(|a| ui.input(|i| i.pointer.latest_pos().is_some_and(|p| a.contains(p)))) { lines } else { vec![] };
        let several = self.found.as_ref().is_some_and(|f| f.1.several) && lines.len() > 1;
        // What was guessed is never added by Enter alone.
        let unsure = !several && lines.first().is_some_and(|l| l.guessed);
        let several = several || unsure;
        let open = several && !self.chosen;
        // The first press of an arrow marks the first row, where none was marked.
        let first = several && step == 1 && self.at == 0 && !std::mem::replace(&mut self.marked, true);
        if !several { self.marked = false }
        self.at = (self.at as i32 + if first { 0 } else { step }).clamp(0, lines.len().saturating_sub(1) as i32) as usize;
        self.waiting |= enter;
        if self.waiting && fresh && !busy && (self.halted || self.ready.is_empty()) { self.waiting = false; if !open { take = lines.get(self.at).cloned() } if take.is_none() { self.refused = Some(now) } }

        // A comment that has no words yet is not a mistake.
        let note = text.starts_with('#') && text.trim_start_matches('#').trim().is_empty();
        if note { controls::hint(ui, &kit::keys::named("Write the comment behind the #, then press Enter.")); }
        else if fresh && lines.is_empty() && let Some(f) = self.found.as_ref().filter(|f| !f.1.say.is_empty()) {
            controls::hint(ui, &f.1.say);
            if f.1.go == "scenes" { ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                if controls::link(ui, "New Lighting Scene...").clicked() { self.make = Some("agents.new_scene") }
                if controls::link(ui, "Go to Advanced Lighting").clicked() { self.go = Some("control4_agent_adv_lighting.c4i".into()) }
            }); }
            for (go, label, cmd) in [("timer", "Add Timer...", "actions.timer"), ("macro", "Add Macro...", "actions.macro")] { if f.1.go == go && controls::link(ui, label).clicked() { self.make = Some(cmd); self.timer = f.1.timer.clone() } }
        }
        else if fresh && self.found.as_ref().is_some_and(|f| f.1.lines.is_empty()) { controls::hint(ui, "Nothing fits these words. Name the device and what it should do, for example \"turn on kitchen lights\", \"delay 10 s\" or \"if night\"."); }
        if open { controls::hint(ui, if unsure { "Not all of it is clear. Say more, or pick one with the arrow keys." } else { "Several fit. Pick one with the arrow keys." }); }
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        let at_row = (!open).then_some(self.at);
        self.area = (!lines.is_empty()).then(|| egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), z.row * lines.len() as f32)));
        for (i, l) in lines.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), z.row), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, Some(i) == at_row, &l.text));
            let p = ui.painter_at(rect);
            if Some(i) == at_row { p.rect_filled(rect, 4.0, c.accent_soft); } else if resp.hovered() { p.rect_filled(rect, 4.0, c.row_hover); }
            l.icon().paint(&p, pos2(rect.left() + 15.0, rect.center().y), z.icon, l.icon().hue());
            let mut x = rect.left() + 30.0;
            if let Some(j) = &l.join { x = p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, format!("{j} "), kit::theme::body(), c.blue).right() + 4.0 }
            let right = if Some(i) == at_row { kit::keys::named("Enter adds this") } else { String::new() };
            let end = p.text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, right, kit::theme::small(), c.faint).left() - 10.0;
            let g = p.layout_job(egui::text::LayoutJob { wrap: egui::text::TextWrapping::truncate_at_width((end - x).max(20.0)), ..egui::text::LayoutJob::simple_singleline(l.text.clone(), kit::theme::body(), c.text) });
            p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, c.text);
            if resp.clicked() { take = Some(l.clone()) }
        }
        ui.spacing_mut().item_spacing.y = gap;
        if !lines.is_empty() { ui.add_space(4.0) }
        if take.is_some() { self.done(); self.focus = true }
        take
    }
    /// The way back that was asked for in the empty field.
    pub fn go_back(&mut self, cx: &mut Cx) {
        if let Some(cmd) = self.make.take() {
            let timer = self.timer.take();
            match cmd {
                "agents.new_scene" => { cx.publish(Msg::Run(cmd.into())) }
                "actions.timer" if timer.is_object() => { cx.publish(Msg::Other { to: "actions", what: "timer", data: timer }); self.sent = Some(self.text.clone()) }
                _ => crate::events::add_one(cmd, cx),
            }
        }
        if let Some(driver) = self.go.take() {
            fn find(l: &[crate::data::Item], d: &str) -> Option<i64> { l.iter().find_map(|i| if i.driver.as_deref() == Some(d) { Some(i.id) } else { find(&i.children, d) }) }
            match cx.ops.read::<crate::data::Project>("programming", "tree", json!({})).value.and_then(|p| find(&p.nodes, &driver)) { Some(id) => cx.publish(Msg::OpenItem { area: "agents", id }), None => cx.publish(Msg::Show("agents")) }
        }
        if let Some(again) = self.undo.take() { if again { cx.undo.redo(cx.ops) } else { cx.undo.undo(cx.ops) } }
    }
    pub fn open(&self) -> bool { !self.text.trim().is_empty() || !self.ready.is_empty() || !self.rest.is_empty() }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Three lines in one frame: each frame gets one, with its Enter, and nothing is lost or changes places.
    #[test]
    fn a_frame_gets_one_line() {
        let enter = || Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let text = |t: &str| Event::Text(t.into());
        let (mut held, mut out) = (vec![], vec![]);
        let mut events = vec![text("a"), enter(), text("b"), enter(), Event::PointerGone, text("c")];
        for _ in 0..4 { in_turn(&mut held, &mut events); out.push(events.iter().map(|e| match e { Event::Text(t) => t.clone(), Event::PointerGone => "-".into(), _ => "!".to_string() }).collect::<String>()); events.clear() }
        assert_eq!(out, ["-a!", "b!", "c", ""]);
        let mut one = vec![text("a"), enter()];
        in_turn(&mut held, &mut one);
        assert!(held.is_empty() && one.len() == 2);
    }
}
