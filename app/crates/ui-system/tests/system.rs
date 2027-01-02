//! The page on a recorded session (`session.json`: a real one, cut down, with made-up names).
//! A good first test for a new screen: it is read, clicked, and the calls are checked.
use area::testing::Bench;
use area::record::Recording;
use area::{AreaError, json};
use egui::Key;

fn tape() -> Recording {
    Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        // The ops say themselves how to take them back.
        .on("system", "rename", |a| Ok(json!({ "id": a["id"], "name": a["name"], "undo": [{ "op": "rename", "args": { "id": a["id"], "name": "Before" } }] })))
        .on("system", "move", |a| Ok(json!({ "undo": a["ids"].as_array().into_iter().flatten().rev().map(|id| json!({ "op": "move", "args": { "id": id, "parent": 31 } })).collect::<Vec<_>>() })))
        .on("system", "set_property", |a| Ok(json!({ "id": a["id"], "value": a["value"] })))
        .on("system", "set_light", |a| Ok(json!({ "undo": [{ "op": "set_light", "args": { "id": a["id"], "field": a["field"], "value": 11 } }] })))
        .on("system", "set_room", |_| Err(AreaError::not_confirmed("The controller still reports the old value.")))
}
fn open() -> Bench { let mut t = Bench::sized(ui_system::module(), tape(), 1280.0, 1400.0); t.settle(); t }
/// High enough for the whole page of a light or a keypad.
fn tall() -> Bench { let mut t = Bench::sized(ui_system::module(), tape(), 1280.0, 3600.0); t.settle(); t }

#[test]
fn shows_the_tree_and_the_selected_item() {
    let mut t = open();
    assert!(t.sees("Kitchen") && t.sees("Island Pendants"));
    t.click("Ceiling Lights");
    assert_eq!(t.world().shared.items, vec![225]);
    assert!(t.sees("Min On"), "the settings of the light");
}
/// Every device has its guides there, also one whose driver carries no manual.
#[test]
fn a_device_has_its_guides_on_its_page() {
    let mut t = Bench::sized(ui_system::module(), tape().on("docs", "for_item", |_| Ok(json!({ "guides": [], "more": [] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t.click("Advanced");
    assert_eq!(t.calls("docs", "for_item")[0]["id"], 224, "the device: its second part is not known to the guides");
    assert!(t.sees("No guide for this device") && t.sees("Add a note"));
}
/// The controller counts in milliseconds; people do not.
#[test]
fn how_fast_a_light_moves_is_read_and_typed_in_seconds() {
    let mut t = open();
    t.click("Ceiling Lights");
    t.fill("Click Rate Up", "1.5");
    assert_eq!(t.calls("system", "set_light"), [json!({ "id": 225, "field": "CLICK_RATE_UP", "value": 1500 })]);
}
/// A device can take less than was asked. Then it is said what it made of it, and not "saved".
#[test]
fn what_a_device_made_of_a_value_is_said() {
    let said = "\"Click Rate Up\" is 65000 ms now: the device did not take 70000 ms.";
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "set_light", move |a| Ok(json!({ "value": 65000, "note": said, "undo": [{ "op": "set_light", "args": { "id": a["id"], "field": a["field"], "value": 750 } }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t.fill("Click Rate Up", "70");
    assert!(t.sees(said) && !t.sees("Click Rate Up saved"));
    assert!(t.world().undo.next_undo().is_some(), "and it can still be taken back");
}
#[test]
fn a_setting_is_written_once_and_can_be_undone() {
    let mut t = open();
    t.click("Ceiling Lights");
    t.fill("Min On", "15");
    assert_eq!(t.calls("system", "set_light"), [json!({ "id": 225, "field": "MIN_ON_LEVEL", "value": 15 })]);
    assert!(t.sees("Min On saved"));
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("system", "set_light").last().unwrap()["value"], 11);
}
#[test]
fn a_change_the_controller_did_not_take_is_said() {
    let mut t = open();
    t.click("Theater"); t.click("Miscellaneous");
    t.click("Mute When Paused");
    assert!(t.asked("system", "set_room"));
    assert!(t.sees("The controller still reports the old value."));
    assert!(t.world().undo.next_undo().is_none());
}
#[test]
fn drag_moves_a_device_and_only_where_it_may_go() {
    let mut t = open();
    t.drag("Ceiling Lights", "Kitchen", 0.5);
    assert_eq!(t.calls("system", "move"), [json!({ "id": 225, "parent": 30 })]);
    t.drag("Kitchen", "Theater", 0.5);
    assert_eq!(t.calls("system", "move").len(), 1, "a room does not go into a room");
}
#[test]
fn a_name_is_written_in_its_row() {
    let mut t = open();
    t.click("Television");
    t.right_click("Television");
    t.click("Rename");
    t.h.event(egui::Event::Text("Big Screen".into()));
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "rename"), [json!({ "id": 39, "name": "Big Screen" })]);
    assert_eq!(t.world().undo.next_undo(), Some("rename Television to Big Screen"));
}
/// From a device to its driver, where it is updated, exported and edited.
#[test]
fn a_device_leads_to_its_driver() {
    let mut t = open();
    t.right_click("Ceiling Lights");
    t.click("Update Driver...");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": "adaptive_phase_dimmer.c4i" }) }));
}
#[test]
fn search_keeps_what_is_above() {
    let mut t = open();
    t.fill("Find a room or device", "pendant");
    assert!(t.sees("Island Pendants") && t.sees("Kitchen") && !t.sees("Television"));
}
/// The judge's case: "ZZ Color O" took "ZZ color_light" because it stood first. The name that was typed is meant.
#[test]
fn find_takes_the_name_that_was_typed_before_the_first_row_with_its_letters() {
    let mut t = open();
    // "Remote Hub" stands above and has a c in its driver file; "Remote Control" is what was typed.
    // Typed and Enter, as `fill` does it.
    t.fill("Find a room or device", "remote c");
    assert_eq!(t.world().shared.items, [50]);
    // From there it goes on in the order of the tree, and around.
    run(&mut t, "system.next");
    assert_eq!(t.world().shared.items, [20]);
    run(&mut t, "system.next");
    assert_eq!(t.world().shared.items, [50]);
}
/// A room that was found still shows what is in it, as the whole tree of Composer does. Only the room counts as found.
#[test]
fn a_found_room_shows_its_devices() {
    let mut t = open();
    t.fill("Find a room or device", "kitchen");
    assert!(t.sees("Kitchen") && t.sees("Island Pendants") && t.sees("Sink Light") && t.sees("Under Cabinet"), "its devices are there");
    assert!(!t.sees("Television") && !t.sees("Reading Lamp"), "the others are not");
    assert_eq!(t.world().shared.items, [30], "Enter took the room");
    run(&mut t, "system.next");
    assert_eq!(t.world().shared.items, [30], "its devices were shown, not found");
}
#[test]
fn a_drag_right_after_a_click_works_too() {
    let mut t = open();
    t.click("Sink Light");
    t.drag("Ceiling Lights", "Kitchen", 0.5);
    assert_eq!(t.calls("system", "move").len(), 1);
}

// ---- everything that can be done to the tree ----

fn echo(op: &'static str, answer: area::Value) -> Bench { let mut t = Bench::sized(ui_system::module(), tape().on("system", op, move |_| Ok(answer.clone())), 1500.0, 3600.0); t.settle(); t }
/// Click with a key held down.
fn click_with(t: &mut Bench, m: egui::Modifiers, name: &str) { t.h.get_by_label(name).click_modifiers(m); t.settle() }
use egui_kittest::kittest::{NodeT, Queryable};
/// A command of the menu bar: the shell owns the bar and its keys, so here it is called directly.
fn run(t: &mut Bench, id: &str) {
    let ctx = t.h.ctx.clone();
    let area::testing::World { areas, ops, shared, settings, undo, outbox, .. } = t.world();
    areas[0].run(id, &mut area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox });
    t.settle()
}

#[test]
fn removing_says_what_is_lost_and_asks() {
    let mut t = echo("remove", json!({ "id": 225, "name": "Ceiling Lights", "copy": "/home/user/before.xml" }));
    t.click("Ceiling Lights");
    run(&mut t, "system.remove");
    assert!(t.sees("-  2 connections") && t.sees("-  1 script with 3 steps") && t.sees("-  2 lines in other scripts that use it: Television"));
    t.key(Key::Enter);
    assert!(!t.asked("system", "remove"), "Enter does not remove");
    t.click("Cancel");
    assert!(!t.asked("system", "remove"));
    run(&mut t, "system.remove");
    t.click("Delete");
    assert_eq!(t.calls("system", "remove"), [json!({ "id": 225 })], "the project is saved first unless one says no");
    // Where the copy is, by the page that lists it. Nobody wants to read the path of a file.
    assert!(t.sees("Deleted Ceiling Lights. A safety copy is in Tools > Backup and Restore."), "{:?}", t.names());
    assert!(!t.names().iter().any(|n| n.contains("/home/user/before.xml")));
}
/// The judge's steps: Delete, Remove, Ctrl+Z. The op says how it is put back, and Undo asks for that.
#[test]
fn a_removal_is_taken_back_with_undo() {
    let answer = json!({ "id": 225, "name": "Ceiling Lights", "undo": [{ "op": "put_back", "args": { "what": 7 } }], "not_back": [] });
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "remove", move |_| Ok(answer.clone()))
        .on("system", "put_back", |_| Ok(json!({ "id": 301, "ids": [301], "notes": [], "undo": [{ "op": "remove", "args": { "ids": [301] } }] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    run(&mut t, "system.remove");
    assert!(t.sees("Undo puts it back, with its settings, connections and programming."), "the window says what Undo does");
    assert!(!t.sees("Undo does not bring it back."));
    t.click("Delete");
    assert!(t.sees("Deleted Ceiling Lights. Undo puts it back."));
    assert_eq!(t.world().undo.next_undo(), Some("delete Ceiling Lights"));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("system", "put_back"), [json!({ "what": 7 })]);
    // Done again, it removes the one that was made: that one has another number.
    let w = t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); t.settle();
    assert_eq!(t.calls("system", "remove"), [json!({ "id": 225 }), json!({ "ids": [301] })]);
}
/// What Undo cannot bring back is said when it goes, not when it is missed.
#[test]
fn a_removal_says_what_undo_cannot_bring_back() {
    let mut t = echo("remove", json!({ "id": 225, "name": "Ceiling Lights", "undo": [{ "op": "put_back", "args": { "what": 7 } }], "not_back": ["Ceiling Lights: \"Password\" is a password, enter it again."] }));
    t.click("Ceiling Lights");
    run(&mut t, "system.remove");
    t.click("Delete");
    assert!(t.sees("Deleted Ceiling Lights. Undo puts it back, except for one thing."));
    t.click("Show what");
    assert!(t.sees("What Undo cannot put back") && t.sees("Ceiling Lights: \"Password\" is a password, enter it again."));
}
#[test]
fn several_are_moved_by_menu_and_put_back_with_undo() {
    let mut t = open();
    t.click("Ceiling Lights");
    click_with(&mut t, egui::Modifiers::COMMAND, "Television");
    assert!(t.sees("2 items selected"));
    t.click("Move To...");
    t.click("Pick a place");
    t.click_nth("Kitchen", 2);
    t.click("Move");
    assert_eq!(t.calls("system", "move"), [json!({ "ids": [39, 225], "parent": 30 })]);
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    let back = t.calls("system", "move");
    assert_eq!(back.len(), 3, "each goes back to its own place");
    assert_eq!((&back[1]["id"], &back[2]["id"]), (&json!(225), &json!(39)));
    assert!(back[1]["parent"] == 31 && back[2]["parent"] == 31);
}
#[test]
fn a_removal_without_a_saved_copy_is_remembered() {
    let mut t = echo("remove", json!({ "id": 225 }));
    for _ in 0..2 {
        t.click("Ceiling Lights");
        run(&mut t, "system.remove");
        if !t.asked("system", "remove") { t.click("Back up the project first") }
        t.click("Delete");
    }
    assert_eq!(t.calls("system", "remove"), vec![json!({ "id": 225, "keep_copy": false }); 2]);
}
#[test]
fn a_drag_with_the_copy_key_copies() {
    // Option on a Mac, as in Finder; Ctrl elsewhere.
    let key = if cfg!(target_os = "macos") { egui::Modifiers::ALT } else { egui::Modifiers::CTRL };
    let mut t = echo("copy", json!({ "id": 225, "ids": [225], "names": ["Ceiling Lights"], "notes": [] }));
    t.h.event(egui::Event::ModifiersChanged(key));
    t.drag("Ceiling Lights", "Kitchen", 0.5);
    t.h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    assert_eq!(t.calls("system", "copy"), [json!({ "ids": [225], "parent": 30 })]);
    assert!(!t.asked("system", "move"));
}
#[test]
fn copy_and_paste_with_the_keyboard() {
    let mut t = echo("copy", json!({ "id": 225, "ids": [225], "names": [], "notes": ["Television: its address was not copied"] }));
    t.click("Ceiling Lights");
    t.h.event(egui::Event::Copy); t.settle();
    t.click("Kitchen");
    t.h.event(egui::Event::Paste("Ceiling Lights".into())); t.settle();
    assert_eq!(t.calls("system", "copy"), [json!({ "ids": [225], "parent": 30 })]);
}
#[test]
fn the_funnel_shows_one_kind_of_device() {
    let mut t = open();
    t.click("Filter");
    t.click("Lights");
    t.key(Key::Escape);
    assert!(t.sees("Ceiling Lights") && !t.sees("Television"));
    t.click("Clear All Filters");
    assert!(t.sees("Television"));
}
#[test]
fn collapse_and_expand() {
    let mut t = open();
    run(&mut t, "system.rooms");
    assert!(t.sees("Kitchen") && !t.sees("Ceiling Lights"));
    run(&mut t, "system.expand");
    assert!(t.sees("Ceiling Lights"));
}

// ---- adding ----

/// A double click as fast as a hand does it: the frames of the bench are a quarter of a second apart.
fn double(t: &mut Bench, name: &str) {
    let (at, now) = (t.h.get_all_by_label(name).next().unwrap().rect().center(), t.h.ctx.input(|i| i.time));
    for (n, pressed) in [true, false, true, false].into_iter().enumerate() {
        t.h.input_mut().time = Some(now + 0.05 * (n + 1) as f64);
        t.h.hover_at(at);
        t.h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        t.h.step();
    }
    t.h.input_mut().time = None;
    t.settle();
}
#[test]
fn a_room_and_a_driver_are_added() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_location", |a| Ok(json!({ "id": 30, "name": a["name"] }))).on("system", "add_device", |a| Ok(json!({ "id": 225, "name": a["name"] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    double(&mut t, "Foyer");
    assert_eq!(t.calls("system", "add_location"), [json!({ "kind": "room", "name": "Foyer", "template": "Foyer", "parent": 18 })]);
    // As in Composer, what is new is ready to be named: type the name, press Enter.
    assert!(t.h.query_by_label("Name of Kitchen").is_some(), "the new room is named in its row");
    t.h.event(egui::Event::Text("Mud Room".into())); t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "rename"), [json!({ "id": 30, "name": "Mud Room" })]);
    t.click("Search");
    t.click("6-Button Keypad");
    t.click("Add to Kitchen");
    assert_eq!(t.calls("system", "add_device"), [json!({ "driver": "control4_keypad_kpz-61-w.c4i", "name": "6-Button Keypad", "parent": 30 })]);
    // Enter keeps the name it came with: nothing is sent.
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "rename").len(), 1);
    t.drag("3-Button Keypad", "Theater", 0.5);
    assert_eq!(t.calls("system", "add_device")[1]["parent"], 31);
    t.key(Key::Escape);
    // The first click of a double click selects, which must not move what the second one hits.
    double(&mut t, "6-Button Keypad");
    assert_eq!(t.calls("system", "add_device")[2]["driver"], "control4_keypad_kpz-61-w.c4i");
}
#[test]
fn an_added_room_can_be_undone() {
    let mut t = echo("add_location", json!({ "id": 30, "name": "Room", "undo": [{ "op": "remove", "args": { "ids": [30], "added": [30] } }] }));
    t.click("Main");
    run(&mut t, "system.add_room");
    t.h.event(egui::Event::Text("Pantry".into())); t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "add_location"), [json!({ "kind": "room", "name": "Pantry", "template": "Room", "parent": 18 })]);
    assert_eq!(t.world().undo.next_undo(), Some("add Pantry"));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("system", "remove"), [json!({ "ids": [30], "added": [30] })]);
}
/// What was just made is seen, also when a search hides it. A search that shows it stays.
#[test]
fn a_new_room_is_seen_although_a_search_hides_it() {
    let mut t = echo("add_location", json!({ "id": 31, "name": "Theater" }));
    t.click("Main");
    for (search, stays) in [("main", false), ("theater", true)] {
        t.fill("Find a room or device", search);
        assert!(!t.sees("Island Pendants"));
        run(&mut t, "system.add_room");
        t.h.event(egui::Event::Text("Theater".into())); t.settle();
        t.key(Key::Enter);
        assert_eq!(t.sees("Island Pendants"), !stays, "{search}");
        assert_eq!(t.world().shared.items, [31]);
        t.click("Main");
    }
}
#[test]
fn a_new_experience_button_asks_for_its_rooms() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |_| Ok(json!({ "id": 551, "name": "Now Playing" }))).on("system", "show_in", |_| Ok(json!({}))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    t.click("Search");
    t.click("6-Button Keypad");
    t.click("Add to Kitchen");
    t.key(Key::Escape);
    assert!(t.sees("Watch: shown in 0 of 4 rooms"));
    t.click("Shown in Kitchen");
    t.click("Listen");
    assert!(t.sees("Listen: shown in 0 of 4 rooms"));
    t.click("Show in all");
    assert_eq!(t.calls("system", "show_in"), [json!({ "id": 551, "rooms": [30], "hidden": false, "menu": "Watch" }), json!({ "id": 551, "rooms": [19, 30, 31, 214], "hidden": false, "menu": "Listen" })]);
}

/// An add is undone while its device is selected: then its room is, so the next one can be added.
#[test]
fn what_went_away_leaves_its_room_selected() {
    fn without(n: &mut area::Value, id: i64) {
        if let Some(c) = n["children"].as_array_mut() { c.retain(|c| c["id"] != id); c.iter_mut().for_each(|c| without(c, id)) }
    }
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let full = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "tree").unwrap()["ok"].clone();
    let gone = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let now = gone.clone();
    let tree = move |_: &area::Value| {
        let mut v = full.clone();
        if now.load(std::sync::atomic::Ordering::Relaxed) { match &mut v["tree"] { area::Value::Array(a) => a.iter_mut().for_each(|n| without(n, 225)), n => without(n, 225) } }
        Ok(v)
    };
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "tree", tree), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    assert_eq!(t.world().shared.items, vec![225]);
    gone.store(true, std::sync::atomic::Ordering::Relaxed);
    t.click("Refresh (F5)");
    assert!(!t.sees("Ceiling Lights"));
    assert_eq!(t.world().shared.items, vec![31]);
    t.click("Search");
    t.click("6-Button Keypad");
    assert!(t.sees("Add to Theater"));
}

/// A computer without a driver library still offers what the controller has. When the controller
/// does not hand out its list, the rest is there all the same.
#[test]
fn drivers_come_from_the_controller_too() {
    let list = |a: &area::Value| {
        let d = |file: &str, name: &str, there: bool, here: bool| json!({ "file": file, "name": name, "manufacturer": "Maker", "version": "3", "category": "Lights", "icon": "light", "on_controller": there, "in_library": here });
        let mut all = vec![d("own.c4z", "My Lamp", false, true)];
        if a["source"] != "here" { all.push(d("theirs.c4i", "Built-in Lamp", true, false)) }
        Ok(json!({ "total": all.len(), "categories": ["Lights"], "drivers": all }))
    };
    let info = |_: &area::Value| Ok(json!({ "driver": { "file": "theirs.c4i", "needs_os": "4.0.0" }, "source": "controller" }));
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "drivers", list).on("system", "driver_info", info), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    t.click("Search");
    assert!(t.sees("My Lamp") && t.sees("Built-in Lamp"));
    t.click("On the controller");
    assert!(!t.sees("My Lamp") && t.sees("Built-in Lamp"));
    // The controller's list does not say that this one is made for a later version. Its file does.
    t.click("Built-in Lamp");
    t.settle();
    assert_eq!(t.calls("system", "driver_info"), [json!({ "file": "theirs.c4i" })]);
    let about = "Made for OS 4.0.0 or later. This controller has an older one.\nMaker \ntheirs.c4i\nVersion 3. On the controller";
    assert!(t.sees(about));
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "drivers", move |a| if a["source"] == "here" { list(a) } else { Err(AreaError::new(504, "timeout", "No answer.")) }), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    t.click("Search");
    assert!(t.sees("My Lamp") && !t.sees("Built-in Lamp"));
}

// ---- the pages of an item ----

#[test]
fn a_setup_choice_is_written() {
    let mut t = echo("set_setup", json!({}));
    t.click("Ceiling Lights");
    t.click("Turn on to previous level rather than preset level");
    let c = t.calls("system", "set_setup");
    assert_eq!(c.len(), 1);
    assert_eq!((&c[0]["id"], &c[0]["value"]), (&json!(225), &json!(true)));
}
#[test]
fn room_menus_are_hidden_and_put_in_order() {
    let mut t = echo("set_room_menu", json!({ "devices": 3 }));
    t.click("Kitchen");
    t.click("Navigator");
    assert!(t.sees("Experience Menus"), "{:?}", t.names());
    t.click("Lights");
    t.click_nth("Sink Light", 1);
    t.click("Hide");
    let c = t.calls("system", "set_room_menu").to_vec();
    t.click("Hide in this menu: Sink Light");
    assert_eq!(t.calls("system", "set_room_menu").last().unwrap(), &c[0], "the eye at its row does the same");
    assert_eq!((&c[0]["id"], &c[0]["menu"]), (&json!(30), &json!("Lights")));
    assert!(c[0]["devices"].as_array().unwrap().iter().any(|d| d["id"] == 209 && d["hidden"] == true));
    t.click("Up");
    let c = t.calls("system", "set_room_menu");
    assert_eq!(c[2]["devices"][0]["id"], 209, "it stands first now");
}
/// Apply To takes the switch of the equalizer along when that is asked for.
#[test]
fn a_menu_goes_to_other_rooms_with_the_equalizer() {
    let mut t = echo("copy_room_menus", json!({ "rooms": [31] }));
    t.click("Kitchen");
    t.click("Navigator");
    t.click("Lights");
    t.click("Apply To...");
    t.click("Also Show EQ in Navigator");
    t.click_nth("Theater", 1);
    t.click("Apply");
    assert_eq!(t.calls("system", "copy_room_menus"), [json!({ "id": 30, "menus": ["Lights"], "rooms": [31], "eq_hidden": true })]);
}
/// Another page opens a room on one of its menus.
#[test]
fn a_menu_of_a_room_is_opened_by_its_name() {
    let mut t = echo("set_room_menu", json!({ "devices": 3 }));
    t.world().outbox.push(area::Msg::Other { to: "system", what: "tab", data: json!({ "id": 30, "tab": "navigator", "menu": "watch" }) });
    t.settle();
    t.world().outbox.push(area::Msg::Other { to: "system", what: "tab", data: json!({ "id": 30, "tab": "navigator", "menu": "lights" }) });
    t.settle();
    t.click_nth("Sink Light", 1);
    t.click("Up");
    assert_eq!(t.calls("system", "set_room_menu")[0]["menu"], "Lights");
}
#[test]
fn settings_go_to_others_at_once() {
    let mut t = echo("apply_settings", json!({ "ids": [209, 216], "settings": 2, "changed": 1, "failed": [{ "id": 216, "name": "Island Pendants", "setting": "Min On", "why": "It has no such setting" }], "undo": [{ "op": "set_light", "args": { "id": 209, "field": "MAX_ON_LEVEL", "value": 100 } }, { "op": "set_light", "args": { "id": 209, "field": "MIN_ON_LEVEL", "value": 1 } }] }));
    t.click("Ceiling Lights");
    run(&mut t, "system.apply");
    for setting in ["Min On", "Max On"] {
        let n = t.h.get_all_by_label(setting).count() - 1;
        t.click_nth(setting, n);
    }
    t.click("Select all");
    t.click("Apply");
    // The judge's case: eight settings were eight changes, eight messages and eight undo steps. Now it is one of each.
    let calls = t.calls("system", "apply_settings");
    assert_eq!(calls.len(), 1, "one change for all settings");
    assert_eq!((&calls[0]["ids"], calls[0]["settings"].as_array().unwrap().len()), (&json!([209, 216]), 2));
    assert_eq!(calls[0]["settings"][0], json!({ "what": "light", "key": "MIN_ON_LEVEL", "value": 11, "label": "Min On" }));
    assert!(!t.asked("system", "set_many"));
    assert!(t.sees("1 item changed. 1 setting was refused.") && !t.sees("Island Pendants, Min On: It has no such setting"), "one sentence, however many failed");
    t.click("Show which");
    assert!(t.sees("Kitchen > Island Pendants, Min On: It has no such setting"), "and the list behind its link");
    t.click("Close");
    assert_eq!(t.world().undo.next_undo(), Some("2 settings to 2 others"));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("system", "set_light").len(), 2, "one Undo takes all of it back");
    assert_eq!(t.world().undo.next_undo(), None);
}
/// Where nothing was different nothing is called changed.
#[test]
fn settings_that_others_have_already_are_not_called_changed() {
    let mut t = echo("apply_settings", json!({ "ids": [209], "settings": 1, "changed": 0, "failed": [], "undo": [] }));
    t.click("Ceiling Lights");
    run(&mut t, "system.apply");
    let n = t.h.get_all_by_label("Min On").count() - 1;
    t.click_nth("Min On", n);
    t.click("Select all");
    t.click("Apply");
    assert!(t.sees("They all have these settings already"));
}
#[test]
fn a_preset_is_added_and_removed() {
    let mut t = echo("add_preset", json!({ "id": 1002 }));
    t.click("Ceiling Lights");
    t.click("Add Preset...");
    // The cursor is in the name already, and Enter is Add.
    t.key(Key::Enter);
    assert!(!t.asked("system", "add_preset"), "not without a name");
    t.h.event(egui::Event::Text("Movie".into())); t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "add_preset"), [json!({ "id": 225, "name": "Movie", "level": 50 })]);
}
#[test]
fn an_action_is_sent() {
    let mut t = echo("run_action", json!({}));
    t.click("Front Door Camera");
    t.click("Advanced");
    t.click("Test Motion Event");
    assert_eq!(t.calls("system", "run_action"), [json!({ "id": 351, "command": "Test_Motion_Event" })]);
}
/// A light without hardware cannot come on: the page says what the light reported, not "switched on".
#[test]
fn a_light_that_did_not_come_on_is_not_called_on() {
    let mut t = echo("light_command", json!({ "sent": true, "confirmed": false, "note": "Sink Light (Kitchen) did not go off: it reports 100%. A light that is not identified yet, or has no power, does not answer." }));
    t.click("Kitchen");
    t.click("List View");
    t.click("Sink Light on");
    assert!(t.sees("Sink Light (Kitchen) did not go off: it reports 100%. A light that is not identified yet, or has no power, does not answer."));
    assert!(!t.sees("Sink Light switched off"));
}
#[test]
fn lights_work_from_the_list() {
    let mut t = echo("light_command", json!({}));
    t.click("Kitchen");
    t.click("List View");
    t.click("Sink Light on");
    assert_eq!(t.calls("system", "light_command"), [json!({ "id": 209, "command": "OFF" })]);
}
/// The number of a light is whole at every width: the slider before it gives way.
#[test]
fn the_level_of_a_light_is_never_cut_off() {
    use egui_kittest::kittest::Queryable;
    for wide in [700.0, 840.0, 900.0, 1000.0, 1100.0, 1280.0, 1600.0] {
        let list = json!({ "rooms": [{ "id": 31, "name": "Theater", "devices": [{ "id": 225, "name": "Ceiling Lights", "icon": "light", "driverName": "Dimmer", "level": 100, "on": true }] }], "watch": {} });
        let mut t = Bench::sized(ui_system::module(), tape().on("system", "list_view", move |_| Ok(list.clone())), wide, 1400.0);
        t.settle(); t.click("Theater"); t.click("List View");
        let head = t.h.query_all_by_label("Now").map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        let numbers: Vec<egui::Rect> = t.h.query_all_by_label("100%").map(|n| n.rect()).filter(|r| r.top() > head.bottom() && r.left() > head.left() - 1.0).collect();
        assert!(!numbers.is_empty(), "{wide}");
        // A cell ends 8 before its column does.
        for n in numbers { assert!(n.right() <= head.right() - 8.0, "{wide}: {n:?} in {head:?}") }
    }
}
/// The controller says the old state until the light has moved: the switch does not jump back meanwhile. One that is refused does.
#[test]
fn a_light_switch_stays_where_it_was_put() {
    let on = |t: &Bench| { use egui_kittest::kittest::{NodeT, Queryable}; format!("{:?}", t.h.get_by_label("Sink Light on").accesskit_node().toggled()) };
    let mut t = echo("light_command", json!({}));
    t.click("Kitchen"); t.click("List View");
    let was = on(&t);
    t.click("Sink Light on");
    assert_ne!(on(&t), was, "the list still says the old state, the switch what was asked");
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "light_command", |_| Err(AreaError::conflict("No."))), 1280.0, 1400.0);
    t.settle(); t.click("Kitchen"); t.click("List View"); t.click("Sink Light on");
    assert_eq!(on(&t), was, "refused: it shows what the light reports");
}
#[test]
fn the_project_has_its_own_settings() {
    let mut t = echo("set_project", json!({}));
    t.click("Demo Project");
    t.click("24-hour clock");
    t.click("Lighting Defaults");
    assert!(t.sees("Top/Scene - On Color"));
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "use_24hour_clock", "value": "true" })]);
}
/// What an engraving starts with has names here, not the numbers the controller keeps.
#[test]
fn the_engraving_defaults_and_the_country_are_picked_by_name() {
    let mut t = echo("set_project", json!({}));
    t.click("Demo Project");
    t.click("Country");
    t.click("Canada");
    t.click("Lighting Defaults");
    t.click("Button Finish, Lux");
    t.click("Ivory");
    t.click("Engraving Size");
    t.click("Large, contemporary");
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "country", "value": "CA" }), json!({ "field": "lux_keycap_finish", "value": "2" }), json!({ "field": "text_size", "value": "3" })]);
}
#[test]
fn the_timezone_asks_before_the_controller_restarts() {
    // Which time zones there are follows from the country of the project.
    let r = tape().on("system", "set_project", |_| Ok(json!({}))).on("place", "zones", |a| { assert_eq!(a["country"], "US"); Ok(json!({ "timezone": "America/New_York", "sure": false, "timezones": ["America/New_York", "America/Detroit", "America/Chicago"] })) });
    let mut t = Bench::sized(ui_system::module(), r, 1280.0, 1400.0); t.settle();
    t.click("Demo Project");
    let pick = |t: &mut Bench| { t.click("Timezone"); t.click("America/Detroit") };
    pick(&mut t);
    assert!(!t.asked("system", "set_project"));
    t.click("Cancel");
    pick(&mut t);
    t.click("Change and restart");
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "timezone", "value": "America/Detroit", "confirm": true })]);
}
#[test]
fn a_setting_that_holds_devices_is_picked_by_name() {
    let mut t = open();
    t.click("Front Door Camera");
    assert!(t.sees("Island Pendants (Kitchen)"));
    t.click("Choose...");
    t.click("Ceiling Lights (Theater)");
    t.click("Save");
    assert_eq!(t.calls("system", "set_property"), [json!({ "id": 351, "name": "Linked Lights", "value": "216,225" })]);
    // One device: a list with a search, and "None".
    t.click("Doorbell Light");
    t.click_nth("Island Pendants", 1);
    assert_eq!(t.calls("system", "set_property")[1], json!({ "id": 351, "name": "Doorbell Light", "value": "216" }));
}
/// A driver with a setting of every kind, as `system/item` tells about it.
fn every_kind(item: &mut area::Value) {
    let p = |name: &str, kind: &str, value: &str, more: area::Value| { let mut p = json!({ "name": name, "type": kind, "value": value, "readonly": false, "hidden": false, "password": false, "description": "", "multiselect": false }); p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); p };
    item["setup"] = json!([]); item["light"] = json!([]);
    item["properties"] = json!([
        p("Found", "DYNAMIC_LIST", "None", json!({ "options": ["None", "Den TV"] })), p("Not Yet", "DYNAMIC_LIST", "", json!({})),
        p("LABEL_Net", "LABEL", "------ Network ------", json!({ "readonly": true })), p("Web Page", "LINK", "http://192.0.2.10/", json!({})), p("Slide", "TRACK", "20", json!({ "min": 0, "max": 100 })),
        p("Follow", "VARIABLE_SELECTOR", "", json!({ "variable_type": "number" })), p("Away", "STRING", "x", json!({ "hidden": true })), p("Tint", "COLOR_SELECTOR", "255,160,60", json!({})),
        p("LABEL_End", "LABEL", "Not licensed", json!({ "readonly": true }))]);
    item["actions"] = json!([{ "name": "With Values", "command": "VALUES", "params": [
        { "name": "Text", "type": "STRING", "default": "" }, { "name": "Pick", "type": "LIST", "options": ["Left", "Right"] }, { "name": "Number", "type": "RANGED_INTEGER", "min": 1, "max": 9, "default": "" },
        { "name": "Lamp", "type": "DEVICE_SELECTOR", "choices": [{ "value": "216", "label": "Island Pendants (Kitchen)" }] }, { "name": "Watch", "type": "VARIABLE_SELECTOR" }, { "name": "Tint", "type": "COLOR_SELECTOR" }] }]);
}
/// The camera with a setting of every kind, and a house with three variables.
fn kinds() -> Bench {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let rec = tape().on("system", "item", move |args| {
        let mut item = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "item" && a["args"] == *args).map(|a| a["ok"].clone()).unwrap_or_default();
        if args["id"] == 351 { every_kind(&mut item) }
        Ok(item)
    }).on("tools", "variables", |_| Ok(json!({ "variables": [
        { "device_id": 216, "device": "Island Pendants", "room": "Kitchen", "variable_id": 1001, "name": "LIGHT_LEVEL", "type": 2 }, { "device_id": 216, "device": "Island Pendants", "room": "Kitchen", "variable_id": 1000, "name": "LIGHT_STATE", "type": 4 },
        { "device_id": 100001, "device": "Variables", "room": null, "variable_id": 7, "name": "Guests", "type": 2 }] })));
    let mut t = Bench::sized(ui_system::module(), rec, 1280.0, 1400.0); t.settle(); t.click("Front Door Camera"); t
}
#[test]
fn settings_of_every_kind_have_their_own_control() {
    let mut t = kinds();
    // The driver's headings stand between its settings, without the dashes; the last one, with nothing under it, is a text.
    assert!(t.sees("Network") && t.sees("Not licensed") && !t.sees("------ Network ------") && !t.sees("Away"));
    t.click("Found"); t.click("Den TV");
    t.fill("Slide", "101"); t.key(egui::Key::Enter);
    assert_eq!(t.calls("system", "set_property").len(), 1, "a slider stays between its ends");
    t.fill("Slide", "35"); t.key(egui::Key::Enter);
    assert_eq!(t.calls("system", "set_property"), [json!({ "id": 351, "name": "Found", "value": "Den TV" }), json!({ "id": 351, "name": "Slide", "value": "35" })]);
}
#[test]
fn a_variable_is_picked_by_name() {
    let mut t = kinds();
    t.click("Choose..."); t.click_nth("Follow", 1);
    // Only numbers: that is what this driver asks for.
    assert!(t.sees("Guests") && t.sees("LIGHT_LEVEL") && !t.sees("LIGHT_STATE"));
    t.click("LIGHT_LEVEL"); t.click("Save");
    assert_eq!(t.calls("system", "set_property"), [json!({ "id": 351, "name": "Follow", "value": "216,1001" })]);
}
#[test]
fn an_action_asks_for_its_values() {
    let mut t = kinds();
    t.click("Advanced"); t.click("With Values...");
    t.fill("Number", "12"); t.click("Run");
    assert!(t.calls("system", "run_action").is_empty(), "12 is too much");
    t.fill("Number", "4");
    t.click("Pick"); t.click("Right");
    t.click("Lamp"); t.click_nth("Island Pendants", 1);
    t.click("Watch"); t.click("Guests");
    t.click("Run");
    assert_eq!(t.calls("system", "run_action"), [json!({ "id": 351, "command": "VALUES", "params": { "Text": "", "Pick": "Right", "Number": "4", "Lamp": "216", "Watch": "100001,7", "Tint": "255,255,255" } })]);
}

#[test]
fn a_keypad_is_laid_out_on_its_picture() {
    let mut t = open();
    t.click("Door Keypad");
    // A free place puts a button there; it offers only what fits.
    t.click("Free place 4");
    assert!(t.sees("Add a button"));
    t.h.event(egui::Event::Text("Lights Off".into())); t.settle();
    t.key(Key::Enter);
    // Its name goes onto the key too, unless another text was typed.
    assert_eq!(t.calls("system", "add_button"), [json!({ "id": 561, "button": 3, "slots": 1, "name": "Lights Off", "engraving": "Lights Off" })]);
    // A button on the picture leads to its name.
    t.click("Movie on the keypad"); t.settle();
    t.key(Key::End);
    t.h.event(egui::Event::Text(" Night".into())); t.settle();
    t.key(Key::Enter);
    let c = t.calls("system", "set_button");
    assert_eq!(c.last().unwrap(), &json!({ "id": 561, "of": "keypad", "button": 1, "field": "name", "value": "Movie Night" }));
    // Escape takes back what was typed.
    t.click("Movie on the keypad"); t.settle();
    typed(&mut t, "Something"); t.key(Key::Escape); t.settle();
    assert_eq!(t.calls("system", "set_button").len(), c.len());
    // Up: it changes places with the button above it. Down: into the free place.
    t.click("Move Movie up");
    t.click("Move Movie down");
    t.click("Size of Movie"); t.click("1 Slot High");
    let c = t.calls("system", "arrange_buttons");
    assert_eq!(c, [
        json!({ "id": 561, "buttons": [{ "button": 1, "to": 0, "slots": 2 }, { "button": 0, "to": 2, "slots": 1 }] }),
        json!({ "id": 561, "buttons": [{ "button": 1, "to": 2, "slots": 2 }] }),
        json!({ "id": 561, "buttons": [{ "button": 1, "to": 1, "slots": 1 }] }),
    ]);
    // What cannot be done now says why and does nothing.
    t.click("Rocker Button"); t.click("Down / Up");
    assert_eq!(t.calls("system", "add_button").len(), 1);
    // Taking one off, or all of them, is asked first.
    t.click("Delete Movie");
    assert!(t.sees("Delete \"Movie\"? Its connection and its programming are deleted too. Undo puts it back.") && t.calls("system", "remove_button").is_empty());
    t.click("Delete");
    t.click("Delete All Buttons..."); assert!(t.sees("Delete all 4 buttons? Their connections and their programming are deleted too. Undo puts them back."));
    t.click("Delete All");
    assert_eq!(t.calls("system", "remove_button"), [json!({ "id": 561, "button": 1 }), json!({ "id": 561, "all": true })]);
}
/// The tape with something changed in one item.
fn with(id: i64, change: impl Fn(&mut area::Value) + Send + Sync + 'static) -> Bench {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let rec = tape().on("system", "item", move |args| {
        let mut item = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "item" && a["args"] == *args).map(|a| a["ok"].clone()).unwrap_or_default();
        if args["id"] == id { change(&mut item) }
        Ok(item)
    });
    let mut t = Bench::sized(ui_system::module(), rec, 1280.0, 3600.0); t.settle(); t
}
#[test]
fn a_new_keypad_can_get_its_first_button() {
    let mut t = with(561, |item| item["buttons"] = json!([]));
    t.click("Door Keypad");
    assert!(t.sees("This keypad has no buttons yet. Click a free place on it to put one there."));
    t.click("Rocker Button");
    assert_eq!(t.calls("system", "add_button"), [json!({ "id": 561, "kind": "rocker" })]);
}
#[test]
fn a_preset_can_be_tried() {
    let mut t = tall();
    t.click("Ceiling Lights");
    t.click("Test On: sets the light to it now");
    assert_eq!(t.calls("system", "light_command")[0]["command"], "SET_LEVEL");
}
#[test]
fn what_is_only_shown_cannot_be_changed() {
    let mut t = with(561, |item| { item["setup"] = json!([
        { "key": "relay.current_state", "label": "State", "group": "Relay", "unit": "", "help": "", "value": "Open", "kind": "read" },
        { "key": "relay.relay_inverted", "label": "Invert Relay", "group": "Relay", "unit": "", "help": "", "value": false, "kind": "bool" }]); });
    t.click("Door Keypad");
    assert!(t.sees("Open"));
    t.click("Invert Relay");
    assert_eq!(t.calls("system", "set_setup"), [json!({ "id": 561, "key": "relay.relay_inverted", "value": true })]);
}

// ---- what a device keeps as a list ----

/// The page of item 225 with these parts of its answer, and the answers to other ops.
fn listing(parts: area::Value, more: &[(&'static str, area::Value)]) -> Bench {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let mut rec = tape().on("system", "item", move |args| {
        let mut item = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "item" && a["args"] == *args).map(|a| a["ok"].clone()).unwrap_or_default();
        if args["id"] == 225 { for (k, v) in parts.as_object().unwrap() { item[k] = v.clone() } }
        Ok(item)
    });
    for (op, answer) in more { let answer = answer.clone(); rec = rec.on("system", op, move |_| Ok(answer.clone())) }
    let mut t = Bench::sized(ui_system::module(), rec, 1500.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t
}

#[test]
fn the_lights_of_a_load_group_are_chosen_from_a_list() {
    let lights = json!({ "lights": [{ "id": 41, "name": "Left Lamp", "room": "Kitchen", "in": true }, { "id": 42, "name": "Right Lamp", "room": "Kitchen", "in": false }, { "id": 43, "name": "Shelf", "room": "Theater", "in": false }] });
    let mut t = listing(json!({ "group": [{ "id": 41, "name": "Left Lamp", "room": "Kitchen" }] }), &[("group_lights", lights), ("set_group", json!({}))]);
    t.click("Lights");
    assert!(t.sees("Left Lamp") && t.sees("1 light"));
    t.click("Choose lights...");
    assert!(t.sees("1 of 3 selected"));
    t.click("Shelf");
    t.click("Save");
    assert_eq!(t.calls("system", "set_group"), [json!({ "id": 225, "lights": [41, 43] })]);
    assert!(t.sees("Lights of the group saved"));
    t.click("Left Lamp");
    t.click("Remove from Group");
    assert_eq!(t.calls("system", "set_group").last().unwrap(), &json!({ "id": 225, "lights": [] }));
}

#[test]
fn zones_are_named_and_sorted_where_they_stand() {
    let zones = json!({ "zones": [{ "zone": 1, "name": "Front Door", "type": 2, "chime": true, "hidden": false, "controllable": false, "pulse": true, "open": true }, { "zone": 2, "name": "Hall Motion", "type": 5, "chime": false, "hidden": false, "controllable": false, "pulse": true, "open": false }], "zone_types": [{ "value": 2, "label": "Exterior door" }, { "value": 5, "label": "Motion sensor" }] });
    let mut t = listing(zones, &[("set_zone", json!({}))]);
    t.click("Zones");
    assert!(t.sees("2 zones"));
    t.fill("Name of Hall Motion", "Stairs");
    t.click("Front Door: hidden");
    let set = |zone: i64, field: &str, value: area::Value| json!({ "id": 225, "zone": zone, "field": field, "value": value });
    assert_eq!(t.calls("system", "set_zone"), [set(2, "name", json!("Stairs")), set(1, "hidden", json!(true))]);
    t.click("Zone Type of Front Door");
    t.click("Motion sensor");
    assert_eq!(t.calls("system", "set_zone").last().unwrap(), &set(1, "type", json!(5)));
}

#[test]
fn a_partition_is_shown_on_touch_screens() {
    let mut t = listing(json!({ "screens": [{ "id": 77, "name": "Kitchen Screen", "room": "Kitchen", "panel": true, "entry_chime": false, "chime": false }] }), &[("set_panel_screen", json!({}))]);
    t.click("UI Associations");
    t.click("Kitchen Screen: entry and exit chime");
    assert_eq!(t.calls("system", "set_panel_screen"), [json!({ "id": 225, "screen": 77, "field": "entry_chime", "value": true })]);
}

#[test]
fn one_day_of_a_schedule_goes_to_the_others() {
    let entry = |day: i64, entry: i64, name: &str, time: &str, heat: f64| json!({ "day": day, "entry": entry, "name": name, "time": time, "on": true, "heat": heat, "cool": 78.0 });
    let week: Vec<area::Value> = (0..7).flat_map(|d| [entry(d, 0, "Wake", "06:00", if d == 1 { 70.0 } else { 68.0 }), entry(d, 1, "Sleep", "22:00", 62.0)]).collect();
    let mut t = listing(json!({ "schedule": { "unit": "F", "entries": week } }), &[("set_schedule", json!({}))]);
    t.click("Schedule");
    t.click("Mon");
    t.fill("Wake at", "6:15 am");
    assert_eq!(t.calls("system", "set_schedule"), [json!({ "id": 225, "changes": [{ "day": 1, "entry": 0, "time": "6:15 am" }] })]);
    t.fill("Sleep heat to", "61");
    assert_eq!(t.calls("system", "set_schedule").last().unwrap()["changes"], json!([{ "day": 1, "entry": 1, "heat": 61.0 }]));
    t.click("Copy this day to");
    t.click("Saturday and Sunday");
    // Only what differs is sent.
    let all = t.calls("system", "set_schedule").last().unwrap()["changes"].clone();
    assert_eq!(all.as_array().unwrap().iter().map(|c| (c["day"].as_i64().unwrap(), c["entry"].as_i64().unwrap(), c["heat"].as_f64().unwrap())).collect::<Vec<_>>(), [(0, 0, 70.0), (6, 0, 70.0)]);
    assert!(t.sees("Monday for Saturday and Sunday saved"));
}

/// Two parts of a device can keep settings of the same kind.
#[test]
fn every_heading_stands_there_once() {
    let row = |key: &str, group: &str| json!({ "key": key, "label": key, "group": group, "unit": "", "help": "", "value": false, "kind": "bool" });
    let t = listing(json!({ "light": [], "properties": [], "setup": [row("one", "Its climate"), row("two", "Vacation"), row("three", "Its climate")] }), &[]);
    let top = |s: &str| t.h.query_all_by_label(s).map(|n| n.rect().top()).collect::<Vec<_>>();
    assert_eq!(top("Its climate").len(), 1);
    let at: Vec<f32> = ["Its climate", "one", "three", "Vacation", "two"].iter().map(|s| top(s)[0]).collect();
    assert!(at.is_sorted(), "{at:?}");
}

/// The names the area gives to kinds of devices are all in the icon set.
#[test]
fn every_kind_of_device_has_its_icon() {
    for name in "network pool fireplace voice light controller touchscreen remote projector tv tuner receiver amplifier music disc satellite media-player thermostat fan blinds camera doorstation lock security keypad garage motion relay sensor grid zigbee device project site building floor room agent".split(' ') {
        assert!(kit::Icon::named(name) != kit::Icon::Unknown, "{name}");
    }
}

/// Found, selected, and the search cleared: it stands there in its place in the tree.
#[test]
fn what_was_found_stays_in_view_when_the_search_ends() {
    let mut t = open();
    run(&mut t, "system.rooms");
    assert!(!t.sees("Island Pendants"), "the rooms are closed");
    t.fill("Find a room or device", "pendants");
    t.click("Island Pendants");
    t.click("Clear search");
    assert_eq!(t.world().shared.items.len(), 1);
    assert!(t.sees("Ceiling Lights") || t.sees("Sink Light"), "its room is open");
    assert!(t.sees("Island Pendants"));
}

/// The drivers' own pictures: only when they are switched on, asked for once, and only those the tree names.
#[test]
fn the_tree_can_show_the_pictures_of_the_drivers() {
    const RED: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR4nGM4IScHRAwQCgAfJgQRoo8irwAAAABJRU5ErkJggg==";
    let mut t = echo("pictures", json!({ "pictures": [{ "image": "c4z:nv_shield_tv/icons/device_sm.gif", "mime": "image/png", "data": RED }, { "image": "c4z:Channels/composer/ico_16_channels.gif", "mime": "image/gif", "data": "not a picture" }], "missing": [] }));
    assert!(!t.asked("system", "pictures"));
    run(&mut t, "system.pictures");
    let asked = t.calls("system", "pictures");
    assert_eq!((asked.len(), asked[0]["images"].as_array().unwrap().len()), (1, 6));
    // The project is read again, the pictures are not. The switch is remembered.
    run(&mut t, "system.refresh");
    t.click("Kitchen");
    assert_eq!(t.calls("system", "pictures").len(), 1);
    assert!(t.world().settings.flag("system.pictures"));
    run(&mut t, "system.pictures");
    assert!(t.sees("Kitchen") && !t.world().settings.flag("system.pictures"));
}

/// What `replace_plan` says about a light that is exchanged, and `replace` once it is done.
fn exchange(network: bool) -> Recording {
    let rows = json!([
        { "kind": "step", "ok": true, "text": "When Kitchen->Keypad Evening button is pushed: Set Ceiling Lights to 40%", "note": "" },
        { "kind": "connection", "ok": true, "text": "Toggle Button Link to Kitchen->Keypad->Evening", "note": "" },
        { "kind": "event", "ok": false, "text": "When Ceiling Lights is tapped five times", "note": "The new one does not have this event." },
    ]);
    let left = rows[2].clone();
    tape()
        .on("system", "replace_plan", move |a| Ok(json!({ "id": a["id"], "with": a["with"], "rows": rows, "ready": 2, "left": 1, "settings": { "set": if a["settings"] == true { json!(["Click Rate Up", "Cozy"]) } else { json!([]) }, "left": [] }, "network": { "address": "192.0.2.50", "can_take": network } })))
        .on("programming", "restore", |a| Ok(json!({ "undo": [{ "area": "programming", "op": "restore", "args": a }] })))
        .on("system", "replace", move |a| Ok(json!({ "id": a["with"], "name": "Ceiling Lights", "moved": { "scripts": 3, "connections": 1, "scenes": 0 }, "left": [left], "notes": [], "settings": { "left": [] }, "old": if a["remove"] == true { json!(null) } else { a["id"].clone() }, "undo": [{ "op": "rename", "args": { "id": a["id"], "name": "Ceiling Lights" } }, { "area": "programming", "op": "restore", "args": { "device": 7, "event": 1 } }] })))
}
fn replacing(r: Recording) -> Bench {
    let mut t = Bench::sized(ui_system::module(), r, 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    run(&mut t, "system.replace");
    t.click("One that is in the project");
    t.click("Pick the new device");
    // The first one with that name stands in the tree behind the dialog.
    t.click_nth("Reading Lamp", 1);
    t
}
#[test]
fn a_device_takes_the_place_of_another() {
    let mut t = replacing(exchange(true));
    assert!(t.sees("Stays on the old one") && t.sees("1 script on its events") && t.sees("The new one does not have this event."));
    assert!(t.sees("Moves to the new one") && t.sees("1 line in a script, 1 connection") && t.sees("Copy its settings and buttons (2)"));
    t.click("Take over the network address 192.0.2.50");
    t.click("Replace");
    assert_eq!(t.calls("system", "replace"), [json!({ "id": 225, "with": 241, "settings": true, "name": true, "room": true, "remove": false, "address": true, "confirm": true })]);
    // What a person has to look at is not a message that goes away by itself.
    assert!(t.sees("Ceiling Lights is replaced. 3 scripts, 1 connection now belong to the new one.") && t.sees("When Ceiling Lights is tapped five times"));
    assert_eq!(t.world().shared.items, vec![241]);
    // The old one stays until a person deletes it, with the same question as always.
    t.click("Delete the old one...");
    assert_eq!(t.world().shared.items, vec![225]);
    assert!(t.sees("-  2 connections"));
    t.click("Cancel");
    // Undo runs the calls of every area it touched.
    t.click("Reading Lamp");
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!((t.calls("system", "rename").len(), t.calls("programming", "restore")), (1, vec![json!({ "device": 7, "event": 1 })]));
    let titles = format!("{:?}", t.world().undo.titles());
    assert_eq!(t.world().shared.items, vec![225], "the device it was about, not the one that stood in for it: {titles}");
}
#[test]
fn a_replacement_that_stopped_can_be_taken_back() {
    let mut t = replacing(exchange(false).on("system", "replace", |_| Err(AreaError::not_confirmed("The scene still shows 30.").with_detail(json!({ "undo": [{ "op": "rename", "args": { "id": 225, "name": "Ceiling Lights" } }] })))));
    t.click("Replace");
    assert!(t.sees("The scene still shows 30."));
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("system", "rename"), [json!({ "id": 225, "name": "Ceiling Lights" })]);
}
#[test]
fn a_new_device_comes_from_its_driver() {
    let known = json!({ "drivers": [{ "file": "0_10v_dimmer.c4i", "name": "0-10v Dimmer", "category": "Lights" }, { "file": "adaptive_phase_dimmer.c4i", "name": "Adaptive Phase Dimmer", "category": "Lights" }], "categories": ["Lights"], "controls": [], "count": 2 });
    let mut t = Bench::sized(ui_system::module(), exchange(false).on("system", "drivers", move |_| Ok(known.clone())), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    run(&mut t, "system.replace");
    t.click("Pick its driver");
    // The first in the list is the driver it has: then there is an easier way, and it is said.
    t.key(Key::Enter);
    let same = "The same model again? Then nothing has to be replaced: leave it in the project and identify the new device on it.";
    assert!(t.sees(same));
    t.click("Adaptive Phase Dimmer");
    t.click("0-10v Dimmer");
    assert!(!t.sees(same));
    t.click("Replace");
    assert_eq!(t.calls("system", "replace"), [json!({ "id": 225, "driver": "0_10v_dimmer.c4i", "settings": true, "name": true, "room": true, "remove": false, "confirm": true })]);
}
/// The buttons of an old keypad are numbered in another way: a person says which is which.
#[test]
fn each_button_of_an_old_keypad_gets_its_place() {
    let keys = json!({ "old": [{ "button": 0, "name": "Button 1" }, { "button": 1, "name": "Button 2" }], "new": [{ "button": 0, "name": "Evening" }, { "button": 3, "name": "Away" }], "pairs": [{ "old": 0, "new": 0 }, { "old": 1, "new": 3 }], "made": false });
    let mut t = replacing(tape().on("system", "replace_plan", move |_| Ok(json!({ "rows": [{ "kind": "event", "ok": true, "text": "When button 1 is pressed", "note": "Goes to: Evening is pushed" }], "ready": 1, "left": 0, "settings": { "set": [], "left": [] }, "buttons": keys, "network": {} }))).on("system", "replace", |a| Ok(json!({ "id": a["with"], "moved": {}, "left": [], "notes": [], "undo": [] }))));
    t.click("Button 1");
    t.click("Away");
    // One button cannot stand for two: the other one is free now.
    assert_eq!(t.calls("system", "replace_plan").last().unwrap()["buttons"], json!([{ "old": 0, "new": 3 }]));
    t.click("Button 2");
    t.click("Evening");
    t.click("Replace");
    assert_eq!(t.calls("system", "replace")[0]["buttons"], json!([{ "old": 0, "new": 3 }, { "old": 1, "new": 0 }]));
}

/// Enter in the search field, F3 and Shift+F3 go from one to the next.
#[test]
fn what_is_searched_for_is_gone_through_with_the_keyboard() {
    let mut t = open();
    let at = |t: &mut Bench| t.world().shared.items.clone();
    run(&mut t, "system.next");
    assert_eq!(at(&mut t), [1], "nothing is searched for");
    run(&mut t, "system.find");
    t.h.event(egui::Event::Text("light".into())); t.settle();
    t.key(Key::Enter);
    let first = at(&mut t);
    assert_ne!(first, [1]);
    // The cursor is still in the field: the same key goes on.
    t.key(Key::Enter);
    let second = at(&mut t);
    assert_ne!(first, second);
    run(&mut t, "system.previous");
    assert_eq!(at(&mut t), first);
    run(&mut t, "system.previous");
    assert!(at(&mut t) != first && at(&mut t) != second, "before the first comes the last");
    run(&mut t, "system.next");
    assert_eq!(at(&mut t), first);
}
/// The page of a light also says in which lighting scenes it is.
#[test]
fn a_light_names_its_lighting_scenes() {
    let mut t = Bench::sized(ui_system::module(), tape().on("agents", "scenes", |_| Ok(json!({ "agent_id": 77, "scenes": [{ "scene_id": 0, "name": "Movie night", "member_ids": [225, 241] }, { "scene_id": 1, "name": "Away", "member_ids": [241] }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t.click("Summary");
    assert!(t.sees("Lighting scenes it is in") && t.sees("Movie night") && !t.sees("Away"));
    t.click("Movie night");
    // Straight to that scene, by its toggle link.
    assert!(t.world().sent.contains(&area::Msg::Other { to: "agents", what: "scene", data: json!({ "agent": 77, "binding": 1 }) }));
}

/// A device that announces itself: it shows up by itself, its button points at it, and it is added
/// with its address.
#[test]
fn a_device_is_added_by_pressing_its_button() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |a| Ok(json!({ "id": 225, "name": a["name"], "address": "192.0.2.10" }))), 1280.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    t.click("Discovered");
    let told = |t: &mut Bench, name: &str, data: area::Value| { t.world().ops.put(area::LiveEvent { kind: "event", name: name.into(), data }); t.settle() };
    // One the controller did not know yet: the list is read again, nothing is selected.
    let asked = t.calls("system", "discovered").len();
    told(&mut t, "OnPhysicalDeviceAdded", json!({ "uuid": "demo:tv-demo-tv" }));
    told(&mut t, "OnSDDPDeviceDiscover", json!({ "uuid": "demo-tv", "discovered": "1" }));
    assert!(t.calls("system", "discovered").len() > asked);
    assert!(!t.sees("Example Demo TV\ndemo-tv, 192.0.2.10\nDriver: demo_tv.c4z\nType: demo:tv"));
    // Its button: that is the one.
    told(&mut t, "OnSDDPDeviceDiscover", json!({ "uuid": "demo-tv", "discovered": "1" }));
    assert!(t.sees("Example Demo TV\ndemo-tv, 192.0.2.10\nDriver: demo_tv.c4z\nType: demo:tv"));
    assert!(!t.asked("system", "add_device"), "it is only shown");
    t.click("Auto add identified devices");
    told(&mut t, "OnSDDPDeviceDiscover", json!({ "uuid": "demo-tv", "discovered": "0" }));
    assert!(!t.asked("system", "add_device"), "it went, it was not pressed");
    told(&mut t, "OnSDDPDeviceDiscover", json!({ "uuid": "demo-tv", "discovered": "1" }));
    assert_eq!(t.calls("system", "add_device"), [json!({ "driver": "demo_tv.c4z", "found": "demo-1", "name": "Demo TV", "parent": 30 })]);
    assert!(t.sees("Added Demo TV at 192.0.2.10"));
    assert!(t.sees("New Device"), "a device that came by its button is named while one stands in front of it");
}

/// A house with four plates: a dimmer, a keypad, a Lux keypad and one that holds something odd.
fn plates() -> Bench { plates_with(tape()) }
fn plates_with(rec: Recording) -> Bench {
    let answer = json!({
        "devices": [
            { "id": 225, "row": 225, "name": "Ceiling Lights", "room": "Kitchen", "lux": false, "style": { "FINISH": "0", "TEXT_SIZE": "2", "ENGRAVING_ALIGNMENT": "0" }, "texts": [{ "button": null, "name": "", "text": "", "plain": true, "takes": "lines" }] },
            { "id": 561, "row": 561, "name": "Door Keypad", "room": "Den", "lux": false, "style": { "FINISH": "0", "TEXT_SIZE": "2", "ENGRAVING_ALIGNMENT": "0" }, "texts": [
                { "button": 0, "name": "Evening", "text": "", "plain": true, "takes": "line" },
                { "button": 1, "name": "Movie", "text": "Goodnight House", "plain": true, "takes": "lines", "problem": "Probably too long for the key." }] },
            { "id": 600, "row": 599, "name": "Hall - Keypad", "room": "Den", "lux": true, "style": { "FINISH": "4", "TEXT_SIZE": "4", "ENGRAVING_ALIGNMENT": "1" }, "texts": [
                { "button": 2, "name": "Away", "text": "Away", "plain": true, "takes": "line" }, { "button": 5, "name": "Up", "text": "[icon 109]", "plain": true, "takes": "icon" }, { "button": 3, "name": "Odd", "text": "A | B", "plain": false, "takes": "line" }] },
        ],
        "choices": { "FINISH": [{ "value": "0", "label": "White" }, { "value": "4", "label": "Black" }], "TEXT_SIZE": [{ "value": "0", "label": "Standard" }, { "value": "2", "label": "Standard, contemporary" }, { "value": "4", "label": "Standard, Lux" }, { "value": "5", "label": "Large, Lux" }], "ENGRAVING_ALIGNMENT": [{ "value": "0", "label": "Center" }, { "value": "1", "label": "Left" }] },
        "defaults": { "FINISH": "4", "TEXT_SIZE": "2", "ENGRAVING_ALIGNMENT": "0" }, "lux_defaults": { "FINISH": "0", "TEXT_SIZE": "4", "ENGRAVING_ALIGNMENT": "0" }, "colors": { "top_on": "#00ff00", "backlight": "#223344" },
    });
    // What is written stands there when it is read again.
    let state = std::sync::Arc::new(std::sync::Mutex::new(answer));
    let (read, write) = (state.clone(), state);
    let r = rec.on("system", "engraving", move |_| Ok(read.lock().unwrap().clone())).on("system", "set_engraving", move |a| {
        let (mut s, mut done, mut undo) = (write.lock().unwrap(), vec![], vec![]);
        for t in a["texts"].as_array().unwrap() {
            let d = s["devices"].as_array_mut().unwrap().iter_mut().find(|d| d["id"] == t["id"]).unwrap();
            let name = d["name"].clone();
            let m = d["texts"].as_array_mut().unwrap().iter_mut().find(|m| m["button"] == t["button"]).unwrap();
            undo.push(json!({ "id": t["id"], "button": t["button"], "text": m["text"] }));
            m["text"] = t["text"].clone();
            m.as_object_mut().unwrap().remove("problem");
            done.push(json!({ "id": t["id"], "name": name, "what": t["button"] }));
        }
        Ok(json!({ "done": done, "failed": [], "same": [], "undo": [{ "op": "set_engraving", "args": { "texts": undo } }] }))
    }).on("system", "set_many", |a| Ok(json!({ "done": a["ids"].as_array().unwrap().iter().map(|i| json!({ "id": i })).collect::<Vec<_>>(), "failed": [], "undo": [] })))
      .on("system", "apply_defaults", |a| Ok(json!({ "done": a["ids"].as_array().unwrap().iter().flat_map(|i| [json!({ "id": i, "what": "FINISH" }), json!({ "id": i, "what": "TEXT_SIZE" })]).collect::<Vec<_>>(), "failed": [], "same": [], "undo": [] })));
    let mut t = Bench::sized(ui_system::module(), r, 1280.0, 900.0);
    t.settle();
    t.click("Demo Project"); t.click("Engraving");
    t
}
fn typed(t: &mut Bench, text: &str) { t.h.event(egui::Event::Text(text.into())); t.settle() }

/// Typed from one text to the next, like in a spreadsheet, each saved as it is left.
#[test]
fn everything_engraved_is_typed_on_one_page() {
    let mut t = plates();
    assert!(t.sees("Ceiling Lights") && t.sees("Door Keypad") && t.sees("Den, White, Standard, contemporary, Center") && t.sees("Den, Black, Standard, Lux, Left"));
    t.click("Text of Engraving, Ceiling Lights");
    typed(&mut t, "Reading | Lamp");
    assert!(t.calls("system", "set_engraving").is_empty(), "nothing is written while it is typed");
    t.key(Key::Enter); t.settle();
    assert_eq!(t.calls("system", "set_engraving"), [json!({ "texts": [{ "id": 225, "button": null, "text": "Reading | Lamp" }] })]);
    // The cursor is in the next one.
    typed(&mut t, "Evening"); t.key(Key::Tab); t.settle();
    assert_eq!(t.calls("system", "set_engraving").last().unwrap(), &json!({ "texts": [{ "id": 561, "button": 0, "text": "Evening" }] }));
    // Enter selects what stands in the next one, so typing would replace it; clicking puts the cursor at its end.
    typed(&mut t, "Night");
    assert!(t.sees("Night") && !t.sees("Goodnight HouseNight"));
    t.key(Key::Escape); t.settle();
    t.click("Text of Movie, Door Keypad");
    // Over the one that is only shown, and back up. Nothing changed, so nothing is written.
    for _ in 0..3 { t.key(Key::Enter); t.settle(); }
    t.key(Key::ArrowUp); t.settle();
    assert_eq!(t.calls("system", "set_engraving").len(), 2);
    // What Composer would not take is said while it is typed; Escape gives the old text back.
    t.click("Text of Away, Hall - Keypad");
    typed(&mut t, " <3");
    assert!(t.sees("\"<\" cannot be engraved."));
    t.key(Key::Escape); t.settle();
    assert!(!t.sees("\"<\" cannot be engraved.") && t.calls("system", "set_engraving").len() == 2);
    assert!(t.sees("Probably too long for the key."), "one stood there already");
    // Another window in front is no reason to write half a text.
    t.click("Text of Away, Hall - Keypad");
    typed(&mut t, "from h");
    t.h.event(egui::Event::WindowFocused(false)); t.h.input_mut().focused = false; t.settle();
    assert_eq!(t.calls("system", "set_engraving").len(), 2);
    t.h.input_mut().focused = true; t.settle();
    typed(&mut t, "ome"); t.key(Key::Escape); t.settle();
    // Ctrl+Z in a text that was not touched means the last change, in one that was the typing itself.
    let runs = |t: &mut Bench| t.world().sent.iter().filter(|m| matches!(m, area::Msg::Run(what) if what == "app.undo")).count();
    t.click("Text of Evening, Door Keypad");
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z); t.settle();
    assert_eq!(runs(&mut t), 1);
    typed(&mut t, " all"); t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z); t.settle();
    assert_eq!(runs(&mut t), 1);
    t.key(Key::Escape); t.settle();
    // Undo takes one back at a time.
    let before = t.calls("system", "set_engraving").len();
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("system", "set_engraving")[before..], [json!({ "texts": [{ "id": 561, "button": 0, "text": "" }] })]);
}
/// A column from a spreadsheet goes down from where the cursor is; names can be taken over.
#[test]
fn a_column_is_pasted_onto_the_buttons() {
    let mut t = plates();
    t.click("Text of Evening, Door Keypad");
    t.h.event(egui::Event::Paste("Hello\nMovie\nLeave\n".into())); t.settle();
    assert_eq!(t.calls("system", "set_engraving"), [json!({ "texts": [{ "id": 561, "button": 0, "text": "Hello" }, { "id": 561, "button": 1, "text": "Movie" }, { "id": 600, "button": 2, "text": "Leave" }] })]);
    assert!(t.sees("Engraving: 3 texts saved"));
    // One word is pasted into the text itself.
    t.click("Text of Engraving, Ceiling Lights");
    t.h.event(egui::Event::Paste("Lamp".into())); t.settle(); t.key(Key::Enter); t.settle();
    assert_eq!(t.calls("system", "set_engraving").last().unwrap(), &json!({ "texts": [{ "id": 225, "button": null, "text": "Lamp" }] }));
}
/// Which texts are left to do, and one look for many devices.
#[test]
fn many_plates_get_one_look() {
    let mut t = plates();
    t.click("Show"); t.click("To look at (1)");
    assert!(t.sees("Door Keypad") && t.h.query_by_label("Text of Movie, Door Keypad").is_some() && t.h.query_by_label("Text of Evening, Door Keypad").is_none());
    t.click("Show"); t.click("Without a text");
    t.click("Use the name");
    assert_eq!(t.calls("system", "set_engraving"), [json!({ "texts": [{ "id": 561, "button": 0, "text": "Evening" }] })]);
    t.click("Show"); t.click("All texts");
    t.click("Tick every device");
    assert!(t.sees("3 devices"));
    t.click("Button Finish"); t.click("Black");
    assert_eq!(t.calls("system", "set_many"), [json!({ "ids": [225, 561, 600], "what": "setup", "key": "*.FINISH", "value": "4" })]);
    t.click("Defaults...");
    assert!(t.sees("Give devices the project's defaults") && t.sees("Black, Standard, contemporary, Center") && t.sees("Lux: White, Standard, Lux, Center") && t.sees("3 of 3 selected"));
    t.click("Status LED colors");
    t.click("Apply");
    assert_eq!(t.calls("system", "apply_defaults"), [json!({ "ids": [225, 561, 600], "what": ["style", "leds"] })]);
    assert!(t.sees("Project defaults: 3 items changed"));
    // The same from the page where the defaults are set.
    t.click("Lighting Defaults"); t.click("Apply To...");
    assert!(t.sees("0 of 3 selected"));
    t.click("Apply");
    assert_eq!(t.calls("system", "apply_defaults").len(), 1, "not without a device");
}

/// A rocker: engraved on its upper half or ordered blank, never laid out, and it goes as one.
#[test]
fn a_rocker_is_one_thing() {
    let half = |button: i64, name: &str| json!({ "of": "keypad", "button": button, "name": name, "slots": 3, "can": ["LED_BEHAVIOR", "ON_COLOR", "OFF_COLOR"], "on_color": "#0000ff", "off_color": "#000000", "led": 2, "led_choices": [{ "value": 2, "label": "Push/Release" }] });
    let mut t = with(561, move |i| {
        let mut top = half(0, "Rocker Top Button");
        for (k, v) in [("engraving", json!("")), ("engraving_plain", json!(true)), ("engraving_takes", json!("lines")), ("order_blank", json!(false))] { top[k] = v }
        i["buttons"] = json!([top, half(3, "Rocker Bottom Button")]);
    });
    t.click("Door Keypad");
    let has = |t: &Bench, name: &str| t.h.query_all_by_label(name).next().is_some();
    assert!(!has(&t, "Size of Rocker Top Button") && !has(&t, "Move Rocker Top Button down") && !has(&t, "engraving of Rocker Bottom Button") && !has(&t, "name of Rocker Top Button"));
    t.click("Order it blank");
    assert_eq!(t.calls("system", "set_button"), [json!({ "id": 561, "of": "keypad", "button": 0, "field": "order_blank", "value": true })]);
    t.click("engraving of Rocker Top Button");
    typed(&mut t, "One | Two | Three");
    assert!(t.sees("Two lines are the most that can be engraved."), "{:?}", t.names());
    t.key(Key::Escape); t.settle();
    assert_eq!(t.calls("system", "set_button").len(), 1);
    t.click("Delete Rocker");
    assert!(t.sees("Delete \"Rocker\"? Its connection and its programming are deleted too. Undo puts it back."));
    t.click("Delete");
    assert_eq!(t.calls("system", "remove_button"), [json!({ "id": 561, "button": 0 })]);
}

// ---- what the plan of December 23 asks for ----

/// Another page opens a device and asks for the Replace window at once: the tree has not been read yet.
#[test]
fn a_command_for_an_item_waits_until_the_tree_has_it() {
    let mut t = Bench::sized(ui_system::module(), tape(), 1280.0, 1400.0);
    let ctx = t.h.ctx.clone();
    let area::testing::World { areas, ops, shared, settings, undo, outbox, .. } = t.world();
    let mut cx = area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox };
    areas[0].receive(area::Msg::OpenItem { area: "system", id: 225 }, &mut cx);
    assert!(areas[0].commands(&cx).iter().find(|c| c.id == "system.replace").unwrap().off.is_none(), "it is not said to be impossible");
    areas[0].run("system.replace", &mut cx);
    t.settle();
    assert!(t.sees("Replace Device") && t.sees("One that is in the project"));
}
/// Enter only keeps the selection: a second device was added by it without anybody seeing it.
#[test]
fn enter_in_the_lists_adds_nothing() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |a| Ok(json!({ "id": 225, "name": a["name"] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    t.click("Foyer"); t.key(Key::Enter);
    assert!(!t.asked("system", "add_location"));
    t.click("Search"); t.click("6-Button Keypad"); t.key(Key::Enter);
    assert!(!t.asked("system", "add_device"));
    double(&mut t, "6-Button Keypad");
    assert_eq!(t.calls("system", "add_device").len(), 1);
    // Named, the cursor is back in the driver search and its text is marked: typing replaces it.
    t.key(Key::Enter);
    typed(&mut t, "3-button");
    assert!(t.sees("3-Button Keypad") && !t.sees("6-Button Keypad"));
}
/// What another device was looked at with does not stay.
#[test]
fn every_item_opens_on_its_first_tab() {
    let mut t = open();
    t.click("Ceiling Lights"); t.click("Room Visibility");
    assert!(t.sees("Rooms whose Navigator shows this device."));
    t.click("Island Pendants");
    assert!(t.sees("Min On") && !t.sees("Rooms whose Navigator shows this device."));
}
/// The keys work while the cursor is in the search field: F3, and Delete for what was found.
#[test]
fn the_search_field_knows_f3_and_delete() {
    let mut t = open();
    t.fill("Find a room or device", "light");
    let first = t.world().shared.items.clone();
    assert!(t.h.query_all_by_role(egui::accesskit::Role::Label).any(|n| n.value().is_some_and(|v| v.contains(" of "))), "which one of how many");
    t.key(Key::F3);
    assert_ne!(t.world().shared.items, first);
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::F3); t.settle();
    assert_eq!(t.world().shared.items, first);
    t.key(Key::Delete);
    assert!(t.sees("Undo puts it back, with its settings, connections and programming."));
    t.click("Cancel");
    t.fill("Find a room or device", "roku");
    assert!(t.sees("Nothing in the project matches \"roku\""));
    t.click("Search the drivers for \"roku\"");
    assert!(t.sees("No driver on this computer or the controller matches \"roku\""));
    assert!(!t.asked("drivers", "online_search"), "nothing is searched online unasked");
}
/// The controller keeps "hidden", the switch says "show", as Composer's does.
#[test]
fn show_eq_is_the_right_way_round() {
    let mut t = open();
    t.click("Theater"); t.click("Navigator");
    t.click("Show EQ in Navigator");
    assert_eq!(t.calls("system", "set_room"), [json!({ "id": 31, "field": "eq_hidden", "value": false })], "the room hides it, and the switch was off; now it is shown");
}
/// Colors that come from the connection are seen, and cannot be clicked.
#[test]
fn locked_colors_stay_in_sight() {
    let mut t = with(561, |i| { let b = &mut i["buttons"][0]; b["colors_locked"] = json!(true); b["on_color"] = json!("#00ff00"); b["off_color"] = json!("#000000"); });
    t.click("Door Keypad");
    assert_eq!(t.names().iter().filter(|n| *n == "Colors come from the connection").count(), 1, "{:?}", t.names());
}
/// Text that somebody typed is not written over.
#[test]
fn only_empty_engravings_are_filled() {
    let mut t = with(561, |i| for (n, b) in i["buttons"].as_array_mut().unwrap().iter_mut().filter(|b| b["of"] == "keypad" && b["slots"] != 0).enumerate() {
        for (k, v) in [("engraving", json!(if n == 0 { "Typed" } else { "" })), ("engraving_plain", json!(true)), ("engraving_takes", json!("line"))] { b[k] = v }
    });
    t.click("Door Keypad");
    t.click("Fill empty engravings with the names");
    let c = t.calls("system", "set_engraving");
    assert_eq!(c.len(), 1);
    let texts = c[0]["texts"].as_array().unwrap();
    assert!(!texts.is_empty() && texts.iter().all(|x| x["text"] != "Typed" && x["button"] != 0), "{texts:?}");
}
/// A keypad that is connected and has no script says both.
#[test]
fn the_summary_has_all_its_headings() {
    let points = json!({ "points": [{ "device_id": 561, "binding_id": 300, "name": "Evening Button Link", "class_label": "BUTTON_LINK", "bound": [{ "device_id": 225, "binding_id": 1, "device_name": "Ceiling Lights", "room": "Theater", "name": "Toggle Button Link" }] }] });
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "bindings", move |_| Ok(points.clone())).on("system", "programming", |_| Ok(json!({ "events": [], "used_by": [] }))).on("agents", "scenes", |_| Err(AreaError::new(503, "offline", "The controller does not answer."))), 1280.0, 1400.0);
    t.settle();
    t.click("Door Keypad"); t.click("Summary");
    for s in ["Its own scripts", "No Programming found.", "Scripts that use it", "No script uses it.", "Connected to", "Theater > Ceiling Lights, toggle", "Lighting scenes it is in", "Could not be read: The controller does not answer.", "Device info"] { assert!(t.sees(s), "{s}") }
}
#[test]
fn info_is_a_small_window() {
    let mut t = open();
    t.right_click("Ceiling Lights");
    t.click("Info...");
    for s in ["Driver Information", "224", "225", "5/14/2012", "light_v2.c4i"] { assert!(t.sees(s), "{s}: {:?}", t.names()) }
    t.click("Close");
    assert!(t.sees("Min On"), "the page behind it is still the same");
}
/// The list follows the controller without being read again.
#[test]
fn a_light_that_goes_on_is_seen() {
    let list = json!({ "rooms": [{ "id": 31, "name": "Theater", "devices": [{ "id": 225, "name": "Ceiling Lights", "icon": "light", "driverName": "Dimmer", "level": 0, "on": false }] }], "watch": { "225:1000": { "id": 225, "field": "on" }, "225:1001": { "id": 225, "field": "level" } } });
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "list_view", move |_| Ok(list.clone())).on("system", "light", |_| Ok(json!({ "rooms": [{ "devices": [{ "id": 225, "level": 62, "on": true }] }], "watch": { "225:1001": { "id": 225, "field": "level" } } }))).on("connections", "network_device", |_| Ok(json!({ "rows": [{ "address": "192.0.2.9", "identified": true, "online": false }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Theater"); t.click("List View");
    assert!(t.sees("Live") && t.sees("0%"));
    let reads = t.calls("system", "list_view").len();
    for (v, value) in [(1000, "1"), (1001, "62"), (1002, "9")] { t.world().ops.put(area::LiveEvent { kind: "event", name: "OnVariableChanged".into(), data: json!({ "iddevice": 225, "idvariable": v, "value": value }) }); }
    t.settle();
    assert!(t.sees("62%") && !t.sees("0%"));
    assert_eq!(t.calls("system", "list_view").len(), reads);
    // The same on the page of the light, with whether it answers on the network.
    t.click_nth("Ceiling Lights", 0); t.click("Properties");
    assert!(t.sees("62%") && t.sees("192.0.2.9 Offline"));
    t.world().ops.put(area::LiveEvent { kind: "event", name: "OnVariableChanged".into(), data: json!({ "iddevice": 225, "idvariable": 1001, "value": "30" }) });
    t.settle();
    assert!(t.sees("30%"));
}

/// What this computer does not have is found and added in the same pane.
#[test]
fn an_online_driver_is_added_from_the_same_list() {
    let found = json!({ "results": [{ "file": "example_player.c4z", "name": "Example Player", "manufacturer": "Example", "model": "EP-1", "version": "7" }, { "file": "control4_keypad_kpz-61-w.c4i", "name": "Six Button Online" }] });
    let mut t = Bench::sized(ui_system::module(), tape().on("drivers", "online_search", move |_| Ok(found.clone())).on("drivers", "add_device", |a| Ok(json!({ "id": 224, "proxies": [{ "id": 225, "name": a["name"] }], "name": a["name"], "undo": [{ "op": "remove_device", "args": { "id": 224 } }] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen"); t.click("Search");
    t.fill("Search drivers by name, maker or model", "example player");
    t.click("Search online for \"example player\"");
    assert_eq!(t.calls("drivers", "online_search"), [json!({ "q": "example player", "agents": false })]);
    assert!(t.sees("Example Player") && !t.sees("Six Button Online"), "what is here already is not listed twice");
    double(&mut t, "Example Player");
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 30, "file": "example_player.c4z", "name": "Example Player" })]);
    assert_eq!(t.world().shared.items, [225], "its first part is what the tree shows");
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("drivers", "remove_device"), [json!({ "id": 224 })]);
}
#[test]
fn without_internet_the_search_says_so() {
    let mut t = Bench::sized(ui_system::module(), tape().on("drivers", "online_search", |_| Err(AreaError::new(502, "offline", "This computer has no internet right now."))), 1500.0, 1400.0);
    t.settle();
    t.click("Search"); t.fill("Search drivers by name, maker or model", "roku");
    t.click("Search online for \"roku\"");
    assert!(t.sees("There is no internet, so the online drivers were not searched."));
    let n = t.calls("drivers", "online_search").len();
    t.click("Try again");
    assert_eq!(t.calls("drivers", "online_search").len(), n + 1);
}
/// A driver nothing comes of is last and says so.
#[test]
fn placeholders_stand_last() {
    let mut t = echo("drivers", json!({ "total": 2, "drivers": [{ "file": "a.c4i", "name": "A Shell", "placeholder": true, "icon": "light" }, { "file": "b.c4i", "name": "B Lamp", "icon": "light" }] }));
    t.click("Search");
    let top = |t: &Bench, n: &str| t.h.get_by_label(n).rect().top();
    assert!(top(&t, "A Shell") > top(&t, "B Lamp"));
}
/// #72: the part of a device is offered last, like everything else nothing comes of.
#[test]
fn a_part_of_a_device_stands_last() {
    let mut t = echo("drivers", json!({ "total": 2, "drivers": [{ "file": "thermostatV2.c4i", "name": "A Thermostat", "no_device": "it has no device behind it", "icon": "light" }, { "file": "b.c4i", "name": "B Thermostat", "icon": "light" }] }));
    t.click("Search");
    let top = |t: &Bench, n: &str| t.h.get_by_label(n).rect().top();
    assert!(top(&t, "A Thermostat") > top(&t, "B Thermostat"));
}
/// A device that needs more than a name gets one window for all of it. What could not be saved keeps it open.
#[test]
fn a_new_device_is_asked_for_all_it_needs() {
    let tries = std::sync::atomic::AtomicUsize::new(0);
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |_| Ok(json!({ "id": 225, "name": "Lamp" })))
        .on("connections", "network_device", |_| Ok(json!({ "rows": [{ "device_id": 224, "binding_id": 6001, "network": "ip", "identified": false }] })))
        .on("connections", "network_set", move |_| if tries.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 { Err(AreaError::bad_request("This is not an address.")) } else { Ok(json!({ "undo": [{ "op": "network_clear", "args": { "device": 224, "binding": 6001 } }] })) }), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen"); t.click("Search");
    double(&mut t, "6-Button Keypad");
    assert!(t.sees("New Device"), "{:?}", t.names());
    // The name is marked: typing replaces it.
    typed(&mut t, "Island");
    t.fill("Address of the device", "192.0.2.900");
    if t.sees("New Device") && t.calls("system", "rename").is_empty() { t.click("Done") }
    assert_eq!(t.calls("system", "rename"), [json!({ "id": 225, "name": "Island" })]);
    assert!(t.sees("New Device") && t.sees("The address is not saved: This is not an address."));
    t.fill("Address of the device", "192.0.2.9");
    if t.sees("New Device") { t.click("Done") }
    assert_eq!(t.calls("connections", "network_set").last().unwrap(), &json!({ "device": 224, "binding": 6001, "address": "192.0.2.9" }));
    assert!(!t.sees("New Device") && t.calls("system", "rename").len() == 1, "what was saved is not sent again");
    assert_eq!(t.world().undo.next_undo(), Some("address of Island"));
}
#[test]
fn a_new_keypad_gets_six_buttons_and_their_names() {
    let made = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a, b) = (made.clone(), made);
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |_| Ok(json!({ "id": 225, "name": "Keypad" })))
        .on("system", "add_button", move |_| { a.store(true, std::sync::atomic::Ordering::SeqCst); Ok(json!({ "undo": [] })) })
        .on("system", "set_button", |_| Ok(json!({})))
        .on("system", "item", move |x| Ok(json!({ "id": x["id"], "name": "Keypad", "kind": "device", "can_add_buttons": true, "buttons": if b.load(std::sync::atomic::Ordering::SeqCst) { (0..6).map(|n| json!({ "of": "keypad", "button": n, "slots": 1, "name": format!("Button {}", n + 1), "can": ["NAME"] })).collect::<Vec<_>>() } else { vec![] } }))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen"); t.click("Search");
    double(&mut t, "6-Button Keypad");
    assert!(t.sees("This keypad has no buttons yet."), "nothing is put on it unasked");
    t.click("Six buttons");
    assert_eq!(t.calls("system", "add_button"), [json!({ "id": 225, "kind": "full" })]);
    t.world().ops.refresh("system/item"); t.settle();
    // The cursor stands in the first name, marked.
    typed(&mut t, "Movie");
    t.fill("Name of button 2", "Dinner");
    if t.sees("New Device") { t.click("Done") }
    assert_eq!(t.calls("system", "set_button"), [(0, "Movie"), (1, "Dinner")].iter().map(|(b, n)| json!({ "id": 225, "of": "keypad", "button": b, "field": "name", "value": n })).collect::<Vec<_>>());
}
/// What a button does stands on its card: what it is connected to and its scripts, by number.
#[test]
fn a_card_says_what_its_button_does() {
    let points = json!({ "points": [{ "device_id": 561, "binding_id": 300, "name": "One Button Link", "class_label": "BUTTON_LINK", "bound": [{ "device_id": 225, "binding_id": 1, "device_name": "Ceiling Lights", "room": "Theater", "name": "Toggle Button Link" }] }, { "device_id": 561, "binding_id": 303, "name": "Two Button Link", "class_label": "BUTTON_LINK", "bound": [] }] });
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let mut pad = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "item" && a["args"]["id"] == 561).unwrap()["ok"].clone();
    pad["can_add_buttons"] = json!(true);
    pad["buttons"] = ["Movie", "Dinner"].iter().enumerate().map(|(n, name)| json!({ "of": "keypad", "button": n, "slots": 1, "name": name, "can": ["NAME"] })).collect();
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", move |_| Ok(pad.clone())).on("connections", "bindings", move |_| Ok(points.clone()))
        .on("connections", "candidates", |_| Ok(json!({ "candidates": [{ "device_id": 39, "binding_id": 2, "device_name": "Lamp", "room": "Theater", "name": "Toggle" }, { "device_id": 40, "binding_id": 2, "device_name": "Fan", "room": "Theater", "name": "Toggle", "busy": true, "bound": [{ "device_id": 9, "device_name": "Hall Keypad", "name": "Top" }] }] })))
        .on("programming", "events", |_| Ok(json!({ "events": [{ "id": 5001, "steps": 2 }, { "id": 5003, "steps": 1 }, { "id": 5101, "steps": 0 }] }))), 1280.0, 3600.0);
    t.settle();
    t.click("Door Keypad");
    assert!(t.sees("Theater > Ceiling Lights, toggle") && t.sees("Pushed: 2 lines") && t.sees("Double tapped: 1 line"));
    // The list is open at once, with the cursor in its search.
    t.click("Connect to a light or scene...");
    t.click("Fan, toggle");
    assert!(!t.asked("system", "link") && t.sees("Theater > Fan, toggle is in use by Hall Keypad, turn on (Top). Disconnect it there first."), "{:?}", t.names());
    assert!(t.sees("Program this button") || t.h.query_by_label("Program the button Dinner").is_some());
    t.click("Program the button Dinner");
    assert!(t.world().sent.iter().any(|m| matches!(m, area::Msg::OpenScript { event, .. } if event.event == 5101)), "an empty button leads to its press");
    t.click("Pushed: 2 lines");
    assert!(t.world().sent.iter().any(|m| matches!(m, area::Msg::OpenScript { event, .. } if event.event == 5001)));
}
/// What a room plays through is connected where it is read.
#[test]
fn a_room_gets_its_end_point() {
    let points = json!({ "points": [{ "device_id": 31, "binding_id": 1, "name": "Video End-Point", "class_label": "VIDEO_SELECTION", "bound": [] }] });
    let menus = json!({ "menus": [{ "menu": "Watch", "devices": [{ "id": 39, "name": "Movie Player", "icon": "device", "room": "Rack" }, { "id": 4294966299i64, "name": "Sessions", "icon": "grid" }] }] });
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "bindings", move |_| Ok(points.clone())).on("system", "room_menus", move |_| Ok(menus.clone()))
        .on("connections", "candidates", |_| Ok(json!({ "candidates": [{ "device_id": 38, "binding_id": 7000, "device_name": "Big TV", "room": "Theater", "name": "Output" }, { "device_id": 37, "binding_id": 7000, "device_name": "Projector", "room": "Den", "name": "Output", "bound": [{ "device_id": 32, "device_name": "Den", "room": "Den", "name": "Video End-Point" }] }] })))
        .on("system", "link", |_| Ok(json!({ "undo": [{ "op": "disconnect", "args": { "device": 31, "binding": 1 } }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Theater"); t.click("Audio Video Devices");
    assert!(t.sees("Movie Player") && !t.sees("Sessions"), "only devices: {:?}", t.names());
    // The button above the list leads to the same choice when the room plays through nothing yet.
    t.click("Connect a video source...");
    t.click("Projector");
    assert!(!t.asked("system", "link") && t.sees("Den > Projector, Output is in use by Den. Disconnect it there first."));
    t.click("Connect Video End-Point...");
    t.click("Big TV");
    assert_eq!(t.calls("system", "link"), [json!({ "join": true, "device": 31, "binding": 1, "to_device": 38, "to_binding": 7000 })]);
    assert!(t.world().undo.next_undo().is_some());
}
/// The two lists of a room as in Composer: what plays there, what it is, and how it is connected.
#[test]
fn a_room_lists_its_sources_with_type_and_connection() {
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "bindings", |_| Ok(json!({ "points": [{ "device_id": 31, "binding_id": 1, "name": "Video End-Point", "class_label": "VIDEO_SELECTION", "bound": [{ "device_id": 38, "device_name": "Big TV", "name": "Output" }] }] }))).on("media", "room", |_| Ok(json!({
        "watch": [{ "id": 60, "name": "Movie Player", "room": "Rack", "kind": "Disc player", "connection_label": "HDMI", "audio_path": true }],
        "listen": [{ "id": 60, "name": "Movie Player", "room": "Rack", "kind": "Disc player", "connection_label": "Stereo" }, { "id": 61, "name": "Tuner", "room": "Rack", "kind": "Tuner", "connection_label": "Stereo" }]
    }))), 1280.0, 1400.0);
    t.settle();
    t.click("Theater"); t.click("Audio Video Devices");
    assert!(t.sees("Available Video Sources (1)") && t.sees("Available Audio Sources (2)") && t.sees("Tuner"), "{:?}", t.names());
    t.click("Connect a video source...");
    t.click("All its connections");
    assert!(t.world().sent.contains(&area::Msg::OpenItem { area: "connections", id: 38 }), "a source goes into what the room plays through");
}
/// An encrypted driver can forbid it: that is said before anything is typed.
#[test]
fn a_locked_driver_says_that_no_lua_runs_in_it() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", |a| Ok(json!({ "id": a["id"], "device_id": 224, "name": "Ceiling Lights", "kind": "device", "icon": "light", "lua": true }))).on("system", "lua_allowed", |_| Ok(json!({ "allowed": false }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t.click("Advanced");
    t.click("Lua");
    assert!(t.sees("The maker of this driver locked its Lua. No code can be run in it, not from Composer either."), "{:?}", t.names());
}
/// Other pages open a tab here, or the driver search with a word in it. Identify is done in Connections.
#[test]
fn other_pages_find_their_way_in_and_out() {
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "network_device", |a| { let rows = if a["id"] == 225 { json!([{ "device_id": 224, "identified": false }]) } else { json!([]) }; Ok(json!({ "rows": rows })) }), 1500.0, 1400.0);
    t.settle();
    let tell = |t: &mut Bench, what: &'static str, data: area::Value| {
        let ctx = t.h.ctx.clone();
        let area::testing::World { areas, ops, shared, settings, undo, outbox, .. } = t.world();
        let m = area::Msg::Other { to: "system", what, data };
        assert!(areas[0].accepts(&m));
        areas[0].receive(m, &mut area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox });
        t.settle();
    };
    tell(&mut t, "tab", json!({ "id": 31, "tab": "navigator" }));
    assert!(t.sees("Show EQ in Navigator"));
    // By the number of its driver, the device is found just the same.
    tell(&mut t, "tab", json!({ "id": 224, "tab": "settings" }));
    assert!(t.sees("Min On") && t.world().shared.items == [225]);
    tell(&mut t, "add_driver", json!({ "text": "3-button" }));
    assert!(t.sees("3-Button Keypad") && !t.sees("6-Button Keypad"));
    tell(&mut t, "items", json!("discovered"));
    assert!(t.sees("Auto add identified devices"));
    t.click("Ceiling Lights");
    run(&mut t, "system.identify");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "connections", what: "identify", data: json!({ "id": 224 }) }));
    let n = t.world().sent.len();
    t.click("Television");
    run(&mut t, "system.identify");
    assert_eq!(t.world().sent.len(), n, "it has no address to identify");
}
/// Composer's orders. A driver without a date is never the newest nor the oldest.
#[test]
fn drivers_are_sorted_as_in_composer() {
    let d = |file: &str, name: &str, maker: &str, day: &str| json!({ "file": file, "name": name, "manufacturer": maker, "modified": day, "icon": "light" });
    let mut t = echo("drivers", json!({ "total": 4, "drivers": [d("a.c4i", "Alpha", "Lamp Works", "12/1/2019 3:20 PM"), d("b.c4i", "Beta Lamp", "Zed", "2/28/2021"), d("c.c4i", "Gamma", "Lamp Works", ""), d("e.c4i", "Lamp Extra", "Acme", "5/14/2012 11:02:33 AM")] }));
    t.click("Search");
    let order = |t: &Bench| { let mut all: Vec<_> = ["Alpha", "Beta Lamp", "Gamma", "Lamp Extra"].into_iter().map(|n| (t.h.get_by_label(n).rect().top() as i64, n)).collect(); all.sort(); all.into_iter().map(|a| a.1).collect::<Vec<_>>() };
    assert_eq!(order(&t), ["Alpha", "Beta Lamp", "Gamma", "Lamp Extra"]);
    let n = t.h.query_all_by_label("Filter").count();
    t.click_nth("Filter", n - 1);
    for (to, want) in [("Name Z-A", ["Lamp Extra", "Gamma", "Beta Lamp", "Alpha"]), ("New to Old", ["Beta Lamp", "Alpha", "Lamp Extra", "Gamma"]), ("Old to New", ["Lamp Extra", "Alpha", "Beta Lamp", "Gamma"]), ("Manufacturer A-Z", ["Lamp Extra", "Alpha", "Gamma", "Beta Lamp"])] {
        t.click_nth("Sort", 1); t.click(to);
        assert_eq!(order(&t), want, "{to}");
    }
    t.click_nth("Sort", 1); t.click("Relevance");
    t.fill("Search drivers by name, maker or model", "lamp");
    assert_eq!(order(&t), ["Lamp Extra", "Beta Lamp", "Alpha", "Gamma"], "the name counts more than the maker");
    // Narrowed by the maker, which stays to be seen when the filter is closed.
    t.click_nth("Manufacturer", 1); t.click("Zed");
    assert!(t.sees("Beta Lamp") && !t.sees("Lamp Extra"));
    t.click_nth("Filter", n - 1);
    assert!(!t.sees("Sort") && t.sees("Zed"));
}
/// In the smallest window nothing of a keypad's buttons is cut off.
#[test]
fn a_keypad_fits_a_small_window() {
    let mut t = Bench::sized(ui_system::module(), tape(), 924.0, 640.0);
    t.settle();
    t.fill("Find a room or device", "Door Keypad");
    if !t.sees("Down / Up") { t.click("Door Keypad") }
    let edge = t.h.get_by_label("Show or hide Items").rect().right();
    let items = t.h.get_by_label("Items").rect().left();
    assert!(items > edge);
    let off = t.h.query_all_by_label("Off Color").map(|n| n.rect().right()).fold(0.0, f32::max);
    assert!(off > edge && off + 90.0 < items, "the color stands at {off}, the pane ends at {items}");
    for n in ["Delete All Buttons...", "Primary Bedroom"] { for x in t.h.query_all_by_label(n) { assert!(x.rect().right() < items, "{n} ends at {}", x.rect().right()) } }
}

// ---- round 3 ----

/// Composer's Information tab: every field is saved when it is left, and can be taken back.
#[test]
fn the_owner_the_dealer_and_the_notes_are_typed() {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let mut p = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "project").unwrap()["ok"].clone();
    p["information"] = json!({ "owner": { "name": "Example Family" }, "notes": { "notes": "Rack in the garage" } });
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "project", move |_| Ok(p.clone())).on("system", "set_information", |a| Ok(json!({ "undo": [{ "op": "set_information", "args": { "tab": a["tab"], "field": a["field"], "value": "" } }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Information");
    assert!(t.sees("System Owner") && t.sees("Dealer Information") && t.sees("Project Notes") && t.sees("Original Install Date"), "{:?}", t.names());
    t.click("Phone (Dealer Information)");
    typed(&mut t, "555-0100");
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "set_information"), [json!({ "tab": "dealer", "field": "phone", "value": "555-0100" })]);
    let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle();
    assert_eq!(t.calls("system", "set_information")[1]["value"], "");
}
/// The networks are looked at before anybody is asked: a wrong one is said at once.
#[test]
fn a_wrong_network_is_said_before_the_question() {
    let answer = |a: &area::Value| if a["value"] == "hello" { Err(AreaError::bad_request("\"hello\" is not a network.")) } else if a["confirm"] == true { Ok(json!({})) } else { Err(AreaError::new(409, "needs_confirmation", "Nothing was changed.")) };
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "set_project", answer), 1280.0, 1400.0);
    t.settle();
    t.click("Allowed Networks");
    // A plain typo is caught on the spot, under the field, and never sent: so it is not a system error.
    t.fill("Subnets", "hello"); t.key(Key::Enter); t.settle();
    assert!(t.sees("\"hello\" is not a network. Write an address, a slash and the number of bits, for example 192.168.1.0/24.") && !t.sees("Change the allowed networks"), "{:?}", t.names());
    assert!(!t.asked("system", "set_project"), "a value the page can see is wrong is not sent");
    t.fill("Subnets", "192.0.2.0/24"); t.key(Key::Enter);
    assert!(t.sees("Change the allowed networks"), "{:?}", t.names());
    t.click("Change");
    assert_eq!(t.calls("system", "set_project").last().unwrap()["confirm"], true);
}
/// Who reads the Summary of one device after the other does not open it again each time.
#[test]
fn the_summary_stays_open_from_device_to_device() {
    let mut t = open();
    t.click("Ceiling Lights"); t.click("Summary");
    t.click("Island Pendants");
    assert!(t.sees("Device info"), "{:?}", t.names());
}
/// Composer's Edit Driver and Export Driver stand in the menu of a device, and open where drivers are worked on.
#[test]
fn a_driver_is_edited_and_exported_from_its_device() {
    let mut t = open();
    t.click("Ceiling Lights");
    for (c, what) in [("system.edit_driver", "edit"), ("system.export_driver", "export")] {
        run(&mut t, c);
        assert!(t.world().sent.iter().any(|m| matches!(m, area::Msg::Other { to: "drivers", what: w, data } if *w == what && data["file"].as_str().is_some_and(|f| f.contains(".")))), "{c}");
    }
}
/// "Dealer Information" in the command search ends on the project, whatever was selected.
#[test]
fn a_tab_of_the_project_selects_the_project() {
    let mut t = open();
    t.click("Ceiling Lights");
    t.world().outbox.push(area::Msg::Other { to: "system", what: "tab", data: json!("information") });
    t.settle();
    assert!(t.sees("System Owner") && t.sees("Project Notes"), "{:?}", t.names());
}
/// Search, Enter, name, Enter, search again: the hand never leaves the keys.
#[test]
fn after_naming_a_device_the_cursor_is_in_the_driver_search() {
    // A keypad still needs the window, to name its buttons (id 561 has keypad buttons that take a name).
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |a| Ok(json!({ "id": 561, "name": a["name"] }))).on("system", "rename", |_| Ok(json!({}))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen"); t.click("Search");
    double(&mut t, "6-Button Keypad");
    assert!(t.sees("New Device"));
    typed(&mut t, "Hall Keypad");
    t.key(Key::Enter);
    assert!(!t.sees("New Device") && t.calls("system", "rename").len() == 1, "{:?}", t.names());
    typed(&mut t, "3-button");
    assert!(t.sees("3-Button Keypad") && !t.sees("6-Button Keypad"), "{:?}", t.names());
}
/// A device that needs nothing but a name (here id 225, a dimmer with no keypad buttons) opens no "New
/// Device" window when it is added from the search: it is renamed in its row instead, as Composer does.
#[test]
fn a_plain_device_added_from_search_opens_no_window() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |a| Ok(json!({ "id": 225, "name": a["name"] }))).on("system", "rename", |_| Ok(json!({}))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen"); t.click("Search");
    double(&mut t, "6-Button Keypad");
    assert!(t.asked("system", "add_device"), "the device is added");
    assert!(!t.sees("New Device"), "but no window opens for a name-only device: {:?}", t.names());
}
/// A light's settings carry Composer's own section words: Brightness, then one "Rates" section. Click and
/// hold rates stand together under it, not under a heading each, so a dealer who looks for "Rates" finds it.
#[test]
fn a_light_uses_composers_section_words() {
    let mut t = tall();
    t.click("Island Pendants");
    assert!(t.sees("Brightness") && t.sees("Rates"), "{:?}", t.names());
    assert!(!t.sees("Click Rates") && !t.sees("Hold Ramp Rates"), "click and hold rates stand under the one word Rates: {:?}", t.names());
}
/// A button that is connected is freed or connected to something else, with the arguments the op knows.
#[test]
fn a_keypad_button_is_disconnected_and_changed() {
    let points = json!({ "points": [{ "device_id": 561, "binding_id": 300, "name": "One Button Link", "class_label": "BUTTON_LINK", "bound": [{ "device_id": 3, "binding_id": 3, "device_kind": "agent", "device_name": "Advanced Lighting", "name": "Scene Movie Toggle Button Link" }] }] });
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let mut pad = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "item" && a["args"]["id"] == 561).unwrap()["ok"].clone();
    pad["can_add_buttons"] = json!(true);
    pad["buttons"] = json!([{ "of": "keypad", "button": 0, "slots": 1, "name": "Movie", "can": ["NAME"] }]);
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", move |_| Ok(pad.clone())).on("connections", "bindings", move |_| Ok(points.clone()))
        .on("connections", "candidates", |_| Ok(json!({ "candidates": [{ "device_id": 39, "binding_id": 2, "device_name": "Lamp", "room": "Theater", "name": "Toggle", "provider": true, "busy": true, "bound": [{ "device_id": 9, "device_name": "Hall Keypad", "name": "Top" }] }] })))
        .on("agents", "scenes", |_| Ok(json!({ "agent_id": 3, "scenes": [{ "scene_id": 0, "name": "Movie", "member_ids": [], "toggle_id": null, "off_toggle": false }] })))
        .on("system", "link", |_| Ok(json!({ "undo": [] }))), 1280.0, 3600.0);
    t.settle();
    t.click("Door Keypad");
    assert!(t.sees("Movie has no Toggle Scene, so a second press does nothing."), "{:?}", t.names());
    t.click("Disconnect");
    assert_eq!(t.calls("system", "link"), [json!({ "join": false, "device": 561, "binding": 300 })]);
    t.click("Change...");
    t.click("Lamp, toggle");
    assert_eq!(t.calls("system", "link")[1], json!({ "join": true, "device": 561, "binding": 300, "to_device": 39, "to_binding": 2, "replace": true }));
}
/// F2 and Delete work on what has the keyboard: never on the project or the room while something else is selected.
#[test]
fn keys_do_not_reach_the_tree_from_the_other_lists() {
    let keys = |t: &mut Bench| { let ctx = t.h.ctx.clone(); let area::testing::World { areas, ops, shared, settings, undo, outbox, .. } = t.world(); let cx = area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox }; areas[0].commands(&cx).into_iter().filter(|c| matches!(c.id, "system.rename" | "system.remove") && c.shortcut.is_some()).count() };
    let mut t = echo("set_room_menu", json!({ "devices": 3 }));
    t.click("Kitchen");
    assert_eq!(keys(&mut t), 2, "in the tree they are there");
    t.click("Foyer");
    assert_eq!(keys(&mut t), 0, "a template has the keyboard");
    t.click("Navigator");
    t.click("Lights");
    t.click_nth("Sink Light", 1);
    assert_eq!(keys(&mut t), 0, "the menu has it");
    t.key(Key::Delete);
    let c = t.calls("system", "set_room_menu");
    assert_eq!(c.len(), 1, "Delete hides the entry in its menu");
    assert!(c[0]["devices"].as_array().unwrap().iter().any(|d| d["id"] == 209 && d["hidden"] == true));
    assert!(!t.asked("system", "remove"));
}
/// Two numbers from a map fill both fields in one step.
#[test]
fn a_copied_place_fills_latitude_and_longitude() {
    let mut t = echo("set_project", json!({ "undo": [] }));
    t.click("Demo Project");
    t.fill("Latitude", "28.06, -82.54");
    t.key(Key::Enter);
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "position", "value": "28.06, -82.54" })]);
}
/// On a system that is marked look only the buttons that change something are grey and say why.
#[test]
fn look_only_makes_the_page_grey() {
    let mut r = tape();
    r.status["read_only"] = json!(true);
    let mut t = Bench::sized(ui_system::module(), r, 1500.0, 3600.0);
    t.settle();

    t.click("Kitchen"); t.click("Navigator"); t.click("Lights");
    t.click_nth("Sink Light", 1);
    t.key(Key::Delete);
    assert!(!t.asked("system", "set_room_menu"));
}
/// The room's own television shows the picture already: it can give the sound too, in place of the receiver and beside nothing.
#[test]
fn a_room_may_use_its_own_television_twice() {
    for sound in [json!([{ "device_id": 40, "binding_id": 7000, "device_name": "Receiver", "room": "Theater", "name": "Output" }]), json!([])] {
        let on = sound != json!([]);
        let points = json!({ "points": [{ "device_id": 31, "binding_id": 1, "name": "Video End-Point", "class_label": "VIDEO_SELECTION", "bound": [{ "device_id": 38, "binding_id": 7000, "device_name": "Big TV", "room": "Theater", "name": "Output" }] }, { "device_id": 31, "binding_id": 3, "name": "Video's Audio End-Point 1", "class_label": "AUDIO_SELECTION", "bound": sound }] });
        let end = |id: i64, room: &str| json!([{ "device_id": id, "binding_id": 1, "device_name": room, "room": room, "name": "Video End-Point" }]);
        let all = json!({ "candidates": [{ "device_id": 38, "binding_id": 7000, "device_name": "Big TV", "room": "Theater", "name": "Output", "provider": true, "busy": on, "bound": end(31, "Theater") }, { "device_id": 37, "binding_id": 7000, "device_name": "Projector", "room": "Den", "name": "Output", "provider": true, "busy": on, "bound": end(32, "Den") }] });
        let mut t = Bench::sized(ui_system::module(), tape().on("connections", "bindings", move |_| Ok(points.clone())).on("connections", "candidates", move |_| Ok(all.clone())).on("system", "link", |_| Ok(json!({ "undo": [] }))), 1280.0, 1400.0);
        t.settle();
        t.click("Theater"); t.click("Audio Video Devices");
        let open = |t: &mut Bench| if on { t.click_nth("Change...", 1) } else { t.click("Connect Video's Audio End-Point 1...") };
        open(&mut t);
        t.click("Projector");
        assert!(!t.asked("system", "link") && t.sees("Den > Projector, Output is in use by Den. Disconnect it there first."), "what another room has stays there");
        open(&mut t);
        t.click("Big TV");
        let c = t.calls("system", "link");
        assert_eq!((c.len(), &c[0]["to_device"], c[0]["replace"] == true), (1, &json!(38), on));
    }
}
/// A page is made of several grids: what one of them refused stays said while the others are drawn.
#[test]
fn a_refused_number_is_said_under_its_field_on_every_page() {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let mut lamp = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "item" && a["args"]["id"] == 225).unwrap()["ok"].clone();
    lamp["properties"] = json!([{ "name": "Poll Rate", "type": "RANGED_INTEGER", "value": "30", "min": 1, "max": 60 }]);
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", move |_| Ok(lamp.clone())), 1280.0, 3600.0);
    t.settle();
    t.click("Ceiling Lights");
    assert!(t.sees("Poll Rate"), "{:?}", t.names());
    t.fill("Min On", "9999");
    assert!(t.names().iter().any(|n| n.starts_with("\"9999\" was not saved")), "the reason stands on the page");
    assert!(!t.asked("system", "set_light"));
}
/// The link beside a new device goes where its Identify... button goes.
#[test]
fn not_identified_yet_leads_to_identify() {
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "network_device", |_| Ok(json!({ "rows": [{ "address": "", "identified": false }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t.click("Not identified yet");
    assert!(t.world().sent.iter().any(|m| matches!(m, area::Msg::Other { to: "connections", what: "identify", data } if data["id"] == 224)), "the network knows the device, not its part");
}
/// What was left out is told with the room: a house has many lights called Cans.
#[test]
fn what_was_not_changed_is_told_with_its_room() {
    let fail = |id: i64, name: &str| json!({ "id": id, "name": name, "why": "It has none" });
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "engraving", |_| Ok(json!({ "keypads": 1, "devices": [{ "id": 561, "row": 561, "name": "Door Keypad", "room": "Primary Bedroom", "style": {}, "texts": [{ "button": 0, "name": "Movie", "text": "", "plain": true, "takes": "line" }] }] })))
        .on("system", "set_engraving", move |_| Ok(json!({ "done": [], "failed": [fail(225, "Cans"), fail(241, "Cans")], "undo": [] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Demo Project"); t.click("Engraving");
    t.click("Use the name");
    t.click("Show which");
    assert!(t.names().iter().any(|n| n.contains("Theater > Cans")) && t.names().iter().any(|n| n.contains("Primary Bedroom > Cans")), "{:?}", t.names());
}
/// The rest of what changes something on a look only system: engraving, Lighting Defaults, presets, a room's end-points.
#[test]
fn look_only_reaches_every_tab() {
    let mut r = tape().on("system", "engraving", |_| Ok(json!({ "keypads": 1, "devices": [{ "id": 561, "row": 561, "name": "Door Keypad", "room": "Primary Bedroom", "style": {}, "texts": [{ "button": 0, "name": "Movie", "text": "", "plain": true, "takes": "line" }] }] })))
        .on("connections", "bindings", |_| Ok(json!({ "points": [{ "device_id": 31, "binding_id": 1, "name": "Video End-Point", "class_label": "VIDEO_SELECTION", "bound": [{ "device_id": 38, "device_name": "Big TV", "name": "Output" }] }] })));
    r.status["read_only"] = json!(true);
    let mut t = Bench::sized(ui_system::module(), r, 1500.0, 3600.0);
    t.settle();
    let off = |t: &Bench, name: &str| t.h.get_by_label(name).accesskit_node().is_disabled();
    let why = "This system is marked look only. File > Look Only allows changes again";
    t.click("Demo Project"); t.click("Lighting Defaults");
    assert!(off(&t, "Apply To..."));
    t.click("Engraving");
    assert!(t.sees(why) && off(&t, "Text of Movie, Door Keypad") && off(&t, "Tick Door Keypad") && off(&t, "Tick every device") && off(&t, "Use the name"));
    assert!(!off(&t, "Copy as a table"), "reading is allowed");
    t.click("Ceiling Lights");
    assert!(off(&t, "Add Preset...") && off(&t, "Level of On"));
    t.click("Room Visibility");
    assert!(t.sees(why));
    t.click("Theater"); t.click("Audio Video Devices");
    assert!(off(&t, "Change...") && off(&t, "Disconnect"));
}
/// In a small window the names of the devices keep their room; the driver is told when the pointer rests on the line.
#[test]
fn list_view_shows_names_in_a_small_window() {
    let mut t = Bench::new(ui_system::module(), tape());
    t.settle();
    t.click("Demo Project"); t.click("List View");
    let head = t.h.get_by_label("Device").rect();
    assert!(head.width() >= 150.0 && !t.sees("Driver"), "{head:?}");
    let light = t.h.get_by_label("Now").rect();
    assert!(light.right() <= t.h.get_by_label("Items").rect().left(), "the level is whole: {light:?}");
}
/// Connections sends the person here to type the Watts of a light: the cursor is in the field, and typing replaces the 0.
#[test]
fn another_page_puts_the_cursor_into_a_setting() {
    let mut t = with(561, |item| { item["setup"] = json!([{ "key": "load.WATTS", "label": "Watts", "group": "Load", "kind": "number", "value": 0, "min": 0, "max": 10000, "unit": "W" }]); });
    t.world().outbox.push(area::Msg::OpenItem { area: "system", id: 561 });
    t.world().outbox.push(area::Msg::Other { to: "system", what: "tab", data: json!({ "id": 561, "tab": "properties", "field": "load.WATTS" }) });
    t.settle();
    t.h.event(egui::Event::Text("300".into())); t.settle();
    t.key(egui::Key::Enter); t.settle();
    let sent = t.world().ops.asked().into_iter().filter(|(_, op, _)| op == "set_setup").collect::<Vec<_>>();
    assert!(sent.len() == 1 && sent[0].2.to_string().contains("300"), "{sent:?} {:?}", t.names());
}

// ---- What the scan, OvrC and the plan know beside what the project says.

/// The page of the project, with these answers besides.
fn project(rec: Recording) -> Bench { let mut t = Bench::sized(ui_system::module(), rec, 1500.0, 3600.0); t.settle(); t.click("Demo Project"); t }
/// One light on the network: how Control4 sees it, and what this computer found.
fn lamp_on_network(online: bool, address: &'static str, result: &'static str, now: &'static str, ovrc: area::Value) -> Recording {
    let rows = json!({ "rows": [
        { "device_id": 224, "node_id": 225, "binding_id": 6001, "device_name": "Ceiling Lights", "network": "ip", "address_type": 2, "address": address, "identified": true, "online": online },
        { "device_id": 224, "node_id": 225, "binding_id": 6002, "device_name": "Ceiling Lights", "network": "ip", "address_type": 2, "address": address, "port": 8080, "identified": true, "online": true }] });
    let mine = rows.clone();
    tape().on("connections", "network", move |_| Ok(rows.clone())).on("connections", "network_device", move |a| Ok(if a["id"] == 224 || a["id"] == 225 { mine.clone() } else { json!({ "rows": [] }) })).on("connections", "available", |_| Ok(json!({ "devices": [] })))
        .on("net", "devices", move |_| Ok(json!({ "devices": [{ "id": 1, "ip": now, "mac": "00:11:22:33:44:55", "name": "lamp", "web": format!("http://{now}") }], "scanned": 5, "status": { "running": false } })))
        .on("net", "project_check", move |_| Ok(json!({ "lines": [{ "device_id": 224, "binding_id": 6001, "result": result, "now": now, "row": 1 }, { "device_id": 224, "binding_id": 6002, "result": "same", "now": now, "row": 1 }] })))
        .on("ovrc", "house", move |_| Ok(ovrc.clone()))
        .on("connections", "network_set", |a| Ok(json!({ "undo": [{ "op": "network_set", "args": a }] })))
}
#[test]
fn a_zip_code_takes_the_city_and_the_numbers_along() {
    let spot = json!({ "name": "Springfield, IL 62701", "city": "Springfield", "postal": "62701", "country": "US", "lat_text": "39.8000", "lng_text": "-89.6500", "timezone": "America/Chicago" });
    let mut t = project(tape().on("place", "find", move |a| Ok(json!({ "places": if a["text"] == "62701" { json!([spot]) } else { json!([]) } })) )
        .on("system", "set_place", |_| Ok(json!({ "undo": [{ "op": "set_place", "args": { "city": "Before" } }] })))
        .on("system", "set_project", |_| Ok(json!({ "undo": [{ "op": "set_project", "args": {} }] }))));
    assert!(t.sees("40.0000") && t.sees("-90.0000"), "as many decimals behind one as behind the other: {:?}", t.names());
    t.fill("ZIP code", "62701");
    assert_eq!(t.calls("system", "set_place"), [json!({ "city": "Springfield", "postal": "62701", "lat": "39.8000", "lng": "-89.6500" })]);
    assert!(t.calls("system", "set_project").is_empty() && t.world().undo.next_undo().is_some(), "all of it is one step");
    // One that is not known is written alone, and it is said that the rest stayed.
    t.fill("ZIP code", "99999");
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "zipcode", "value": "99999" })]);
    assert!(t.sees("99999 is not in the list of zip codes here: the city and the two numbers stay as they are."));
}
#[test]
fn what_ovrc_has_about_the_place_stands_beside_the_project() {
    let house = json!({ "found": { "customer": "Example", "location": "loc-1" }, "address": "1 Main St, Springfield", "facts": [
        { "key": "city", "name": "City", "project": "Springfield", "ovrc": "Shelbyville", "same": false }, { "key": "postal", "name": "ZIP code", "project": "", "ovrc": "62565", "same": null }],
        "owner": [{ "key": "name", "name": "Name", "project": "", "ovrc": "Example Owner", "same": null }] });
    let mut t = project(tape().on("ovrc", "house", move |_| Ok(house.clone())).on("system", "set_place", |_| Ok(json!({ "undo": [] }))).on("system", "set_information", |_| Ok(json!({ "undo": [] }))));
    assert!(t.sees("What OvrC has about the place") && t.sees("1 Main St, Springfield") && t.sees("Shelbyville"), "{:?}", t.names());
    t.click("Use all of OvrC's");
    assert_eq!(t.calls("system", "set_place"), [json!({ "city": "Shelbyville", "postal": "62565" })]);
    t.click("Information");
    assert!(t.sees("What OvrC has about the owner") && t.sees("Example Owner"));
}
#[test]
fn the_clock_the_update_and_the_networks_are_one_click_away() {
    let mut t = project(tape().on("tools", "controller_setup", |_| Ok(json!({ "clock": { "ahead_seconds": -600 } }))).on("tools", "controller_clock_set", |_| Ok(json!({})))
        .on("tools", "update_versions", |_| Ok(json!({ "versions": [{ "version": "3.4.3" }, { "version": "4.10.0" }, { "version": "4.9.1" }] })))
        .on("net", "networks", |_| Ok(json!({ "networks": [{ "ip": "192.0.2.77", "prefix": 24, "label": "Wired" }] })))
        // The controller has looked at it, and wants to be asked again with a yes.
        .on("system", "set_project", |a| if a["confirm"] == true { Ok(json!({ "undo": [] })) } else { Err(AreaError::new(409, "needs_confirmation", "Ask first.")) }));
    assert!(t.sees("The clock of the controller is 10 min behind the one of this computer. Schedules run at the wrong time."), "{:?}", t.names());
    t.click("Set the clock");
    assert_eq!(t.calls("tools", "controller_clock_set").len(), 1);
    t.click("Update 4.10.0 is available");
    assert!(!t.world().sent.is_empty());
    // This page is read again after every change in the house and shows only Control4's list: it does not make the
    // controller's Update Manager name every device each time.
    let asked = t.calls("tools", "update_versions");
    assert!(!asked.is_empty() && asked.iter().all(|a| *a == json!({ "devices": false })), "{asked:?}");
    t.click("Allowed Networks");
    t.click("Allow only 192.0.2.0/24");
    assert!(t.sees("Afterwards only programs in these networks can reach the controller."), "it can lock people out: it asks first");
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "cidr_rules", "value": "192.0.2.0/24" })]);
}
#[test]
fn my_own_lines_are_filled_in_every_project() {
    let mut t = project(tape().on("system", "set_information", |_| Ok(json!({ "undo": [{ "op": "set_information", "args": {} }] }))));
    t.world().settings.set("system.dealer", json!({ "name": "Example Dealer", "phone": "555 0100" }));
    t.click("Information");
    t.click("Fill in mine");
    assert_eq!(t.calls("system", "set_information"), [json!({ "tab": "dealer", "values": { "name": "Example Dealer", "phone": "555 0100" } })]);
    t.click("Today for Date of Last Update (Dealer Information)");
    assert_eq!(t.calls("system", "set_information")[1]["value"], json!(kit::when::day(kit::when::today())));
}
#[test]
fn a_device_that_moved_is_told_with_its_new_address() {
    let ovrc = json!({ "found": { "location": "l", "customer": "c" }, "devices": [{ "id": "d1", "name": "Lamp", "mac": "001122334455", "address": "192.0.2.90", "state": "online", "update": true }] });
    let mut t = Bench::sized(ui_system::module(), lamp_on_network(false, "192.0.2.20", "moved", "192.0.2.90", ovrc), 1500.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    assert!(t.sees("Connection 6001: Offline") && t.sees("Port 8080: Online"), "which part of it is off: {:?}", t.names());
    assert!(t.sees("It moved: it answers at 192.0.2.90 now, and the project looks for it at 192.0.2.20."));
    assert!(t.sees("OvrC: Online, an update is there"));
    // Its web page is one click away, by its name for the keyboard and a screen reader.
    t.click("Web page of Ceiling Lights");
    t.click("Use 192.0.2.90");
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 224, "binding": 6001, "address": "192.0.2.90", "type": 2, "search_type": "" })]);
    t.click("Ping");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "net", what: "ping", data: json!({ "address": "192.0.2.90" }) }));
}
#[test]
fn lost_by_control4_but_there_on_the_network() {
    let mut t = Bench::sized(ui_system::module(), lamp_on_network(false, "192.0.2.20", "same", "192.0.2.20", json!({})), 1500.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    assert!(t.sees("Control4 lost it, but it answers on the network at 192.0.2.20."), "{:?}", t.names());
}
/// The key has an upper and a lower line, each with a field of its own.
#[test]
fn a_key_that_is_two_high_has_two_fields() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", |_| Ok(json!({ "id": 561, "device_id": 560, "name": "Door Keypad", "kind": "device", "icon": "keypad", "can_add_buttons": true, "buttons": [
        { "of": "keypad", "button": 0, "slots": 2, "name": "Night", "engraving": "Good | Night", "engraving_plain": true, "engraving_takes": "lines", "can": ["NAME", "ENGRAVING"] },
        { "of": "keypad", "button": 3, "slots": 1, "name": "Movie", "engraving": "Movie", "engraving_plain": true, "engraving_takes": "line", "can": ["NAME", "ENGRAVING"] }] })))
        .on("system", "set_button", |a| Ok(json!({ "value": a["value"], "undo": [{ "op": "set_button", "args": {} }] }))), 1280.0, 3600.0);
    t.settle();
    t.click("Door Keypad");
    t.fill("lower line of Night", "Everyone");
    assert_eq!(t.calls("system", "set_button")[0]["value"], "Good | Everyone");
    // The key had the name of its button on it: a new name goes onto the key too. Another text would stay.
    t.fill("name of Movie", "Cinema");
    let c = t.calls("system", "set_button")[1].clone();
    assert_eq!((&c["field"], &c["value"], &c["engrave"]), (&json!("name"), &json!("Cinema"), &json!(true)));
    t.fill("name of Night", "Sleep");
    assert_eq!(t.calls("system", "set_button")[2].get("engrave"), None);
}
#[test]
fn the_engraving_order_is_looked_at_before_it_is_saved() {
    let mut t = plates_with(tape().on("system", "engraving_order", |_| Ok(json!({ "file": "Demo Project Engraving Order.xml", "xml": "<x/>", "keypads": 3, "order": [{ "sku": "C4-KD-EXAMPLE", "count": 2 }], "mixed": [{ "what": "Finishes", "used": ["White", "Black"] }] }))));
    t.click("Order...");
    assert!(t.sees("3 devices in the order") && t.sees("C4-KD-EXAMPLE") && t.sees("Finishes are not the same everywhere: White, Black. Is that meant?"), "{:?}", t.names());
    t.click("Save...");
    assert!(t.sees("Save the engraving order"), "{:?}", t.names());
}
/// What only this computer found stands under Discovered too, with the driver that fits it.
#[test]
fn a_device_that_does_not_announce_itself_is_added_too() {
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "network", |_| Ok(json!({ "rows": [] }))).on("connections", "available", |_| Ok(json!({ "devices": [] })))
        .on("net", "devices", |_| Ok(json!({ "devices": [{ "id": 4, "ip": "192.0.2.70", "mac": "00:11:22:33:44:70", "name": "Rack Amp", "maker": "Example", "model": "Big Amp" }], "scanned": 5, "status": { "running": false } })))
        .on("net", "project_check", |_| Ok(json!({ "lines": [] }))).on("net", "scan_start", |_| Ok(json!({})))
        .on("drivers", "match_driver", |a| Ok(if a["model"] == "Big Amp" { json!({ "file": "big_amp.c4z", "how": "by its type" }) } else { json!({ "file": null }) }))
        .on("drivers", "add_device", |_| Ok(json!({ "id": 700, "undo": [] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen");
    t.click("Discovered");
    t.click("Scan the network");
    assert_eq!(t.calls("net", "scan_start").len(), 1);
    // Another page can send one here, by its address.
    let ctx = t.h.ctx.clone();
    { let area::testing::World { areas, ops, shared, settings, undo, outbox, .. } = t.world(); areas[0].receive(area::Msg::Other { to: "system", what: "add_found", data: json!({ "address": "192.0.2.70" }) }, &mut area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox }); }
    t.settle();
    assert!(t.sees("Big Amp") && t.names().iter().any(|n| n.contains("big_amp.c4z fits")), "{:?}", t.names());
    t.click("Add to Kitchen");
    let add = t.calls("drivers", "add_device");
    assert_eq!((add.len(), &add[0]["file"], &add[0]["room"]), (1, &json!("big_amp.c4z"), &json!(30)), "{add:?}");
}
#[test]
fn a_new_button_gets_its_text_with_its_name() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", |_| Ok(json!({ "id": 561, "device_id": 560, "name": "Door Keypad", "kind": "device", "icon": "keypad", "can_add_buttons": true, "buttons": [
        { "of": "keypad", "button": 0, "slots": 1, "name": "Movie", "engraving": "", "engraving_plain": true, "engraving_takes": "line", "can": ["NAME", "ENGRAVING"] }] })))
        .on("system", "add_button", |_| Ok(json!({ "undo": [{ "op": "remove_button", "args": {} }] }))), 1280.0, 3600.0);
    t.settle();
    t.click("Door Keypad");
    t.click("Add button...");
    typed(&mut t, "Night");
    t.click("Add");
    let c = t.calls("system", "add_button");
    assert_eq!((c.len(), &c[0]["name"], &c[0]["engraving"]), (1, &json!("Night"), &json!("Night")), "{:?} {:?}", c, t.names());
}
#[test]
fn a_source_is_connected_on_the_page_of_the_room() {
    let mut t = Bench::sized(ui_system::module(), tape().on("connections", "bindings", |a| Ok(if a["id"] == 38 { json!({ "points": [
            { "device_id": 38, "binding_id": 3000, "name": "HDMI 1", "type": 5, "class_label": "HDMI", "bound": [{ "device_id": 9 }] }, { "device_id": 38, "binding_id": 3001, "name": "HDMI 2", "type": 5, "class_label": "HDMI", "bound": [] }, { "device_id": 38, "binding_id": 7000, "name": "Output", "type": 5, "provider": true, "bound": [] }] }) }
        else { json!({ "points": [{ "device_id": 31, "binding_id": 1, "name": "Video End-Point", "class_label": "VIDEO_SELECTION", "bound": [{ "device_id": 38, "device_name": "Big TV", "name": "Output" }] }] }) }))
        .on("connections", "candidates", |a| Ok(if a["binding"] == 3001 { json!({ "candidates": [{ "device_id": 60, "binding_id": 2000, "device_name": "Streamer", "room": "Rack", "name": "HDMI Out", "provider": true }] }) } else { json!({ "candidates": [] }) }))
        .on("system", "link", |_| Ok(json!({ "undo": [{ "op": "disconnect", "args": {} }] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Theater"); t.click("Audio Video Devices");
    t.click("Connect a video source...");
    assert!(t.sees("HDMI 2") && !t.sees("HDMI 1"), "only what is free: {:?}", t.names());
    t.click("Source for HDMI 2");
    t.click("Streamer");
    assert_eq!(t.calls("system", "link"), [json!({ "join": true, "device": 38, "binding": 3001, "to_device": 60, "to_binding": 2000 })]);
}
#[test]
fn a_thermostat_that_differs_from_the_house_says_so() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "item", |a| Ok(json!({ "id": a["id"], "device_id": 224, "name": "Ceiling Lights", "kind": "device", "icon": "thermostat", "setup": [
        { "key": "thermostat.scale", "label": "Scale", "group": "Thermostat", "kind": "choice", "value": "CELSIUS", "choices": [{ "value": "CELSIUS", "label": "Celsius" }, { "value": "FAHRENHEIT", "label": "Fahrenheit" }] }] })))
        .on("system", "set_setup", |_| Ok(json!({ "undo": [] }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    assert!(t.sees("This thermostat shows Celsius, the project says Fahrenheit."), "{:?}", t.names());
    t.click("Set it to Fahrenheit");
    assert_eq!(t.calls("system", "set_setup"), [json!({ "id": 225, "key": "thermostat.scale", "value": "FAHRENHEIT" })]);
}
/// Every page says what it is for. A click opens the rest.
#[test]
fn a_page_says_what_it_is_for() {
    let mut t = project(tape());
    assert!(t.sees("What Project Settings is for") && !t.sees("When you need it"));
    t.click("What Project Settings is for");
    assert!(t.sees("When you need it") && t.sees("Example"));
}
/// Whether there is a newer driver is asked where the version stands.
#[test]
fn a_newer_driver_is_told_where_the_version_stands() {
    let file = "adaptive_phase_dimmer.c4i";
    let mut t = Bench::sized(ui_system::module(), tape().on("drivers", "in_project", move |_| Ok(json!({ "drivers": [{ "file": file, "controller_version": "9", "local_version": "" }] })))
        .on("drivers", "check_online", move |_| Ok(json!({ "files": { file: { "version": "12" } } }))), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    t.click("Summary");
    t.click("Is there a newer version?");
    assert!(t.sees("Version 12 is there. The project has 9."), "{:?}", t.names());
    t.click("Update Driver...");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": file }) }));
}
/// The same model again: the new one is on the network already, and one click gives the project its address.
#[test]
fn the_same_model_again_takes_the_new_device_from_the_network() {
    let file = "adaptive_phase_dimmer.c4i";
    let known = json!({ "drivers": [{ "file": file, "name": "Adaptive Phase Dimmer", "category": "Lights" }], "categories": ["Lights"], "controls": [], "count": 1 });
    let mut t = Bench::sized(ui_system::module(), lamp_on_network(false, "192.0.2.20", "missing", "192.0.2.20", json!({}))
        .on("connections", "network", move |_| Ok(json!({ "rows": [{ "device_id": 224, "node_id": 225, "binding_id": 6001, "device_name": "Ceiling Lights", "driver": file, "network": "ip", "address_type": 2, "address": "192.0.2.20", "identified": true, "online": false }] })))
        .on("net", "devices", move |_| Ok(json!({ "devices": [{ "id": 9, "ip": "192.0.2.91", "mac": "00:11:22:33:44:91", "name": "new-lamp", "driver": file }], "scanned": 5, "status": { "running": false } })))
        .on("net", "project_check", |_| Ok(json!({ "lines": [{ "device_id": 224, "binding_id": 6001, "result": "missing" }] })))
        .on("system", "drivers", move |_| Ok(known.clone())), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    run(&mut t, "system.replace");
    t.click("Pick its driver");
    t.key(Key::Enter);
    t.click("192.0.2.91  new-lamp");
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 224, "binding": 6001, "address": "192.0.2.91", "type": 2, "search_type": "" })]);
    assert!(!t.asked("system", "replace") && t.world().undo.next_undo().is_some());
}
/// The new driver can have the address of the old device: only one that was typed, a unique id belongs to the old one.
#[test]
fn a_new_driver_can_keep_the_typed_address() {
    let known = json!({ "drivers": [{ "file": "0_10v_dimmer.c4i", "name": "0-10v Dimmer", "category": "Lights" }], "categories": ["Lights"], "controls": [], "count": 1 });
    let mut t = Bench::sized(ui_system::module(), lamp_on_network(true, "192.0.2.20", "same", "192.0.2.20", json!({})).on("system", "drivers", move |_| Ok(known.clone())), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    run(&mut t, "system.replace");
    t.click("Pick its driver");
    t.key(Key::Enter);
    t.click("Keep the old address 192.0.2.20 for the new one");
    t.click("Replace");
    assert_eq!(t.calls("system", "replace")[0]["address"], true);
}
/// A new device that is on the network already is picked, and found by its unique id wherever it goes.
#[test]
fn a_new_device_gets_its_address_from_the_network() {
    let mut t = Bench::sized(ui_system::module(), tape().on("system", "add_device", |_| Ok(json!({ "id": 225, "name": "Lamp" })))
        .on("connections", "network_device", |_| Ok(json!({ "rows": [{ "device_id": 224, "binding_id": 6001, "network": "ip", "identified": false }] })))
        .on("connections", "network", |_| Ok(json!({ "rows": [] })))
        .on("connections", "available", |_| Ok(json!({ "devices": [{ "host": "found-lamp", "address": "192.0.2.61", "uuid": "lamp-uuid", "type": "example:lamp", "driver": "adaptive_phase_dimmer.c4i" }] })))
        .on("connections", "network_set", |_| Ok(json!({ "undo": [] }))), 1500.0, 1400.0);
    t.settle();
    t.click("Kitchen"); t.click("Search");
    double(&mut t, "6-Button Keypad");
    t.click("192.0.2.61  found-lamp");
    t.click("Done");
    assert_eq!(t.calls("connections", "network_set"), [json!({ "device": 224, "binding": 6001, "address": "lamp-uuid", "type": 1, "search_type": "example:lamp" })], "{:?}", t.names());
}
/// The mains voltage belongs to the country. When it does not fit, that is said, with the right one to click.
#[test]
fn the_mains_voltage_follows_the_country() {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let mut p = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "project").unwrap()["ok"].clone();
    p["data"]["country_code"] = json!("GB");
    let mut t = project(tape().on("system", "project", move |_| Ok(p.clone())).on("system", "set_project", |_| Ok(json!({ "undo": [] }))));
    t.click("Lighting Defaults");
    t.click("Use 230 V");
    assert_eq!(t.calls("system", "set_project"), [json!({ "field": "nominal_voltage", "value": "230" })]);
}
/// The smallest window with the Items beside it: no field of the location reaches under the next part.
#[test]
fn the_location_fits_a_small_window() {
    for w in [860.0, 1280.0] {
        let mut t = Bench::sized(ui_system::module(), tape(), w, 900.0);
        t.settle();
        let edge = |t: &Bench, name: &str| t.h.query_all_by_label(name).map(|n| n.rect()).max_by(|a, b| a.right().total_cmp(&b.right())).unwrap_or_else(|| panic!("no \"{name}\": {:?}", t.names()));
        let items = edge(&t, "Items").left();
        let (city, find, zone) = (edge(&t, "City"), edge(&t, "Find the place"), edge(&t, "Timezone"));
        assert!(find.right() <= items && zone.right() <= items, "{w}: {find:?} {zone:?}, the next part begins at {items}");
        assert!(w > 900.0 || find.right() <= city.right() + 1.0, "{w}: {find:?} {city:?}");
        assert!(t.sees("Show it on a map"));
    }
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_system::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let cut = t.cut_anywhere(&[&[], &["Kitchen"], &["Ceiling Lights"], &["List View"], &["Summary"], &["Demo Project"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
/// In a window of 900 x 600 the title and every tab can be read, and in large letters no pane lies outside the window.
#[test]
fn titles_and_tabs_are_whole_in_a_small_window() {
    let mut t = Bench::sized(ui_system::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let short = t.shortened();
    let names = ["System Design", "Locations", "Discovered", "My Drivers", "Search", "Project Settings", "Information", "Lighting Defaults", "Allowed Networks", "Engraving"];
    assert!(!short.iter().any(|s| names.contains(&s.as_str())), "{short:?}");
}
/// 900 x 600 at 150 % has no room for three panes: the Items take the place of the properties when they are asked for, and nothing
/// lies outside the window.
#[test]
fn in_large_letters_the_items_take_the_place_of_the_properties() {
    let mut t = Bench::sized(ui_system::module(), tape(), 500.0, 340.0);
    t.settle();
    assert!(!t.sees("Items") && t.sees("Project Settings"));
    t.click("Show or hide Items");
    assert!(!t.sees("Project Settings"));
    for name in ["Items", "Close this pane", "Search", "Corporate"] { let r = t.rect(name, 0); assert!(r.right() <= 500.0, "{name}: {r:?}") }
    let short = t.shortened();
    assert!(!short.iter().any(|s| ["System Design", "Locations", "Corporate", "Family Room"].contains(&s.as_str())), "{short:?}");
    t.click("Close this pane");
    assert!(!t.sees("Items") && t.sees("Project Settings"));
}
/// A room with a long name does not make its page wider: the number at the right stays in the window.
#[test]
fn a_long_name_gives_way_to_the_number() {
    let long = "The Room Behind the Kitchen with the Very Long Name That Nobody Can Read ".repeat(3);
    let said = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap().replace("\"Kitchen\"", &json!(long).to_string());
    let mut t = Bench::sized(ui_system::module(), serde_json::from_str(&said).unwrap(), 800.0, 540.0);
    t.settle();
    t.click(&long);
    let id = t.h.get_all_by_label_contains("Room ID").map(|n| n.rect()).next().unwrap();
    assert!(id.right() <= 800.0, "{id:?}");
}
/// In a small window: the number beside the rail of a preset, and Up and Down side by side, are whole.
#[test]
fn presets_and_navigator_lists_fit_a_small_window() {
    let mut t = Bench::sized(ui_system::module(), tape(), 800.0, 3600.0);
    t.settle();
    t.click("Ceiling Lights");
    let r = t.rect("Level of On", 0);
    assert!(r.right() + 60.0 <= 800.0, "{r:?}");
    t.click("Kitchen"); t.click("Navigator");
    let (up, down) = (t.rect("Up", 0), t.rect("Down", 0));
    assert!((up.top() - down.top()).abs() < 1.0 && up.right() < down.left() && down.right() < 800.0, "{up:?} {down:?}");
}
/// A driver file may have been copied into the folder by hand: opening the search, or coming back to it, asks for the list again.
#[test]
fn the_search_asks_again_when_it_is_opened() {
    let mut t = open();
    t.click("Kitchen"); t.click("Search");
    let before = t.calls("system", "drivers").len();
    t.settle();
    assert_eq!(t.calls("system", "drivers").len(), before, "not all the time");
    t.h.event(egui::Event::WindowFocused(true)); t.settle();
    let after = t.calls("system", "drivers").len();
    assert!(after > before);
    t.click("Locations"); t.click("Search");
    assert!(t.calls("system", "drivers").len() > after);
}
