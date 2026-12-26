//! The touch screen of the Navigator tab, on an invented house (`touch.json`): used the way a person does.
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, LiveEvent, Msg, Value, json};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
use egui_kittest::kittest::Queryable;

const WRITES: &[&str] = &["light", "lights_all", "light_color", "climate", "fan", "shade", "shades_all", "lock", "relay", "alarm", "volume", "mute", "select", "room_off", "play", "restore", "keypad", "menu_set"];
fn tape() -> Recording {
    let mut r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/touch.json")).unwrap();
    for op in WRITES { r = r.on("navigator", op, |_| Ok(json!({ "confirmed": true }))) }
    r = r.on("navigator", "key", |a| Ok(json!({ "sent": a["key"] })));
    for op in ["session_set", "sessions_off", "scene_run", "agent_add"] { r = r.on("agents", op, |_| Ok(json!({ "sent": true }))) }
    r.on("tools", "device_command", |_| Ok(json!({ "ok": true }))).on("navigator", "camera", |_| Ok(json!({ "address": "192.0.2.50" }))).on("net", "camera_picture", |_| Err(AreaError::new(504, "timeout", "The camera does not answer.")))
}
/// Kitchen, Living Room: a room of the tree, with the touch screen in place of the remote.
fn sized(r: Recording, w: f32, h: f32, practice: bool) -> Bench {
    let mut t = Bench::sized(ui_media::module(), r, w, h);
    t.world().show = 1;
    t.settle();
    tree(&mut t, "Living Room");
    t.click("Touchscreen");
    if practice { t.click("Practice") }
    t.settle();
    t
}
fn live(r: Recording) -> Bench { sized(r, 1280.0, 800.0, false) }
fn practice() -> Bench { sized(tape(), 1280.0, 800.0, true) }
fn tree(t: &mut Bench, name: &str) { let at = t.h.get_all_by_label(name).map(|n| n.rect().center()).min_by(|a, b| a.x.total_cmp(&b.x)).unwrap(); button(t, at, true); button(t, at, false); t.settle() }
fn button(t: &mut Bench, at: Pos2, pressed: bool) { t.h.hover_at(at); t.h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }); t.h.step() }
fn on(name: &str) -> String { format!("{name} on the touch screen") }
fn tap(t: &mut Bench, name: &str) { t.click(&on(name)) }
fn has(t: &Bench, name: &str) -> bool { t.sees(&on(name)) }
fn rect(t: &Bench, name: &str) -> Rect { t.h.get_all_by_label(&on(name)).next().unwrap().rect() }
/// Whether a part that can be on stands as on.
fn lit(t: &Bench, name: &str) -> bool { use egui_kittest::kittest::NodeT; t.h.get_all_by_label(&on(name)).next().unwrap().accesskit_node().toggled() == Some(egui::accesskit::Toggled::True) }
fn event(t: &mut Bench, device: i64, variable: i64, value: &str) { t.world().ops.put(LiveEvent { kind: "event".into(), name: "OnVariableChanged".into(), data: json!({ "iddevice": device.to_string(), "idvariable": variable.to_string(), "value": value }) }); t.settle() }
/// Everything that was asked for and is not only a read, by the lists of the areas themselves.
fn written(t: &mut Bench) -> Vec<(String, Value)> {
    let sets = [("navigator", c4_area_navigator::OPS), ("agents", c4_area_agents::OPS), ("media", c4_area_media::OPS), ("system", c4_area_system::OPS)];
    t.world().ops.asked().into_iter().filter(|(a, o, _)| !sets.iter().any(|(area, ops)| area == a && ops.iter().any(|i| i.name == *o && !i.write))).map(|(a, o, v)| (format!("{a}/{o}"), v)).collect()
}
fn wait(ms: u64) { std::thread::sleep(std::time::Duration::from_millis(ms)) }

/// The ways through the pages, from the first page of the Living Room, and a part that stands on each.
const PAGES: &[(&[&str], &str)] = &[
    (&["Change Rooms"], "Theater"), (&["Watch"], "Streaming Box"), (&["Watch", "Channels"], "Movies HD"), (&["Listen"], "Music Service"), (&["Listen", "Stations"], "Classic FM"),
    (&["Now Playing"], "Pause"), (&["Now Playing", "Sessions"], "Rooms of Jazz 88"), (&["Now Playing", "Add rooms"], "Add Dining Room"), (&["Lighting"], "Ceiling Lights"), (&["Lighting", "Scenes"], "Movie Night"),
    (&["Lighting", "Cove Light color"], "White"), (&["Comfort"], "Ceiling Fan"), (&["Comfort", "Main Thermostat"], "Heat to: higher"), (&["Shades"], "Window Shades level"),
    (&["Security"], "House Alarm"), (&["Security", "House Alarm"], "Arm Away"), (&["Security", "Cameras"], "Driveway"), (&["Security", "Locks & Sensors"], "Unlock Front Door"),
    (&["Cameras", "Driveway"], "Picture of Driveway"), (&["Locks & Sensors"], "Close Garage Door"), (&["Custom Buttons"], "Good night"),
];

#[test]
fn every_page_opens_and_leads_back() {
    for practice in [false, true] {
        let mut t = sized(tape().on("navigator", "rooms", { let v = answer("navigator", "rooms"); move |_| Ok({ let mut v = v.clone(); v["rooms"][0]["others"][3]["closed"] = json!(false); v }) }), 1280.0, 800.0, practice);
        for (way, there) in PAGES {
            for name in *way { assert!(has(&t, name), "{way:?}: no {name} in {:?}", t.names()); tap(&mut t, name) }
            assert!(has(&t, there), "{way:?} shows no {there}: {:?}", t.names());
            // One step back each, and it stands on the first page again.
            for _ in *way { if !has(&t, "Back") { break } tap(&mut t, "Back") }
            assert!(has(&t, "Change Rooms") && has(&t, "Lighting") && !has(&t, "Back"), "{way:?} does not lead back: {:?}", t.names());
            // And home in one.
            for name in *way { tap(&mut t, name) }
            tap(&mut t, "Home");
            assert!(has(&t, "Change Rooms"), "{way:?}");
        }
    }
}
fn answer(area: &str, op: &str) -> Value { Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/touch.json")).unwrap().answers.into_iter().find(|a| a.area == area && a.op == op).unwrap().ok.unwrap() }

#[test]
fn practice_asks_for_nothing_that_writes() {
    let mut t = practice();
    let before = t.world().ops.asked().len();
    // One of everything that would move the house.
    for (way, taps) in [
        (&["Lighting"][..], &["Floor Lamp", "All off", "All on", "Porch Lantern"][..]), (&["Lighting", "Scenes"], &["Dinner"]), (&["Lighting", "Cove Light color"], &["Cove Light on and off"]),
        (&["Comfort"], &["Ceiling Fan", "Ceiling Fan faster"]), (&["Comfort", "Main Thermostat"], &["Heat to: higher", "Mode Heat", "Fan On", "Hold Permanent"]),
        (&["Shades"], &["Open Patio Drapes", "Close all", "Stop Window Shades"]), (&["Security", "House Alarm"], &["Code 1", "Code 2", "Arm Away", "Code 3", "Disarm"]),
        (&["Locks & Sensors"], &["Unlock Front Door", "Unlock", "Open Garage Door", "Open", "Turn on Fireplace"]), (&["Cameras", "Driveway"], &[]), (&["Listen", "Stations"], &["Classic FM"]),
        (&["Now Playing"], &["Pause", "Next", "Mute", "Volume up", "Volume down"]), (&["Now Playing", "Add rooms"], &["Add Dining Room"]), (&["Listen"], &["Music Service"]), (&["Custom Buttons"], &["Good night"]), (&["Comfort"], &["Game Night"]),
        (&["Sessions"], &["Turn Jazz 88 off", "Turn off"]), (&["Now Playing"], &["Room Off"]),
    ] {
        for name in way { tap(&mut t, name) }
        for name in taps { assert!(has(&t, name), "{way:?}: no {name} in {:?}", t.names()); tap(&mut t, name) }
        wait(if way.contains(&"Main Thermostat") { 1000 } else { 0 });
        t.settle();
        if has(&t, "Home") { tap(&mut t, "Home") }
    }
    assert!(t.world().ops.asked().len() > before, "it did read");
    assert_eq!(written(&mut t), [], "Practice reached for the house");
    assert!(t.world().undo.titles().0.is_empty(), "nothing of it can be undone, since nothing was done");
    // Back to Live: what was practiced is not done after all, and the house is as it was.
    t.click("Live");
    wait(1000);
    t.settle();
    assert_eq!(written(&mut t), []);
    tap(&mut t, "Lighting");
    assert!(lit(&t, "Ceiling Lights") && !lit(&t, "Floor Lamp"));
}
#[test]
fn practice_shows_what_a_tap_does() {
    let mut t = practice();
    assert!(!t.sees("Start over"));
    tap(&mut t, "Lighting");
    tap(&mut t, "Floor Lamp");
    assert!(lit(&t, "Floor Lamp") && t.sees("Start over"));
    tap(&mut t, "Home");
    tap(&mut t, "Locks & Sensors");
    tap(&mut t, "Unlock Front Door");
    assert!(t.sees("Unlock on the touch screen") && has(&t, "Unlock Front Door"), "it asks as the real one");
    tap(&mut t, "Cancel");
    tap(&mut t, "Unlock Front Door");
    tap(&mut t, "Unlock");
    assert!(has(&t, "Lock Front Door"));
    t.click("Start over");
    tap(&mut t, "Lighting");
    assert!(!lit(&t, "Floor Lamp"), "the house as it is");
}
#[test]
fn live_sends_what_the_remotes_and_the_room_send() {
    let mut t = live(tape());
    tap(&mut t, "Lighting");
    tap(&mut t, "Floor Lamp");
    assert!(lit(&t, "Floor Lamp"), "at once, before the light says so");
    assert_eq!(t.calls("navigator", "light"), [json!({ "id": 201, "on": true })]);
    let r = rect(&t, "Ceiling Lights level");
    let at = Pos2::new(r.left() + r.width() * 0.5, r.center().y);
    button(&mut t, at, true);
    assert_eq!(t.calls("navigator", "light").len(), 1, "nothing while the finger is down");
    button(&mut t, at, false);
    t.settle();
    assert_eq!(t.calls("navigator", "light")[1], json!({ "id": 200, "level": 50 }));
    tap(&mut t, "All off");
    assert_eq!(t.calls("navigator", "lights_all"), [json!({ "room": 20, "on": false })]);
    tap(&mut t, "Scenes");
    tap(&mut t, "Dinner");
    assert_eq!(t.calls("agents", "scene_run"), [json!({ "scene_id": 1, "action": "activate" })]);
    tap(&mut t, "Home");
    tap(&mut t, "Volume up");
    tap(&mut t, "Mute");
    assert_eq!(t.calls("navigator", "key"), [json!({ "room": 20, "key": "vol_up", "action": "pulse", "check": false }), json!({ "room": 20, "key": "mute", "action": "pulse", "check": false })]);
    tap(&mut t, "Listen");
    tap(&mut t, "Music Service");
    assert_eq!(t.calls("navigator", "select"), [json!({ "room": 20, "device": 107, "kind": "listen" })]);
    assert!(has(&t, "Pause") && t.sees("Music Service is on. Its own lists of music open on the real screen only."), "{:?}", t.names());
    tap(&mut t, "Room Off");
    assert_eq!(t.calls("navigator", "room_off"), [json!({ "room": 20 })]);
    // The buttons of the home screen, and those of the agent: pressed, then let go.
    tap(&mut t, "Home");
    assert!(!has(&t, "Game Night"), "it stands in its menu, as on the real screen");
    tap(&mut t, "Comfort");
    tap(&mut t, "Game Night");
    tap(&mut t, "Home");
    tap(&mut t, "Custom Buttons");
    tap(&mut t, "Good night");
    t.settle();
    let push = |c: &str| json!({ "device_id": 41, "command": c, "params": [{ "name": "ID", "value": 104, "type": "INTEGER" }], "confirm": true });
    assert_eq!(t.calls("tools", "device_command"), [json!({ "device_id": 360, "command": "Select", "confirm": true }), push("PRESS_BUTTON"), push("RELEASE_BUTTON")]);
    // The same source and key from a remote: the same calls.
    let (select, key) = (t.calls("navigator", "select")[0].clone(), t.calls("navigator", "key")[0].clone());
    let mut t = live(tape());
    t.click_nth("Halo", 0);
    t.click("Listen on the screen");
    t.click_nth("Music Service", 1);
    assert_eq!(t.calls("navigator", "select"), [select], "{:?}", t.names());
    t.click("Volume Up");
    assert_eq!(t.calls("navigator", "key"), [key]);
}
#[test]
fn heating_shades_doors_and_the_alarm() {
    let mut t = live(tape());
    tap(&mut t, "Comfort");
    tap(&mut t, "Main Thermostat");
    for _ in 0..3 { tap(&mut t, "Heat to: higher") }
    assert!(t.calls("navigator", "climate").is_empty(), "it waits for the finger to rest");
    wait(1000);
    t.settle();
    assert_eq!(t.calls("navigator", "climate"), [json!({ "id": 300, "heat_setpoint": 71 })], "three taps are one change");
    event(&mut t, 300, 1, "71");
    tap(&mut t, "Mode Heat");
    assert!(lit(&t, "Mode Heat") && !has(&t, "Cool to: higher"));
    // A setpoint that was turned goes out when the page is left.
    tap(&mut t, "Heat to: lower");
    t.world().show = 0;
    t.settle();
    assert_eq!(t.calls("navigator", "climate")[2], json!({ "id": 300, "heat_setpoint": 70 }));
    t.world().show = 1;
    t.settle();
    tap(&mut t, "Home");
    tap(&mut t, "Shades");
    tap(&mut t, "Close Window Shades");
    tap(&mut t, "Open all");
    assert_eq!((t.calls("navigator", "shade"), t.calls("navigator", "shades_all")), (vec![json!({ "id": 320, "move": "close" })], vec![json!({ "room": 20, "move": "open" })]));
    tap(&mut t, "Home");
    tap(&mut t, "Locks & Sensors");
    tap(&mut t, "Turn on Fireplace");
    assert_eq!(t.calls("navigator", "relay"), [json!({ "id": 332, "move": "close" })], "a fireplace is not a way in");
    tap(&mut t, "Open Garage Door");
    assert_eq!(t.calls("navigator", "relay").len(), 1, "it is asked first");
    tap(&mut t, "Open");
    assert_eq!(t.calls("navigator", "relay")[1], json!({ "id": 331, "move": "open" }));
    tap(&mut t, "Unlock Front Door");
    tap(&mut t, "Unlock");
    assert_eq!(t.calls("navigator", "lock"), [json!({ "id": 330, "locked": false })]);
    tap(&mut t, "Home");
    tap(&mut t, "Security");
    tap(&mut t, "House Alarm");
    for k in ["Code 1", "Code 2", "Code 9", "Code Erase", "Code 3", "Arm Home"] { tap(&mut t, k) }
    assert_eq!(t.calls("navigator", "alarm"), [json!({ "id": 340, "arm": "Home", "bypass": false, "user_code": "123" })]);
    event(&mut t, 340, 1, "ARMED");
    tap(&mut t, "Disarm");
    assert_eq!(t.calls("navigator", "alarm").len(), 1, "without a code it does nothing");
}
#[test]
fn a_room_joins_and_leaves_what_plays() {
    let mut t = live(tape());
    tap(&mut t, "Now Playing");
    tap(&mut t, "Add rooms");
    tap(&mut t, "Add Dining Room");
    tap(&mut t, "Add Primary Bedroom");
    assert!(lit(&t, "Dining Room") && lit(&t, "Primary Bedroom") && !has(&t, "Add Dining Room"), "both play along at once: {:?}", t.names());
    assert_eq!(t.calls("agents", "session_set"), [json!({ "session_id": 1, "room_id": 25, "plays": true }), json!({ "session_id": 1, "room_id": 26, "plays": true })]);
    tap(&mut t, "Kitchen");
    assert_eq!(t.calls("agents", "session_set")[2], json!({ "session_id": 1, "room_id": 21, "plays": false }));
    assert!(has(&t, "Add Kitchen"), "it can come back");
    // Its own volume.
    tap(&mut t, "Living Room: louder");
    assert_eq!(t.calls("navigator", "volume"), [json!({ "room": 20, "step": "up" })]);
}
#[test]
fn rooms_go_one_after_the_other_and_a_refusal_is_said() {
    let r = tape().on("agents", "session_set", |a| if a["room_id"] == 25 { Err(AreaError::new(409, "conflict", "The controller took it, but the room does not play along.")) } else { Ok(json!({ "session_id": 1 })) }).slow("agents", "session_set");
    let mut t = live(r);
    tap(&mut t, "Now Playing");
    tap(&mut t, "Add rooms");
    tap(&mut t, "Add Dining Room");
    tap(&mut t, "Add Primary Bedroom");
    assert!(lit(&t, "Dining Room") && lit(&t, "Primary Bedroom"), "at once, before the controller says anything");
    t.answer("agents", "session_set");
    assert_eq!(t.calls("agents", "session_set").len(), 1, "the second waited for the first");
    assert!(has(&t, "Add Dining Room"), "it does not stand there as if it played: {:?}", t.names());
    assert!(t.sees("The controller took it, but the room does not play along."));
    t.answer("agents", "session_set");
    assert_eq!(t.calls("agents", "session_set").len(), 2);
    assert!(lit(&t, "Primary Bedroom"));
}
#[test]
fn rooms_the_controller_does_not_name_join_by_their_wiring() {
    // OS 3 does this: it names nobody, and the room joins all the same (seen on a controller of our own).
    let mut list = answer("agents", "media_sessions");
    list["sessions"][0]["more"] = json!([]);
    let mut t = live(tape().on("agents", "media_sessions", move |_| Ok(list.clone())));
    tap(&mut t, "Now Playing");
    tap(&mut t, "Add rooms");
    assert!(has(&t, "Add Dining Room") && has(&t, "Add Theater") && !has(&t, "Add Guest Room"), "{:?}", t.names());
    // The Guest Room has no wire from the tuner: it says so, and a tap does nothing.
    tap(&mut t, "Guest Room");
    assert!(t.calls("agents", "session_set").is_empty() && !has(&t, "Try it"));
    tap(&mut t, "Add Dining Room");
    assert_eq!(t.calls("agents", "session_set"), [json!({ "session_id": 1, "room_id": 25, "plays": true })]);
}
#[test]
fn it_says_why_no_room_can_be_added() {
    let mut list = answer("agents", "media_sessions");
    list["sessions"][0]["more"] = json!([]);
    let mut t = live(tape().on("agents", "media_sessions", { let l = list.clone(); move |_| Ok(l.clone()) }).on("media", "matrix", |_| Ok(json!({ "sources": [] }))));
    tap(&mut t, "Now Playing");
    tap(&mut t, "Add rooms");
    // Nobody knows: asked again, and one can be tried after a question.
    let asked = t.calls("agents", "media_sessions").len();
    tap(&mut t, "Ask again");
    assert!(t.calls("agents", "media_sessions").len() > asked);
    tap(&mut t, "Dining Room");
    assert!(t.calls("agents", "session_set").is_empty());
    tap(&mut t, "Try it");
    assert_eq!(t.calls("agents", "session_set"), [json!({ "session_id": 1, "room_id": 25, "plays": true })]);
    // It is connected to nothing else.
    let mut t = live(tape().on("agents", "media_sessions", move |_| Ok(list.clone())).on("media", "matrix", |_| Ok(json!({ "sources": [{ "id": 106, "name": "FM Tuner", "rooms": { "20": { "listen": true } } }] }))));
    tap(&mut t, "Now Playing");
    tap(&mut t, "Add rooms");
    assert!(!has(&t, "Ask again") && !has(&t, "Add Dining Room") && has(&t, "Dining Room"));
}
#[test]
fn the_last_room_ends_the_session_and_is_asked() {
    let mut t = live(tape());
    tap(&mut t, "Sessions");
    tap(&mut t, "Take Theater out");
    assert!(t.calls("agents", "session_set").is_empty() && has(&t, "Turn off"));
    tap(&mut t, "Turn off");
    assert_eq!(t.calls("agents", "sessions_off"), [json!({ "session_id": 2 })]);
    assert!(!has(&t, "Take Theater out"));
    // Without the agent it says so.
    let mut t = live(tape().on("agents", "media_sessions", |_| Err(AreaError::new(404, "not_found", "no agent"))));
    tap(&mut t, "Now Playing");
    tap(&mut t, "Sessions");
    tap(&mut t, "Add the agent");
    assert_eq!(t.calls("agents", "agent_add")[0]["name"], "Media Sessions");
}
#[test]
fn rooms_are_added_in_practice_by_the_wiring() {
    let mut t = practice();
    tap(&mut t, "Now Playing");
    tap(&mut t, "Add rooms");
    assert!(has(&t, "Add Theater") && has(&t, "Add Dining Room") && !has(&t, "Add Guest Room"), "the tuner does not reach the Guest Room: {:?}", t.names());
    tap(&mut t, "Add Theater");
    assert!(lit(&t, "Theater"));
    tap(&mut t, "Living Room");
    assert!(has(&t, "Add Living Room"));
    tap(&mut t, "Home");
    assert!(!has(&t, "Room Off"), "nothing plays here now");
}
#[test]
fn what_is_hidden_stays_hidden() {
    let mut t = live(tape());
    for way in [&[][..], &["Change Rooms"], &["Watch"], &["Lighting"], &["Lighting", "Scenes"], &["Cameras"]] {
        for name in way { tap(&mut t, name) }
        for name in ["Hidden Light", "Hidden Camera", "Hidden Scene", "Movie Storage", "Wiring Closet"] { assert!(!has(&t, name), "{way:?} shows {name}") }
        if has(&t, "Home") { tap(&mut t, "Home") }
    }
    // A room without shades or cameras has no such tile; and nothing stands there before the menus are read.
    tap(&mut t, "Change Rooms");
    tap(&mut t, "Kitchen");
    assert!(has(&t, "Lighting") && has(&t, "Listen") && !has(&t, "Watch") && !has(&t, "Shades") && !has(&t, "Cameras"), "{:?}", t.names());
    let t = live(tape().slow("navigator", "settings"));
    assert!(!has(&t, "Lighting") && !has(&t, "Cameras"));
}
#[test]
fn another_room_is_open_everywhere() {
    let mut t = live(tape());
    tap(&mut t, "Change Rooms");
    tap(&mut t, "Theater");
    assert_eq!(t.world().shared.items, [22]);
    assert!(has(&t, "Watch") && !has(&t, "Comfort") && has(&t, "Room Off"));
    tree(&mut t, "Kitchen");
    assert!(has(&t, "Listen") && !has(&t, "Watch"));
}
#[test]
fn a_look_only_system_shows_and_changes_nothing() {
    let mut r = tape();
    r.status["read_only"] = json!(true);
    let mut t = live(r);
    tap(&mut t, "Lighting");
    tap(&mut t, "Floor Lamp");
    tap(&mut t, "All off");
    assert_eq!(written(&mut t), []);
    // Practice works all the same.
    t.click("Practice");
    tap(&mut t, "Floor Lamp");
    assert!(lit(&t, "Floor Lamp"));
    assert_eq!(written(&mut t), []);
}
#[test]
fn what_the_house_refuses_goes_back() {
    let mut t = live(tape().on("navigator", "light", |_| Err(AreaError::new(500, "failed", "The light did not answer."))));
    tap(&mut t, "Lighting");
    tap(&mut t, "Floor Lamp");
    assert!(!lit(&t, "Floor Lamp") && t.sees("The light did not answer."));
    // And what somebody does on the wall stands here.
    event(&mut t, 201, 1000, "1");
    assert!(lit(&t, "Floor Lamp"));
}
#[test]
fn a_held_volume_key_goes_on_until_it_is_let_go() {
    let mut t = live(tape());
    let at = rect(&t, "Volume up").center();
    button(&mut t, at, true);
    wait(450);
    t.h.step();
    t.settle();
    // The finger slides off and is lifted there: it must stop all the same.
    button(&mut t, at - egui::vec2(0.0, 120.0), false);
    t.settle();
    let sent: Vec<Value> = t.calls("navigator", "key").into_iter().map(|k| k["action"].clone()).collect();
    assert_eq!(sent, ["start", "stop"]);
    // Another page is opened while it is held.
    button(&mut t, at, true);
    wait(450);
    t.h.step();
    t.settle();
    t.world().show = 0;
    t.settle();
    t.world().show = 1;
    t.settle();
    assert_eq!(t.calls("navigator", "key").last().unwrap()["action"], "stop");
}
#[test]
fn reading_stops_when_the_tab_is_left() {
    let mut t = live(tape());
    tap(&mut t, "Cameras");
    tap(&mut t, "Driveway");
    let n = t.calls("net", "camera_picture").len();
    assert!(t.sees("The camera does not answer.") || n > 0, "the camera was asked");
    t.world().show = 0;
    t.settle();
    let n = t.world().ops.asked().iter().filter(|a| a.0 != "media").count();
    wait(700);
    for _ in 0..10 { t.h.step() }
    assert_eq!(t.world().ops.asked().iter().filter(|a| a.0 != "media").count(), n, "nothing is asked for a page nobody sees");
}
#[test]
fn it_fills_the_window_and_esc_leaves() {
    let mut t = live(tape());
    let small = t.h.get_by_label("Touch screen").rect();
    t.click("Large");
    let large = t.h.get_by_label("Touch screen").rect();
    assert!(large.width() > small.width() * 1.05 && large.width() < 1280.0 && large.height() < 800.0, "{small:?} {large:?}");
    tap(&mut t, "Lighting");
    tap(&mut t, "Floor Lamp");
    assert_eq!(t.calls("navigator", "light").len(), 1);
    t.click("Show me");
    t.key(Key::Escape);
    assert!(!t.sees("Make it louder") && t.sees("Leave (Esc)"), "the menu goes first");
    t.key(Key::Escape);
    assert!(!t.sees("Leave (Esc)") && has(&t, "Floor Lamp"), "it is where it was");
}
#[test]
fn it_fits_small_and_large_windows() {
    for (w, h) in [(1000.0, 640.0), (1280.0, 800.0), (1440.0, 900.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        let mut t = sized(tape(), w, h, false);
        for (way, _) in PAGES {
            // The garage door is closed on this tape.
            for name in *way { tap(&mut t, name) }
            let glass = t.h.get_by_label("Touch screen").rect();
            assert!(glass.right() <= w && glass.bottom() <= h && glass.width() > 500.0, "{w}x{h}: {glass:?}");
            // Of what is on the page nothing stands over its left or right edge; downwards a list scrolls.
            use egui_kittest::kittest::NodeT;
            for n in t.h.root().children_recursive() {
                let Some(name) = n.accesskit_node().label().filter(|l| l.ends_with(" on the touch screen")) else { continue };
                if way.contains(&"Sessions") { continue }
                assert!(n.rect().left() >= glass.left() && n.rect().right() <= glass.right(), "{w}x{h} {way:?}: {name} {:?} {glass:?}", n.rect());
            }
            if has(&t, "Home") { tap(&mut t, "Home") }
        }
    }
}
#[test]
fn show_me_leads_to_a_light() {
    let mut t = practice();
    t.click("Show me");
    t.click("Turn off Ceiling Lights");
    assert!(has(&t, "Tap Lighting"), "{:?}", t.names());
    // A wrong turn: it leads back.
    tap(&mut t, "Shades");
    assert!(has(&t, "Tap Home"));
    tap(&mut t, "Home");
    tap(&mut t, "Lighting");
    assert!(has(&t, "Tap Ceiling Lights"));
    tap(&mut t, "Ceiling Lights");
    assert!(!lit(&t, "Ceiling Lights") && has(&t, "Turn off Ceiling Lights: that is it"));
    t.click("Show me");
    t.click("Hear it in Dining Room too");
    for name in ["Home"] { tap(&mut t, name) }
    for (say, then) in [("Tap Now Playing", "Now Playing"), ("Tap Add rooms", "Add rooms"), ("Tap Add Dining Room", "Add Dining Room")] { assert!(has(&t, say), "{say}: {:?}", t.names()); tap(&mut t, then) }
    t.click_nth("Stop: Hear it in Dining Room too", 0);
    assert!(!has(&t, "Tap Home"));
}
#[test]
fn the_remotes_come_back_as_they_were() {
    let mut t = live(tape());
    assert!(!t.sees("Remote body"));
    t.click("SR-260");
    assert!(t.sees("Remote body") && t.sees("SR-260") && t.sees("Touchscreen"));
    t.click("Touchscreen");
    assert!(t.sees("Touch screen"));
    t.click("Close the touch screen (F8 brings it back)");
    assert!(!t.sees("Touch screen") && t.sees("Remote"));
    t.world().outbox.push(Msg::Run("navigator.remote".into()));
    t.settle();
    assert!(t.sees("Touch screen"));
    // Halo and back by the menu, also while the pane is closed.
    t.click_nth("Halo", 0);
    assert!(t.sees("Remote body") && !t.sees("Touch screen"));
    t.click("Close the remote (F8 brings it back)");
    t.world().outbox.push(Msg::Run("navigator.touchscreen".into()));
    t.settle();
    assert!(t.sees("Touch screen"));
}
