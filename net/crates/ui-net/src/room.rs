//! What to do when there is little room: a small window, or big letters. Nothing is cut off, nothing
//! stands on something else, and what has no room at all is one step away.
use crate::scan::chip;
use egui::{Align, Color32, FontId, Layout, Rect, Response, RichText, Sense, Stroke, Ui, pos2, vec2};
use kit::theme::{body, small};
use kit::{Icon, colors, controls, menu, sizes};

/// How wide this text is.
pub fn wide(ui: &Ui, text: &str, font: FontId) -> f32 { ui.painter().layout_no_wrap(text.into(), font, Color32::PLACEHOLDER).size().x }
/// The first of these that fits into this width, or else the last one.
pub fn fits<'t>(ui: &Ui, texts: &[&'t str], font: FontId, room: f32) -> &'t str { texts.iter().find(|t| wide(ui, t, font.clone()) <= room).or(texts.last()).copied().unwrap_or("") }
/// A width that was chosen for the usual letters, for the ones in use now.
pub fn scaled(w: f32) -> f32 { w * (sizes().font / 13.0).max(1.0) }
/// How much of their usual width the fields of a row get: `fields` is all of them together, `rest`
/// what stands next to them.
pub fn squeeze(ui: &Ui, fields: f32, rest: f32) -> f32 { ((ui.available_width() - rest) / fields).clamp(0.4, 1.0) }

/// A field in which a shorter word stands when the usual one has no room. Its name stays the same.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, short: &str, width: f32) -> Response { let h = fits(ui, &[hint, short], body(), width - 18.0); controls::named(controls::field(ui, text, h, width), hint) }
pub fn password(ui: &mut Ui, text: &mut String, hint: &str, short: &str, width: f32) -> Response { let h = fits(ui, &[hint, short], body(), width - 18.0); controls::named(controls::password(ui, text, h, width), hint) }
pub fn search(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response { let h = fits(ui, &[hint, "Search"], body(), width - 56.0); controls::named(controls::search(ui, text, h, width), hint) }

/// The field that a page begins with: the cursor is in it when the page opens, as long as it is empty.
pub fn first(r: Response, text: &str) -> Response { if text.is_empty() { controls::start_here(r) } else { r } }

/// Help at the end of a row of tools. False when it has no room there: then it belongs into a `line` below.
pub fn help(ui: &mut Ui, text: &str) -> bool {
    let ok = wide(ui, text, small()) <= ui.available_width();
    if ok { controls::hint(ui, text); }
    ok
}
/// A line of its own under a row of tools, as high as its words need.
pub fn line(ui: &mut Ui, mark: Option<(Icon, Color32)>, text: &str) {
    let c = colors();
    let left = if mark.is_some() { 30.0 } else { 12.0 };
    let high = ui.painter().layout(text.into(), small(), c.text, ui.available_width() - left - 8.0).size().y;
    let r = Rect::from_min_size(ui.available_rect_before_wrap().min, vec2(ui.available_width(), high + 11.0));
    ui.advance_cursor_after_rect(r);
    ui.add_space(-ui.spacing().item_spacing.y);
    ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, c.line));
    if let Some((icon, ink)) = mark { icon.paint(ui.painter(), pos2(r.left() + 17.0, r.center().y), 14.0, ink) }
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("line", text)).max_rect(Rect::from_min_max(pos2(r.left() + left, r.top()), pos2(r.right() - 8.0, r.bottom()))).layout(Layout::left_to_right(Align::Center)));
    u.add(egui::Label::new(RichText::new(text).font(small()).color(if mark.is_some() { c.text } else { c.muted })).wrap());
}

/// One of a row of small buttons.
pub struct Chip { pub icon: Icon, pub text: String, pub count: usize, pub on: bool, pub ink: Color32, pub hint: String }
fn chip_width(ui: &Ui, icon: bool, text: &str, count: usize) -> f32 { wide(ui, text, small()) + if icon { 17.0 } else { 0.0 } + if count == 0 { 18.0 } else { 24.0 + wide(ui, &count.to_string(), small()) } }
/// Which of these fit into the room. They keep their places: a button must not jump away from the
/// mouse. When there is no room for all, `more` is kept free for the button with the rest, and the
/// chosen ones are always in sight.
fn fitting(widths: &[f32], chosen: &[usize], room: f32, more: f32) -> Vec<usize> {
    if widths.iter().sum::<f32>() <= room { return (0..widths.len()).collect() }
    let mut room = room - more - chosen.iter().map(|i| widths[*i]).sum::<f32>();
    (0..widths.len()).filter(|i| chosen.contains(i) || room >= 0.0 && { room -= widths[*i]; room >= 0.0 }).collect()
}
/// A row of small buttons, and the number of the one that was clicked. A line stands before number
/// `second`, where the second group begins. `keep`: room for something at the right. What has no room
/// is in a menu at the end.
pub fn chips(ui: &mut Ui, all: &[Chip], second: usize, keep: f32) -> Option<usize> {
    let gap = ui.spacing().item_spacing.x;
    let widths: Vec<f32> = all.iter().map(|c| chip_width(ui, c.icon != Icon::None, &c.text, c.count) + gap).collect();
    let chosen: Vec<usize> = (0..all.len()).filter(|i| all[*i].on).collect();
    let room = ui.available_width() + gap - keep - if second < all.len() { 13.0 + gap } else { 0.0 };
    let shown = fitting(&widths, &chosen, room, chip_width(ui, false, "88 more", 0) + gap);
    let mut out = None;
    let mut parted = second == 0;
    for &i in &shown {
        if i >= second && !parted {
            parted = true;
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
            ui.painter().rect_filled(r, 0, colors().line_strong);
            ui.add_space(6.0);
        }
        let x = &all[i];
        let mut r = chip(ui, x.icon, &x.text, x.count, x.on, x.ink);
        if !x.hint.is_empty() { r = r.on_hover_text(&x.hint) }
        if r.clicked() { out = Some(i) }
    }
    let rest: Vec<usize> = (0..all.len()).filter(|i| !shown.contains(i)).collect();
    if !rest.is_empty() {
        let r = chip(ui, Icon::None, &format!("{} more", rest.len()), 0, false, colors().accent);
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(200.0);
            for (n, &i) in rest.iter().enumerate() {
                if n > 0 && i >= second && rest[n - 1] < second { menu::separator(ui) }
                let x = &all[i];
                if menu::item(ui, if x.icon == Icon::None { Icon::Filter } else { x.icon }, &x.text, &if x.count > 0 { x.count.to_string() } else { x.hint.clone() }).clicked() { out = Some(i) }
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fitting;
    #[test]
    fn what_fits_into_a_row() {
        let w = [50.0, 60.0, 70.0, 80.0];
        assert_eq!(fitting(&w, &[0], 260.0, 40.0), [0, 1, 2, 3], "all of them, to the last point");
        assert_eq!(fitting(&w, &[0], 259.0, 40.0), [0, 1, 2], "50 + 60 + 70 and the button for the rest");
        assert_eq!(fitting(&w, &[3], 259.0, 40.0), [0, 1, 3], "the chosen one is in sight, at its place");
        assert_eq!(fitting(&w, &[0, 3], 230.0, 40.0), [0, 1, 3], "two chosen ones");
        assert_eq!(fitting(&w, &[1], 60.0, 40.0), [1], "also when there is hardly any room");
        // A small one does not go before a large one that had no room: the order would say something wrong.
        assert_eq!(fitting(&[50.0, 200.0, 10.0], &[], 150.0, 40.0), [0]);
        assert_eq!(fitting(&[], &[], 100.0, 40.0), [0usize; 0]);
    }
}
