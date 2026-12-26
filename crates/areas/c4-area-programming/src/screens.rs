//! What touch screens, intercoms, door stations, cameras and remotes bring to scripts. Names, numbers and sentences are Composer Pro's
//! (`uidevice`, `uidevice_glassedge`, `intercom`, `doorstation`, `camera`, `camera_ip_http`, `control4_remote_gen` and `uibutton.c4d.dll`).
//! What such a device can do, it says itself (`proxies::asks`).
use base64::Engine;
use c4_ctx::c4_core::xml::Element;

use crate::actions::Proj;
use crate::proxies::{Cmp, Kind, Prm, Row, cmd, fixed, get, is, list, num, prm, range, row, yes};

type Choices = Vec<(String, String)>;
fn pick(l: &[(&str, &str)]) -> Choices { l.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect() }
/// A number that is sent as text.
fn level(name: &'static str, label: &'static str, unit: &'static str) -> Prm { Prm { ty: "STRING", ..range(name, label, "INTEGER", 0.0, 100.0, unit) } }
/// Switches one thing on or off. `on` and `off` begin the sentence.
fn switch(name: &'static str, param: &'static str, group: &'static str, label: &str, text: &str, on: &str, off: &str) -> Row {
    cmd(name, group, label, &format!("{{0}} {text}"), vec![list(param, "What", "STRING", pick(&[("true", on), ("false", off)]))])
}
const TIMES: [(&str, &str); 14] = [
    ("15", "15 seconds"), ("30", "30 seconds"), ("45", "45 seconds"), ("60", "1 minute"), ("120", "2 minutes"), ("180", "3 minutes"), ("300", "5 minutes"), ("600", "10 minutes"),
    ("900", "15 minutes"), ("1200", "20 minutes"), ("1500", "25 minutes"), ("1800", "30 minutes"), ("2700", "45 minutes"), ("3600", "1 hour"),
];
fn hours() -> Choices { (0..24).map(|h| (if h == 0 { 24 } else { h }.to_string(), format!("{} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }))).collect() }

pub(crate) fn rows(kind: &str, c: &Element, asked: Option<&(Element, Element)>) -> Vec<Row> {
    let none = Element::default();
    let (s, state) = asked.map_or((&none, &none), |a| (&a.0, &a.1));
    let mut o = vec![];
    match kind {
        "uidevice" => screen(&mut o, s, state),
        "uidevice_glassedge" => {
            const V: &str = "Screensaver";
            // The newer ones keep their screensaver in the other part of the screen.
            if get(s, "proxy_configures_screensaver").eq_ignore_ascii_case("false") {
                o.push(cmd("SET_SCREENSAVER_MODE", V, "Choose the screensaver", "Set the screensaver mode on NAME to {0}", vec![list("MODE", "To", "STRING", pick(&[("none", "None"), ("blank", "Blank"), ("dateandtime", "Date and Time"), ("media", "Current Media"), ("photos", "Photos"), ("custom", "Custom")]))]));
                o.push(cmd("SET_SCREENSAVER_START_TIME", V, "Set when the screensaver starts", "Start the screensaver on NAME {0}", vec![list("TIME", "Start", "STRING", TIMES.iter().map(|(v, l)| (v.to_string(), format!("after {l}"))).collect())]));
                o.extend(now());
            }
            if yes(s, "has_proximity_sensor") {
                o.push(switch("SET_PROXIMITY_SENSOR_ENABLED", "IS_ENABLED", "Sensors", "Switch the proximity sensor on or off", "the Proximity Sensor on NAME", "Enable", "Disable"));
                o.push(is("PROXIMITY_SENSOR_IS_ENABLED", "Sensors", "The proximity sensor is on", "Proximity Sensor is enabled on NAME"));
                o.push(is("PROXIMITY_SENSOR_IS_DISABLED", "Sensors", "The proximity sensor is off", "Proximity Sensor is disabled on NAME"));
            }
            o.push(cmd("REBOOT_DEVICE", "Screen", "Restart the screen", "Reboot NAME", vec![]));
        }
        "intercom" => intercom(&mut o, s),
        "camera" => camera(&mut o, c, s, state),
        "camera_ip_http" => o.push(cmd("HTTP_GET", "Camera", "Send a web request to the camera", "Send HTTP GET to NAME: {0}", vec![prm("URL", "Rest of the address", "STRING", Kind::Plain(SPOILS))])),
        "control4_remote_gen" => o.extend([
            cmd("BEEP", "Remote", "Let it beep, to find it", "Activate the beep on the NAME for {0} seconds", vec![range("TIME", "For", "INTEGER", 1.0, 254.0, "seconds").start(10.0)]),
            cmd("BEEP", "Remote", "Let it beep until somebody presses a button", "Activate the beep until button pressed on NAME", vec![fixed("TIME", "INTEGER", "255")]),
            cmd("BEEP", "Remote", "Stop the beep", "Stop the beep on NAME", vec![fixed("TIME", "INTEGER", "0")]),
        ]),
        "uibutton" => o.push(cmd("Select", "Button", "Press it", "Select NAME", vec![])),
        _ => {}
    }
    o
}
fn now() -> [Row; 2] { [cmd("SCREENSAVER_ENTER", "Screensaver", "Start the screensaver now", "Activate the screensaver on NAME", vec![]), cmd("SCREENSAVER_EXIT", "Screensaver", "Stop the screensaver now", "Dismiss the screensaver on NAME", vec![])] }
/// Seen on 4.3.0: the screen gets "Tom &amp; Jerry". From a variable it is right.
pub(crate) const SPOILS: &str = "The controller spoils the signs & < and > on the way. Write it without them.";
const SPOILS_MESSAGE: &str = "The controller spoils the signs & < and > on the way to the screen. Write it without them, or show the text of a variable.";

fn screen(o: &mut Vec<Row>, s: &Element, state: &Element) {
    const G: &str = "Screen";
    const V: &str = "Screensaver";
    const D: &str = "Do not disturb and dark mode";
    if yes(s, "has_backlight") {
        o.push(cmd("SET_BRIGHTNESS", G, "Set the brightness", "Set the backlight brightness level on NAME to {0}", vec![level("BRIGHTNESS", "To", "%")]));
        o.push(row(true, "BRIGHTNESS", G, "Brightness", "the Brightness Level on NAME is {op} {0}", Cmp::All, vec![level("BRIGHT_VAL", "Brightness", "%")]));
    }
    // A text is written, or the text of a variable is shown.
    let write = || vec![prm("MESSAGE", "Message", "STRING", Kind::Plain(SPOILS_MESSAGE)), fixed("VAR_DEVICE_ID", "INTEGER", "0"), fixed("VAR_VARIABLE_ID", "INTEGER", "0")];
    let take = || vec![prm("MESSAGE", "", "STRING", Kind::Unsaid), prm("source", "Variable", "INTEGER", Kind::Variable(&[1])).sent("VAR_DEVICE_ID,VAR_VARIABLE_ID")];
    let popup = |mut first: Vec<Prm>| {
        first.extend([
            prm("IMGURL", "Picture (web address)", "STRING", Kind::Plain(SPOILS)), range("SIZE", "Width of the picture", "INTEGER", 10.0, 200.0, "%").start(100.0),
            list("SHOWOK", "Button", "STRING", pick(&[("False", "None"), ("True", "OK")])), prm("DELAY", "Shown for (0 = stays)", "INTEGER", Kind::Seconds(600.0)),
        ]);
        first
    };
    let status = |mut first: Vec<Prm>| { first.push(range("DELAY", "Shown for (0 = stays)", "INTEGER", 0.0, 600.0, "seconds").start(0.0)); first };
    const POPUP: &str = "Show popup message \"{0}\" on NAME[1: with image \"{1}\" (Width: {2}%)][3: Show OK Button][4: (Clear popup after {4} seconds)]";
    const STATUS: &str = "Show status message \"{0}\" on NAME[1: (Clear status message after {1} seconds)]";
    const M: &str = "Messages";
    o.extend([
        cmd("SHOW_POPUP", M, "Show a message", POPUP, popup(write())), cmd("SHOW_POPUP", M, "Show the text of a variable", POPUP, popup(take())), cmd("HIDE_POPUP", M, "Take the message away", "Hide the current popup message", vec![]),
        cmd("SET_STATUS", M, "Show a line of status", STATUS, status(write())), cmd("SET_STATUS", M, "Show a variable as the line of status", STATUS, status(take())), cmd("CLEAR_STATUS", M, "Take the line of status away", "Clear the current status message", vec![]),
    ]);
    if yes(s, "has_screensaver_legacy") {
        let modes = [("0", "none"), ("1", "blank"), ("2", "media"), ("3", "time/date"), ("4", "custom")];
        let mut start: Choices = TIMES.iter().map(|(v, l)| (v.to_string(), format!("after {l}"))).collect();
        start.push(("0".into(), "never".into()));
        o.push(cmd("SET_SCREENSAVER_MODE", V, "Choose the screensaver", "Set the screensaver mode on NAME to {0}", vec![list("MODE", "To", "STRING", pick(&modes))]));
        o.push(cmd("SET_SCREENSAVER_START_TIME", V, "Set when the screensaver starts", "Start the screensaver on NAME {0}", vec![list("TIME", "Start", "STRING", start)]));
        o.extend(now());
    }
    if yes(s, "has_uiconfiguration_settings") {
        let on = |name, param, group, label: &str, text: &str| switch(name, param, group, label, text, "Enable", "Disable");
        let show = |name, what: &str, text: &str| switch(name, "STATE", V, &format!("Show or hide {what} in the screensaver"), &format!("{text} in the screensaver on NAME"), "Show", "Hide");
        o.push(on("SET_SCREENSAVER_ENABLE", "STATE", V, "Switch the screensaver on or off", "the screensaver on NAME"));
        o.push(cmd("SET_SCREENSAVER_TIMEOUT", V, "Set when the screensaver starts", "Set the screensaver timeout on NAME to {0}", vec![list("TIMEOUT", "After", "STRING", pick(&TIMES))]));
        o.extend([
            show("SHOW_CURRENT_DATE", "the date", "the current date"), show("SHOW_CURRENT_TIME", "the time", "the current time"), show("SHOW_ACTIVE_MEDIA", "what is playing", "the active media"),
            show("SHOW_CURRENT_TEMPERATURE", "the temperature", "the current temperature"), show("SHOW_PHOTOS", "photos", "background photos"),
        ]);
        o.push(cmd("SET_TEMPERATURE_SOURCE", V, "Choose the temperature of the screensaver", "Set the screensaver temperature source on NAME to {0}", vec![list("TEMPERATURE_SOURCE", "From", "STRING", pick(&[("1", "Outside"), ("2", "Inside")]))]));
        o.push(on("SET_FIT_TO_SCREEN", "STATE", V, "Fit photos to the screen, or not", "Fit to Screen on NAME"));
        o.push(on("SET_PROXIMITY_SENSOR", "STATE", "Sensors", "Switch the proximity sensor on or off", "the proximity sensor on NAME"));
        // Each of these may stay as it is.
        let may = |name, label, yes: &str, no: &str| list(name, label, "STRING", pick(&[("", "Leave it"), ("true", yes), ("false", no)]));
        let mut quiet = vec![fixed("ENABLE_DND", "STRING", "true"), may("ALLOW_INTERCOM", "Intercom", "Allow Intercom", "Do Not Allow Intercom"), may("ALLOW_MOTION_ALERTS", "Motion alerts", "Allow Motion Alerts", "Do Not Allow Motion Alerts")];
        if yes(s, "has_dnd_wake_on_voice") { quiet.push(may("WAKE_ON_VOICE", "Voice", "Wake on Voice", "Do Not Wake on Voice")) }
        o.push(cmd("SET_DO_NOT_DISTURB", D, "Switch do not disturb on", "Enable Do Not Disturb on NAME{rest}", quiet));
        o.push(cmd("SET_DO_NOT_DISTURB", D, "Switch do not disturb off", "Disable Do Not Disturb on NAME", vec![fixed("ENABLE_DND", "STRING", "false")]));
        o.push(cmd("SET_DARK_MODE", D, "Switch dark mode on", "Enable Dark Mode on NAME{rest}", vec![
            fixed("ENABLE_DARK_MODE", "STRING", "true"), may("ALLOW_DND", "Do not disturb", "Allow Do Not Disturb", "Do Not Allow Do Not Disturb"),
            may("DISABLE_PROXIMITY", "Proximity sensor", "Disable Proximity Sensing", "Enable Proximity Sensing"), may("WAKE_TO_SCREENSAVER", "Wakes to", "Wake to Screensaver", "Do Not Wake to Screensaver"),
        ]));
        o.push(cmd("SET_DARK_MODE", D, "Switch dark mode off", "Disable Dark Mode on NAME", vec![fixed("ENABLE_DARK_MODE", "STRING", "false")]));
        o.push(on("SET_NIGHT_SCHEDULE", "ENABLE_NIGHT_SCHEDULE", D, "Switch the night schedule on or off", "Night Schedule on NAME"));
        for (param, label, word) in [("START_TIME", "Set when the night schedule starts", "Start"), ("STOP_TIME", "Set when the night schedule ends", "Stop")] {
            o.push(cmd("SET_NIGHT_SCHEDULE", D, label, &format!("Set the Night Schedule {word} Time on NAME to {{0}}"), vec![list(param, "At", "STRING", hours())]));
        }
        let mut home = pick(&[("0", "Never")]);
        home.extend(pick(&TIMES[3..]));
        o.push(on("SET_DEVICE_SETTINGS", "USE_NAVIGATION_SOUNDS", G, "Switch the sounds of the screen on or off", "Navigation Sounds on NAME"));
        o.push(cmd("SET_DEVICE_SETTINGS", G, "Set when it goes back to the home screen", "Set the Return Home After time on NAME to {0}", vec![list("RETURN_HOME_AFTER", "After", "STRING", home)]));
        o.push(switch("SET_DEVICE_SETTINGS", "REMEMBER_FILTER_STATE", G, "Remember the last filter, or not", "Filter State on NAME", "Remember", "Do Not Remember"));
        o.extend([
            // The controller's own words. Composer writes three others that it does not know and never says yes to (tried on 4.3.0): those can only be read.
            is("PROXIMITY_SENSOR_SENSING", "Sensors", "Somebody is near", "the Proximity Sensor User is Present on NAME"), is("PROXIMITY_SENSOR_NOT_SENSING", "Sensors", "Nobody is near", "the Proximity Sensor User is NOT Present on NAME"),
        ]);
        for (key, label, text) in [("PROXIMITY_SENSOR_USER_PRESENT", "Somebody is near", "the Proximity Sensor User is Present on NAME"), ("PROXIMITY_SENSOR_USER_NOT_PRESENT", "Nobody is near", "the Proximity Sensor User is NOT Present on NAME"), ("PROXIMITY_SENSOR_MOTION_DETECTED", "The proximity sensor sees motion", "Motion is Detected by the Proximity Sensor on NAME")] {
            o.push(Row { no: Some(""), ..is(key, "Sensors", label, text) });
        }
    }
    let marks: Choices = state.iter("bookmark").filter_map(|b| Some((get(b, "bookmark_id"), get(b, "bookmark_name"))).filter(|b| !b.0.is_empty())).collect();
    if !marks.is_empty() { o.push(cmd("NAV_BOOKMARK_FIRED", G, "Go to a bookmark", "Select Bookmark \"{0}\" on Navigator NAME", vec![list("id", "Bookmark", "STRING", marks)])) }
    let sensors: Choices = sensors(s).into_iter().map(|x| (x.0, x.1)).collect();
    if !sensors.is_empty() {
        for (name, label, how) in [("SENSOR_SENSING", "A sensor senses", "is sensing"), ("SENSOR_NOT_SENSING", "A sensor does not sense", "is NOT sensing")] { o.push(row(true, name, "Sensors", label, &format!("{{0}} {how} on NAME"), Cmp::No, vec![list("SENSOR_ID", "Sensor", "STRING", sensors.clone())])) }
    }
}
/// `(number, name, its event when it begins, when it ends)`
fn sensors(s: &Element) -> Vec<(String, String, i64, i64)> {
    s.child("all_sensors").map(|l| l.children.iter().filter_map(|x| Some((get(x, "SensorID"), get(x, "SensorName"), num(x, "StartEventID")? as i64, num(x, "EndEventID")? as i64))).collect()).unwrap_or_default()
}

const SOUND: [(&str, &str, &str, &str, &str); 3] = [
    ("SET_RINGER_VOLUME", "ringerVol", "Set the volume of the ringer", "Set Ringer Volume on NAME to {0}", "useRinger"), ("SET_SPEAKER_VOLUME", "speakerVol", "Set the volume of the speaker", "Set Speaker Volume on NAME to {0}", "useSpeaker"),
    ("SET_MICROPHONE_GAIN", "microphoneGain", "Set the microphone", "Set Microphone Gain on NAME to {0}", "useMicrophone"),
];
fn intercom(o: &mut Vec<Row>, s: &Element) {
    const G: &str = "Intercom";
    let cannot = |n: &str| get(s, n).eq_ignore_ascii_case("false");
    let door = yes(s, "isDoorStation");
    let on = || pick(&[("On", "On"), ("Off", "Off")]);
    let hide = |no: bool, r: Row| Row { no: no.then_some(""), ..r };
    for (no, name, param, label, words, ask) in [
        (cannot("hasDoNotDisturb"), "SET_DND", "dndSetting", "Do not disturb", "the Do Not Disturb", ("IS_DND", "DND")), (cannot("hasAutoAnswer") || door, "SET_AUTO_ANSWER", "autoAnswer", "Answering by itself", "Auto Answer", ("IS_AUTO_ANSWER", "Auto Answer")),
        (cannot("hasCamera"), "SET_SEND_VIDEO", "sendVideo", "Sending video", "Send Video", ("IS_SEND_VIDEO", "Send Video")), (cannot("hasMonitorMode"), "SET_MONITOR_MODE", "monitorMode", "Monitor mode", "Monitor Mode", ("IS_MONITOR_MODE", "Monitor Mode")),
        (cannot("hasPlayDoorChime") || door, "SET_PLAY_DOORCHIME", "playDoorChime", "Playing the door chime", "Play Doorchime", ("", "")), (false, "SET_EXCLUDE_FROM_NAVIGATOR", "excludeFromNav", "Hiding it on the other screens", "Exclude From Navigator", ("", "")),
    ] {
        o.push(hide(no, cmd(name, G, &format!("{label}: on or off"), &format!("Set {words} on NAME to {{0}}"), vec![list(param, "To", "STRING", on())])));
        if !ask.0.is_empty() { o.push(hide(no, row(true, ask.0, G, label, &format!("The {} on NAME is {{0}}", ask.1), Cmp::No, vec![list("BOOL_PARAM", "Is", "STRING", on())]))) }
    }
    for (name, param, label, text, uses) in SOUND { o.push(hide(cannot(uses), cmd(name, G, label, text, vec![level(param, "To", "%")]))) }
    o.push(row(true, "IS_IN_A_CALL", "Calls", "It is in a call", "The NAME is in a call equals {0}", Cmp::No, vec![list("BOOL_PARAM", "Is", "STRING", pick(&[("True", "True"), ("False", "False")]))]));
}
/// The part of `intercom` that is asked for whom it can call: the question, and where the answer has the list.
pub(crate) const CALLS: [(&str, &str); 3] = [("GET_DEVICE_LIST", "device_props"), ("GET_EXDEVICE_LIST", "exdevice"), ("GET_GROUP_LIST", "group")];
/// Where the lists of `CALLS` are kept, only with what stands in a line: the answers have passwords in them.
pub(crate) const WHO: &str = "intercomproxy.c4i";
/// Cameras and intercoms tell their passwords too when they are asked. Only what is needed here stays.
pub(crate) fn slim(kind: &str, e: &mut Element) {
    match kind {
        "camera" => e.children.retain(|c| c.name.starts_with("has_")),
        "intercom" => e.children.retain(|c| ["has", "is"].iter().any(|n| c.name.starts_with(n)) || ["useRinger", "useSpeaker", "useMicrophone", "driverArchType", "custom_buttons"].contains(&c.name.as_str())),
        _ => {}
    }
}
pub(crate) fn whom(all: Vec<Element>) -> Element {
    let keep = ["deviceId", "groupId", "displayName", "callerId", "name", "sipAOR", "isMobileUser", "isDoorStation", "useCustomButton1", "customButton1Label", "useCustomButton2", "customButton2Label"];
    let children = all.into_iter().map(|mut e| { e.children.retain(|c| keep.contains(&c.name.as_str())); e }).collect();
    Element { name: "calls".into(), children, ..Element::default() }
}
/// The calls of one intercom.
pub(crate) fn calls(p: &Proj, id: i64) -> Vec<Row> {
    const G: &str = "Calls";
    const ALONE: &str = "It needs the Communication agent and somebody to call.";
    let own = p.setups.get(&id).map(|s| &s.0);
    let door = own.is_some_and(|s| yes(s, "isDoorStation"));
    let found = |one: &str, id: &str, name: &str, only: Option<bool>| -> Choices {
        p.agents.lists.get(WHO).into_iter().flat_map(|l| l.children_named(one)).filter(|e| only.is_none_or(|m| yes(e, "isMobileUser") == m)).map(|e| (get(e, id), get(e, name).replace('`', " - "))).filter(|x| !x.0.is_empty()).collect()
    };
    let inside: Choices = found("device_props", "deviceId", "displayName", None).into_iter().filter(|x| x.0 != id.to_string()).collect();
    let mobile = found("exdevice", "deviceId", "callerId", Some(true));
    let outside = found("exdevice", "sipAOR", "callerId", Some(false));
    let groups = found("group", "groupId", "name", None);
    let me = || fixed("deviceId", "INTEGER", &id.to_string());
    let start = |last: Prm| vec![me(), fixed("video", "INTEGER", "0"), fixed("audio", "INTEGER", "0"), fixed("ring", "INTEGER", "0"), last];
    // Some old screens only send.
    let audio = if own.is_some_and(|s| get(s, "driverArchType") == "2") { "1" } else { "0" };
    let mut o = vec![Row { no: inside.is_empty().then_some(ALONE), ..cmd("START_CALL", G, "Call another intercom", "Start a Call to '{0}' from NAME", start(list("remoteDeviceId", "Call", "INTEGER", inside.clone()))) }];
    if !mobile.is_empty() { o.push(cmd("START_CALL", G, "Call a phone with the app", "Start a Mobile Call to '{0}' from NAME", start(list("remoteDeviceId", "Call", "INTEGER", mobile)))) }
    if !outside.is_empty() { o.push(cmd("START_EXTERNAL_CALL", G, "Call an outside device", "Start an External Call to '{0}' from NAME", start(list("externalAor", "Call", "STRING", outside)))) }
    if !groups.is_empty() { o.push(cmd("GROUP_CALL", G, "Call a group", "Start a group call to '{0}' from NAME", vec![me(), fixed("video", "INTEGER", "1"), fixed("audio", "INTEGER", audio), list(if door { "remoteGroupId" } else { "remoteDeviceId" }, "Group", "INTEGER", groups)])) }
    o.push(cmd("CLEAR_SESSIONS", G, "End the call", "End Current Session on NAME", vec![me()]));
    // Tried twice on 4.3.0: gone at once.
    o.push(Row { no: Some("Without a running call this takes the whole controller down for a moment, so it is not offered."), ..cmd("SEND_DTMF", G, "Send phone tones", "Send DTMF tone {0} to NAME", vec![me(), prm("tone", "Tones", "STRING", Kind::Text)]) });
    if !inside.is_empty() { o.push(row(true, "IS_CALLER_MATCHED", G, "Whom it talks to", "NAME is in a call with {0}", Cmp::Word("EQUAL"), vec![list("REMOTE_NAME", "Is", "STRING", inside.into_iter().map(|x| (x.1.clone(), x.1)).collect())])) }
    o
}

fn camera(o: &mut Vec<Row>, c: &Element, s: &Element, state: &Element) {
    const G: &str = "Camera";
    let has = |n: &str| if get(s, n).is_empty() { yes(c, n) } else { yes(s, n) };
    for (n, l) in [
        ("has_pan", &[("PAN_LEFT", "Turn left", "Pan NAME left"), ("PAN_RIGHT", "Turn right", "Pan NAME right")][..]), ("has_pan_scan", &[("PAN_SCAN", "Look around from left to right", "Scan NAME left to right")]),
        ("has_tilt", &[("TILT_UP", "Tilt up", "Tilt NAME up"), ("TILT_DOWN", "Tilt down", "Tilt NAME down")]), ("has_tilt_scan", &[("TILT_SCAN", "Look from top to bottom", "Scan NAME top to bottom")]),
        ("has_zoom", &[("ZOOM_IN", "Zoom in", "Zoom NAME in"), ("ZOOM_OUT", "Zoom out", "Zoom NAME out")]), ("has_home", &[("HOME", "Go to the home position", "Move NAME to home")]),
    ] { if has(n) { o.extend(l.iter().map(|(name, label, text)| cmd(name, G, label, text, vec![]))) } }
    let named: Choices = state.iter("preset").map(|p| (get(p, "id"), String::from_utf8(base64::engine::general_purpose::STANDARD.decode(get(p, "name")).unwrap_or_default()).unwrap_or_default())).filter(|p| !p.0.is_empty()).collect();
    let count = num(c, "number_presets").unwrap_or(0.0) as i64;
    if has("has_dynamic_presets") {
        if !named.is_empty() { o.push(cmd("SELECT_PRESET", G, "Go to a preset", "Move NAME to preset {0}", vec![list("PRESET_ID", "Preset", "STRING", named)])) }
    } else if count > 0 {
        o.push(cmd("PRESET", G, "Go to a preset", "Move NAME to preset {0}", vec![list("INDEX", "Preset", "INTEGER", (1..=count.min(8)).map(|i| (i.to_string(), i.to_string())).collect())]));
    }
}

/// Only Control4's own door station has events, and names for its two extra buttons.
pub(crate) fn door_events(p: &Proj, id: i64) -> Option<Vec<(i64, String, String)>> {
    if get(p.decl.data.get(&p.items.by_id(id)?.parent)?, "model") != "C4-DSC-EN" { return None }
    let mut o = vec![(1, "When the door bell is pressed".to_string(), "Door".to_string()), (0, "When the door bell is released".into(), "Door".into())];
    for b in 0..2 {
        let own = p.setups.get(&id).map(|s| get(&s.0, &format!("custom_button_value_{b}"))).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Button {}", b + 1));
        for (n, how) in [(19 + b, "pressed"), (21 + b, "released")] { o.push((n, format!("When NAME {own} is {how}"), "Buttons".into())) }
    }
    Some(o)
}
/// `(whether it can happen, number, sentence, group)`. `None`: this kind is not here.
pub(crate) fn events(kind: &str, s: Option<&Element>) -> Option<Vec<(bool, i64, String, &'static str)>> {
    let none = Element::default();
    let s = s.unwrap_or(&none);
    let line = |on: bool, i: i64, t: &str, g| (on, i, t.to_string(), g);
    Some(match kind {
        "uidevice" => {
            let new = yes(s, "has_uiconfiguration_settings");
            let mut o = vec![line(yes(s, "has_backlight"), 1, "When the brightness changes on NAME", "Screen")];
            for (i, t, g) in [
                (4, "When the proximity sensor detects an object is near NAME", "Sensors"), (5, "When the proximity sensor detects no object is near NAME", "Sensors"), (12, "When motion is detected by the proximity sensor on NAME", "Sensors"),
                (6, "When the screensaver starts on NAME", "Screensaver"), (7, "When the screensaver stops on NAME", "Screensaver"), (8, "When Dark Mode is enabled on NAME", "Dark mode"), (9, "When Dark Mode is disabled on NAME", "Dark mode"),
                (10, "When Night Schedule is enabled on NAME", "Dark mode"), (11, "When Night Schedule is disabled on NAME", "Dark mode"),
            ] { o.push(line(new, i, t, g)) }
            for (_, name, on, off) in sensors(s) { o.extend([line(true, on, &format!("When {name} Starts Sensing on NAME"), "Sensors"), line(true, off, &format!("When {name} Ends Sensing on NAME"), "Sensors")]) }
            o
        }
        "intercom" => {
            let can = |n: &str| !get(s, n).eq_ignore_ascii_case("false");
            let door = yes(s, "isDoorStation");
            let mut o: Vec<_> = [
                (1, "When NAME is receiving a new incoming call"), (2, "When NAME is making a new outgoing call"), (3, "When a call has started on NAME"), (4, "When a call has ended on NAME"), (5, "When a call has been paused on NAME"),
                (6, "When a call has resumed on NAME"), (7, "When a call has accepted on NAME"),
            ].iter().map(|(i, t)| line(true, *i, t, "Calls")).collect();
            for (on, i, t) in [
                (can("hasDoNotDisturb"), 11, "When the DND setting has changed on NAME"), (can("hasAutoAnswer") && !door, 12, "When the Auto Answer setting has changed on NAME"), (can("hasCamera"), 14, "When the Send video setting has changed on NAME"),
                (can("hasMonitorMode"), 13, "When the Monitor Mode setting has changed on NAME"), (can("useRinger"), 16, "When the Ringer Volume has changed on NAME"), (can("useSpeaker"), 17, "When the Speaker Volume has changed on NAME"),
                (can("useMicrophone"), 18, "When the Microphone Gain has changed on NAME"),
            ] { o.push(line(on, i, t, "Settings")) }
            for b in 1..=2 {
                let own = s.iter("custom_button").find(|x| get(x, "buttonId") == b.to_string()).filter(|x| yes(x, "useCustomButton")).map(|x| get(x, "customButtonLabel")).filter(|t| !t.is_empty());
                let name = own.clone().unwrap_or_else(|| format!("Custom Button {b}"));
                o.extend([line(yes(s, "hasButtons") || own.is_some(), 18 + b, &format!("When {name} is pressed on NAME"), "Buttons"), line(yes(s, "hasButtons") || own.is_some(), 20 + b, &format!("When {name} is released on NAME"), "Buttons")]);
            }
            o
        }
        "control4_remote_gen" => (0..5).map(|n| line(true, 150 + n, &format!("When NAME is below {}%", 25 - 5 * n), "Battery")).collect(),
        "uibutton" => vec![line(true, 1, "When NAME is selected", "Button")],
        _ => return None,
    })
}
