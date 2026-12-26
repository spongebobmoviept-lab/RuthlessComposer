//! The one drag of the program. Everything that can be picked up is a [`Held`]; every list, tab
//! and pane asks here what is being held over it.
//!
//! Why not egui's own drag and drop: a held row that scrolls away stops existing for egui, and its
//! scroll areas ignore the wheel while a widget is dragged. Here the thing held belongs to nobody:
//! picking it up tells egui to let go, so wheel, trackpad, edges, tabs and closed branches all
//! keep working until the button comes up.
use crate::icon::Icon;
use crate::theme::{body_medium, colors};
use egui::{Context, CornerRadius, CursorIcon, Id, Key, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::any::Any;
use std::sync::Arc;

/// What is being carried.
#[derive(Clone)]
pub struct Held {
    /// What sort of thing: `"item"`, `"driver"`, `"step"`, `"action"`. Targets look at this first.
    pub kind: &'static str,
    pub ids: Vec<i64>,
    /// Shown next to the pointer. For several things say how many: see [`Held::new`].
    pub label: String,
    pub icon: Icon,
    /// Anything the target needs that is not an id (a whole action, a driver file).
    pub data: Option<Arc<dyn Any + Send + Sync>>,
}
impl Held {
    pub fn new(kind: &'static str, ids: Vec<i64>, name: &str, icon: Icon) -> Held {
        let label = if ids.len() > 1 { format!("{} items", ids.len()) } else { name.to_string() };
        Held { kind, ids, label, icon, data: None }
    }
    pub fn with<T: Any + Send + Sync>(mut self, data: T) -> Held { self.data = Some(Arc::new(data)); self }
    pub fn data<T: Any + Send + Sync>(&self) -> Option<&T> { self.data.as_ref()?.downcast_ref() }
}

#[derive(Clone, Default)]
struct State {
    held: Option<Arc<Held>>,
    /// Lifted in this frame: the button is still going down.
    fresh: bool,
    /// What the target under the pointer said this frame.
    verdict: Option<Result<(), String>>,
    /// What the pointer rests on, since when.
    dwell: Option<(Id, f64)>,
    dwell_seen: bool,
}
fn with<R>(ctx: &Context, f: impl FnOnce(&mut State) -> R) -> R { ctx.data_mut(|d| f(d.get_temp_mut_or_default::<State>(Id::NULL))) }

/// Pick something up. Call it when a row reports `drag_started()`.
pub fn lift(ctx: &Context, held: Held) {
    ctx.stop_dragging();
    // The hand has left the search field: keys such as Ctrl+Z belong to the program again.
    ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
    with(ctx, |s| *s = State { held: Some(Arc::new(held)), fresh: true, ..Default::default() });
    ctx.request_repaint();
}
/// What is being carried now, if anything.
pub fn held(ctx: &Context) -> Option<Arc<Held>> { with(ctx, |s| s.held.clone()) }
/// Ctrl (or Option on a Mac) held: copy instead of move.
pub fn copying(ctx: &Context) -> bool { ctx.input(|i| if cfg!(target_os = "macos") { i.modifiers.alt } else { i.modifiers.ctrl }) }
/// Put it down without doing anything.
pub fn cancel(ctx: &Context) { with(ctx, |s| *s = State::default()) }

/// Something is held over a target.
pub struct Over {
    pub held: Arc<Held>,
    /// The target takes it.
    pub ok: bool,
    /// The button came up in this frame and the target takes it: do it now.
    pub dropped: bool,
    pub copy: bool,
}
/// Ask whether something is held over `rect`. `check` says whether it may land there; the reason
/// for a no is shown next to the pointer. Nothing is drawn here: draw your own line or frame.
pub fn over(ui: &Ui, rect: Rect, check: impl FnOnce(&Held) -> Result<(), String>) -> Option<Over> {
    let held = held(ui.ctx())?;
    if !ui.rect_contains_pointer(rect) { return None }
    let verdict = check(&held);
    let ok = verdict.is_ok();
    let up = ui.input(|i| !i.pointer.primary_down());
    let fresh = with(ui.ctx(), |s| { s.verdict = Some(verdict); s.fresh });
    Some(Over { held, ok, dropped: ok && up && !fresh, copy: copying(ui.ctx()) })
}
/// The same, and draws the usual frame around the whole target. For panes and boxes.
pub fn target(ui: &Ui, rect: Rect, check: impl FnOnce(&Held) -> Result<(), String>) -> Option<Over> {
    let o = over(ui, rect, check)?;
    let c = colors();
    let line = if o.ok { c.accent } else { c.danger };
    if o.ok { ui.painter().rect_filled(rect, CornerRadius::same(5), c.accent_soft); }
    ui.painter().rect_stroke(rect, CornerRadius::same(5), Stroke::new(1.5, line), StrokeKind::Inside);
    Some(o)
}
/// True once, after the pointer rested on `rect` for a moment with something held. For opening a
/// closed branch and for switching tabs with the drag still going.
pub fn rests_on(ui: &Ui, id: Id, rect: Rect) -> bool {
    if held(ui.ctx()).is_none() || !ui.rect_contains_pointer(rect) { return false }
    let now = ui.input(|i| i.time);
    ui.ctx().request_repaint();
    with(ui.ctx(), |s| {
        s.dwell_seen = true;
        match s.dwell {
            Some((was, t)) if was == id => { if now - t > 0.55 { s.dwell = Some((id, f64::INFINITY)); true } else { false } }
            _ => { s.dwell = Some((id, now)); false }
        }
    })
}
/// How far to scroll `area` this frame because something is held near its upper or lower edge.
/// Faster the closer to the edge, and faster still past it.
pub fn edge_scroll(ui: &Ui, area: Rect) -> f32 {
    if held(ui.ctx()).is_none() { return 0.0 }
    let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return 0.0 };
    if p.x < area.left() || p.x > area.right() || p.y < area.top() - 80.0 || p.y > area.bottom() + 80.0 { return 0.0 }
    let zone = 44.0f32.min(area.height() / 4.0);
    let push = if p.y < area.top() + zone { p.y - area.top() - zone } else if p.y > area.bottom() - zone { p.y - area.bottom() + zone } else { return 0.0 };
    ui.ctx().request_repaint();
    let f = (push / zone).clamp(-2.0, 2.0);
    f * f.abs() * 1400.0 * ui.input(|i| i.stable_dt.min(0.05))
}

/// Where the label stands: to the right below the pointer, else moved left, and above the pointer when there is no room
/// below it. So it is always whole and never under the hand.
fn beside(at: Pos2, size: Vec2, window: Rect) -> Rect {
    let x = (at.x + 14.0).min(window.right() - 4.0 - size.x).max(window.left() + 4.0);
    let y = if at.y + 12.0 + size.y <= window.bottom() - 4.0 { at.y + 12.0 } else { (at.y - 10.0 - size.y).max(window.top() + 4.0) };
    Rect::from_min_size(pos2(x, y), size)
}
/// Once per frame, after everything else: draws what is held, ends the drag.
pub fn end_frame(ctx: &Context) {
    let s = with(ctx, |s| {
        let was = s.clone();
        s.verdict = None;
        s.fresh = false;
        if !s.dwell_seen { s.dwell = None }
        s.dwell_seen = false;
        was
    });
    let Some(h) = s.held else { return };
    if ctx.input(|i| i.key_pressed(Key::Escape)) || ctx.input(|i| !i.pointer.primary_down()) && !s.fresh { cancel(ctx); ctx.request_repaint(); return }
    let Some(at) = ctx.input(|i| i.pointer.latest_pos()) else { return };
    let c = colors();
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("held")));
    let (line, note, cursor) = match &s.verdict {
        Some(Ok(())) => (c.accent, None, if copying(ctx) { CursorIcon::Copy } else { CursorIcon::Grabbing }),
        Some(Err(why)) => (c.danger, Some(why.as_str()).filter(|w| !w.is_empty()), CursorIcon::NotAllowed),
        None => (c.line_strong, None, CursorIcon::Grabbing),
    };
    let window = ctx.content_rect();
    // A long name or reason goes on in the next line instead of over the edge of the window.
    let wide = (window.width() - 60.0).clamp(80.0, 340.0);
    let name = painter.layout(if copying(ctx) { format!("Copy {}", h.label) } else { h.label.clone() }, body_medium(), c.strong, wide);
    let why = note.map(|n| painter.layout(n.to_string(), crate::theme::small(), c.danger, wide));
    let w = name.size().x.max(why.as_ref().map_or(0.0, |g| g.size().x)) + 44.0;
    let hgt = name.size().y + why.as_ref().map_or(0.0, |g| g.size().y + 2.0) + 12.0;
    let r = beside(at, vec2(w, hgt), window);
    painter.rect_filled(r.translate(vec2(0.0, 3.0)).expand(1.0), CornerRadius::same(8), egui::Color32::from_black_alpha(70));
    painter.rect(r, CornerRadius::same(7), c.raised, Stroke::new(1.0, line), StrokeKind::Inside);
    h.icon.paint(&painter, r.left_top() + vec2(17.0, 6.0 + name.size().y / 2.0), 16.0, h.icon.hue());
    let y = name.size().y;
    painter.galley(r.left_top() + vec2(32.0, 6.0), name, c.strong);
    if let Some(g) = why { painter.galley(r.left_top() + vec2(32.0, 8.0 + y), g, c.danger); }
    ctx.set_cursor_icon(cursor);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_label_stays_in_the_window_and_off_the_pointer() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0));
        let size = vec2(300.0, 60.0);
        assert_eq!(beside(pos2(100.0, 100.0), size, window).min, pos2(114.0, 112.0), "with room it stands where it always did");
        for at in [pos2(880.0, 100.0), pos2(100.0, 590.0), pos2(895.0, 595.0), pos2(0.0, 0.0), pos2(500.0, 540.0)] {
            let r = beside(at, size, window);
            assert!(window.contains_rect(r), "{at:?}: {r:?}");
            assert!(!r.contains(at), "{at:?} is under the label");
        }
    }
}
