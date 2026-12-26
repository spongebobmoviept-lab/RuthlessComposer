//! For showing a client: a ring where the screen is tapped, and "Show me", which points at what to tap next.
use super::board::{Hand, Spot, said};
use super::glass::{self, Scr};
use egui::{Align2, Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use std::time::{Duration, Instant};

/// One thing to show: the parts to tap, by their ids, the last one is the thing itself.
#[derive(Clone, PartialEq, Debug)]
pub struct Way { pub title: String, pub steps: Vec<String> }
pub struct Guide { way: Way, /** It was tapped: the last word stands for a moment. */ done: Option<Instant> }
const DONE: Duration = Duration::from_secs(4);
const RING: Duration = Duration::from_millis(900);
const MARK: Color32 = Color32::from_rgb(255, 214, 64);

impl Guide {
    pub fn new(way: Way) -> Guide { Guide { way, done: None } }
    pub fn title(&self) -> &str { &self.way.title }
    /// The page may have it further down.
    pub fn points_at(&self, id: &str) -> bool { self.done.is_none() && self.way.steps.last().is_some_and(|s| s == id) }
    /// What to tap now: of the parts that are in sight the one furthest on the way, else the way back to the start.
    fn next<'a>(&self, spots: &'a [Spot]) -> Option<&'a Spot> {
        let of = |id: &str| spots.iter().find(|s| s.id == id);
        self.way.steps.iter().rev().find_map(|s| of(s)).or_else(|| of("nav:home"))
    }
}

/// After the page is drawn: where to tap, and how far it is. Answers false when it is over.
pub fn show(ui: &mut Ui, s: &Scr, hand: &mut Hand) {
    let tapped = hand.tapped.take();
    let Some(g) = &mut hand.guide else { return };
    if g.done.is_none() && tapped.is_some() && tapped.as_ref() == g.way.steps.last() { g.done = Some(Instant::now()) }
    if g.done.is_some_and(|d| d.elapsed() >= DONE) { hand.guide = None; return }
    let p = ui.painter().clone();
    if g.done.is_some() { ui.ctx().request_repaint_after(DONE); return flag(ui, &p, s, None, &format!("{}: that is it", g.way.title)) }
    let Some(spot) = g.next(&hand.spots) else { return };
    let t = ui.input(|i| i.time) as f32;
    let beat = (t * 3.2).sin() * 0.5 + 0.5;
    let round = CornerRadius::same((10.0 * s.k) as u8);
    let r = spot.rect.expand(3.0 * s.k).intersect(s.all().shrink(4.0 * s.k));
    p.rect_stroke(r, round, Stroke::new((4.0 * s.k).max(2.0), MARK), StrokeKind::Outside);
    p.rect_stroke(r.expand((4.0 + 7.0 * beat) * s.k), round, Stroke::new((3.0 * s.k).max(1.5), MARK.gamma_multiply(0.55 * (1.0 - beat))), StrokeKind::Outside);
    ui.ctx().request_repaint_after(Duration::from_millis(40));
    flag(ui, &p, s, Some(r), &format!("Tap {}", spot.name));
}
/// The words beside the mark, on the side where there is room; without a mark in the middle of the lower edge.
fn flag(ui: &Ui, p: &Painter, s: &Scr, at: Option<Rect>, text: &str) {
    let ink = Color32::from_rgb(28, 24, 8);
    let g = p.layout_job(crate::clip(text, s.strong(19.0), ink, 420.0 * s.k));
    let size = g.size() + vec2(26.0, 16.0) * s.k;
    let all = s.all().shrink(6.0 * s.k);
    let c = match at {
        Some(r) => { let below = r.bottom() + 16.0 * s.k + size.y < all.bottom(); pos2(r.center().x, if below { r.bottom() + 16.0 * s.k + size.y / 2.0 } else { r.top() - 16.0 * s.k - size.y / 2.0 }) }
        None => pos2(all.center().x, all.bottom() - size.y),
    };
    let r = Rect::from_center_size(pos2(c.x.clamp(all.left() + size.x / 2.0, all.right() - size.x / 2.0), c.y.clamp(all.top() + size.y / 2.0, all.bottom() - size.y / 2.0)), size);
    p.rect_filled(r.translate(vec2(0.0, 3.0 * s.k)).expand(2.0 * s.k), s.round(10.0), Color32::from_black_alpha(90));
    p.rect_filled(r, s.round(9.0), MARK);
    p.galley(r.center() - g.size() / 2.0, g, ink);
    ui.interact(r, egui::Id::unique("touch screen flag"), egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, said(text)));
}

/// A ring that grows from every tap, so that somebody who looks on sees where the finger was.
pub fn rings(ui: &mut Ui, s: &Scr, hand: &mut Hand, on: bool) {
    if !on { hand.rings.clear(); return }
    let area = s.all();
    if let Some(p) = ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten()).filter(|p| area.contains(*p)) { hand.rings.push((p, Instant::now())) }
    hand.rings.retain(|r| r.1.elapsed() < RING);
    let p = ui.painter().with_clip_rect(area);
    for (at, since) in &hand.rings {
        let t = since.elapsed().as_secs_f32() / RING.as_secs_f32();
        p.circle_filled(*at, 13.0 * s.k, glass::FOCUS.gamma_multiply(0.75 * (1.0 - t)));
        p.circle_stroke(*at, (14.0 + 44.0 * t) * s.k, Stroke::new((5.0 * s.k).max(2.0) * (1.0 - t * 0.6), Color32::WHITE.gamma_multiply(1.0 - t)));
    }
    if !hand.rings.is_empty() { ui.ctx().request_repaint() }
}
/// The word at the lower edge: why something was not done.
pub fn word(ui: &mut Ui, s: &Scr, hand: &mut Hand) {
    let Some((text, left)) = hand.word() else { return };
    ui.ctx().request_repaint_after(left);
    let p = ui.painter().clone();
    let g = p.layout(text.clone(), s.font(18.0), Color32::WHITE, 760.0 * s.k);
    let r = Align2::CENTER_BOTTOM.anchor_size(s.p(glass::W / 2.0, glass::H - 14.0), g.size() + vec2(40.0, 24.0) * s.k);
    p.rect_filled(r, s.round(6.0), Color32::from_rgb(34, 40, 54));
    p.rect_stroke(r, s.round(6.0), Stroke::new(1.0, Color32::from_white_alpha(50)), StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    ui.interact(r, egui::Id::unique("touch screen word"), egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spots(ids: &[&str]) -> Vec<Spot> { ids.iter().map(|i| Spot { id: i.to_string(), name: i.to_string(), rect: Rect::ZERO }).collect() }
    #[test]
    fn it_points_at_the_furthest_step_in_sight() {
        let g = Guide::new(Way { title: "Turn on Lamp".into(), steps: vec!["home:lights".into(), "light:1".into()] });
        let next = |ids: &[&str]| g.next(&spots(ids)).map(|s| s.id.clone());
        assert_eq!(next(&["home:watch", "home:lights"]).as_deref(), Some("home:lights"));
        assert_eq!(next(&["nav:home", "light:1", "home:lights"]).as_deref(), Some("light:1"));
        assert_eq!(next(&["nav:back", "nav:home"]).as_deref(), Some("nav:home"), "on a wrong page it leads back");
        assert_eq!(next(&["nav:back"]), None);
    }
}
