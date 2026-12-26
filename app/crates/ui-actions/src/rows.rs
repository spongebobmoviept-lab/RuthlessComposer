//! The list of what the selected thing can do, the way Composer shows it: every row stays where it is, and what the
//! picked one needs opens right under it. Nothing above a row ever moves it, so the second click of a double click
//! always lands on the same row.
use egui::{CornerRadius, EventFilter, Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use kit::{Icon, Node, Tree, colors, controls, sizes, theme};

/// So long the row under the pointer keeps its place after a click: a second click may still come.
const STILL: f64 = 0.65;

/// What the drawing remembers. Which row is selected, and the words that are looked for, are in the `Tree`.
#[derive(Default)]
pub struct Rows {
    offset: f32,
    /// The row the last frame showed as selected, and how high its fields were.
    was: Option<i64>,
    high: f32,
    /// The fields of the row before: their room stays for a moment, or the row that was just clicked would jump up.
    gone: Option<(i64, f32, f64)>,
    /// The row was picked with the pointer: it stays under it for a moment.
    held: bool,
    /// Bring the row and its fields into view, not before this moment.
    show: Option<f64>,
}
#[derive(Default)]
pub struct Out { /** Double click or Enter. */ pub activated: bool, /** This row was picked up. */ pub lifted: Option<i64>, pub focused: bool }

impl Rows {
    pub fn top(&mut self) { *self = Rows::default() }
    /// `seen`: the rows that are shown. `form`: draws what the selected row needs.
    pub fn show(&mut self, ui: &mut Ui, list: &mut Tree, nodes: &[Node], seen: &[usize], form: impl FnOnce(&mut Ui)) -> Out {
        let (c, z) = (colors(), sizes());
        let area = ui.available_rect_before_wrap();
        let me = ui.scope_id().with("actions");
        let whole = ui.interact(area, me, Sense::click());
        whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tree, true, "Actions"));
        if whole.clicked() { ui.memory_mut(|m| m.request_focus(me)) }
        let mut out = Out { focused: ui.memory(|m| m.has_focus(me)), ..Default::default() };
        let now = ui.input(|i| i.time);
        let can: Vec<i64> = seen.iter().map(|i| &nodes[*i]).filter(|n| n.depth > 0).map(|n| n.id).collect();
        if out.focused {
            ui.memory_mut(|m| m.set_focus_lock_filter(me, EventFilter { vertical_arrows: true, ..Default::default() }));
            let step = ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowDown) as i32 - i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowUp) as i32);
            if step != 0 && !can.is_empty() {
                let at = list.one().and_then(|s| can.iter().position(|i| *i == s)).map_or(0, |a| (a as i32 + step).clamp(0, can.len() as i32 - 1) as usize);
                list.select(can[at]);
            }
            if list.one().is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) { out.activated = true }
        }
        if self.was != list.one() {
            let wait = if std::mem::take(&mut self.held) { STILL } else { 0.0 };
            if let Some(old) = self.was { self.gone = Some((old, self.high, now + wait)) }
            (self.was, self.high) = (list.one(), 0.0);
            self.show = Some(now + wait);
        }
        let mut shift = 0.0;
        if let Some((_, h, until)) = self.gone { if now >= until {
            // The room closes. When it was above the selected row, the list goes along, so the row stays under the pointer.
            let at = |id| seen.iter().position(|i| nodes[*i].id == id);
            if let (Some(a), Some(b)) = (self.gone.and_then(|g| at(g.0)), self.was.and_then(at)) && a < b { shift = h }
            self.gone = None;
        } else { ui.ctx().request_repaint_after_secs((until - now) as f32) } }
        let mut form = Some(form);
        let mut picked = None;
        let mut spot: Option<Rect> = None;
        let by = kit::drag::edge_scroll(ui, area);
        let due = self.show.is_some_and(|t| t <= now);
        if let Some(t) = self.show && !due { ui.ctx().request_repaint_after_secs((t - now) as f32) }
        let r = egui::ScrollArea::vertical().id_salt("actions").auto_shrink([false, false]).vertical_scroll_offset((self.offset - shift + by).max(0.0)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            for i in seen {
                let n = &nodes[*i];
                let (r, _) = ui.allocate_exact_size(vec2(w, z.row), Sense::hover());
                let on = list.selected.contains(&n.id);
                if on { spot = Some(r) }
                if ui.is_rect_visible(r) {
                    let resp = ui.interact(r, me.with(n.id), if n.depth > 0 { Sense::click_and_drag() } else { Sense::hover() });
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, true, on, &n.label));
                    let p = ui.painter();
                    if on { p.rect_filled(r, CornerRadius::ZERO, if out.focused { c.select } else { c.select_idle }); } else if resp.hovered() && n.depth > 0 { p.rect_filled(r, CornerRadius::ZERO, c.row_hover); }
                    let ink = if on && out.focused { c.select_text } else if n.depth == 0 { c.muted } else if n.muted { c.faint } else { c.text };
                    let mut x = r.left() + 10.0 + if n.depth > 0 { 8.0 } else { 0.0 };
                    if n.icon != Icon::None { n.icon.paint(p, pos2(x + z.icon / 2.0, r.center().y), z.icon, if on && out.focused { ink } else if n.muted { c.faint } else { n.icon.hue() }); x += z.icon + 8.0 }
                    let mut right = r.right() - 12.0;
                    if !n.detail.is_empty() {
                        let g = p.layout_job(text(&n.detail, "", theme::small(), if on && out.focused { ink } else { c.faint }, (w * 0.45).max(40.0)));
                        right -= g.size().x;
                        p.galley(pos2(right, r.center().y - g.size().y / 2.0), g, ink);
                        right -= 10.0;
                    }
                    let g = p.layout_job(text(&n.label, if n.depth > 0 { &list.filter } else { "" }, if n.depth == 0 { theme::small() } else { theme::body() }, ink, right - x));
                    let cut = g.elided;
                    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, ink);
                    if n.depth > 0 {
                        if resp.clicked() { picked = Some(n.id); ui.memory_mut(|m| m.request_focus(me)) }
                        if controls::twice(&resp) { out.activated = true }
                        if resp.drag_started_by(egui::PointerButton::Primary) { out.lifted = Some(n.id) }
                    }
                    if cut { resp.on_hover_text(&n.label); }
                }
                if on && let Some(f) = form.take() {
                    // What needs nothing takes no room.
                    let (top, bottom) = if self.high > 0.5 { (4, 6) } else { (0, 0) };
                    let f = egui::Frame::new().fill(c.pane).inner_margin(egui::Margin { left: 14, right: 10, top, bottom }).show(ui, |ui| { ui.set_width(ui.available_width()); ui.spacing_mut().item_spacing.y = 5.0; ui.push_id(n.id, |ui| f(ui)); }).response.rect;
                    if f.height() > 0.5 { ui.painter().vline(f.left() + 2.0, f.y_range(), Stroke::new(3.0, c.accent)); }
                    if self.high < 0.5 && f.height() > 0.5 { ui.ctx().request_repaint() }
                    self.high = f.height();
                    spot = Some(f.union(spot.unwrap_or(f)));
                }
                if let Some((id, h, _)) = self.gone && id == n.id && !on { ui.allocate_exact_size(vec2(w, h), Sense::hover()); }
            }
        });
        self.offset = r.state.unclamped_offset().y;
        // The row with everything it needs: as much of it as there is room for, and the row itself always.
        if due && let Some(s) = spot {
            let view = r.inner_rect;
            let down = (s.bottom() - view.bottom()).max(0.0).min((s.top() - view.top()).max(0.0));
            self.offset = (self.offset + if s.top() < view.top() { s.top() - view.top() } else { down }).max(0.0);
            self.show = None;
            ui.ctx().request_repaint();
        }
        if let Some(id) = picked && list.one() != Some(id) { list.select(id); self.held = true; ui.ctx().request_repaint() }
        if let Some(id) = out.lifted { list.select(id) }
        out
    }
}

/// One row of text with the words that were looked for marked, cut at `width`.
fn text(s: &str, find: &str, font: egui::FontId, ink: egui::Color32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob { wrap: egui::text::TextWrapping::truncate_at_width(width.max(10.0)), ..Default::default() };
    let plain = egui::TextFormat { font_id: font, color: ink, ..Default::default() };
    let low = s.to_lowercase();
    let mut on = vec![false; s.len()];
    if low.len() == s.len() { for w in find.to_lowercase().split_whitespace() { for (i, m) in low.match_indices(w) { on[i..i + m.len()].fill(true) } } }
    let mut from = 0;
    for (i, _) in s.char_indices().skip(1).chain([(s.len(), ' ')]) {
        if i < s.len() && on[i] == on[from] { continue }
        if i > from { job.append(&s[from..i], 0.0, if on[from] { egui::TextFormat { background: colors().mark, ..plain.clone() } } else { plain.clone() }) }
        from = i;
    }
    job
}
