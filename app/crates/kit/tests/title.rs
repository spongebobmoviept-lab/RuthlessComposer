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
