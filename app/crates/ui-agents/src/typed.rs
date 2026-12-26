//! Typing right in a cell of a table: a number, or a small list. Enter goes one row down, Tab to the next cell, Escape
//! leaves the value as it was. What a value means and where the next cell is, the page decides.
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{CornerRadius, EventFilter, Id, Key, Margin, Popup, PopupCloseBehavior, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};
use kit::{Icon, colors, controls};

pub type Options = &'static [(&'static str, &'static str)];
/// Where somebody goes on after a cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go { Down, Next, Back, /** Clicked somewhere else. */ Away }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum After { Save(Go), Leave }
pub struct Cell { pub row: i64, pub key: &'static str, text: String, start: String, list: Option<Options>, at: usize, /** It has to take the keys yet; `true`: with everything selected. */ fresh: Option<bool>, /** Why the value was not taken. */ bad: String, drawn: bool, missed: u8 }

/// The place in a list that a typed number means: a speed by its number, for On and Off everything but 0 is on.
fn place(list: Options, typed: &str) -> Option<usize> {
    let n: i64 = typed.parse().ok()?;
    list.iter().position(|o| o.0 == typed).or((list.len() == 2).then_some((n > 0) as usize))
}

impl Cell {
    /// `now` is the value it has, `typed` the digits that opened it.
    pub fn open(row: i64, key: &'static str, now: String, list: Option<Options>, typed: Option<&str>) -> Cell {
        let at = list.and_then(|l| typed.and_then(|t| place(l, t)).or(l.iter().position(|o| o.0 == now))).unwrap_or(0);
        Cell { row, key, text: typed.map_or(now.clone(), str::to_string), start: now, list, at, fresh: Some(typed.is_none()), bad: String::new(), drawn: false, missed: 0 }
    }
    /// What was typed, without its unit. `None`: it is as it was.
    pub fn value(&self) -> Option<String> {
        let new = match self.list { Some(l) => l[self.at].0.to_string(), None => self.text.trim().trim_end_matches(['%', 's']).trim().to_string() };
        (new != self.start).then_some(new)
    }
    /// The value was not taken: the cell stays open and says why.
    pub fn refuse(&mut self, why: String) { self.bad = why; self.fresh = Some(true) }
    /// Once a frame, after the table: true when its row is not on screen any more.
    pub fn lost(&mut self) -> bool { if std::mem::take(&mut self.drawn) { self.missed = 0 } else { self.missed += 1 } self.missed > 3 }

    pub fn show(&mut self, ui: &mut Ui, name: &str) -> Option<After> {
        self.drawn = true;
        // As wide as the column: the text of a cell stands further in.
        let r = ui.max_rect().expand2(vec2(8.0, -1.0));
        ui.set_clip_rect(Rect::from_x_y_ranges(r.expand(1.0).x_range(), ui.clip_rect().y_range()));
        let id = Id::unique(("typed cell", self.row, self.key));
        match self.list { Some(l) => self.pick(ui, r, id, l, name), None => self.write(ui, r, id, name) }
    }
    fn write(&mut self, ui: &mut Ui, r: Rect, id: Id, name: &str) -> Option<After> {
        if let Some(all) = self.fresh.take() {
            let end = self.text.chars().count();
            let mut st = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(if all { 0 } else { end }), CCursor::new(end))));
            st.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        // As high as the row, not as high as a field of a form.
        ui.spacing_mut().interact_size.y = 0.0;
        // Tab is ours: it goes to the next cell, not to the next field of the page.
        let r = controls::named(ui.put(r, TextEdit::singleline(&mut self.text).id(id).font(kit::theme::body()).margin(Margin::symmetric(6, 2)).align(egui::Align2::RIGHT_CENTER).lock_focus(true)), name);
        if r.changed() { self.bad.clear() }
        if !self.bad.is_empty() {
            ui.painter().rect_stroke(r.rect, 5.0, Stroke::new(1.5, colors().danger), StrokeKind::Inside);
            r.show_tooltip_text(&self.bad);
        }
        if r.has_focus() { return tab(ui).map(After::Save) }
        if !r.lost_focus() { return None }
        Some(if ui.input(|k| k.key_pressed(Key::Escape)) { After::Leave } else { After::Save(if ui.input(|k| k.key_pressed(Key::Enter)) { Go::Down } else { Go::Away }) })
    }
    fn pick(&mut self, ui: &mut Ui, r: Rect, id: Id, list: Options, name: &str) -> Option<After> {
        if self.fresh.take().is_some() { ui.memory_mut(|m| m.request_focus(id)) }
        let me = ui.interact(r, id, Sense::click());
        me.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name));
        ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { tab: true, vertical_arrows: true, ..Default::default() }));
        let c = colors();
        ui.painter().rect(r, CornerRadius::same(5), c.pane, Stroke::new(1.0, c.focus), StrokeKind::Inside);
        ui.painter().text(r.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, list[self.at].1, kit::theme::body(), c.text);
        Icon::Collapse.paint(ui.painter(), r.right_center() - vec2(10.0, 0.0), 10.0, c.muted);
        let mut out = None;
        let menu = Popup::from_response(&me).id(id.with("list")).open(true).close_behavior(PopupCloseBehavior::IgnoreClicks).show(|ui| {
            ui.set_min_width(r.width().max(90.0) - 12.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.spacing_mut().item_spacing.y = 1.0;
            for (n, o) in list.iter().enumerate() { if ui.selectable_label(n == self.at, o.1).clicked() { self.at = n; out = Some(After::Save(Go::Away)) } }
        });
        if out.is_some() { return out }
        if ui.input(|k| k.key_pressed(Key::Escape)) { return Some(After::Leave) }
        let over = |p: egui::Pos2| r.contains(p) || menu.as_ref().is_some_and(|m| m.response.rect.contains(p));
        if ui.input(|k| k.pointer.any_pressed() && k.pointer.interact_pos().is_some_and(|p| !over(p))) { return Some(After::Leave) }
        if !me.has_focus() { return None }
        let step = ui.input(|k| k.key_pressed(Key::ArrowDown) as i32 - k.key_pressed(Key::ArrowUp) as i32);
        self.at = (self.at as i32 + step).clamp(0, list.len() as i32 - 1) as usize;
        if let Some(n) = digits(ui).and_then(|t| place(list, &t)) { self.at = n }
        if ui.input(|k| k.key_pressed(Key::Enter)) { return Some(After::Save(Go::Down)) }
        tab(ui).map(After::Save)
    }
}
fn tab(ui: &Ui) -> Option<Go> { ui.input(|k| k.key_pressed(Key::Tab).then_some(if k.modifiers.shift { Go::Back } else { Go::Next })) }
/// The digits that were typed in this frame.
pub fn digits(ui: &Ui) -> Option<String> {
    let t: String = ui.input(|k| k.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect());
    (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit())).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ON: Options = &[("0", "Off"), ("100", "On")];
    const SPEED: Options = &[("0", "Off"), ("1", "Low"), ("2", "Medium")];
    #[test]
    fn a_number_means_a_place_in_a_list() {
        assert_eq!((place(ON, "0"), place(ON, "4"), place(ON, "100")), (Some(0), Some(1), Some(1)));
        assert_eq!((place(SPEED, "2"), place(SPEED, "7")), (Some(2), None));
    }
    #[test]
    fn a_unit_is_not_part_of_the_value() {
        let c = |t: &str| Cell::open(1, "level", "40".into(), None, Some(t)).value();
        assert_eq!((c("30 %"), c("0.75 s"), c("40")), (Some("30".into()), Some("0.75".into()), None));
    }
}
