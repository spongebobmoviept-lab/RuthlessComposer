//! Navigator, used the way a person does, on an invented house (`session.json`).
use area::record::Recording;
use area::testing::Bench;
use area::{AreaError, LiveEvent, Msg, Value, json};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::Duration;

fn tape() -> Recording {
    let mut r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap();
    for op in ["light", "lights_all", "climate", "fan", "select", "room_off", "play", "restore", "volume", "mute", "menu_set"] { r = r.on("navigator", op, |_| Ok(json!({ "sent": "X", "confirmed": true }))) }
    r.on("navigator", "key", |a| Ok(json!({ "sent": a["key"], "confirmed": null })))
        .on("navigator", "menu_apply", |a| Ok(json!({ "confirmed": true, "rooms": a["to"].as_array().unwrap().iter().map(|r| json!({ "room": r, "name": "Kitchen", "failed": [], "not_in_this_room": [{ "menu": "Lighting", "devices": 3 }] })).collect::<Vec<_>>(), "undo": [{ "op": "menu_set", "args": { "room": a["to"][0], "menu": "lights", "devices": [] } }] })))
        .on("system", "set_room", |a| Ok(json!({ "undo": [{ "op": "set_room", "args": { "id": a["id"], "field": a["field"], "value": !a["value"].as_bool().unwrap() } }] })))
}
fn with(r: Recording) -> Bench { let mut t = Bench::sized(ui_media::module(), r, 1440.0, 1500.0); t.world().show = 1; t.settle(); t }
fn open() -> Bench { with(tape()) }
/// In the tree at the left.
fn room(t: &mut Bench, name: &str) { let at = left_most(t, name); click_at(t, at) }
fn left_most(t: &Bench, name: &str) -> Pos2 { t.h.get_all_by_label(name).map(|n| n.rect().center()).min_by(|a, b| a.x.total_cmp(&b.x)).unwrap_or_else(|| panic!("nothing is called \"{name}\"")) }
fn button(t: &mut Bench, at: Pos2, pressed: bool) { t.h.hover_at(at); t.h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }); t.h.step(); }
fn click_at(t: &mut Bench, at: Pos2) { button(t, at, true); button(t, at, false); t.settle() }
fn undo(t: &mut Bench) { let ops = t.world().ops.clone(); t.world().undo.undo(&ops); t.settle(); t.settle() }
fn event(t: &mut Bench, device: i64, variable: i64, value: &str) {
    t.world().ops.put(LiveEvent { kind: "event", name: "OnVariableChanged".into(), data: json!({ "iddevice": device.to_string(), "idvariable": variable.to_string(), "value": value }) });
    t.settle();
}

#[test]
fn rooms_stand_once_under_their_floor() {
    let mut t = open();
    // Theater and Wiring Closet are both in the basement, and not next to each other in the answer.
    assert_eq!(t.h.get_all_by_label("Basement").count(), 1);
    let rows: Vec<String> = ["Living Room", "Kitchen", "Theater", "Guest Room", "Wiring Closet"].iter().filter(|n| t.sees(n)).map(|n| n.to_string()).collect();
    assert_eq!(rows.len(), 5);
    // Enter on a row of the table opens the room (so does a double click, which this harness is too slow for).
    let at = t.h.get_all_by_label("Theater").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click_at(&mut t, at);
    t.key(Key::Enter);
    assert_eq!(t.world().shared.items, [22]);
    assert!(t.sees("Menus"));
    let volume = t.h.get_all_by_label("Volume").count();
    assert_eq!(volume, 1, "the level of the room that plays");
}
#[test]
fn a_light_is_switched_once_and_follows_the_controller() {
    let mut t = open();
    room(&mut t, "Kitchen");
    assert!(t.sees("0 of 2 on"));
    let at = t.h.get_all_by_label("Island Pendants").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click_at(&mut t, at);
    assert_eq!(t.calls("navigator", "light"), [json!({ "id": 203, "on": true })]);
    event(&mut t, 203, 1000, "1");
    event(&mut t, 203, 1001, "65");
    assert!(t.sees("1 of 2 on") && t.sees("65%"), "the event moved the light on screen");
}
#[test]
fn a_light_gets_another_white_and_undo_brings_the_old_color_back() {
    let r = tape().on("navigator", "rooms", |_| {
        let light = json!({ "id": 42, "name": "Glow", "on": true, "level": 80, "dimmable": true, "known": true, "color": true, "chroma": "0.708,0.292,0", "kelvin": 1000 });
        Ok(json!({ "rooms": [{ "id": 20, "name": "Den", "place": ["Home", "Main"], "floor": "Main", "lights": [light] }], "watch": { "42:1200": { "group": "light", "id": 42, "room": 20, "field": "chroma", "as": "text" }, "42:1202": { "group": "light", "id": 42, "room": 20, "field": "kelvin", "as": "int" } } }))
    });
    let mut t = with(r.on("navigator", "light_colors", |_| Ok(json!({ "colors": true, "whites": [2000, 6500] }))).on("navigator", "light_color", |_| Ok(json!({ "confirmed": true }))));
    room(&mut t, "Den");
    t.click("Glow color");
    t.settle();
    assert!(t.sees("White: 2000 K") && t.sees("Color"), "{:?}", t.names());
    let r = t.h.get_by_label("White").rect();
    button(&mut t, r.center(), true);
    assert!(t.calls("navigator", "light_color").is_empty(), "nothing is sent while it moves");
    button(&mut t, r.center(), false);
    t.settle();
    let sent = t.calls("navigator", "light_color");
    assert!(sent.len() == 1 && sent[0]["kelvin"].as_i64().is_some_and(|k| (2000..=6500).contains(&k)), "{sent:?}");
    undo(&mut t);
    assert_eq!(t.calls("navigator", "light_color").last(), Some(&json!({ "id": 42, "x": 0.708, "y": 0.292 })));
}
#[test]
fn a_slider_writes_once_when_it_is_let_go() {
    let mut t = open();
    room(&mut t, "Living Room");
    let r = t.h.get_by_label("Ceiling Lights level").rect();
    let at = |x: f32| r.left_center() + vec2(8.0 + (r.width() - 16.0) * x, 0.0);
    button(&mut t, at(0.8), true);
    for x in [0.7, 0.6, 0.5, 0.4, 0.3] { let p = at(x); t.h.hover_at(p); t.h.step() }
    assert!(t.calls("navigator", "light").is_empty(), "nothing is sent while it moves");
    button(&mut t, at(0.3), false);
    t.settle();
    assert_eq!(t.calls("navigator", "light"), [json!({ "id": 200, "level": 30 })]);
    assert!(t.sees("30%"), "it stays where it was put");
    // An arrow key moves it by five.
    t.key(Key::ArrowRight);
    assert_eq!(t.calls("navigator", "light").last().unwrap()["level"], 35);
}
#[test]
fn all_lights_and_what_did_not_answer() {
    let mut t = with(tape().on("navigator", "lights_all", |_| Ok(json!({ "count": 3, "confirmed": 2, "unconfirmed": ["Floor Lamp"] }))));
    room(&mut t, "Living Room");
    t.click("All off");
    assert_eq!(t.calls("navigator", "lights_all"), [json!({ "room": 20, "on": false })]);
    assert!(t.sees("2 of 3 answered. Not confirmed: Floor Lamp"));
}
#[test]
fn all_off_can_be_undone_and_every_light_gets_its_level_back() {
    let mut t = open();
    room(&mut t, "Living Room");
    t.click("All off");
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.settle();
    t.settle();
    // Ceiling Lights were at 80, the Floor Lamp was off, the Sconces at 45: not "all on".
    assert_eq!(t.calls("navigator", "light"), [json!({ "id": 200, "level": 80 }), json!({ "id": 201, "on": false }), json!({ "id": 202, "level": 45 })]);
    assert_eq!(t.calls("navigator", "lights_all").len(), 1, "undo does not send All on");
}
#[test]
fn a_source_is_selected_for_watching_or_listening() {
    let mut t = open();
    room(&mut t, "Living Room");
    t.click_nth("Cable Box", 0);
    t.click_nth("Cable Box", 1);
    assert_eq!(t.calls("navigator", "select"), [json!({ "room": 20, "device": 102, "kind": "watch" }), json!({ "room": 20, "device": 102, "kind": "listen" })]);
}
#[test]
fn undo_of_a_source_puts_picture_and_sound_back() {
    // What the controller says about the way back counts: it knows the picture, the sound and the station.
    let was = json!([{ "op": "restore", "args": { "room": 20, "watch": 0, "listen": 106, "media": { "kind": "station", "id": 7 } } }]);
    let mut t = with(tape().on("navigator", "select", move |_| Ok(json!({ "confirmed": true, "undo": was }))));
    room(&mut t, "Living Room");
    t.click_nth("Cable Box", 0);
    undo(&mut t);
    assert_eq!(t.calls("navigator", "restore"), [json!({ "room": 20, "watch": 0, "listen": 106, "media": { "kind": "station", "id": 7 } })]);
    assert_eq!(t.calls("navigator", "select").len(), 1, "nothing is started instead");
    // An answer without it: what the page saw before.
    let mut t = open();
    room(&mut t, "Living Room");
    t.click_nth("Cable Box", 0);
    undo(&mut t);
    let back = t.calls("navigator", "restore").pop().unwrap();
    assert!(back["room"] == 20 && back["watch"].is_i64() && back["listen"].is_i64(), "{back}");
}
#[test]
fn a_room_lists_its_stations_and_names_the_one_that_plays() {
    let lists = |rows: usize| json!({ "lists": [{ "key": "albums", "label": "Albums", "rows": [] }, { "key": "stations", "label": "Stations", "rows": (0..rows).map(|i| json!({ "id": (70 + i).to_string(), "device_id": "106", "name": format!("Station {i}"), "location": format!("{}.1", 88 + i) })).collect::<Vec<_>>() }] });
    let mut t = with(tape().on("media", "library", move |_| Ok(lists(2))).on("media", "now", |_| Ok(json!({ "media_variable": 1031, "media": { "kind": "station", "id": 71, "name": "Station 1", "location": "89.1" } }))));
    room(&mut t, "Theater");
    assert!(t.sees("Stations") && !t.sees("Albums") && t.names().iter().any(|n| n.ends_with(": Station 1")), "{:?}", t.names());
    t.click("Station 0");
    assert_eq!(t.calls("navigator", "play"), [json!({ "room": 22, "kind": "station", "id": 70 })]);
    assert!(t.world().undo.next_undo().is_some_and(|n| n.contains("Station 0 in Theater")), "{:?}", t.world().undo.next_undo());
    // A long list is short until it is asked for, and can be searched.
    let mut t = with(tape().on("media", "library", move |_| Ok(lists(12))));
    room(&mut t, "Theater");
    assert!(t.sees("Station 7") && !t.sees("Station 8"));
    t.click("Show all 12");
    assert!(t.sees("Station 11") && t.sees("Show fewer"));
}
#[test]
fn the_remote_says_what_was_sent_without_wire_names() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("Volume Up");
    assert!(!t.names().iter().any(|n| n.contains("PULSE") || n.contains("sent (")), "{:?}", t.names());
    t.click("Refresh Navigators");
    assert!(t.world().outbox.iter().any(|m| matches!(m, Msg::Run(id) if id == "shell.refresh_navigators")) || t.names().iter().any(|n| n == "Refresh Navigators"));
}
/// A room with a camera and a lock that nobody identified.
fn porch(camera: impl Fn(&Value) -> area::AreaResult + Send + Sync + 'static, address: &'static str) -> Bench {
    let others = json!([{ "id": 105, "driver": 104, "name": "Gate Camera", "kind": "camera", "proxy": "camera" }, { "id": 86, "driver": 85, "name": "Side Door", "kind": "lock", "proxy": "lock", "last": "normal" }, { "id": 88, "driver": 87, "name": "Back Door", "kind": "lock", "proxy": "lock" }]);
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "lights": [], "climate": [], "fans": [], "others": others, "av": {} }], "watch": {} });
    let mut t = with(tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", |_| Ok(json!({}))).on("navigator", "camera", move |_| Ok(json!({ "address": address }))).on("net", "camera_picture", camera)
        .on("connections", "network", |_| Ok(json!({ "rows": [{ "device_id": 85, "identified": false }, { "device_id": 87, "identified": true }] }))));
    room(&mut t, "Porch");
    t
}
#[test]
fn hidden_gear_stays_behind_the_switch() {
    let gear = |id: i64, name: &str| json!({ "id": id, "name": name, "kind": "av", "proxy": "receiver" });
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "lights": [], "climate": [], "fans": [], "others": [gear(60, "Loud Amp"), gear(61, "Old Amp")], "av": {} }], "watch": {} });
    let sources = json!({ "watch": [{ "id": 70, "name": "Player", "kind": "av", "proxy": "media_player", "hidden": false }], "listen": [], "menus_read": true, "hidden": [61] });
    let mut t = with(tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", move |_| Ok(sources.clone())));
    room(&mut t, "Porch");
    assert!(t.sees("Loud Amp") && !t.sees("Old Amp"), "{:?}", t.names());
    t.click("Also what the homeowner does not see (1)");
    assert!(t.sees("Old Amp"));
}
#[test]
fn a_thing_without_an_address_says_so() {
    let t = porch(|_| Ok(json!({})), "");
    assert!(t.sees("Not identified yet") && t.sees("No state yet") && !t.names().iter().any(|n| n.contains("Says nothing") || n.contains("normal")), "{:?}", t.names());
}
#[test]
fn a_camera_shows_its_picture_or_says_why_not() {
    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let until = |t: &mut Bench, text: &str| for _ in 0..200 { t.settle(); if t.sees(text) { return } std::thread::sleep(Duration::from_millis(5)); };
    let mut t = porch(|_| Ok(json!({ "data": DOT })), "camera.example");
    t.click("Show picture");
    until(&mut t, "Live: a new picture as fast as the camera sends them.");
    assert!(t.sees("Live: a new picture as fast as the camera sends them.") && t.sees("Picture of Gate Camera"), "{:?}", t.names());
    assert_eq!(t.calls("net", "camera_picture")[0], json!({ "address": "camera.example" }));
    t.click_nth("Close", 0);
    assert!(!t.sees("Picture of Gate Camera"));
    // A refusal is not tried again by itself, and leads to where the sign-in is.
    let mut t = porch(|_| Err(AreaError::new(401, "sign_in_needed", "Sign in to this camera first.")), "camera.example");
    t.click("Show picture");
    until(&mut t, "Sign in...");
    std::thread::sleep(Duration::from_millis(50));
    t.settle();
    assert_eq!(t.calls("net", "camera_picture").len(), 1);
    assert!(t.sees("Sign in..."), "{:?}", t.names());
    // No address: the camera is not asked at all.
    let mut t = porch(|_| Ok(json!({})), "");
    t.click("Show picture");
    until(&mut t, "Try again");
    assert!(t.sees("Try again") && !t.asked("net", "camera_picture"));
}
/// The porch, where the driver has a picture (or none) and the engine a made-up video.
fn filmed(picture: impl Fn(&Value) -> area::AreaResult + Send + Sync + 'static, video: impl Fn(&Value) -> area::AreaResult + Send + Sync + 'static) -> Bench {
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "lights": [], "climate": [], "fans": [], "others": [{ "id": 105, "driver": 104, "name": "Gate Camera", "kind": "camera", "proxy": "camera" }], "av": {} }], "watch": {} });
    let mut t = with(tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", |_| Ok(json!({}))).on("navigator", "camera", |_| Ok(json!({ "address": "192.0.2.4", "has_sign_in": true })))
        .on("net", "project_camera_picture", picture).on("net", "camera_live", video).on("net", "camera_picture", |_| Err(AreaError::new(401, "sign_in_needed", "Sign in to this camera first."))));
    room(&mut t, "Porch");
    t.click("Show picture");
    t
}
const ONE_BY_ONE: &str = "Live: a new picture as fast as the camera sends them.";
#[test]
fn a_camera_plays_live() {
    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    use c4_area_net::video::made_up;
    let stream = made_up::start();
    let mut t = filmed(|_| Ok(json!({ "data": DOT })), move |_| Ok(json!({ "state": "starting", "stream": stream })));
    let asked = |t: &mut Bench| t.calls("net", "project_camera_picture").len();
    let wait = |t: &mut Bench| for _ in 0..12 { std::thread::sleep(Duration::from_millis(100)); t.settle() };
    // Single pictures until the video is there.
    t.wait_for(ONE_BY_ONE);
    t.settle();
    assert_eq!(t.calls("net", "camera_live"), [json!({ "id": 105 })]);
    made_up::picture(stream, 640, 360);
    t.wait_for("Live video, 640 x 360");
    assert!(t.sees("Picture of Gate Camera") && !t.sees(ONE_BY_ONE));
    let n = asked(&mut t);
    wait(&mut t);
    assert!(asked(&mut t) <= n + 1, "one was under way, and then no more");
    // Looked at all the time, so it goes on; and no second one is started.
    assert!(made_up::asked(stream) < Duration::from_secs(1));
    assert_eq!(t.calls("net", "camera_live").len(), 1);
    // The camera was changed meanwhile: it says so, and the single pictures go on.
    let n = asked(&mut t);
    made_up::stop(stream, "codec", "The camera sends this video as H.265.");
    t.wait_for("No live video now. The camera sends this video as H.265.");
    wait(&mut t);
    assert!(t.sees(ONE_BY_ONE) && asked(&mut t) > n, "{:?}", t.names());
    assert_eq!(t.calls("net", "camera_live").len(), 1, "it is not asked over and over");
}
#[test]
fn a_camera_that_only_has_video() {
    use c4_area_net::video::made_up;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (stream, first) = (made_up::start(), AtomicBool::new(true));
    made_up::picture(stream, 320, 180);
    let mut t = filmed(|_| Err(AreaError::unsupported("The driver gives no address for single pictures.")), move |_| Ok(json!({ "state": "playing", "stream": if first.swap(false, Ordering::Relaxed) { stream } else { made_up::start() } })));
    t.wait_for("Live video, 320 x 180");
    assert!(!t.sees("Try again") && !t.asked("net", "camera_picture") && !t.asked("net", "device"), "the other way is not needed");
    // Nobody looked for a while (the window was hidden): it starts again by itself.
    made_up::end(stream);
    for _ in 0..4 { t.settle() }
    assert_eq!(t.calls("net", "camera_live").len(), 2);
}
#[test]
fn a_refused_picture_starts_no_video_with_the_same_sign_in() {
    let mut t = filmed(|_| Err(AreaError::new(401, "sign_in_refused", "It did not accept this user name and password.")), |_| panic!("one more wrong try"));
    t.wait_for("Sign in...");
    std::thread::sleep(Duration::from_millis(1600));
    for _ in 0..4 { t.settle() }
    assert_eq!((t.calls("net", "project_camera_picture").len(), t.calls("net", "camera_live").len()), (1, 0));
}
#[test]
fn neither_picture_nor_video() {
    let mut t = filmed(|_| Err(AreaError::new(504, "no_answer", "The camera did not answer in time.")), |_| Ok(json!({ "state": "stopped", "code": "sign_in_refused", "why": "It did not accept this user name and password." })));
    t.wait_for("Try again");
    assert!(t.sees("Sign in to this camera first."), "{:?}", t.names());
    assert_eq!(t.calls("net", "camera_live"), [json!({ "id": 105 })]);
    t.click("Try again");
    for _ in 0..4 { t.settle() }
    assert_eq!(t.calls("net", "camera_live").last(), Some(&json!({ "id": 105, "again": true })), "a person wants it");
}
#[test]
fn hidden_sources_show_only_when_asked() {
    let mut t = open();
    room(&mut t, "Theater");
    assert!(!t.sees("Movie Storage"));
    let sw = t.names().into_iter().find(|n| n.starts_with("Also what the homeowner does not see (")).expect("the switch says how many");
    t.click(&sw);
    assert!(t.sees("Movie Storage"));
}
#[test]
fn a_room_is_turned_off_the_same_way_from_everywhere() {
    let mut t = open();
    room(&mut t, "Theater");
    t.right_click("Theater");
    t.click("Turn the Room Off");
    assert_eq!(t.calls("navigator", "room_off"), [json!({ "room": 22 })], "at once, without a question");
    assert!(t.sees("Theater is off"));
    undo(&mut t);
    assert_eq!(t.calls("navigator", "restore").last().unwrap()["room"], 22, "Undo starts it again");
    // The page's own button, the one of the remote, and the Edit menu.
    let n = t.h.get_all_by_label("Turn the Room Off").count();
    assert_eq!(n, 2);
    for k in 0..n { t.click_nth("Turn the Room Off", k); undo(&mut t) }
    t.world().outbox.push(Msg::Run("navigator.room_off".into()));
    t.settle();
    assert_eq!((t.calls("navigator", "room_off").len(), t.calls("navigator", "restore").len()), (4, 3));
}
#[test]
fn all_lights_ask_first_from_a_right_click() {
    let mut t = open();
    room(&mut t, "Living Room");
    t.right_click("Living Room");
    t.click("All lights off...");
    assert!(!t.asked("navigator", "lights_all") && t.sees("Turn off all 3 lights in Living Room? This works on the real house. Undo gives every light its level back."));
    t.click("Turn off");
    assert_eq!(t.calls("navigator", "lights_all"), [json!({ "room": 20, "on": false })]);
}
#[test]
fn a_click_in_the_table_aims_the_remote() {
    let mut t = open();
    assert!(t.sees("Click a room to aim the remote, double-click to open it"));
    let at = t.h.get_all_by_label("Theater").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click_at(&mut t, at);
    assert!(t.sees("Open Theater") && t.sees("Whole house"), "the table is still there");
    t.click("Volume Up");
    assert_eq!(t.calls("navigator", "key")[0]["room"], 22);
    assert_eq!(t.world().shared.items, [22]);
    t.click("Open Theater");
    assert!(t.sees("Watch and listen"));
}
#[test]
fn undo_of_a_thermostat_restores_the_setpoint_it_had() {
    // Heating used to be left alone by Undo; now it goes back like a fan. With no "undo" in the answer
    // the room's own reading (68) is the way back; the older All off waits for the next Undo.
    let mut t = open();
    room(&mut t, "Living Room");
    t.click("All off");
    t.click("Heat to: higher");
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.settle();
    assert!(t.calls("navigator", "light").is_empty(), "the older step is not taken back in its place");
    assert_eq!(t.calls("navigator", "climate").last().unwrap(), &json!({ "id": 300, "heat_setpoint": 68.0 }), "{:?}", t.calls("navigator", "climate"));
    undo(&mut t);
    assert_eq!(t.calls("navigator", "light").len(), 3, "the next Undo is the older one");
}
#[test]
fn undo_of_a_thermostat_uses_the_way_back_the_answer_names() {
    // The live op reads the thermostat before it moves and returns that way back; Undo prefers it over the reading.
    let mut t = with(tape().on("navigator", "climate", |a| Ok(json!({ "sent": "X", "confirmed": true, "undo": [{ "op": "climate", "args": { "id": a["id"], "hvac_mode": "Off" } }] }))));
    room(&mut t, "Living Room");
    t.click("Heat to: higher");
    undo(&mut t);
    assert_eq!(t.calls("navigator", "climate").last().unwrap(), &json!({ "id": 300, "hvac_mode": "Off" }), "{:?}", t.calls("navigator", "climate"));
}
#[test]
fn a_source_is_hidden_from_its_tile() {
    let mut t = with(tape().on("system", "show_in", |a| Ok(json!({ "done": [], "undo": [{ "op": "set_room_menu", "args": { "id": a["rooms"][0], "menu": a["menu"], "devices": [] } }] }))).on("system", "set_room_menu", |_| Ok(json!({})))
        .on("navigator", "sources", |_| Ok(json!({ "watch": [], "listen": [{ "id": 106, "name": "FM Tuner", "kind": "av", "proxy": "tuner", "hidden": false, "in_menu": true }, { "id": 107, "name": "Old Amp", "kind": "av", "proxy": "", "hidden": true, "in_menu": false }], "listen_also": ["Stations", "Now Playing"], "menus_read": true }))));
    room(&mut t, "Theater");
    assert!(t.sees("Also in this menu: Stations, Now Playing") && t.sees("Connect a source...") && !t.sees("Old Amp"));
    t.right_click("FM Tuner");
    t.click("Hide from Listen");
    assert_eq!(t.calls("system", "show_in"), [json!({ "id": 106, "rooms": [22], "hidden": true, "menu": "Listen" })]);
    undo(&mut t);
    assert_eq!(t.calls("system", "set_room_menu").len(), 1);
    t.click("Also what the homeowner does not see (1)");
    t.right_click("Old Amp");
    assert!(t.sees("Play") && !t.sees("Show in Listen"), "it is in no menu, so it cannot be shown in one");
    t.key(Key::Escape);
    t.click("Change this menu: Listen");
    assert!(t.sees("Experience Menus"));
}
#[test]
fn the_volume_after_a_step_is_the_one_the_room_reports() {
    // The room answers the press before its event comes; the number never goes down after an "up".
    let mut t = with(tape().on("navigator", "volume", |_| Ok(json!({ "sent": "PULSE_VOL_UP", "confirmed": true, "state": { "room": 22, "volume": 61 } }))));
    room(&mut t, "Theater");
    t.click("Volume up one step");
    assert!(t.sees("61%"), "{:?}", t.names());
}

#[test]
fn volume_works_only_while_something_plays() {
    let mut t = open();
    room(&mut t, "Living Room");
    t.click("Volume up one step");
    assert!(!t.asked("navigator", "volume"), "the room is off");
    room(&mut t, "Theater");
    t.click("Volume up one step");
    t.click_nth("Mute", 0);
    assert_eq!(t.calls("navigator", "volume"), [json!({ "room": 22, "step": "up" })]);
    assert_eq!(t.calls("navigator", "mute"), [json!({ "room": 22, "on": true })]);
}
#[test]
fn the_thermostat_is_nudged_and_changes_mode() {
    let mut t = open();
    room(&mut t, "Living Room");
    t.click("Heat to: higher");
    t.click("Cool to: lower");
    assert_eq!(t.calls("navigator", "climate"), [json!({ "id": 300, "nudge": "heat_up" }), json!({ "id": 300, "nudge": "cool_down" })]);
}
#[test]
fn a_thermostat_that_cannot_be_reached_is_dim() {
    let mut t = open();
    room(&mut t, "Living Room");
    assert!(t.sees("71\u{b0}F"));
    event(&mut t, 300, 9001, "0");
    event(&mut t, 300, 9002, "0");
    assert!(t.sees("The controller cannot reach this thermostat, so it cannot be changed now.") && t.sees("--") && !t.sees("0\u{b0}F"));
    assert!(t.h.query_by_label("Heat to: higher").is_none());
}
#[test]
fn a_refusal_is_shown_and_nothing_is_claimed() {
    let mut t = with(tape().on("navigator", "light", |_| Err(AreaError::not_confirmed("The light did not report the change."))));
    room(&mut t, "Kitchen");
    let at = t.h.get_all_by_label("Pantry").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click_at(&mut t, at);
    assert!(t.sees("The light did not report the change.") && t.sees("0 of 2 on"));
}

fn click_tab(t: &mut Bench) { t.click("Menus") }
fn menus(name: &str, menu: &str) -> Bench { let mut t = open(); room(&mut t, name); click_tab(&mut t); let at = left_most(&t, menu); click_at(&mut t, at); t }
fn ids(v: &Value) -> Vec<(i64, bool)> { v["devices"].as_array().unwrap().iter().map(|d| (d["id"].as_i64().unwrap(), d["hidden"].as_bool().unwrap())).collect() }
#[test]
fn a_device_is_hidden_from_a_menu_and_undo_brings_it_back() {
    let mut t = menus("Living Room", "Lighting");
    t.click("Show Floor Lamp");
    let c = t.calls("navigator", "menu_set");
    assert_eq!((c.len(), c[0]["room"].as_i64(), c[0]["menu"].as_str()), (1, Some(20), Some("lights")));
    assert_eq!(ids(&c[0]), [(200, false), (202, false), (201, true)]);
    assert!(t.sees("Lighting menu saved"));
    let ops = t.world().ops.clone();
    t.world().undo.undo(&ops);
    t.settle();
    assert_eq!(ids(t.calls("navigator", "menu_set").last().unwrap()), [(200, false), (201, false), (202, false)]);
}
#[test]
fn the_order_changes_by_button_by_menu_and_by_dragging() {
    let mut t = menus("Living Room", "Lighting");
    t.click("Ceiling Lights");
    t.click("Down");
    assert_eq!(ids(&t.calls("navigator", "menu_set")[0]), [(201, false), (200, false), (202, false)]);
    t.right_click("Fireplace Sconces");
    t.click_nth("Up", 1);
    assert_eq!(ids(&t.calls("navigator", "menu_set")[1]), [(200, false), (202, false), (201, false)]);
    t.drag("Fireplace Sconces", "Ceiling Lights", 0.5);
    assert_eq!(ids(&t.calls("navigator", "menu_set")[2]), [(202, false), (200, false), (201, false)]);
}
#[test]
fn a_room_is_hidden_and_the_same_menus_go_to_other_rooms_after_a_question() {
    let mut t = menus("Living Room", "Lighting");
    t.click("Hide Room's Thermostat");
    assert_eq!(t.calls("system", "set_room"), [json!({ "id": 20, "field": "temperature_hidden", "value": true })]);
    t.click("Apply To...");
    t.click("Also Show EQ in Navigator");
    let n = t.h.get_all_by_label("Kitchen").count();
    t.click_nth("Kitchen", n - 1);
    t.click("Apply...");
    assert!(!t.asked("navigator", "menu_apply") && t.sees("Set the Lighting menu and Show EQ in Navigator of Kitchen to the order and visibility \"Living Room\" has? Undo brings the old menus back."));
    t.click("Apply");
    assert_eq!(t.calls("navigator", "menu_apply"), [json!({ "from": 20, "to": [21], "menus": ["lights"] })]);
    assert!(t.sees("Applied, but Kitchen lacks 3 of these devices."));
    // The menus and the setting are one step of Undo.
    assert_eq!(t.calls("system", "set_room").last().unwrap(), &json!({ "id": 21, "field": "eq_hidden", "value": true }));
    undo(&mut t);
    assert_eq!(t.calls("navigator", "menu_set"), [json!({ "room": 21, "menu": "lights", "devices": [] })]);
    assert_eq!(t.calls("system", "set_room").last().unwrap(), &json!({ "id": 21, "field": "eq_hidden", "value": false }));
}

#[test]
fn the_three_switches_of_a_room_send_what_they_say() {
    let mut t = menus("Living Room", "Lighting");
    for (name, field, value, said) in [("Hide Room in Location Menu", "room_hidden", true, "Living Room is hidden in the Location Menu"), ("Hide Room's Thermostat", "temperature_hidden", true, "Living Room hides its thermostat"), ("Show EQ in Navigator", "eq_hidden", false, "Living Room shows EQ in Navigator")] {
        t.click(name);
        assert_eq!(t.calls("system", "set_room").last().unwrap(), &json!({ "id": 20, "field": field, "value": value }), "{name}");
        assert!(t.sees(said), "{said}: {:?}", t.names());
        undo(&mut t);
        assert_eq!(t.calls("system", "set_room").last().unwrap(), &json!({ "id": 20, "field": field, "value": !value }), "Undo of {name}");
    }
}
#[test]
fn keys_arrive_once_and_in_order() {
    let mut t = open();
    room(&mut t, "Theater");
    for k in ["Up", "Up", "Select", "Volume Up"] { t.click(k) }
    let c = t.calls("navigator", "key");
    assert_eq!(c.iter().map(|c| c["key"].as_str().unwrap()).collect::<Vec<_>>(), ["up", "up", "select", "vol_up"]);
    assert_eq!(c[0], json!({ "room": 22, "key": "up", "action": "pulse", "check": false }));
}
#[test]
fn holding_a_key_starts_and_letting_go_stops() {
    let mut t = open();
    room(&mut t, "Theater");
    let at = t.h.get_by_label("Volume Down").rect().center();
    button(&mut t, at, true);
    t.h.step();
    std::thread::sleep(Duration::from_millis(450));
    t.h.step();
    t.h.step();
    assert_eq!(t.calls("navigator", "key").len(), 1);
    button(&mut t, at, false);
    t.settle();
    let all: Vec<_> = t.calls("navigator", "key").iter().map(|c| c["action"].as_str().unwrap().to_string()).collect();
    assert_eq!(all, ["start", "stop"]);
}
#[test]
fn letting_go_beside_a_held_key_still_stops_it() {
    let mut t = open();
    room(&mut t, "Theater");
    let at = t.h.get_by_label("Volume Down").rect().center();
    button(&mut t, at, true);
    std::thread::sleep(Duration::from_millis(450));
    t.h.step();
    t.h.step();
    button(&mut t, at - vec2(500.0, 0.0), false);
    t.settle();
    let all: Vec<_> = t.calls("navigator", "key").iter().map(|c| c["action"].as_str().unwrap().to_string()).collect();
    assert_eq!(all, ["start", "stop"]);
}
#[test]
fn the_keyboard_works_the_remote_after_a_click_on_it() {
    let mut t = open();
    room(&mut t, "Theater");
    t.key(Key::Num5);
    assert!(!t.asked("navigator", "key"), "only after a click on the remote");
    let r = t.h.get_by_label("Remote body").rect();
    click_at(&mut t, r.left_top() + vec2(6.0, 60.0));
    for k in [Key::ArrowUp, Key::ArrowLeft, Key::Enter, Key::Num5, Key::Backspace] { t.key(k) }
    assert!(kit::keys::backspace_taken(&t.h.ctx), "on a Mac Backspace stays Backspace here, or Back does nothing");
    assert_eq!(t.calls("navigator", "key").iter().map(|c| c["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["up", "left", "select", "5", "cancel"], "Back on the SR-260 is CANCEL");
    let shift = |t: &mut Bench, k: Key| { t.h.key_press_modifiers(Modifiers::SHIFT, k); t.settle() };
    t.key(Key::PageUp); t.key(Key::PageDown); shift(&mut t, Key::PageUp); shift(&mut t, Key::PageDown);
    assert_eq!(t.calls("navigator", "key")[5..].iter().map(|c| c["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["page_up", "page_down", "ch_up", "ch_down"]);
    // The Halo's Back is another command.
    t.click("Halo");
    let r = t.h.get_by_label("Remote body").rect();
    click_at(&mut t, r.left_top() + vec2(3.0, r.height() * 0.9));
    t.key(Key::Backspace);
    assert_eq!(t.calls("navigator", "key").last().unwrap()["key"], "back");
}
/// The remote is the last on the page: the middle has a button of the same name.
fn on_remote(t: &mut Bench, name: &str) { let n = t.h.get_all_by_label(name).count(); t.click_nth(name, n - 1) }
/// What the keys sent, in order.
fn sent(t: &mut Bench) -> Vec<String> { t.calls("navigator", "key").iter().map(|c| c["key"].as_str().unwrap().to_string()).collect() }
#[test]
fn the_list_of_the_sr260_is_worked_with_its_arrows() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("List");
    assert!(t.sees("Location") && t.sees("Watch on the screen") && t.sees("Lighting on the screen"), "{:?}", t.names());
    assert!(!t.sees("Find a key") && !t.sees("Comfort on the screen"), "no table of commands, and no menu that shows nothing here");
    t.click("Down");
    t.click("Select");
    // Watch is open. The third source, with the arrows; one too many stays on the last.
    for k in ["Down", "Down", "Down", "Down", "Up", "Select"] { t.click(k) }
    assert!(sent(&mut t).is_empty(), "the list moved, the room got nothing");
    assert_eq!(t.calls("navigator", "select"), [json!({ "room": 22, "device": 102, "kind": "watch" })]);
    // It is back on the room: the arrows go to what plays.
    t.click("Down");
    t.click("Select");
    assert_eq!(sent(&mut t), ["down", "select"]);
    // The way back in the list, and LIST closes it.
    t.click("List");
    t.click("Lighting on the screen");
    assert!(t.sees("Aisle Lights in the menu"));
    t.click("Back in the list");
    assert!(t.sees("Location"));
    t.click("List");
    assert!(!t.sees("Location"));
}
#[test]
fn the_sr260_changes_rooms_by_its_list() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("List");
    t.click("Location");
    if !t.sees("Use the remote in Kitchen") { let floor = t.names().into_iter().filter(|n| n.starts_with("Floor ")).collect::<Vec<_>>(); for f in floor { t.click(&f); if t.sees("Use the remote in Kitchen") { break } t.click("Back in the list") } }
    t.click("Use the remote in Kitchen");
    t.click("Back");
    let last = t.calls("navigator", "key").last().unwrap().clone();
    assert_eq!((&last["room"], &last["key"]), (&json!(21), &json!("cancel")));
}
#[test]
fn the_halo_works_the_lights_from_its_home() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("Halo");
    t.click("Lighting on the screen");
    t.click("Aisle Lights in the menu");
    assert_eq!(t.calls("navigator", "light").len(), 1);
    assert_eq!(t.calls("navigator", "light")[0]["id"], 205);
    t.click("Home");
    assert!(t.sees("Change Rooms") && !t.sees("Aisle Lights in the menu"));
    // The Kitchen has nothing to watch: its start does not offer it. The key still says so.
    room(&mut t, "Kitchen");
    assert!(!t.sees("Watch on the screen") && t.sees("Listen on the screen"));
    on_remote(&mut t, "Watch");
    assert!(t.sees("This room's menu shows nothing here"));
}
#[test]
fn the_touch_has_the_menus_and_says_what_it_does_not_have() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("Touch");
    assert!(t.sees("Watch on the screen") && t.sees("Listen on the screen") && t.sees("Lighting on the screen") && !t.sees("Shades on the screen"));
    assert!(t.sees("Favorites are only on the real remote"));
}
#[test]
fn a_room_that_is_off_still_takes_room_off() {
    let mut t = open();
    room(&mut t, "Living Room");
    let n = t.h.get_all_by_label("Turn the Room Off").count();
    t.click_nth("Turn the Room Off", n - 1);
    assert_eq!(t.calls("navigator", "room_off"), [json!({ "room": 20 })]);
    assert!(t.world().undo.titles().0.is_empty(), "there is nothing to bring back");
}
#[test]
fn a_look_only_system_says_why_a_source_does_nothing() {
    let mut r = tape();
    r.status["read_only"] = json!(true);
    let mut t = with(r);
    room(&mut t, "Theater");
    t.click("Halo");
    t.click("Watch on the screen");
    let n = t.h.get_all_by_label("Cable Box").count();
    let row = t.h.get_all_by_label("Cable Box").nth(n - 1).unwrap();
    assert!(row.accesskit_node().is_disabled(), "it does not look alive");
    let at = row.rect().center();
    click_at(&mut t, at);
    assert!(!t.asked("navigator", "select"));
    t.h.hover_at(at);
    for _ in 0..40 { t.h.step() }
    assert!(t.sees("This system is marked look only. File > Look Only allows changes again."));
}
/// The three buttons of the Halo say and send what the real one of this house does.
#[test]
fn the_halo_shows_the_names_of_the_real_one() {
    let halos = |_: &serde_json::Value| Ok(json!({ "remotes": [
        { "id": 900, "name": "Halo Remote", "room": 20, "room_name": "Theater", "buttons": [{ "name": "Movie", "key": "custom_3" }, { "name": "Pause All", "key": "custom_3" }, { "name": "Later", "key": null }] },
    ] }));
    let mut t = with(tape().on("navigator", "halos", halos));
    room(&mut t, "Theater");
    t.click("Halo");
    // The names come a moment after the remote.
    for _ in 0..100 { if t.sees("Movie") { break } std::thread::sleep(std::time::Duration::from_millis(10)); t.settle() }
    assert!(t.sees("Movie") && t.sees("Pause All") && !t.sees("Custom 1"));
    // Two buttons with the same command are still two buttons.
    on_remote(&mut t, "Movie");
    on_remote(&mut t, "Pause All");
    let sent = t.calls("navigator", "key");
    assert_eq!(sent.iter().map(|c| c["key"].clone()).collect::<Vec<_>>(), [json!("custom_3"), json!("custom_3")]);
    on_remote(&mut t, "Later");
    assert!(t.sees("Later sends nothing to the room"));
    assert_eq!(t.calls("navigator", "key").len(), 2);
    // Without a Halo in the project the buttons are the plain ones.
    let mut t = with(tape().on("navigator", "halos", |_| Ok(json!({ "remotes": [] }))));
    room(&mut t, "Theater");
    t.click("Halo");
    assert!(t.sees("Custom 1"));
    on_remote(&mut t, "Custom 1");
    assert_eq!(t.calls("navigator", "key")[0]["key"], "custom_1");
}
#[test]
fn what_was_said_goes_with_its_room() {
    let mut t = open();
    room(&mut t, "Theater");
    on_remote(&mut t, "Mute");
    assert!(t.sees("Mute sent"));
    room(&mut t, "Kitchen");
    assert!(!t.sees("Mute sent"));
}
#[test]
fn the_whole_remote_is_in_a_small_window() {
    for (w, h) in [(1440.0, 900.0), (1280.0, 800.0)] {
        let mut t = Bench::sized(ui_media::module(), tape(), w, h);
        t.world().show = 1;
        t.settle();
        room(&mut t, "Theater");
        for (which, last) in [("Halo", "0"), ("Touch", "Stop"), ("SR-260", "#")] {
            t.click(which);
            let r = t.h.get_by_label(last).rect();
            assert!(r.bottom() < h - 8.0, "{which} at {w}: {r:?}");
        }
    }
}
/// Clicking a key turns the keyboard on, like clicking the body, and the colour key counts for a digit typed.
#[test]
fn a_click_on_a_key_leaves_the_keyboard_on_the_remote() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("Info");
    for k in [Key::ArrowDown, Key::Enter] { t.key(k) }
    assert_eq!(sent(&mut t), ["info", "down", "select"]);
    t.click("List");
    t.key(Key::ArrowDown);
    t.key(Key::Enter);
    assert_eq!(sent(&mut t).len(), 3, "the list opened by its key takes the arrows at once");
    assert!(!t.sees("Location"), "Watch is open");
    t.click("Halo");
    t.click("Colors");
    t.key(Key::Num2);
    t.key(Key::Num2);
    assert_eq!(sent(&mut t)[3..], ["green", "2"]);
}
/// Moving in the list sends nothing, so it works without a room and on a look only system, with its own keys and with
/// the keyboard. The arrows never leave the remote for another control, where Enter opened the settings.
#[test]
fn the_list_is_worked_without_a_room_and_on_a_look_only_system() {
    for look in [false, true] {
        let mut r = tape();
        r.status["read_only"] = json!(look);
        let mut t = with(r);
        if look { room(&mut t, "Theater") }
        t.click("SR-260");
        t.click("List");
        assert!(t.sees("Location"));
        let n = t.h.get_all_by_label("Select").count();
        t.click_nth("Select", n - 1);
        assert!(!t.sees("Watch on the screen") && t.sees("Back in the list"), "SELECT opened Location: {:?}", t.names());
        t.click("List");
        for k in [Key::ArrowDown, Key::Enter, Key::ArrowUp, Key::Enter] { t.key(k) }
        assert!(t.sees("Remote body") && t.sees("Guide"), "{:?}", t.names());
        assert!(!t.asked("navigator", "key") && !t.asked("navigator", "select"));
    }
}
/// Held too long, SELECT picks once, and the room does not get the end of a press it never got the start of.
#[test]
fn select_held_in_the_list_sends_nothing() {
    let mut t = open();
    room(&mut t, "Theater");
    on_remote(&mut t, "Watch");
    assert!(t.sees("Back in the list"));
    let at = t.h.get_by_label("Select").rect().center();
    button(&mut t, at, true);
    t.h.step();
    std::thread::sleep(Duration::from_millis(450));
    for _ in 0..3 { t.h.step() }
    button(&mut t, at, false);
    t.settle();
    assert!(sent(&mut t).is_empty(), "{:?}", sent(&mut t));
    assert_eq!(t.calls("navigator", "select").len(), 1);
}
/// The word about a key leaves the title of the list and the way back in sight.
#[test]
fn what_was_said_does_not_cover_the_title_of_the_list() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("List");
    on_remote(&mut t, "Mute");
    let (word, back) = (t.h.get_by_label("Mute sent").rect(), t.h.get_by_label("Back in the list").rect());
    assert!(word.top() >= back.bottom(), "{word:?} {back:?}");
}
#[test]
fn an_arrow_right_after_the_click_stays_on_the_remote() {
    let mut t = open();
    room(&mut t, "Theater");
    let r = t.h.get_by_label("Remote body").rect();
    let at = r.left_top() + vec2(6.0, 60.0);
    // No frame between the click and the key: the arrow once walked the focus to the SR-260 / Halo switch.
    button(&mut t, at, true);
    button(&mut t, at, false);
    for k in [Key::ArrowUp, Key::Enter, Key::Num5, Key::ArrowLeft, Key::Enter] { t.h.key_press(k); t.h.step() }
    t.settle();
    assert_eq!(t.calls("navigator", "key").iter().map(|c| c["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["up", "select", "5", "left", "select"]);
    assert!(t.sees("Guide") && !t.sees("Colors"), "it is still the SR-260, not the Halo");
}
#[test]
fn both_remotes_and_no_room() {
    let mut t = open();
    t.click("Up");
    assert!(!t.asked("navigator", "key"), "no room is selected");
    room(&mut t, "Living Room");
    t.click("Halo");
    // Its screen starts with the room; Watch lists the sources.
    assert!(t.sees("Change Rooms") && t.sees("Lighting on the screen"));
    t.click("Watch on the screen");
    let n = t.h.get_all_by_label("Streaming Box").count();
    t.click_nth("Streaming Box", n - 1);
    assert_eq!(t.calls("navigator", "select"), [json!({ "room": 20, "device": 101, "kind": "watch" })]);
    t.click("7");
    let last = |t: &mut Bench| t.calls("navigator", "key").last().unwrap()["key"].clone();
    assert_eq!(last(&mut t), "7");
    // The colour key turns 2, 4, 6 and 8 into the coloured keys, for one press.
    let custom = t.names().into_iter().filter(|n| n.starts_with("Custom")).collect::<Vec<_>>();
    assert_eq!(custom.len(), 3, "{custom:?}");
    t.click("4");
    assert_eq!(last(&mut t), "4");
    t.click("Colors");
    assert!(!t.sees("4"));
    t.click("Red");
    assert_eq!(last(&mut t), "red");
    t.click("4");
    assert_eq!(last(&mut t), "4");
    // The Touch has a screen to tap in place of the digits and the custom buttons.
    t.click("Touch");
    // Another room, picked on the remote itself: the keys go there from then on.
    t.click("Start of the screen");
    t.click("Change Rooms");
    t.click("Use the remote in Kitchen");
    t.click("Guide");
    assert_ne!(t.calls("navigator", "key").last().unwrap()["room"], 20);
    assert!(t.sees("Guide") && t.sees("Voice") && !t.sees("Colors") && !t.sees("7") && !t.names().iter().any(|n| n.starts_with("Custom")));
}
#[test]
fn the_list_of_all_keys_sends_what_no_remote_has() {
    let mut t = open();
    room(&mut t, "Theater");
    t.click("All keys and their commands");
    t.fill("Find a key", "eject");
    t.click("Send Eject");
    assert_eq!(t.calls("navigator", "key").last().unwrap()["key"], "eject");
    for (find, id) in [("Watch button", "watch"), ("Listen button", "listen"), ("Play toggle", "play_toggle"), ("Mute off", "mute_off")] {
        t.fill("Find a key", find);
        t.click(&format!("Send {find}"));
        assert_eq!(t.calls("navigator", "key").last().unwrap()["key"], id);
    }
}

/// A room with everything that is not a light: as `navigator/rooms` answers it.
fn home(more: impl FnOnce(Recording) -> Recording) -> Bench {
    let words = |open: &str, closed: &str, to_open: &str, to_close: &str, tells: &str, alarm: bool, way_in: bool| json!({ "open": open, "closed": closed, "to_open": to_open, "to_close": to_close, "tells": tells, "alarm": alarm, "way_in": way_in });
    let others = json!([
        { "id": 10, "name": "Front Door", "kind": "lock", "proxy": "lock", "lock": "locked", "battery": "warning", "last": "Locked by Control4" },
        { "id": 11, "name": "Garage Door", "kind": "relay", "proxy": "relaycontact_garagedoor_c4", "closed": true, "words": words("Open", "Closed", "Open", "Close", "open", false, true) },
        { "id": 12, "name": "Fireplace", "kind": "relay", "proxy": "relaysingle_gasfireplace_c4", "closed": false, "words": words("Off", "On", "Turn off", "Turn on", "closed", false, false) },
        { "id": 13, "name": "Side Door Strike", "kind": "relay", "proxy": "relaysingle_doorlock_c4", "closed": false, "words": words("Locked", "Unlocked", "Lock", "Unlock", "closed", false, true) },
        { "id": 14, "name": "Hall Motion", "kind": "sensor", "proxy": "contactsingle_motionsensor_c4", "closed": true, "words": words("Motion", "No motion", "", "", "open", false, false) },
        { "id": 15, "name": "Kitchen Smoke", "kind": "sensor", "proxy": "contactsingle_smokedetector_c4", "closed": true, "words": words("Smoke", "Clear", "", "", "open", true, false) },
        { "id": 16, "name": "Big Shade", "kind": "shade", "proxy": "blind", "level": 0, "target": 0, "opening": false, "closing": false, "can": { "level": true, "stop": true, "low": 0, "high": 100 } },
        { "id": 17, "name": "Old Blind", "kind": "shade", "proxy": "blindv2", "level": 100, "can": { "level": false, "stop": false, "low": 0, "high": 100 } },
        { "id": 18, "name": "House Alarm", "kind": "security", "proxy": "security", "state": "DISARMED_READY", "armed": "", "text": "", "trouble": "", "alarm": "", "arm_failed": "", "delay": 0, "open_zones": 0, "can": { "arm": ["Home", "Away"], "code_to_arm": false } },
        { "id": 19, "name": "Alarm Panel", "kind": "security", "proxy": "securitypanel", "can": { "arm": ["Home"], "code_to_arm": false } },
    ]);
    let watch: serde_json::Map<String, Value> = [(10, 1, "lock"), (10, 2, "last"), (11, 1, "closed"), (12, 1, "closed"), (14, 1, "closed"), (15, 1, "closed"), (16, 1, "level"), (16, 2, "target"), (16, 3, "opening"), (18, 1, "state"), (18, 2, "open_zones"), (18, 3, "armed"), (18, 4, "delay")]
        .iter().map(|(d, v, f)| (format!("{d}:{v}"), json!({ "group": "other", "id": d, "room": 50, "field": f }))).collect();
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "lights": [], "climate": [], "fans": [], "others": others, "av": {} }], "watch": watch });
    let mut r = tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", |_| Ok(json!({ "watch": [], "listen": [] })));
    for op in ["shade", "shades_all", "lock", "relay", "alarm"] { r = r.on("navigator", op, |_| Ok(json!({ "sent": "X", "confirmed": true }))) }
    let mut t = with(more(r));
    room(&mut t, "Porch");
    t
}
/// The words on the row of a thing, right of its name.
fn row_has(t: &Bench, name: &str, text: &str) -> bool {
    let rows: Vec<_> = t.h.get_all_by_label(name).map(|n| n.rect()).collect();
    t.h.query_all_by_label(text).any(|n| rows.iter().any(|r| (n.rect().center().y - r.center().y).abs() < 12.0 && n.rect().left() > r.left()))
}

#[test]
fn a_door_is_unlocked_only_after_a_question_and_locked_at_once() {
    let mut t = home(|r| r);
    assert!(row_has(&t, "Front Door", "Locked by Control4"));
    t.click("Unlock...");
    assert!(t.calls("navigator", "lock").is_empty(), "it asks first");
    t.key(Key::Escape);
    assert!(t.calls("navigator", "lock").is_empty());
    t.click("Unlock...");
    t.click("Unlock");
    assert_eq!(t.calls("navigator", "lock"), [json!({ "id": 10, "locked": false })]);
    event(&mut t, 10, 1, "unlocked");
    event(&mut t, 10, 2, "Unlocked by Control4");
    assert!(row_has(&t, "Front Door", "Unlocked by Control4") && t.sees("Lock"), "the row follows the lock, and offers the other way");
    // The table of the whole house tells it too.
    event(&mut t, 11, 1, "0");
    room(&mut t, "Whole house");
    let rows: Vec<String> = t.h.root().children_recursive().filter_map(|n| n.accesskit_node().description()).collect();
    assert!(rows.iter().any(|d| d.contains("Front Door unlocked, Garage Door")), "{rows:?}");
}
#[test]
fn a_garage_door_asks_before_it_opens_and_says_open_until_it_is_down() {
    let mut t = home(|r| r.on("navigator", "relay", |_| Ok(json!({ "sent": "CLOSE", "confirmed": false, "note": "Sent. Its sensor does not say \"closed\" yet." }))));
    t.click("Open...");
    assert!(t.calls("navigator", "relay").is_empty());
    // The button of the question is the last one: it lies on top.
    let n = t.h.get_all_by_label("Open").count();
    t.click_nth("Open", n - 1);
    assert_eq!(t.calls("navigator", "relay"), [json!({ "id": 11, "move": "open" })]);
    event(&mut t, 11, 1, "0");
    assert!(row_has(&t, "Garage Door", "Open"));
    // Closing needs no question. What it says stays what the sensor says.
    t.click("Close");
    assert_eq!(t.calls("navigator", "relay").last().unwrap(), &json!({ "id": 11, "move": "close" }));
    assert!(row_has(&t, "Garage Door", "Open"));
    event(&mut t, 11, 1, "1");
    assert!(row_has(&t, "Garage Door", "Closed"));
}
#[test]
fn a_fireplace_is_a_switch_and_a_strike_is_unlocked_by_closing() {
    let mut t = home(|r| r);
    let at = t.h.get_all_by_label("Fireplace").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    click_at(&mut t, at);
    assert_eq!(t.calls("navigator", "relay"), [json!({ "id": 12, "move": "close" })], "closed is on");
    assert!(row_has(&t, "Side Door Strike", "Locked"));
    let rows = t.h.get_all_by_label("Side Door Strike").map(|n| n.rect().center().y).next().unwrap();
    let at = t.h.get_all_by_label("Unlock...").map(|n| n.rect().center()).find(|p| (p.y - rows).abs() < 12.0).unwrap();
    click_at(&mut t, at);
    t.click("Unlock");
    assert_eq!(t.calls("navigator", "relay").last().unwrap(), &json!({ "id": 13, "move": "close" }));
}
#[test]
fn sensors_and_shades_say_how_they_are() {
    let mut t = home(|r| r);
    assert!(row_has(&t, "Hall Motion", "No motion") && row_has(&t, "Kitchen Smoke", "Clear"));
    event(&mut t, 14, 1, "0");
    event(&mut t, 15, 1, "0");
    assert!(row_has(&t, "Hall Motion", "Motion") && row_has(&t, "Kitchen Smoke", "Smoke"));
    assert!(row_has(&t, "Big Shade", "Closed") && row_has(&t, "Old Blind", "Open") && t.sees("1 of 2 open"));
    t.click("Open Big Shade");
    assert_eq!(t.calls("navigator", "shade"), [json!({ "id": 16, "move": "open" })]);
    event(&mut t, 16, 2, "100");
    event(&mut t, 16, 3, "1");
    assert!(row_has(&t, "Big Shade", "Opening") && row_has(&t, "Big Shade", "100%"), "the slider stands where the shade goes");
    // One that cannot be stopped or set to a level has no such button.
    assert!(t.h.query_by_label("Stop Old Blind").is_none() && t.h.query_by_label("Old Blind level").is_none() && t.h.query_by_label("Stop Big Shade").is_some());
    t.click("Close all");
    assert_eq!(t.calls("navigator", "shades_all"), [json!({ "room": 50, "move": "close" })]);
}
#[test]
fn the_alarm_takes_the_code_once_and_forgets_it() {
    let mut t = home(|r| r);
    assert!(t.sees("Disarmed") && t.sees("Alarm Panel"), "the panel itself stands under the other things");
    t.click("Arm Away");
    assert_eq!(t.calls("navigator", "alarm"), [json!({ "id": 18, "arm": "Away", "bypass": false })]);
    event(&mut t, 18, 4, "30");
    event(&mut t, 18, 1, "EXIT_DELAY");
    assert!(t.sees("Arming, 30 s left"));
    event(&mut t, 18, 3, "Away");
    event(&mut t, 18, 1, "ARMED");
    assert!(t.sees("Armed: Away"));
    // Without a code nothing is sent, and the page says what is missing.
    assert!(t.sees("Type the code first."));
    t.click("Disarm");
    assert_eq!(t.calls("navigator", "alarm").len(), 1);
    t.click("Code");
    t.h.event(Event::Text("4711".into()));
    t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("navigator", "alarm").last().unwrap(), &json!({ "id": 18, "disarm": true, "user_code": "4711" }));
    t.settle();
    t.click("Disarm");
    assert_eq!(t.calls("navigator", "alarm").len(), 2, "the code is gone");
    event(&mut t, 18, 2, "2");
    event(&mut t, 18, 1, "DISARMED_NOT_READY");
    assert!(t.sees("Disarmed, 2 zones open") && t.sees("Leave the open zones out"));
}
/// The same room with a volume that takes a level.
fn loud(volume: i64, r: impl FnOnce(Recording) -> Recording) -> Bench {
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "av": { "selected": 70, "video": 70, "audio": 70, "volume": volume, "muted": false, "discrete_volume": true } }], "watch": {} });
    let mut t = with(r(tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", |_| Ok(json!({})))));
    room(&mut t, "Porch");
    t
}
/// A room with a fan of four speeds, a keypad and something that plays.
fn den(speed: i64, volume: i64, muted: i64, r: impl FnOnce(Recording) -> Recording) -> Bench {
    let watch = json!({ "60:1": { "kind": "fan", "id": 60, "room": 50, "field": "on", "conv": "bool" }, "60:2": { "kind": "fan", "id": 60, "room": 50, "field": "speed", "conv": "int" }, "50:1": { "kind": "av", "id": 50, "room": 50, "field": "volume", "conv": "int" } });
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "lights": [], "climate": [], "fans": [{ "id": 60, "name": "Ceiling Fan", "on": speed > 0, "speed": speed, "speeds": 4 }],
        "others": [{ "id": 64, "name": "Guest Keypad", "kind": "keypad", "proxy": "keypad_proxy", "buttons": [{ "id": 0, "name": "Welcome" }, { "id": 2, "name": "Cans" }] }],
        "av": { "selected": 70, "video": 70, "audio": 70, "volume": volume, "muted": muted > 0 } }], "watch": watch });
    let mut t = with(r(tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", |_| Ok(json!({}))).on("navigator", "keypad", |_| Ok(json!({ "sent": "X", "confirmed": null, "note": "\"Welcome\" pressed." })))));
    room(&mut t, "Porch");
    t
}
#[test]
fn undo_gives_a_fan_the_speed_it_had() {
    // From off, "faster" is speed 1. One step down from there would be full speed: the fan starts over.
    let mut t = den(0, 30, 0, |r| r);
    t.click("Ceiling Fan faster");
    assert_eq!(t.calls("navigator", "fan"), [json!({ "id": 60, "step": "up" })]);
    undo(&mut t);
    assert_eq!(t.calls("navigator", "fan").last().unwrap(), &json!({ "id": 60, "speed": 0 }));
    let mut t = den(3, 30, 0, |r| r.on("navigator", "fan", |_| Ok(json!({ "sent": "OFF", "confirmed": true, "undo": [{ "op": "fan", "args": { "id": 60, "speed": 3 } }] }))));
    t.click_nth("Ceiling Fan", 1);
    assert_eq!(t.calls("navigator", "fan"), [json!({ "id": 60, "on": false })]);
    undo(&mut t);
    assert_eq!(t.calls("navigator", "fan").last().unwrap(), &json!({ "id": 60, "speed": 3 }), "on alone would give it another speed");
}
#[test]
fn a_fan_at_its_end_has_a_grey_button() {
    let mut t = den(4, 30, 0, |r| r);
    t.click("Ceiling Fan faster");
    assert!(!t.asked("navigator", "fan"));
    t.click("Ceiling Fan slower");
    assert_eq!(t.calls("navigator", "fan"), [json!({ "id": 60, "step": "down" })]);
    let mut t = den(1, 30, 0, |r| r);
    t.click("Ceiling Fan slower");
    assert!(!t.asked("navigator", "fan"), "off is the switch's");
}
#[test]
fn a_volume_without_a_level_stays_and_undo_says_so() {
    let mut t = den(0, -1, 0, |r| r);
    t.click("Ceiling Fan faster");
    t.click("Volume up one step");
    undo(&mut t);
    assert_eq!(t.calls("navigator", "fan").len(), 1, "the older step is not taken back in its place");
    assert!(t.names().iter().any(|n| n.starts_with("The last change stays: the volume of Porch (cannot be undone: change it in its room). Undo again takes back")), "{:?}", t.names());
    undo(&mut t);
    assert_eq!(t.calls("navigator", "fan").len(), 2);
}
#[test]
fn muted_is_said_beside_the_volume() {
    assert!(den(0, 30, 1, |r| r).sees("Muted"));
    assert!(!den(0, 30, 0, |r| r).sees("Muted"));
}
#[test]
fn a_keypad_is_pressed_from_the_room() {
    let mut t = den(0, 30, 0, |r| r);
    t.click("Press Welcome on Guest Keypad");
    assert_eq!(t.calls("navigator", "keypad"), [json!({ "id": 64, "button": 0 })]);
    undo(&mut t);
    assert_eq!(t.calls("navigator", "keypad").len(), 1, "what it started is not taken back");
}
#[test]
fn a_menu_nobody_made_yet_is_only_made_when_asked() {
    let made = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (a, b) = (made.clone(), made);
    use std::sync::atomic::Ordering::SeqCst;
    let mut t = den(0, 30, 0, |r| r.on("navigator", "settings", move |_| Ok(json!({ "settings_read": true, "menus": [{ "key": "channels", "label": "Channels", "unmade": !a.load(SeqCst), "visible": 0, "total": 0, "devices": [] }] })))
        .on("navigator", "menu_make", move |_| { b.store(true, SeqCst); Ok(json!({ "confirmed": true })) }));
    click_tab(&mut t);
    assert!(t.sees("Channels is not made yet") && !t.asked("navigator", "menu_make"), "{:?}", t.names());
    t.click("Make This Menu");
    assert_eq!(t.calls("navigator", "menu_make"), [json!({ "room": 50, "menu": "channels" })]);
    assert!(!t.sees("Channels is not made yet"));
}
#[test]
fn a_refused_code_can_be_typed_again_at_once() {
    let mut t = home(|r| r.on("navigator", "alarm", |a| if a["user_code"] == "1234" { Ok(json!({ "confirmed": true })) } else { Err(AreaError::not_confirmed("The panel did not take the code.")) }));
    event(&mut t, 18, 1, "ARMED");
    t.click("Code");
    t.h.event(Event::Text("9999".into())); t.settle();
    t.key(Key::Enter);
    t.settle();
    t.h.event(Event::Text("1234".into())); t.settle();
    t.key(Key::Enter);
    assert_eq!(t.calls("navigator", "alarm").last().unwrap()["user_code"], "1234");
}
#[test]
fn the_word_about_a_wrong_code_goes_when_the_alarm_is_off() {
    const NO: &str = "The panel did not take the code.";
    let mut t = home(|r| r.on("navigator", "alarm", |a| if a["user_code"] == "1234" { Ok(json!({ "confirmed": true })) } else { Err(AreaError::not_confirmed(NO)) }));
    event(&mut t, 18, 1, "ARMED");
    let wrong = |t: &mut Bench| { t.click("Code"); t.h.event(Event::Text("9999".into())); t.settle(); t.key(Key::Enter); t.settle() };
    wrong(&mut t);
    assert_eq!(t.h.get_all_by_label(NO).count(), 1, "on the card of the alarm, not in a message beside it as well");
    t.h.event(Event::Text("1234".into())); t.settle();
    t.key(Key::Enter);
    t.settle();
    assert!(!t.sees(NO), "{:?}", t.names());
    // Disarmed at the wall in the meantime: it is not true any more either.
    wrong(&mut t);
    assert!(t.sees(NO));
    event(&mut t, 18, 1, "DISARMED_READY");
    assert!(!t.sees(NO) && t.sees("Disarmed"));
}
#[test]
fn undo_of_a_step_never_goes_to_a_level_the_device_did_not_have() {
    let says = |level: i64| move |r: Recording| r.on("navigator", "volume", move |_| Ok(json!({ "sent": "X", "confirmed": true, "state": { "room": 50, "volume": level } })));
    // It showed 40 and its receiver was at 24: after "up" it says 26. Back is one step down, not 40.
    let mut t = loud(40, says(26));
    t.click("Volume up one step");
    undo(&mut t);
    assert_eq!(t.calls("navigator", "volume").last().unwrap(), &json!({ "room": 50, "step": "down" }));
    let mut t = loud(40, says(42));
    t.click("Volume up one step");
    undo(&mut t);
    assert_eq!(t.calls("navigator", "volume").last().unwrap(), &json!({ "room": 50, "level": 40 }));
}
#[test]
fn volume_and_mute_of_the_remote_are_taken_back() {
    let mut t = loud(40, |r| r);
    t.click("Volume Up");
    t.click("Mute");
    // The first of that name is the speaker of the page; the keys of the remote go out as keys.
    assert_eq!(t.calls("navigator", "key")[0]["key"], "vol_up");
    undo(&mut t);
    assert_eq!(t.calls("navigator", "mute").last().unwrap(), &json!({ "room": 50, "on": false }));
    undo(&mut t);
    assert_eq!(t.calls("navigator", "volume"), [json!({ "room": 50, "step": "down" })]);
    // At the top nothing moved, so there is nothing to take back.
    let mut t = loud(100, |r| r);
    t.click("Volume Up");
    assert!(t.world().undo.next_undo().is_none());
    // A key that is not about the sound is no step.
    t.click("Guide");
    assert!(t.world().undo.next_undo().is_none());
}
#[test]
fn a_look_only_system_shows_the_room_and_takes_nothing() {
    let mut t = den(2, 30, 0, |mut r| { r.status["read_only"] = json!(true); r });
    assert!(t.sees("This system is marked look only. File > Look Only allows changes again.") && t.sees("30%"));
    for b in ["Ceiling Fan faster", "Press Welcome on Guest Keypad", "Volume up one step", "Volume Up", "Guide"] { t.click(b) }
    for op in ["fan", "keypad", "volume", "key"] { assert!(!t.asked("navigator", op), "{op}") }
}

// ---- what plays, favorites, cameras and silent things ----

const NOW: i64 = 4_294_966_299;
const SESSIONS: i64 = 4_294_966_298;
/// The Theater with the two own entries of the Listen menu, and the session list as the agent answers it.
fn plays(list: Value) -> Recording {
    tape().on("navigator", "sources", |_| Ok(json!({ "watch": [], "watch_own": [], "listen": [{ "id": 107, "name": "Music Service", "kind": "av", "proxy": "media_service" }], "listen_own": [{ "id": NOW, "name": "Now Playing" }, { "id": SESSIONS, "name": "Sessions" }, { "id": 5, "name": "Stations" }], "listen_also": ["Now Playing", "Sessions", "Stations"], "menus_read": true })))
        .on("agents", "media_sessions", move |_| Ok(list.clone()))
        .on("agents", "session_set", |a| Ok(json!({ "undo": [{ "op": "session_set", "args": { "session_id": a["session_id"], "room_id": a["room_id"], "plays": !a["plays"].as_bool().unwrap_or(false) } }] })))
        .on("agents", "sessions_off", |_| Ok(json!({ "sent": true })))
}
fn two(more: Value) -> Value {
    let seat = |id: i64, name: &str| json!({ "id": id, "name": name, "volume": 30, "takes_number": true, "muted": false });
    json!({ "agent_id": 9, "limit": 70, "seen": true, "sessions": [
        { "id": 1, "device_id": 107, "device": "Music Service", "title": "Morning Jazz", "artist": "Trio", "volume": 30, "takes_number": true, "muted": false, "rooms": [seat(22, "Theater"), seat(20, "Living Room")], "more": more },
        { "id": 2, "device_id": 106, "device": "FM Tuner", "title": "News", "artist": "", "volume": 20, "takes_number": true, "muted": false, "rooms": [seat(23, "Guest Room")], "more": [] }] })
}
#[test]
fn now_playing_and_sessions_open_and_take_rooms() {
    let mut t = with(plays(two(json!([{ "id": 21, "name": "Kitchen" }]))));
    room(&mut t, "Theater");
    assert!(t.sees("Now Playing") && t.sees("Sessions"), "{:?}", t.names());
    t.click("Now Playing");
    assert!(t.sees("Now Playing in Theater") && t.sees("Morning Jazz") && !t.sees("News"), "only what plays here: {:?}", t.names());
    t.click("Take Living Room away");
    assert_eq!(t.calls("agents", "session_set"), [json!({ "session_id": 1, "room_id": 20, "plays": false })]);
    undo(&mut t);
    assert_eq!(t.calls("agents", "session_set")[1], json!({ "session_id": 1, "room_id": 20, "plays": true }));
    t.click("Add a room");
    let kitchen = t.h.get_all_by_label("Kitchen").count();
    t.click_nth("Kitchen", kitchen - 1);
    assert_eq!(t.calls("agents", "session_set")[2], json!({ "session_id": 1, "room_id": 21, "plays": true }));
    // All of the house, and the last room cannot go.
    t.click("All sessions");
    assert!(t.sees("News") && t.sees("Morning Jazz"));
    let n = t.calls("agents", "session_set").len();
    t.click("Take Guest Room away");
    assert_eq!(t.calls("agents", "session_set").len(), n, "it is the last room of that session");
    // Off asks first: nothing starts it again.
    t.click("Turn off...");
    assert!(!t.asked("agents", "sessions_off"));
    t.click("Turn off");
    assert_eq!(t.calls("agents", "sessions_off"), [json!({ "session_id": 1 })]);
}
#[test]
fn no_room_can_join_says_why_and_goes_on() {
    let mut t = with(plays(two(json!([]))));
    room(&mut t, "Theater");
    t.click("Now Playing");
    assert!(t.sees("The controller names no other room that can join. Just after the start it needs a moment for that."), "{:?}", t.names());
    t.click("Try another room...");
    let kitchen = t.h.get_all_by_label("Kitchen").count();
    t.click_nth("Kitchen", kitchen - 1);
    assert!(!t.asked("agents", "session_set"), "it asks first");
    t.click("Try it");
    assert_eq!(t.calls("agents", "session_set"), [json!({ "session_id": 1, "room_id": 21, "plays": true })]);
}
#[test]
fn without_the_agent_it_can_be_added() {
    let mut t = with(plays(json!({})).on("agents", "media_sessions", |_| Err(AreaError::new(404, "not_found", "This project has no Media Sessions agent. Add it first."))).on("agents", "agent_add", |_| Ok(json!({ "id": 9 }))));
    room(&mut t, "Theater");
    t.click("Sessions");
    t.click("Add the agent");
    assert_eq!(t.calls("agents", "agent_add"), [json!({ "name": "Media Sessions", "file": "control4_agent_media_sessions.c4i" })]);
}
#[test]
fn favorites_are_shown_and_written_only_after_a_question() {
    let r = tape().on("navigator", "favorites", |_| Ok(json!({ "room": 22, "known": true, "favorites": [{ "name": "Movie Night", "path": "scenes/33", "type": "" }] })))
        .on("agents", "access", |_| Ok(json!({ "active": true, "locks": [{ "key": "favorites", "value": "Locked" }] })))
        .on("agents", "access_set", |_| Ok(json!({ "undo": [{ "op": "access_set", "args": { "key": "favorites", "value": "Locked" } }] })))
        .on("agents", "favorites", |_| Ok(json!({ "note": "Sent. The controller does not report this: look at a touch screen." })));
    let mut t = with(r);
    room(&mut t, "Theater");
    t.click("Favorites of this room, and how a customer sets one");
    assert!(t.sees("Movie Night") && t.sees("4. Choose \"Add to Favorites\". It now stands on the first page of the room."), "{:?}", t.names());
    t.click("Let them change favorites...");
    assert!(!t.asked("agents", "access_set"));
    t.click("Unlock");
    assert_eq!(t.calls("agents", "access_set"), [json!({ "key": "favorites", "value": "Unlocked" })]);
    undo(&mut t);
    assert_eq!(t.calls("agents", "access_set")[1]["value"], "Locked");
    t.click("Put on every room...");
    assert!(!t.sees("Add these favorites to every room?"), "nothing is picked yet");
    t.click("Lighting");
    t.click("Put on every room...");
    assert!(!t.asked("agents", "favorites"), "it asks first");
    t.click("Add");
    assert_eq!(t.calls("agents", "favorites"), [json!({ "add": ["lights"] })]);
}
/// Presses while one is on its way: they go together, in order, and never into another room.
#[test]
fn a_fast_finger_does_not_wait_for_every_key() {
    let mut t = with(tape().slow("navigator", "key"));
    room(&mut t, "Theater");
    for k in ["Up", "Up", "Select", "Down"] { t.click(k) }
    t.answer("navigator", "key");
    assert_eq!(t.calls("navigator", "key"), [json!({ "room": 22, "key": "up", "action": "pulse", "check": false })], "the first goes at once and alone");
    t.answer("navigator", "key");
    let c = t.calls("navigator", "key");
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!(c[1], json!({ "room": 22, "keys": ["up", "select", "down"] }));
}
#[test]
fn a_switch_stays_where_it_was_put_until_the_light_reports_and_goes_back_when_refused() {
    let on = |t: &Bench| t.h.get_all_by_label("Island Pendants").any(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
    let flip = |t: &mut Bench| { let at = t.h.get_all_by_label("Island Pendants").map(|n| n.rect().center()).max_by(|a, b| a.x.total_cmp(&b.x)).unwrap(); click_at(t, at) };
    let mut t = open();
    room(&mut t, "Kitchen");
    flip(&mut t);
    assert!(on(&t), "the controller said yes and the light has not reported yet");
    let mut t = with(tape().on("navigator", "light", |_| Err(AreaError::new(502, "failed", "The light did not answer."))));
    room(&mut t, "Kitchen");
    flip(&mut t);
    assert!(!on(&t));
}
#[test]
fn a_silent_thing_leads_to_its_address() {
    let mut t = porch(|_| Ok(json!({})), "");
    t.click("Not identified yet");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::OpenItem { area: "connections", id: 85 })) && t.world().sent.iter().any(|m| matches!(m, Msg::Show("connections"))));
}
#[test]
fn a_project_without_rooms_leads_to_where_they_are_made() {
    let mut t = with(tape().on("navigator", "rooms", |_| Ok(json!({ "rooms": [], "watch": {} }))));
    t.click("Add rooms in System Design");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Show("system"))));
}
/// The porch with the camera at `address` in the project, and a scan that found it somewhere else.
fn moved(address: &'static str, has_sign_in: bool, picture: impl Fn(&Value) -> area::AreaResult + Send + Sync + 'static) -> Bench {
    let others = json!([{ "id": 105, "driver": 104, "name": "Gate Camera", "kind": "camera", "proxy": "camera" }]);
    let answer = json!({ "rooms": [{ "id": 50, "name": "Porch", "place": ["House", "Main"], "floor": "Main", "lights": [], "climate": [], "fans": [], "others": others, "av": {} }], "watch": {} });
    let mut t = with(tape().on("navigator", "rooms", move |_| Ok(answer.clone())).on("navigator", "sources", |_| Ok(json!({})))
        .on("navigator", "camera", move |_| Ok(json!({ "address": address, "has_sign_in": has_sign_in, "user": "house" })))
        .on("navigator", "camera_sign_in", |_| Ok(json!({ "id": 105, "signed_in": true, "user": "house" })))
        .on("net", "camera_picture", picture)
        .on("net", "device", |_| Ok(json!({ "camera_user": "installer" })))
        .on("net", "devices", |_| Ok(json!({ "devices": [{ "id": 1, "ip": "192.0.2.30", "name": "Gate", "maker": "Luma", "kind": "camera", "mark": "" }, { "id": 2, "ip": "192.0.2.20", "kind": "camera", "mark": "gone" }] })))
        .on("net", "project_check", move |_| Ok(json!({ "lines": [{ "device_id": 105, "result": if address.is_empty() { "none" } else { "moved" }, "now": if address.is_empty() { "" } else { "192.0.2.30" }, "row": 1, "maybe": [] }], "extra": if address.is_empty() { json!([1]) } else { json!([]) } })))
        .on("connections", "network", |_| Ok(json!({ "rows": [{ "device_id": 85, "binding_id": 6001, "network": "ip", "identified": true, "address": "192.0.2.5", "ip": "192.0.2.5", "device_name": "Bridge" }] })))
        .on("system", "set_setup", |a| Ok(json!({ "undo": [{ "op": "set_setup", "args": { "id": a["id"], "key": a["key"], "value": "192.0.2.20" } }] }))));
    room(&mut t, "Porch");
    t.click("Show picture");
    t
}
#[test]
fn a_camera_that_moved_gets_its_new_address_with_one_click() {
    let mut t = moved("192.0.2.20", false, |a| if a["address"] == "192.0.2.20" { Err(AreaError::new(504, "timeout", "The camera does not answer.")) } else { Ok(json!({ "data": "" })) });
    t.wait_for("It answers at 192.0.2.30 now.");
    let asked = t.calls("net", "project_check");
    assert_eq!(asked[0]["entries"].as_array().unwrap().len(), 2, "the whole project is told, or it would be offered what belongs to another line: {asked:?}");
    assert!(!t.asked("system", "set_setup"));
    t.click("Use 192.0.2.30");
    assert_eq!(t.calls("system", "set_setup"), [json!({ "id": 105, "key": "camera.address", "value": "192.0.2.30" })]);
    undo(&mut t);
    assert_eq!(t.calls("system", "set_setup")[1]["value"], "192.0.2.20");
}
#[test]
fn a_camera_without_an_address_is_picked_from_the_scan() {
    let mut t = moved("", false, |_| Ok(json!({})));
    t.wait_for("Gate, Luma");
    t.click("Use 192.0.2.30");
    assert_eq!(t.calls("system", "set_setup")[0]["value"], "192.0.2.30");
    assert!(!t.asked("net", "camera_picture"), "the project still has no address by its own words");
}
#[test]
fn the_sign_in_of_the_project_is_tried_once() {
    let mut t = moved("192.0.2.20", true, |_| Err(AreaError::new(401, "sign_in_refused", "The camera refused the sign-in.")));
    t.wait_for("Sign in...");
    std::thread::sleep(Duration::from_millis(50));
    t.settle();
    assert_eq!((t.calls("navigator", "camera_sign_in").len(), t.calls("net", "camera_picture").len()), (1, 2), "a camera that locks after wrong tries is not asked again");
}
#[test]
fn another_user_name_than_the_project_is_said() {
    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let mut t = moved("192.0.2.20", true, |_| Ok(json!({ "data": DOT })));
    t.wait_for("This program signs in as installer, the project as house. If touch screens show no picture, the one in the project is wrong.");
}

/// In a window of 900 x 600 nothing is cut off at the right, and nothing lies on something else.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut t = Bench::sized(ui_media::module(), tape(), area::testing::SMALL.0, area::testing::SMALL.1);
    t.world().show = 1;
    t.settle();
    let cut = t.cut_anywhere(&[&[], &["Kitchen"], &["Theater"]]);
    assert!(cut.is_empty(), "{cut:#?}");
}
