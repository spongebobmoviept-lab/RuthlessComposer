//! What a pane shows when it has nothing to show yet.
use crate::controls::{button, hint};
use crate::icon::Icon;
use crate::theme::{colors, semibold, sizes};
use egui::{Align, FontId, Layout, RichText, Ui, UiBuilder, vec2};

fn middle(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    let r = ui.available_rect_before_wrap();
    let inner = egui::Rect::from_center_size(r.center() - vec2(0.0, r.height() * 0.08), vec2((r.width() - 32.0).min(380.0), height.min(r.height())));
    let mut u = ui.new_child(UiBuilder::new().id_salt("state").max_rect(inner).layout(Layout::top_down(Align::Center)));
    add(&mut u);
    ui.advance_cursor_after_rect(r);
}
/// Reading for the first time. Appears after a moment, so quick answers do not flicker.
pub fn loading(ui: &mut Ui, text: &str) {
    let id = ui.scope_id().with("loading");
    let now = ui.input(|i| i.time);
    let (since, last) = ui.data(|d| d.get_temp::<(f64, f64)>(id)).filter(|(_, last)| now - last < 0.5).unwrap_or((now, now));
    let _ = last;
    ui.data_mut(|d| d.insert_temp(id, (since, now)));
    if now - since < 0.15 { ui.ctx().request_repaint_after(std::time::Duration::from_millis(40)); let r = ui.available_rect_before_wrap(); ui.advance_cursor_after_rect(r); return }
    middle(ui, 90.0, |ui| { let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover()); spinner(ui, r.center(), 22.0); ui.add_space(8.0); hint(ui, text); });
}
/// Nothing here, and what to do about it.
pub fn empty(ui: &mut Ui, icon: Icon, title: &str, text: &str) {
    let c = colors();
    middle(ui, 130.0, |ui| {
        icon.show_with(ui, 32.0, c.faint);
        ui.add_space(6.0);
        ui.label(RichText::new(title).font(FontId::new(sizes().font + 1.0, semibold())).color(c.text));
        if !text.is_empty() { ui.add(egui::Label::new(RichText::new(text).font(crate::theme::small()).color(c.muted)).wrap()); }
    });
}
/// Nothing here, and the buttons that change that. Answers which one was pressed.
pub fn offer(ui: &mut Ui, icon: Icon, title: &str, text: &str, ways: &[(Icon, &str)]) -> Option<usize> {
    let c = colors();
    let mut hit = None;
    middle(ui, 170.0, |ui| {
        icon.show_with(ui, 32.0, c.faint);
        ui.add_space(6.0);
        ui.label(RichText::new(title).font(FontId::new(sizes().font + 1.0, semibold())).color(c.text));
        if !text.is_empty() { ui.add(egui::Label::new(RichText::new(text).font(crate::theme::small()).color(c.muted)).wrap()); }
        ui.add_space(6.0);
        for (i, (icon, label)) in ways.iter().enumerate() { if button(ui, *icon, label).clicked() { hit = Some(i) } }
    });
    hit
}
/// What a list without rows says, near its top, on as many lines as it needs.
pub(crate) fn no_rows(painter: &egui::Painter, area: egui::Rect, text: String) {
    let c = colors();
    let mut job = egui::text::LayoutJob::simple(text, crate::theme::body(), c.muted, (area.width() - 32.0).clamp(60.0, 420.0));
    job.halign = Align::Center;
    let g = painter.layout_job(job);
    painter.galley(area.center_top() + vec2(0.0, 32.0), g, c.muted);
}
/// Something went wrong: plain words, and a button to try again. True when it was pressed.
pub fn error(ui: &mut Ui, title: &str, text: &str) -> bool {
    let c = colors();
    let mut again = false;
    middle(ui, 170.0, |ui| {
        Icon::Error.show_with(ui, 32.0, c.danger);
        ui.add_space(6.0);
        ui.label(RichText::new(title).font(FontId::new(sizes().font + 1.0, semibold())).color(c.strong));
        ui.add(egui::Label::new(RichText::new(crate::say::no_number(text)).color(c.muted)).wrap().selectable(true));
        ui.add_space(6.0);
        again = button(ui, Icon::Refresh, "Try again").clicked();
    });
    again
}
/// A coloured line at the top of a pane: a warning, something to know.
pub fn note(ui: &mut Ui, icon: Icon, text: &str) {
    let ink = icon.hue();
    egui::Frame::new().fill(ink.gamma_multiply(0.13)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_top(|ui| { icon.show_with(ui, sizes().icon, ink); ui.add(egui::Label::new(crate::say::no_number(text)).wrap().selectable(true)); });
    });
}
/// Three dots that move: something runs, next to a button or a row.
pub fn busy(ui: &mut Ui) { let z = sizes().icon - 1.0; let (r, _) = ui.allocate_exact_size(egui::vec2(z, z), egui::Sense::hover()); spinner(ui, r.center(), z) }
/// A turning arc. Not egui's: that one draws the whole window as often as the computer can, which
/// is a full core for as long as something runs. This one asks for 25 pictures a second.
pub fn spinner(ui: &Ui, at: egui::Pos2, size: f32) {
    let t = ui.input(|i| i.time) as f32 * 4.5;
    let r = size / 2.0 - 1.5;
    let points = (0..=20).map(|i| at + r * egui::Vec2::angled(t + i as f32 * 0.21)).collect();
    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(2.0, colors().accent)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
}
