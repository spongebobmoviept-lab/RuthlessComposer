//! A list whose rows have two lines: the whole name, and below it what tells two of the same name apart.
//! It works like the kit's table: arrow keys, one selected row, drag, double click.
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, CornerRadius, FontId, Key, Rect, Sense, Ui, pos2, vec2};
use kit::theme::{body, small};
use kit::{Held, Icon, Table, colors, drag, sizes};

pub struct Line { pub id: i64, pub name: String, pub below: String, pub right: String, pub icon: Icon, /** Drawn grey: it is there, but hardly what is looked for. */ pub dim: bool }
const HIGH: f32 = 42.0;

/// The text with what was searched for marked in it, cut at the end when it is too long.
fn marked(text: &str, words: &[String], font: FontId, ink: Color32, width: f32) -> LayoutJob {
    let low = text.to_lowercase();
    // Lower case can be longer than what was written; then nothing is marked rather than the wrong letters.
    let mut on = vec![false; text.len()];
    if low.len() == text.len() { for w in words { for (i, m) in low.match_indices(w.as_str()) { on[i..i + m.len()].fill(true) } } }
    let mut job = LayoutJob { wrap: TextWrapping::truncate_at_width(width), ..Default::default() };
    if text.is_empty() { return job }
    let mut from = 0;
    for (i, _) in text.char_indices().skip(1).chain([(text.len(), ' ')]) {
        if i == text.len() || on[i] != on[from] {
            job.append(&text[from..i], 0.0, TextFormat { font_id: font.clone(), color: ink, background: if on[from] { colors().warn.gamma_multiply(0.35) } else { Color32::TRANSPARENT }, ..Default::default() });
            from = i;
        }
    }
    job
}

/// Draws the lines in the room that is left. Answers the line that was clicked twice.
pub fn show(ui: &mut Ui, t: &mut Table, lines: &[Line], kind: &'static str, empty: &str, mut menu: impl FnMut(&mut Ui, i64)) -> Option<i64> {
    let (c, z) = (colors(), sizes());
    let words: Vec<String> = t.filter.to_lowercase().split_whitespace().map(String::from).collect();
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let me = ui.scope_id().with("tall");
    let painter = ui.painter_at(area);
    // A row that the search took off the screen is not selected any more.
    t.selected.retain(|id| lines.iter().any(|l| l.id == *id));
    let back = ui.interact(area, me, Sense::click());
    if back.clicked_by(egui::PointerButton::Primary) { ui.memory_mut(|m| m.request_focus(me)); t.selected.clear() }
    let focused = ui.memory(|m| m.has_focus(me));
    if focused && let Some(last) = lines.len().checked_sub(1) {
        ui.memory_mut(|m| m.set_focus_lock_filter(me, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
        let at = t.one().and_then(|id| lines.iter().position(|l| l.id == id));
        let key = |k| ui.input(|i| i.key_pressed(k) && !i.modifiers.any());
        let to = if key(Key::ArrowDown) { Some(at.map_or(0, |a| (a + 1).min(last))) } else if key(Key::ArrowUp) { Some(at.unwrap_or(0).saturating_sub(1)) } else if key(Key::PageDown) { Some((at.unwrap_or(0) + 8).min(last)) } else if key(Key::PageUp) { Some(at.unwrap_or(0).saturating_sub(8)) } else if key(Key::Home) { Some(0) } else if key(Key::End) { Some(last) } else { None };
        if let Some(n) = to { t.select(lines[n].id); t.rows.reveal(n) }
    }
    if lines.is_empty() { painter.text(area.center_top() + vec2(0.0, 28.0), egui::Align2::CENTER_CENTER, empty, small(), c.muted); }
    let mut twice = None;
    let carried = drag::held(ui.ctx()).is_some();
    let bar = kit::scroll::Rows::bar_room(area, lines.len(), HIGH);
    for n in t.rows.begin(ui, area, lines.len(), HIGH) {
        let l = &lines[n];
        let r = Rect::from_min_size(pos2(area.left(), t.rows.top(area, n, HIGH)), vec2(area.width(), HIGH));
        let resp = ui.interact(r.intersect(area), me.with(("row", l.id)), Sense::click_and_drag());
        if resp.secondary_clicked() { t.select(l.id) }
        if resp.secondary_clicked() || resp.context_menu_opened() { kit::menu::context(&resp, |ui| menu(ui, l.id)) }
        let on = t.selected.contains(&l.id);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, on, &l.name));
        ui.ctx().accesskit_node_builder(resp.id, |b| b.set_description(format!("{} {}", l.below, l.right).trim()));
        if on { painter.rect_filled(r, CornerRadius::ZERO, if focused { c.select } else { c.select_idle }); }
        else if resp.hovered() && !carried { painter.rect_filled(r, CornerRadius::ZERO, c.row_hover); }
        else if n % 2 == 1 { painter.rect_filled(r, CornerRadius::ZERO, c.row_alt); }
        let (ink, grey) = if on && focused { (c.select_text, c.select_text) } else if l.dim { (c.muted, c.faint) } else { (c.text, c.muted) };
        l.icon.paint(&painter, pos2(r.left() + 10.0 + z.icon / 2.0, r.top() + 14.0), z.icon, if on && focused { ink } else if l.dim { c.faint } else { l.icon.hue() });
        let (left, end) = (r.left() + 18.0 + z.icon, r.right() - 12.0 - bar);
        let name = painter.layout_job(marked(&l.name, &words, body(), ink, end - left));
        let cut = name.elided;
        painter.galley(pos2(left, r.top() + 14.0 - name.size().y / 2.0), name, ink);
        let right = painter.layout_no_wrap(l.right.clone(), small(), grey);
        let wide = right.size().x;
        painter.galley(pos2(end - wide, r.top() + 31.0 - right.size().y / 2.0), right, grey);
        let below = painter.layout_job(marked(&l.below, &words, small(), grey, end - left - if wide > 0.0 { wide + 8.0 } else { 0.0 }));
        let cut = cut || below.elided;
        painter.galley(pos2(left, r.top() + 31.0 - below.size().y / 2.0), below, grey);
        if cut && !carried { resp.clone().on_hover_text(format!("{}\n{}", l.name, l.below)); }
        if resp.clicked() { ui.memory_mut(|m| m.request_focus(me)); t.select(l.id) }
        if kit::controls::twice(&resp) { twice = Some(l.id) }
        if resp.drag_started_by(egui::PointerButton::Primary) { t.select(l.id); drag::lift(ui.ctx(), Held::new(kind, vec![l.id], &l.name, l.icon)) }
    }
    t.rows.bar(ui, area, lines.len(), HIGH);
    twice
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_searched_for_is_marked() {
        let of = |text: &str, words: &[&str]| { let j = marked(text, &words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), FontId::default(), Color32::WHITE, 200.0); j.sections.iter().filter(|s| s.format.background != Color32::TRANSPARENT).map(|s| j.text[s.byte_range.start.0..s.byte_range.end.0].to_string()).collect::<Vec<_>>() };
        assert_eq!(of("6-Button Keypad", &["key", "but"]), ["But", "Key"]);
        assert!(of("Übersicht", &["x"]).is_empty() && of("", &["x"]).is_empty());
    }
}
