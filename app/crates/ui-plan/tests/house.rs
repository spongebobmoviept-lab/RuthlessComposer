//! The tab House: rooms, floors and devices are added where they belong, without a drawing and without an AI.
use area::record::Recording;
use area::testing::Bench;
use area::{Value, json};
use c4_area_plan::example::Here;
use egui::{Event, Key};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct House { t: Bench, kept: Arc<Mutex<Value>>, dir: PathBuf }
impl Drop for House { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
impl House {
    fn new(test: &str, plan: Value) -> House { Self::sized(test, plan, 1500.0, 1000.0) }
    fn sized(test: &str, plan: Value, w: f32, h: f32) -> House {
        let dir = std::env::temp_dir().join(format!("house-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (kept, here) = (Arc::new(Mutex::new(plan)), Here::of_folder(&dir));
        let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
        let rec = Recording::default()
            .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 1, "rooms": 2 }], "example": "Example House", "folder": "" })))
            .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
            .on("plan", "open", move |v| Ok(json!({ "name": v["name"], "plan": *a.lock().unwrap(), "text": "{}" })))
            .on("plan", "keep", move |v| { *b.lock().unwrap() = v["plan"].clone(); Ok(json!({ "name": v["name"] })) })
            .on("plan", "look", move |_| Ok(c4_area_plan::shown(&c.lock().unwrap(), &here, Path::new("/"))));
        let mut t = Bench::sized(ui_plan::module(), rec, w, h);
        t.settle();
        t.click("Lake House");
        t.settle();
        House { t, kept, dir }
    }
    fn kept(&self) -> Value { self.kept.lock().unwrap().clone() }
    fn types(&mut self, words: &str) { self.t.h.event(Event::Text(words.into())); self.t.settle(); }
    /// The line of a device: its name, and what is wrong with it.
    fn row(&self, name: &str) -> String { self.t.names().into_iter().find(|n| n == name || n.starts_with(&format!("{name}: "))).unwrap_or_else(|| panic!("{name}: {:?}", self.t.names())) }
    fn undo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); self.t.settle(); }
}
fn plan() -> Value { json!({ "house": "Lake House", "floors": [{ "name": "Main Floor", "rooms": ["Kitchen", "Den"] }, { "name": "Upstairs", "rooms": [] }], "devices": [{ "name": "Speakers", "room": "Den", "kind": "speaker", "driver": "none" }] }) }

#[test]
fn rooms_and_floors_are_typed_in() {
    let mut h = House::new("rooms", plan());
    // Also a floor without a room is there.
    assert!(h.t.sees("Upstairs") && h.t.sees("No rooms yet"), "{:?}", h.t.names());
    h.t.click_nth("Add a room", 1);
    h.types("Guest Bath, Hall");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["floors"][1]["rooms"], json!(["Guest Bath", "Hall"]));
    assert_eq!(h.t.world().undo.next_undo(), Some("2 new rooms"));
    // The field stays for the next one, and a name that is there is refused.
    h.types("kitchen");
    assert!(h.t.names().iter().any(|n| n == "Names of the new rooms"), "{:?}", h.t.names());
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["floors"][1]["rooms"], json!(["Guest Bath", "Hall"]));
    h.t.key(Key::Escape); h.t.settle();
    h.undo();
    assert_eq!(h.kept(), plan());
    h.t.click("Add a floor");
    h.types("Outside");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["floors"][2], json!({ "name": "Outside", "rooms": [] }));
}

#[test]
fn devices_are_typed_into_a_room_one_after_the_other() {
    let mut h = House::new("quick", plan());
    h.t.click("Add a device in Kitchen");
    for w in ["cans", "cans", "keypad"] { h.types(w); h.t.key(Key::Enter); h.t.settle(); }
    let d = h.kept()["devices"].clone();
    let names: Vec<&str> = d.as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Speakers", "Cans", "Cans 2", "Keypad"]);
    assert!(d[1]["room"] == "Kitchen" && d[1]["driver"] == "control4_lux_universal_dimmer.c4z", "{d}");
    // One step back takes one of them.
    h.undo();
    assert_eq!(h.kept()["devices"].as_array().unwrap().len(), 3);
    // Three at once are one step too.
    h.types("3 sconces"); h.t.key(Key::Enter); h.t.settle();
    let d = h.kept()["devices"].clone();
    assert_eq!(d.as_array().unwrap()[3..].iter().map(|d| d["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Sconces", "Sconces 2", "Sconces 3"]);
    h.undo();
    assert_eq!(h.kept()["devices"].as_array().unwrap().len(), 3);
}

/// The placeholder's own example, typed as a comma list, makes several devices on one Enter (and one undo takes them all),
/// not one device named after the whole line, and not two batches.
#[test]
fn a_comma_list_adds_several_devices_at_once() {
    let mut h = House::new("commalist", plan());
    h.t.click("Add a device in Kitchen");
    h.types("cans, 3 lamps, keypad");
    h.t.key(Key::Enter); h.t.settle();
    let names: Vec<String> = h.kept()["devices"].as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Speakers", "Cans", "Lamps", "Lamps 2", "Lamps 3", "Keypad"], "{:?}", h.t.names());
    // The kinds are guessed per item, not from the word "keypad" for the whole line.
    let kinds: Vec<String> = h.kept()["devices"].as_array().unwrap().iter().map(|d| d["driver"].as_str().unwrap_or("").to_string()).collect();
    assert!(kinds[5].contains("keypad") && kinds[1].contains("dimmer") && kinds[2].contains("dimmer"), "{kinds:?}");
    h.undo();
    assert_eq!(h.kept()["devices"].as_array().unwrap().len(), 1, "one undo takes the whole batch");
}

#[test]
fn the_card_knows_the_room() {
    let mut h = House::new("card", plan());
    h.t.click("Add a device to Kitchen");
    h.t.click("Fan");
    assert!(h.t.sees("New fan"), "{:?}", h.t.names());
    h.t.click_nth("Add", 1);
    h.t.settle();
    assert_eq!(h.kept()["devices"][1], json!({ "name": "Fan", "room": "Kitchen", "driver": "control4_lux_variable_speed_controller.c4z" }));
    assert!(h.kept().get("blueprints").is_none() && h.t.sees("Close this device"), "it is the one that is shown: {:?}", h.t.names());
}

#[test]
fn an_empty_house_begins_with_a_room() {
    let mut h = House::new("empty", json!({ "house": "Lake House", "floors": [{ "name": "Main Floor", "rooms": [] }] }));
    h.t.click("Add a room");
    h.types("Kitchen");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["floors"], json!([{ "name": "Main Floor", "rooms": ["Kitchen"] }]));
    let mut h = House::new("nothing", json!({ "house": "Lake House" }));
    h.t.click("Add a room");
    h.types("Kitchen");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["floors"], json!([{ "name": "Main Floor", "rooms": ["Kitchen"] }]));
}

#[test]
fn levels_and_times_change_where_they_are_shown() {
    let mut p = plan();
    p["devices"] = json!([{ "name": "Cans", "room": "Kitchen", "driver": "dim.c4z" }, { "name": "Lamps", "room": "Den", "driver": "dim.c4z" }]);
    p["scenes"] = json!([{ "name": "Dinner", "lights": { "Kitchen/Cans": 60, "Lamps": 40 } }]);
    p["schedules"] = json!([{ "name": "Dusk", "at": "sunset", "minutes": 10, "days": "weekdays", "do": [] }]);
    let mut h = House::new("levels", p.clone());
    h.t.click("Scenes");
    h.t.click("Den Lamps in Dinner: 40%");
    h.types("35");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["scenes"][0]["lights"], json!({ "Kitchen/Cans": 60, "Lamps": 35 }), "{:?}", h.t.names());
    assert_eq!(h.t.world().undo.next_undo(), Some("level of Den Lamps in Dinner"));
    h.undo();
    assert_eq!(h.kept(), p);
    // What is no level is not taken, and Esc leaves it as it was.
    h.t.click("Den Lamps in Dinner: 40%");
    h.types("350");
    h.t.key(Key::Enter); h.t.settle();
    h.t.key(Key::Escape); h.t.settle();
    assert_eq!(h.kept(), p);
    h.t.click("Dinner: over 0.75 seconds");
    h.types("2");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["scenes"][0]["seconds"], 2);
    h.undo();
    h.t.click_nth("Programming", 0);
    // The pencil beside the time edits it inline; clicking the title itself opens the panel (like a script).
    h.t.click("Change the time");
    h.types("7:30 pm");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["schedules"][0], json!({ "name": "Dusk", "at": "19:30", "days": "weekdays", "do": [] }), "{:?}", h.t.names());
}

#[test]
fn an_empty_tab_says_how_to_begin() {
    let mut p = plan();
    p["variables"] = json!([{ "name": "Away", "kind": "yes/no", "value": "no" }]);
    let mut h = House::new("hints", p);
    h.t.click("Keypads");
    h.t.click("Put one on a blueprint");
    h.t.settle();
    assert!(h.t.sees("Floor plans"), "{:?}", h.t.names());
    h.t.click("Programming");
    // The page says what it is for: that took the place of a line that only said where to click.
    assert!(h.t.sees("What Programming is for"), "{:?}", h.t.names());
    h.t.world().settings.set("plan.hints", json!(false));
    h.t.settle();
    assert!(!h.t.sees("What Programming is for"));
}

fn furnished() -> Value {
    let mut p = plan();
    p["devices"] = json!([{ "name": "Cans", "room": "Kitchen", "driver": "dim.c4z" }, { "name": "Keypad", "room": "Kitchen", "driver": "pad.c4z" }, { "name": "Lamp", "room": "Den", "driver": "dim.c4z" }]);
    p["scenes"] = json!([{ "name": "Dinner", "lights": { "Cans": 60, "Lamp": 40 } }]);
    p["keypads"] = json!({ "Kitchen/Keypad": [{ "name": "Lamp", "toggle": "Lamp" }] });
    p["scripts"] = json!([{ "when": { "scene": "Dinner" }, "do": [{ "light": "Lamp", "to": "off" }] }]);
    p
}

#[test]
fn f2_and_delete_work_on_what_is_picked() {
    let mut h = House::new("names", furnished());
    let row = h.row("Lamp"); h.t.click(&row);
    h.t.key(Key::F2);
    assert!(h.t.sees("New name of Lamp"), "{:?}", h.t.names());
    h.types("Floor Lamp");
    h.t.key(Key::Enter); h.t.settle();
    let k = h.kept();
    assert_eq!((&k["devices"][2]["name"], &k["scenes"][0]["lights"], &k["keypads"]["Kitchen/Keypad"][0]["toggle"], &k["scripts"][0]["do"][0]["light"]), (&json!("Floor Lamp"), &json!({ "Cans": 60, "Floor Lamp": 40 }), &json!("Floor Lamp"), &json!("Floor Lamp")));
    assert_eq!(h.t.world().undo.next_undo(), Some("rename Lamp to Floor Lamp"));
    assert!(h.t.sees("Close this device"), "it is still the one that is picked");
    // Esc leaves the name, and a name that is there is refused.
    h.t.key(Key::F2); h.types("Other"); h.t.key(Key::Escape); h.t.settle();
    assert_eq!(h.kept(), k);
    h.t.key(Key::Delete); h.t.settle();
    assert_eq!(h.kept()["devices"].as_array().unwrap().len(), 2);
    let said = "Deleted Den Floor Lamp. With it went 1 keypad button and 1 line in scenes. 1 script line that needs it is under To do.";
    assert!(h.t.sees(said), "{:?}", h.t.names());
    h.t.click("Undo");
    h.t.settle();
    assert_eq!(h.kept(), k);
    h.undo();
    assert_eq!(h.kept(), furnished());
}

#[test]
fn a_right_click_renames_moves_and_deletes() {
    let mut h = House::new("menus", furnished());
    let row = h.row("Lamp"); h.t.right_click(&row);
    h.t.click("Move to");
    h.t.click_nth("Kitchen", 1);
    h.t.settle();
    assert_eq!(h.kept()["devices"][2]["room"], "Kitchen", "{:?}", h.t.names());
    h.undo();
    h.t.right_click("Den");
    h.t.click("Rename");
    h.types("Library");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!((&h.kept()["floors"][0]["rooms"], &h.kept()["devices"][2]["room"]), (&json!(["Kitchen", "Library"]), &json!("Library")));
    // The room stays picked: Delete takes it, with what is in it.
    h.t.key(Key::Delete); h.t.settle();
    assert_eq!((&h.kept()["floors"][0]["rooms"], h.kept()["devices"].as_array().unwrap().len()), (&json!(["Kitchen"]), 2));
    h.undo(); h.undo();
    assert_eq!(h.kept(), furnished());
    h.t.right_click("Floor Upstairs");
    h.t.click("Rename");
    h.types("Attic");
    h.t.key(Key::Enter); h.t.settle();
    assert_eq!(h.kept()["floors"][1]["name"], "Attic");
}

#[test]
fn the_name_of_the_house_stays_in_a_small_window() {
    let mut p = furnished();
    for d in p["devices"].as_array_mut().unwrap() { d["driver"] = json!("none"); }
    let mut h = House::sized("small", p, 740.0, 560.0);
    assert!(h.t.sees("Change...") && h.t.sees("Save") && !h.t.sees("Save or print"), "{:?}", h.t.names());
    h.t.click("Save");
    assert!(h.t.sees("Installer printouts (PDF)"));
}

/// Taking a rename back leaves no name behind that the next right-click trips over.
#[test]
fn a_right_click_after_undoing_a_rename_opens_the_menu() {
    let mut h = House::new("undone", furnished());
    let row = h.row("Lamp"); h.t.click(&row);
    h.t.key(Key::F2);
    h.types("Floor Lamp");
    h.t.key(Key::Enter); h.t.settle();
    h.undo();
    assert!(!h.t.sees("Close this device"), "{:?}", h.t.names());
    let row = h.row("Lamp"); h.t.right_click(&row);
    assert!(h.t.sees("Move to") && !h.t.sees("Close this device"), "{:?}", h.t.names());
}

/// A device goes that a script needs: To do says which script and which line, shows it, and takes it out.
#[test]
fn a_script_line_that_needs_what_is_gone_is_taken_out_under_to_do() {
    let mut h = House::new("line", furnished());
    let row = h.row("Lamp"); h.t.click(&row);
    h.t.key(Key::Delete); h.t.settle();
    let was = h.kept();
    h.t.click("Show them under To do"); h.t.settle();
    let said = "Lamp is not in this plan. The script \"When the scene Dinner becomes active\" needs it: Lamp off";
    let names = h.t.names();
    assert!(names.iter().any(|n| n.starts_with("Lamp is not in this plan. The script \"When the scene Dinner becomes active\" needs it: ") && n.contains("Lamp")), "{said}: {names:?}");
    assert!(!h.t.sees("Open the plan file"), "{names:?}");
    h.t.click("Remove the line"); h.t.settle();
    assert_eq!(h.kept()["scripts"][0], json!({ "when": { "scene": "Dinner" }, "do": [] }));
    assert!(!h.t.sees("Remove the line"), "{:?}", h.t.names());
    h.undo();
    assert_eq!(h.kept(), was);
    // "Show" goes to the script.
    use egui_kittest::kittest::Queryable;
    let p = h.t.h.get_by_label("Remove the line").rect().left_center() - egui::vec2(30.0, 0.0);
    h.t.h.hover_at(p); h.t.h.step();
    for pressed in [true, false] { h.t.h.event(Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }) }
    h.t.settle();
    assert!(h.t.names().iter().any(|n| n.contains("When the scene Dinner")) && !h.t.sees("Remove the line"), "{:?}", h.t.names());
}

/// An empty house is not ready to load: the button in front does the next thing it needs.
#[test]
fn an_empty_house_is_asked_for_a_room_and_a_device() {
    let mut h = House::new("nothing", json!({ "house": "Lake House", "floors": [{ "name": "Main Floor", "rooms": [] }] }));
    assert!(!h.t.sees("Load Project...") && !h.t.sees("Connect to a system..."), "{:?}", h.t.names());
    h.t.click("To do"); h.t.settle();
    assert!(h.t.sees("This house is still empty") && !h.t.sees("Nothing to do"), "{:?}", h.t.names());
    h.t.click("Add a room"); h.t.settle();
    assert!(h.t.sees("Names of the new rooms"), "{:?}", h.t.names());
    h.types("Kitchen");
    h.t.key(Key::Enter); h.t.settle();
    h.t.key(Key::Escape); h.t.settle();
    h.t.click("Add a device"); h.t.settle();
    assert!(h.t.sees("New device in Kitchen"), "{:?}", h.t.names());
    h.types("speakers");
    h.t.key(Key::Enter); h.t.settle();
    assert!(h.t.sees("Load Project..."), "{:?}", h.t.names());
}

/// In the smallest window the points of To do wrap, and their buttons are in the picture.
#[test]
fn to_do_fits_a_small_window() {
    let mut p = furnished();
    p["notes"] = json!("- The proposal names a second subwoofer in the basement theater that has no price and no model, so it was left out of the plan. Ask the customer whether it is still wanted.");
    let mut h = House::sized("narrow", p, 900.0, 560.0);
    h.t.h.run_steps(5);
    let todo = h.t.names().into_iter().find(|n| n.starts_with("To do")).unwrap();
    h.t.click(&todo); h.t.settle();
    use egui_kittest::kittest::Queryable;
    for b in ["Done", "Change with AI..."] { for n in h.t.h.query_all_by_label(b) { let r = n.rect(); assert!(r.right() <= 900.0, "{b} at {r:?}") } }
    let r = h.t.h.query_all_by_label_contains("The proposal names a second").next().unwrap().rect();
    assert!(r.right() <= 900.0 && r.height() > 30.0, "{r:?}");
    // The buttons stand right under the words, not somewhere further down.
    let b = h.t.h.query_all_by_label("Done").next().unwrap().rect();
    assert!(b.top() >= r.bottom() && b.top() - r.bottom() < 20.0, "{r:?} {b:?}");
}

/// A level that is none is refused with what can stand there, after Enter and after a click somewhere else.
#[test]
fn a_wrong_level_says_what_it_can_be() {
    let mut h = House::new("level", furnished());
    h.t.click("Scenes");
    let level = h.t.names().into_iter().find(|n| n.ends_with("Cans in Dinner: 60%")).unwrap();
    h.t.click(&level);
    h.types("135");
    h.t.key(Key::Enter); h.t.settle();
    assert!(h.t.sees("0 to 100"), "{:?}", h.t.names());
    assert_eq!(h.kept(), furnished());
    h.t.click("Scenes"); h.t.settle();
    assert!(h.t.sees("Not changed. 0 to 100"), "{:?}", h.t.names());
}

/// A dot stays where somebody put it when its device moves to another room, and that is said.
#[test]
fn a_moved_device_says_that_its_dot_stays() {
    let mut p = furnished();
    p["blueprints"] = json!([{ "name": "Ground Floor", "file": "a.pdf", "places": { "Den/Lamp": [0.4, 0.5] } }]);
    let mut h = House::new("dot", p);
    let row = h.row("Lamp"); h.t.right_click(&row);
    h.t.click("Move to");
    h.t.click_nth("Kitchen", 1);
    h.t.settle();
    assert!(h.t.sees("Lamp is in Kitchen now. Its dot on the floor plan Ground Floor stays where it was: drag it to its new place."), "{:?}", h.t.names());
    assert_eq!(h.kept()["blueprints"][0]["places"], json!({ "Kitchen/Lamp": [0.4, 0.5] }));
}

/// A second keypad that has no button yet is among the keypads, and gets its first one there.
#[test]
fn a_keypad_without_a_button_gets_one() {
    let mut p = furnished();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Night Pad", "room": "Den", "driver": "pretend_keypad.c4z" }));
    let mut h = House::new("pads", p);
    h.t.click("Keypads"); h.t.settle();
    // The empty keypad offers "Add a button" right on its card (Kitchen/Keypad has one already, so this is the only one).
    h.t.click("Add a button"); h.t.settle();
    h.t.click("Scene Dinner"); h.t.settle();
    assert_eq!(h.kept()["keypads"]["Den/Night Pad"], json!([{ "name": "Dinner", "scene": "Dinner" }]), "{:?}", h.t.names());
}

#[test]
fn a_room_is_copied_and_that_is_one_step_back() {
    let mut p = plan();
    p["devices"] = json!([{ "name": "Cans", "room": "Kitchen", "driver": "dim.c4z" }, { "name": "Keypad", "room": "Kitchen", "driver": "keypad_x.c4z" }]);
    p["keypads"] = json!({ "Keypad": [{ "name": "Cans", "toggle": "Cans" }] });
    let mut h = House::new("copyroom", p.clone());
    h.t.right_click("Kitchen");
    h.t.click("Copy this room...");
    h.t.key(Key::Enter); h.t.settle();
    let k = h.kept();
    assert_eq!(k["floors"][0]["rooms"], json!(["Kitchen", "Kitchen 2", "Den"]), "{:?}", h.t.names());
    assert_eq!(k["devices"].as_array().unwrap().len(), 4);
    // "Keypad" was the only one: now it says which.
    assert_eq!(k["keypads"], json!({ "Kitchen/Keypad": [{ "name": "Cans", "toggle": "Cans" }], "Kitchen 2/Keypad": [{ "name": "Cans", "toggle": "Cans" }] }));
    h.undo();
    assert_eq!(h.kept(), p);
}
