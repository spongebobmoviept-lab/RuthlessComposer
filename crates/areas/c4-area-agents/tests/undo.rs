//! What was deleted in an agent comes back with an undo, against the stand-in house of `c4-ctx/tests/house`: the scripts,
//! the buttons and the room menus that were about it are again about the new one.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, op_set, AreaError, Program, Run, Value};
use house::{differs, Bench, House, Line, ANNOUNCE, BUTTONS, LIGHTING, MACROS, MEDIA, PUSH, TIMERS};

struct Lab { b: Bench, p: Program }
impl Lab {
    fn new() -> Lab { let b = Bench::new(House::new()); let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_agents), op_set!(c4_area_programming)]); Lab { b, p } }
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
