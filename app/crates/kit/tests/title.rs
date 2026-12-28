//! A long title gives way to the tools beside it.
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use kit::{Icon, controls};

#[test]
fn a_long_title_never_lies_under_the_tools() {
    for (title, width) in [("Script", 420.0), ("When Main Bedroom->Bed Keypad Goodnight button is pushed", 420.0), ("When Main Bedroom->Bed Keypad Goodnight button is pushed", 160.0)] {
        let h = Harness::builder().with_size(vec2(width, 60.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(|ui| {
            controls::pane_title(ui, title, |ui| { controls::icon_button(ui, Icon::Undo, "First tool"); controls::icon_button(ui, Icon::Redo, "Second tool"); });
        });
        let (t, a, b) = (h.get_by_label(title).rect(), h.get_by_label("First tool").rect(), h.get_by_label("Second tool").rect());
        assert!(t.right() <= b.left() && b.right() <= a.left() && a.right() <= width, "{title} at {width}: {t:?} {b:?} {a:?}");
        assert!(t.left() < 24.0, "the title begins at the left: {t:?}");
    }
}
/// The bar of a long list has a place of its own: it lies on no number of the last column, and on no hint of a tree.
#[test]
fn the_bar_of_a_list_lies_on_no_text() {
    let ends = |rows: usize| {
        let (mut table, mut tree) = (kit::Table::default(), kit::Tree::default());
        let nodes: Vec<kit::Node> = (0..rows).map(|i| kit::Node::new(i as i64, 0, format!("Lamp {i}"), Icon::Light).detail("hint")).collect();
        let h = Harness::builder().with_size(vec2(600.0, 200.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(move |ui| {
            let [a, b] = kit::split::columns(ui, "two", [kit::Size::Rest(200.0), kit::Size::Fixed(280.0, 200.0)]);
            kit::pane(ui, a, |ui| { table.view(&[kit::Column::new("name", "Name", 100.0).grow(), kit::Column::new("n", "Id", 60.0).right()], rows, |i| i as i64).text(|i, c| if c == 0 { format!("Lamp {i}").into() } else { "4711".into() }).show(ui); });
            kit::pane(ui, b, |ui| { tree.view(&nodes).show(ui); });
        });
        let mut out = [0.0_f32; 2];
        for s in &h.output().shapes { if let egui::Shape::Text(t) = &s.shape { for (i, w) in ["4711", "hint"].iter().enumerate() { if t.galley.text() == *w { out[i] = out[i].max(s.clip_rect.right() - t.galley.size().x - t.pos.x) } } } }
        out
    };
    let (few, many) = (ends(3), ends(80));
    assert!(few[0] < 11.0, "without a bar the number stands at the edge: {few:?}");
    assert!(many.iter().all(|r| *r >= 11.0), "{many:?}");
}

/// Where the words of the tools leave the title no room, only their pictures are drawn. They keep their names.
#[test]
fn a_title_can_be_read_beside_its_tools() {
    for width in [230.0, 600.0] {
        let h = Harness::builder().with_size(vec2(width, 60.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(|ui| {
            controls::pane_title(ui, "Announcement 12", |ui| { controls::button(ui, Icon::Delete, "Delete"); controls::button(ui, Icon::Duplicate, "Copy"); });
        });
        let (t, copy) = (h.get_by_label("Announcement 12").rect(), h.get_by_label("Copy").rect());
        assert!(t.width() > 80.0 && t.right() <= copy.left() && h.get_by_label("Delete").rect().right() <= width, "{width}: {t:?} {copy:?}");
        assert_eq!(copy.width() > 50.0, width > 500.0, "{width}: {copy:?}");
    }
}
/// What stands at the end of a row of tools goes into the next line when it would lie on the others.
#[test]
fn the_end_of_a_row_lies_on_nothing() {
    for width in [260.0, 600.0] {
        let h = Harness::builder().with_size(vec2(width, 200.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(|ui| {
            controls::toolbar(ui, |ui| { controls::button(ui, Icon::None, "A button with words"); controls::at_end(ui, |ui| { controls::button(ui, Icon::None, "Execute"); controls::icon_button(ui, Icon::Close, "Clear") }); });
            ui.label("below");
        });
        let r = |n: &str| h.get_by_label(n).rect();
        let (a, e, x) = (r("A button with words"), r("Execute"), r("Clear"));
        assert!(!a.expand(4.0).intersects(x) && x.right() <= e.left() && e.right() <= width && r("below").top() >= e.bottom(), "{width}: {a:?} {x:?} {e:?}");
        assert_eq!(x.top() > a.bottom() - 2.0, width < 300.0, "{width}: {a:?} {x:?}");
        assert!(r("below").top() < if width < 300.0 { 90.0 } else { 50.0 }, "{:?}", r("below"));
    }
}
/// The heading of a sign-in page is never wider than its pane: the form under it would be cut off with it.
#[test]
fn a_sign_in_fits_a_narrow_pane() {
    let (mut a, mut b) = (String::new(), String::new());
    let h = Harness::builder().with_size(vec2(240.0, 500.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(move |ui| {
        kit::signin::heading(ui, Icon::Account, "Sign in to your dealer account");
        kit::signin::SignIn::new(kit::signin::Field::new(&mut a, "Mail"), kit::signin::Field::new(&mut b, "Word")).show(ui);
    });
    assert!(h.get_by_label("Mail").rect().right() <= 240.0 && h.get_by_label("Sign in to your dealer account").rect().right() <= 240.0);
}
/// Names that do not fit on one line stand on two, whole.
#[test]
fn tabs_stand_on_two_lines_before_they_are_cut() {
    let shown = |wide: f32| {
        let mut now = 0;
        let h = Harness::builder().with_size(vec2(wide, 100.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(move |ui| { kit::tabs(ui, "t", &mut now, &[(0, "Locations"), (1, "Discovered"), (2, "My Drivers"), (3, "Search")]); });
        let cut = h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.elided)).count();
        (cut, h.get_by_label("Search").rect().top() > h.get_by_label("Locations").rect().top())
    };
    assert_eq!(shown(400.0), (0, false));
    assert_eq!(shown(216.0), (0, true));
    assert_eq!(shown(160.0), (0, true));
}
/// The name of a group goes on over the empty cells of its row, and never over one that says something.
#[test]
fn a_long_text_goes_on_over_empty_cells() {
    let mut t = kit::Table::default();
    let rows = [["Equipment Rack in the Basement", "", "1 online"], ["Equipment Rack in the Basement", "192.0.2.1", ""]];
    let h = Harness::builder().with_size(vec2(400.0, 200.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(move |ui| {
        t.view(&[kit::Column::new("a", "Device", 140.0), kit::Column::new("b", "Address", 118.0), kit::Column::new("c", "Status", 120.0)], 2, |i| i as i64).text(|i, c| rows[i][c].into()).show(ui);
    });
    let cut: Vec<bool> = h.output().shapes.iter().filter_map(|s| match &s.shape { egui::Shape::Text(t) if t.galley.text().starts_with("Equipment") => Some(t.galley.elided), _ => None }).collect();
    assert_eq!(cut, [false, true]);
}
/// A large zoom can leave a pane next to no room: it is drawn all the same, and does not stop.
#[test]
fn a_pane_without_room_does_not_stop() {
    use kit::split::{self, Size};
    let (mut on, mut text) = (1, String::new());
    Harness::builder().with_size(vec2(480.0, 300.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(move |ui| {
        let [_, _, last] = split::columns(ui, "t", [Size::Fixed(285.0, 200.0), Size::Rest(380.0), Size::Fixed(304.0, 220.0)]);
        assert!(last.width() > 99.0, "{last:?}");
        split::pane(ui, last, |ui| {
            controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { controls::icon_button(ui, Icon::Filter, "Filter"); controls::search(ui, &mut text, "Search", 0.0) }); });
            controls::toolbar(ui, |ui| { controls::segments(ui, &mut on, &[(1, "All"), (2, "In this project"), (3, "On the controller")]); });
        });
    });
}
