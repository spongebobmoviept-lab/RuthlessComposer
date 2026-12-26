//! Panes next to each other with lines you can drag. The sizes are remembered between runs.
use crate::theme::colors;
use egui::{CornerRadius, CursorIcon, Id, LayerId, Order, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! { static SIZES: RefCell<BTreeMap<String, f32>> = const { RefCell::new(BTreeMap::new()) }; }
/// Every pane size, to save with the settings.
pub fn export() -> BTreeMap<String, f32> { SIZES.with_borrow(|s| s.clone()) }
pub fn import(all: BTreeMap<String, f32>) { SIZES.set(all) }

/// How wide (or high) a pane is.
#[derive(Clone, Copy, Debug)]
pub enum Size {
    /// Starts with this size and the user can change it. The second number is the smallest.
    Fixed(f32, f32),
    /// Takes what is left, at least this much.
    Rest(f32),
}

/// Divide the space that is left into columns. Give the rectangles to [`pane`]:
///
/// ```ignore
/// let [tree, main, side] = split::columns(ui, "system", [Size::Fixed(320.0, 200.0), Size::Rest(300.0), Size::Fixed(300.0, 200.0)]);
/// split::pane(ui, tree, |ui| self.tree(ui));
/// ```
pub fn columns<const N: usize>(ui: &mut Ui, id: &str, sizes: [Size; N]) -> [Rect; N] { divide(ui, id, sizes, true) }
pub fn rows<const N: usize>(ui: &mut Ui, id: &str, sizes: [Size; N]) -> [Rect; N] { divide(ui, id, sizes, false) }

fn divide<const N: usize>(ui: &mut Ui, id: &str, sizes: [Size; N], across: bool) -> [Rect; N] {
    let all = ui.available_rect_before_wrap();
    ui.advance_cursor_after_rect(all);
    let total = if across { all.width() } else { all.height() } - (N - 1) as f32;
    let name = |i: usize| format!("{id}.{i}");
    let least = |s: Size| match s { Size::Fixed(_, m) | Size::Rest(m) => m };
    let mut w = sizes.map(|s| if let Size::Fixed(d, _) = s { d } else { 0.0 });
    for i in 0..N { if let Size::Fixed(..) = sizes[i] && let Some(v) = SIZES.with_borrow(|s| s.get(&name(i)).copied()) { w[i] = v } }
    // The handles: moving one changes the fixed pane next to it.
    let place = |w: &[f32; N]| {
        let fixed: f32 = (0..N).filter(|&i| matches!(sizes[i], Size::Fixed(..))).map(|i| w[i]).sum();
        let rests = (0..N).filter(|&i| matches!(sizes[i], Size::Rest(_))).count().max(1) as f32;
        let mut out = *w;
        for i in 0..N { if let Size::Rest(m) = sizes[i] { out[i] = ((total - fixed) / rests).max(m) } }
        // Too little room: the fixed panes give way, the largest first, down to their smallest.
        let mut over = out.iter().sum::<f32>() - total;
        while over > 0.5 {
            let Some(i) = (0..N).filter(|&i| matches!(sizes[i], Size::Fixed(..)) && out[i] > least(sizes[i]) + 0.5).max_by(|&a, &b| out[a].total_cmp(&out[b])) else { break };
            let cut = over.min(out[i] - least(sizes[i])).min(20.0); out[i] -= cut; over -= cut;
        }
        out
    };
    let shown = place(&w);
    let c = colors();
    let mut at = if across { all.left() } else { all.top() };
    let mut out = [Rect::NOTHING; N];
    for i in 0..N {
        let end = if i + 1 == N { if across { all.right() } else { all.bottom() } } else { at + shown[i] };
        out[i] = if across { Rect::from_min_max(pos2(at, all.top()), pos2(end, all.bottom())) } else { Rect::from_min_max(pos2(all.left(), at), pos2(all.right(), end)) };
        if i + 1 < N {
            let bar = if across { Rect::from_center_size(pos2(end + 0.5, all.center().y), vec2(7.0, all.height())) } else { Rect::from_center_size(pos2(all.center().x, end + 0.5), vec2(all.width(), 7.0)) };
            let r = ui.interact(bar, ui.scope_id().with((id, "split", i)), Sense::click_and_drag());
            let hot = r.hovered() || r.dragged();
            if hot { ui.ctx().set_cursor_icon(if across { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical }); }
            let line = Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { c.accent } else { c.line });
            if across { ui.painter().vline(end + 0.5, all.y_range(), line); } else { ui.painter().hline(all.x_range(), end + 0.5, line); }
            // A small dotted grip in the middle says that the line can be moved.
            // Over the panes, which paint their ground after this, and under every menu and window.
            let over = if ui.layer_id().order == Order::Background { ui.ctx().layer_painter(LayerId::new(Order::Middle, Id::unique("split grips"))).with_clip_rect(ui.clip_rect()) } else { ui.painter().clone() };
            for n in -1..=1 { let d = n as f32 * 6.0; over.circle_filled(bar.center() + if across { vec2(0.0, d) } else { vec2(d, 0.0) }, 1.7, if hot { c.accent } else { c.line_strong }); }
            let left = matches!(sizes[i], Size::Fixed(..));
            let k = if left { i } else { i + 1 };
            if r.dragged() && matches!(sizes[k], Size::Fixed(..)) {
                let d = if across { r.drag_delta().x } else { r.drag_delta().y } * if left { 1.0 } else { -1.0 };
                let mut next = shown; next[k] = (shown[k] + d).clamp(least(sizes[k]), total * 0.8);
                SIZES.with_borrow_mut(|s| s.insert(name(k), next[k]));
            }
            if r.double_clicked() { SIZES.with_borrow_mut(|s| s.remove(&name(k))); }
        }
        at = end + 1.0;
    }
    out
}

/// Draw one pane: its background, and nothing outside its rectangle.
pub fn pane<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.painter().rect_filled(rect, CornerRadius::ZERO, colors().pane);
    // Its own ids, so two panes may hold the same kind of list.
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let mut u = ui.new_child(UiBuilder::new().id_salt(("pane", id)).max_rect(rect));
    u.shrink_clip_rect(rect);
    add(&mut u)
}
