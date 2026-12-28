//! Both screens, worked like a person does, on a small made-up project (`session.json`).
use area::record::Recording;
use area::testing::Bench;
use area::{Action, AreaError, EventRef, Msg, ScriptPos, StepKind, json};
use egui::Key;

fn undoable() -> area::Value { json!({ "undo": [{ "area": "find", "op": "restore", "args": { "scripts": [] } }], "redo": [] }) }
fn tape() -> Recording {
    Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("programming", "preview", |a| {
            let a = &a["action"];
            match a["key"].as_str().unwrap() {
                "light.set" => Ok(json!({ "text": format!("Set Kitchen->Island Pendants to {} %", a["values"]["percent"]) })),
                "dw:Set Look" if a["values"]["Look"].is_null() => Err(AreaError::bad_request("Pick a look first.")),
                "dw:ON" => Ok(json!({ "text": "Turn on the Kitchen->Island Pendants" })),
                k => Ok(json!({ "text": format!("{k} {}", a["values"]) })),
            }
        })
        .on("find", "macro_step", |_| Ok(undoable())).on("find", "swap", |_| { let mut v = undoable(); v["from"] = json!("A"); v["to"] = json!("B"); v["scripts_changed"] = json!(2); Ok(v) })
        .on("find", "copy_events", |a| if a["dry_run"] == json!(true) {
            Ok(json!({ "from": "Kitchen->Counter Keypad", "to": ["Guest->Keypad"], "ready": 2, "left": 0, "rows": [
                { "kind": "event", "ok": true, "text": "Top button", "device": 99, "event": 5001, "note": "" },
                { "kind": "event", "ok": true, "text": "Bottom button", "device": 99, "event": 5002, "note": "" }] }))
        } else { let mut v = undoable(); v["scripts_changed"] = json!(1); Ok(v) })
        .on("find", "restore", |_| { let mut v = undoable(); v["changed"] = json!(1); Ok(v) })
        .on("find", "macro_rename", |_| Ok(undoable())).on("find", "macro_delete", |_| Ok(undoable()))
        .on("agents", "variable_add", |_| Ok(json!({}))).on("agents", "variable_rename", |_| Ok(json!({}))).on("agents", "variable_remove", |_| Ok(json!({})))
}
/// A double click as fast as a hand does it: a frame of the test bench lasts a quarter of a second,
/// so the time between two clicks is counted more kindly.
fn twice(t: &mut Bench, name: &str) {
    use egui_kittest::kittest::Queryable;
    let pos = t.h.get_all_by_label(name).next().unwrap_or_else(|| panic!("nothing is called \"{name}\"")).rect().center();
    t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.6);
    t.h.hover_at(pos);
    for pressed in [true, false, true, false] { t.h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }) }
    t.settle();
}
fn event() -> EventRef { EventRef { device: 13, event: 5001, variable: None, title: "When Kitchen->Counter Keypad button 1 is pushed".into() } }
/// The pane as wide as it is beside a script.
fn pane(open: bool) -> Bench {
    let mut t = Bench::sized(ui_actions::module(), tape(), 420.0, 1300.0);
    if open { t.world().shared.event = Some(event()); t.world().shared.position = ScriptPos { parent: 4, before: 9 } }
    t.settle();
    t.fill("Find a device, room or variable", "island");
    t.click("Island Pendants");
    t
}
fn find() -> Bench { let mut t = Bench::sized(ui_actions::module(), tape(), 1200.0, 1000.0); t.world().show = 1; t.settle(); t }
fn inserted(t: &mut Bench) -> Vec<Action> { t.world().sent.iter().filter_map(|m| if let Msg::Insert(a) = m { Some(a.clone()) } else { None }).collect() }

#[test]
fn a_double_click_adds_a_command() {
    let mut t = pane(true);
    twice(&mut t, "Turn on the Island Pendants");
    let a = &inserted(&mut t)[0];
    assert_eq!((a.device, a.key.as_str(), a.sentence.as_str()), (12, "dw:ON", "Turn on the Kitchen->Island Pendants"));
}
#[test]
fn the_keyboard_is_enough() {
    let mut t = pane(true);
    t.fill("Find a device, room or variable", "guest");
    t.click("Commands");
    t.fill("Find a device, room or variable", "island");
    t.fill("Find an action", "off");
    t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Enter);
    t.settle();
    // The shortcut belongs to the program around the pane; here the button does it.
    t.click("Add to Script");
    assert_eq!(inserted(&mut t).last().unwrap().key, "dw:OFF");
}
#[test]
fn values_go_into_the_step_and_are_remembered() {
    let mut t = pane(true);
    t.click("Set brightness");
    t.fill("Brightness level", "35");
    assert!(t.sees("Line: Set Kitchen->Island Pendants to 35 %"));
    t.click("Add to Script");
    assert_eq!(inserted(&mut t)[0].values, json!({ "percent": 35 }));
    t.click("Turn on the Island Pendants");
    t.click("Set brightness");
    assert!(t.sees("Line: Set Kitchen->Island Pendants to 35 %"));
}
#[test]
fn without_an_open_event_nothing_is_added_and_it_says_why() {
    let mut t = pane(false);
    t.click("Turn on the Island Pendants");
    assert!(t.sees("Pick an event at the left first."));
    t.click("Add to Script");
    twice(&mut t, "Turn on the Island Pendants");
    assert!(inserted(&mut t).is_empty());
}
#[test]
fn a_condition_is_an_if_or_a_loop() {
    let mut t = pane(true);
    t.click("Conditionals");
    twice(&mut t, "Is on");
    t.click("Loops");
    twice(&mut t, "Is on");
    let a = inserted(&mut t);
    assert_eq!((a[0].kind, a[0].looped, a[1].kind, a[1].looped), (StepKind::If, false, StepKind::While, true));
}
#[test]
fn the_driver_is_asked_for_its_list() {
    let mut t = pane(true);
    t.click("Set a look");
    assert!(t.sees("Pick a look first."));
    t.click("Add to Script");
    assert!(inserted(&mut t).is_empty());
    t.click("Look");
    t.click("Movie");
    t.click("Add to Script");
    assert_eq!(inserted(&mut t)[0].values, json!({ "Look": "Movie" }));
}
#[test]
fn an_action_can_be_dragged_and_an_impossible_one_cannot() {
    let mut t = pane(true);
    let hold = |t: &mut Bench, name: &str| {
        use egui_kittest::kittest::Queryable;
        let at = t.h.get_all_by_label(name).next().unwrap().rect().center();
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        t.h.hover_at(at); t.h.event(button(true)); t.h.step();
        for d in 1..6 { t.h.hover_at(at + egui::vec2(4.0 * d as f32, 0.0)); t.h.step() }
        let held = kit::drag::held(&t.h.ctx).map(|h| (h.kind, h.data::<Action>().cloned()));
        t.h.event(button(false)); t.settle();
        held
    };
    let (kind, a) = hold(&mut t, "Turn on the Island Pendants").expect("it is held");
    assert_eq!((kind, a.unwrap().key.as_str()), ("action", "dw:ON"));
    assert!(hold(&mut t, "Set a preset").is_none());
    t.click("Set brightness");
    assert_eq!(hold(&mut t, "Line: Set Kitchen->Island Pendants to 100 %").unwrap().1.unwrap().sentence, "Set Kitchen->Island Pendants to 100 %");
}
#[test]
fn a_step_of_the_script_is_changed_here() {
    let mut t = pane(true);
    let a = Action { device: 12, key: "light.level".into(), values: json!({ "percent": 80 }), kind: StepKind::If, ..Default::default() };
    t.world().outbox.push(Msg::EditStep { event: event(), step: 4, action: a });
    t.settle();
    t.fill("Level", "60");
    t.click("Save Line");
    let sent = t.world().sent.last().cloned();
    let Some(Msg::ReplaceStep { step, action, .. }) = sent else { panic!("{sent:?}") };
    assert_eq!((step, action.values, action.looped), (4, json!({ "percent": 60 }), false));
    assert!(t.sees("Add to Script"), "and then it adds again");
}
#[test]
fn a_macro_step_goes_where_the_script_says() {
    let mut t = pane(true);
    t.fill("Find a device, room or variable", "macros");
    t.click("Macros");
    t.click("Execute Macro");
    // Which one is never decided by the program.
    assert!(t.sees("Select a macro first."));
    t.click("Add to Script");
    assert!(t.calls("find", "macro_step").is_empty());
    t.click("Select a macro");
    t.click("Goodnight");
    t.click("Add to Script");
    assert_eq!(t.calls("find", "macro_step"), [json!({ "device": 13, "event": 5001, "macro": 1, "parent": 4, "before": 9 })]);
    assert!(t.world().undo.next_undo().is_some());
}
#[test]
fn a_macro_of_the_macros_agent_is_an_action_like_any_other() {
    let run = |a: &area::Value| Ok(json!({ "id": a["id"], "name": "Macros", "flow": [], "actions": [{ "key": "macro.run", "label": "Execute Macro", "group": "Commands", "kind": "command", "device": a["id"],
        "fields": [{ "name": "id", "label": "Which", "type": "list", "default": 1, "options": [{ "value": 1, "label": "Goodnight" }, { "value": 2, "label": "Dinner" }] }] }] }));
    let mut t = Bench::sized(ui_actions::module(), tape().on("programming", "actions", run), 420.0, 1300.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.fill("Find a device, room or variable", "macros");
    t.click("Macros");
    t.click("Execute Macro");
    assert!(t.sees("Line: macro.run {\"id\":1}"), "the sentence of the program, with the first macro in it");
    t.click("Add to Script");
    let a = &inserted(&mut t)[0];
    assert_eq!((a.key.as_str(), &a.values), ("macro.run", &json!({ "id": 1 })));
    assert!(t.calls("find", "macro_step").is_empty());
}
/// The Timers agent with two timers and a room's remote commands, as the controller's side sends them.
fn timers() -> Recording {
    tape().on("programming", "actions", |a| Ok(json!({ "id": a["id"], "name": "Timer", "flow": [], "actions": [
        { "key": "timer.StartTimer", "label": "Start Timer", "group": "Commands", "kind": "command", "device": a["id"], "fields": [{ "name": "timer", "label": "Select Timer", "type": "list", "pick": "timer", "options": [{ "value": 1, "label": "Garage" }, { "value": 2, "label": "Fan Off" }] }] },
        { "key": "room.send", "label": "Commands (volume, channel, menu ...)", "group": "Commands", "kind": "command", "device": a["id"], "fields": [{ "name": "command", "label": "Command", "type": "list", "default": "ON", "options": [{ "value": "ON", "label": "On" }, { "value": "UP", "label": "Volume Up (pulse)" }] }] },
        { "key": "media", "label": "Select Media", "group": "Commands", "kind": "command", "device": a["id"], "fields": [], "disabled": "There is no media in this project yet.", "why": "no media yet", "go": "media" },
        { "key": "timer.is", "label": "Timer is ...", "group": "Conditionals", "kind": "conditional", "device": a["id"], "fields": [] }] })))
}
fn timer_pane() -> Bench {
    let mut t = Bench::sized(ui_actions::module(), timers().on("agents", "timer_add", |_| Ok(json!({ "id": 2, "agent_id": 12 }))), 420.0, 1300.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.fill("Find a device, room or variable", "island");
    t.click("Island Pendants");
    t
}
#[test]
fn no_timer_is_picked_for_the_dealer() {
    let mut t = timer_pane();
    twice(&mut t, "Start Timer");
    assert!(inserted(&mut t).is_empty(), "the double click asks which one");
    t.click("Fan Off");
    t.click("Add to Script");
    assert_eq!(inserted(&mut t)[0].values, json!({ "timer": 2 }));
}
#[test]
fn the_search_reads_the_dropdowns_and_the_other_tabs() {
    let mut t = timer_pane();
    t.fill("Find an action", "volume up");
    twice(&mut t, "Commands: Volume Up (pulse)");
    assert_eq!(inserted(&mut t)[0].values, json!({ "command": "UP" }));
    t.fill("Find an action", "is ...");
    assert!(t.sees("Look in: Conditionals (1)") && !t.names().iter().any(|n| n.starts_with("Line: ")), "what the search hides is not picked any more");
    t.click("Look in: Conditionals (1)");
    twice(&mut t, "Timer is ...");
    assert_eq!(inserted(&mut t)[1].kind, StepKind::If);
    assert!(t.sees("Start Timer"), "after a conditional the commands are there again");
}
#[test]
fn a_grey_row_says_why_and_where_to_go() {
    let mut t = timer_pane();
    t.click("Select Media");
    assert!(t.sees("There is no media in this project yet."));
    t.click("Go to Media");
    assert!(matches!(t.world().sent.last(), Some(Msg::Show("media"))));
}
#[test]
fn the_room_of_the_event_stands_open() {
    let mut t = Bench::sized(ui_actions::module(), tape(), 420.0, 1300.0);
    t.settle();
    assert!(!t.sees("Island Pendants"), "{:?}", t.names());
    t.world().shared.event = Some(event());
    t.settle();
    assert!(t.sees("Island Pendants"));
}
#[test]
fn a_timer_is_made_with_its_time() {
    let mut t = timer_pane();
    t.world().outbox.push(Msg::Run("actions.timer".into()));
    t.settle();
    t.fill("Name", "Fan Off");
    assert_eq!(t.calls("agents", "timer_add"), [json!({ "name": "Fan Off", "interval_ms": 600_000, "repeating": false })]);
}
/// "turn off the pendants after five minutes": the timer is filled in, this script restarts it, and it does the rest.
#[test]
fn a_later_action_becomes_a_timer() {
    let mut r = tape();
    r = r.on("agents", "timer_add", |_| Ok(json!({ "id": 7, "agent_id": 100120 }))).on("programming", "add_step", |_| Ok(json!({ "lines": [1], "mark": "b" })));
    let mut t = Bench::sized(ui_actions::module(), r, 420.0, 1300.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.world().outbox.push(Msg::Other { to: "actions", what: "timer", data: json!({ "ms": 300_000, "name": "Pendants Off", "text": "Turn off the Kitchen->Island Pendants", "action": { "device": 12, "key": "dw:OFF", "values": {} } }) });
    t.settle();
    assert!(t.sees("Turn off the Kitchen->Island Pendants"), "{:?}", t.names());
    t.key(Key::Enter);
    for _ in 0..8 { std::thread::sleep(std::time::Duration::from_millis(10)); t.settle() }
    assert_eq!(t.calls("agents", "timer_add"), [json!({ "name": "Pendants Off", "interval_ms": 300_000, "repeating": false })]);
    let a = inserted(&mut t);
    assert_eq!((a.len(), a[0].key.as_str(), &a[0].values), (1, "timer.RestartTimer", &json!({ "timer": "7" })));
    let l = t.calls("programming", "add_step");
    assert_eq!((l.len(), &l[0]["device"], &l[0]["event"], &l[0]["action"]["key"]), (1, &json!(100120), &json!(100_007), &json!("dw:OFF")));
}
/// The rows that can get one more say so at their end, without a right click.
#[test]
fn the_row_of_the_variables_has_a_plus() {
    let mut t = pane(false);
    t.click("Clear search");
    assert!(t.sees("Add Variable..."), "{:?}", t.names());
    t.click("Add Variable...");
    t.fill("Name", "Guests Here");
    t.key(Key::Enter);
    assert_eq!(t.calls("agents", "variable_add").len(), 1, "{:?}", t.names());
}
#[test]
fn every_change_is_kept_by_itself() { let mut t = pane(false); assert!(t.asked("find", "history_note")); }

#[test]
fn search_opens_the_step() {
    let mut t = find();
    t.fill("Words in any order: a device, a command, a sentence", "pendants on");
    twice(&mut t, "Turn on the Kitchen->Island Pendants");
    assert!(matches!(t.world().sent.last(), Some(Msg::OpenScript { event, step: Some(3) }) if event.event == 5001));
    twice(&mut t, "Kitchen->Island Pendants");
    assert!(t.sees("Without Kitchen->Island Pendants you lose: 1 script that runs on its events, 1 line in a script, 1 connection, 1 lighting scene."));
}
#[test]
fn mistakes_stand_in_tools_only() {
    let mut t = find();
    assert!(!t.sees("Validate Programming"));
    t.world().outbox.push(Msg::Run("find.problems".into()));
    t.settle();
    assert!(t.world().sent.contains(&Msg::Run("tools.check".into())));
    t.click("Look for mistakes");
    assert_eq!(t.world().sent.iter().filter(|m| **m == Msg::Run("tools.check".into())).count(), 2);
}
#[test]
fn what_was_found_stays_selected_on_the_other_tabs() {
    let mut t = find();
    t.fill("Words in any order: a device, a command, a sentence", "pendants on");
    t.click("Kitchen->Island Pendants");
    t.click("Where Used");
    assert!(t.sees("Without Kitchen->Island Pendants you lose: 1 script that runs on its events, 1 line in a script, 1 connection, 1 lighting scene."), "{:?}", t.names());
    t.click("Replace and Copy");
    assert!(!t.sees("Pick the old device") && t.sees("Pick the new device"), "{:?}", t.names());
}
#[test]
fn a_swap_shows_what_it_does_and_asks() {
    let mut t = find();
    t.click("Replace and Copy");
    t.click("Pick the old device");
    t.click("Island Pendants");
    t.click("Pick the new device");
    t.click("Sconces");
    // Everything goes over unless only a part of it is wanted.
    t.click("Only some of it");
    assert!(t.sees("Stays as it is (1)") && t.sees("The new one has no connection point like it."));
    t.click("Replace Device...");
    assert!(!t.asked("find", "swap"));
    t.click("Replace");
    assert_eq!(t.calls("find", "swap"), [json!({ "from": 12, "to": 22, "steps": true, "events": true, "connections": true, "scenes": true, "confirm": true })]);
    assert!(t.world().undo.next_undo().is_some());
}
#[test]
fn copy_programming_can_leave_a_button_out() {
    let mut t = find();
    t.click("Replace and Copy");
    t.click("Copy Programming To");
    t.click("Pick the device that has the scripts");
    t.click("Island Pendants");
    t.click("Pick Devices to Copy To");
    t.click("Sconces");
    assert!(t.sees("Top button") && t.sees("Bottom button"), "{:?}", t.names());
    // Switch off one button; only the other one is copied.
    t.click("Bottom button");
    t.click("Copy Programming To...");
    t.click("Copy");
    let run: Vec<_> = t.calls("find", "copy_events").into_iter().filter(|a| a["confirm"] == json!(true)).collect();
    assert_eq!(run.len(), 1, "one real copy, args {run:?}");
    assert_eq!(run[0]["events"], json!([5001]), "only the button left on");
    assert!(t.world().undo.next_undo().is_some());
}
#[test]
fn an_old_version_comes_back() {
    let mut t = find();
    t.click("Script Changes");
    t.click("When Kitchen->Counter Keypad button 1 is pushed");
    assert!(t.sees("+ delay 5 seconds"));
    t.click("Restore the One Before...");
    t.click("Restore");
    assert_eq!(t.calls("find", "restore"), [json!({ "scripts": [{ "device": 13, "event": 5001, "version": "aa" }] })]);
}
#[test]
fn lists_rename_and_say_what_is_lost() {
    let mut t = find();
    t.click("Unused");
    t.click("Only what nothing uses");
    t.click("Guest Count");
    t.click("Rename...");
    t.h.event(egui::Event::Text("Guests".into()));
    t.key(Key::Enter);
    assert_eq!(t.calls("agents", "variable_rename"), [json!({ "variable_id": 31, "name": "Guests" })]);
    t.click("Macros");
    t.click("Goodnight");
    t.click("Delete...");
    assert!(t.sees("Delete \"Goodnight\"? Its own 3 lines are lost. The controller also takes out 2 lines that use it."));
    t.click("Delete");
    assert_eq!(t.calls("find", "macro_delete"), [json!({ "id": 1, "confirm": true })]);
}
#[test]
fn a_new_variable_has_a_type() {
    let mut t = find();
    t.click("Unused");
    t.click("Add...");
    t.fill("Name of the variable", "Pool Open");
    assert_eq!(t.calls("agents", "variable_add"), [json!({ "name": "Pool Open", "type": 4, "value": "0" })]);
}
/// The fields open under the row while the hand is still clicking: the second click has to land on the same row, and
/// after it the row and everything it needs is on the screen.
#[test]
fn a_double_click_on_the_last_row_adds_it() {
    use egui_kittest::kittest::Queryable;
    let field = |n: &str| json!({ "name": n, "label": format!("Field {n}"), "type": "int", "min": 0, "max": 100, "default": 5 });
    let rows: Vec<_> = (1..=9).map(|i| json!({ "key": format!("k{i}"), "label": format!("Row {i}"), "group": "Commands", "kind": "command", "device": 12, "fields": [field("a"), field("b"), field("c")] })).collect();
    let mut t = Bench::sized(ui_actions::module(), tape().on("programming", "actions", move |a| Ok(json!({ "id": a["id"], "name": "X", "flow": [], "actions": rows }))), 420.0, 800.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.fill("Find a device, room or variable", "island");
    t.click("Island Pendants");
    let at = |t: &Bench, name: &str| t.h.get_all_by_label(name).next().unwrap_or_else(|| panic!("no {name}")).rect();
    let last = (1..=9).rev().find(|i| t.sees(&format!("Row {i}")) && at(&t, &format!("Row {i}")).bottom() < at(&t, "Add to Script").top() - 6.0).unwrap();
    let pos = at(&t, &format!("Row {last}")).center();
    t.h.hover_at(pos);
    t.h.step();
    // One frame for each click: the form is drawn between them.
    for _ in 0..2 {
        for pressed in [true, false] { t.h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }) }
        t.h.step();
    }
    t.settle();
    assert_eq!(inserted(&mut t).iter().map(|a| a.key.clone()).collect::<Vec<_>>(), [format!("k{last}")]);
    let row = at(&t, &format!("Row {last}"));
    assert!(row.top() > at(&t, "Find an action").bottom() && at(&t, "Field c").bottom() <= at(&t, "Add to Script").top(), "the row and its fields are on the screen: {row:?}");
}

/// What was just made is said in the pane itself, with its links, and goes when it is taken back.
#[test]
fn news_stand_under_the_tree() {
    let mut t = Bench::sized(ui_actions::module(), tape().on("agents", "variable_add", |_| Ok(json!({ "variable_id": 7 }))), 420.0, 800.0);
    t.world().shared.event = Some(event());
    t.settle();
    let add = |t: &mut Bench| { t.world().outbox.push(Msg::Run("actions.variable".into())); t.settle(); t.fill("Name", "Guests"); t.key(Key::Enter); t.settle(); t.settle() };
    add(&mut t);
    assert!(t.sees("Added variable Guests") && t.sees("Undo"), "{:?}", t.names());
    t.click("Undo");
    t.settle();
    assert!(!t.sees("Added variable Guests"), "{:?}", t.names());
}

/// Type into a field of a window without Enter, which would press its main button.
fn write(t: &mut Bench, name: &str, text: &str) { t.click(name); t.h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A); t.h.step(); t.h.event(egui::Event::Text(text.into())); t.settle() }
/// Everything of the old device goes over, as System Design's own Replace does it, and like devices come first.
#[test]
fn a_replacement_takes_all_of_it() {
    let rec = tape().on("system", "same_kind", |_| Ok(json!({ "id": 12, "kind": "light_v2", "items": [{ "id": 22, "name": "Sconces", "room": "Guest", "same_driver": true }] })))
        .on("system", "replace_plan", |_| Ok(json!({ "ready": 1, "left": 0, "rows": [{ "ok": true, "kind": "group", "text": "Load group Kitchen", "note": "" }], "settings": { "set": ["Click Rate Up"], "left": [] }, "network": { "can_take": true, "address": "000fff0000112233" } })))
        .on("system", "replace", |_| Ok(json!({ "summary": "Sconces took the place of Island Pendants", "undo": [{ "area": "system", "op": "take_back", "args": {} }], "redo": [] })));
    let mut t = Bench::sized(ui_actions::module(), rec, 1200.0, 1000.0);
    t.world().show = 1;
    t.settle();
    t.click("Replace and Copy");
    t.click("Pick the old device");
    t.click("Island Pendants");
    t.click("Pick the new device");
    let at = |t: &Bench, n: &str| t.names().iter().rposition(|x| x == n);
    assert!(at(&t, "Sconces") < at(&t, "Counter Keypad"), "the same kind stands first: {:?}", t.names());
    t.click("Sconces");
    assert!(t.sees("Load group Kitchen") && t.sees("Settings it takes over (1)") && t.sees("Click Rate Up"), "{:?}", t.names());
    t.click("Its settings");
    assert_eq!(t.calls("system", "replace_plan").last().unwrap()["settings"], json!(false));
    t.click("Its settings");
    t.click("Its network address 000fff0000112233");
    t.click("Replace Device...");
    assert!(!t.asked("system", "replace"));
    t.click("Replace");
    assert_eq!(t.calls("system", "replace"), [json!({ "id": 12, "with": 22, "settings": true, "name": true, "room": true, "address": true, "confirm": true })]);
    assert!(!t.asked("find", "swap") && t.world().undo.next_undo().is_some());
}
/// The lines that go along are said before the question, not behind "look at Where Used first".
#[test]
fn deleting_a_variable_names_its_lines() {
    let rec = tape().on("find", "uses", |_| Ok(json!({ "scripts": [
        { "device": 13, "event": 5001, "title": "When button 1 is pushed", "how": "acts on it", "step": 3, "text": "Set Guest Count to 2", "kind": "command" },
        { "device": 100001, "event": 31, "title": "When Guest Count changes", "how": "event", "step": null, "text": null }] })));
    let mut t = Bench::sized(ui_actions::module(), rec, 420.0, 1300.0);
    t.settle();
    t.fill("Find a device, room or variable", "guest count");
    t.right_click("Guest Count");
    t.click("Delete...");
    assert!(t.sees("The controller also takes out this line, with what stands inside it:") && t.sees("Set Guest Count to 2"), "{:?}", t.names());
    assert!(t.sees("Its own script, which runs when it changes, is lost too."));
    assert!(!t.asked("agents", "variable_remove"));
    t.click("Delete");
    assert_eq!(t.calls("agents", "variable_remove"), [json!({ "variable_id": 31 })]);
}
#[test]
fn a_boolean_is_picked_and_a_timer_asks_how_long() {
    let rec = tape().on("agents", "variable_set", |_| Ok(json!({}))).on("agents", "timer_add", |_| Ok(json!({ "id": 9 })))
        .on("find", "lists", |_| Ok(json!({ "variables": [{ "device": 100001, "id": 30, "name": "Vacation", "type": 4, "value": "0", "uses": 0, "steps": 0 }], "timers": [], "macros": [], "scenes": [], "schedules": [], "pushes": [{ "id": 5, "name": "Door open", "uses": 0, "steps": 0 }], "emails": [], "announcements": [], "push_agent": 41, "unknown": [] })));
    let mut t = Bench::sized(ui_actions::module(), rec, 1200.0, 1000.0);
    t.world().show = 1;
    t.settle();
    t.click("Unused");
    t.right_click("Vacation");
    t.click("Set value...");
    t.click("Set");
    assert_eq!(t.calls("agents", "variable_set"), [json!({ "variable_id": 30, "value": "1" })], "the other one than now is picked already");
    t.click("Timers");
    t.click("Add...");
    write(&mut t, "Name", "Fan Off");
    assert!(t.sees("Interval") && t.sees("Repeating"));
    t.click("Add");
    assert_eq!(t.calls("agents", "timer_add"), [json!({ "name": "Fan Off", "interval_ms": 600_000, "repeating": false })]);
    assert!(t.world().undo.next_undo().is_some());
    // Messages were not in the list at all.
    t.click("Push Notifications");
    t.click("Door open");
    t.click("Open in Agents");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "agents", id: 41 })));
}
/// An announcement made here plays at once: it has a sound and begins in the room of the event.
#[test]
fn a_new_announcement_has_a_sound_and_a_room() {
    let rec = tape().on("agents", "announcement_files", |_| Ok(json!({ "files": [{ "name": "bell.mp3", "kind": "sound" }, { "name": "door.png", "kind": "picture" }] })))
        .on("agents", "announcements", |_| Ok(json!({ "announcements": [], "rooms": [{ "id": 10, "name": "Kitchen", "sound": true }], "screens": [] }))).on("agents", "announcement_save", |_| Ok(json!({ "id": 3 })));
    let mut t = Bench::sized(ui_actions::module(), rec, 420.0, 1300.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.world().outbox.push(Msg::Run("actions.announcement".into()));
    t.settle();
    write(&mut t, "Name", "Door bell");
    assert!(t.sees("Without a sound and without a text it does nothing yet."), "{:?}", t.names());
    t.click("Pick a sound");
    t.click("bell.mp3");
    t.click("Add");
    let a = t.calls("agents", "announcement_save")[0].clone();
    assert_eq!((&a["sound"], &a["name"]), (&json!("bell.mp3"), &json!("Door bell")));
    assert!(a["rooms"].as_array().is_some_and(|r| r.len() == 1), "the room of the open event: {a}");
}
#[test]
fn a_new_email_takes_an_address_that_is_known() {
    let rec = tape().on("agents", "users", |_| Ok(json!({ "users": [{ "username": "pat", "name": "Pat", "email": "pat@example.com" }] }))).on("agents", "messages", |_| Ok(json!({ "messages": [] })))
        .on("ovrc", "house", |_| Ok(json!({}))).on("agents", "message_save", |_| Ok(json!({ "id": 3 })));
    let mut t = Bench::sized(ui_actions::module(), rec, 420.0, 1300.0);
    t.settle();
    t.world().outbox.push(Msg::Run("actions.email".into()));
    t.settle();
    write(&mut t, "Name", "Late");
    t.click("Add a known address");
    t.click("pat@example.com");
    t.click("Add");
    assert_eq!(t.calls("agents", "message_save")[0]["to"], json!("pat@example.com"));
}
/// "Use a timer instead": the window comes filled in, and once the timer is there the lines behind the Delay go to it.
#[test]
fn a_timer_takes_the_lines_behind_a_delay() {
    let rec = tape().on("agents", "timer_add", |_| Ok(json!({ "id": 9, "agent_id": 70 })))
        .on("programming", "delay_to_timer", |a| Ok(json!({ "steps": [], "undo": [{ "area": "programming", "op": "restore", "args": {} }], "redo": [{ "area": "programming", "op": "delay_to_timer", "args": a }] })));
    let mut t = Bench::sized(ui_actions::module(), rec, 420.0, 1300.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.world().outbox.push(Msg::Other { to: "actions", what: "timer", data: json!({ "ms": 300_000, "name": "After Away changes", "text": "1 line that stand after the Delay now.", "action": { "move": { "device": 100_001, "event": 324, "step": 3, "expect": "x" } } }) });
    t.settle();
    assert!(!t.asked("agents", "timer_add"));
    t.click("Add");
    t.settle();
    assert_eq!(t.calls("agents", "timer_add"), [json!({ "name": "After Away changes", "interval_ms": 300_000, "repeating": false })]);
    assert_eq!(t.calls("programming", "delay_to_timer"), [json!({ "device": 100_001, "event": 324, "step": 3, "expect": "x", "timer": 9 })]);
    assert!(!t.asked("programming", "add_step"));
    assert_eq!(t.world().undo.next_undo(), Some("use a timer instead of the Delay"));
}
/// Email > Write an email: the address of a user is picked, not typed from memory.
#[test]
fn an_email_goes_to_an_address_that_is_known() {
    let act = |key: &str, label: &str, fields: area::Value| json!({ "key": key, "label": label, "group": "Messages", "kind": "command", "device": 12, "fields": fields });
    let rec = tape().on("programming", "actions", move |_| Ok(json!({ "id": 12, "name": "Email", "actions": [act("email.write", "Write an email", json!([{ "name": "to", "label": "To", "type": "text" }])), act("sched.night", "Night time", json!([]))] })))
        .on("agents", "users", |_| Ok(json!({ "users": [{ "name": "Pat", "email": "pat@example.com" }] })))
        .on("agents", "sun", |_| Ok(json!({ "sunrise": { "hour": 7, "min": 12 }, "sunset": { "hour": 17, "min": 14 } })));
    let mut t = Bench::sized(ui_actions::module(), rec, 420.0, 1300.0);
    t.world().shared.event = Some(event());
    t.settle();
    t.fill("Find a device, room or variable", "island");
    t.click("Island Pendants");
    t.click("Night time");
    assert!(t.names().iter().any(|n| n.starts_with("Night is from sunset to sunrise, today until 7:12 AM")), "{:?}", t.names());
    t.click("Write an email");
    t.click("Add a known address");
    t.click_nth("pat@example.com", 0);
    t.settle();
    t.click("Add to Script");
    assert_eq!(inserted(&mut t).last().unwrap().values["to"], "pat@example.com");
}

/// In the smallest window that is looked after everything with a name is whole.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = find();
    t.h.set_size(area::testing::SMALL.into());
    t.settle();
    let cut = t.cut_anywhere(&[&[]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
