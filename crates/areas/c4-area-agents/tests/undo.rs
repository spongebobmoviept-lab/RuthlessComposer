//! What was deleted in an agent comes back with an undo, against the stand-in house of `c4-ctx/tests/house`: the scripts,
//! the buttons and the room menus that were about it are again about the new one.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, op_set, AreaError, Program, Run, Value};
use house::{differs, Bench, House, Line, ANNOUNCE, BUTTONS, INTERCOM, LIGHTING, MACROS, MEDIA, PUSH, SCHEDULER, SERVICES, TIMERS, WAKEUP};

struct Lab { b: Bench, p: Program }
impl Lab {
    fn new() -> Lab { let b = Bench::new(House::new()); let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_agents), op_set!(c4_area_programming)]); Lab { b, p } }
    /// With the agents that a new project does not have.
    fn full() -> Lab { let b = Bench::new(House::new().with_more_agents()); let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_agents), op_set!(c4_area_programming)]); Lab { b, p } }
    fn left(&self) -> (usize, usize) { let t = self.b.ctx.undo().titles(99); (t.0.len(), t.1.len()) }
    async fn run(&self, op: &str, args: Value) -> Result<Value, AreaError> { Box::pin(self.p.run("agents", op, args, Run::ai(0))).await }
    async fn ok(&self, op: &str, args: Value) -> Value { self.run(op, args).await.unwrap_or_else(|e| panic!("{op}: {}", e.message)) }
    async fn step(&self, undo: bool) -> Value { Box::pin(self.p.undo(undo, Run::ai(0))).await.unwrap_or_else(|e| panic!("undo {undo}: {}", e.message)) }
    fn house<T>(&self, f: impl FnOnce(&mut House) -> T) -> T { f(&mut self.b.house.lock().unwrap()) }
    /// Delete it, take that back, do it again, take it back again: each time everything is there, with nothing doubled.
    async fn there_and_back(&self, op: &str, args: Value) -> Value {
        let was = self.b.whole();
        let said = self.ok(op, args).await;
        let gone = self.b.whole();
        assert_ne!(gone, was, "{op} took nothing");
        for round in 0..2 {
            let v = self.step(true).await;
            assert_eq!(differs(&was, &self.b.whole()), [""; 0], "{op} undone, round {round}: {v}");
            assert_eq!(v["not_back"], json!([]), "{op}, round {round}: it says something is missing that is there");
            self.step(false).await;
            assert_eq!(differs(&gone, &self.b.whole()), [""; 0], "{op} done again, round {round}");
        }
        self.step(true).await;
        assert_eq!(differs(&was, &self.b.whole()), [""; 0], "{op}");
        said
    }
}
/// Three scenes with lights, the middle one on two buttons, in a script, in the menu of a room and the toggle of another.
async fn scenes(l: &Lab) {
    for name in ["Hall", "Movie", "Dinner"] { l.ok("scene_add", json!({ "name": name })).await; }
    l.ok("scene_members_add", json!({ "scene_id": 1, "device_ids": [41, 43] })).await;
    l.ok("scene_element_set", json!({ "scene_id": 1, "device_id": 41, "element": 0, "field": "level", "value": 35 })).await;
    l.ok("scene_set", json!({ "scene_id": 1, "field": "hold_rate_up", "value": 7000 })).await;
    l.house(|h| {
        h.scenes[2].values.insert("toggle_id".into(), "1".into());
        for (button, slot) in [(300, 4), (301, 6)] { h.links.push((31, button, LIGHTING, slot, "BUTTON_LINK".into())) }
        h.script(31, 1, vec![Line::cmd(41, "ON", &[]), Line { kind: 2, steps: vec![Line::about(LIGHTING, "ACTIVATE_SCENE", "SCENE_ID", 1), Line::cmd(43, "OFF", &[])], ..Line::about(LIGHTING, "SCENE_ACTIVE", "SCENE_ID", 0) }, Line { off: true, ..Line::about(LIGHTING, "ACTIVATE_SCENE", "SCENE_ID", 1) }]);
        h.script(LIGHTING, 6, vec![Line::cmd(43, "SET_LEVEL", &[("LEVEL", "20")])]);
        h.menus = vec![(10, vec![2, 1], vec![0]), (11, vec![0], vec![1, 2])];
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_scene_comes_back_with_everything_about_it() {
    let l = Lab::new();
    scenes(&l).await;
    let said = l.there_and_back("scene_delete", json!({ "scene_id": 1 })).await;
    let took = said["took"].to_string();
    assert!(took.contains("Button 1") || took.contains("Keypad"), "the answer names what goes with it: {said}");
}
/// While it was gone another one took its number: it comes back under a new one, and everything follows.
#[tokio::test(flavor = "multi_thread")]
async fn a_scene_comes_back_under_another_number() {
    let l = Lab::new();
    scenes(&l).await;
    let was = l.b.whole();
    l.ok("scene_rename", json!({ "scene_id": 1, "name": "Cinema" })).await;
    let mine = l.ok("scene_delete", json!({ "scene_id": 1 })).await["undo"][0].clone();
    // The number is taken by somebody else, and stays so.
    l.house(|h| h.scenes.push(House::new_scene("Guest", 1)));
    let v = l.step(true).await;
    assert_eq!((&v["not_back"], &mine["op"]), (&json!([]), &json!("entry_back")));
    l.step(true).await;
    l.house(|h| { assert!(h.scenes.iter().any(|s| s.id == 3 && s.values["name"] == "Movie"), "{:?}", h.scenes); h.scenes.retain(|s| s.values["name"] != "Guest"); for m in &mut h.menus { m.1.retain(|s| *s != 1); m.2.retain(|s| *s != 1) } });
    assert_eq!(differs(&was, &l.b.whole()), [""; 0]);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_timer_comes_back_with_the_scripts_that_use_it() {
    let l = Lab::new();
    for name in ["Porch", "Bath Fan", "Heater"] { l.ok("timer_add", json!({ "name": name, "interval_ms": 90000, "repeating": name == "Bath Fan" })).await; }
    l.house(|h| {
        h.script(TIMERS, 100_002, vec![Line::cmd(43, "OFF", &[])]);
        h.script(41, 1, vec![Line::cmd(43, "ON", &[]), Line::about(TIMERS, "RESTART_TIMER", "id", 2)]);
        h.script(43, 2, vec![Line::about(TIMERS, "STOP_TIMER", "id", 2), Line::about(TIMERS, "STOP_TIMER", "id", 3)]);
    });
    l.there_and_back("timer_delete", json!({ "id": 2 })).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_macro_comes_back_with_its_script_and_the_button_that_runs_it() {
    let l = Lab::new();
    for name in ["Good Morning", "House Asleep"] { l.ok("macro_add", json!({ "name": name })).await; }
    l.house(|h| {
        h.script(MACROS, 1, vec![Line::cmd(41, "ON", &[]), Line::about(MACROS, "EXECUTE_MACRO", "id", 2)]);
        h.script(MACROS, 2, vec![Line::cmd(10, "ROOM_OFF", &[]), Line::cmd(43, "OFF", &[])]);
        h.script(31, 1, vec![Line::about(MACROS, "EXECUTE_MACRO", "id", 2)]);
    });
    l.there_and_back("macro_delete", json!({ "id": 2 })).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn announcements_messages_media_scenes_and_button_screens_come_back() {
    let l = Lab::new();
    let id = |v: &Value| v["id"].clone();
    let a = id(&l.ok("announcement_save", json!({ "name": "Dinner Time", "sound": "chime.mp3", "rooms": [{ "id": 10, "volume": 30 }], "priority": 1 })).await);
    let p = id(&l.ok("message_save", json!({ "kind": "push", "name": "Leak", "subject": "Water", "text": "Water in the bath" })).await);
    let e = id(&l.ok("message_save", json!({ "kind": "email", "name": "Report", "subject": "Week", "text": "All is well", "to": "someone@example.com" })).await);
    let m = id(&l.ok("media_scene_save", json!({ "name": "Party", "one_volume": true, "volume": 25, "rooms": [{ "id": 10, "source": true, "volume": true }, { "id": 11, "source": true }] })).await);
    let s = id(&l.ok("button_screen_add", json!({ "room_id": 10, "name": "Pool", "buttons": ["Jets", "Light"] })).await);
    let n = |v: &Value| v.as_i64().unwrap();
    l.house(|h| {
        h.script(41, 1, vec![Line::about(ANNOUNCE, "execute_announcement", "id", n(&a)), Line::about(PUSH, "SEND", "id", n(&p)), Line::about(MEDIA, "ACTIVATE", "id", n(&m))]);
        h.script(ANNOUNCE, n(&a), vec![Line::cmd(41, "ON", &[])]);
        h.script(MEDIA, n(&m) + 1000, vec![Line::cmd(43, "ON", &[])]);
        h.script(BUTTONS, (100 + n(&s)) * 100 + 1, vec![Line::cmd(41, "TOGGLE", &[])]);
    });
    l.there_and_back("announcement_remove", json!({ "id": a })).await;
    l.there_and_back("message_remove", json!({ "kind": "push", "id": p })).await;
    l.there_and_back("message_remove", json!({ "kind": "email", "id": e })).await;
    l.there_and_back("media_scene_remove", json!({ "id": m })).await;
    l.there_and_back("button_screen_remove", json!({ "room_id": 10, "id": s })).await;
}
/// #8: what is set on a scene is taken back like everything else.
#[tokio::test(flavor = "multi_thread")]
async fn every_setting_of_a_scene_can_be_taken_back() {
    let l = Lab::new();
    scenes(&l).await;
    for (op, args) in [
        ("scene_rename", json!({ "scene_id": 1, "name": "Cinema" })),
        ("scene_set", json!({ "scene_id": 1, "field": "hold_rate_down", "value": 2500 })),
        ("scene_set", json!({ "scene_id": 1, "field": "color", "button": "top", "state": "active", "value": "ff0000" })),
        ("scene_element_set", json!({ "scene_id": 1, "device_id": 41, "element": 0, "field": "level", "value": 80 })),
        ("scene_capture", json!({ "scene_id": 1, "what": "levels" })),
        ("scene_apply", json!({ "scene_id": 1, "device_ids": [41, 43], "set": { "level": 55 } })),
    ] {
        let was = l.b.whole();
        l.ok(op, args.clone()).await;
        let set = l.b.whole();
        assert_ne!(set, was, "{op} {args} changed nothing");
        l.step(true).await;
        assert_eq!(differs(&was, &l.b.whole()), [""; 0], "{op} {args} undone");
        l.step(false).await;
        assert_eq!(differs(&set, &l.b.whole()), [""; 0], "{op} {args} done again");
        l.step(true).await;
    }
}
/// #50: a room goes on naming a deleted scene until it is asked, and an app that reads what it stores would show it.
#[tokio::test(flavor = "multi_thread")]
async fn no_room_goes_on_naming_a_deleted_scene() {
    let l = Lab::new();
    scenes(&l).await;
    l.ok("scene_delete", json!({ "scene_id": 1 })).await;
    let left: Vec<_> = l.house(|h| h.menus.iter().filter(|m| m.1.contains(&1) || m.2.contains(&1)).cloned().collect());
    assert!(left.is_empty(), "{left:?}");
}
/// What does not come back is named: here the controller accepts the script lines and does not keep them.
#[tokio::test(flavor = "multi_thread")]
async fn what_does_not_come_back_is_named() {
    let l = Lab::new();
    scenes(&l).await;
    l.ok("scene_delete", json!({ "scene_id": 1 })).await;
    l.house(|h| h.deaf = vec!["AddCodeItem", "AddBinding"]);
    let v = l.step(true).await;
    let not = v["not_back"].as_array().unwrap();
    assert!(not.len() >= 2, "{v}");
}

// ------------------------------------------------------------------ #70: a change without an undo is never passed over

#[tokio::test(flavor = "multi_thread")]
async fn a_schedule_comes_back_with_its_script() {
    let l = Lab::full();
    l.house(|h| for what in ["Porch On", "Water the Garden", "Good Night"] { h.add_entry(what, 0) });
    l.house(|h| h.script(SCHEDULER, 2, vec![Line::cmd(41, "ON", &[]), Line::cmd(10, "ROOM_OFF", &[])]));
    l.there_and_back("schedule_delete", json!({ "event_id": 2 })).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn a_wake_up_a_service_and_a_daylight_program_come_back() {
    let l = Lab::full();
    let id = |v: &Value| v["id"].clone();
    let w = id(&l.ok("wake_save", json!({ "room_id": 10, "hour": 6, "minute": 20, "days": ["mon", "sat"], "light_id": 41 })).await);
    l.ok("wake_switch", json!({ "id": w, "on": true })).await;
    l.house(|h| h.script(WAKEUP, 1, vec![Line::cmd(41, "ON", &[])]));
    l.there_and_back("wake_remove", json!({ "id": w })).await;

    for name in ["Towels", "Turndown", "Valet"] { l.ok("service_save", json!({ "name": name, "about": "At the desk", "picture": 2 })).await; }
    l.house(|h| h.script(SERVICES, 2, vec![Line::cmd(43, "ON", &[])]));
    l.there_and_back("service_remove", json!({ "id": 2 })).await;
    let order: Vec<String> = l.house(|h| h.records.iter().filter(|r| r.0 == SERVICES).map(|r| r.2.attr("name").unwrap().to_string()).collect());
    assert_eq!(order, ["Towels", "Turndown", "Valet"], "at its place in the menu");

    let steps = json!([{ "time": "07:10", "brightness": 40, "white": 2700 }, { "time": "18:00", "brightness": 80, "white": 4000 }]);
    let d = id(&l.ok("daylight_save", json!({ "name": "Winter", "custom": true, "steps": steps, "devices": [41] })).await);
    let was = l.b.whole();
    l.ok("daylight_remove", json!({ "id": d })).await;
    assert_ne!(l.b.whole(), was);
    let v = l.step(true).await;
    assert_eq!(differs(&was, &l.b.whole()), [""; 0], "{v}");
}
/// Everything that was measured to leave no step: it has one, and that step gives back what was there.
#[tokio::test(flavor = "multi_thread")]
async fn what_left_no_step_can_be_taken_back() {
    let l = Lab::full();
    scenes(&l).await;
    let s = l.ok("button_screen_add", json!({ "room_id": 10, "name": "Pool", "buttons": ["Jets", "Light"] })).await["id"].clone();
    l.ok("server_event", json!({ "name": "Gate" })).await;
    l.house(|h| h.variables = vec![(1, "Steps".into(), 2, "5".into(), "Counts".into())]);
    let mut light = l.ok("scene", json!({ "scene_id": 1 })).await["members"][0].clone();
    light["elements"][0]["level"] = json!(65);
    for (op, args) in [
        ("scene_lights_put", json!({ "scene_id": 1, "lights": [light] })),
        ("variable_rename", json!({ "variable_id": 1, "name": "Paces" })),
        ("variable_set", json!({ "variable_id": 1, "value": "7", "description": "Counts more" })),
        ("scene_rename", json!({ "scene_id": 1, "name": "Cinema" })),
        ("scene_element_set", json!({ "scene_id": 1, "device_id": 41, "element": 0, "field": "level", "value": 80 })),
        ("button_screen_set", json!({ "room_id": 10, "id": s, "name": "Garden", "buttons": ["Jets", "Lamp"] })),
        ("setting_set", json!({ "key": "ui.show_history", "value": true })),
        ("server_event", json!({ "name": "Gate", "new_name": "Garage" })),
        ("backup_set", json!({ "enabled": true })),
    ] {
        let (was, steps) = (l.b.whole(), l.left().0);
        l.ok(op, args.clone()).await;
        assert_ne!(l.b.whole(), was, "{op} did nothing");
        assert_eq!(l.left().0, steps + 1, "{op}");
        let v = l.step(true).await;
        assert_eq!(differs(&was, &l.b.whole()), [""; 0], "{op}: {v}");
        // The same once more changes nothing the second time: neither a step nor a mark.
        l.step(false).await;
        let (now, steps) = (l.b.whole(), l.left());
        if op != "server_event" {
            l.ok(op, args).await;
            assert_eq!((differs(&now, &l.b.whole()), l.left()), (vec![], steps), "{op}: nothing was changed");
        }
        l.step(true).await;
    }
}
/// The days of the backup were empty before, and the controller does not take that back: it is said.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_that_had_no_days_says_what_stays() {
    let l = Lab::full();
    l.ok("backup_set", json!({ "days": ["mon", "thu"], "hour": 3, "minute": 30 })).await;
    let v = l.step(true).await;
    assert!(v["not_back"].to_string().contains("no days before"), "{v}");
}
/// A change that cannot be taken back stands in the list. Undo says so and does nothing, and goes behind it only when it
/// is asked to.
#[tokio::test(flavor = "multi_thread")]
async fn undo_never_passes_quietly_over_what_cannot_be_taken_back() {
    let l = Lab::full();
    l.ok("server_event", json!({ "name": "Gate" })).await;
    let was = l.b.whole();
    l.ok("setting_set", json!({ "key": "ui.show_history", "value": true })).await;
    let v = l.ok("server_event", json!({ "name": "Gate", "remove": true })).await;
    assert!(v["no_undo"].as_str().is_some_and(|w| w.contains("number")), "{v}");
    assert_eq!(l.house(|h| h.records.iter().filter(|r| r.0 == INTERCOM).count()), 0);
    let now = l.b.whole();
    for _ in 0..2 {
        let e = Box::pin(l.p.undo(true, Run::ai(0))).await.unwrap_err();
        assert!(e.code == "cannot_undo" && e.message.contains("cannot be undone"), "{} {}", e.code, e.message);
        assert_eq!((l.b.whole(), l.left().0), (now.clone(), 3));
    }
    let v = Box::pin(l.p.undo_older(Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    let rest = differs(&was, &l.b.whole());
    assert!(rest.len() == 1 && rest[0].contains("Gate"), "only the event is missing: {rest:?} {v}");
    // Running things and exports are no changes.
    let l = Lab::full();
    scenes(&l).await;
    let steps = l.left();
    l.ok("scene_run", json!({ "scene_id": 1, "action": "activate" })).await;
    assert_eq!(l.left(), steps);
}
/// The page of the lighting scenes asks for the color presets in every project.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_without_a_color_agent_has_no_presets_and_no_error() {
    let v = Lab::new().ok("color_presets", json!({})).await;
    assert!(v["agent_id"].is_null() && v["presets"] == json!([]) && v["note"].as_str().unwrap().contains("no Color agent"), "{v:#}");
}
