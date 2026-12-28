//! The page as a person uses it, on `session.json` (made-up names).
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, json};
use egui::Key;

const PORCH: &str = "/home/demo/Documents/Control4/Workshop/porch_lamp";

fn tape() -> Recording {
    let done = |a: &area::Value| Ok(a.clone());
    Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("drivers", "add_device", |a| Ok(json!({ "id": 500, "name": a["name"], "file": a["file"], "room": a["room"], "installed": "already there" })))
        .on("drivers", "match_driver", |a| Ok(json!({ "file": a["driver"], "how": "said by the device" })))
        .on("drivers", "remove_device", done).on("drivers", "pin", done).on("drivers", "unpin", done)
        .on("drivers", "install", |a| Ok(json!({ "file": a["file"], "result": "downloaded", "changed": true, "version": "23", "kept_version": "21", "kept_sha": "00000000000000aa" })))
        .on("drivers", "download", |a| Ok(json!({ "file": a["file"], "version": "18", "already": false })))
        .on("drivers", "import", |_| Ok(json!({ "new": 1, "already": 0, "failed": [], "added": [{ "file": "new_lamp.c4z", "name": "New Lamp", "version": "1", "sha": "00000000000000bb" }] })))
        .on("drivers", "check_online", |a| Ok(online(a, json!({ "acme_tv.c4z": "12", "acme_receiver.c4z": "23", "harbor_keypad.c4z": null }))))
        .on("drivers", "save_from_controller", |a| Ok(if a["files"] == json!([]) { json!({ "saved": ["a", "b"], "failed": [], "left": ["c"] }) } else { json!({ "saved": ["c"], "failed": [], "left": [] }) }))
        .on("drivers", "workshop_read", |a| Ok(json!({ "name": a["name"], "text": "local a = 1\n", "sha": "s1" })))
        .on("drivers", "workshop_save", |_| Ok(json!({ "sha": "s2" })))
        .on("drivers", "workshop_release", |_| Ok(json!({ "file": "porch_lamp.c4z", "version": "4", "already": false })))
        .on("drivers", "workshop_part", |_| Ok(json!({ "added": "Dim", "lua": "-- dim" })))
}
/// The answer of `check_online`: `now` has the version of each file, `null` when the database does not have it.
fn online(a: &area::Value, now: area::Value) -> area::Value {
    let files: serde_json::Map<String, area::Value> = now.as_object().unwrap().iter().filter(|(f, _)| a["files"].as_array().is_none_or(|l| l.iter().any(|x| x == f.as_str()))).map(|(f, v)| (f.clone(), if v.is_null() { json!(null) } else { json!({ "file": f, "version": v }) })).collect();
    json!({ "os": "3.4.2", "failed": 0, "files": files })
}
/// Frames of a test are a quarter of a second apart, so two clicks need more time to be one double-click.
fn with(r: Recording) -> Bench { let mut t = Bench::sized(ui_drivers::module(), r, 1440.0, 900.0); t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 2.0); t.settle(); t }
fn open() -> Bench { with(tape()) }
/// The page with its second tab open.
fn finding(r: Recording) -> Bench { let mut t = with(r); t.click("Find a Driver"); t }
fn find() -> Bench { finding(tape()) }
fn search(t: &mut Bench, text: &str) { t.fill("Name, model, manufacturer or device type", text); t.h.run_steps(40); }

/// Where made-up driver files go. Tests for Windows are built on another computer, whose folders are not there.
fn files() -> std::path::PathBuf { if cfg!(windows) { std::env::temp_dir() } else { env!("CARGO_TARGET_TMPDIR").into() } }
#[test]
fn one_search_finds_here_and_online() {
    let mut t = find();
    assert!(t.sees("Acme Television") && t.sees("Old Projector"));
    search(&mut t, "lamp");
    assert!(t.sees("Bright Lamp") && t.sees("Porch Lamp") && !t.sees("Acme Television"));
    assert_eq!(t.calls("drivers", "online_search").last(), Some(&json!({ "q": "lamp", "from": 0, "size": 100 })));
    t.click("Where from");
    t.click("On this computer");
    assert!(!t.sees("Bright Lamp") && t.sees("Porch Lamp"), "only this computer");
}
#[test]
fn add_a_driver_that_is_only_online() {
    let mut t = find();
    search(&mut t, "lamp");
    t.double_click("Bright Lamp");
    assert!(t.sees("It is not on this computer yet. Version 18 will be downloaded and put on the controller."));
    // The room is not known, so the list of rooms is open already.
    t.click("Kitchen");
    t.fill("Name of the device", "Counter Lamp");
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 31, "name": "Counter Lamp", "file": "bright_lamp.c4z", "install": true })]);
    assert!(t.sees("Added Counter Lamp"));
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("drivers", "remove_device"), [json!({ "id": 500 })]);
}
#[test]
fn a_selected_room_is_taken_and_enter_adds() {
    let mut t = find();
    t.world().shared.items = vec![32];
    t.double_click("Porch Lamp");
    t.h.event(egui::Event::Text("Bed Lamp".into()));
    t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 32, "name": "Bed Lamp", "file": "porch_lamp.c4z", "install": true })]);
}
#[test]
fn a_refused_add_is_said_and_cannot_be_undone() {
    let mut t = finding(tape().on("drivers", "add_device", |_| Err(AreaError::not_confirmed("The controller did not add it."))));
    t.world().shared.items = vec![32];
    t.double_click("Porch Lamp");
    t.click("Add to Bedroom");
    assert!(t.sees("The controller did not add it."));
    assert!(t.world().undo.next_undo().is_none());
}
#[test]
fn one_click_adds_what_was_discovered() {
    let mut t = open();
    t.world().shared.items = vec![31];
    t.click("Discovered");
    t.click("B-10");
    t.click("Add to Kitchen");
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 31, "name": "B-10", "file": "bright_lamp.c4z", "install": true })]);
    // One that is in the project is not added again.
    t.click("AVR-900");
    t.click("Add to Kitchen");
    assert_eq!(t.calls("drivers", "add_device").len(), 1);
}
#[test]
fn an_update_shows_both_versions_and_takes_the_newest() {
    let mut t = open();
    assert!(t.sees("Updates (3)") && t.sees("Only on the controller (1)"), "{:?}", t.names());
    t.click("Acme Receiver");
    t.click("Update Driver...");
    assert!(t.sees("On the controller now: version 21. Used by 1 device: Receiver (Family Room).") && t.sees("Update it to version 23, from the online database."), "{:?}", t.names());
    assert!(!t.asked("drivers", "install"), "it asks first");
    t.click("Update to 23");
    assert_eq!(t.calls("drivers", "install"), [json!({ "file": "acme_receiver.c4z", "replace": true, "confirm": true, "newest": true })]);
    assert!(t.sees("acme_receiver.c4z: version 21 to 23, 1 device."));
    // Undo puts exactly the file back that was there.
    t.click("Undo");
    t.settle();
    assert_eq!(t.calls("drivers", "install").last(), Some(&json!({ "file": "acme_receiver.c4z", "sha": "00000000000000aa", "replace": true, "confirm": true })));
    assert!(t.sees("The old driver file, version 21, is back on the controller."), "{:?}", t.names());
}
#[test]
fn enter_updates_and_escape_does_not() {
    let mut t = open();
    t.click("Acme Television");
    t.click("Update Driver...");
    t.key(Key::Escape);
    assert!(!t.sees("Update to 12") && !t.asked("drivers", "install"));
    t.click("Update Driver...");
    t.key(Key::Enter);
    assert_eq!(t.calls("drivers", "install"), [json!({ "file": "acme_tv.c4z", "replace": true, "confirm": true, "newest": false, "sha": tv12() })]);
}
/// The hash of the newest Acme Television of this computer.
fn tv12() -> area::Value {
    let all: area::Value = serde_json::from_str(include_str!("session.json")).unwrap();
    let lib = all["answers"].as_array().unwrap().iter().find(|a| a["op"] == "library").unwrap();
    lib["ok"]["drivers"].as_array().unwrap().iter().find(|d| d["file"] == "acme_tv.c4z").unwrap()["versions"][0]["sha"].clone()
}
#[test]
fn an_older_version_is_a_choice_of_its_own() {
    let mut t = open();
    t.click("Porch Lamp");
    t.click("Update Driver...");
    assert!(t.sees("Version 3 is the newest that was found.") || t.sees("This computer has nothing newer than version 3. The online database could not be asked. If you have a newer driver file, choose it."), "{:?}", t.names());
    let old = t.names().into_iter().find(|n| n.starts_with("Version 1, from this computer")).expect("the older ones are listed");
    t.click(&old);
    t.click("Go back to 1");
    assert_eq!(t.calls("drivers", "install"), [json!({ "file": "porch_lamp.c4z", "replace": true, "confirm": true, "newest": false, "sha": "0porc1" })]);
}
#[test]
fn without_internet_the_update_window_says_so() {
    let mut t = with(tape().on("drivers", "check_online", |_| Err(AreaError::new(502, "offline", "This computer has no internet. Drivers on this computer and on the controller still work."))));
    assert!(t.sees("Online versions could not be checked: no internet."), "{:?}", t.names());
    t.click("Acme Receiver");
    t.click("Update Driver...");
    assert!(t.sees("This computer has nothing newer than version 21. The online database could not be asked. If you have a newer driver file, choose it."), "{:?}", t.names());
    t.key(Key::Enter);
    assert!(!t.asked("drivers", "install"), "nothing is chosen, so nothing is sent");
}
#[test]
fn all_updates_go_one_after_the_other() {
    let mut t = with(tape().on("drivers", "install", |a| if a["file"] == "acme_tv.c4z" { Err(AreaError::new(502, "x", "the controller did not answer")) } else { Ok(json!({ "file": a["file"], "result": "downloaded", "changed": true, "version": "23", "kept_version": "21", "kept_sha": "00000000000000aa" })) }));
    t.click("Update all 3...");
    assert!(t.sees("Acme Television: 9 to 12, 2 devices") && t.sees("Nordic Thermostat: 6 to 7, 1 device"), "{:?}", t.names());
    t.click("Nordic Thermostat: 6 to 7, 1 device");
    t.click("Update 2 Drivers");
    t.settle();
    let files: Vec<area::Value> = t.calls("drivers", "install").iter().map(|a| a["file"].clone()).collect();
    assert_eq!(files.len(), 2, "one that fails does not stop the others: {files:?}");
    assert!(!files.contains(&json!("nordic_thermostat.c4z")));
    assert!(t.sees("1 updated. Not updated: acme_tv.c4z (the controller did not answer)."), "{:?}", t.names());
}
#[test]
fn another_page_can_ask_for_the_update_window() {
    let mut t = open();
    t.click("Workshop");
    t.world().outbox.push(area::Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": "acme_receiver.c4z" }) });
    t.settle();
    assert!(t.sees("Update to 23") && !t.asked("drivers", "install"), "{:?}", t.names());
}
#[test]
fn copy_all_goes_on_until_nothing_is_left() {
    let mut t = open();
    t.click("Copy all to this computer");
    t.settle();
    assert_eq!(t.calls("drivers", "save_from_controller"), [json!({ "files": [] }), json!({ "files": ["c"] })]);
    assert!(t.sees("3 driver files copied to this computer"));
}
#[test]
fn compare_two_versions() {
    let mut t = find();
    t.click("Porch Lamp");
    t.click("Versions");
    t.click("Compare... 3");
    assert!(t.sees("What changed (3)"));
    t.click("driver.lua +3 -1");
    t.click("Back");
    assert!(t.sees("Acme Television"));
}
#[test]
fn write_check_and_release_a_driver() {
    let mut t = open();
    t.click("Workshop");
    t.click("Porch Lamp");
    t.click("Code");
    t.h.event(egui::Event::Text("-- x\n".into()));
    t.settle();
    assert!(t.sees("Saving..."));
    // Release saves first, then builds.
    t.click("Release");
    t.settle();
    let saved = t.calls("drivers", "workshop_save");
    assert_eq!(saved.len(), 1);
    assert_eq!((&saved[0]["name"], &saved[0]["was"]), (&json!("driver.lua"), &json!("s1")));
    assert!(saved[0]["text"].as_str().unwrap().contains("-- x"));
    assert_eq!(t.calls("drivers", "workshop_release"), [json!({ "folder": PORCH })]);
    assert!(t.sees("porch_lamp.c4z version 4 is on this computer. The controller is not changed."));
    t.click("Check");
    assert!(t.sees("Check: 1 mistake to repair"));
    t.click("There is no documentation for the setting Speed.");
    assert_eq!(t.calls("drivers", "workshop_read").last().unwrap()["name"], "driver.xml");
}
#[test]
fn typing_is_saved_by_itself() {
    let mut t = open();
    t.click("Workshop");
    t.click("Porch Lamp");
    t.click("Code");
    t.h.event(egui::Event::Text("y".into()));
    t.h.run_steps(140);
    assert_eq!(t.calls("drivers", "workshop_save").len(), 1);
    assert!(t.sees("Saved"));
}
#[test]
fn what_is_typed_survives_a_refused_save() {
    let mut t = with(tape().on("drivers", "workshop_save", |_| Err(AreaError::new(409, "conflict", "The file was changed by another program."))));
    t.click("Workshop");
    t.click("Porch Lamp");
    t.click("Code");
    t.h.event(egui::Event::Text("y".into()));
    t.h.run_steps(140);
    assert!(t.sees("The file was changed by another program.") && t.sees("Keep what I typed"));
    assert_eq!(t.calls("drivers", "workshop_save").len(), 1, "it is not tried again and again");
}
#[test]
fn insert_a_command() {
    let mut t = open();
    t.click("Workshop");
    t.click("Porch Lamp");
    t.click("Insert");
    t.click("Command for programming...");
    t.fill("Name", "Dim");
    t.click_nth("Insert", 1);
    assert_eq!(t.calls("drivers", "workshop_part")[0]["kind"], "command");
    assert_eq!(t.calls("drivers", "workshop_part")[0]["name"], "Dim");
}
#[test]
fn import_a_file() {
    let mut t = open();
    t.click("Add or Update Driver or Agent...");
    let file = files().join("new_lamp.c4z");
    std::fs::write(&file, "x").unwrap();
    // A whole path is taken at once. Clicking through folders is tested where the window is (kit).
    t.fill("Folder or file", &file.to_string_lossy());
    assert_eq!(t.calls("drivers", "import"), [json!({ "paths": [file] })]);
    assert!(t.sees("new_lamp.c4z version 1 is on this computer. This project does not use it."), "{:?}", t.names());
    assert!(!t.asked("drivers", "install"));
}
#[test]
fn a_driver_dropped_on_a_room_elsewhere_is_added() {
    let mut t = open();
    t.world().outbox.push(area::Msg::Other { to: "drivers", what: "add", data: json!({ "files": [["porch_lamp.c4z", "Porch Lamp"]], "room": 34 }) });
    t.settle();
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 34, "name": "Porch Lamp", "file": "porch_lamp.c4z", "install": true })]);
}
#[test]
fn typing_is_saved_before_the_page_is_left() {
    let mut t = open();
    t.click("Workshop");
    t.click("Porch Lamp");
    t.click("Code");
    t.h.event(egui::Event::Text("y".into()));
    t.h.step();
    t.click("Find a Driver");
    assert_eq!(t.calls("drivers", "workshop_save").len(), 1);
}
#[test]
fn a_project_that_cannot_be_read_is_said() {
    let mut t = finding(tape().on("drivers", "in_project", |_| Err(AreaError::new(504, "timeout", "no reply in time"))));
    assert!(t.sees("Try again") && t.sees("Porch Lamp"), "the library still works");
    t.double_click("Porch Lamp");
    let n = t.calls("drivers", "in_project").len();
    t.click_nth("Try again", 1);
    assert!(t.calls("drivers", "in_project").len() > n);
    t.click("Cancel");
    assert!(!t.asked("drivers", "add_device"));
}

// ---------------------------------------------------------------- round 2: what the judge found

fn held() -> area::Value {
    json!({ "count": 4, "can_remove": 1, "files": [
        { "file": "garden_fan.c4z", "name": "Garden Fan", "creator": "Example Maker", "version": "3", "modified": "12/01/2026 10:00 AM", "kind": "driver", "used": 0, "control4": false, "can_remove": true, "why_not": "" },
        { "file": "c4_amp.c4i", "name": "Power Amplifier", "creator": "Control4", "version": "10", "kind": "driver", "used": 0, "control4": true, "can_remove": false, "why_not": "It is part of the controller's own software." },
        { "file": "hilltop_blind.c4z", "name": "Hilltop Blind", "creator": "Hilltop", "version": "4", "kind": "driver", "used": 0, "control4": true, "can_remove": false, "why_not": "It is part of the controller's own software." },
        { "file": "acme_tv.c4z", "name": "Acme Television", "creator": "Acme", "version": "9", "kind": "driver", "used": 2, "control4": false, "can_remove": false, "why_not": "2 items of this project use it. Remove them first." } ] })
}
fn undo(t: &mut Bench) { let w = t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); t.settle() }
fn redo(t: &mut Bench) { let w = t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); t.settle() }
/// Run a command of the page the way the menu, a key and an AI do.
fn run(t: &mut Bench, id: &str) {
    let ctx = t.h.ctx.clone();
    let area::testing::World { areas, ops, shared, settings, undo, outbox, .. } = t.world();
    let mut cx = area::Cx { ctx: &ctx, ops, shared, settings, undo, outbox };
    assert!(areas[0].commands(&cx).iter().any(|c| c.id == id && c.off.is_none()), "{id} is not a command that can be run now");
    areas[0].run(id, &mut cx);
    t.settle();
}

#[test]
fn a_discovered_device_is_added_with_its_address_and_taken_back_whole() {
    let found = json!({ "count": 1, "note": null, "devices": [{ "type": "example:fan", "ip": "192.0.2.21", "host": "porch-01", "uuid": "example:fan-porch-01", "manufacturer": "Example Maker", "model": "Porch Fan", "proxy": "fan", "driver": "porch_fan.c4z", "seen_by": "controller", "in_library": true, "item": null, "same_driver": [] }] });
    let mut t = with(tape().on("drivers", "discovered", move |_| Ok(found.clone()))
        .on("drivers", "add_device", |a| Ok(json!({ "id": 510, "name": a["name"], "file": a["file"], "room": a["room"], "installed": "already there", "created": [510, 511, 512],
            "address": [{ "device": 510, "connection": 6001, "unique_id": a["found"] }], "undo": [{ "op": "remove_device", "args": { "id": 510, "with": [511, 512] } }] }))));
    t.world().shared.items = vec![31];
    t.click("Discovered");
    t.click("Porch Fan");
    t.click("Add to Kitchen");
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 31, "name": "Porch Fan", "file": "porch_fan.c4z", "install": true, "found": "example:fan-porch-01" })]);
    assert!(t.sees("Added Porch Fan, with its address"));
    // Taking it back removes what the controller made along with it, too.
    undo(&mut t);
    assert_eq!(t.calls("drivers", "remove_device"), [json!({ "id": 510, "with": [511, 512] })]);
}
#[test]
fn a_device_that_got_no_address_says_what_to_do() {
    let found = json!({ "count": 1, "note": null, "devices": [{ "type": "example:fan", "host": "porch-01", "uuid": "example:fan-porch-01", "model": "Porch Fan", "proxy": "fan", "driver": "porch_fan.c4z", "seen_by": "controller", "item": null, "same_driver": [] }] });
    let mut t = with(tape().on("drivers", "discovered", move |_| Ok(found.clone()))
        .on("drivers", "add_device", |a| Ok(json!({ "id": 510, "name": a["name"], "file": a["file"], "room": a["room"], "note": "It is in the project, but it did not get its address: its driver has no network connection. Give it one under Connections, Network." }))));
    t.world().shared.items = vec![31];
    t.click("Discovered");
    t.click("Porch Fan");
    t.click("Add to Kitchen");
    assert!(t.sees("Added Porch Fan") && t.sees("It is in the project, but it did not get its address: its driver has no network connection. Give it one under Connections, Network."));
}
#[test]
fn several_drivers_are_added_with_a_button_that_is_on_screen() {
    let mut t = find();
    t.world().shared.items = vec![31];
    t.click("Acme Television");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    assert!(t.sees("2 drivers selected"));
    let name = t.names().into_iter().find(|n| n.starts_with("Add ") && n.ends_with(" to a room")).expect("a button to add them all");
    let at = { use egui_kittest::kittest::Queryable; t.h.get_by_label(&name).rect() };
    assert!(at.min.y > 0.0 && at.max.y < 900.0 && at.max.x < 1440.0, "the button is inside the window: {at:?}");
    t.click(&name);
    let n: usize = name.split(' ').nth(1).unwrap().parse().unwrap();
    t.click(&if n == 1 { "Add to Kitchen".into() } else { format!("Add {n} to Kitchen") });
    assert!(n >= 1 && t.calls("drivers", "add_device").len() == n);
}
#[test]
fn a_file_nobody_uses_is_taken_off_and_can_be_put_back() {
    let mut t = with(tape().on("drivers", "controller_files", |_| Ok(held())).on("drivers", "uninstall", |a| Ok(json!({ "file": a["file"], "removed": true, "kept_version": "3", "kept_sha": "0123456789abcdef" }))));
    t.click("Not used (1)");
    assert!(t.sees("Garden Fan") && !t.sees("Power Amplifier"), "Control4's own files are left out until they are asked for");
    t.click("Garden Fan");
    t.click("Remove from the Controller...");
    assert!(!t.asked("drivers", "uninstall"), "it asks first");
    assert!(t.sees("Remove garden_fan.c4z from the controller? No device uses it. A copy is kept on this computer, so it can be put back."));
    t.click("Remove");
    assert_eq!(t.calls("drivers", "uninstall"), [json!({ "file": "garden_fan.c4z", "confirm": true })]);
    assert!(t.sees("garden_fan.c4z was removed from the controller. A copy is kept on this computer."));
    undo(&mut t);
    assert_eq!(t.calls("drivers", "install"), [json!({ "file": "garden_fan.c4z", "sha": "0123456789abcdef" })]);
    // Control4's own can be looked at, never taken off.
    t.click("Show Control4's own too");
    assert!(t.sees("Power Amplifier"), "{:?}", t.names());
    t.click("Power Amplifier");
    t.click("Remove from the Controller...");
    assert_eq!(t.calls("drivers", "uninstall").len(), 1);
}
#[test]
fn several_files_are_removed_with_one_question() {
    let two = || { let mut h = held(); let mut f = h["files"][0].clone(); f["file"] = json!("garden_light.c4z"); f["name"] = json!("Garden Light"); h["files"].as_array_mut().unwrap().push(f); h["can_remove"] = json!(2); h };
    let mut t = with(tape().on("drivers", "controller_files", move |_| Ok(two())).on("drivers", "uninstall", |a| Ok(json!({ "file": a["file"], "removed": true, "kept_version": "3", "kept_sha": "0123456789abcdef" }))));
    t.click("Not used (2)");
    t.click("Garden Fan");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    assert!(t.sees("Remove them from the controller with the button above the list."), "{:?}", t.names());
    t.click("Remove 2 from the Controller...");
    assert!(t.sees("Remove 2 driver files from the controller: garden_fan.c4z, garden_light.c4z? No device uses them. A copy of each is kept on this computer, so they can be put back."), "{:?}", t.names());
    t.click("Remove");
    t.settle();
    assert_eq!(t.calls("drivers", "uninstall").len(), 2);
    assert!(t.sees("Remove from the Controller...") && !t.sees("2 drivers selected"), "nothing is selected any more: {:?}", t.names());
}
#[test]
fn a_device_added_without_its_address_is_not_new_any_more() {
    let found = json!({ "count": 1, "note": null, "devices": [{ "type": "example:fan", "host": "porch-01", "uuid": "example:fan-porch-01", "model": "Porch Fan", "proxy": "fan", "driver": "porch_fan.c4z", "seen_by": "controller", "item": null, "same_driver": [] }] });
    // The project has it afterwards, as the controller says.
    let added = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a, b) = (added.clone(), added.clone());
    let mut t = with(tape().on("drivers", "discovered", move |_| Ok(found.clone()))
        .on("drivers", "in_project", move |_| Ok(json!({ "driver_count": 1, "item_count": 1, "rooms": [{ "id": 31, "name": "Kitchen" }], "drivers": [{ "file": "porch_fan.c4z", "name": "Porch Fan", "controller_version": "1", "local_version": "1", "used_by": if a.load(std::sync::atomic::Ordering::SeqCst) { json!([{ "id": 510, "name": "Porch Fan", "kind": "device", "room": "Kitchen" }]) } else { json!([]) } }] })))
        .on("drivers", "add_device", move |x| { b.store(true, std::sync::atomic::Ordering::SeqCst); Ok(json!({ "id": 510, "name": x["name"], "file": x["file"], "room": x["room"], "note": "It is in the project, but it did not get its address." })) }));
    t.world().shared.items = vec![31];
    t.click("Discovered");
    t.click("Porch Fan");
    t.click("Add to Kitchen");
    t.world().ops.refresh("drivers/in_project");
    t.settle();
    t.click("Porch Fan");
    t.click("Add to Kitchen");
    assert_eq!(t.calls("drivers", "add_device").len(), 1, "it is not added twice");
}
#[test]
fn the_pane_says_what_the_controller_holds() {
    let mut t = finding(tape().on("drivers", "controller_files", |_| Ok(held())));
    t.click("Hilltop Blind");
    assert!(t.sees("No device"), "a file the controller holds is not \"none\": {:?}", t.names());
    t.click("Weather Note");
    assert!(t.sees("none"));
}
#[test]
fn the_driver_menu_works_from_every_page() {
    let m = ui_drivers::module();
    let all: Vec<area::Command> = m.areas[0].anywhere();
    let titles: Vec<&str> = all.iter().map(|c| c.title.as_str()).collect();
    for want in ["Create New Driver...", "Copy Existing Driver...", "Edit Existing Driver", "Add or Update Driver or Agent...", "Manage Drivers and Agents", "Add Every Driver in a Folder..."] { assert!(titles.contains(&want), "{want} is missing in {titles:?}") }
    assert!(all.iter().all(|c| c.menu == "Driver" && c.off.is_none()));
    let key = |id: &str| all.iter().find(|c| c.id == id).and_then(|c| c.shortcut);
    assert_eq!(key("drivers.manage"), Some(egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::M)));
    // Ctrl+Shift+D belongs to Tools: it is not printed beside one of ours any more.
    assert!(all.iter().all(|c| c.shortcut != Some(egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::D))));
}
#[test]
fn add_a_folder_is_a_command() {
    let mut t = open();
    run(&mut t, "drivers.import_folder");
    assert!(t.sees("Add Every Driver in a Folder"));
}
#[test]
fn copy_existing_driver_without_a_selection_shows_where_to_pick() {
    let mut t = open();
    t.click("Workshop");
    run(&mut t, "drivers.copy");
    assert!(t.sees("Acme Television") && t.sees("Click the driver you want a copy of."), "the list to pick from is shown");
    // The click on it is enough: the question for its name comes by itself.
    t.click("Porch Lamp");
    t.settle();
    assert!(t.sees("Name of the copy. It becomes a driver of its own, next to the original.") && !t.asked("drivers", "workshop_copy"), "{:?}", t.names());
}
#[test]
fn replacing_a_driver_is_handed_to_system_design() {
    let mut t = open();
    t.right_click("Porch Lamp");
    t.click("Replace the driver of Porch...");
    // The command follows the selection by a few frames: System Design must have drawn with it first.
    t.settle();
    let out = &t.world().sent;
    let at = |m: &area::Msg| out.iter().position(|o| o == m).unwrap_or(usize::MAX);
    assert!(at(&area::Msg::OpenItem { area: "system", id: 80 }) < at(&area::Msg::Run("system.replace".into())), "{out:?}");
    assert!(out.contains(&area::Msg::OpenItem { area: "system", id: 80 }) && out.contains(&area::Msg::Run("system.replace".into())), "{out:?}");
}
#[test]
fn enter_adds_after_the_room_was_chosen() {
    let mut t = find();
    t.double_click("Porch Lamp");
    // The room is not known, so the list of rooms is open already.
    t.click("Kitchen");
    // The cursor is in the name now: typing replaces it, Enter adds.
    t.h.event(egui::Event::Text("Counter Lamp".into()));
    t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 31, "name": "Counter Lamp", "file": "porch_lamp.c4z", "install": true })]);
}
#[test]
fn a_new_driver_starts_with_the_cursor_in_its_name() {
    let mut t = with(tape().on("drivers", "workshop_new", |a| Ok(json!({ "folder": PORCH, "name": a["name"] }))));
    t.click("Workshop");
    t.click("Create New Driver...");
    t.h.event(egui::Event::Text("Garden Fan".into()));
    t.settle();
    // Enter with something missing says what, and the cursor stands there.
    t.key(Key::Enter);
    assert!(t.sees("Type the manufacturer.") && t.calls("drivers", "workshop_new").is_empty(), "{:?}", t.names());
    t.h.event(egui::Event::Text("Example Maker".into()));
    t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("drivers", "workshop_new"), [json!({ "name": "Garden Fan", "maker": "Example Maker", "address": false, "control": "network", "type": "", "model": "" })]);
}
#[test]
fn certified_alone_asks_the_database() {
    let mut t = with(tape().on("drivers", "online_search", |a| Ok(json!({ "total": 1, "from": 0, "results": if a["certified"] == true { json!([{ "file": "seal_tv.c4z", "name": "Seal Television", "version": "5", "certified": true, "proxies": ["tv"] }]) } else { json!([]) } }))));
    t.click("Find a Driver");
    t.click("More filters");
    t.click("Certified");
    t.h.run_steps(40);
    assert!(t.sees("Seal Television"), "{:?}", t.names());
    assert_eq!(t.calls("drivers", "online_search").last().unwrap()["certified"], true);
}
#[test]
fn a_file_the_project_uses_is_offered_to_the_controller_when_it_is_added() {
    // Composer's "Add or Update Driver or Agent": the file goes into the library, and the controller is asked about, not changed by itself.
    let mut t = with(tape().on("drivers", "import", |_| Ok(json!({ "new": 1, "already": 0, "failed": [], "added": [{ "file": "acme_tv.c4z", "version": "12", "sha": tv12() }] }))));
    t.click("Add or Update Driver or Agent...");
    let file = files().join("acme_tv.c4z");
    std::fs::write(&file, "x").unwrap();
    t.fill("Folder or file", &file.to_string_lossy());
    t.settle();
    assert!(t.sees("The file is on this computer now. The controller is not changed yet.") && t.sees("Update it to version 12, from this computer."), "{:?}", t.names());
    assert!(!t.asked("drivers", "install"), "it asks first");
    t.key(Key::Enter);
    assert_eq!(t.calls("drivers", "install"), [json!({ "file": "acme_tv.c4z", "replace": true, "confirm": true, "newest": false, "sha": tv12() })]);
}
#[test]
fn the_cursor_is_in_the_find_box_of_the_tab_that_opens() {
    let mut t = open();
    t.h.event(egui::Event::Text("receiver".into()));
    t.settle();
    assert!(t.sees("Acme Receiver") && !t.sees("Porch Lamp"), "{:?}", t.names());
    t.click("Find a Driver");
    t.h.event(egui::Event::Text("lamp".into()));
    t.h.run_steps(40);
    assert!(t.sees("Bright Lamp") && !t.sees("Acme Television"), "{:?}", t.names());
}
#[test]
fn no_old_word_is_left() {
    // The words of one page are the same everywhere: no old one is left on any tab. The Driver Library is a page of its own.
    let mut t = open();
    let mut all = t.names();
    for tab in ["Find a Driver", "Discovered", "Workshop"] { t.click(tab); all.extend(t.names()) }
    for old in ["library", "Take off", "Pinned", "Not here", "Make it"] { assert!(!all.iter().any(|n| !n.contains("Driver Library") && n.to_lowercase().contains(&old.to_lowercase())), "\"{old}\" is still on screen: {all:?}") }
}
#[test]
fn without_internet_a_search_still_shows_what_is_here_and_says_so_quietly() {
    let mut t = finding(tape().on("drivers", "online_search", |_| Err(AreaError::new(502, "offline", "This computer has no internet right now, so the online driver database cannot be asked."))));
    search(&mut t, "lamp");
    assert!(t.sees("Porch Lamp") && t.sees("Only this computer and the project were searched: no internet."), "{:?}", t.names());
    let n = t.calls("drivers", "online_search").len();
    t.click("Try again");
    t.settle();
    assert!(t.calls("drivers", "online_search").len() > n);
}
#[test]
fn the_choices_stay_folded_when_a_newer_version_is_known() {
    let mut t = open();
    t.click("Acme Receiver");
    t.click("Update Driver...");
    assert!(t.sees("Update to 23") && t.sees("Another version...") && !t.sees("Use a file..."), "{:?}", t.names());
}
#[test]
fn a_file_put_on_the_controller_can_be_taken_back() {
    let mut t = finding(tape().on("drivers", "install", |a| Ok(json!({ "file": a["file"], "result": "copied from this computer", "changed": true, "added": true, "version": "5" }))).on("drivers", "uninstall", |a| Ok(json!({ "file": a["file"], "removed": true }))));
    t.right_click("Disc Player");
    t.click("Put on the controller...");
    assert!(!t.asked("drivers", "install"), "it asks first");
    t.click_nth("Put on the controller", 1);
    let file = t.calls("drivers", "install")[0]["file"].as_str().unwrap().to_string();
    assert!(t.sees(&format!("{file} version 5 is on the controller.")), "{:?}", t.names());
    t.click("Undo");
    t.settle();
    assert_eq!(t.calls("drivers", "uninstall"), [json!({ "file": file, "confirm": true })]);
    assert!(t.sees("The driver file is off the controller again."), "{:?}", t.names());
}
#[test]
fn a_device_is_shown_by_the_number_its_row_has_in_system_design() {
    let mut t = with(tape().on("drivers", "in_project", |_| Ok(json!({ "rooms": [{ "id": 31, "name": "Kitchen" }], "drivers": [{ "file": "porch_fan.c4z", "name": "Porch Fan", "controller_version": "1", "local_version": "1", "used_by": [{ "id": 510, "shown": 511, "name": "Fan", "kind": "device", "room": "Kitchen" }] }] }))));
    t.double_click("Porch Fan");
    assert!(t.world().sent.contains(&area::Msg::OpenItem { area: "system", id: 511 }), "{:?}", t.world().sent);
    t.right_click("Porch Fan");
    t.click("Replace the driver of Fan...");
    t.settle();
    assert_eq!(t.world().sent.iter().filter(|m| **m == area::Msg::OpenItem { area: "system", id: 511 }).count(), 2);
}
#[test]
fn a_folder_with_used_and_broken_files_asks_once_and_names_the_broken_one() {
    let mut t = with(tape().on("drivers", "import", |_| Ok(json!({ "new": 2, "already": 0, "failed": [{ "path": "/x/broken.c4z", "error": "broken.c4z: This is not a valid .c4z file." }], "added": [{ "file": "acme_tv.c4z", "version": "12", "sha": tv12() }, { "file": "new_lamp.c4z", "version": "1", "sha": "00000000000000bb" }] }))));
    t.click("Add or Update Driver or Agent...");
    let file = files().join("acme_tv.c4z");
    std::fs::write(&file, "x").unwrap();
    t.fill("Folder or file", &file.to_string_lossy());
    t.settle();
    assert!(t.sees("2 driver files are on this computer now. The controller is not changed yet.") && t.sees("Acme Television: 9 to 12, 2 devices") && t.sees("broken.c4z could not be read: This is not a valid .c4z file."), "{:?}", t.names());
    t.click("Update 1 Driver");
    assert_eq!(t.calls("drivers", "install").len(), 1);
    assert!(t.sees("1 driver updated."), "{:?}", t.names());
}
#[test]
fn a_discovered_device_without_a_room_asks_for_it_and_keeps_its_address() {
    let found = json!({ "count": 1, "note": null, "devices": [{ "type": "example:fan", "ip": "192.0.2.21", "host": "porch-01", "uuid": "example:fan-porch-01", "model": "Porch Fan", "proxy": "fan", "driver": "porch_fan.c4z", "seen_by": "controller", "item": null, "same_driver": [] }] });
    let mut t = with(tape().on("drivers", "discovered", move |_| Ok(found.clone())));
    t.click("Discovered");
    t.click("Porch Fan");
    t.click("Add...");
    assert!(!t.asked("drivers", "add_device"));
    // The list of rooms is open already.
    t.click("Kitchen");
    t.click_nth("Add to Kitchen", 0);
    if !t.asked("drivers", "add_device") { t.key(Key::Enter) }
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 31, "name": "Porch Fan", "file": "porch_fan.c4z", "install": true, "found": "example:fan-porch-01" })]);
}

// ---- round 4
#[test]
fn an_infrared_driver_is_filled_in_with_a_form() {
    const IR: &str = "0000 006d 0002 0001 0157 00ac 0016 0040 0016 0600";
    let form = json!({ "sha": "one", "type": "Television", "screen": true, "bauds": ["9600"], "video": ["HDMI"], "audio": ["STEREO"], "standard": [[101, "Power On"]], "form": { "control": "ir", "types": ["tv"], "info": { "name": "Porch TV", "manufacturer": "Acme", "model": "", "power": "AlwaysOn", "power_delay": 0, "power_command_delay": 0, "ir": "", "serial": "" }, "codes": [{ "at": null, "id": 101, "name": "Power On", "code": "", "alt": "", "repeat": 1, "delay": 0, "hold": false, "proxy": null }, { "at": null, "id": 102, "name": "Power Off", "code": "", "alt": "", "repeat": 1, "delay": 0, "hold": false, "proxy": null }], "connections": [], "macros": [] } });
    let head = json!({ "folder": PORCH, "name": "Porch TV", "file": "porch_tv.c4i", "version": "1", "codes": "ir", "kind": "c4i" });
    let mut open = head.clone();
    open["files"] = json!([{ "name": "driver.xml", "size": 10, "text": true }]);
    let mut t = with(tape().on("drivers", "workshop_list", move |_| Ok(json!({ "home": "/home/demo", "drivers": [head] }))).on("drivers", "workshop_open", move |_| Ok(open.clone())).on("drivers", "workshop_codes", move |_| Ok(form.clone())).on("drivers", "workshop_read", |_| Ok(json!({ "text": "<devicedata/>", "sha": "one" })))
        .on("drivers", "workshop_codes_save", |_| Ok(json!({ "sha": "two", "was": "one", "before": "a", "after": "b", "name": "driver.xml" }))));
    t.click("Workshop");
    t.click("Porch TV");
    assert!(t.sees("Device Info") && t.sees("Input/Output") && t.sees("Macros") && t.sees("Power Off"), "{:?}", t.names());
    // What cannot be sent is not saved, and says why.
    t.fill("Infrared Code (Pronto Hex)", "0000 006D 0002");
    assert!(t.names().iter().any(|n| n.starts_with("Not saved.")), "{:?}", t.names());
    assert!(!t.asked("drivers", "workshop_codes_save"));
    t.fill("Infrared Code (Pronto Hex)", IR);
    // On to the next row without Enter: it is saved all the same.
    t.click("Power Off");
    t.settle();
    let c = t.calls("drivers", "workshop_codes_save");
    assert_eq!((c.len(), c[0]["was"].as_str(), c[0]["codes"][0]["code"].as_str(), c[0]["codes"][1]["code"].as_str()), (1, Some("one"), Some(IR), Some("")), "{c:?}");
}
#[test]
fn certified_without_internet_names_the_filter() {
    let mut t = with(tape().on("drivers", "online_search", |_| Err(AreaError::new(503, "no_internet", "This computer has no internet right now."))));
    t.click("Find a Driver");
    t.click("More filters");
    t.click("Certified");
    t.h.run_steps(40);
    assert!(t.sees("Certified drivers are only known online"), "{:?}", t.names());
    t.click("Clear the filters");
    assert!(t.sees("Acme Receiver"), "{:?}", t.names());
}
#[test]
fn edit_existing_driver_opens_the_selected_one() {
    let mut t = with(tape().on("drivers", "workshop_edit", |a| Ok(json!({ "folder": PORCH, "file": a["file"] }))));
    t.click("Acme Receiver");
    run(&mut t, "drivers.workshop");
    assert_eq!(t.calls("drivers", "workshop_edit"), [json!({ "file": "acme_receiver.c4z" })]);
}
#[test]
fn a_folder_with_one_bad_file_says_what_was_added() {
    let mut t = with(tape().on("drivers", "import", |_| Ok(json!({ "new": 2, "already": 0, "failed": [{ "path": "/x/broken.c4z", "error": "broken.c4z: This is not a valid .c4z file." }], "added": [{ "file": "new_lamp.c4z", "version": "1", "sha": "00000000000000bb" }, { "file": "new_fan.c4z", "version": "1", "sha": "00000000000000cc" }] }))));
    t.click("Add or Update Driver or Agent...");
    let file = files().join("new_lamp.c4z");
    std::fs::write(&file, "x").unwrap();
    t.fill("Folder or file", &file.to_string_lossy());
    t.settle();
    assert!(t.sees("2 driver files are on this computer now. The controller is not changed yet.") && t.sees("Get what could not be read again from where it came."), "{:?}", t.names());
    assert!(!t.names().iter().any(|n| n.contains("Nothing was added")), "{:?}", t.names());
}
#[test]
fn copy_existing_driver_fetches_one_that_only_the_controller_has() {
    let mut t = with(tape().on("drivers", "save_from_controller", |_| Ok(json!({ "saved": 1, "failed": [] }))));
    t.click("Harbor Keypad");
    run(&mut t, "drivers.copy");
    assert_eq!(t.calls("drivers", "save_from_controller"), [json!({ "files": ["harbor_keypad.c4z"] })]);
}
#[test]
fn the_menu_of_several_selected_rows_is_for_all_of_them() {
    let mut t = open();
    t.click("Acme Receiver");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
    t.settle();
    t.right_click("Acme Receiver");
    assert!(t.sees("Update 2 Drivers...") && t.sees("Copy 2 from the controller to this computer") && !t.sees("Edit Driver"), "{:?}", t.names());
    t.click("Update 2 Drivers...");
    assert!(t.sees("Update Drivers"), "{:?}", t.names());
}
#[test]
fn enter_creates_after_the_device_type_was_picked() {
    let made = |a: &area::Value| Ok(json!({ "folder": "/tmp/x", "name": a["name"], "said": a }));
    let mut t = with(tape().on("drivers", "workshop_new", made));
    t.click("Workshop");
    t.click("Create New Driver...");
    t.h.event(egui::Event::Text("Garden Matrix".into()));
    t.settle();
    t.click("Serial");
    t.fill("Who makes the device, or your company", "Example Maker");
    t.click("Choose what it is");
    t.h.event(egui::Event::Text("avswitch".into()));
    t.settle();
    // The first Enter picks the type and nothing more, the second one creates.
    t.key(Key::Enter);
    assert!(t.calls("drivers", "workshop_new").is_empty(), "{:?}", t.calls("drivers", "workshop_new"));
    t.key(Key::Enter);
    let c = t.calls("drivers", "workshop_new");
    assert!(!c.is_empty(), "{:?}", t.names());
    assert_eq!((c.len(), &c[0]["name"], &c[0]["maker"], &c[0]["control"]), (1, &json!("Garden Matrix"), &json!("Example Maker"), &json!("serial")));
    assert_ne!(c[0]["type"], "");
}
#[test]
fn a_file_that_the_devices_do_not_run_yet_is_an_update() {
    // Somebody put version 30 on the controller, and its devices still run the old one.
    let there = |_: &area::Value| Ok(json!({ "count": 1, "can_remove": 0, "files": [{ "file": "acme_receiver.c4z", "name": "Acme Receiver", "version": "30", "kind": "driver", "used": 1, "can_remove": false, "why_not": "in use" }] }));
    let mut t = with(tape().on("drivers", "controller_files", there).on("drivers", "install", |a| Ok(json!({ "file": a["file"], "changed": true, "version": "30", "sha": "00000000000000cc", "kept_version": "21", "kept_sha": "00000000000000aa" }))));
    t.world().outbox.push(area::Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": "acme_receiver.c4z" }) });
    t.settle();
    t.h.run_steps(20);
    assert!(t.sees("Version 30 is on the controller already, but the devices still run version 21. This makes them run version 30."), "{:?}", t.names());
    t.click("Update to 30");
    let c = t.calls("drivers", "install");
    assert_eq!((c.len(), &c[0]["file"], &c[0]["on_controller"]), (1, &json!("acme_receiver.c4z"), &json!(true)));
    // Redo asks for the very file: after Undo another one lies on the controller.
    undo(&mut t);
    let w = t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); t.settle();
    assert_eq!(t.calls("drivers", "install").last(), Some(&json!({ "file": "acme_receiver.c4z", "sha": "00000000000000cc", "replace": true, "confirm": true })));
}
#[test]
fn other_rooms_that_use_a_new_thermostat_are_named() {
    let mut t = with(tape().on("drivers", "add_device", |a| Ok(json!({ "id": 500, "name": a["name"], "file": a["file"], "also_used_for": ["Office", "Attic", "Hall", "Den"] }))));
    t.world().outbox.push(area::Msg::Other { to: "drivers", what: "add", data: json!({ "files": [["porch_lamp.c4z", "Stat"]], "room": 34 }) });
    t.settle();
    assert!(t.names().iter().any(|n| n.contains("Added Stat. The controller uses it for Office, Attic and 2 more rooms too")), "{:?}", t.names());
    // Redo brings the device back, and the rooms are said again.
    assert!(t.sees("Show it"));
    undo(&mut t);
    assert!(!t.sees("Show it"), "the link would lead to a device that is gone");
    t.h.run_steps(80);
    assert!(!t.names().iter().any(|n| n.contains("The controller uses it for")), "{:?}", t.names());
    redo(&mut t);
    assert!(t.names().iter().any(|n| n.contains("Stat is back. The controller uses it for Office, Attic and 2 more rooms too")), "{:?}", t.names());
}

/// Version 30 of the receiver lies on the controller, its devices run 21; this computer has only the versions of `here`.
fn behind(here: &'static [&'static str]) -> Recording {
    let there = |_: &area::Value| Ok(json!({ "count": 1, "can_remove": 0, "files": [{ "file": "acme_receiver.c4z", "name": "Acme Receiver", "version": "30", "kind": "driver", "used": 1, "can_remove": false, "why_not": "in use" }] }));
    let versions: Vec<area::Value> = here.iter().map(|v| json!({ "version": v, "sha": format!("{v:0>16}"), "path": "/x/a.c4z", "added": "2026-12-20" })).collect();
    tape().on("drivers", "controller_files", there)
        .on("drivers", "library", move |_| Ok(json!({ "pins": [], "drivers": if versions.is_empty() { json!([]) } else { json!([{ "source": "file", "file": "acme_receiver.c4z", "name": "Acme Receiver", "version": versions[0]["version"], "versions": versions }]) } })))
        .on("drivers", "install", |a| Ok(json!({ "file": a["file"], "changed": true, "version": "30", "sha": "00000000000000cc", "kept_version": "21", "kept_sha": null })))
}
#[test]
fn an_update_that_cannot_be_undone_says_so_before_and_after() {
    let ask = |t: &mut Bench| { t.world().outbox.push(area::Msg::Other { to: "drivers", what: "ask_update", data: json!({ "file": "acme_receiver.c4z" }) }); t.settle(); t.h.run_steps(20) };
    let mut t = with(behind(&[]));
    ask(&mut t);
    assert!(t.sees("This cannot be undone: version 21 is not on this computer.") && !t.names().iter().any(|n| n.contains("is kept on this computer")), "{:?}", t.names());
    t.click("Update to 30");
    assert!(t.sees("acme_receiver.c4z: version 21 to 30, 1 device. This cannot be undone: version 21 is not on this computer."), "{:?}", t.names());
    assert!(t.world().undo.next_undo().is_none());
    // With the old version on this computer it is promised, and nothing is warned of.
    let mut t = with(behind(&["21"]));
    ask(&mut t);
    assert!(t.names().iter().any(|n| n.ends_with("Version 21 is kept on this computer.")) && !t.names().iter().any(|n| n.starts_with("This cannot be undone")), "{:?}", t.names());
}
#[test]
fn update_all_names_the_one_that_cannot_be_undone() {
    let mut t = with(behind(&[]));
    t.h.run_steps(20);
    let all = t.names().into_iter().find(|n| n.starts_with("Update all ")).expect("several updates");
    t.click(&all);
    assert!(t.sees("Acme Receiver: 21 to 30, 1 device") && t.sees("This cannot be undone: version 21 is not on this computer."), "{:?}", t.names());
    assert!(!t.names().iter().any(|n| n.contains("The versions they have now are kept")), "{:?}", t.names());
}
#[test]
fn a_file_that_waits_on_the_controller_is_counted_and_seen_in_the_row() {
    let mut t = with(behind(&["21"]));
    t.h.run_steps(20);
    let n: usize = t.names().iter().find_map(|n| n.strip_prefix("Updates (")?.strip_suffix(')')?.parse().ok()).expect("a number of updates");
    let said = t.world().shared.notes.get("drivers").cloned();
    assert_eq!(said, Some(if n == 1 { "1 driver update is waiting".to_string() } else { format!("{n} driver updates are waiting") }));
    // The text of the cells is found by the find box: the row shows both numbers.
    t.fill("Find a driver or agent", "30 (runs 21)");
    assert!(t.sees("Acme Receiver") && !t.sees("Acme Television"), "{:?}", t.names());
}
#[test]
fn my_drivers_are_known_before_the_page_is_opened_and_undo_takes_them_off() {
    use std::sync::{Arc, Mutex};
    let pins = Arc::new(Mutex::new(vec!["porch_lamp.c4z".to_string()]));
    let (a, b, c) = (pins.clone(), pins.clone(), pins.clone());
    let mut t = finding(tape().on("drivers", "pins", move |_| Ok(json!({ "pins": *a.lock().unwrap() })))
        .on("drivers", "pin", move |x| { b.lock().unwrap().push(x["file"].as_str().unwrap().into()); Ok(json!({})) })
        .on("drivers", "unpin", move |x| { c.lock().unwrap().retain(|f| *f != x["file"]); Ok(json!({})) }));
    let list = |t: &mut Bench| t.world().settings.get("system.my_drivers").cloned().unwrap_or_default();
    assert_eq!(list(&mut t), json!(["porch_lamp.c4z"]));
    t.right_click("Acme Television");
    t.click("Add to My Drivers");
    assert_eq!(list(&mut t), json!(["porch_lamp.c4z", "acme_tv.c4z"]));
    undo(&mut t);
    assert_eq!((list(&mut t), t.calls("drivers", "unpin")), (json!(["porch_lamp.c4z"]), vec![json!({ "file": "acme_tv.c4z" })]));
    redo(&mut t);
    assert_eq!(list(&mut t), json!(["porch_lamp.c4z", "acme_tv.c4z"]));
}
#[test]
fn auto_update_leads_to_its_own_entry_in_the_scheduler() {
    let mut t = with(tape()
        .on("drivers", "in_project", |_| Ok(json!({ "rooms": [], "drivers": [{ "file": "control4_agent_driverupdate.c4i", "name": "Driver Update", "agent": true, "used_by": [{ "id": 100124, "name": "Driver Update", "kind": "agent" }] }] })))
        .on("drivers", "auto_update", |_| Ok(json!({ "enabled": true }))).on("drivers", "auto_update_list", |_| Ok(json!({ "drivers": [] })))
        .on("agents", "schedule", |_| Ok(json!({ "entries": [{ "name": "Driver Update", "creator_id": 100124, "next": null }] }))));
    run(&mut t, "drivers.auto_update");
    t.click("Change the time in the Scheduler");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "agents", what: "schedule_all", data: json!({}) }), "{:?}", t.world().sent);
}
#[test]
fn enter_answers_the_question_of_auto_update() {
    let mut t = with(tape()
        .on("drivers", "in_project", |_| Ok(json!({ "rooms": [], "drivers": [{ "file": "control4_agent_driverupdate.c4i", "name": "Driver Update", "agent": true, "used_by": [{ "id": 100124, "name": "Driver Update", "kind": "agent" }] }] })))
        .on("drivers", "auto_update", |_| Ok(json!({ "enabled": true }))).on("drivers", "auto_update_list", |_| Ok(json!({ "drivers": [] })))
        .on("drivers", "auto_update_run", |_| Ok(json!({ "changed": [] }))));
    run(&mut t, "drivers.auto_update");
    t.key(Key::Enter);
    assert!(!t.asked("drivers", "auto_update_run"), "nothing was asked yet");
    t.click("Execute");
    assert!(t.sees("Update now") && !t.asked("drivers", "auto_update_run"), "{:?}", t.names());
    t.key(Key::Enter);
    assert_eq!(t.calls("drivers", "auto_update_run").len(), 1);
}
#[test]
fn the_fields_of_device_info_stay_inside_a_small_window() {
    let form = json!({ "sha": "one", "type": "Television", "bauds": ["9600"], "form": { "control": "ir", "types": ["tv"], "info": { "name": "Porch TV", "manufacturer": "Acme", "model": "P1", "power": "AlwaysOn", "power_delay": 0, "power_command_delay": 0, "ir": "", "serial": "" }, "codes": [], "connections": [], "macros": [] } });
    let head = json!({ "folder": PORCH, "name": "Porch TV", "file": "porch_tv.c4i", "version": "1", "codes": "ir", "kind": "c4i" });
    let mut open = head.clone();
    open["files"] = json!([{ "name": "driver.xml", "size": 10, "text": true }]);
    let r = tape().on("drivers", "workshop_list", move |_| Ok(json!({ "home": "/home/demo", "drivers": [head] }))).on("drivers", "workshop_open", move |_| Ok(open.clone())).on("drivers", "workshop_codes", move |_| Ok(form.clone())).on("drivers", "workshop_read", |_| Ok(json!({ "text": "<devicedata/>", "sha": "one" })));
    let mut t = Bench::sized(ui_drivers::module(), r, 800.0, 566.0);
    t.settle();
    t.click("Workshop");
    t.click("Porch TV");
    t.click("Device Info");
    use egui_kittest::kittest::Queryable;
    for name in ["Manufacturer", "Model"] { for n in t.h.query_all_by_label(name) { assert!(n.rect().max.x <= 800.0, "{name} ends at {}", n.rect().max.x) } }
}

// ---------------------------------------------------------------- his list: one thing, wherever it is known

#[test]
fn several_updates_are_one_step_of_undo() {
    let mut t = with(tape().on("drivers", "install", |a| { let n = a["file"].as_str().unwrap().len(); Ok(json!({ "file": a["file"], "result": "downloaded", "changed": true, "version": "23", "kept_version": "21", "sha": format!("new{n}"), "kept_sha": format!("old{n}") })) }));
    t.click("Update all 3...");
    t.click("Update 3 Drivers");
    t.settle();
    t.settle();
    let put: Vec<area::Value> = t.calls("drivers", "install").iter().map(|a| a["file"].clone()).collect();
    assert_eq!(put.len(), 3);
    assert_eq!(t.world().undo.next_undo(), Some("updating 3 drivers"));
    assert!(t.sees("3 drivers updated. Undo takes all of them back together."), "{:?}", t.names());
    t.click("Undo all of them");
    t.settle();
    // The last one that was put there goes back first, and each to exactly the file it had.
    let all = t.calls("drivers", "install");
    let back: Vec<area::Value> = all[3..].iter().map(|a| a["file"].clone()).collect();
    assert_eq!(back, put.iter().rev().cloned().collect::<Vec<_>>());
    assert!(all[3..].iter().all(|a| a["sha"].as_str().unwrap().starts_with("old")), "{all:?}");
    assert_eq!(t.world().undo.next_undo(), None, "nothing of it is left to take back");
}

/// What the network scan and OvrC have, beside the four devices that announced themselves.
fn finders(r: Recording) -> Recording {
    r.on("net", "devices", |_| Ok(json!({ "devices": [
            { "id": "a", "ip": "192.0.2.42", "name": "bright-1.local", "maker": "Bright" }, { "id": "b", "ip": "192.0.2.60", "name": "cam", "maker": "Lookout", "model": "C-3", "kind": "camera", "mark": "" },
            { "id": "c", "ip": "192.0.2.61", "name": "x", "maker": "Watt", "model": "W-8", "kind": "" }, { "id": "d", "ip": "192.0.2.50", "maker": "Harbor", "model": "K-2" }] })))
        .on("ovrc", "house", |_| Ok(json!({ "signed_in": true, "devices": [{ "id": 1, "name": "Porch Light", "address": "192.0.2.42" }, { "id": 2, "name": "Front Door Camera", "brand": "Lookout", "model": "C-3", "address": "192.0.2.60", "kind": "camera" }], "seen": [{ "id": 3, "name": "Rack Power", "brand": "Watt", "model": "P-1", "address": "192.0.2.62" }] })))
        .on("connections", "network", |_| Ok(json!({ "rows": [{ "device_id": 41, "ip": "", "identified": false }, { "device_id": 50, "ip": "192.0.2.50", "identified": true }] })))
}
#[test]
fn what_the_scan_and_ovrc_know_stands_with_what_announced_itself() {
    let mut t = with(finders(tape()));
    t.world().shared.items = vec![31];
    t.click("Discovered");
    assert!(t.sees("All (7)") && t.sees("Announced themselves (4)") && t.sees("Network scan (2)") && t.sees("OvrC (1)"), "{:?}", t.names());
    assert!(t.sees("1 more is in the project already."), "{:?}", t.names());
    assert!(t.sees("B-10 (Porch Light)"), "the name of OvrC is proposed: {:?}", t.names());
    t.click("OvrC (1)");
    assert!(t.sees("P-1 (Rack Power)") && !t.sees("B-10 (Porch Light)"));
    // The controller did not hear this one: its address is told, and the name is OvrC's.
    t.click("Network scan (2)");
    t.double_click("C-3 (Front Door Camera)");
    assert_eq!(t.calls("drivers", "add_device"), [json!({ "room": 31, "name": "Front Door Camera", "file": "", "install": true, "address": "192.0.2.60" })]);
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    let w = t.world();
    w.undo.redo(&ops);
    t.settle();
    assert_eq!(t.calls("drivers", "add_device").last().unwrap()["address"], "192.0.2.60", "Redo gives the address again");
}
#[test]
fn several_found_devices_get_their_names_and_each_its_room() {
    let mut t = with(finders(tape()));
    t.world().shared.items = vec![31];
    t.click("Discovered");
    t.click("B-10 (Porch Light)");
    t.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowDown);
    t.settle();
    t.click("Add 2...");
    assert!(t.sees("Add 2 devices") && !t.asked("drivers", "match_driver"), "{:?}", t.names());
    t.click_nth("Kitchen", 3);
    t.click("Patio");
    t.click("Add 2 to their rooms");
    t.settle();
    let mut got: Vec<(area::Value, area::Value)> = t.calls("drivers", "add_device").iter().map(|a| (a["name"].clone(), a["room"].clone())).collect();
    got.sort_by_key(|g| g.1.as_i64());
    assert_eq!(got, [(json!("Porch Light"), json!(31)), (json!("B-10"), json!(34))]);
}
#[test]
fn a_found_device_can_be_said_to_be_one_that_is_there() {
    let mut t = with(tape().on("drivers", "this_is", |a| Ok(json!({ "id": a["id"], "name": "Television", "address": "192.0.2.41", "undo": [{ "area": "connections", "op": "network_set", "args": { "id": 41, "back": true } }] }))).on("connections", "network_set", |a| Ok(a.clone())));
    t.click("Discovered");
    t.click("Vision 65");
    t.click("This is Television");
    assert_eq!(t.calls("drivers", "this_is"), [json!({ "id": 41, "address": "192.0.2.41" })]);
    assert!(!t.asked("drivers", "add_device"));
    let w = t.world();
    assert_eq!(w.undo.next_undo(), Some("giving Television its address"));
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!(t.calls("connections", "network_set"), [json!({ "id": 41, "back": true })]);
}
#[test]
fn a_found_device_without_a_driver_goes_on_to_the_search() {
    let mut t = with(tape().on("drivers", "match_driver", |_| Ok(json!({ "file": null }))));
    t.world().shared.items = vec![31];
    t.click("Discovered");
    t.double_click("Vision 65");
    t.h.run_steps(20);
    assert_eq!(t.calls("drivers", "online_search").last().unwrap()["q"], "Acme Vision 65", "maker and model are typed in already");
    assert!(t.sees("No driver was found by itself for Acme Vision 65. Pick one here. Its address is 192.0.2.41."), "{:?}", t.names());
}
#[test]
fn an_agent_is_added_from_the_list_with_its_file() {
    let mut t = finding(tape().on("drivers", "controller_files", |_| Ok(held()))
        .on("drivers", "install", |a| Ok(json!({ "file": a["file"], "result": "sent", "changed": true, "added": true, "sha": "cafe", "version": "3" })))
        .on("agents", "agent_add", |a| Ok(json!({ "id": 910, "name": a["name"], "undo": [{ "op": "agent_remove", "args": { "id": 910, "confirm": true } }] })))
        .on("agents", "agent_remove", |a| Ok(a.clone())).on("drivers", "uninstall", |a| Ok(a.clone())));
    t.click("Scene Helper");
    t.click("Add to the project");
    t.settle();
    assert_eq!(t.calls("agents", "agent_add"), [json!({ "name": "Scene Helper", "file": "scenes_agent.c4z" })]);
    assert_eq!(t.calls("drivers", "install")[0]["file"], "scenes_agent.c4z", "the controller had no file of it");
    assert!(t.sees("Scene Helper is in the project."), "{:?}", t.names());
    let w = t.world();
    let ops = w.ops.clone();
    w.undo.undo(&ops);
    t.settle();
    assert_eq!((t.calls("agents", "agent_remove"), t.calls("drivers", "uninstall")), (vec![json!({ "id": 910, "confirm": true })], vec![json!({ "file": "scenes_agent.c4z", "confirm": true })]));
}
#[test]
fn an_agent_the_controller_warns_of_is_asked_about_first() {
    let mut t = finding(tape().on("drivers", "controller_files", |_| Ok(json!({ "count": 1, "files": [{ "file": "scenes_agent.c4z", "version": "3" }] })))
        .on("agents", "agent_add", |a| if a["confirm"] == true { Ok(json!({ "id": 911, "name": "Scene Helper", "undo": [] })) } else { Err(AreaError::conflict("It can stop the controller. Send confirm: true to add it.")) }));
    t.click("Scene Helper");
    t.click("Add to the project");
    t.settle();
    assert!(t.sees("It can stop the controller. Add it?") && t.calls("agents", "agent_add").len() == 1, "{:?}", t.names());
    t.click("Add it");
    t.settle();
    assert_eq!(t.calls("agents", "agent_add").len(), 2);
    assert!(t.world().undo.next_undo().is_none() && t.sees("Scene Helper is in the project. This one cannot be taken back with Undo."), "{:?}", t.names());
}
#[test]
fn auto_update_adds_its_agent_there_and_then() {
    let mut t = with(tape().on("agents", "agent_add", |a| Ok(json!({ "id": 912, "name": a["name"], "undo": [{ "op": "agent_remove", "args": { "id": 912, "confirm": true } }] }))));
    run(&mut t, "drivers.auto_update");
    t.click("Add it now");
    t.settle();
    assert_eq!(t.calls("agents", "agent_add"), [json!({ "name": "Driver Update", "file": "control4_agent_driverupdate.c4i" })]);
    assert_eq!(t.world().undo.next_undo(), Some("adding the Driver Update agent"));
}
#[test]
fn the_side_opens_with_a_driver_and_closes_again() {
    let mut t = open();
    assert!(!t.sees("Versions") && !t.sees("Select a driver"), "{:?}", t.names());
    t.click("Acme Television");
    assert!(t.sees("Versions"));
    t.click("Close this side");
    assert!(!t.sees("Versions") && t.sees("Acme Television"));
}
#[test]
fn updates_stand_first_and_the_rest_by_kind() {
    let t = open();
    let names = t.names();
    let at = |n: &str| names.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} is missing"));
    // Three have an update; behind them the rest is in the order of its kinds.
    assert!(["Acme Receiver", "Acme Television", "Nordic Thermostat"].iter().all(|u| ["Notes (agent)", "Harbor Keypad", "Porch Lamp"].iter().all(|o| at(u) < at(o))), "{names:?}");
    assert!(at("Notes (agent)") < at("Harbor Keypad") && at("Harbor Keypad") < at("Porch Lamp"), "Agent, Keypad, Light: {names:?}");
}
#[test]
fn why_the_online_versions_are_not_known_is_said() {
    let t = with(tape().on("drivers", "check_online", |_| Err(AreaError::new(502, "offline", "The online driver database did not answer.").with_detail(json!({ "why": "invalid peer certificate: UnknownIssuer" })))));
    assert!(t.sees("Online versions could not be checked: invalid peer certificate: UnknownIssuer."), "{:?}", t.names());
}
#[test]
fn documentation_comes_from_the_controller_and_else_the_guides_of_the_model() {
    let mut t = with(tape().on("system", "driver_doc", |a| Ok(if a["file"] == "nordic_thermostat.c4z" { json!({ "available": true, "kind": "markdown", "content": "# Wiring\n\nUse the red wire." }) } else { json!({ "available": false, "reason": "none" }) }))
        .on("docs", "for_model", |_| Ok(json!({ "guides": [{ "id": "g1", "title": "Keypad Install Guide", "link": "https://example.com/g1", "why": "The model stands in it" }], "more": [] })))
        .on("drivers", "library", |_| Ok(json!({ "roots": [], "drivers": [] }))));
    t.click("Nordic Thermostat");
    t.click("Documentation");
    t.settle();
    assert!(t.names().iter().any(|n| n.contains("Use the red wire")) && !t.asked("docs", "for_model"), "{:?}", t.names());
    t.click("Harbor Keypad");
    t.click("Documentation");
    t.settle();
    t.click("Keypad Install Guide");
    assert!(t.world().sent.contains(&area::Msg::Other { to: "docs", what: "open", data: json!({ "id": "g1", "title": "Keypad Install Guide", "link": "https://example.com/g1" }) }), "{:?}", t.world().sent);
}
#[test]
fn what_is_in_a_driver_fetches_its_file_once_by_itself() {
    let mut t = with(tape().on("drivers", "library", |_| Ok(json!({ "roots": [], "drivers": [] }))).on("drivers", "save_from_controller", |_| Ok(json!({ "saved": [], "failed": [{ "error": "no" }], "left": [] }))));
    t.click("Harbor Keypad");
    assert!(!t.asked("drivers", "save_from_controller"), "looking at it asks for nothing");
    t.click("What is in it");
    t.settle();
    t.settle();
    assert_eq!(t.calls("drivers", "save_from_controller"), [json!({ "files": ["harbor_keypad.c4z"] })], "one that fails is not asked for over and over");
    t.click("Copy it from the controller");
    assert_eq!(t.calls("drivers", "save_from_controller").len(), 2);
}

// ---------------------------------------------------------------- the Driver Library

fn library(r: Recording) -> Recording {
    r.on("drivers", "shelf", |_| Ok(json!({ "folder": "/data/drivers", "usual": false, "exists": true, "known": 4, "here": 1, "newer": 1, "bytes": 2_000_000, "about": 1_000_000, "left": 2, "listed_at": 1_797_984_000, "results": [
            { "sha": "aa", "file": "blind_one.c4z", "name": "Blind One", "manufacturer": "Hilltop", "model": "H1", "proxy": "blind", "version": "4", "state": "here", "size": 2_000_000, "modified": "2026-05-01" },
            { "sha": "bb", "file": "fan_two.c4z", "name": "Fan Two", "manufacturer": "Garden", "model": "F2", "proxy": "fan", "version": "7", "state": "missing", "modified": "2026-06-01" },
            { "sha": "cc", "file": "tv_three.c4z", "name": "TV Three", "manufacturer": "Acme", "model": "T3", "proxy": "tv", "version": "9", "state": "newer", "modified": "2025-06-01" },
            { "sha": "dd", "file": "tv_four.c4z", "name": "TV Four", "manufacturer": "Acme", "model": "T4", "proxy": "tv", "version": "1", "state": "missing", "modified": "2025-07-01" }] })))
        .on("drivers", "shelf_get", |_| Ok(json!({ "id": 3, "what": "get", "state": "running" })))
        .on("drivers", "shelf_work", |_| Ok(json!({ "id": 0, "state": "idle" })))
}
#[test]
fn the_driver_library_shows_all_and_downloads_one_some_or_all() {
    let mut t = with(library(tape()).on("drivers", "shelf_work", |_| Ok(json!({ "id": 3, "what": "get", "state": "done", "done": 2, "total": 2, "failed": [] }))));
    t.click("Driver Library");
    assert!(t.sees("Blind One") && t.sees("TV Four") && t.sees("1 of 4 are on this computer (2.0 MB). Folder: /data/drivers"), "{:?}", t.names());
    t.fill("Name, model, manufacturer or file", "acme");
    assert!(!t.sees("Fan Two") && t.sees("TV Three"));
    // With something typed only what is shown is meant, and the question says how much it is.
    t.click("Download all 2 shown...");
    assert!(!t.asked("drivers", "shelf_get") && t.names().iter().any(|n| n.starts_with("Download 2 drivers into /data/drivers? That is about 2.0 MB")), "{:?}", t.names());
    t.key(Key::Escape);
    t.fill("Name, model, manufacturer or file", "fan");
    t.click("Fan Two");
    t.click("Download");
    assert_eq!(t.calls("drivers", "shelf_get"), [json!({ "shas": ["bb"] })]);
    t.settle();
    assert!(t.sees("2 drivers downloaded."), "{:?}", t.names());
    t.click("Go on with 2");
    assert_eq!(t.calls("drivers", "shelf_get")[1], json!({ "go_on": true }));
}
#[test]
fn a_download_shows_how_far_it_is_and_can_be_stopped() {
    let mut t = with(library(tape()).on("drivers", "shelf_work", |_| Ok(json!({ "id": 3, "what": "get", "state": "running", "now": "fan_two.c4z", "done": 1, "total": 3, "bytes": 500_000, "seconds": 5.0 }))).on("drivers", "shelf_stop", |_| Ok(json!({ "stopping": true }))));
    t.click("Driver Library");
    assert!(t.names().iter().any(|n| n.starts_with("Downloading: fan_two.c4z (500 KB so far)")) && t.names().iter().any(|n| n.starts_with("1 of 3")), "{:?}", t.names());
    t.click("Stop");
    assert!(t.asked("drivers", "shelf_stop"));
}
#[test]
fn drivers_are_removed_from_this_computer_after_a_question() {
    let mut t = with(library(tape()).on("drivers", "shelf_remove", |_| Ok(json!({ "removed": 1, "bytes": 2_000_000, "failed": [] }))));
    t.click("Driver Library");
    t.click("Blind One");
    t.click("Remove from this computer...");
    assert!(!t.asked("drivers", "shelf_remove"));
    t.click("Remove");
    t.settle();
    assert_eq!(t.calls("drivers", "shelf_remove"), [json!({ "shas": ["aa"], "confirm": true })]);
    assert!(t.sees("1 driver removed from this computer, 2.0 MB free."), "{:?}", t.names());
}
#[test]
fn another_folder_for_the_library_is_a_step_of_undo() {
    let dir = files().join("a library");
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = with(library(tape()).on("drivers", "shelf_folder", |a| Ok(json!({ "folder": a["path"], "undo": [{ "op": "shelf_folder", "args": { "path": "/data/drivers" } }] }))));
    t.click("Driver Library");
    t.click("Choose the folder...");
    let q = kit::files::asked().into_iter().next();
    match q { Some(q) => { q.answer(Some(vec![dir.clone()])); t.settle(); } None => { t.key(Key::Escape); t.click("Use the usual folder") } }
    t.settle();
    assert_eq!(t.calls("drivers", "shelf_folder").len(), 1);
    assert_eq!(t.world().undo.next_undo(), Some("choosing the folder of the Driver Library"));
}

// ---------------------------------------------------------------- the AI of the Workshop

fn talk(state: &str, folder: Option<&str>, extra: area::Value) -> area::Value {
    let mut v = json!({ "id": 7, "state": state, "ai": "Claude", "steps": [], "said": "", "seconds": 2.0, "talk": [], "folder": folder, "changed": { "when": "", "made": false, "files": [] } });
    for (k, x) in extra.as_object().unwrap() { v[k] = x.clone() }
    v
}
fn signed_in(r: Recording) -> Recording { r.on("ai", "list", |_| Ok(json!({ "ready": true, "says": "" }))) }
#[test]
fn a_wish_becomes_a_driver_that_is_open_and_tried_in_a_test_room() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering::Relaxed}};
    let n = Arc::new(AtomicUsize::new(0));
    let at = n.clone();
    let mut t = with(signed_in(tape()).on("drivers", "workshop_ai", move |_| Ok(match at.load(Relaxed) {
            0 => json!({ "id": 0, "state": "idle", "talk": [], "steps": [] }),
            1 => talk("running", None, json!({ "talk": [{ "who": "person", "text": "I want to make a Spotify driver" }], "steps": [{ "text": "Looks at the rooms" }] })),
            2 => talk("done", None, json!({ "talk": [{ "who": "person", "text": "I want to make a Spotify driver" }, { "who": "ai", "text": "1. Which rooms play it?" }] })),
            _ => talk("done", Some(PORCH), json!({ "id": 8, "changed": { "when": "20261224-1", "made": false, "files": ["driver.lua"] }, "talk": [{ "who": "ai", "text": "It works on this computer. Press Try It on the Controller." }], "steps": [{ "text": "Checked: no mistakes" }] })) }))
        .on("drivers", "workshop_ai_ask", |a| Ok(talk("running", None, json!({ "id": if a["more"] == true { 8 } else { 7 } }))))
        .on("drivers", "workshop_ai_back", |a| Ok(json!({ "folder": a["folder"] })))
        .on("drivers", "workshop_place", |_| Ok(json!({ "id": 700, "name": "Porch Lamp", "file": "porch_lamp.c4z", "version": "5", "again": false, "undo": [{ "op": "workshop_unplace", "args": { "id": 700, "room": 701 } }] }))));
    t.click("Workshop");
    t.fill("What should the driver do?", "I want to make a Spotify driver");
    n.store(1, Relaxed);
    t.click("Start");
    assert_eq!(t.calls("drivers", "workshop_ai_ask"), [json!({ "text": "I want to make a Spotify driver", "files": [], "more": false })]);
    t.settle();
    assert!(t.sees("Looks at the rooms") && t.sees("Stop"), "every step is seen: {:?}", t.names());
    // It asks what it has to know, and the answer goes on with the same talk.
    n.store(2, Relaxed);
    t.wait_for("1. Which rooms play it?");
    t.fill("What should the driver do?", "All of them");
    n.store(3, Relaxed);
    t.click("Send");
    assert_eq!(t.calls("drivers", "workshop_ai_ask")[1]["more"], true);
    // What it made is open by itself.
    t.wait_for("Try It on the Controller...");
    assert!(t.sees("Checked: no mistakes") && t.sees("driver.lua"), "{:?}", t.names());
    t.click("Take Its Change Back");
    assert_eq!(t.calls("drivers", "workshop_ai_back"), [json!({ "folder": PORCH, "when": "20261224-1" })]);
    assert!(t.world().undo.next_undo().is_some() && t.sees("Bring Its Change Again"));
}
#[test]
fn it_goes_on_the_controller_only_after_a_yes_and_then_its_log_is_read() {
    let mut t = with(signed_in(tape()).on("drivers", "workshop_ai", |_| Ok(json!({ "id": 0, "state": "idle" })))
        .on("drivers", "in_project", |_| Ok(json!({ "rooms": [{ "id": 31, "name": "Kitchen", "path": "" }], "drivers": [] })))
        .on("drivers", "workshop_ai_ask", |a| Ok(talk("running", Some(PORCH), json!({ "device": a["device"] }))))
        .on("drivers", "workshop_unplace", |a| Ok(a.clone()))
        .on("drivers", "workshop_place", |_| Ok(json!({ "id": 700, "name": "Porch Lamp", "file": "porch_lamp.c4z", "version": "5", "again": false, "undo": [{ "op": "workshop_unplace", "args": { "id": 700, "room": 701 } }] }))));
    t.click("Workshop");
    t.click("Porch Lamp");
    t.click("Try It on the Controller...");
    t.settle();
    assert!(t.sees("In a test room") && !t.asked("drivers", "workshop_place"), "{:?}", t.names());
    t.click("Put It on the Controller");
    t.settle();
    assert_eq!(t.calls("drivers", "workshop_place"), [json!({ "folder": PORCH, "confirm": true })], "the test room is what is offered");
    assert_eq!(t.world().undo.next_undo(), Some("trying Porch Lamp on the controller"));
    // The driver gets a moment to start; then the AI reads what it printed.
    t.h.run_steps(60);
    let asked = t.calls("drivers", "workshop_ai_ask");
    assert_eq!((asked.len(), &asked[0]["device"], &asked[0]["folder"]), (1, &json!(700), &json!(PORCH)), "{asked:?}");
}
#[test]
fn without_an_ai_the_workshop_says_where_to_get_one_and_the_other_ways_work() {
    let mut t = with(tape().on("ai", "list", |_| Ok(json!({ "ready": false, "says": "Claude is on this computer but not signed in." }))).on("drivers", "workshop_ai", |_| Ok(json!({ "id": 0, "state": "idle" }))));
    t.click("Workshop");
    assert!(t.sees("Claude is on this computer but not signed in."), "{:?}", t.names());
    t.click("Choose and sign in an AI");
    assert!(t.world().sent.contains(&area::Msg::Run("shell.sign_ins".into())), "{:?}", t.world().sent);
    t.click("Begin one yourself...");
    assert!(t.sees("Create New Driver") && t.sees("Control Method"));
}
#[test]
fn everything_of_the_workshop_and_the_library_is_inside_a_small_window() {
    use egui_kittest::kittest::{NodeT, Queryable};
    for (w, h) in [(1440.0, 900.0), (1000.0, 640.0), (1180.0, 700.0)] {
        let mut t = Bench::sized(ui_drivers::module(), library(signed_in(tape())).on("drivers", "workshop_ai", |_| Ok(json!({ "id": 0, "state": "idle" }))), w, h);
        t.settle();
        let inside = |t: &Bench, l: &[&str]| for n in l {
            let r = t.h.get_all_by_label(n).last().unwrap_or_else(|| panic!("{n} is missing at {w}")).rect();
            assert!(r.min.x >= 0.0 && r.max.x <= w + 0.5 && r.max.y <= h + 0.5 && r.width() > 8.0, "{n} at {w} x {h}: {r:?}");
        };
        t.click("Workshop");
        inside(&t, &["What should the driver do?", "Start", "Begin one yourself...", "Copy one there is...", "Open a folder..."]);
        t.click("Porch Lamp");
        if !t.sees("Try It on the Controller...") { t.click("Show the AI") }
        inside(&t, &["What should the driver do?", "Start", "Try It on the Controller..."]);
        t.click("Driver Library");
        inside(&t, &["Name, model, manufacturer or file", "Manufacturer", "Download", "Download all...", "Go on with 2", "Remove from this computer..."]);
        t.click("Discovered");
        inside(&t, &["Add...", "Look from this computer too", "Refresh"]);
        let _ = t.h.root().accesskit_node();
    }
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_drivers::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.settle();
    let cut = t.cut_anywhere(&[&[], &["Manage Drivers and Agents", "Acme Receiver"], &["Find a Driver"], &["Workshop", "Porch Lamp"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
/// A driver file copied into the folder by hand is in the list as soon as another tab is opened.
#[test]
fn another_tab_asks_for_the_files_again() {
    let mut t = open();
    let before = t.calls("drivers", "library").len();
    t.settle();
    assert_eq!(t.calls("drivers", "library").len(), before, "not all the time");
    t.click("Find a Driver");
    assert_eq!(t.calls("drivers", "library").len(), before + 1);
    t.settle();
    t.click("Manage Drivers and Agents");
    assert_eq!(t.calls("drivers", "library").len(), before + 2);
}
