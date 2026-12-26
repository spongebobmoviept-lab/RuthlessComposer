//! The cursor stands in the search field when a page opens, and is never taken from somebody after that.
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use kit::controls;

#[derive(Default)]
struct Page { open: bool, text: String, other: String }

#[test]
fn the_cursor_is_in_the_search_field_when_the_page_opens() {
    let mut h: Harness<Page> = Harness::builder().with_size(vec2(500.0, 300.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, p: &mut Page| {
        if p.open {
            controls::start_here(controls::search(ui, &mut p.text, "Search", 200.0));
            controls::field(ui, &mut p.other, "Note", 200.0);
        }
    }, Page::default());
    let on = |h: &Harness<Page>, name: &str| h.get_by_label(name).accesskit_node().is_focused();
    h.state_mut().open = true;
    h.run_steps(3);
    assert!(on(&h, "Search"));
    // Typing works at once.
    h.event(egui::Event::Text("zigbee".into()));
    h.run_steps(2);
    assert_eq!(h.state().text, "zigbee");
    // Who goes elsewhere stays there.
    h.get_by_label("Note").click();
    h.run_steps(6);
    assert!(on(&h, "Note") && !on(&h, "Search"));
    // Leaving the page and coming back begins anew.
    h.state_mut().open = false;
    h.run_steps(5);
    h.state_mut().open = true;
    h.run_steps(3);
    assert!(on(&h, "Search"));
    // A page that is read again is gone for a moment. The cursor stays where it was, wherever that was.
    let blink = |h: &mut Harness<Page>, for_: usize| { h.state_mut().open = false; h.run_steps(for_); h.state_mut().open = true; h.run_steps(2) };
    blink(&mut h, 1);
    assert!(on(&h, "Search"));
    blink(&mut h, 2);
    assert!(on(&h, "Search"));
    h.get_by_label("Note").click();
    h.run_steps(6);
    blink(&mut h, 1);
    assert!(!on(&h, "Search"));
}

/// A cursor that blinks for nobody would have the window drawn twice a second, all day long.
#[test]
fn the_cursor_rests_when_nobody_types() {
    let mut h = Harness::builder().with_size(vec2(500.0, 300.0)).with_step_dt(1.0).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, text: &mut String| {
        kit::theme::rest_cursor(ui.ctx());
        controls::start_here(controls::search(ui, text, "Search", 200.0));
    }, String::new());
    let blinks = |h: &Harness<String>| h.ctx.global_style().visuals.text_cursor.blink;
    h.run_steps(5);
    assert!(blinks(&h));
    h.run_steps(10);
    assert!(!blinks(&h));
    h.event(egui::Event::Text("z".into()));
    h.run_steps(2);
    assert!(blinks(&h) && h.state() == "z");
}
