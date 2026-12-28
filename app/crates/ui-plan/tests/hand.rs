//! Scenes, scripts and what they work with, made and changed by hand, without Claude.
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
    fn new(test: &str, plan: Value) -> House { Self::sized(test, plan, 1440.0, 1000.0) }
    fn sized(test: &str, plan: Value, w: f32, h: f32) -> House {
        let dir = std::env::temp_dir().join(format!("hand-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (kept, here) = (Arc::new(Mutex::new(plan)), Here::of_folder(&dir));
        let (a, b, c) = (kept.clone(), kept.clone(), kept.clone());
        let rec = Recording::default()
            .on("plan", "plans", |_| Ok(json!({ "plans": [{ "name": "Lake House", "devices": 1, "rooms": 2 }], "example": "Example House", "folder": "" })))
            .on("plan", "ai", |_| Ok(json!({ "program": null, "id": 0, "state": "idle" })))
            .on("plan", "can", |v| Ok(if v["of"] == "Kitchen/Door" { json!({ "events": ["opens", "closes"], "commands": [], "conditions": ["open", "closed"], "needs": [] }) } else { json!({ "events": ["turns on"], "commands": ["turn on", "turn off"], "conditions": ["on", "off"], "needs": ["set level"], "fields": { "set level": [{ "name": "LEVEL", "label": "Level", "type": "int", "min": 0, "max": 100, "default": 50 }, { "name": "HOW", "label": "How", "type": "list", "options": [{ "value": "FAST", "label": "Fast" }, { "value": "SLOW", "label": "Slow" }], "default": "FAST" }] } }) }))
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
    /// Opens a list with a search, types, and takes the first one.
    fn pick(&mut self, field: &str, words: &str) { self.t.click(field); self.t.h.event(Event::Text(words.into())); self.t.settle(); self.t.key(Key::Enter); self.t.settle(); }
    fn types(&mut self, field: &str, words: &str) {
        // The word above a field may be the same as its name: the field is the last of them.
        let n = self.t.names().iter().filter(|x| *x == field).count().max(1) - 1;
        self.t.click_nth(field, n);
        self.t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        self.t.h.event(Event::Text(words.into())); self.t.settle(); self.t.key(Key::Enter); self.t.settle();
    }
    /// Out of a menu: the line of it is the last one with these words.
    fn line(&mut self, words: &str) { self.t.click("Add a line"); let n = self.t.names().iter().filter(|x| *x == words).count(); self.t.click_nth(words, n - 1); }
    fn undo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); self.t.settle(); }
    fn redo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); self.t.settle(); }
}
fn plan() -> Value {
    json!({ "house": "Lake House", "floors": [{ "name": "Main Floor", "rooms": ["Kitchen", "Den"] }],
        "devices": [{ "name": "Cans", "room": "Kitchen", "driver": "dim.c4z", "kind": "light" }, { "name": "Lamps", "room": "Den", "driver": "dim.c4z", "kind": "light" }, { "name": "Door", "room": "Kitchen", "driver": "door.c4z", "kind": "contact" }] })
}

#[test]
fn a_scene_is_made_by_hand() {
    let mut h = House::new("scene", plan());
    h.t.click("Scenes");
    // Without Claude Code on this computer there is still a way to begin.
    h.t.click_nth("Add a scene", 0);
    assert_eq!(h.kept()["scenes"], json!([{ "name": "New Scene", "lights": {} }]), "{:?}", h.t.names());
    h.types("Name of the scene", "Dinner");
    h.t.click("Add Kitchen Cans");
    h.t.click("Add Den Lamps");
    h.types("Den Lamps in this scene", "35");
    h.types("How long the lights take", "3 seconds");
    let want = json!([{ "name": "Dinner", "lights": { "Kitchen/Cans": 100, "Den/Lamps": 35 }, "seconds": 3 }]);
    assert_eq!(h.kept()["scenes"], want);
    h.undo();
    assert!(h.kept()["scenes"][0].get("seconds").is_none());
    h.redo();
    assert_eq!(h.kept()["scenes"], want);
    h.t.click("Take Kitchen Cans out of the scene");
    assert_eq!(h.kept()["scenes"][0]["lights"], json!({ "Den/Lamps": 35 }));
    h.t.right_click("Scene Dinner");
    h.t.click("Duplicate");
    assert_eq!(h.kept()["scenes"][1]["name"], "Dinner 2");
    h.t.click("Delete this scene");
    assert_eq!(h.kept()["scenes"].as_array().unwrap().len(), 1);
    h.undo();
    assert_eq!(h.kept()["scenes"].as_array().unwrap().len(), 2);
}

#[test]
fn a_script_is_made_by_hand() {
    let mut h = House::new("script", plan());
    h.t.click("Programming");
    h.t.click("Add a script");
    assert!(h.kept().get("scripts").is_none(), "nothing is written before it is known what starts it");
    h.pick("A device, a room, a variable...", "door");
    h.pick("What happens to it", "opens");
    assert_eq!(h.kept()["scripts"], json!([{ "when": { "device": "Kitchen/Door", "event": "opens" }, "do": [] }]), "{:?}", h.t.names());
    h.line("Set a light");
    let first = h.kept()["scripts"][0]["do"][0].clone();
    assert_eq!(first, json!({ "light": "Kitchen/Cans", "to": "on" }));
    h.pick("Kitchen Cans", "lamps");
    h.line("Delay");
    h.types("How long", "2 minutes");
    h.line("If");
    // The next line goes into the open "If".
    h.line("Stop");
    let want = json!([{ "light": "Den/Lamps", "to": "on" }, { "wait": 120 }, { "if": { "time": "night" }, "then": [{ "stop": true }] }]);
    assert_eq!(h.kept()["scripts"][0]["do"], want, "{:?}", h.t.names());
    h.undo(); h.undo();
    assert_eq!(h.kept()["scripts"][0]["do"].as_array().unwrap().len(), 2);
    h.redo(); h.redo();
    assert_eq!(h.kept()["scripts"][0]["do"], want);
    // A line is opened by a click on it, also in the list at the left.
    h.t.click("Delay 2 minutes");
    h.t.click("One line up");
    assert_eq!(h.kept()["scripts"][0]["do"][0], json!({ "wait": 120 }));
    h.t.click("Delete this line");
    assert_eq!(h.kept()["scripts"][0]["do"].as_array().unwrap().len(), 2);
}

/// A keypad with no button yet is in the "What starts it?" list, and says why it cannot start a script, instead of being silently absent.
#[test]
fn an_empty_keypad_is_in_the_what_starts_it_list() {
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Night Pad", "room": "Den", "driver": "pretend_keypad.c4z", "kind": "keypad" }));
    let mut h = House::new("emptypad", p);
    h.t.click("Programming");
    h.t.click("Add a script");
    // It is found in the list, not missing...
    h.pick("A device, a room, a variable...", "night pad");
    // ...and it says why, and writes no script.
    assert!(h.t.sees("This keypad has no buttons yet. Add one on the Keypads tab first."), "{:?}", h.t.names());
    assert!(h.kept().get("scripts").is_none(), "no script from a keypad with no button: {:?}", h.t.names());
}

#[test]
fn a_command_waits_for_its_device() {
    let mut p = plan();
    p["scripts"] = json!([{ "note": "Test", "when": { "device": "Kitchen/Door", "event": "opens" }, "do": [] }]);
    let mut h = House::new("command", p.clone());
    h.t.click("Programming");
    h.t.click("When Kitchen Door opens");
    h.line("Tell another device something");
    assert_eq!(h.kept(), p);
    h.pick("Which device", "lamps");
    assert_eq!(h.kept(), p);
    h.pick("What it should do", "off");
    assert_eq!(h.kept()["scripts"][0]["do"], json!([{ "device": "Den/Lamps", "command": "turn off" }]));
}

/// A command that needs values asks for each of them, the way its driver says, and refuses what the driver would not take.
#[test]
fn a_command_that_needs_a_value_asks_for_it() {
    let mut p = plan();
    p["scripts"] = json!([{ "note": "Test", "when": { "device": "Kitchen/Door", "event": "opens" }, "do": [] }]);
    let mut h = House::new("values", p);
    h.t.click("Programming");
    h.t.click("When Kitchen Door opens");
    h.line("Tell another device something");
    h.pick("Which device", "lamps");
    h.pick("What it should do", "level");
    let step = |h: &House| h.kept()["scripts"][0]["do"][0].clone();
    assert_eq!(step(&h), json!({ "device": "Den/Lamps", "command": "set level", "with": { "LEVEL": 50, "HOW": "FAST" } }));
    h.types("Level", "35");
    assert_eq!(step(&h)["with"]["LEVEL"], 35);
    h.types("Level", "300");
    assert_eq!(step(&h)["with"]["LEVEL"], 35, "the driver takes 0 to 100");
}

#[test]
fn variables_schedules_and_timers_too() {
    let mut h = House::new("parts", plan());
    h.t.click("Programming");
    h.t.click("Add"); h.t.click("Variable");
    h.types("Name of the variable", "Guests");
    h.t.click("Add"); h.t.click("Schedule");
    h.types("Time of the schedule", "10 minutes after sunset");
    h.t.click("Sat"); h.t.click("Sun");
    h.line("Set a variable");
    h.t.click("Add"); h.t.click("Timer");
    h.types("How long the timer runs", "1 minute 30 seconds");
    let p = h.kept();
    assert_eq!(p["variables"], json!([{ "name": "Guests", "kind": "yes/no", "value": "no" }]));
    assert_eq!(p["schedules"], json!([{ "name": "New Schedule", "at": "sunset", "minutes": 10, "days": "weekdays", "do": [{ "set": "Guests", "to": "yes" }] }]));
    assert_eq!(p["timers"], json!([{ "name": "New Timer", "minutes": 1, "seconds": 30, "do": [] }]));
    // Another name is followed.
    h.t.click("Variable Guests");
    h.types("Name of the variable", "Party");
    assert_eq!(h.kept()["schedules"][0]["do"][0]["set"], "Party");
}

#[test]
fn a_button_gets_steps_of_its_own() {
    let mut p = plan();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Keypad", "room": "Kitchen", "driver": "keypad_x.c4z", "kind": "keypad" }));
    p["keypads"] = json!({ "Kitchen/Keypad": [{ "name": "Bye", "do": [{ "light": "Cans", "to": "off" }] }] });
    let mut h = House::new("button", p);
    h.t.click("Keypads");
    let bye = h.t.names().into_iter().find(|n| n.starts_with("Bye: ")).unwrap();
    h.t.click(&bye);
    h.line("Delay");
    assert_eq!(h.kept()["keypads"]["Kitchen/Keypad"][0]["do"], json!([{ "light": "Cans", "to": "off" }, { "wait": 5 }]), "{:?}", h.t.names());
}
#[test]
fn it_fits_a_small_window() {
    let mut p = plan();
    p["scripts"] = json!([{ "note": "Test", "when": { "device": "Kitchen/Door", "event": "opens" }, "do": [{ "light": "Kitchen/Cans", "to": 50 }] }]);
    let mut h = House::sized("small", p, 900.0, 600.0);
    h.t.click("Programming");
    h.t.click("When Kitchen Door opens");
    h.t.click("Delete this script");
    assert_eq!(h.kept()["scripts"], json!([]));
}

/// The list stays where it is when the pane beside it opens and closes.
#[test]
fn a_click_does_not_move_the_list() {
    let mut p = plan();
    p["scripts"] = (1..30).map(|i| json!({ "note": format!("Note {i}"), "when": { "device": "Kitchen/Door", "event": "opens" }, "do": [{ "wait": i }] })).collect();
    let mut h = House::new("still", p);
    h.t.click("Programming");
    h.t.h.hover_at(egui::pos2(700.0, 600.0));
    for _ in 0..4 { h.t.h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -300.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }); h.t.settle(); }
    h.t.settle(); h.t.settle();
    let at = |h: &House| { use egui_kittest::kittest::Queryable; h.t.h.query_all_by_label("Note 14").next().unwrap().rect().top() };
    let was = at(&h);
    assert!(was < 800.0, "it was scrolled: {was}");
    h.t.click_nth("Delay 14 seconds", 0);
    assert!(h.t.sees("Delete this script"));
    assert_eq!(at(&h), was);
    h.t.click("Close");
    assert_eq!(at(&h), was);
}

#[test]
fn a_click_does_not_move_the_house() {
    let mut p = plan();
    let rooms: Vec<String> = (1..60).map(|i| format!("Room {i}")).collect();
    p["floors"] = json!([{ "name": "Main", "rooms": rooms }]);
    p["devices"] = rooms.iter().enumerate().map(|(i, r)| json!({ "name": format!("Lamp {}", i + 1), "room": r, "driver": "dim.c4z" })).collect();
    for k in ["scripts", "scenes", "keypads"] { p.as_object_mut().unwrap().remove(k); }
    let mut h = House::new("stillhouse", p);
    // What is far above the window is not drawn at all.
    let top = |h: &House| h.t.names().iter().any(|n| n == "Room 1");
    assert!(top(&h));
    h.t.h.hover_at(egui::pos2(700.0, 600.0));
    for _ in 0..3 { h.t.h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -300.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }); h.t.settle(); }
    h.t.settle(); h.t.settle();
    assert!(!top(&h), "it was scrolled");
    let lamp = h.t.names().iter().filter(|n| n.starts_with("Lamp ")).nth(8).cloned().unwrap();
    h.t.click_nth(&lamp, 0);
    h.t.settle();
    assert!(!top(&h), "the house went back to its top");
}

/// In the smallest window that is looked after everything with a name is whole.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut h = House::sized("cut", plan(), area::testing::SMALL.0, area::testing::SMALL.1);
    let cut = h.t.cut_anywhere(&[&[], &["Scenes"], &["Keypads"], &["Connections"], &["House"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
