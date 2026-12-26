//! A double-click on a device opens what works it; a camera shows its picture.
use area::record::Recording;
use area::testing::Bench;
use area::{Value, json};

/// One pixel, as a camera would send it.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn house() -> Value {
    json!({ "watch": {}, "rooms": [
        { "id": 30, "name": "Kitchen", "place": ["Home"], "lights": [{ "id": 216, "name": "Island Pendants", "on": true, "level": 40.0, "dimmable": true, "known": true }, { "id": 209, "name": "Sink Light", "on": false, "known": true }], "climate": [], "fans": [], "others": [], "av": {} },
        { "id": 31, "name": "Theater", "place": ["Home"], "lights": [], "fans": [{ "id": 337, "name": "Air Purifier", "on": true, "speed": 2.0, "speeds": 4 }], "av": { "selected": 0 },
          "climate": [{ "id": 339, "name": "Thermostat", "scale": "F", "temperature": 71.0, "heat_setpoint": 68.0, "cool_setpoint": 75.0, "hvac_mode": "Heat", "hvac_modes": ["Off", "Heat", "Cool"], "fan_mode": "Auto", "fan_modes": ["Auto", "On"], "connected": true }],
          "others": [
            { "id": 36, "name": "Media Player", "kind": "av", "proxy": "media_player", "driver": 35 },
            { "id": 39, "name": "Television", "kind": "av", "proxy": "tv", "driver": 38 },
            { "id": 351, "name": "Front Door Camera", "kind": "camera", "proxy": "camera", "driver": 350 }] }
    ] })
}
fn one(key: &str, label: &str, group: &str, fields: Value) -> Value { json!({ "key": key, "label": label, "group": group, "kind": "command", "fields": fields }) }
/// The commands of a device, as `programming/actions` lists them.
fn takes(id: i64) -> Vec<Value> {
    let keys = |l: &[&str]| l.iter().map(|k| one(&format!("px:{k}"), k, "Keys", json!([]))).collect::<Vec<_>>();
    let pick = |n: &str, l: &[(&str, &str)]| json!({ "name": n, "label": n, "type": "list", "options": l.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>() });
    let level = json!({ "name": "LEVEL", "label": "Level", "type": "int", "min": 0.0, "max": 100.0, "default": 50 });
    let mut l = match id {
        36 => keys(&["ON", "OFF", "PLAY", "PAUSE", "STOP", "SKIP_FWD", "SKIP_REV", "MENU", "UP", "DOWN", "LEFT", "RIGHT", "ENTER", "NUMBER_1", "NUMBER_2"]),
        39 => { let mut l = keys(&["ON", "OFF", "PULSE_VOL_UP", "START_VOL_UP", "STOP_VOL_UP", "PULSE_VOL_DOWN", "MUTE_ON", "MUTE_OFF", "MUTE_TOGGLE", "PULSE_CH_UP", "PULSE_CH_DOWN"]);
            l.push(one("px:SET_CHANNEL", "Set the channel", "Channel", json!([{ "name": "CHANNEL", "type": "int", "min": 0.0, "max": 9999.0 }])));
            l.push(one("px:SET_INPUT", "Set the input", "Input", json!([pick("INPUT", &[("1000", "HDMI 1"), ("1001", "HDMI 2")])]))); l }
        43 => {
            let outs = pick("OUTPUT", &[("4000", "Audio Output 1"), ("4001", "Audio Output 2")]);
            let ins = pick("INPUT", &[("3000", "Audio Input 1"), ("3001", "Audio Input 2"), ("9000", "Digital Input 1")]);
            let mut l = vec![one("px:SET_INPUT", "Set the input", "Input", json!([ins, outs])), one("px:DISCONNECT_OUTPUT", "Disconnect", "Input", json!([outs])), one("px:SET_INPUTGAIN_LEVEL", "Gain", "Input", json!([level, ins]))];
            for k in ["SET_VOLUME_LEVEL", "SET_BASS_LEVEL", "SET_BALANCE"] { l.push(one(&format!("px:{k}"), k, "Sound", json!([level, outs]))) }
            for k in ["PULSE_VOL_UP", "PULSE_VOL_DOWN", "MUTE_ON", "MUTE_OFF"] { l.push(one(&format!("px:{k}"), k, "Volume", json!([outs]))) }
            l
        }
        207 => vec![one("dw:INPUT_TOGGLE", "Toggle the input", "Driver commands", json!([])), one("dw:FACTORY_RESET", "Forget everything", "Driver commands", json!([])), one("dw:Set Eco", "Set Eco: Set it to [Eco]", "Driver commands", json!([pick("Eco", &[("On", "On"), ("Off", "Off")])])),
            one("dw:Say", "Say: Say [Text]", "Driver commands", json!([{ "name": "Text", "label": "Text", "type": "text", "default": "Hello" }, { "name": "Times", "label": "Times", "type": "int", "min": 1, "max": 5, "default": 2 }]))],
        _ => vec![],
    };
    l.push(json!({ "key": "x.is", "label": "Is on", "kind": "conditional", "fields": [] }));
    for a in &mut l { a["device"] = json!(id) }
    l
}
/// What a device says about itself.
fn says(id: i64) -> Vec<Value> {
    let l: &[(&str, &str, &str)] = match id {
        36 => &[("POWER_STATE", "Boolean", "0")],
        39 => &[("POWER_STATE", "Boolean", "1"), ("CURRENT_VOLUME_LEVEL", "Number", "23"), ("CURRENT_MUTE", "Boolean", "0"), ("CURRENT_INPUT", "Number", "1001")],
        43 => &[("AUDIO_OUTPUT_01_INPUT", "Number", "3001"), ("AUDIO_OUTPUT_02_INPUT", "Number", "2999"), ("OUTPUT_01_VOLUME_LEVEL", "Number", "39"), ("OUTPUT_01_BASS_LEVEL", "Number", "71"), ("OUTPUT_01_MUTE", "Boolean", "0"), ("OUTPUT_02_MUTE", "Boolean", "1")],
        207 => &[("ECO", "Boolean", "0"), ("WATER_FLOW", "Boolean", "1"), ("LONG_LIST", "XML", "<a/>")],
        _ => &[],
    };
    l.iter().enumerate().map(|(i, (n, k, v))| json!({ "device_id": id, "variable_id": 1000 + i, "name": n, "type_name": k, "value": v })).collect()
}
fn open(change: impl FnOnce(Recording) -> Recording) -> Bench {
    let r = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("navigator", "rooms", |_| Ok(house()))
        .on("navigator", "climate", |a| Ok(json!({ "id": a["id"] })))
        .on("navigator", "light", |a| Ok(json!({ "id": a["id"] })))
        .on("navigator", "fan", |a| Ok(json!({ "id": a["id"] })))
        .on("navigator", "select", |_| Ok(json!({})))
        .on("navigator", "sources", |_| Ok(json!({ "watch": [], "listen": [] })))
        .on("navigator", "keys", |_| Ok(json!({ "keys": [] })))
        .on("media", "matrix", |_| Ok(json!({ "rooms": [{ "id": 31, "name": "Theater" }], "sources": [{ "id": 36, "name": "Media Player", "known": true, "rooms": { "31": { "watch": true, "listen": false } } }] })))
        .on("navigator", "camera", |_| Ok(json!({ "address": "console.example", "has_sign_in": true, "user": "viewer" })))
        .on("net", "project_camera_picture", |_| Ok(json!({ "type": "image/png", "data": PIXEL })))
        .on("programming", "actions", |a| Ok(json!({ "id": a["id"], "actions": takes(a["id"].as_i64().unwrap()) })))
        .on("programming", "press", |a| Ok(json!({ "device": a["device"], "sent": true })))
        .on("tools", "variables", |a| Ok(json!({ "variables": match (a["device"].as_i64(), a["text"].as_str()) {
            (Some(id), _) => says(id),
            (None, t) => [36, 39, 43, 207].into_iter().flat_map(says).filter(|v| v["name"].as_str().unwrap().contains(t.unwrap_or(""))).collect(),
        } })))
        .on("tools", "device_command", |_| Ok(json!({ "reply": "" })));
    let mut t = Bench::sized(ui_system::module(), change(r), 1280.0, 1400.0);
    // The clock of a test runs a whole second between two clicks.
    t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 3.0);
    t.settle();
    t
}
fn until(t: &mut Bench, what: &str) { for _ in 0..400 { if t.sees(what) { return } t.h.step(); std::thread::sleep(std::time::Duration::from_millis(5)) } panic!("\"{what}\" did not come: {:?}", t.names()) }

#[test]
fn a_double_click_on_a_thermostat_opens_what_sets_it() {
    let mut t = open(|r| r);
    t.double_click("Thermostat");
    assert!(t.sees("71\u{b0}F") || t.names().iter().any(|n| n.starts_with("71")), "{:?}", t.names());
    t.click("Heat to: higher");
    assert_eq!(t.calls("navigator", "climate"), [json!({ "id": 339, "nudge": "heat_up" })]);
    t.click("Close");
    assert!(!t.sees("Heat to: higher"));
}
#[test]
fn a_light_has_its_levels_and_nothing_about_all() {
    let mut t = open(|r| r);
    t.double_click("Island Pendants");
    assert!(!t.sees("All off"));
    t.click("75%");
    assert_eq!(t.calls("navigator", "light"), [json!({ "id": 216, "level": 75 })]);
}
#[test]
fn a_camera_shows_its_picture_in_the_window_and_on_its_page() {
    let mut t = open(|r| r);
    t.double_click("Front Door Camera");
    until(&mut t, "Live: a new picture as fast as the camera sends them.");
    assert!(t.sees("Picture of Front Door Camera"));
    assert_eq!(t.calls("net", "project_camera_picture")[0], json!({ "id": 351 }), "the way its driver goes, also through a recorder");
    t.click("Close");
    t.click("Live View");
    until(&mut t, "Live: a new picture as fast as the camera sends them.");
    let n = t.calls("net", "project_camera_picture").len();
    t.click("Room Visibility");
    std::thread::sleep(std::time::Duration::from_millis(700));
    t.settle();
    assert!(t.calls("net", "project_camera_picture").len() <= n + 1, "nobody looks: it is not asked on");
}
#[test]
fn a_camera_whose_driver_gives_no_picture_is_asked_itself() {
    let mut t = open(|r| r.on("net", "project_camera_picture", |_| Err(area::AreaError::unsupported("The driver gives no address."))).on("net", "camera_picture", |_| Ok(json!({ "data": PIXEL }))).on("net", "device", |_| Ok(json!({}))));
    t.double_click("Front Door Camera");
    until(&mut t, "Live: a new picture as fast as the camera sends them.");
    assert_eq!((t.calls("net", "project_camera_picture").len(), t.calls("net", "camera_picture")[0].clone()), (1, json!({ "address": "console.example" })));
}
/// What went to the devices themselves.
fn pressed(t: &mut Bench) -> Vec<Value> { t.calls("programming", "press") }
#[test]
fn a_player_is_worked_itself_and_not_its_room() {
    let mut t = open(|r| r);
    t.double_click("Media Player");
    // Its room is off, and nobody asks it.
    assert!(!t.sees("Watch") && !t.sees("Theater is off."), "{:?}", t.names());
    t.click("Down");
    t.click("OK");
    t.click("Play");
    assert_eq!(pressed(&mut t), ["DOWN", "ENTER", "PLAY"].map(|k| json!({ "device": 36, "key": format!("px:{k}"), "values": {} })));
    // The driver does not list Back. It goes to the same device by its name.
    t.click("Back");
    assert_eq!(t.calls("tools", "device_command"), [json!({ "device_id": 36, "command": "CANCEL", "confirm": true })]);
    for op in ["select", "keys", "sources", "room_off", "volume"] { assert!(!t.asked("navigator", op), "{op}") }
    assert!(t.sees("It is off"), "{:?}", t.names());
}
#[test]
fn keys_go_one_after_the_other() {
    let mut t = open(|r| r.slow("programming", "press"));
    t.double_click("Media Player");
    for k in ["Down", "Down", "OK"] { t.click(k) }
    // Each waits for the answer to the one before, however quickly they were pressed.
    for n in 1..=3 { t.answer("programming", "press"); assert_eq!(pressed(&mut t).len(), n); }
    assert_eq!(pressed(&mut t).iter().map(|p| p["key"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["px:DOWN", "px:DOWN", "px:ENTER"]);
}
#[test]
fn a_tv_has_its_volume_inputs_and_channel() {
    let mut t = open(|r| r);
    t.double_click("Television");
    assert!(t.sees("It is on") && t.sees("23"), "{:?}", t.names());
    t.click("Volume up");
    t.click("Mute");
    // Enter sends it.
    t.fill("Channel number", "206");
    assert_eq!(pressed(&mut t), [json!({ "device": 39, "key": "px:PULSE_VOL_UP", "values": {} }), json!({ "device": 39, "key": "px:MUTE_ON", "values": {} }), json!({ "device": 39, "key": "px:SET_CHANNEL", "values": { "CHANNEL": 206 } })]);
}
#[test]
fn a_matrix_has_every_input_and_output() {
    let mut t = open(|r| r);
    t.double_click("Receiver");
    for i in ["Audio Input 1", "Audio Input 2", "Digital Input 1"] { for o in ["Audio Output 1", "Audio Output 2"] { assert!(t.sees(&format!("{i} to {o}")), "{i} {o}: {:?}", t.names()) } }
    t.click("Digital Input 1 to Audio Output 2");
    t.click("Nothing to Audio Output 1");
    t.click("Volume up of Audio Output 2");
    t.click("Mute of Audio Output 2");
    assert_eq!(pressed(&mut t), [
        json!({ "device": 43, "key": "px:SET_INPUT", "values": { "INPUT": "9000", "OUTPUT": "4001" } }), json!({ "device": 43, "key": "px:DISCONNECT_OUTPUT", "values": { "OUTPUT": "4000" } }),
        json!({ "device": 43, "key": "px:PULSE_VOL_UP", "values": { "OUTPUT": "4001" } }), json!({ "device": 43, "key": "px:MUTE_OFF", "values": { "OUTPUT": "4001" } })], "output 2 is muted: the same button lets it sound");
    assert!(t.sees("39") && t.sees("71") && t.sees("Level of Digital Input 1") && t.sees("Bass of Audio Output 1"), "{:?}", t.names());
}
#[test]
fn a_level_goes_when_it_is_let_go() {
    let mut t = open(|r| r);
    t.double_click("Receiver");
    t.click_into("Volume of Audio Output 1", 0.5, 0.5);
    let p = pressed(&mut t);
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!((&p[0]["key"], &p[0]["values"]["OUTPUT"]), (&json!("px:SET_VOLUME_LEVEL"), &json!("4000")));
    assert!((40..=60).contains(&p[0]["values"]["LEVEL"].as_i64().unwrap()), "{p:?}");
}
/// A driver nobody has seen: the panel makes itself from what it takes and says.
#[test]
fn anything_else_makes_its_own_panel() {
    let mut t = open(|r| r);
    t.double_click("Hue Bridge");
    assert!(t.sees("Flowing") && t.sees("Water flow"), "{:?}", t.names());
    t.click("Input toggle");
    t.click("Set Eco: On");
    t.click("Send Say");
    assert_eq!(pressed(&mut t), [json!({ "device": 207, "key": "dw:INPUT_TOGGLE", "values": {} }), json!({ "device": 207, "key": "dw:Set Eco", "values": { "Eco": "On" } }), json!({ "device": 207, "key": "dw:Say", "values": { "Text": "Hello", "Times": 2 } })]);
    t.click("Factory reset");
    assert_eq!(pressed(&mut t).len(), 3, "it asks first");
    t.click("Send");
    assert_eq!(pressed(&mut t)[3], json!({ "device": 207, "key": "dw:FACTORY_RESET", "values": {}, "confirm": true }));
    // What it says is followed.
    assert!(!t.sees("Not flowing"));
    t.world().ops.put(area::LiveEvent { kind: "event".into(), name: "OnVariableChanged".into(), data: json!({ "iddevice": "207", "idvariable": "1001", "value": "0" }) });
    t.settle();
    assert!(t.sees("Not flowing"), "{:?}", t.names());
}
#[test]
fn a_command_that_was_not_taken_says_so() {
    let mut t = open(|r| r.on("programming", "press", |_| Err(area::AreaError::new(502, "x", "The device does not answer."))));
    t.double_click("Media Player");
    t.click("Down");
    assert!(t.names().iter().any(|n| n.contains("Down: The device does not answer.")), "{:?}", t.names());
}
#[test]
fn a_music_service_is_played_in_a_room() {
    let mut t = open(|r| r.on("programming", "actions", |a| Ok(json!({ "id": a["id"], "actions": [] }))));
    t.double_click("Media Player");
    t.click("Watch");
    assert_eq!(t.calls("navigator", "select"), [json!({ "room": 31, "device": 36, "kind": "watch" })]);
}
#[test]
fn a_room_and_the_controller_open_nothing() {
    let mut t = open(|r| r);
    t.double_click("Controller");
    assert!(!t.sees("Close") && !t.asked("navigator", "rooms"));
}
#[test]
fn a_device_has_its_controls_on_its_page_too() {
    let mut t = open(|r| r);
    t.click("Thermostat");
    t.click("Control");
    t.click("Cool to: lower");
    assert_eq!(t.calls("navigator", "climate"), [json!({ "id": 339, "nudge": "cool_down" })]);
}
#[test]
fn the_right_button_opens_it_too() {
    let mut t = open(|r| r);
    t.right_click("Air Purifier");
    t.click("Control...");
    assert!(t.sees("Air Purifier faster"), "{:?}", t.names());
}
#[test]
fn the_list_view_works_it_with_one_click() {
    let mut t = open(|r| r);
    t.click("Theater");
    t.click("List View");
    let h = t.names().iter().filter(|n| *n == "Air Purifier").count();
    assert!(h > 1, "{:?}", t.names());
    // How each is stands in its line.
    let lines: Vec<String> = { use egui_kittest::kittest::NodeT; t.h.root().children_recursive().filter_map(|n| n.accesskit_node().description()).collect() };
    assert!(lines.iter().any(|n| n.ends_with("Speed 2 of 4")) && lines.iter().any(|n| n.ends_with("71\u{b0}F, Heat to 68\u{b0}F")), "{lines:?}");
    // The second with that name: the first is in the tree. One click works it, beside the list.
    t.click_nth("Air Purifier", 1);
    assert!(lines.iter().any(|n| n.ends_with("On, volume 23")) && lines.iter().any(|n| n.ends_with("Off")), "a TV and a player say it too: {lines:?}");
    // What has just come up under the pointer takes no press yet: see the next test.
    for _ in 0..8 { t.h.step() }
    // Nothing is wider than the place it has, or it could be seen and not pressed.
    assert!(t.rect("Air Purifier faster", 0).right() < t.rect("Close this pane", 0).left(), "{:?}", t.rect("Air Purifier faster", 0));
    t.click("Air Purifier faster");
    assert_eq!(t.calls("navigator", "fan").len(), 1);
    assert!(!t.names().iter().any(|n| n == "Close"), "{:?}", t.names());
    t.click("Open it in its own window");
    assert!(t.sees("Close"));
}
/// A driver with several devices in it has commands of its own. They stand in each of them.
#[test]
fn the_commands_of_the_driver_are_there_too() {
    let mut t = open(|r| r.on("tools", "variables", |a| Ok(json!({ "variables": if a["device"] == 39 { vec![json!({ "device_id": 38, "variable_id": 1, "name": "GOT", "type_name": "String", "value": "x" })] } else { vec![] } })))
        .on("programming", "actions", |a| Ok(json!({ "actions": if a["id"] == 38 { vec![one("dw:Pair", "Pair it", "Driver commands", json!([]))] } else { takes(a["id"].as_i64().unwrap()) } }))));
    t.double_click("Television");
    t.click("Pair");
    assert_eq!(pressed(&mut t), [json!({ "device": 38, "key": "dw:Pair", "values": {} })]);
}
/// The first click of a double-click puts the controls under the pointer. The second one presses none of them.
#[test]
fn a_double_click_in_the_list_presses_nothing() {
    let mut t = open(|r| r);
    t.click("Theater"); t.click("List View");
    for name in ["Driveway Camera", "Air Purifier", "Receiver", "Television"] {
        // Long enough after the last click that these two are not the second and the third.
        for _ in 0..30 { t.h.step() }
        t.double_click_nth(name, 1);
        assert!(t.sees("Close"), "{name}: {:?}", t.names());
        t.click("Close");
    }
    let sent: Vec<_> = t.world().ops.asked().into_iter().filter(|(a, o, _)| matches!((a.as_str(), o.as_str()), ("programming", "press") | ("navigator", "fan" | "light" | "climate") | ("tools", "device_command"))).collect();
    assert!(sent.is_empty(), "{sent:?}");
}
/// An air conditioner has one temperature, and says 0 for the two it does not have.
#[test]
fn an_air_conditioner_has_one_temperature() {
    let mut h = house();
    h["rooms"][1]["climate"] = json!([{ "id": 339, "name": "Thermostat", "scale": "F", "temperature": 55.0, "heat_setpoint": 0.0, "cool_setpoint": 0.0, "single_setpoint": 72.0, "humidity": 0.0, "outdoor_temperature": 0.0, "has_outdoor": true, "hvac_mode": "Off", "hvac_modes": ["Off", "Cool", "Dry"], "hold_modes": ["-"], "connected": true }]);
    let mut t = open(|r| r.on("navigator", "rooms", move |_| Ok(h.clone())));
    t.double_click("Thermostat");
    assert!(!t.sees("Heat to: higher") && !t.sees("Hold") && !t.names().iter().any(|n| n.contains("humidity") || n.contains("outside")), "{:?}", t.names());
    t.click("Set to: higher");
    t.click("Set to: higher");
    assert_eq!(t.calls("navigator", "climate"), [json!({ "id": 339, "single_setpoint": 73.0 }), json!({ "id": 339, "single_setpoint": 74.0 })]);
}
