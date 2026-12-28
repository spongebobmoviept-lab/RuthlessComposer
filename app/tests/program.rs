//! The whole program with every screen, without a window: on a recording.
use area::record::Recording;
use area::{Msg, Ops, json};
use composer::App;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

struct Program { h: Harness<'static, Option<App>> }
impl Program {
    fn new(change: impl FnOnce(&mut Recording)) -> Program { Program::begun(change, |_| {}) }
    /// With something set before the first frame, as from the settings of the last run.
    fn begun(change: impl FnOnce(&mut Recording), set: impl Fn(&mut App) + 'static) -> Program {
        let mut r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/ui-system/tests/session.json")).unwrap();
        change(&mut r);
        let mut r = Some(r);
        let h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(move |ui, app: &mut Option<App>| {
            let ctx = ui.ctx().clone();
            app.get_or_insert_with(|| { let mut a = App::new(&ctx, composer::modules::modules(), |_| Ops::recorded(r.take().unwrap()), None); set(&mut a); a }).show(ui);
        }, None);
        let mut p = Program { h };
        p.settle();
        p
    }
    fn app(&mut self) -> &mut App { self.h.state_mut().as_mut().unwrap() }
    fn settle(&mut self) { self.h.run_steps(8) }
    fn click(&mut self, name: &str) { self.h.get_all_by_label(name).next().unwrap_or_else(|| panic!("no \"{name}\"")).click(); self.settle() }
    fn sees(&self, name: &str) -> bool { self.h.query_all_by_label(name).next().is_some() }
}

#[test]
fn every_screen_opens() {
    let mut p = Program::new(|_| {});
    let names: Vec<String> = p.h.query_all_by_label_contains("Go to ").filter_map(|n| egui_kittest::kittest::NodeT::accesskit_node(&n).label()).collect();
    assert!(!names.is_empty());
    for n in names {
        p.click(&n);
        assert!(!p.h.query_all_by_label_contains("stopped working").any(|_| true), "{n} crashed");
    }
}
#[cfg(all(feature = "ui-system", feature = "ui-script"))]
#[test]
fn messages_and_shortcuts_change_the_screen() {
    let mut p = Program::new(|_| {});
    p.app().show_area("script");
    p.settle();
    assert_eq!(p.app().area_key(), "script");
    p.app().publish(Msg::OpenItem { area: "system", id: 225 });
    p.settle();
    assert_eq!(p.app().area_key(), "system");
    assert_eq!(p.app().shared.items, vec![225]);
    // Ctrl and a number goes to the page at that place in the navigation.
    let n = p.app().shared.pages.iter().position(|g| g.key == "script").unwrap();
    p.h.key_press_modifiers(Modifiers::COMMAND, [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9][n]);
    p.settle();
    assert_eq!(p.app().area_key(), "script");
}
/// Whatever people call it: the command search goes there, from every page.
#[cfg(all(feature = "ui-shell", feature = "ui-net", feature = "ui-docs", feature = "ui-plan", feature = "ui-tools", feature = "ui-agents"))]
#[test]
fn the_command_search_goes_everywhere() {
    let mut p = Program::new(|_| {});
    for (words, page) in [("onvif", "net"), ("proposal", "plan"), ("manuals", "docs"), ("c4p", "tools"), ("lighting scene", "agents"), ("wiring", "connections"), ("ovrc", "ovrc"), ("customers", "ovrc"), ("restart outlet", "ovrc"), ("account services", "tools")] {
        p.h.key_press_modifiers(Modifiers::COMMAND, Key::K);
        p.settle();
        p.h.event(egui::Event::Text(words.into()));
        p.settle();
        p.h.key_press(Key::Enter);
        p.settle();
        assert_eq!(p.app().area_key(), page, "{words}");
        p.h.key_press(Key::Escape);
        p.settle();
    }
}
#[cfg(feature = "ui-system")]
#[test]
fn ctrl_z_takes_a_change_back() {
    let mut p = Program::new(|r| *r = std::mem::take(r).on("system", "rename", |a| Ok(json!({ "id": a["id"], "undo": [{ "op": "rename", "args": { "id": a["id"], "name": "Television" } }] }))));
    p.click("Television");
    p.h.key_press(Key::F2);
    p.settle();
    p.h.event(egui::Event::Text("Big Screen".into()));
    p.h.key_press(Key::Enter);
    p.settle();
    // The recording still answers with the old name; the calls are what counts. The op says how it is undone.
    p.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    p.settle();
    let calls: Vec<_> = p.app().ops.asked().into_iter().filter(|(_, o, _)| o == "rename").map(|(_, _, a)| a["name"].clone()).collect();
    assert_eq!(calls, [json!("Big Screen"), json!("Television")]);
}
/// The cursor stands in a search field after many jobs. Ctrl+Z is for the project there, until something is typed.
#[cfg(feature = "ui-system")]
#[test]
fn ctrl_z_in_a_field_where_nothing_was_typed_is_for_the_project() {
    for (typed, left) in [(false, 0), (true, 1)] {
        let mut p = Program::new(|_| {});
        p.app().undo.push(area::Step { title: "rename X".into(), back: vec![], again: vec![] });
        p.click("Find a room or device");
        if typed { p.h.event(egui::Event::Text("tele".into())); p.settle() }
        p.h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        p.settle();
        assert_eq!(p.app().undo.titles().0.len(), left, "typed: {typed}");
    }
}
#[test]
fn without_a_controller_there_is_a_start_screen() {
    let p = Program::new(|r| r.status = json!({ "state": "disconnected", "configured": false, "wanted": false }));
    assert!(p.sees("Connect to a system") && !p.sees("System Design"));
}
/// Some pages start with typing: the cursor is there when the page opens, also when the program starts on it.
#[cfg(feature = "ui-actions")]
/// A frozen line is no closed one: for half a minute nobody knows. That nothing comes is said as soon as two signs of life are missing (#155).
#[test]
fn a_controller_that_went_silent_is_not_called_connected() {
    let foot = |status: serde_json::Value| {
        let p = Program::new(|r| for (k, v) in status.as_object().unwrap() { r.status[k.as_str()] = v.clone() });
        texts(&p.h).into_iter().map(|t| t.0).filter(|t| ["Connected to", "The controller has", "Disconnected"].iter().any(|w| t.starts_with(w))).collect::<Vec<_>>()
    };
    assert_eq!(foot(json!({ "silent_ms": 5400 })), ["Connected to 192.0.2.10, OS 3.4.2.709259-res"]);
    assert_eq!(foot(json!({ "silent_ms": 12_300 })), ["The controller has not answered for 12 seconds"]);
    assert_eq!(foot(json!({ "silent_ms": 12_300, "state": "disconnected" })), ["Disconnected"]);
}
#[test]
fn the_find_page_waits_for_words() {
    for open in [true, false] {
        let mut p = Program::new(|_| {});
        if open { p.app().publish(Msg::Run("app.find".into())); p.settle() } else { p.app().show_area("find"); p.settle() }
        p.h.event(egui::Event::Text("door".into()));
        p.settle();
        assert!(p.h.query_all_by_value("door").next().is_some(), "typed after {}", if open { "a click" } else { "the start" });
    }
}

/// As in Composer: Alt and the underlined letter opens a menu, its letters pick a line, the arrows go to the next menu.
#[cfg(all(feature = "ui-shell", not(target_os = "macos")))]
#[test]
fn the_menus_work_without_the_mouse() {
    let mut p = Program::new(|_| {});
    let key = |p: &mut Program, m: Modifiers, k: Key| { p.h.key_press_modifiers(m, k); p.settle() };
    // Also with the cursor in a text box, and the letter is not typed there.
    p.click("Find a room or device");
    p.h.event(egui::Event::Text("f".into()));
    key(&mut p, Modifiers::ALT, Key::F);
    assert!(p.sees("Back Up As...") && p.sees(kit::keys::quit()));
    key(&mut p, Modifiers::NONE, Key::ArrowRight);
    assert!(p.sees("Undo History...") && !p.sees("Back Up As..."));
    key(&mut p, Modifiers::NONE, Key::ArrowLeft);
    assert!(p.sees("Back Up As...") && !p.sees("Undo History..."));
    key(&mut p, Modifiers::ALT, Key::F);
    assert!(!p.sees("Back Up As..."), "the same key closes it");
    key(&mut p, Modifiers::ALT, Key::H);
    key(&mut p, Modifiers::NONE, Key::K);
    assert!(p.sees("In trees and lists"), "K of Keyboard Shortcuts");
}
#[cfg(feature = "ui-shell")]
#[test]
fn f1_works_in_a_text_box() {
    let mut p = Program::new(|_| {});
    p.click("Find a room or device");
    p.h.key_press(Key::F1);
    p.settle();
    assert!(p.sees("In trees and lists"));
}
#[cfg(all(feature = "ui-shell", feature = "ui-tools"))]
#[test]
fn composers_key_opens_zigbee_health() {
    let mut p = Program::new(|_| {});
    // On a Mac that key is redo.
    p.h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, if cfg!(target_os = "macos") { Key::B } else { Key::Z });
    p.settle();
    assert_eq!(p.app().area_key(), "tools");
}
/// File > Load Project shows the file window over the page that is open, and Cancel leaves everything as it was.
#[cfg(all(feature = "ui-shell", feature = "ui-tools"))]
#[test]
fn load_project_asks_over_the_open_page() {
    let mut p = Program::new(|_| {});
    p.h.key_press_modifiers(Modifiers::COMMAND, Key::O);
    p.settle();
    assert_eq!(p.app().area_key(), "system");
    assert!(p.sees("Cancel") && p.sees("Load Project"));
    p.click("Cancel");
    assert!(p.app().area_key() == "system" && !p.sees("Cancel"));
}
/// On a system that is look only a change is grey with its reason, before any work is done; reading goes on.
#[test]
fn look_only_says_so_first() {
    let mut p = Program::new(|r| r.status["read_only"] = json!(true));
    p.click("Television");
    let ctx = p.h.ctx.clone();
    let all = p.app().commands(&ctx);
    let off = |id: &str| all.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id}")).off.clone();
    assert!(off("system.rename").is_some_and(|w| w.contains("look only")) && off("system.remove").is_some() && off("app.refresh").is_none());
    p.h.key_press(Key::F2);
    p.settle();
    assert!(p.app().ops.asked().iter().all(|(_, o, _)| o != "rename"));
}
/// "Load project tree collapsed on open": the rooms are there, what is in them is not yet.
#[test]
fn the_tree_can_open_collapsed() {
    let sees = |shut: bool| { let p = Program::begun(|_| {}, move |a| a.settings.set("tree.collapsed", shut)); p.sees("Television") };
    assert!(sees(false) && !sees(true));
}

/// The manuals have a way back from guide to guide. Without one the key leads to the page that one came from, and so does the strip.
#[cfg(all(feature = "ui-shell", feature = "ui-docs"))]
#[test]
fn the_guides_have_a_way_back() {
    let mut p = Program::new(|_| {});
    p.app().publish(Msg::Run("app.docs".into()));
    p.settle();
    assert_eq!(p.app().area_key(), "docs");
    let back = p.h.query_all_by_label_contains("Back to System Design").count();
    assert!(back >= 1, "the page says where it leads back to");
    p.h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    p.settle();
    assert_eq!(p.app().area_key(), "system");
}
/// Everything of the top bar has its place on a small window: nothing lies on something else.
#[cfg(feature = "ui-shell")]
#[test]
fn the_top_bar_fits_a_small_window() {
    for width in [900.0, 1100.0, 1440.0] {
        let mut p = Program::new(|r| { r.status["director"]["name"] = json!("The house with a very long name of a very large family by the lake"); });
        p.h.set_size(egui::vec2(width, 560.0));
        p.settle();
        let r = |n: &str| p.h.query_all_by_label_contains(n).map(|n| n.rect()).find(|r| r.top() < 34.0).unwrap_or_else(|| panic!("{n} at {width}"));
        let (forward, find, undo) = (r("Forward"), r("Find Anything"), r("Undo"));
        assert!(r("Help").right() <= r("Back").left() && forward.right() < find.left() && find.right() <= undo.left() && undo.right() <= width, "{width}");
        if let Some(h) = p.h.query_by_label_contains("Open system: ") { let h = h.rect(); assert!(h.left() > forward.right() && h.right() < find.left(), "{width}: {h:?}"); } else { panic!("no house at {width}") }
    }
}
/// The smallest window with the largest text: the menus and the way back can still be reached.
#[cfg(feature = "ui-shell")]
#[test]
fn nothing_covers_the_menus_with_large_text() {
    for width in [600.0, 640.0, 720.0, 800.0] {
        let mut p = Program::new(|_| {});
        p.h.set_size(egui::vec2(width, 400.0));
        p.settle();
        let r = |n: &str| p.h.query_all_by_label_contains(n).map(|n| n.rect()).find(|r| r.top() < 34.0).unwrap_or_else(|| panic!("{n} at {width}"));
        let (help, back, forward, find) = (r("Help"), r("Back"), r("Forward"), r("Find Anything"));
        assert!(help.right() <= back.left() && back.right() <= forward.left() && forward.right() < find.left() && find.right() <= width, "{width}: {help:?} {back:?} {forward:?} {find:?}");
    }
}
/// The panes of Programming stand side by side at their first widths, also where the window is as small as it can be.
#[cfg(all(feature = "ui-script", feature = "ui-actions"))]
#[test]
fn the_first_widths_fit_the_window() {
    for width in [900.0, 1280.0, 1920.0] {
        let mut p = Program::new(|_| {});
        p.h.set_size(egui::vec2(width, 700.0));
        p.app().show_area("script");
        p.settle();
        let r = |n: &str| p.h.query_all_by_label(n).last().unwrap_or_else(|| panic!("{n} at {width}")).rect();
        let (nav, middle, side) = (r("Go to Programming"), r("What do you want it to do?"), r("Device Actions"));
        assert!(nav.right() < middle.left() && middle.right() < side.left() && side.right() < width, "{width}: {nav:?} {middle:?} {side:?}");
        assert!(side.left() - middle.left() > width * 0.3, "{width}: the script keeps the most room");
    }
}

/// From item to item in System Design: the arrow in the bar and its key lead back there first, and then to the page before.
#[test]
fn the_way_back_goes_from_item_to_item_first() {
    let mut p = Program::new(|_| {});
    p.click("Controller");
    p.click("Ceiling Lights");
    p.click("Back to Controller");
    assert!(p.sees("Restart..."));
    p.click("Ceiling Lights");
    p.h.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    p.settle();
    assert!(p.sees("Restart..."));
}
/// Ctrl+Z and at once Ctrl+Y: over a slow connection the undo still runs then, and the redo was thrown away.
#[test]
fn redo_pressed_while_the_undo_runs_is_done() {
    use area::{Call, Step};
    let mut p = Program::new(|r| { r.status["read_only"] = false.into(); });
    let c = |op: &str| Call::new("made_up", op, json!({}));
    p.app().undo.push(Step { title: "add Stop".into(), back: vec![c("out")], again: vec![c("in")] });
    let ctx = p.h.ctx.clone();
    let off = |p: &mut Program, id: &str| p.app().commands(&ctx).into_iter().find(|c| c.id == id).unwrap().off;
    assert_eq!(off(&mut p, "app.redo").as_deref(), Some("Nothing to do again"));
    let a = p.app();
    a.undo.undo(&a.ops);
    assert!(p.app().undo.busy());
    assert_eq!(off(&mut p, "app.redo"), None);
    assert_eq!(off(&mut p, "app.undo").as_deref(), Some("Nothing to undo"));
}
/// Every text that is drawn, where, and the part of the window it is drawn in.
fn texts(h: &Harness<'static, Option<App>>) -> Vec<(String, egui::Rect, egui::Rect)> {
    fn walk(s: &egui::Shape, room: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) { match s { egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect(), room)), egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, room, out)), _ => {} } }
    let mut out = vec![];
    for s in &h.output().shapes { walk(&s.shape, s.clip_rect, &mut out) }
    out
}
/// The tip about a key gives way to what always stands at the bottom, also with a note there and with large text.
#[cfg(feature = "ui-shell")]
#[test]
fn the_tip_lies_on_nothing_at_the_bottom() {
    for width in [600.0, 700.0, 900.0, 1440.0] {
        let mut p = Program::new(|_| {});
        p.app().shared.notes.insert("drivers", "2 driver updates are waiting".into());
        p.h.set_size(egui::vec2(width, 560.0));
        p.settle();
        p.click("Go to Programming"); p.click("Go to System Design");
        let foot: Vec<(String, egui::Rect)> = texts(&p.h).into_iter().filter(|t| t.1.is_positive() && t.1.top() > 524.0 && t.1.bottom() < 561.0 && t.2.height() > 500.0).map(|t| (t.0, t.1)).collect();
        assert!(width < 900.0 || foot.iter().any(|f| f.0.contains("Next time")), "{width}: {foot:?}");
        for (i, a) in foot.iter().enumerate() { for b in &foot[i + 1..] { assert!(!a.1.intersects(b.1), "{width}: {a:?} {b:?}") } }
    }
}
/// A step with a very long name leaves the Edit menu in a small window.
#[test]
fn the_edit_menu_names_a_long_step_shortly() {
    assert_eq!(composer::app::brief("rename Kitchen to Pantry"), "rename Kitchen to Pantry");
    let n = composer::app::brief(&"rename Kitchen to ".repeat(9));
    assert!(n.chars().count() <= 70 && n.ends_with("..."), "{n}");
}
