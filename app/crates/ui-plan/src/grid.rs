//! Boxes of different heights side by side, without holes between them.
use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, CornerRadius, FontId, Galley, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use kit::theme::{body, colors, semibold, sizes, small};
use kit::{Icon, controls};
use std::sync::Arc;

pub const GAP: f32 = 12.0;
/// The height of the title of a box.
pub const HEAD: f32 = 36.0;

/// Every box goes into the column that ends highest. `tall` says how high it is, `wide` how narrow a column may be.
pub fn grid<T>(ui: &mut Ui, all: impl IntoIterator<Item = T>, wide: f32, tall: impl Fn(&T) -> f32, mut draw: impl FnMut(&mut Ui, Rect, T)) {
    let area = ui.available_rect_before_wrap();
    let n = ((area.width() + GAP) / (wide + GAP)).floor().max(1.0) as usize;
    let w = ((area.width() - GAP * (n - 1) as f32) / n as f32).floor();
    let mut ends = vec![area.top(); n];
    for x in all {
        let i = (0..n).min_by(|a, b| ends[*a].total_cmp(&ends[*b])).unwrap_or(0);
        let r = Rect::from_min_size(pos2(area.left() + i as f32 * (w + GAP), ends[i]), vec2(w, tall(&x)));
        ends[i] = r.bottom() + GAP;
        if ui.is_rect_visible(r) { draw(ui, r, x) }
    }
    let end = ends.into_iter().fold(area.top(), f32::max);
    ui.advance_cursor_after_rect(Rect::from_min_max(area.min, pos2(area.right(), end.max(area.top()))));
}

/// The box itself with its title: an icon, the name, and a quiet word at the right.
pub fn plate(ui: &Ui, r: Rect, icon: Icon, title: &str, side: &str) {
    let (c, z) = (colors(), sizes());
    let p = ui.painter();
    p.rect(r, CornerRadius::same(8), c.raised, Stroke::new(1.0, c.line), StrokeKind::Inside);
    let y = r.top() + HEAD / 2.0;
    icon.paint(p, pos2(r.left() + 18.0, y), z.icon, icon.hue());
    let s = cut(ui, side, small(), c.faint, r.width() * 0.4);
    p.galley(pos2(r.right() - 12.0 - s.size().x, y - s.size().y / 2.0), s.clone(), c.faint);
    let g = cut(ui, title, FontId::new(z.font, semibold()), c.strong, r.width() - 56.0 - s.size().x);
    p.galley(pos2(r.left() + 34.0, y - g.size().y / 2.0), g, c.strong);
    ui.painter().hline(r.x_range().shrink(1.0), r.top() + HEAD - 1.0, Stroke::new(1.0, c.line));
}

/// One line of text, cut off with "…" where there is no more room.
pub fn cut(ui: &Ui, text: &str, font: FontId, ink: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, ink);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}
/// The same, drawn at once: from `x`, in the middle of the height of `r`. Answers where it ends.
pub fn put(ui: &Ui, r: Rect, x: f32, text: &str, ink: Color32, width: f32) -> f32 {
    let g = cut(ui, text, body(), ink, width);
    let at = pos2(x, r.center().y - g.size().y / 2.0);
    let end = x + g.size().x;
    ui.painter().galley(at, g, ink);
    end
}

/// A title above a group of boxes, with a quiet word behind it.
pub fn group(ui: &mut Ui, title: &str, side: &str) { group_at(ui, title, side); }
/// The same, and where it stands.
pub fn group_at(ui: &mut Ui, title: &str, side: &str) -> Rect {
    let r = ui.horizontal(|ui| { ui.label(egui::RichText::new(title).font(FontId::new(sizes().title, semibold())).color(colors().strong)); controls::hint(ui, side); }).response.rect;
    ui.add_space(2.0);
    r
}
