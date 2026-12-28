//! What every page gets from the table, the tree, the property grid and the windows: tried with real clicks and keys.
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use kit::props::{Kind, Prop, Props};
use kit::{Column, Icon, Node, Table, Tree, dialog, menu, pickers};

fn window<S: 'static>(state: S, draw: impl FnMut(&mut egui::Ui, &mut S) + 'static) -> Harness<'static, S> {
    let mut draw = draw;
    let mut h = Harness::builder().with_size(vec2(700.0, 500.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(move |ui, s: &mut S| { draw(ui, s); kit::end_frame(ui.ctx()) }, state);
    h.run_steps(4);
    h
}
fn sees<S>(h: &Harness<'static, S>, text: &str) -> bool { h.query_all_by_label(text).next().is_some() }
/// Down and up at one place, without moving there first: as when the hand rests on the mouse.
fn press<S>(h: &mut Harness<'static, S>, pos: Pos2, button: PointerButton) {
    for pressed in [true, false] { h.event(Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }); h.step() }
}
fn replace<S>(h: &mut Harness<'static, S>, name: &str, text: &str) {
    h.get_by_label(name).click(); h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A); h.step();
    h.event(Event::Text(text.into())); h.run_steps(2);
}

const ROWS: [&str; 4] = ["Kitchen Cans", "Kitchen Fan", "Den Lamp", "Porch Light"];
const COLS: &[Column] = &[Column::new("name", "Name", 200.0).grow()];
#[derive(Default)]
struct List { table: Table, changed: usize, opened: Option<i64>, menu: Option<i64> }
fn list() -> Harness<'static, List> {
    window(List::default(), |ui, s: &mut List| {
        let out = s.table.view(COLS, ROWS.len(), |r| r as i64 + 1).text(|r, _| ROWS[r].into()).drag("item").show(ui);
        if out.changed { s.changed += 1 }
        if out.activated.is_some() { s.opened = out.activated }
        let mut at = None;
        out.menu(|ui, id| { at = Some(id); menu::item(ui, Icon::Rename, "Rename...", "F2"); });
        s.menu = at;
    })
}

#[test]
fn a_search_takes_the_rows_it_hides_out_of_the_selection() {
    let mut h = list();
    h.get_by_label("Kitchen Cans").click(); h.run_steps(2);
    h.get_by_label("Den Lamp").click_modifiers(Modifiers::COMMAND); h.run_steps(2);
    assert_eq!(h.state().table.selected.iter().copied().collect::<Vec<_>>(), [1, 3]);
    let before = h.state().changed;
    h.state_mut().table.filter = "kitchen".into(); h.run_steps(2);
    assert_eq!(h.state().table.selected.iter().copied().collect::<Vec<_>>(), [1], "the lamp cannot be seen, so nothing may be done to it");
    assert_eq!(h.state().changed, before + 1, "the page is told, once");
    // Enter opens nothing that is hidden either.
    h.key_press(Key::Enter); h.run_steps(2);
    assert_eq!(h.state().opened, None);
    // The search is taken away again: what was dropped stays dropped.
    h.state_mut().table.filter.clear(); h.run_steps(2);
    assert_eq!(h.state().table.one(), Some(1));
}
#[test]
fn what_a_page_chooses_itself_stays_chosen_until_the_next_search() {
    let mut h = list();
    h.state_mut().table.filter = "kitchen".into(); h.run_steps(2);
    // Just made, or shown by another page; and one the list does not have yet.
    h.state_mut().table.select(4); h.run_steps(2);
    assert_eq!(h.state().table.one(), Some(4));
    h.state_mut().table.select(99); h.run_steps(2);
    assert_eq!(h.state().table.one(), Some(99));
    h.state_mut().table.select(4);
    h.state_mut().table.filter = "den".into(); h.run_steps(2);
    assert!(h.state().table.selected.is_empty());
}
#[test]
fn enter_keeps_the_row_and_a_click_beside_the_rows_lets_go_of_it() {
    let mut h = list();
    h.get_by_label("Den Lamp").click(); h.run_steps(2);
    h.key_press(Key::Enter); h.run_steps(2);
    assert_eq!((h.state().table.one(), h.state().opened), (Some(3), Some(3)));
    h.hover_at(pos2(300.0, 400.0)); h.step();
    press(&mut h, pos2(300.0, 400.0), PointerButton::Primary);
    assert!(h.state().table.selected.is_empty());
}
#[test]
fn a_right_click_right_after_a_click_opens_the_menu() {
    let mut h = list();
    let at = h.get_by_label("Den Lamp").rect().center();
    h.hover_at(at); h.step();
    for wait in [0, 1, 25] {
        press(&mut h, at, PointerButton::Primary);
        h.run_steps(wait);
        press(&mut h, at, PointerButton::Secondary);
        h.run_steps(3);
        assert!(sees(&h, "Rename...") && h.state().menu == Some(3), "after {wait} frames");
        h.key_press(Key::Escape); h.run_steps(3);
        assert!(!sees(&h, "Rename..."));
    }
}

struct Place { tree: Tree, nodes: Vec<Node>, asked: usize, menu: Option<i64> }
#[test]
fn the_tree_asks_only_about_what_is_held_over_it() {
    let nodes = vec![Node::new(1, 0, "Kitchen", Icon::Room).holds(), Node::new(2, 0, "Den", Icon::Room).holds()];
    let mut h = window(Place { tree: Tree::default(), nodes, asked: 0, menu: None }, |ui, s: &mut Place| {
        let left = egui::Rect::from_min_size(ui.max_rect().min, vec2(300.0, 400.0));
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(left));
        let asked = &mut s.asked;
        s.tree.view(&s.nodes).drag("item").accept(|_, _| { *asked += 1; Ok(()) }).show(&mut u);
    });
    let from = h.get_by_label("Kitchen").rect().center();
    h.hover_at(from); h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }); h.step();
    for i in 1..5 { h.hover_at(from + vec2(4.0 * i as f32, 0.0)); h.step() }
    assert!(h.state().asked > 0 && kit::drag::held(&h.ctx).is_some());
    // Beside the tree, at the height of a row.
    h.hover_at(pos2(500.0, from.y)); h.run_steps(2);
    h.state_mut().asked = 0;
    h.run_steps(3);
    assert_eq!(h.state().asked, 0);
}
#[test]
fn a_right_click_right_after_a_click_opens_the_menu_of_the_tree() {
    let mut h = window(Place { tree: Tree::default(), nodes: vec![Node::new(1, 0, "Kitchen", Icon::Room), Node::new(2, 0, "Den", Icon::Room)], asked: 0, menu: None }, |ui, s: &mut Place| {
        let out = s.tree.view(&s.nodes).drag("item").show(ui);
        let mut at = None;
        out.menu(|ui, id| { at = Some(id); menu::item(ui, Icon::Rename, "Rename...", "F2"); });
        s.menu = at;
    });
    let at = h.get_by_label("Den").rect().center();
    h.hover_at(at); h.step();
    for wait in [0, 1, 25] {
        press(&mut h, at, PointerButton::Primary);
        h.run_steps(wait);
        press(&mut h, at, PointerButton::Secondary);
        h.run_steps(3);
        assert!(sees(&h, "Rename...") && h.state().menu == Some(2), "after {wait} frames");
        h.key_press(Key::Escape); h.run_steps(3);
    }
}

struct Form { props: Props, level: String, saved: Vec<String> }
#[test]
fn a_number_that_is_not_taken_says_why_until_it_is_edited_again() {
    let mut h = window(Form { props: Props::default(), level: "40".into(), saved: vec![] }, |ui, s: &mut Form| {
        let rows = [Prop::new("level", "Volume", s.level.clone(), Kind::Number { min: Some(1.0), max: Some(100.0), whole: true }), Prop::new("name", "Name", "Den", Kind::Text)];
        if let Some(c) = s.props.show(ui, "p", &rows) { s.saved.push(c.value.clone()); if c.key == "level" { s.level = c.value } }
    });
    const WHY: &str = "\"500\" was not saved: from 1 to 100.";
    replace(&mut h, "Volume", "500");
    h.key_press(Key::Enter); h.run_steps(3);
    assert!(h.state().saved.is_empty() && sees(&h, WHY), "it says why");
    assert_eq!(h.get_by_label("Volume").accesskit_node().value().as_deref(), Some("40"), "and shows what is really set");
    // Working on something else does not take the reason away.
    replace(&mut h, "Name", "Study");
    h.key_press(Key::Enter); h.run_steps(3);
    assert!(sees(&h, WHY));
    // Typing again does.
    replace(&mut h, "Volume", "55");
    assert!(!sees(&h, WHY));
    h.key_press(Key::Enter); h.run_steps(3);
    assert_eq!(h.state().saved, ["Study", "55"]);
    // Leaving with Escape is not a mistake, and another item starts clean.
    replace(&mut h, "Volume", "abc");
    h.key_press(Key::Escape); h.run_steps(3);
    assert!(!sees(&h, "\"abc\" was not saved: this needs a number."));
    replace(&mut h, "Volume", "abc");
    h.key_press(Key::Enter); h.run_steps(3);
    assert!(sees(&h, "\"abc\" was not saved: this needs a number."));
    h.state_mut().props.reset(); h.run_steps(2);
    assert!(!sees(&h, "\"abc\" was not saved: this needs a number."));
}
#[test]
fn a_time_can_be_typed_and_a_wrong_one_is_told() {
    // Inside a window, as on the pages that use it.
    let mut h = window(480u32, |ui, t: &mut u32| { dialog::show(ui.ctx(), "Add event", 400.0, |ui| { kit::controls::row(ui, "At", |ui| pickers::time(ui, "clock", t)); }, |_| {}); });
    let fill = |h: &mut Harness<'static, u32>, text: &str, end: Key| { replace(h, "7:30 PM", text); h.key_press(end); h.run_steps(3) };
    for (text, minutes) in [("11 pm", 1380), ("9", 540), ("1100p", 1380), ("23:00", 1380), ("8:05 AM", 485)] { fill(&mut h, text, Key::Enter); assert_eq!(*h.state(), minutes, "{text}"); }
    fill(&mut h, "7:3x", Key::Enter);
    assert_eq!(*h.state(), 485);
    assert!(sees(&h, "\"7:3x\" is not a time, so it stays 8:05 AM. Write it as 11:00 PM or 23:00."));
    fill(&mut h, "10:00", Key::Escape);
    assert_eq!(*h.state(), 485, "Escape leaves it as it was");
}
#[test]
fn a_click_beside_a_window_does_not_close_it() {
    let mut h = window(true, |ui, open: &mut bool| if *open && !dialog::show(ui.ctx(), "Add a room", 300.0, |ui| { ui.label("Name"); }, |_| {}) { *open = false });
    h.hover_at(pos2(20.0, 20.0)); h.step();
    press(&mut h, pos2(20.0, 20.0), PointerButton::Primary); h.run_steps(3);
    assert!(*h.state(), "what was typed in it would be gone");
    h.get_by_label("Close").click(); h.run_steps(3);
    assert!(!*h.state());
    *h.state_mut() = true; h.run_steps(3);
    h.key_press(Key::Escape); h.run_steps(3);
    assert!(!*h.state());
}

struct Names { tree: Tree, nodes: Vec<Node>, got: Vec<(i64, String)>, opened: usize, shown: bool }
fn names() -> Harness<'static, Names> {
    let nodes = (1..=60).map(|i| Node::new(i, 0, format!("Room {i}"), Icon::Room)).collect();
    window(Names { tree: Tree::default(), nodes, got: vec![], opened: 0, shown: true }, |ui, s: &mut Names| {
        if !s.shown { return }
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(ui.max_rect().min, vec2(300.0, 400.0))));
        let out = s.tree.view(&s.nodes).drag("item").show(&mut u);
        s.got.extend(out.renamed);
        if out.activated.is_some() { s.opened += 1 }
    })
}
#[test]
fn a_name_is_written_in_its_row() {
    let mut h = names();
    let ask = |h: &mut Harness<'static, Names>, id: i64| { h.state_mut().tree.rename(id, &format!("Room {id}")); h.run_steps(3) };
    let write = |h: &mut Harness<'static, Names>, text: &str| { h.event(Event::Text(text.into())); h.run_steps(2) };
    // Further down than what is on screen: it comes into view. Typing replaces the whole name.
    ask(&mut h, 40);
    write(&mut h, "Wine Cellar");
    h.key_press(Key::Enter); h.run_steps(3);
    assert_eq!(h.state().got, [(40, "Wine Cellar".to_string())]);
    assert_eq!((h.state().tree.renaming(), h.state().opened, h.state().tree.one()), (None, 0, Some(40)), "Enter ends the writing and opens nothing");
    // The arrows work again at once.
    h.key_press(Key::ArrowDown); h.run_steps(2);
    assert_eq!(h.state().tree.one(), Some(41));
    // Escape, the same name and an empty one change nothing.
    ask(&mut h, 41); write(&mut h, "X"); h.key_press(Key::Escape); h.run_steps(3);
    ask(&mut h, 41); h.key_press(Key::Enter); h.run_steps(3);
    ask(&mut h, 41); write(&mut h, "  "); h.key_press(Key::Enter); h.run_steps(3);
    assert_eq!((h.state().got.len(), h.state().tree.renaming()), (1, None));
    // A click elsewhere finishes it, like in Composer, and so does scrolling it away.
    ask(&mut h, 41); write(&mut h, "Attic");
    h.hover_at(pos2(500.0, 300.0)); h.step();
    press(&mut h, pos2(500.0, 300.0), PointerButton::Primary); h.run_steps(3);
    assert_eq!(h.state().got.last(), Some(&(41, "Attic".to_string())));
    ask(&mut h, 41); write(&mut h, "Loft");
    h.state_mut().tree.rows.offset = 0.0; h.run_steps(3);
    assert_eq!((h.state().got.last(), h.state().tree.renaming()), (Some(&(41, "Loft".to_string())), None));
}
#[test]
fn a_name_half_written_stays_when_the_project_is_read_again() {
    let mut h = names();
    h.state_mut().tree.rename(2, "Room 2"); h.run_steps(3);
    h.event(Event::Text("Gym".into())); h.run_steps(2);
    h.state_mut().shown = false; h.run_steps(5);
    h.state_mut().shown = true; h.run_steps(3);
    assert!(h.state().got.is_empty());
    h.key_press(Key::Enter); h.run_steps(3);
    assert_eq!(h.state().got, [(2, "Gym".to_string())]);
    // Just added: the list does not have it yet. It is named as soon as it is there.
    h.state_mut().tree.rename(70, "New room"); h.run_steps(3);
    h.state_mut().nodes.push(Node::new(70, 0, "New room", Icon::Room)); h.run_steps(3);
    h.event(Event::Text("Sauna".into())); h.run_steps(2);
    h.key_press(Key::Enter); h.run_steps(3);
    assert_eq!(h.state_mut().got.pop(), Some((70, "Sauna".to_string())));
    // The room was removed meanwhile.
    h.state_mut().tree.rename(3, "Room 3"); h.run_steps(3);
    h.event(Event::Text("Bar".into())); h.run_steps(2);
    h.state_mut().nodes.remove(2); h.run_steps(3);
    assert_eq!((h.state().got.len(), h.state().tree.renaming()), (1, None));
}
#[test]
fn a_hint_that_does_not_fit_is_shortened_and_its_whole_text_is_told() {
    const LONG: &str = "playing Evening Mix from the media storage, 14 lights on, 2 doors open";
    let node = Node::new(1, 0, "Living Room", Icon::Room).detail(LONG);
    let mut h = window(Place { tree: Tree::default(), nodes: vec![node], asked: 0, menu: None }, |ui, s: &mut Place| { let mut u = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(ui.max_rect().min, vec2(260.0, 200.0)))); s.tree.view(&s.nodes).show(&mut u); });
    let at = h.get_by_label("Living Room").rect().center();
    h.hover_at(at); h.run_steps(60);
    assert!(sees(&h, &format!("Living Room\n{LONG}")));
}
#[test]
fn a_name_can_be_written_from_the_menu_of_the_row() {
    let mut h = window(kit::gallery::Gallery::new(200), |ui, g: &mut kit::gallery::Gallery| g.show(ui));
    let at = h.get_by_label("Kitchen 1").rect().center();
    h.hover_at(at); h.step();
    press(&mut h, at, PointerButton::Secondary); h.run_steps(3);
    h.get_by_label("Rename").click(); h.run_steps(4);
    h.event(Event::Text("Pantry".into())); h.run_steps(2);
    h.key_press(Key::Enter); h.run_steps(3);
    assert!(sees(&h, "Pantry") && !sees(&h, "Kitchen 1"));
}

/// A menu with this many lines, opened with a button; the number of the line clicked last.
fn long_menu(lines: usize) -> Harness<'static, usize> {
    window(0, move |ui, s: &mut usize| menu::button(ui, Icon::More, "More", |ui| for n in 1..=lines { if menu::item(ui, Icon::None, &format!("Line {n}"), "").clicked() { *s = n } }))
}
#[test]
fn a_menu_is_as_high_as_its_lines_while_there_is_room() {
    // Sixteen lines are higher than the 400 points egui gives a new menu, and lower than the window.
    let mut h = long_menu(16);
    h.get_by_label("More").click(); h.run_steps(5);
    let (first, last) = (h.get_by_label("Line 1").rect(), h.get_by_label("Line 16").rect());
    assert!(last.top() - first.top() > 400.0 && last.bottom() < 500.0, "{first:?} {last:?}");
    h.get_by_label("Line 16").click(); h.run_steps(3);
    assert_eq!(*h.state(), 16);
}
#[test]
fn a_menu_higher_than_the_window_scrolls_to_its_last_line() {
    let mut h = long_menu(40);
    h.get_by_label("More").click(); h.run_steps(5);
    let at = h.get_by_label("Line 3").rect().center();
    h.hover_at(at); h.step();
    for _ in 0..20 { h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -200.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE }); h.step() }
    h.run_steps(20);
    let last = h.get_by_label("Line 40").rect();
    assert!(last.bottom() <= 500.0, "{last:?}");
    press(&mut h, last.center(), PointerButton::Primary); h.run_steps(3);
    assert_eq!(*h.state(), 40);
}

const TWO: &[Column] = &[Column::new("name", "Name", 200.0).tip("What the project calls it."), Column::new("state", "State", 200.0)];
#[derive(Default)]
struct Told { table: Table, opened: Vec<(i64, bool, Option<usize>)> }
fn told() -> Harness<'static, Told> {
    window(Told::default(), |ui, s: &mut Told| {
        let out = s.table.view(TWO, ROWS.len(), |r| r as i64 + 1).text(|r, c| if c == 0 { ROWS[r].into() } else { "Waiting".into() }).cell_tip(|r, c| if c == 1 && r == 2 { "The lamp is updated tonight".into() } else { String::new() }).show(ui);
        if let Some(id) = out.activated { s.opened.push((id, out.entered, out.column)) }
    })
}
/// The pointer rests here for a while.
fn rest<S>(h: &mut Harness<'static, S>, at: Pos2) { h.hover_at(at); h.run_steps(60); }
#[test]
fn a_cell_and_the_head_of_a_column_say_more_when_the_pointer_rests() {
    let mut h = told();
    let (lamp, porch, head) = (h.get_by_label("Den Lamp").rect(), h.get_by_label("Porch Light").rect(), h.get_by_label("Name").rect());
    rest(&mut h, pos2(250.0, lamp.center().y));
    assert!(sees(&h, "The lamp is updated tonight"));
    rest(&mut h, pos2(50.0, lamp.center().y));
    assert!(!sees(&h, "The lamp is updated tonight"), "only in its own column");
    rest(&mut h, pos2(250.0, porch.center().y));
    assert!(!sees(&h, "The lamp is updated tonight"), "only in its own row");
    rest(&mut h, head.center());
    assert!(sees(&h, "What the project calls it."));
}
#[test]
fn the_table_says_which_column_was_double_clicked_and_whether_it_was_enter() {
    let mut h = told();
    let y = h.get_by_label("Den Lamp").rect().center().y;
    h.hover_at(pos2(250.0, y)); h.step();
    for _ in 0..2 { press(&mut h, pos2(250.0, y), PointerButton::Primary) }
    h.run_steps(2);
    h.key_press(Key::Enter); h.run_steps(2);
    assert_eq!(h.state().opened, [(3, false, Some(1)), (3, true, None)]);
}
#[test]
fn a_tree_has_a_menu_on_its_empty_space_and_knows_enter_from_a_double_click() {
    #[derive(Default)]
    struct S { tree: Tree, pasted: usize, row: Option<i64>, opened: Vec<(i64, bool)> }
    let mut h = window(S::default(), |ui, s: &mut S| {
        let nodes = [Node::new(1, 0, "Turn on", Icon::None), Node::new(2, 0, "Wait", Icon::None)];
        let out = s.tree.view(&nodes).show(ui);
        if let Some(id) = out.activated { s.opened.push((id, out.entered)) }
        out.menu(|ui, id| if menu::item(ui, Icon::None, "Cut", "").clicked() { s.row = Some(id) });
        out.ground(|ui| if menu::item(ui, Icon::None, "Paste", "").clicked() { s.pasted += 1 });
    });
    let row = h.get_by_label("Wait").rect().center();
    h.hover_at(pos2(300.0, 400.0)); h.step();
    press(&mut h, pos2(300.0, 400.0), PointerButton::Secondary); h.run_steps(4);
    assert!(sees(&h, "Paste") && !sees(&h, "Cut"));
    h.get_by_label("Paste").click(); h.run_steps(4);
    assert_eq!(h.state().pasted, 1);
    h.hover_at(row); h.step();
    press(&mut h, row, PointerButton::Secondary); h.run_steps(4);
    assert!(sees(&h, "Cut") && !sees(&h, "Paste"));
    h.get_by_label("Cut").click(); h.run_steps(4);
    assert_eq!(h.state().row, Some(2));
    h.hover_at(row); h.run_steps(60);
    for _ in 0..2 { press(&mut h, row, PointerButton::Primary) }
    h.run_steps(2);
    h.key_press(Key::Enter); h.run_steps(2);
    assert_eq!(h.state().opened, [(2, false), (2, true)]);
}
#[test]
fn a_property_says_its_sentence_under_the_control() {
    let mut h = window(Props::default(), |ui, s: &mut Props| {
        let p = [Prop::new("rate", "Brightness Rate", "3", Kind::Text).says("How long the lights take to get there."), Prop::new("name", "Name", "Dinner", Kind::Text)];
        s.show(ui, "grid", &p);
    });
    let (field, text, next) = (h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Brightness Rate").rect(), h.get_by_label("How long the lights take to get there.").rect(), h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name").rect());
    assert!(text.top() >= field.bottom() && text.bottom() <= next.top(), "{field:?} {text:?} {next:?}");
    assert!((text.left() - field.left()).abs() < 3.0, "it begins where the control begins: {field:?} {text:?}");
    h.run_steps(1);
}
#[test]
fn a_list_can_be_open_from_the_start_and_takes_typing() {
    let mut h = window((None::<i64>, true), |ui, s: &mut (Option<i64>, bool)| {
        if std::mem::take(&mut s.1) { pickers::open(ui, "Light") }
        let items = [pickers::Item::new(1, "Cans", "Kitchen", Icon::None), pickers::Item::new(2, "Lamp", "Den", Icon::None)];
        pickers::pick(ui, "Light", &mut s.0, &items, "Pick a light", 240.0);
    });
    h.run_steps(3);
    h.event(Event::Text("lamp".into())); h.run_steps(2);
    h.key_press(Key::Enter); h.run_steps(3);
    assert_eq!(h.state().0, Some(2));
    assert!(!sees(&h, "Cans"), "and closed again");
}
#[test]
fn the_name_itself_comes_before_names_that_only_have_it() {
    for (typed, id) in [("cans", 3), ("can", 1), ("lamp", 2)] {
        let mut h = window((None::<i64>, true), |ui, s: &mut (Option<i64>, bool)| {
            if std::mem::take(&mut s.1) { pickers::open(ui, "Light") }
            let items = [pickers::Item::new(4, "Over Cans", "", Icon::None), pickers::Item::new(1, "Cans Kitchen", "", Icon::None), pickers::Item::new(2, "Lamp", "Cans", Icon::None), pickers::Item::new(3, "Cans", "Den", Icon::None)];
            pickers::pick(ui, "Light", &mut s.0, &items, "Pick a light", 240.0);
        });
        h.run_steps(3);
        h.event(Event::Text(typed.into())); h.run_steps(2);
        h.key_press(Key::Enter); h.run_steps(3);
        assert_eq!(h.state().0, Some(id), "{typed}");
    }
}
#[test]
fn a_message_can_stay_longer() {
    let mut h = window(true, |ui, s: &mut bool| if std::mem::take(s) { kit::toast::ok_with(ui.ctx(), "Backed up", "Name it...", "name"); kit::toast::stay(ui.ctx(), 20.0); kit::toast::ok_with(ui.ctx(), "Renamed", "Undo", "undo") });
    // A step is a quarter of a second at most.
    let from = h.ctx.input(|i| i.time);
    while h.ctx.input(|i| i.time) < from + 10.0 { h.step() }
    assert!(sees(&h, "Backed up") && !sees(&h, "Renamed"));
    while h.ctx.input(|i| i.time) < from + 21.0 { h.step() }
    assert!(!sees(&h, "Backed up"));
}
#[test]
fn what_does_not_fit_is_told_whole_when_the_pointer_rests() {
    const LONG: &str = "Advanced Lighting, Scene Evening in the Living Room, Bottom Button";
    let mut h = window((Some(1i64), 0usize, 0usize, Table::default()), |ui, s: &mut (Option<i64>, usize, usize, Table)| {
        pickers::pick(ui, "Scene", &mut s.0, &[pickers::Item::new(1, LONG, "Main", Icon::None), pickers::Item::new(2, "Cans", "", Icon::None)], "Pick", 160.0);
        ui.scope(|ui| { ui.set_max_width(120.0); kit::controls::choice(ui, "Source", &mut s.1, &[(0, "Control4 CORE 3, AUDIO OUT 4"), (1, "TV")], 120.0) });
        ui.scope(|ui| { ui.set_max_width(120.0); kit::tabs::tabs(ui, "t", &mut s.2, &[(0, "Discovered on the network"), (1, "Search")]) });
        const NARROW: &[Column] = &[Column::new("a", "Changed since the backup", 60.0), Column::new("b", "Name", 80.0)];
        s.3.view(NARROW, 1, |_| 1).text(|_, _| "x".into()).show(ui);
    });
    // The whole text stands once more, next to the pointer.
    let mut told = |name: &str, text: &str| {
        let n = h.query_all_by_label(text).count();
        let at = h.query_all_by_label(name).next().unwrap().rect();
        rest(&mut h, pos2(at.left() + 12.0, at.center().y));
        assert!(h.query_all_by_label(text).count() > n, "{name}: {text}");
        rest(&mut h, pos2(690.0, 490.0));
        assert_eq!(h.query_all_by_label(text).count(), n, "and goes away");
    };
    told(LONG, &format!("{LONG}\nMain"));
    told("Source", "Control4 CORE 3, AUDIO OUT 4");
    told("Discovered on the network", "Discovered on the network");
    told("Changed since the backup", "Changed since the backup");
    // What fits says nothing more.
    h.state_mut().1 = 1; h.run_steps(2);
    let at = h.get_by_label("Source").rect().center();
    let n = h.query_all_by_label("TV").count();
    rest(&mut h, at);
    assert_eq!(h.query_all_by_label("TV").count(), n);
}
#[test]
fn a_message_does_not_lie_on_what_the_page_keeps_clear() {
    let mut h = window((true, false), |ui, s: &mut (bool, bool)| {
        if std::mem::take(&mut s.0) { kit::toast::error(ui.ctx(), "No answer") }
        if s.1 { kit::toast::keep_clear(ui.ctx(), egui::Rect::from_min_max(pos2(400.0, 340.0), pos2(700.0, 470.0))) }
    });
    assert!(h.get_by_label("No answer").rect().bottom() > 380.0, "low while there is nothing else");
    h.state_mut().1 = true; h.run_steps(3);
    assert!(h.get_by_label("No answer").rect().bottom() < 340.0);
    h.state_mut().1 = false; h.run_steps(3);
    assert!(h.get_by_label("No answer").rect().bottom() > 380.0, "and back when it is gone");
}
/// Many messages at once never cover the page: the newest stand there, the others wait behind a link.
#[test]
fn older_messages_wait_behind_a_link() {
    let mut h = window(true, |ui, s: &mut bool| if std::mem::take(s) { for t in ["First", "Second", "Third", "Fourth"] { kit::toast::error(ui.ctx(), t) } });
    h.run_steps(3);
    // This window is low: one stands there.
    assert!(sees(&h, "Fourth") && !sees(&h, "Third") && !sees(&h, "First"));
    h.get_by_label("3 more messages").click(); h.run_steps(4);
    assert!(["First", "Second", "Third", "Fourth"].iter().all(|t| sees(&h, t)));
    h.get_by_label("Show fewer messages").click(); h.run_steps(4);
    assert!(!sees(&h, "First"));
    // Closed: the one before takes its place.
    h.get_by_label("Close message").click(); h.run_steps(4);
    assert!(sees(&h, "Third") && sees(&h, "2 more messages"));
    h.get_by_label("Close all").click(); h.run_steps(4);
    assert!(!sees(&h, "Third") && !sees(&h, "Close all"));
}
#[test]
fn a_long_name_of_a_row_takes_a_second_line() {
    let mut h = window((), |ui, _| {
        kit::controls::row(ui, "Volume", |ui| kit::controls::hint(ui, "a"));
        kit::controls::row(ui, "Video's Audio End-Point 2", |ui| kit::controls::hint(ui, "b"));
    });
    let (short, long) = (h.get_by_label("Volume").rect(), h.get_by_label("Video's Audio End-Point 2").rect());
    assert_eq!(short.width(), long.width());
    assert!(long.height() > short.height() && long.height() < 2.0 * short.height(), "{short:?} {long:?}");
    rest(&mut h, long.center());
    assert_eq!(h.query_all_by_label("Video's Audio End-Point 2").count(), 1, "it is all there, so nothing pops up");
}

/// On a system that is marked look only a form shows its values and says why nothing can be typed.
#[test]
fn a_locked_form_says_why() {
    let mut h = window(false, |ui, on: &mut bool| {
        kit::props::lock(ui.ctx(), on.then_some("Look only."));
        assert!(Props::default().show(ui, "f", &[Prop::new("n", "Name", "Den", Kind::Text)]).is_none());
    });
    h.run();
    assert!(h.query_by_label("Look only.").is_none() && !h.get_by_label("Name").accesskit_node().is_disabled());
    *h.state_mut() = true;
    h.run();
    assert!(h.query_by_label("Look only.").is_some() && h.get_by_label("Name").accesskit_node().is_disabled());
}

/// A row of tools that is too short for them goes on in a second line; with more room it is one line again.
#[test]
fn a_row_of_tools_wraps_when_it_is_too_narrow() {
    #[derive(Default)]
    struct S { find: String, which: usize, room: usize, on: bool, less: bool }
    let mut h = Harness::builder().with_size(vec2(360.0, 400.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, s: &mut S| {
        kit::controls::toolbar(ui, |ui| {
            kit::controls::search(ui, &mut s.find, "Find a source", 200.0);
            if s.less { return }
            kit::controls::segments(ui, &mut s.which, &[(0, "All"), (1, "Watch"), (2, "Listen")]);
            kit::controls::choice(ui, "Rooms shown", &mut s.room, &[(0, "All rooms")], 150.0);
            kit::controls::switch(ui, &mut s.on, "System");
        });
        ui.label("under it");
    }, S::default());
    h.run_steps(3);
    let all = ["Find a source", "All", "Watch", "Listen", "Rooms shown", "System"];
    let at = |h: &Harness<S>, n: &str| h.query_all_by_label(n).find(|n| n.accesskit_node().role() != egui::accesskit::Role::Label).unwrap().rect();
    for n in all { let r = at(&h, n); assert!(r.left() >= 0.0 && r.right() <= 360.0, "{n}: {r:?}") }
    let low = all.iter().map(|n| at(&h, n).bottom()).fold(0.0, f32::max);
    assert!(at(&h, "System").top() > at(&h, "Find a source").bottom(), "a second line");
    assert_eq!((at(&h, "All").top(), at(&h, "All").right()), (at(&h, "Listen").top(), at(&h, "Watch").left()), "what belongs together stays together");
    let next = h.get_by_label("under it").rect().top();
    assert!(next >= low && next < low + 20.0, "and what comes next stands right under both: {low} {next}");
    assert!(kit::controls::cut(&h.ctx).is_empty());
    h.set_size(vec2(900.0, 400.0));
    h.run_steps(3);
    assert_eq!(at(&h, "System").center().y, at(&h, "Find a source").center().y, "one line again");
    let one = h.get_by_label("under it").rect().top();
    h.set_size(vec2(360.0, 400.0));
    h.state_mut().less = true;
    h.run_steps(3);
    assert_eq!(h.get_by_label("under it").rect().top(), one, "less in it, one line, no empty second one");
    h.state_mut().less = false;
    h.run_steps(4);
    assert!(at(&h, "System").top() > at(&h, "Find a source").bottom(), "more in it, two lines");
    h.state_mut().less = true;
    h.run_steps(4);
    assert_eq!(h.get_by_label("under it").rect().top(), one, "and one again, in the same room");
}
/// A bar that arranges itself, with its last buttons at the right edge, stays one line when the window gets smaller.
#[test]
fn a_bar_with_buttons_at_the_right_stays_one_line_in_a_smaller_window() {
    let mut h = Harness::builder().with_size(vec2(900.0, 400.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui(|ui| {
        kit::controls::toolbar(ui, |ui| {
            let _ = kit::controls::button(ui, kit::Icon::Add, "First");
            if ui.available_width() > 400.0 { let _ = kit::controls::button(ui, kit::Icon::Add, "Only with much room"); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { let _ = kit::controls::button(ui, kit::Icon::Add, "Last"); });
        });
        ui.label("under it");
    });
    h.run_steps(3);
    let one = h.get_by_label("under it").rect().top();
    for wide in [500.0, 420.0, 360.0, 700.0] {
        h.set_size(vec2(wide, 400.0));
        h.run_steps(4);
        let twice = h.ctx.cumulative_pass_nr() - h.ctx.cumulative_frame_nr();
        h.run_steps(3);
        assert_eq!(h.ctx.cumulative_pass_nr() - h.ctx.cumulative_frame_nr(), twice, "{wide}: drawn once for every picture");
        assert_eq!(h.get_by_label("under it").rect().top(), one, "{wide}: one line");
        let (a, b) = (h.get_by_label("First").rect(), h.get_by_label("Last").rect());
        assert!(a.right() < b.left() && b.right() <= wide && b.right() > wide - 40.0, "{wide}: {a:?} {b:?}");
    }
}
/// Choices that are together wider than the whole pane: the long ones get shorter, none is out of reach.
#[test]
fn choices_that_do_not_fit_get_shorter() {
    let mut h = Harness::builder().with_size(vec2(220.0, 300.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(|ui, s: &mut usize| {
        kit::controls::toolbar(ui, |ui| { kit::controls::segments(ui, s, &[(0, "All"), (1, "In this project"), (2, "On the controller")]); });
    }, 0);
    h.run_steps(3);
    let twice = |h: &Harness<usize>| h.ctx.cumulative_pass_nr() - h.ctx.cumulative_frame_nr();
    let before = twice(&h);
    h.run_steps(3);
    assert_eq!(twice(&h), before, "drawn once for every picture");
    let r = h.get_by_label("On the controller").rect();
    assert!(r.right() <= 220.0 && r.width() > 50.0, "{r:?}");
    h.get_by_label("On the controller").click();
    h.run_steps(2);
    assert_eq!(*h.state(), 2);
}
/// A list that goes on shows its bar, also while the pointer is somewhere else.
#[test]
fn a_list_that_goes_on_says_so() {
    let bars = |rows: usize| {
        let mut h = Harness::builder().with_size(vec2(300.0, 200.0)).with_context_setup(|c| kit::theme::setup(c, &Default::default())).build_ui_state(move |ui, t: &mut kit::Table| {
            let cols = [kit::Column::new("name", "Name", 100.0).grow()];
            t.view(&cols, rows, |r| r as i64).text(|r, _| format!("Row {r}").into()).show(ui);
        }, kit::Table::default());
        h.run_steps(3);
        // The only thing at the right edge that is higher than wide.
        h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect.width() < 9.0 && r.rect.height() > 20.0 && r.rect.right() > 280.0)).count()
    };
    assert_eq!((bars(3), bars(80)), (0, 1));
}
/// The four tabs beside the project in the smallest window read "Loca...", "Disco...", "My D...", "Se...".
#[test]
fn tabs_in_a_narrow_place_keep_their_names() {
    let mut h = window(0usize, |ui, s: &mut usize| {
        ui.scope(|ui| { ui.set_max_width(236.0); kit::tabs::tabs(ui, "t", s, &[(0, "Locations"), (1, "Discovered"), (2, "My Drivers"), (3, "Search")]) });
    });
    // Only a name that is cut is told once more beside the pointer.
    for name in ["Locations", "Discovered", "My Drivers", "Search"] {
        let at = h.query_all_by_label(name).next().unwrap().rect();
        assert!(at.right() <= 260.0, "{name} {at:?}");
        rest(&mut h, at.center());
        assert_eq!(h.query_all_by_label(name).count(), 1, "{name} is cut");
        rest(&mut h, pos2(690.0, 490.0));
    }
}
