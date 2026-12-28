//! Scrolling for lists that draw only the rows on screen, and a scroll area that keeps working
//! while something is held.
use crate::drag;
use crate::theme::colors;
use egui::{CornerRadius, Rect, ScrollArea, Sense, Ui, Vec2, pos2, vec2};

/// The scroll position of a list with rows of one height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rows {
    pub offset: f32,
    /// Row to bring into view on the next frame.
    want: Option<usize>,
}
impl Rows {
    /// Bring a row into view.
    pub fn reveal(&mut self, row: usize) { self.want = Some(row) }
    /// Take the wheel and the edges into account; returns the rows to draw.
    pub fn begin(&mut self, ui: &Ui, area: Rect, count: usize, row_h: f32) -> std::ops::Range<usize> {
        let max = (count as f32 * row_h - area.height()).max(0.0);
        if ui.rect_contains_pointer(area) && max > 0.0 {
            // The wheel is used up here, so a scroll area around this list stays still.
            self.offset -= ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
        }
        self.offset += drag::edge_scroll(ui, area);
        if let Some(row) = self.want.take() {
            let y = row as f32 * row_h;
            if y < self.offset { self.offset = y } else if y + row_h > self.offset + area.height() { self.offset = y + row_h - area.height() }
        }
        self.offset = self.offset.clamp(0.0, max);
        let first = (self.offset / row_h) as usize;
        first.min(count)..(first + (area.height() / row_h) as usize + 2).min(count)
    }
    /// Upper edge of a row on screen.
    pub fn top(&self, area: Rect, row: usize, row_h: f32) -> f32 { area.top() + row as f32 * row_h - self.offset }
    /// What the bar takes of the width at the right edge, when these rows need one: nothing else is drawn there.
    pub fn bar_room(area: Rect, count: usize, row_h: f32) -> f32 { if count as f32 * row_h > area.height() { 11.0 } else { 0.0 } }
    /// The bar at the right edge, in the room of [`Rows::bar_room`]. Draw it after the rows. It is there as long as the list goes on, also while the pointer is
    /// somewhere else: without it a list that is cut off looks like a whole one.
    pub fn bar(&mut self, ui: &mut Ui, area: Rect, count: usize, row_h: f32) {
        let max = (count as f32 * row_h - area.height()).max(0.0);
        if max <= 0.0 { return }
        let track = Rect::from_min_max(pos2(area.right() - 11.0, area.top()), area.max);
        let h = (area.height() * area.height() / (area.height() + max)).max(28.0);
        let free = area.height() - h;
        let r = ui.interact(track, ui.scope_id().with("scrollbar"), Sense::click_and_drag());
        if let Some(p) = r.interact_pointer_pos() && r.is_pointer_button_down_on() {
            let y = track.top() + free * self.offset / max;
            if r.dragged() { self.offset += r.drag_delta().y * max / free }
            else if p.y < y || p.y > y + h { self.offset = (p.y - track.top() - h / 2.0) * max / free }
            self.offset = self.offset.clamp(0.0, max);
        }
        let hot = r.hovered() || r.dragged();
        let c = colors();
        let w = if hot { 8.0 } else { 5.0 };
        let y = track.top() + free * self.offset / max;
        ui.painter_at(area).rect_filled(Rect::from_min_size(pos2(track.right() - w - 2.0, y), Vec2::new(w, h)), CornerRadius::same(4), if hot { c.faint } else { c.line_strong });
    }
}

/// For what cannot be narrower, like a table of switches: when it is wider than the pane it goes sideways, and a bar under it says so.
pub fn across<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    // The bar has a place of its own: it does not lie on the last row.
    let out = ui.scope(|ui| { ui.spacing_mut().scroll = egui::style::ScrollStyle { foreground_color: true, ..egui::style::ScrollStyle::solid() }; ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, add) }).inner;
    if out.content_size.x > out.inner_rect.width() + 0.5 { note(ui, "kit_across", out.inner_rect) }
    out.inner
}
fn note(ui: &Ui, what: &'static str, r: Rect) {
    let n = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| { let v = d.get_temp_mut_or_default::<(u64, Vec<Rect>)>(egui::Id::unique(what)); if v.0 != n { *v = (n, vec![]) } v.1.push(r) });
}
fn noted(ctx: &egui::Context, what: &'static str) -> Vec<Rect> {
    let n = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, Vec<Rect>)>(egui::Id::unique(what))).filter(|v| v.0 + 1 >= n).map(|v| v.1).unwrap_or_default()
}
/// Where something goes sideways in the last picture. For tests.
pub fn goes_across(ctx: &egui::Context) -> Vec<Rect> { noted(ctx, "kit_across") }
/// Where a bar at the right edge says that a page goes on. For tests.
pub fn goes_down(ctx: &egui::Context) -> Vec<Rect> { noted(ctx, "kit_down") }

/// A scroll area for forms and mixed content. Use this one, not egui's: it also scrolls by itself
/// when something is held near its edge.
pub fn scroll<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let area = ui.available_rect_before_wrap();
    let by = drag::edge_scroll(ui, area);
    let out = ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        if by != 0.0 { ui.scroll_with_delta_animation(vec2(0.0, -by), egui::style::ScrollAnimation::none()) }
        add(ui)
    });
    if out.content_size.y > out.inner_rect.height() + 0.5 { note(ui, "kit_down", out.inner_rect) }
    out.inner
}
