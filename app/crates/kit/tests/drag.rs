//! Holding a row while the list scrolls: by wheel, by the edge, and putting it back.
use egui::{Event, Modifiers, MouseWheelUnit, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kit::gallery::Gallery;

struct T { h: Harness<'static, Gallery>, at: Pos2 }
impl T {
    fn new(rows: usize) -> T {
        let mut h = Harness::builder().with_size(vec2(900.0, 600.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, g: &mut Gallery| { g.show(ui); kit::end_frame(ui.ctx()) }, Gallery::new(rows));
        h.run_steps(4);
        T { h, at: pos2(0.0, 0.0) }
    }
    fn to(&mut self, p: Pos2) { self.at = p; self.h.hover_at(p); self.h.step() }
    fn button(&mut self, pressed: bool) { let pos = self.at; self.h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }); self.h.step() }
    fn lift(&mut self, name: &str) { let p = self.h.get_all_by_label(name).next().unwrap().rect().center(); self.to(p); self.button(true); for i in 1..5 { self.to(p + vec2(4.0 * i as f32, 0.0)) } }
    fn wheel(&mut self, y: f32) { self.h.event(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, y), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE }); self.h.step() }
    fn holds(&self) -> bool { kit::drag::held(&self.h.ctx).is_some() }
    fn offset(&self) -> f32 { self.h.state().tree.rows.offset }
}

#[test]
fn the_wheel_works_while_holding_all_the_way_down() {
    let mut t = T::new(5000);
    t.lift("Television");
    assert!(t.holds());
    let max = 5000.0 * 26.0 - 600.0;
    for _ in 0..400 { t.wheel(-600.0); if t.offset() > max - 400.0 { break } }
    t.h.run_steps(30);
    assert!(t.holds(), "still held after scrolling");
    assert!(t.offset() > max - 700.0, "reached the end: {}", t.offset());
}
#[test]
fn held_at_the_edge_the_list_scrolls_by_itself() {
    let mut t = T::new(5000);
    t.lift("Television");
    t.to(pos2(120.0, 592.0));
    t.h.run_steps(40);
    assert!(t.offset() > 60.0, "{}", t.offset());
    assert!(t.holds());
}
#[test]
fn escape_puts_it_back() {
    let mut t = T::new(200);
    let before: Vec<i64> = t.h.state().nodes.iter().map(|n| n.id).collect();
    t.lift("Television");
    t.to(pos2(120.0, 420.0));
    t.h.key_press(egui::Key::Escape);
    t.h.run_steps(3);
    assert!(!t.holds());
    t.button(false);
    assert_eq!(before, t.h.state().nodes.iter().map(|n| n.id).collect::<Vec<_>>());
}
#[test]
fn a_drop_moves_and_undo_brings_it_back() {
    let mut t = T::new(200);
    let ids = |t: &T| t.h.state().nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    let before = ids(&t);
    t.lift("Television");
    let kitchen = t.h.get_by_label("Kitchen 1").rect().center();
    t.to(kitchen); t.to(kitchen + vec2(1.0, 0.0));
    t.button(false);
    t.h.run_steps(4);
    assert_ne!(before, ids(&t), "moved");
    t.h.state_mut().undo();
    t.h.run_steps(2);
    assert_eq!(before, ids(&t));
}
