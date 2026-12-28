//! Short messages at the lower right, above the bar that a page may have there. Errors stay until they are closed.
use crate::controls::link;
use crate::icon::Icon;
use crate::theme::{colors, sizes};
use egui::{Align, Align2, Area, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Order, Rect, Stroke, vec2};

#[derive(Clone)]
struct Toast { id: u64, born: f64, icon: Icon, text: String, until: Option<f64>, actions: Vec<(String, &'static str)>, count: u32, /** The step of the undo list this message tells of. */ step: Option<String> }
#[derive(Clone, Default)]
struct State { all: Vec<Toast>, next: u64, pressed: Option<&'static str>, /** Somebody wants to see the older ones too. */ open: bool, /** Where no message may lie in this frame. */ clear: Vec<Rect>, /** Panes to stand to the left of, not on top of. */ beside: Vec<Rect> }
fn with<R>(ctx: &Context, f: impl FnOnce(&mut State) -> R) -> R { ctx.data_mut(|d| f(d.get_temp_mut_or_default::<State>(Id::NULL))) }

fn add(ctx: &Context, icon: Icon, text: String, seconds: Option<f64>, action: Option<(String, &'static str)>) {
    let text = crate::say::no_number(&text).into_owned();
    let now = ctx.input(|i| i.time);
    with(ctx, |s| {
        // The same message again counts up instead of filling the screen.
        if let Some(t) = s.all.iter_mut().find(|t| t.text == text) { t.count += 1; t.born = now; t.until = seconds.map(|s| now + s); return }
        s.next += 1;
        let id = s.next;
        s.all.push(Toast { id, born: now, icon, text, until: seconds.map(|s| now + s), actions: action.into_iter().collect(), count: 1, step: None });
        if s.all.len() > 5 { s.all.remove(0); }
    });
    ctx.request_repaint();
}
pub fn ok(ctx: &Context, text: impl Into<String>) { add(ctx, Icon::Ok, text.into(), Some(3.5), None) }
pub fn info(ctx: &Context, text: impl Into<String>) { add(ctx, Icon::Info, text.into(), Some(5.0), None) }
pub fn warn(ctx: &Context, text: impl Into<String>) { add(ctx, Icon::Warning, text.into(), Some(8.0), None) }
pub fn error(ctx: &Context, text: impl Into<String>) { add(ctx, Icon::Error, text.into(), None, None) }
/// With a link. When it is pressed, [`pressed`] gives `id` once.
pub fn ok_with(ctx: &Context, text: impl Into<String>, action: &str, id: &'static str) { add(ctx, Icon::Ok, text.into(), Some(7.0), Some((action.into(), id))) }
/// One more link under the message that was shown last, right after [`ok_with`]. Two ways to go take longer to read: it stays for twelve seconds.
pub fn and(ctx: &Context, action: &str, id: &'static str) { with(ctx, |s| if let Some(t) = s.all.last_mut() && !t.actions.iter().any(|a| a.1 == id) { t.actions.push((action.into(), id)); t.until = Some(t.born + 12.0) }) }
/// No message lies on this part of the window: they stand above it. For the buttons at the lower right of a page. Say it
/// in every frame in which they are there.
pub fn keep_clear(ctx: &Context, place: Rect) { with(ctx, |s| s.clear.push(place)) }
/// Stand messages to the LEFT of this pane while it touches the right edge, instead of above it. For a tall
/// pane at the right (the Items list), where lifting above it would push messages off the top.
pub fn beside(ctx: &Context, pane: Rect) { with(ctx, |s| s.beside.push(pane)) }
/// The message that was shown last stays this long, right after [`ok_with`] or [`and`]: some links are looked for later.
pub fn stay(ctx: &Context, seconds: f64) { with(ctx, |s| if let Some(t) = s.all.last_mut() { t.until = Some(t.born + seconds) }) }
pub fn pressed(ctx: &Context, id: &str) -> bool { with(ctx, |s| if s.pressed == Some(id) { s.pressed = None; true } else { false }) }

/// Put a link under the message that was shown in this frame, if there is one and it has no link yet: "Renamed" gets
/// "Undo". It then stays for seven seconds. True when there was such a message.
pub fn link_newest(ctx: &Context, action: &str, id: &'static str) -> bool {
    let now = ctx.input(|i| i.time);
    with(ctx, |s| match s.all.iter_mut().rev().find(|t| t.icon == Icon::Ok && t.born == now && t.actions.is_empty()) { Some(t) => { t.actions.push((action.into(), id)); t.until = Some(now + 7.0); true } None => false })
}
/// The message that was shown in this frame tells of this step of the undo list, right after [`link_newest`].
pub fn tells_of(ctx: &Context, id: &str, step: &str) { let now = ctx.input(|i| i.time); with(ctx, |s| if let Some(t) = s.all.iter_mut().rev().find(|t| t.born == now && t.actions.iter().any(|a| a.1 == id)) { t.step = Some(step.into()) }) }
/// That step was taken back: what the message about it says is not true any more, so it goes. The newest one of that step, and
/// every one that still offers its own "Undo": that would be the undo of something else now.
pub fn taken_back(ctx: &Context, step: &str) { with(ctx, |s| s.all.retain(|t| !t.actions.iter().any(|a| a.0 == "Undo"))); with(ctx, |s| if let Some(i) = s.all.iter().rposition(|t| t.step.as_deref() == Some(step)) { s.all.remove(i); }) }
/// Whether a message with these words is there.
pub fn stands(ctx: &Context, text: &str) -> bool { with(ctx, |s| s.all.iter().any(|t| t.text == text)) }
/// The message with these words is not true any more: a trouble that is over.
pub fn gone(ctx: &Context, text: &str) { with(ctx, |s| s.all.retain(|t| t.text != text)) }
/// The messages with this link are not true any more: they go. For "Version 2 is out" once version 3 is.
pub fn close(ctx: &Context, id: &str) { with(ctx, |s| s.all.retain(|t| !t.actions.iter().any(|a| a.1 == id))) }
/// Take that link away again, everywhere: what it did is not possible any more.
pub fn unlink(ctx: &Context, id: &str) { with(ctx, |s| for t in &mut s.all { t.actions.retain(|a| a.1 != id) }) }

/// How far above the lower edge of the window the messages end: over everything that is to stay clear, but never in the
/// upper half.
fn lift(window: Rect, least: f32, clear: &[Rect]) -> f32 {
    let mine = clear.iter().filter(|r| r.right() > window.right() - 376.0 && r.bottom() > window.center().y);
    mine.map(|r| window.bottom() - r.top() + 8.0).fold(least, f32::max).min((window.height() / 2.0).max(least))
}
/// How many messages stand on the page at once: the newest ones. The older ones wait behind "2 more messages", so that they
/// never cover a table or a field.
fn at_once(window: Rect) -> usize { if window.height() < 700.0 { 1 } else { 2 } }
pub(crate) fn end_frame(ctx: &Context) {
    let now = ctx.input(|i| i.time);
    let (all, clear, beside) = with(ctx, |s| { s.all.retain(|t| t.until.is_none_or(|u| u > now)); (s.all.clone(), std::mem::take(&mut s.clear), std::mem::take(&mut s.beside)) });
    if all.is_empty() { return }
    let (c, z) = (colors(), sizes());
    if let Some(next) = all.iter().filter_map(|t| t.until).min_by(f64::total_cmp) { ctx.request_repaint_after(std::time::Duration::from_secs_f64((next - now).max(0.02))) }
    let win = ctx.content_rect();
    // Stand to the left of a pane that holds the right edge in the lower half; otherwise 16 from the right.
    let shift = beside.iter().filter(|r| r.right() > win.right() - 4.0 && r.bottom() > win.center().y).map(|r| r.width() + 16.0).fold(16.0, f32::max);
    let most = at_once(win);
    if all.len() <= most { with(ctx, |s| s.open = false) }
    let open = with(ctx, |s| s.open);
    let hidden = if open { 0 } else { all.len().saturating_sub(most) };
    Area::new(Id::unique("toasts")).order(Order::Foreground).anchor(Align2::RIGHT_BOTTOM, vec2(-shift, -lift(win, 40.0 + z.bar, &clear))).show(ctx, |ui| {
        if hidden > 0 || open {
            Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line_strong)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 5)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let more = if open { "Show fewer messages".to_string() } else { format!("{hidden} more message{}", if hidden == 1 { "" } else { "s" }) };
                    if link(ui, &more).clicked() { with(ctx, |s| s.open = !open) }
                    if link(ui, "Close all").clicked() { with(ctx, |s| s.all.clear()) }
                });
            });
        }
        for t in &all[hidden..] {
            let hue: Color32 = t.icon.hue();
            Frame::new().fill(c.raised).stroke(Stroke::new(1.0, if t.icon == Icon::Error { c.danger.gamma_multiply(0.7) } else { c.line_strong })).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 9)).shadow(ctx.global_style().visuals.popup_shadow).show(ui, |ui| {
                ui.set_width(330.0);
                ui.horizontal_top(|ui| {
                    t.icon.show_with(ui, z.icon + 1.0, hue);
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close message"));
                        Icon::Close.paint(ui.painter(), r.center(), 11.0, if resp.hovered() { c.strong } else { c.faint });
                        if resp.clicked() { with(ctx, |s| s.all.retain(|x| x.id != t.id)) }
                        ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                            ui.add(egui::Label::new(if t.count > 1 { format!("{} (x{})", t.text, t.count) } else { t.text.clone() }).wrap().selectable(true));
                            if !t.actions.is_empty() { ui.horizontal(|ui| for (label, id) in &t.actions { if link(ui, label).clicked() { with(ctx, |s| { s.pressed = Some(id); s.all.retain(|x| x.id != t.id) }) } }); }
                        });
                    });
                });
            });
        }
    });
}

#[cfg(test)]
mod undone {
    use super::*;
    #[test]
    fn what_was_taken_back_is_said_no_more() {
        let ctx = Context::default();
        let texts = |ctx: &Context| with(ctx, |s| s.all.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
        for (text, step) in [("Connected A", "connect A"), ("Connected B", "connect B")] { ok(&ctx, text); unlink(&ctx, "undo"); assert!(link_newest(&ctx, "Undo", "undo")); tells_of(&ctx, "undo", step); }
        ok(&ctx, "Undone: connect B"); unlink(&ctx, "undo"); taken_back(&ctx, "connect B");
        assert_eq!(texts(&ctx), ["Connected A", "Undone: connect B"]);
        // The older one has no link any more, and goes all the same when it is taken back too.
        taken_back(&ctx, "connect A");
        assert_eq!(texts(&ctx), ["Undone: connect B"]);
    }
}
