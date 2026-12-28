//! Tabs. Holding something over a tab opens it, with the drag still going.
use crate::drag;
use crate::theme::{body, body_medium, colors, sizes};
use egui::{CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};

/// `tabs(ui, "detail", &mut self.tab, &[(Tab::Properties, "Properties"), (Tab::Actions, "Actions")])`.
/// Returns true when another tab was opened. Too many to fit: they become narrower.
pub fn tabs<T: PartialEq + Clone>(ui: &mut Ui, id: &str, now: &mut T, all: &[(T, &str)]) -> bool { tabs_with(ui, id, now, &all.iter().map(|(t, s)| (t.clone(), *s, "")).collect::<Vec<_>>()) }
/// The same with one sentence for each tab, shown when the pointer rests on it. Empty: nothing to say.
pub fn tabs_with<T: PartialEq + Clone>(ui: &mut Ui, id: &str, now: &mut T, all: &[(T, &str, &str)]) -> bool {
    let (c, z) = (colors(), sizes());
    let bar = Rect::from_min_size(ui.available_rect_before_wrap().min, vec2(ui.available_width(), z.bar - 4.0));
    ui.advance_cursor_after_rect(bar);
    ui.add_space(-ui.spacing().item_spacing.y);
    let p = ui.painter_at(bar.expand2(vec2(0.0, 1.0)));
    p.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, c.line));
    // In a narrow place the space between the names goes first, then the letters get a little smaller. Dots come last.
    let long: Vec<f32> = all.iter().map(|(_, s, _)| p.layout_no_wrap(s.to_string(), body_medium(), c.text).size().x).collect();
    let (room, names, n) = (bar.width() - 8.0, long.iter().sum::<f32>().max(1.0), all.len().max(1) as f32);
    let gap = ((room - names) / n).clamp(8.0, 24.0);
    let small = ((room - gap * n) / names).clamp(0.84, 1.0);
    let font = |f: egui::FontId| egui::FontId::new(f.size * small, f.family);
    let want: Vec<f32> = long.iter().map(|w| w * small + gap).collect();
    let squeeze = (room / want.iter().sum::<f32>()).min(1.0);
    let mut x = bar.left() + 4.0;
    let mut changed = false;
    for ((v, s, tip), w) in all.iter().zip(want) {
        let r = Rect::from_min_size(pos2(x, bar.top()), vec2(w * squeeze, bar.height()));
        x = r.right();
        let on = v == now;
        let me = ui.scope_id().with((id, *s));
        let resp = ui.interact(r, me, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *s));
        if resp.hovered() && !on { p.rect_filled(r.shrink2(vec2(2.0, 4.0)), CornerRadius::same(5), c.row_hover); }
        let ink = if on { c.strong } else if resp.hovered() { c.text } else { c.muted };
        let g = p.layout_job(crate::tree::marked(s, "", font(if on { body_medium() } else { body() }), ink, r.width() - gap.min(10.0) * 0.6));
        let at = r.center() - g.size() / 2.0;
        // Too narrow for its name: the name is told whole, before the sentence.
        let told = if !g.elided { tip.to_string() } else if tip.is_empty() { s.to_string() } else { format!("{s}\n{tip}") };
        p.galley(at, g, ink);
        if on { p.rect_filled(Rect::from_min_max(pos2(r.left() + 9.0, bar.bottom() - 2.5), pos2(r.right() - 9.0, bar.bottom())), CornerRadius::same(1), c.accent); }
        if resp.has_focus() { p.rect_stroke(r.shrink(3.0), CornerRadius::same(4), Stroke::new(1.5, c.focus), egui::StrokeKind::Inside); }
        if (resp.clicked() || drag::rests_on(ui, me, r)) && !on { *now = v.clone(); changed = true }
        if !told.is_empty() { resp.on_hover_text(told); }
    }
    changed
}
