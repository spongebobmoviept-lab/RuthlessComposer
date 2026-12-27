//! Plans against made-up drivers: every rule about Control4 that the writer relies on.
use c4_area_plan::{drivers::Drivers, writer::{write, Stamp, Written}};
use c4_ctx::{c4_core::xml::Element, json, Value};
use std::path::Path;

fn conn(id: i64, name: &str, kind: i64, takes: bool, class: &str) -> String {
    format!("<connection><id>{id}</id><connectionname>{name}</connectionname><type>{kind}</type><consumer>{}</consumer><classes><class><classname>{class}</classname></class></classes></connection>", if takes { "True" } else { "False" })
}
fn driver(more: &str, conns: &[String]) -> String { format!("<devicedata><name>x</name>{more}<connections>{}</connections></devicedata>", conns.concat()) }

/// What a driver file says a thing can do: commands, conditionals or events, as (name, sentence).
fn can(list: &str, one: &str, rows: &[(i64, &str, &str)]) -> String {
    format!("<{list}>{}</{list}>", rows.iter().map(|(i, n, d)| format!("<{one}><id>{i}</id>{}<description>{d}</description></{one}>", if n.is_empty() { String::new() } else { format!("<name>{n}</name>") })).collect::<String>())
}
/// A folder with the drivers of a small house.
fn drivers(dir: &Path) {
    let own = |class| conn(5001, "Its device", 2, true, class);
    let put = |f: &str, t: String| std::fs::write(dir.join(f), t).unwrap();
    put("roomdevice.c4i", driver("", &[conn(1, "Video End-Point", 7, true, "VIDEO_SELECTION"), conn(2, "Audio End-Point", 7, true, "AUDIO_SELECTION"), conn(3, "Video's Audio", 7, true, "AUDIO_SELECTION"), conn(4, "Video Volume", 7, true, "AUDIO_VOLUME"), conn(5, "Audio Volume", 7, true, "AUDIO_VOLUME")]));
    let light = can("commands", "command", &[(1, "ON", "Turn on the NAME"), (2, "OFF", "Turn off the NAME"), (3, "TOGGLE", "Toggle the NAME"), (4, "SET_BRIGHTNESS_TARGET", "WHAT the brightness to VALUE on the NAME TIME_STRING"), (5, "SET_COLOR_TARGET", "WHAT the color to COLOR on the NAME TIME_STRING")])
        + &can("conditionals", "conditional", &[(1, "LIGHT_ON", "NAME is on"), (2, "LIGHT_OFF", "NAME is off"), (3, "IS_BRIGHTNESS_CURRENT", "NAME brightness is LOGIC VALUE")])
        + &can("events", "event", &[(100, "LIGHT_ON", "When NAME turns on"), (101, "LIGHT_OFF", "When NAME turns off"), (2, "PUSH", "When NAME BTN_NAME button is pushed")]);
    put("light_v2.c4i", driver(&format!("<small>devices_sm\\light.gif</small><control>light_v2</control>{light}"), &[own("LIGHT_V2")]));
    // Parts with plain connections: they hold on to the same numbers of their device.
    put("contact_part.c4i", driver(&format!("<control>control4_contactsingle</control>{}", can("events", "event", &[(1, "", "When the NAME opens"), (2, "", "When the NAME closes")])), &[conn(1, "Contact Sensor", 1, true, "CONTACT_SENSOR")]));
    put("contact.c4z.c4i", driver("<proxy>contact_part</proxy>", &[conn(1, "Contact", 1, false, "CONTACT_SENSOR")]));
    put("door_part.c4i", driver(&format!("<control>control4_relaysingle</control>{}{}", can("commands", "command", &[(0, "", "Open the NAME"), (1, "", "Close the NAME")]), can("conditionals", "conditional", &[(0, "", "NAME is opened"), (1, "", "NAME is closed")])),
        &[conn(1, "Relay", 1, true, "RELAY"), conn(2, "Contact Sensor", 1, true, "CONTACT_SENSOR")]));
    put("door.c4i", driver("<proxy>door_part</proxy>", &[conn(1, "Relay", 1, false, "RELAY"), conn(2, "Contact", 1, false, "CONTACT_SENSOR"), conn(9, "Other", 1, false, "RELAY")]));
    // A driver with commands of its own, and a thermostat, which says what it can do only when it is asked.
    put("horn.c4i", driver("<proxy>tv</proxy><config><commands><command><name>Say</name><description>Say PARAM1 at PARAM2</description><params><param><name>Text</name><type>STRING</type></param><param><name>Loudness</name><type>RANGED_INTEGER</type><minimum>0</minimum><maximum>10</maximum></param></params></command></commands></config>", &[conn(5001, "Horn", 2, false, "TV")]));
    put("thermostat_part.c4i", driver("<control>thermostatV2</control>", &[own("THERMOSTAT")]));
    put("thermostat.c4i", driver("<proxy>thermostat_part</proxy><capabilities><can_heat>True</can_heat><can_cool>True</can_cool><hvac_modes>Off,Heat,Cool</hvac_modes></capabilities>", &[conn(5001, "Thermostat", 2, false, "THERMOSTAT")]));
    put("keypad_proxy.c4i", driver("", &[own("KEYPAD")]));
    put("tv.c4i", driver("", &[own("TV"), conn(7000, "Video Selection", 7, false, "VIDEO_SELECTION"), conn(7001, "Audio Selection", 7, false, "AUDIO_SELECTION"), conn(7002, "Volume", 7, false, "AUDIO_VOLUME")]));
    put("lamp.c4i", driver("<proxy>light_v2</proxy><events><event><id>40</id><name>Overheated</name></event></events>", &[
        conn(5001, "Lamp", 2, false, "LIGHT_V2"), conn(1, "Load", 1, true, "PANEL_DIM_LIGHT"),
        conn(300, "Top Button Link", 1, false, "BUTTON_LINK"), conn(301, "Bottom Button Link", 1, false, "BUTTON_LINK"), conn(302, "Toggle Button Link", 1, false, "BUTTON_LINK"),
    ]));
    put("din_rail_dimmer.c4i", driver("<capabilities><dimmer>True</dimmer><number_of_proxy_lights>2</number_of_proxy_lights></capabilities>", &[]));
    put("control4_pad.c4i", driver("<proxies><proxy proxybindingid=\"5001\" name=\"Pad\">keypad_proxy</proxy></proxies>", &[conn(5001, "Pad", 2, false, "KEYPAD")]));
    put("other_pad.c4i", driver("<proxy>keypad_proxy</proxy>", &[conn(5001, "Pad", 2, false, "KEYPAD")]));
    // Its bus is 5001, and the keypad itself 5002.
    put("control4_bus_pad.c4i", driver("<proxy>keypad_proxy</proxy>", &[conn(5001, "485 Bus", 1, true, "485_BUS"), conn(5002, "Keypad", 2, false, "KEYPAD")]));
    put("screen.c4i", driver("<proxies><proxy name=\"Screen\" small_image=\"a.gif\">tv</proxy></proxies>", &[
        conn(5001, "TV", 2, false, "TV"), conn(6001, "Network", 4, true, "TCP"), conn(2000, "HDMI 1", 5, true, "HDMI"), conn(2001, "HDMI 2", 5, true, "HDMI"),
    ]));
    // A TV with a sound output of its own.
    put("loud.c4i", driver("<proxy>tv</proxy>", &[conn(5001, "TV", 2, false, "TV"), conn(2000, "HDMI 1", 5, true, "HDMI"), conn(2001, "HDMI 2", 5, true, "HDMI"), conn(2100, "Sound Out", 6, false, "STEREO")]));
    put("player.c4i", driver("<proxy>tv</proxy>", &[conn(5001, "Player", 2, false, "TV"), conn(1000, "HDMI Out", 5, false, "HDMI")]));
    // One choice of the receiver is there twice, for the picture and for the sound, and one input is not for people.
    let hidden = conn(2999, "Global Input", 5, true, "HDMI").replace("</type>", "</type><hidden>True</hidden>");
    put("receiver.c4i", driver("<proxy>tv</proxy>", &[conn(5001, "Receiver", 2, false, "TV"), hidden, conn(2000, "INPUT CD", 5, true, "HDMI"), conn(2001, "INPUT GAME", 5, true, "HDMI"), conn(2100, "INPUT CD", 6, true, "DIGITAL_COAX")]));
    put("streamer.c4i", driver("<proxy>tv</proxy>", &[conn(5001, "Streamer", 2, false, "TV"), conn(1100, "Coax Out", 6, false, "DIGITAL_COAX")]));
    put("alone.c4i", driver("<proxy>alone</proxy>", &[conn(1, "Relay", 1, true, "RELAY")]));
    put("uidevice.c4i", driver("", &[own("UIDEVICE")]));
    put("uidevice_ts_t3.c4i", driver("<proxy>uidevice</proxy>", &[conn(5001, "Screen", 2, false, "UIDEVICE")]));
}

fn run(plan: Value) -> Result<(Written, Element), Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let d = Drivers::new(|f| Some(dir.path().join(f)).filter(|p| p.is_file()));
    let w = write(&plan, &d, &Stamp { now: "NOW".into(), project: "P".into(), places: "T".into() })?;
    let x = Element::parse(&w.xml).unwrap();
    Ok((w, x))
}

fn house() -> Value {
    json!({
        "house": "Test & House", "latitude": 42.1, "longitude": -72.6, "floors": [{ "name": "Main", "rooms": ["Kitchen", "Rack"] }],
        "devices": [
            { "name": "Module", "room": "Rack", "driver": "din_rail_dimmer.c4i" },
            { "name": "Cans", "room": "Kitchen", "driver": "lamp.c4i", "watts": 80 },
            { "name": "Lamp", "room": "Kitchen", "driver": "lamp.c4i" },
            { "name": "Keypad", "room": "Kitchen", "driver": "control4_pad.c4i" },
            { "name": "TV", "room": "Kitchen", "driver": "screen.c4i", "address": "10.0.0.9", "settings": { "Port": 23 } },
            { "name": "Player", "room": "Rack", "driver": "player.c4i" },
            { "name": "Gate", "room": "Rack", "driver": "alone.c4i" }
        ],
        "cables": [{ "from": "Module", "to": "Cans" }, { "from": "Lamp", "to": "Module" }, { "from": "Player", "to": "TV:HDMI 2" }],
        "rooms": { "Kitchen": { "watch": "TV" } }
    })
}

fn with(more: Value) -> Value {
    let mut h = house();
    for (k, v) in more.as_object().unwrap() { h[k] = v.clone() }
    h
}

fn item<'e>(x: &'e Element, name: &str, kind: &str) -> &'e Element {
    x.iter("item").find(|i| i.child_text("name") == Some(name) && i.child_text("type") == Some(kind)).unwrap_or_else(|| panic!("no {name} of type {kind}"))
}
fn id<'e>(x: &'e Element, name: &str, kind: &str) -> &'e str { item(x, name, kind).child_text("id").unwrap() }
/// Every connection: giver, its number, taker, its number.
fn links(x: &Element) -> Vec<(String, String, String, String)> {
    let t = |e: &Element, k: &str| e.child_text(k).unwrap().to_string();
    x.iter("boundbinding").flat_map(|b| b.iter("bound").map(|o| (t(b, "deviceid"), t(b, "bindingid"), t(o, "deviceid"), t(o, "bindingid"))).collect::<Vec<_>>()).collect()
}
fn linked(x: &Element, a: &str, i: i64, b: &str, j: i64) -> bool { links(x).contains(&(a.into(), i.to_string(), b.into(), j.to_string())) }

#[test]
fn a_house_with_its_devices_and_cables() {
    let (w, x) = run(house()).unwrap();
    // The device, its part, and the join between the two.
    let (tv, screen) = (id(&x, "TV", "6"), item(&x, "TV", "7"));
    assert!(linked(&x, tv, 5001, screen.child_text("id").unwrap(), 5001));
    assert_eq!(screen.find_text("itemdata/config_data_file"), Some("tv.c4i"));
    assert_eq!(screen.find_text("itemdata/small_image"), Some("a.gif"));
    assert_eq!(item(&x, "Lamp", "7").find_text("itemdata/small_image"), Some("devices_sm\\light.gif"));
    // A driver that is its own part is one item.
    assert_eq!(item(&x, "Gate", "7").find_text("c4i"), Some("alone.c4i"));
    assert!(!x.iter("item").any(|i| i.child_text("name") == Some("Gate") && i.child_text("type") == Some("6")));
    // Channels of a module are counted from 100, each used once, and a cable may be written either way round.
    let module = id(&x, "Module", "6");
    assert!(linked(&x, module, 100, id(&x, "Cans", "6"), 1) && linked(&x, module, 101, id(&x, "Lamp", "6"), 1));
    // Picture sits on the parts, and the wish for the second HDMI is followed.
    let player = id(&x, "Player", "7");
    assert!(linked(&x, player, 1000, screen.child_text("id").unwrap(), 2001));
    // A room that watches a TV hears it too.
    let room = id(&x, "Kitchen", "8");
    let s = screen.child_text("id").unwrap();
    assert!(linked(&x, s, 7000, room, 1) && linked(&x, s, 7001, room, 3) && linked(&x, s, 7002, room, 4));
    // Watts: what the plan says, or 50 and told.
    assert_eq!(item(&x, "Cans", "6").child_text("state"), Some("<State><WATTS>80</WATTS></State>"));
    assert_eq!(item(&x, "Lamp", "6").child_text("state"), Some("<State><WATTS>50</WATTS></State>"));
    // Its place on the map says the time zone.
    assert_eq!(w.guessed, ["House: time zone America/New_York, from the place on the map", "Kitchen/Lamp: 50 watts"]);
    // The address is in the file, the settings are for later.
    let n = x.find("networkbindings/networkbinding").unwrap();
    assert_eq!((n.child_text("deviceid"), n.child_text("networkbindingid"), n.child_text("addr")), (Some(tv), Some("6001"), Some("10.0.0.9")));
    assert_eq!((w.settings[0].name.as_str(), w.settings[0].value.as_str(), w.settings[0].item.to_string().as_str()), ("Port", "23", tv));
    // Only what a controller does not have built in.
    assert!(w.drivers.contains(&"lamp.c4i".to_string()) && !w.drivers.iter().any(|d| d.contains("agent")));
}

#[test]
fn the_file_is_whole() {
    let (_, x) = run(with(json!({ "variables": [{ "name": "V" }] }))).unwrap();
    let parts: Vec<&str> = x.children.iter().map(|c| c.name.as_str()).collect();
    assert_eq!((x.name.as_str(), parts), ("currentstate", vec!["properties", "systemitems", "bindings", "networkbindings", "variables", "event_mgr", "plugins"]));
    let mut ids: Vec<i64> = x.iter("item").map(|i| i.find_i64("id").unwrap()).chain(x.iter("variable").map(|v| v.attr("variableid").unwrap().parse().unwrap())).collect();
    let (n, last) = (ids.len(), x.find_i64("properties/iditemcurrent").unwrap());
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "every number once: items and variables share them");
    assert_eq!(ids.iter().filter(|i| **i < 100_000).max(), Some(&last));
    assert_eq!(item(&x, "Test & House", "1").attr("majorversion"), Some("4"));
}

#[test]
fn scenes_and_keypads() {
    let plan = json!({
        "scenes": [{ "name": "Bright", "lights": { "Cans": 100 } }, { "name": "Night", "seconds": 2, "lights": { "Cans": 0, "Lamp": 5 }, "then": "bright" }],
        "keypads": { "Keypad": [{ "name": "Cans", "size": 2, "toggle": "Cans" }, { "name": "Night", "scene toggle": "Night" }, { "name": "Party", "do": [{ "light": "Lamp" }], "when": "tapped twice" }] }
    });
    let (w, x) = run(with(plan)).unwrap();
    let (pad, agent) = (id(&x, "Keypad", "7"), id(&x, "Advanced Lighting", "9"));
    // The second key starts at the third place. Scene 1 toggles at 3 x 1 + 3.
    assert!(linked(&x, id(&x, "Cans", "6"), 302, pad, 300) && linked(&x, agent, 6, pad, 306), "{:?}", links(&x));
    assert_eq!(w.meant[&(agent.to_string(), 6)], "Scene Night Toggle Button Link");
    let keys = Element::parse(item(&x, "Keypad", "7").child_text("state").unwrap()).unwrap();
    let of = |k: &str| keys.iter("KEYPAD_BUTTON_INFO").map(|b| b.child_text(k).unwrap()).collect::<Vec<_>>();
    assert_eq!((of("BUTTON_ID"), of("SLOTS"), of("LED_BEHAVIOR")), (vec!["0", "2", "3"], vec!["2", "1", "1"], vec!["0", "0", "2"]));
    // A key tapped twice: 5000 + 100 x its place + 3.
    let e = x.find("event_mgr/event").unwrap();
    assert_eq!((e.child_text("deviceid"), e.child_text("eventid")), (Some(pad), Some("5303")));
    let scenes = Element::parse(item(&x, "Advanced Lighting", "9").child_text("state").unwrap()).unwrap();
    let night = scenes.iter("AdvScene").nth(1).unwrap();
    assert_eq!((night.child_text("scene_id"), night.child_text("toggle_id")), (Some("1"), Some("0")));
    assert!(night.iter("element").all(|e| e.child_text("levelRate") == Some("2000")));
    // Scenes hold the light part, not the device.
    assert!(night.iter("device_id").any(|d| d.text == id(&x, "Lamp", "7")));
}

#[test]
fn a_device_holds_its_part_where_its_file_says() {
    let mut p = house();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Wired Pad", "room": "Kitchen", "driver": "control4_bus_pad.c4i" }));
    let (w, x) = run(p).unwrap();
    let (own, part) = (id(&x, "Wired Pad", "6"), id(&x, "Wired Pad", "7"));
    assert!(linked(&x, own, 5002, part, 5001) && !linked(&x, own, 5001, part, 5001), "{:?}", links(&x));
    // The one with 5001 stays as it was.
    assert!(linked(&x, id(&x, "Keypad", "6"), 5001, id(&x, "Keypad", "7"), 5001));
    // Its buttons can be joined, and nobody is offered the inside of it.
    let plugs = w.plugs.iter().find(|t| t.at == "Kitchen/Wired Pad").unwrap();
    assert!(plugs.all.iter().all(|e| e.name != "Keypad") && plugs.all.iter().any(|e| e.gives && e.button.is_none()), "{plugs:?}");
}

#[test]
fn a_keypad_that_brings_its_own_keys() {
    let mut p = with(json!({ "scripts": [{ "when": { "key": 3, "on": "Wall" }, "do": [{ "light": "Lamp" }] }] }));
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Wall", "room": "Kitchen", "driver": "other_pad.c4i" }));
    let (_, x) = run(p).unwrap();
    let e = x.find("event_mgr/event").unwrap();
    assert_eq!((e.child_text("deviceid"), e.child_text("eventid")), (Some(id(&x, "Wall", "7")), Some("5301")));
}

#[test]
fn scripts() {
    let plan = json!({
        "variables": [{ "name": "Away", "kind": "yes/no" }, { "name": "Guests", "value": 2 }, { "name": "Mode", "kind": "text", "value": "Day" }],
        "schedules": [{ "name": "Dusk", "at": "sunset", "minutes": -15, "days": "weekends", "do": [{ "room off": "Kitchen" }] }],
        "scripts": [
            // A made-up line about a TV: its file says nothing about it, so it goes out as it stands, and that is told.
            { "when": { "variable": "Guests" }, "do": [
                { "if": [{ "Away": "yes", "Guests": ">= 3" }, { "Mode": "Night" }], "then": [{ "wait": 0.5 }, { "stop": true }], "else": [{ "set": "Guests", "add": 1 }] },
                { "device": "TV", "command": "SET_INPUT", "with": { "INPUT": 2 } }] },
            { "when": { "device": "Lamp", "event": "overheated" }, "do": [{ "light": "Lamp", "to": 40, "seconds": 3 }] }]
    });
    // Without a position the sun would set hours off, so that is said and nothing is written.
    let mut lost = with(plan.clone());
    lost["latitude"] = Value::Null;
    assert!(run(lost).unwrap_err().iter().any(|e| e.contains("latitude and longitude")));
    let (w, x) = run(with(plan)).unwrap();
    assert!(w.guessed.iter().any(|g| g.contains("SET_INPUT is sent just as the plan has it")), "{:?}", w.guessed);
    let ev: Vec<(&str, &str)> = x.iter("event").map(|e| (e.child_text("deviceid").unwrap(), e.child_text("eventid").unwrap())).collect();
    let var = |n: &str| x.iter("variable").find(|v| v.attr("name") == Some(n)).and_then(|v| v.attr("variableid")).unwrap();
    // Schedules come first, then the scripts in the order of the plan.
    assert!(ev.contains(&("100001", var("Guests"))) && ev.contains(&(id(&x, "Lamp", "6"), "40")) && ev.contains(&("100100", "1")), "{ev:?}");
    let guests = x.iter("event").find(|e| e.child_text("deviceid") == Some("100001")).unwrap();
    let lines: Vec<&Element> = guests.iter("codeitem").collect();
    let ids: Vec<&str> = lines.iter().map(|l| l.child_text("id").unwrap()).collect();
    assert_eq!(ids.len(), { let mut v = ids.clone(); v.sort_unstable(); v.dedup(); v.len() }, "every line its own number");
    // One "if" with two more conditions next to it, joined by And and Or.
    let first = lines[1];
    let joined: Vec<(&str, &str)> = first.child("expression").unwrap().children.iter().map(|l| (l.child_text("type").unwrap(), l.child_text("display").unwrap())).collect();
    let says = |words: &str, name: &str| format!("#!\"{words}\";VNAME=\"VNAME:100001,{}\"", var(name));
    assert_eq!(first.child_text("display"), Some(says("If {VNAME} is True", "Away").as_str()));
    assert_eq!(joined, [("6", "AND"), ("2", says("{VNAME} GREATER THAN OR EQUAL TO 3", "Guests").as_str()), ("6", "OR"), ("2", says("{VNAME} EQUAL TO 'Night'", "Mode").as_str())]);
    let c = first.find("cmdcond/deviceconditional").unwrap();
    assert_eq!((c.attr("name"), c.attr("owneriditem"), c.find_text("param")), (Some("=="), Some(var("Away")), Some("1")));
    assert_eq!(first.find("subitems").unwrap().iter("static").next().unwrap().text, "500");
    assert!(lines.iter().any(|l| l.child_text("type") == Some("4")));
    // Stop is RETURN. The word STOP is taken and does nothing.
    assert!(lines.iter().any(|l| l.find_text("cmdcond/devicecommand/command") == Some("RETURN") && l.child_text("display") == Some("Stop")));
    // A command goes to the part of a device.
    assert!(lines.iter().any(|l| l.child_text("device") == Some(id(&x, "TV", "7")) && l.find_text("cmdcond/devicecommand/command") == Some("SET_INPUT")));
    let entry = item(&x, "Scheduler", "9").iter("value").find(|v| v.attr("name") == Some("entry_data")).unwrap();
    let entry = Element::parse(&entry.text).unwrap();
    assert_eq!((entry.iter("offset").next().unwrap().text.as_str(), entry.iter("offset_minutes").next().unwrap().text.as_str(), entry.iter("daymask").next().unwrap().text.as_str()), ("2", "-15", "65"));
}

#[test]
fn everything_wrong_is_said_at_once() {
    let bad = run(with(json!({
        "colour": 1,
        "cables": [{ "from": "Gate", "to": "TV" }, { "from": "Nothing", "to": "TV" }],
        "scenes": [{ "name": "S", "lights": { "Cans": 101, "TV": 5 }, "then": "Gone" }],
        "keypads": { "Keypad": [{ "size": 4, "scene": "Gone" }, { "size": 4 }], "TV": [] },
        "schedules": [{ "name": "Noon", "at": "25:00" }, { "name": "Never", "at": "12:00", "days": ["Caturday"] }],
        "scripts": [{ "when": { "device": "Lamp", "event": "Explodes" }, "do": [{ "dance": 1 }, { "light": "Lamp", "to": "blue" }, { "wait": "long" }, { "while": { "A": 1, "B": 2 }, "do": [] }] }]
    }))).err().unwrap();
    for part in ["\"colour\" is not a part of a plan", "nothing free on them", "no device called \"Nothing\"", "\"101\" is not a level", "Kitchen/TV is not a light", "no scene called \"Gone\"", "take 8 places, and it has 6", "TV is not a keypad", "\"25:00\" is not a time", "\"Caturday\" is not a day", "no event \"Explodes\"", "A step I do not know", "\"blue\" is not on, off", "not a number of seconds", "only have one condition"] {
        assert!(bad.iter().any(|b| b.contains(part)), "{part} is missing in {bad:#?}");
    }
    // A name that could be two things is not guessed.
    let mut p = house();
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "TV", "room": "Rack", "driver": "screen.c4i" }));
    assert_eq!(run(p).err().unwrap(), ["\"TV\" could be Kitchen/TV, Rack/TV"], "in its own room a name is clear, on a cable it is not");
    let mut p = house();
    p["devices"][0]["driver"] = json!("gone.c4z");
    assert_eq!(run(p).err().unwrap(), ["Rack/Module: the driver file gone.c4z is not here"], "what hangs on it is not wrong because of that");
}

/// A device nobody has a driver for yet waits. The house is made without it, and without what is about it.
#[test]
fn a_device_without_a_driver_waits() {
    let mut p = with(json!({ "variables": [{ "name": "Away", "kind": "yes/no" }], "scripts": [
        { "when": { "variable": "Away" }, "do": [{ "device": "Alarm", "command": "Arm" }, { "if": { "Alarm": "armed" }, "then": [{ "wait": 1 }], "else": [{ "wait": 2 }] }, { "wait": 3 }] },
        { "when": { "device": "Alarm", "event": "Armed" }, "do": [{ "wait": 4 }] }] }));
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Alarm", "room": "Rack" }));
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Alarm", "to": "TV" }));
    let (w, x) = run(p.clone()).unwrap();
    assert_eq!(w.waiting, ["Rack/Alarm"]);
    assert!(!x.iter("item").any(|i| i.child_text("name") == Some("Alarm")));
    let waits: Vec<&str> = x.iter("codeitem").filter_map(|l| l.find("cmdcond/devicecommand/params")?.iter("static").next().map(|s| s.text.as_str())).collect();
    assert_eq!(waits, ["3000"], "only what does not need it");
    // Two that are called the same are still two.
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Alarm", "room": "Kitchen" }));
    assert_eq!(run(p).err().unwrap(), ["\"Alarm\" could be Kitchen/Alarm, Rack/Alarm"]);
}

/// Speakers have no driver, and need none. They are no part of the project, and their cable is still pulled.
#[test]
fn what_needs_no_driver_is_nothing_that_waits() {
    let mut p = house();
    for (n, k) in [("Speakers", "speaker"), ("Access Point", "access point")] { p["devices"].as_array_mut().unwrap().push(json!({ "name": n, "room": "Kitchen", "driver": "none", "kind": k })) }
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Player:Zone 2", "to": "Kitchen/Speakers", "key": "W9" }));
    let before = run(house()).unwrap().0;
    let (w, x) = run(p.clone()).unwrap();
    assert_eq!((&w.waiting, w.items, w.connections), (&vec![], before.items, before.connections));
    assert!(!x.iter("item").any(|i| i.child_text("name") == Some("Speakers")));
    let j = w.joined.iter().find(|j| j.key == "W9").unwrap();
    assert_eq!((j.from.as_str(), j.out.as_str(), j.to.as_str(), j.kind.as_str()), ("Rack/Player", "Zone 2", "Kitchen/Speakers", "SPEAKER"));
    // The driver is still to be found, and what is known of the cable is told all the same.
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Bar", "room": "Kitchen" }));
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Player", "to": "Bar", "kind": "HDMI" }));
    let w = run(p).unwrap().0;
    assert_eq!((&w.waiting[..], w.joined.iter().filter(|j| j.to == "Kitchen/Bar").count()), (&["Kitchen/Bar".to_string()][..], 1));
}

/// Where the next light can hang: the outputs of the modules that nothing is on.
#[test]
fn the_free_outputs_of_the_modules() {
    let of = |p: Value| run(p).unwrap().0.modules.into_iter().map(|m| (m.full, m.free, m.fits)).collect::<Vec<_>>();
    let me = |free: &[usize]| vec![("Rack/Module".to_string(), free.to_vec(), vec!["lamp.c4i".to_string()])];
    assert_eq!(of(house()), me(&[]), "both of its outputs have a light");
    let mut p = house();
    p["cables"].as_array_mut().unwrap().remove(0);
    assert_eq!(of(p), me(&[2]), "the one that is left takes the first");
    let mut p = house();
    p["cables"][1]["to"] = json!("Module:2");
    p["cables"].as_array_mut().unwrap().remove(0);
    assert_eq!(of(p), me(&[1]));
}

/// A cable that names no input takes one that is for people, and that no other cable uses under the same name.
/// #31: two outputs, and more lights than that. None is laid on an output that has a light, and who asks is told.
#[test]
fn a_light_without_an_output_is_told() {
    let house = |cables: Value| run(json!({ "floors": [{ "name": "Main", "rooms": ["Den", "Rack"] }], "devices": [{ "name": "M", "room": "Rack", "driver": "din_rail_dimmer.c4i" }, { "name": "A", "room": "Den", "driver": "lamp.c4i" }, { "name": "B", "room": "Den", "driver": "lamp.c4i" }, { "name": "C", "room": "Den", "driver": "lamp.c4i" }], "cables": cables }));
    let none = |r: Result<(Written, Element), Vec<String>>, l: &str| assert_eq!(r.map(|_| ()).unwrap_err(), [format!("M and {l}: no output of Rack/M is free for Den/{l}, all 2 have a cable already")]);
    none(house(json!([{ "from": "M:1", "to": "A" }, { "from": "M", "to": "B" }, { "from": "M", "to": "C" }])), "C");
    // Written the other way round, and one that would take the place that a later cable names.
    let turned = house(json!([{ "from": "M", "to": "A" }, { "from": "M", "to": "B" }, { "from": "C", "to": "M" }])).map(|_| ()).unwrap_err();
    assert_eq!(turned, ["C and M: no output of Rack/M is free for Den/C, all 2 have a cable already"]);
    none(house(json!([{ "from": "M", "to": "A" }, { "from": "M", "to": "B" }, { "from": "M:1", "to": "C" }])), "B");
    // As many as there are, in any order; and what the plan itself puts on one output stays there.
    let at = |cables: Value| { let (_, x) = house(cables).unwrap(); let part = |l: &str| item(&x, l, "6").iter("item").map(|i| i.child_text("id").unwrap().to_string()).collect::<Vec<_>>(); let all = links(&x); ["A", "B"].map(|l| (l.to_string(), all.iter().find(|k| k.0 == id(&x, "M", "6") && part(l).contains(&k.2)).unwrap().1.clone())).to_vec() };
    let said = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    assert_eq!(at(json!([{ "from": "M", "to": "A" }, { "from": "M:1", "to": "B" }])), said(&[("A", "101"), ("B", "100")]));
    assert_eq!(at(json!([{ "from": "M:1", "to": "A" }, { "from": "M:1", "to": "B" }])), said(&[("A", "100"), ("B", "100")]));
}

#[test]
fn a_cable_without_a_name_takes_an_input_of_its_own() {
    let mut p = house();
    p["devices"].as_array_mut().unwrap().extend([json!({ "name": "Receiver", "room": "Rack", "driver": "receiver.c4i" }), json!({ "name": "Streamer", "room": "Rack", "driver": "streamer.c4i" })]);
    let into = |cables: Value| { let mut p = p.clone(); p["cables"] = cables; let w = run(p).unwrap().0; let v: Vec<String> = w.joined.iter().filter(|j| j.to == "Rack/Receiver").map(|j| format!("{} {}", j.kind, j.into)).collect(); (v, w) };
    let (hdmi, coax) = (json!({ "from": "Player", "to": "Receiver", "kind": "HDMI" }), json!({ "from": "Streamer", "to": "Receiver:INPUT CD", "kind": "DIGITAL_COAX" }));
    // Whichever of the two is written first.
    assert_eq!(into(json!([hdmi, coax])).0, ["HDMI INPUT GAME", "DIGITAL_COAX INPUT CD"]);
    assert_eq!(into(json!([coax, hdmi])).0, ["DIGITAL_COAX INPUT CD", "HDMI INPUT GAME"]);
    let (v, w) = into(json!([hdmi]));
    assert_eq!(v, ["HDMI INPUT CD"], "alone it takes the first one, but never the hidden one");
    // The hidden one is not offered either, except when a plan names it: then it is seen.
    let names = |w: &Written| w.plugs.iter().find(|x| x.at == "Rack/Receiver").unwrap().all.iter().filter(|e| !e.gives).map(|e| e.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&w), ["INPUT CD", "INPUT GAME"]);
    assert!(names(&into(json!([{ "from": "Player", "to": "Receiver:Global Input" }])).1).contains(&"Global Input".to_string()));
}

/// Somebody deleted a door that scripts still speak of: the plan says which script it is, and which line.
#[test]
fn a_line_that_needs_something_that_is_gone_is_said_with_its_script() {
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let here = c4_area_plan::example::Here::of_folder(dir.path());
    let look = |p: &Value| c4_area_plan::shown(p, &here, Path::new("/"));
    let mut p = with(json!({
        "keypads": { "Keypad": [{ "name": "Night", "do": [{ "device": "Rack/Horn", "command": "Say" }] }] },
        "scripts": [{ "when": { "device": "Rack/Horn", "event": "Opened" }, "do": [{ "light": "Lamp", "to": "off" }] }, { "when": { "key": "Night", "on": "Keypad" }, "do": [{ "if": { "Rack/Horn": "open" }, "then": [{ "light": "Lamp" }] }] }],
        "schedules": [{ "name": "Morning", "at": "07:00", "do": [{ "light": "Lamp" }, { "device": "Rack/Horn", "command": "Say" }] }],
    }));
    let l = look(&p);
    let text: Vec<&str> = l["problems"].as_array().unwrap().iter().map(|x| x["text"].as_str().unwrap()).collect();
    assert_eq!(text.len(), 4, "{text:#?}");
    assert_eq!(text[0], "Rack Horn is not in this plan. The script \"When Rack Horn: Opened\" waits for it");
    assert!(text[1].starts_with("Rack Horn is not in this plan. The script \"When \"Night\" on Kitchen Keypad is pressed\" needs it: If Rack Horn is open"), "{}", text[1]);
    assert!(text[2].contains("The schedule \"Morning\" needs it") && text[3].contains("The button \"Night\" on Kitchen Keypad needs it"), "{text:#?}");
    assert_eq!((&l["problems"][1]["line"]["more"], &l["problems"][3]["line"]["keypad"]), (&json!(true), &json!("Kitchen/Keypad")));
    // Without those lines the plan is right again.
    while let Some(x) = c4_area_plan::names::lost(&p).first() { assert!(c4_area_plan::names::unline(&mut p, x)) }
    let l = look(&p);
    assert_eq!((&l["ok"], &l["problems"]), (&json!(true), &json!([])));
}

/// Where the next line can go: the ends of the devices that a cable fits, what a room could use, and the buttons of the keypads.
#[test]
fn the_ends_that_a_line_can_go_to() {
    let mut p = with(json!({ "keypads": { "Keypad": [{ "name": "Cans", "toggle": "Cans" }, { "name": "Later" }, { "name": "Party", "do": [{ "light": "Lamp" }] }] } }));
    p["devices"].as_array_mut().unwrap().extend([json!({ "name": "Door", "room": "Rack", "driver": "door.c4i" }), json!({ "name": "Speakers", "room": "Kitchen", "driver": "none", "kind": "speaker" }), json!({ "name": "Wall", "room": "Rack", "driver": "other_pad.c4i" })]);
    let w = run(p.clone()).unwrap().0;
    // "<" takes a line, ">" gives one.
    let of = |w: &Written, at: &str, room: bool| w.plugs.iter().find(|x| x.at == at && x.room == room).map(|x| x.all.iter().map(|e| format!("{}{} {} {}{}{}", if e.gives { ">" } else { "<" }, e.name, e.kinds.join("+"), if e.free { "free" } else { "taken" }, if e.one { ", one" } else { "" }, e.button.map_or(String::new(), |b| format!(", button {b}{}", if e.steps { ", steps" } else { "" })))).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(of(&w, "Rack/Module", false), [">Channel 1 PANEL_DIM_LIGHT taken", ">Channel 2 PANEL_DIM_LIGHT taken"]);
    // A light: where buttons switch it, toggling first, and its cable from the module.
    assert_eq!(of(&w, "Kitchen/Cans", false), ["<Toggle BUTTON_LINK taken", "<On BUTTON_LINK free", "<Off BUTTON_LINK free", "<Load PANEL_DIM_LIGHT taken, one"]);
    assert_eq!(of(&w, "Kitchen/Lamp", false)[0], "<Toggle BUTTON_LINK free");
    // What only exists in the program (the network, a volume by itself) is nothing that a person joins.
    assert_eq!(of(&w, "Kitchen/TV", false), ["<HDMI 1 HDMI free, one", "<HDMI 2 HDMI taken, one", ">Video Selection VIDEO_SELECTION taken", ">Audio Selection AUDIO_SELECTION taken"]);
    assert_eq!(of(&w, "Rack/Player", false), [">HDMI Out HDMI taken", ">Video Selection VIDEO_SELECTION free", ">Audio Selection AUDIO_SELECTION free"]);
    assert_eq!(of(&w, "Rack/Gate", false), ["<Relay RELAY free, one"]);
    // What a device holds its own part with is not offered: only the relay that is left over.
    assert_eq!(of(&w, "Rack/Door", false), [">Other RELAY free"]);
    assert_eq!(of(&w, "Kitchen/Speakers", false), ["< SPEAKER free"]);
    // A button with a light, one that does nothing yet, one with steps of its own (it is seen, and takes no line), and room for one more.
    assert_eq!(of(&w, "Kitchen/Keypad", false), [">Cans BUTTON_LINK taken, one, button 0", ">Later BUTTON_LINK free, one, button 1", ">Party BUTTON_LINK taken, one, button 2, steps", ">New button BUTTON_LINK free, one"]);
    assert_eq!(of(&w, "Rack/Wall", false), Vec::<String>::new(), "a keypad of another maker brings its own buttons");
    // The room hears the TV that it watches without the plan saying so.
    assert_eq!(of(&w, "Kitchen", true), ["<watch VIDEO_SELECTION taken, one", "<watch sound AUDIO_SELECTION taken, one", "<listen AUDIO_SELECTION free, one", "<temperature TEMPERATURE free, one", "<security SECURITY_SYSTEM free, one", "<screen ONSCREEN_SELECTION free, one"]);
    assert!(of(&w, "Rack", true).iter().all(|e| e.contains("free")) && of(&w, "Main", true).is_empty(), "a floor uses nothing");

    // Every line says what it is in the plan.
    let line = |w: &Written, to: &str, into: &str| w.joined.iter().find(|j| j.to == to && j.into == into).cloned().unwrap_or_else(|| panic!("no line to {to}, {into}: {:?}", w.joined));
    assert_eq!((line(&w, "Kitchen/TV", "HDMI 2").cable, line(&w, "Kitchen/Cans", "Load").cable), (Some(2), Some(0)));
    assert_eq!((line(&w, "Kitchen", "watch").follows.as_str(), line(&w, "Kitchen", "watch sound").follows.as_str()), ("", "watch"));
    let b = line(&w, "Kitchen/Cans", "Toggle");
    assert_eq!((b.from.as_str(), b.out.as_str(), b.keypad.as_str(), b.button, b.cable), ("Kitchen/Keypad", "Cans", "Keypad", Some(0), None));

    // A cable with both names and its kind is taken as it stands, and a full keypad has no room for a seventh button.
    p["cables"].as_array_mut().unwrap().extend([json!({ "from": "Rack/Player:HDMI Out", "to": "Kitchen/TV:HDMI 1", "kind": "HDMI" }), json!({ "from": "Rack/Player:Zone 2", "to": "Kitchen/Speakers", "kind": "SPEAKER" })]);
    p["rooms"]["Kitchen"]["watch sound"] = json!("Rack/Player:Audio Selection");
    p["keypads"]["Keypad"] = json!([{ "name": "A", "size": 3 }, { "name": "B" }, { "name": "C" }, { "name": "D" }]);
    let w = run(p.clone()).unwrap().0;
    assert_eq!(of(&w, "Kitchen/TV", false)[0], "<HDMI 1 HDMI taken, one");
    assert_eq!((line(&w, "Kitchen/TV", "HDMI 1").cable, line(&w, "Kitchen", "watch sound").follows.as_str(), line(&w, "Kitchen", "watch sound").from.as_str()), (Some(3), "", "Rack/Player"));
    assert_eq!(of(&w, "Kitchen/Speakers", false), ["< SPEAKER taken"]);
    assert_eq!(of(&w, "Kitchen/Keypad", false).last().unwrap(), ">New button BUTTON_LINK free, one", "the tall one can give a place away");
    p["keypads"]["Keypad"][0]["size"] = json!(1);
    for n in ["E", "F"] { p["keypads"]["Keypad"].as_array_mut().unwrap().push(json!({ "name": n })) }
    assert_eq!(of(&run(p).unwrap().0, "Kitchen/Keypad", false).len(), 6);
}

/// The same as `look` tells it: the ends stand with their device and their room.
#[test]
fn look_tells_the_ends_of_every_device_and_room() {
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let here = c4_area_plan::example::Here::of_folder(dir.path());
    let l = c4_area_plan::shown(&with(json!({ "keypads": { "Keypad": [{ "name": "Cans", "toggle": "Cans" }] } })), &here, Path::new("/"));
    assert_eq!((&l["ok"], &l["problems"]), (&json!(true), &json!([])), "{l}");
    let kitchen = &l["floors"][0]["rooms"][0];
    let tv = kitchen["devices"].as_array().unwrap().iter().find(|d| d["name"] == "TV").unwrap();
    assert_eq!(tv["ends"][0], json!({ "name": "HDMI 1", "gives": false, "kinds": ["HDMI"], "free": true, "one": true, "button": null, "steps": false, "write": "HDMI 1" }));
    assert_eq!(kitchen["ends"][2], json!({ "name": "listen", "gives": false, "kinds": ["AUDIO_SELECTION"], "free": true, "one": true, "button": null, "steps": false, "write": "listen" }));
    let line = |into: &str| l["joined"].as_array().unwrap().iter().find(|j| j["into"] == into).unwrap().clone();
    assert_eq!((&line("HDMI 2")["cable"], &line("watch sound")["follows"], &line("Toggle")["keypad"], &line("Toggle")["button"]), (&json!(2), &json!("watch"), &json!("Keypad"), &json!(0)));
}

/// A cable that leaves something open takes the first end that is free. Each one says which end that is now, so that it can be held there when a cable before it goes.
#[test]
fn a_cable_that_leaves_something_open_says_where_it_is_now() {
    let named = |w: &Written, i: usize| w.joined.iter().find(|j| j.cable == Some(i)).unwrap().named.clone();
    let p = house();
    let w = run(p.clone()).unwrap().0;
    // The module has two channels: which one is not said. The second one is written from the light to the module.
    assert_eq!(named(&w, 0), Some(json!({ "from": "Module:Channel 1", "to": "Cans" })));
    assert_eq!(named(&w, 1), Some(json!({ "from": "Lamp", "to": "Module:Channel 2" })));
    assert_eq!(named(&w, 2), None, "one output, and the input is said");
    // Written like that they mean the very same, also without the others.
    let mut q = p.clone();
    for i in 0..2 { for (k, v) in named(&w, i).unwrap().as_object().unwrap() { q["cables"][i][k] = v.clone() } }
    let same = |a: &Written, b: &Written| a.joined.iter().zip(&b.joined).all(|(a, b)| (&a.from, &a.out, &a.to, &a.into, &a.kind) == (&b.from, &b.out, &b.to, &b.into, &b.kind));
    let (held, x) = run(q.clone()).unwrap();
    assert!(same(&w, &held) && links(&x) == links(&run(p).unwrap().1) && (0..3).all(|i| named(&held, i).is_none()), "{:?}", held.joined);
    q["cables"].as_array_mut().unwrap().remove(0);
    assert_eq!(run(q).unwrap().0.joined[2].out, "Channel 2");
}

/// Ports, outlets, patch panels and what is plugged into them: nothing of it goes into the project, not even a letter. Also
/// when there is a mistake in it.
#[test]
fn the_network_and_the_power_are_not_in_the_project() {
    let plain = with(json!({ "keypads": { "Keypad": [{ "name": "Cans", "toggle": "Cans" }] }, "scripts": [{ "when": { "key": "Cans", "on": "Keypad" }, "do": [{ "light": "Cans", "to": 40 }] }] }));
    let mut full = plain.clone();
    for (name, kind, k, v) in [("Router", "router", "ports", json!(["WAN", "LAN 1"])), ("Switch", "network switch", "ports", json!([24, "SFP 1"])), ("Patch Panel", "patch panel", "labels", json!({ "4": "Gate" })), ("WattBox", "power", "outlets", json!(12)), ("Access Point", "access point", "ports", json!(2))] {
        let mut d = json!({ "name": name, "room": "Rack", "driver": "none", "kind": kind });
        d[k] = v;
        full["devices"].as_array_mut().unwrap().insert(1, d);
    }
    // They stand between the others, some without a kind, and two of them are wrong.
    let new = [json!({ "from": "Switch:8", "to": "Patch Panel:12", "kind": "network" }), json!({ "from": "Patch Panel:12", "to": "TV", "kind": "network" }), json!({ "from": "Switch:3", "to": "Player" }), json!({ "from": "WattBox:3", "to": "Player", "note": "Careful" }), json!({ "from": "WattBox:4", "to": "Module", "kind": "power", "label": ["Lights", ""] }),
        json!({ "from": "Router:LAN 1", "to": "Switch:24", "kind": "network" }), json!({ "from": "Switch:99", "to": "Keypad", "kind": "network" }), json!({ "from": "Switch:5", "to": "Nobody", "kind": "network" })];
    for (i, c) in new.into_iter().enumerate() { full["cables"].as_array_mut().unwrap().insert(i * 2 % 5, c) }
    full["devices"].as_array_mut().unwrap().iter_mut().find(|d| d["name"] == "TV").unwrap()["ports"] = json!(2);
    let ((a, x), (b, y)) = (run(full).unwrap(), run(plain).unwrap());
    assert_eq!(a.joined.iter().filter(|j| ["NETWORK", "POWER"].contains(&j.kind.as_str())).count(), 7);
    assert_eq!(a.xml, b.xml);
    assert_eq!(links(&x), links(&y));
    assert_eq!((a.items, a.connections, a.variables, a.scripts, &a.settings, &a.drivers, &a.guessed, &a.waiting, &a.todo, &a.meant), (b.items, b.connections, b.variables, b.scripts, &b.settings, &b.drivers, &b.guessed, &b.waiting, &b.todo, &b.meant));
}

/// The plan written anew, with the cables held where they were: how many had to be told, and the plan.
fn held(old: &Value, new: Value) -> (usize, Value) {
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let d = Drivers::new(|f| Some(dir.path().join(f)).filter(|p| p.is_file()));
    let mut new = new;
    let n = c4_area_plan::steady::steady(old, &mut new, &d, &Stamp { now: "NOW".into(), project: "P".into(), places: "T".into() });
    (n, new)
}
/// Where the cables of a plan go, also when something is wrong with it or a driver is missing.
fn laid(p: &Value) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let d = Drivers::new(|f| Some(dir.path().join(f)).filter(|p| p.is_file()));
    let w = c4_area_plan::writer::draft(p, &d, &Stamp { now: "NOW".into(), project: "P".into(), places: "T".into() }).0;
    w.joined.iter().filter(|j| j.cable.is_some()).map(|j| format!("{}:{} > {}:{}", j.from, j.out, j.to, j.into)).collect()
}

/// However a cable or a device goes, or comes: the cables nobody touched keep the ends they had.
#[test]
fn the_other_cables_stay_where_they_are() {
    let mut old = house();
    for n in ["One", "Two", "Three"] { old["devices"].as_array_mut().unwrap().push(json!({ "name": n, "room": "Kitchen", "driver": "player.c4i" })) }
    old["cables"] = json!([{ "from": "One", "to": "TV", "key": "W1" }, { "from": "Two", "to": "TV" }, { "from": "Module", "to": "Cans" }, { "from": "Lamp", "to": "Module" }]);
    let was = laid(&old);
    assert_eq!(was[1], "Kitchen/Two:HDMI Out > Kitchen/TV:HDMI 2");
    // Nothing moves: nothing is written into it.
    let mut new = old.clone();
    new["cables"].as_array_mut().unwrap().pop();
    assert_eq!(held(&old, new.clone()), (0, new));
    // The first one goes. Its number on the papers may have come in the meantime.
    let mut new = old.clone();
    new["cables"].as_array_mut().unwrap().remove(0);
    new["cables"][0]["key"] = json!("W2");
    new["cables"].as_array_mut().unwrap().remove(1);
    let (n, new) = held(&old, new);
    assert_eq!((n, laid(&new)), (2, vec![was[1].clone(), was[3].clone()]), "{new}");
    assert_eq!(new["cables"][0], json!({ "from": "Two", "to": "TV:HDMI 2", "key": "W2" }));
    // A device goes, and its cable stays behind or goes too.
    for with_it in [false, true] {
        let mut new = old.clone();
        new["devices"].as_array_mut().unwrap().retain(|d| d["name"] != "One");
        if with_it { new["cables"].as_array_mut().unwrap().remove(0); }
        let (n, new) = held(&old, new);
        assert!(n == 1 && laid(&new).contains(&was[1]), "{:?}", laid(&new));
    }
    // One is written in before the others: they stay, and it takes what is left. Then nothing is, and that is said.
    let mut new = old.clone();
    new["cables"].as_array_mut().unwrap().remove(0);
    new["cables"].as_array_mut().unwrap().insert(0, json!({ "from": "Three", "to": "TV" }));
    let (_, new) = held(&old, new);
    assert_eq!(laid(&new)[..2], ["Kitchen/Three:HDMI Out > Kitchen/TV:HDMI 1".to_string(), was[1].clone()]);
    let mut full = new.clone();
    full["cables"][0] = json!({ "from": "Three", "to": "TV:HDMI 2" });
    full["cables"][1] = json!({ "from": "Two", "to": "TV:HDMI 2" });
    assert_eq!(run(full).unwrap_err(), ["Two and TV:HDMI 2: HDMI 2 on Kitchen/TV has a cable already, from Kitchen/Three"]);
    // The plan as it was comes back as it was: Undo.
    assert_eq!(held(&new, old.clone()), (0, old.clone()));
    // Another driver has other connections: nothing is told that it does not have.
    let mut new = old.clone();
    new["devices"][4]["driver"] = json!("alone.c4i");
    assert_eq!(held(&old, new.clone()).1["cables"][1], old["cables"][1]);
}

/// The same while a driver is missing: what the plan has of the other side is enough.
#[test]
fn cables_of_a_missing_driver_stay_too() {
    let mut old = house();
    for n in ["One", "Two"] { old["devices"].as_array_mut().unwrap().push(json!({ "name": n, "room": "Kitchen", "driver": "gone.c4z" })) }
    for n in ["A", "B"] { old["devices"].as_array_mut().unwrap().push(json!({ "name": n, "room": "Rack", "driver": "none" })) }
    old["cables"] = json!([{ "from": "One", "to": "TV", "kind": "HDMI" }, { "from": "Two", "to": "TV", "kind": "HDMI" }, { "from": "Module", "to": "A", "kind": "PANEL_DIM_LIGHT" }, { "from": "Module", "to": "B", "kind": "PANEL_DIM_LIGHT" }]);
    let was = laid(&old);
    assert_eq!(was, ["Kitchen/One: > Kitchen/TV:HDMI 1", "Kitchen/Two: > Kitchen/TV:HDMI 2", "Rack/Module:Channel 1 > Rack/A:", "Rack/Module:Channel 2 > Rack/B:"]);
    let mut new = old.clone();
    for i in [2, 0] { new["cables"].as_array_mut().unwrap().remove(i); }
    let (n, new) = held(&old, new);
    assert_eq!((n, laid(&new)), (2, vec![was[1].clone(), was[3].clone()]), "{new}");
    // One that names its input has it, also when it stands behind one that does not.
    let p = with(json!({ "cables": [{ "from": "Player", "to": "TV" }, { "from": "Gone", "to": "TV:HDMI 1" }], "devices": old["devices"].as_array().unwrap().iter().cloned().chain([json!({ "name": "Gone", "room": "Rack", "driver": "gone.c4z" })]).collect::<Vec<_>>() }));
    assert_eq!(laid(&p), ["Rack/Player:HDMI Out > Kitchen/TV:HDMI 2", "Rack/Gone: > Kitchen/TV:HDMI 1"]);
}

/// A cable to a TV goes to that TV, also when nobody knows which input it takes. Its own sound output is no reason to turn it round.
#[test]
fn a_cable_of_a_missing_driver_goes_the_way_it_is_written() {
    let mut p = with(json!({ "cables": [{ "from": "Box", "to": "Set" }, { "from": "Set", "to": "Box" }, { "from": "Set:Sound Out", "to": "Box" }, { "from": "Box", "to": "Set:Sound Out" }], "rooms": {} }));
    p["devices"].as_array_mut().unwrap().extend([json!({ "name": "Box", "room": "Kitchen", "driver": "gone.c4z" }), json!({ "name": "Set", "room": "Kitchen", "driver": "loud.c4i" })]);
    assert_eq!(laid(&p), ["Kitchen/Box: > Kitchen/Set:", "Kitchen/Set:Sound Out > Kitchen/Box:", "Kitchen/Set:Sound Out > Kitchen/Box:", "Kitchen/Set:Sound Out > Kitchen/Box:"]);
}

/// Names may have a colon or a slash in them: the longest name that the plan has is the device.
#[test]
fn a_colon_or_a_slash_in_a_name() {
    let mut p = house();
    p["floors"][0]["rooms"].as_array_mut().unwrap().push(json!("Laundry/Mud Room"));
    let d = |room: &str, name: &str, driver: &str| json!({ "name": name, "room": room, "driver": driver });
    p["devices"].as_array_mut().unwrap().extend([d("Kitchen", "TV: Big", "screen.c4i"), d("Laundry/Mud Room", "Cans", "lamp.c4i"), d("Laundry/Mud Room", "Keypad", "control4_pad.c4i")]);
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Rack/Player:HDMI Out", "to": "Kitchen/TV: Big:HDMI 1", "kind": "HDMI" }));
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Rack/Player:HDMI Out", "to": "TV: Big" }));
    p["cables"][0]["to"] = json!("Kitchen/Cans");
    p["scenes"] = json!([{ "name": "Day/Night", "lights": { "Kitchen/Cans": 5 } }]);
    p["rooms"]["Laundry/Mud Room"] = json!({ "watch": "Kitchen/TV: Big:Video Selection" });
    p["keypads"] = json!({ "Laundry/Mud Room/Keypad": [{ "name": "Cans", "toggle": "Cans" }, { "name": "Day", "scene": "Day/Night" }] });
    let w = run(p.clone()).unwrap().0;
    let into = |i: usize| w.joined.iter().find(|j| j.cable == Some(i)).map(|j| format!("{} {}", j.to, j.into)).unwrap();
    assert_eq!((into(3), into(4)), ("Kitchen/TV: Big HDMI 1".into(), "Kitchen/TV: Big HDMI 2".into()));
    assert!(w.joined.iter().any(|j| j.room && j.to == "Laundry/Mud Room" && j.from == "Kitchen/TV: Big" && j.into == "watch"), "{:?}", w.joined);
    assert!(w.joined.iter().any(|j| j.to == "Scene Day/Night" && j.scene) && w.joined.iter().any(|j| j.to == "Laundry/Mud Room/Cans" && !j.scene && j.kind == "BUTTON_LINK"));
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let l = c4_area_plan::shown(&p, &c4_area_plan::example::Here::of_folder(dir.path()), Path::new("/"));
    assert_eq!((&l["keypads"][0]["room"], &l["keypads"][0]["keys"][0]["what"], &l["floors"][0]["rooms"][2]["devices"][0]["room"]), (&json!("Laundry/Mud Room"), &json!("Laundry/Mud Room/Cans"), &json!("Laundry/Mud Room")));
}

/// A driver that is not here takes none of the plan's lines away: each is told with what is known of it.
#[test]
fn lines_of_a_device_whose_driver_is_missing() {
    let mut p = with(json!({ "keypads": { "Keypad": [{ "name": "Lamp", "on": "Lamp" }, { "name": "Cans", "toggle": "Cans" }] }, "rooms": { "Kitchen": { "watch": "TV", "listen": "Kitchen/TV:Audio Selection" } } }));
    p["cables"].as_array_mut().unwrap().push(json!({ "from": "Player:HDMI Out", "to": "TV" }));
    let told = |p: &Value| {
        let dir = tempfile::tempdir().unwrap();
        drivers(dir.path());
        let l = c4_area_plan::shown(p, &c4_area_plan::example::Here::of_folder(dir.path()), Path::new("/"));
        let v: Vec<String> = l["joined"].as_array().unwrap().iter().map(|j| format!("{} {} > {} {} {}", j["from"].as_str().unwrap(), j["out"].as_str().unwrap(), j["to"].as_str().unwrap(), j["into"].as_str().unwrap(), j["kind"].as_str().unwrap())).collect();
        (l, v)
    };
    let gone = |p: &mut Value, n: &str| for d in p["devices"].as_array_mut().unwrap() { if d["name"] == n { d["driver"] = json!(format!("gone_{n}.c4z")) } };
    let whole = told(&p).1.len();
    gone(&mut p, "TV");
    let (l, v) = told(&p);
    for line in ["Rack/Player HDMI Out > Kitchen/TV HDMI 2 HDMI", "Rack/Player HDMI Out > Kitchen/TV  HDMI", "Kitchen/TV  > Kitchen watch VIDEO_SELECTION", "Kitchen/TV Audio Selection > Kitchen listen AUDIO_SELECTION"] { assert!(v.iter().any(|x| x == line), "{line}: {v:#?}") }
    assert_eq!(v.len() + 1, whole, "all but the sound that comes with the picture");
    let device = |l: &Value, n: &str| l["floors"][0]["rooms"].as_array().unwrap().iter().flat_map(|r| r["devices"].as_array().unwrap().clone()).find(|d| d["name"] == n).unwrap();
    assert_eq!((&device(&l, "TV")["gone"], &device(&l, "Player")["gone"]), (&json!(true), &json!(false)));
    assert_eq!(device(&l, "Player")["ends"][0]["free"], json!(false), "the plan has a cable there");
    assert_eq!(l["floors"][0]["rooms"][0]["ends"][0]["free"], json!(false));
    // The light of a button, and then the keypad itself.
    gone(&mut p, "Lamp");
    assert!(told(&p).1.contains(&"Kitchen/Keypad Lamp > Kitchen/Lamp On BUTTON_LINK".to_string()), "{:#?}", told(&p).1);
    gone(&mut p, "Keypad");
    let v = told(&p).1;
    assert!(v.contains(&"Kitchen/Keypad Lamp > Kitchen/Lamp On BUTTON_LINK".to_string()) && v.contains(&"Kitchen/Keypad Cans > Kitchen/Cans Toggle BUTTON_LINK".to_string()), "{v:#?}");
}

/// The lines of the first script: item, sentence, the name of what is sent or asked.
fn script(steps: Value) -> Vec<(String, String, String)> {
    let mut p = with(json!({ "variables": [{ "name": "Away", "kind": "yes/no" }, { "name": "Guests" }, { "name": "Limit" }, { "name": "Mode", "kind": "text" }], "scripts": [{ "when": { "variable": "Away" }, "do": steps }], "scenes": [{ "name": "Night", "lights": { "Cans": 0 } }] }));
    for (n, d) in [("Front Door", "contact.c4z.c4i"), ("Garage Door", "door.c4i"), ("Horn", "horn.c4i"), ("Thermostat", "thermostat.c4i")] { p["devices"].as_array_mut().unwrap().push(json!({ "name": n, "room": "Rack", "driver": d })) }
    let x = match run(p) { Ok(w) => w.1, Err(e) => return e.into_iter().map(|e| ("wrong".into(), e, String::new())).collect() };
    let name = |id: &str| x.iter("item").find(|i| i.child_text("id") == Some(id)).and_then(|i| Some(format!("{} {}", i.child_text("name")?, i.child_text("type")?))).unwrap_or(id.to_string());
    let sent = |l: &Element| l.child("cmdcond").and_then(|c| c.children.first()).map(|c| c.child_text("command").or(c.child_text("name")).or(c.attr("name")).unwrap_or("").to_string()).unwrap_or_default();
    x.iter("codeitem").skip(1).map(|l| (name(l.child_text("device").unwrap()), l.child_text("display").unwrap().split(";VNAME").next().unwrap().trim_start_matches("#!").trim_matches('"').to_string(), sent(l))).collect()
}
fn t(a: &str, b: &str, c: &str) -> (String, String, String) { (a.into(), b.into(), c.into()) }

#[test]
fn a_line_for_everything() {
    let l = script(json!([
        { "light": "Cans" }, { "light": "Cans", "to": 40 }, { "light": "Cans", "to": "40%", "seconds": 90 }, { "light": "Cans", "to": 0, "seconds": 0.5 }, { "light": "Cans", "warmth": 2700 }, { "scene": "Night", "to": "toggle" },
        { "wait": 7200 }, { "wait": 90 }, { "wait": 1 }, { "wait": 0.25 },
        { "device": "Garage Door", "command": "open" }, { "device": "Garage Door", "command": "CLOSE" }, { "device": "Garage Door", "command": "close the garage door" },
        { "device": "Horn", "command": "say", "with": { "loudness": 3, "Text": "Dinner" } },
        { "device": "Thermostat", "command": "SET_MODE_HVAC", "with": { "MODE": "Cool" } },
        { "room": "Kitchen", "watch": "Player" }, { "room": "Kitchen", "press": "volume up" }, { "room off": "Kitchen" },
        { "set": "Away", "to": "toggle" }, { "set": "Away", "to": "no" }, { "set": "Guests", "times": 2 }, { "set": "Guests", "to": { "variable": "Limit" } }, { "set": "Guests", "add": { "variable": "Limit" } }, { "set": "Guests", "random": [1, 6] }, { "set": "Mode", "to": "Movie" }
    ]));
    let v = |a: &str, b: &str| t("100001", a, b);
    assert_eq!(l, [
        t("Cans 7", "Turn on the NAME", "ON"), t("Cans 7", "Set the brightness to 40 on the NAME", "SET_BRIGHTNESS_TARGET"), t("Cans 7", "Ramp the brightness to 40 on the NAME over 90 Seconds", "SET_BRIGHTNESS_TARGET"),
        t("Cans 7", "Ramp the brightness to 0 on the NAME over 500 Milliseconds", "SET_BRIGHTNESS_TARGET"), t("Cans 7", "Set the color to 2700K on the NAME", "SET_COLOR_TARGET"), t("Advanced Lighting 9", "Toggle Lighting Scene \"SCENE_ID=0", "TOGGLE_SCENE"),
        t("100000", "delay 2 hours", "DELAY"), t("100000", "delay 90 seconds", "DELAY"), t("100000", "delay 1 second", "DELAY"), t("100000", "delay 250 milliseconds", "DELAY"),
        t("Garage Door 7", "Open the NAME", "OPEN"), t("Garage Door 7", "Close the NAME", "CLOSE"), t("Garage Door 7", "Close the NAME", "CLOSE"),
        t("Horn 6", "Say  Dinner at  3", "Say"), t("Thermostat 7", "Set the system mode on NAME to Cool", "SET_MODE_HVAC"),
        t("Kitchen 8", "Select the Player as the video source in NAME", "SELECT_VIDEO_DEVICE"), t("Kitchen 8", "Send command 'Pulse Volume up' to NAME", "PULSE_VOL_UP"), t("Kitchen 8", "Turn off NAME", "ROOM_OFF"),
        v("Toggle {VNAME}", "toggle"), v("{VNAME} = False", "="), v("{VNAME} = {VNAME} * 2", "*"), v("Set {VNAME} to the value of {SRC_VNAME}", "="), v("{VNAME} = {VNAME} + {SRC_VNAME}", "+"), v("Set {VNAME} to a random value from 1 to 6", "rand"), v("{VNAME} = 'Movie'", "="),
    ]);
}

#[test]
fn conditions_about_everything() {
    let of = |c: Value| script(json!([{ "if": c, "then": [] }])).into_iter().map(|l| (l.0, l.1.trim_start_matches("If ").to_string(), l.2)).collect::<Vec<_>>();
    assert_eq!(of(json!({ "Front Door": "is open", "Garage Door": "closed", "Kitchen": "on", "Lamp": "off" })), [
        t("Front Door 7", "NAME opened", "IS_OPEN"), t("100000", "AND", ""), t("Garage Door 7", "NAME is closed", "IS_CLOSED"), t("100000", "AND", ""), t("Kitchen 8", "Room NAME Room Power is ON", "PowerState"), t("100000", "AND", ""), t("Lamp 7", "NAME is off", "LIGHT_OFF"),
    ]);
    assert_eq!(of(json!({ "Lamp": "<= 20" })), [t("Lamp 7", "NAME brightness is <= 20", "IS_BRIGHTNESS_CURRENT")]);
    assert_eq!(of(json!({ "Thermostat": "temperature > 72" })), [t("Thermostat 7", "Temperature on NAME is > 72F", "IF_TEMPERATURE")]);
    assert_eq!(of(json!({ "Kitchen": "not muted" })), [t("Kitchen 8", "Room NAME Mute is FALSE", "IsMuted")]);
    assert_eq!(of(json!({ "Guests": { "is": ">=", "variable": "Limit" } })), [t("100001", "{VNAME} GREATER THAN OR EQUAL TO {SRC_VNAME}", ">=")]);
    assert_eq!(of(json!({ "Away": "!= yes" })), [t("100001", "{VNAME} is False", "==")]);
    for (k, v, says) in [
        ("time", json!("night"), "time is night time"), ("time", json!("after 18:00"), "time > 6:00 PM"), ("time", json!("22:00 to 06:00"), "time is between 10:00 PM and 6:00 AM"), ("time", json!("30 minutes before sunset"), "time is within 30 minute(s) before sunset"),
        ("day", json!("weekdays"), "day of the week = Monday, Tuesday, Wednesday, Thursday, Friday"), ("day", json!("not Sunday"), "day of the week != Sunday"), ("day", json!(["Mon", "wed"]), "day of the week = Monday, Wednesday"),
        ("month", json!("December"), "month = December"), ("date", json!("2026-12-24 to 2027-01-06"), "date is between December 24, 2026 and January 6, 2027"),
    ] { assert_eq!(of(json!({ k: v }))[0].1, says) }
}

#[test]
fn what_starts_a_script() {
    let on = |w: Value| {
        let mut p = with(json!({ "scripts": [{ "when": w, "do": [{ "wait": 1 }] }], "scenes": [{ "name": "A", "lights": {} }, { "name": "Night", "lights": { "Cans": 0 } }] }));
        for n in ["Front Door", "Closes"] { p["devices"].as_array_mut().unwrap().push(json!({ "name": n, "room": "Rack", "driver": "contact.c4z.c4i" })) }
        let x = run(p).map_err(|e| e.join(" / "))?.1;
        let (item, event) = x.find("event_mgr/event").map(|e| (e.child_text("deviceid").unwrap().to_string(), e.child_text("eventid").unwrap().to_string())).unwrap();
        let i = x.iter("item").find(|i| i.child_text("id") == Some(&item)).unwrap();
        Ok::<_, String>((format!("{} {}", i.child_text("name").unwrap(), i.child_text("type").unwrap()), event))
    };
    let is = |a: &str, b: &str| Ok((a.to_string(), b.to_string()));
    // By its sentence, by its number, by the driver's own word. A light counts "turns on" from 5000.
    assert_eq!(on(json!({ "device": "Front Door", "event": "opens" })), is("Front Door 7", "1"));
    assert_eq!(on(json!({ "device": "Front Door", "event": "When the Front Door closes" })), is("Front Door 7", "2"));
    assert_eq!(on(json!({ "device": "Front Door", "event": 2 })), is("Front Door 7", "2"));
    // Another ending of the same word, when only one of them can be meant.
    assert_eq!(on(json!({ "device": "Front Door", "event": "opened" })), is("Front Door 7", "1"));
    // A device whose name is one of the words: a sensor called "Motion" that "senses motion".
    assert_eq!(on(json!({ "device": "Closes", "event": "closes" })), is("Closes 7", "2"));
    assert_eq!(on(json!({ "device": "Lamp", "event": "turns on" })), is("Lamp 7", "5100"));
    assert_eq!(on(json!({ "device": "Lamp", "event": "LIGHT_OFF" })), is("Lamp 7", "5101"));
    assert_eq!(on(json!({ "device": "Lamp", "event": "Bottom button is pushed" })), is("Lamp 7", "5007"));
    assert_eq!(on(json!({ "room": "Kitchen", "event": "turns off" })), is("Kitchen 8", "1"));
    assert_eq!(on(json!({ "scene": "Night", "is": "inactive" })), is("Advanced Lighting 9", "6"));
    assert_eq!(on(json!({ "device": "Front Door", "event": "rings" })), Err("Rack/Front Door has no event \"rings\". It has: opens, closes".into()));
}

#[test]
fn what_cannot_be_is_said_with_what_can() {
    let l: Vec<String> = script(json!([
        { "device": "Garage Door", "command": "explode" }, { "if": { "Front Door": "hungry" }, "then": [] }, { "if": { "Nobody": "yes" }, "then": [] }, { "device": "Horn", "command": "Say", "with": { "Text": "x", "Loudness": 11 } },
        { "set": "Guests", "to": "many" }, { "set": "Mode", "to": "a & b" }, { "set": "Away", "add": 1 }, { "if": { "Away": "> yes" }, "then": [] }, { "if": { "time": "teatime" }, "then": [] }, { "room": "Kitchen", "dance": 1 }
    ])).into_iter().map(|l| l.1).collect();
    for part in ["there is no \"explode\". It has: open, close, toggle", "Front Door has no condition \"hungry\". It has: open, closed", "no variable, device, room, timer or scene called \"Nobody\"", "Loudness must be between 0 and 10", "\"many\" is not a number", "spoils the signs", "only numbers can be added", "yes/no cannot be larger", "\"teatime\" is not something the calendar knows", "what should the room do"] {
        assert!(l.iter().any(|b| b.contains(part)), "{part} is missing in {l:#?}");
    }
}

#[test]
fn parts_with_plain_connections_and_addresses() {
    let mut p = house();
    for (n, d, a) in [("Front Door", "contact.c4z.c4i", ""), ("Garage Door", "door.c4i", ""), ("TV2", "screen.c4i", "uuid:0011")] {
        let mut v = json!({ "name": n, "room": "Rack", "driver": d });
        if !a.is_empty() { v["address"] = json!(a) }
        p["devices"].as_array_mut().unwrap().push(v);
    }
    let (_, x) = run(p).unwrap();
    assert!(linked(&x, id(&x, "Front Door", "6"), 1, id(&x, "Front Door", "7"), 1));
    let (door, part) = (id(&x, "Garage Door", "6"), id(&x, "Garage Door", "7"));
    assert!(linked(&x, door, 1, part, 1) && linked(&x, door, 2, part, 2) && !links(&x).iter().any(|l| l.1 == "9"));
    // An address somebody typed is kind 2. Kind 1 is the name a device announces: an address given as that never connects.
    let nets: Vec<_> = x.iter("networkbinding").map(|n| (n.child_text("addresstype").unwrap(), n.child_text("addr").unwrap(), n.child_text("uuid").unwrap())).collect();
    assert_eq!(nets, [("2", "10.0.0.9", ""), ("1", "", "uuid:0011")]);
}

/// Everything the agents of a house can hold.
fn agents() -> Value {
    let mut p = with(json!({
        "variables": [{ "name": "Guests" }], "scenes": [{ "name": "Movie", "lights": { "Cans": 10 } }],
        "timers": [{ "name": "Lights Off", "minutes": 5, "do": [{ "light": "Cans", "to": "off" }] }, { "name": "Pump", "hours": 1, "seconds": 30, "repeats": true }],
        "macros": [{ "name": "All Off", "do": [{ "room off": "Kitchen" }, { "timer": "Lights Off", "to": "stop" }] }],
        "messages": [{ "name": "Gate Open", "subject": "Gate", "text": "Open for ${Guests} guests & co" }, { "name": "Leak", "to": "someone@example.com", "text": "Water!" }, { "name": "Alarm", "about": "security", "level": "alarm", "text": "Alarm" }],
        "announcements": [{ "name": "Dinner", "says": "Dinner is ready", "sound": "gong.wav", "rooms": { "Kitchen": 40, "Rack": null }, "seconds": 10 }, { "name": "Count", "says": "${Guests}", "screens": ["Wall Screen"] }],
        "button screens": [{ "name": "Moods", "buttons": [{ "name": "Movie", "do": [{ "scene": "Movie" }] }, { "name": "Bright", "do": [{ "macro": "All Off" }] }] }, { "name": "Here", "room": "Kitchen", "buttons": [{ "name": "Lamp", "do": [{ "light": "Lamp" }] }] }],
        "wake ups": [{ "room": "Kitchen", "at": "06:45", "days": ["Wed", "Mon"], "lights": "Lamp", "minutes": 2, "on": true, "do": [{ "wait": 1 }] }],
        "media scenes": [{ "name": "Downstairs", "rooms": { "Kitchen": 30, "Rack": null } }]
    }));
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Wall Screen", "room": "Kitchen", "driver": "uidevice_ts_t3.c4i" }));
    p
}
/// What an agent holds.
fn holds(x: &Element, name: &str) -> Element { Element::parse(item(x, name, "9").child_text("state").unwrap()).unwrap() }

#[test]
fn what_the_agents_hold() {
    let (w, x) = run(agents()).unwrap();
    let a = |e: &Element, k: &str| e.attr(k).unwrap_or("").to_string();
    let (kitchen, rack) = (id(&x, "Kitchen", "8").to_string(), id(&x, "Rack", "8").to_string());

    let t = holds(&x, "Timer");
    assert_eq!(t.iter("timer").map(|t| (a(t, "name"), a(t, "id"), a(t, "timeval"), a(t, "repeating"))).collect::<Vec<_>>(), [("Lights Off".to_string(), "1".to_string(), "300000".to_string(), "0".to_string()), ("Pump".into(), "2".into(), "3630000".into(), "1".into())]);
    assert_eq!(holds(&x, "Macros").find_text("macros/macro/name"), Some("All Off"));

    // The name of a variable became its number, and the first message is number 2, as on a controller.
    let guests = x.iter("variable").next().unwrap().attr("variableid").unwrap().to_string();
    let push = holds(&x, "Push Notification");
    let rows: Vec<_> = push.iter("template").map(|t| ["templateid", "name", "category", "severity", "message"].map(|k| t.child_text(k).unwrap_or("").to_string())).collect();
    assert_eq!(rows, [["2", "Gate Open", "2", "3", &format!("Open for ${{100001::{guests}}} guests & co")].map(String::from), ["3", "Alarm", "2", "2", "Alarm"].map(String::from)]);
    assert_eq!(holds(&x, "Email Notification").find_text("templates/template/email/to"), Some("someone@example.com"));

    let dinner = holds(&x, "Announcements");
    let all: Vec<&Element> = dinner.iter("announcement").collect();
    let part = item(&x, "Wall Screen", "7").child_text("id").unwrap();
    assert_eq!((a(all[0].child("video").unwrap(), "text"), a(all[0].child("video").unwrap(), "timeout"), a(all[0].child("audio").unwrap(), "file")), ("Dinner is ready".into(), "10000".into(), "gong.wav".into()));
    assert_eq!(all[0].iter("room").map(|r| (a(r, "id"), a(r, "volume"))).collect::<Vec<_>>(), [(kitchen.clone(), "40".to_string()), (rack.clone(), "-1".into())]);
    assert_eq!(all[0].iter("navigator").map(|n| (a(n, "id"), a(n, "room_id"), a(n, "onscreen"))).collect::<Vec<_>>(), [(part.to_string(), kitchen.clone(), "false".to_string())]);
    assert_eq!((a(all[1].child("video").unwrap(), "text"), a(all[1].child("video").unwrap(), "variableID")), (String::new(), guests));
    let left: Vec<(&str, Vec<&str>)> = w.todo.iter().map(|t| (t.kind, t.with.iter().map(String::as_str).collect())).collect();
    assert_eq!(left.iter().rev().take(2).collect::<Vec<_>>(), [&("phones", vec![]), &("sound", vec!["gong.wav"])], "{left:?}");

    // Button n of screen s in room r is r * 1000 + s * 100 + 2n, and no screen has the number of another.
    let (k, b) = (kitchen.parse::<i64>().unwrap(), holds(&x, "Custom Buttons"));
    assert_eq!(b.iter("button").map(|b| b.child_text("id").unwrap().parse::<i64>().unwrap()).collect::<Vec<_>>(), [102, 104, 1000 * k + 202]);

    let wake = holds(&x, "Wake/Sleep");
    let s = wake.iter("scene").next().unwrap();
    assert_eq!((a(s, "roomid"), a(s.child("wakeuptime_default").unwrap(), "days_default"), a(s.child("lights").unwrap(), "lightid_default"), a(s.child("lights").unwrap(), "ramprate_default")), (kitchen.clone(), "mon,wed".into(), id(&x, "Lamp", "7").into(), "120".into()));
    assert_eq!((wake.iter("wakeup").next().unwrap().attr("enabled"), wake.find_text("agent_state/all_enabled_state")), (Some("1"), Some("1")));
    assert_eq!(holds(&x, "Media Scenes").iter("room").map(|r| (r.child_text("deviceid").unwrap().to_string(), r.child_text("volumeLevel").unwrap().to_string(), r.child_text("setInitialVolume").unwrap().to_string())).collect::<Vec<_>>(), [(kitchen, "30".into(), "1".into()), (rack, "0".into(), "0".into())]);

    // What each of them does is the script of its own event.
    let events: Vec<(String, String)> = x.iter("event").map(|e| { let d = e.child_text("deviceid").unwrap(); (x.iter("item").find(|i| i.child_text("id") == Some(d)).unwrap().child_text("name").unwrap().to_string(), e.child_text("eventid").unwrap().to_string()) }).collect();
    for want in [("Timer", "100001".to_string()), ("Macros", "1".into()), ("Custom Buttons", "102".into()), ("Custom Buttons", "104".into()), ("Custom Buttons", format!("{}", 1000 * k + 202)), ("Wake/Sleep", "1".into())] {
        assert!(events.contains(&(want.0.to_string(), want.1.clone())), "{want:?} is missing in {events:?}");
    }
    // A house without any of it does not get the agents either.
    let (_, x) = run(house()).unwrap();
    assert!(!x.iter("item").any(|i| i.child_text("name") == Some("Timer")));
}

#[test]
fn steps_and_conditions_about_agents() {
    let of = |steps: Value, when: Value| {
        let mut p = agents();
        for k in ["timers", "macros", "button screens", "wake ups"] { for e in p[k].as_array_mut().unwrap() { e.as_object_mut().unwrap().remove("do"); for b in e["buttons"].as_array_mut().into_iter().flatten() { b.as_object_mut().unwrap().remove("do"); } } }
        p["scripts"] = json!([{ "when": when, "do": steps }]);
        run(p).map(|w| w.1)
    };
    let lines = |steps: Value| -> Vec<(String, String)> {
        let x = of(steps, json!({ "variable": "Guests" })).unwrap_or_else(|e| panic!("{e:#?}"));
        x.iter("codeitem").skip(1).map(|l| (l.child_text("display").unwrap().to_string(), l.child("cmdcond").and_then(|c| c.children.first()).map(|c| c.child_text("command").or(c.child_text("name")).unwrap_or("").to_string()).unwrap_or_default())).collect()
    };
    let l = lines(json!([
        { "timer": "Pump" }, { "timer": "pump", "to": "pause" }, { "macro": "All Off" }, { "announce": "Dinner" }, { "send": "Gate Open" }, { "send": "Leak" }, { "media scene": "Downstairs" }, { "media scene": "Downstairs", "to": "off" },
        { "wake up": "Kitchen", "to": "on" }, { "wake up": "Kitchen", "to": "sleep" },
        { "if": { "Lights Off": "is running", "Movie": "active", "Downstairs": "off" }, "then": [] }
    ]));
    let sent: Vec<&str> = l.iter().map(|l| l.1.as_str()).collect();
    assert_eq!(sent, ["RestartTimer", "PauseTimer", "EXECUTE_MACRO", "execute_announcement", "SEND_NOTIFICATION", "SEND_EMAIL", "ACTIVATE_SCENE", "DEACTIVATE_SCENE", "ENABLE_WAKEUP", "EXECUTE_GOODNIGHT", "IS_DEACTIVATED", "", "RUNNING", "", "SCENE_ACTIVE"], "{l:#?}");
    assert_eq!((l[0].0.as_str(), l[2].0.as_str()), ("Restart Timer 'Pump'", "Execute Macro 'All Off'"));

    let on = |w: Value| of(json!([{ "wait": 1 }]), w).map(|x| x.find_text("event_mgr/event/eventid").unwrap_or("").to_string()).map_err(|e| e.join(" / "));
    assert_eq!(on(json!({ "timer": "Pump" })), Ok("100002".into()));
    assert_eq!(on(json!({ "timer": "Pump", "is": "starts" })), Ok("200002".into()));
    assert_eq!(on(json!({ "button": "Movie", "on": "Moods", "is": "released" })), Ok("103".into()));
    assert_eq!(on(json!({ "wake up": "Kitchen", "is": "falls asleep" })), Ok("10001".into()));
    assert_eq!(on(json!({ "media scene": "Downstairs", "is": "stops" })), Ok("2001".into()));
    assert_eq!(on(json!({ "timer": "Pump", "is": "explodes" })), Err("Pump: \"explodes\" is not something it does. It has: runs out, starts, stops, is reset, is paused, goes on".into()));
}

#[test]
fn what_is_wrong_with_the_agents() {
    let mut p = agents();
    p["timers"] = json!([{ "name": "A", "minutes": 1 }, { "name": "a", "minutes": 1 }, { "name": "B" }]);
    p["messages"] = json!([{ "name": "M", "to": "nobody" }, { "name": "N", "text": "${Nope}" }, { "name": "O", "level": "terrible", "text": "x" }]);
    p["announcements"] = json!([{ "name": "Q" }, { "name": "R", "sound": "x.wav" }, { "name": "S", "says": "x", "screens": ["Cans"] }, { "name": "T", "says": "Hi ${Guests}" }]);
    let seven: Vec<Value> = (1..=7).map(|n| json!({ "name": format!("B{n}") })).collect();
    p["button screens"] = json!([{ "name": "Many", "buttons": seven }]);
    p["wake ups"] = json!([{ "room": "Kitchen", "at": "noon" }]);
    p["media scenes"] = json!([{ "name": "One", "rooms": ["Kitchen"] }, { "name": "Loud", "rooms": { "Kitchen": 101, "Rack": 1 } }]);
    p["scripts"] = json!([{ "when": { "timer": "Z" }, "do": [{ "timer": "A", "to": "eat" }, { "macro": "Nope" }, { "send": "Nope" }] }]);
    p.as_object_mut().unwrap().remove("macros");
    let e = run(p).err().unwrap();
    for part in [
        "Two timers are called \"a\"", "Timer B: how long", "M: what does it say", "\"to\" is \"phones\" or an email address, not \"nobody\"", "no variable called \"Nope\"", "one of alert, alarm, info, not \"terrible\"", "Announcement Q: what does it show", "in which \"rooms\" is x.wav heard",
        "Cans cannot show it", "a text or the value of one variable", "it has 7 buttons", "\"noon\" is not a time", "Media scene One: which \"rooms\"", "how loud in Kitchen", "no timer called \"Z\"", "\"eat\" is not something it can do", "no macro called", "no message called",
    ] { assert!(e.iter().any(|b| b.contains(part)), "{part} is missing in {e:#?}") }
}

// ---------------------------------------------------------------- names that change
use c4_area_plan::names::{apply, Do};
/// The made-up house with every device and room renamed, moved and deleted, one after the other: nothing may get lost.
/// `dir`: the parts that Control4's own files would be.
fn every_name_in_the_house(dir: &Path) {
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/example")).unwrap().flatten() { if f.path().extension().is_some_and(|x| x == "c4z") { std::fs::copy(f.path(), dir.join(f.file_name())).unwrap(); } }
    // Minutes of work for one core: each takes every sixth step of it.
    let moved: usize = std::thread::scope(|t| (0..6).map(|n| t.spawn(move || every_sixth_name(dir, n))).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).sum());
    assert!(moved > 200);
}
fn every_sixth_name(dir: &Path, part: usize) -> usize {
    let turn = std::cell::Cell::new(0);
    let mine = || { turn.set(turn.get() + 1); turn.get() % 6 == part };
    let here = c4_area_plan::example::Here::of_folder(dir);
    let house: Value = serde_json::from_str(include_str!("../example/house.json")).unwrap();
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let devices: Vec<(String, String)> = house["devices"].as_array().unwrap().iter().map(|d| (text(d, "room"), text(d, "name"))).collect();
    let rooms: Vec<String> = house["floors"].as_array().unwrap().iter().flat_map(|f| f["rooms"].as_array().unwrap()).map(|r| r.as_str().unwrap().to_string()).collect();
    let full = |d: &(String, String)| format!("{}/{}", d.0, d.1);
    let d = Drivers::new(|f| here.file(f).map(|e| std::path::PathBuf::from(&e.latest.path)));
    let made = |p: &Value| { let (w, mut bad) = c4_area_plan::writer::draft(p, &d, &Stamp { now: "NOW".into(), project: "P".into(), places: "T".into() }); bad.sort(); (w, bad) };
    let ends = |w: &Written| { let mut v: Vec<String> = w.joined.iter().map(|j| format!("{}|{}|{}|{}|{}|{}", j.from, j.out, j.to, j.into, j.kind, j.follows)).collect(); v.sort(); v };
    let (was, bad) = made(&house);
    // Where a line stands in the plan is told as a JSON pointer: there "~" and "/" are written in another way.
    let told = |p: &Value| c4_area_plan::shown(p, &here, Path::new("/")).to_string().replace("~1", "/").replace("~0", "~").replace('~', "");
    let seen = told(&house);
    // A mark that is nowhere else: without it, the renamed house has to be the same one, letter by letter.
    let renamed = |what: Do, name: &str, new: &str| {
        let (p, went) = apply(&house, &what).unwrap_or_else(|e| panic!("{what:?}: {e}"));
        assert_eq!(went, Default::default(), "{what:?}");
        let (w, b) = made(&p);
        let plain = |v: Vec<String>| { let mut v: Vec<String> = v.iter().map(|t| t.replace('~', "")).collect(); v.sort(); v };
        assert_eq!((plain(b), plain(ends(&w)), w.scripts, w.connections, w.items), (bad.clone(), ends(&was), was.scripts, was.connections, was.items), "{what:?}");
        // "TV~" comes after "TV Glow", and "TV" before it: then the numbers of the items are others.
        let turns = devices.iter().map(full).chain(rooms.iter().map(|r| format!("{r}/"))).any(|f| f.starts_with(&format!("{name} ")));
        if !turns { assert!(w.xml.replace('~', "") == was.xml, "{what:?}: the project is another one") }
        let begins = devices.iter().any(|d| d.0 == name && d.1.starts_with(name));
        if !turns && !begins { assert!(told(&p) == seen, "{what:?}: it is told in another way") }
        assert_eq!(apply(&p, &match &what { Do::RenameRoom(..) => Do::RenameRoom(new.into(), name.into()), _ => Do::RenameDevice(new.into(), name.rsplit('/').next().unwrap().into()) }).unwrap().0, house, "{what:?}: and back");
    };
    for d in devices.iter().filter(|_| mine()) { renamed(Do::RenameDevice(full(d), format!("{}~", d.1)), &full(d), &format!("{}~", full(d))) }
    for r in rooms.iter().filter(|_| mine()) { renamed(Do::RenameRoom(r.clone(), format!("{r}~")), r, &format!("{r}~")) }
    let mut moved = 0;
    for d in &devices {
        for r in rooms.iter().filter(|r| **r != d.0 && !devices.contains(&(r.to_string(), d.1.clone())) && mine()) {
            let (p, went) = apply(&house, &Do::MoveDevice(full(d), r.clone())).unwrap_or_else(|e| panic!("{} to {r}: {e}", full(d)));
            assert_eq!(went, Default::default());
            let (w, b) = made(&p);
            let new = format!("{r}/{}", d.1);
            let back = |v: Vec<String>| { let mut v: Vec<String> = v.iter().map(|t| t.replace(&new, &full(d))).collect(); v.sort(); v };
            assert_eq!((back(b), back(ends(&w)), w.scripts), (bad.clone(), ends(&was), was.scripts), "{} to {r}", full(d));
            moved += 1;
        }
    }
    for (name, what) in devices.iter().map(|d| (full(d), Do::DeleteDevice(full(d)))).chain(rooms.iter().map(|r| (r.clone(), Do::DeleteRoom(r.clone())))).filter(|_| mine()) {
        let (p, went) = apply(&house, &what).unwrap();
        let more: Vec<String> = made(&p).1.into_iter().filter(|b| !bad.contains(b)).collect();
        assert!(went.lines_left > 0 || more.is_empty(), "{name}: {more:?}");
        // Every line that still speaks of it is named: each word once.
        assert!(went.lines_left == 0 || !more.is_empty() || !bad.is_empty(), "{name}: {} lines, and nobody says so", went.lines_left);
        for part in ["cables", "rooms", "scenes", "blueprints", "racks", "wake ups", "media scenes"] { assert!(!p[part].to_string().contains(&format!("\"{name}\"")) && !p[part].to_string().contains(&format!("\"{name}:")), "{name} is still in {part}") }
    }
    moved
}
#[test]
fn names_are_followed_through_the_whole_house() {
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    every_name_in_the_house(dir.path());
}
/// The same with Control4's own files, where they are: `C4_PARTS=<folder> cargo test -- --ignored`.
#[test]
#[ignore = "needs Control4's own driver files"]
fn names_are_followed_with_the_real_parts() {
    let dir = tempfile::tempdir().unwrap();
    for f in std::fs::read_dir(std::env::var("C4_PARTS").unwrap()).unwrap().flatten() { if f.path().extension().is_some_and(|x| x == "c4i") { std::fs::copy(f.path(), dir.path().join(f.file_name())).unwrap(); } }
    every_name_in_the_house(dir.path());
}

/// What the pickers of a script offer comes out of the drivers, and every word of it is one the writer takes.
#[test]
fn what_can_be_said_of_a_device_can_be_written() {
    let dir = std::env::temp_dir().join(format!("plan-can-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/example")).unwrap().flatten() { if f.path().extension().is_some_and(|x| x == "c4z") { std::fs::copy(f.path(), dir.join(f.file_name())).unwrap(); } }
    let here = c4_area_plan::example::Here::of_folder(&dir);
    let house: Value = serde_json::from_str(include_str!("../example/house.json")).unwrap();
    let d = Drivers::new(|f| here.file(f).map(|e| std::path::PathBuf::from(&e.latest.path)));
    let bad = |p: &Value| { let (_, mut bad) = c4_area_plan::writer::draft(p, &d, &Stamp { now: "NOW".into(), project: "P".into(), places: "T".into() }); bad.sort(); bad };
    let was = bad(&house);
    let (mut p, mut n) = (house.clone(), 0);
    for x in house["devices"].as_array().unwrap() {
        let full = format!("{}/{}", x["room"].as_str().unwrap(), x["name"].as_str().unwrap());
        let Some(can) = c4_area_plan::able(&house, &here, &full, false) else { continue };
        let all = |k: &str| can[k].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect::<Vec<_>>();
        for e in all("events") { n += 1; p["scripts"].as_array_mut().unwrap().push(json!({ "when": { "device": full, "event": e }, "do": [] })) }
        let mut steps: Vec<Value> = all("commands").into_iter().map(|c| json!({ "device": full, "command": c })).collect();
        steps.extend(all("conditions").into_iter().map(|c| json!({ "if": { full.as_str(): c }, "then": [] })));
        n += steps.len();
        p["scripts"].as_array_mut().unwrap().push(json!({ "when": { "variable": "Away" }, "do": steps }));
    }
    assert!(n > 20, "only {n}");
    assert_eq!(bad(&p), was);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every room of the made-up house copied: the first one stays what it was, and the copy has all that is only about it.
#[test]
fn a_room_is_copied_with_what_is_in_it() {
    let house: Value = serde_json::from_str(include_str!("../example/house.json")).unwrap();
    let dir = std::env::temp_dir().join(format!("plan-copy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/example")).unwrap().flatten() { if f.path().extension().is_some_and(|x| x == "c4z") { std::fs::copy(f.path(), dir.join(f.file_name())).unwrap(); } }
    let here = c4_area_plan::example::Here::of_folder(&dir);
    let d = Drivers::new(|f| here.file(f).map(|e| std::path::PathBuf::from(&e.latest.path)));
    let made = |p: &Value| { let (w, mut bad) = c4_area_plan::writer::draft(p, &d, &Stamp { now: "NOW".into(), project: "P".into(), places: "T".into() }); bad.sort(); (w, bad) };
    let ends = |w: &Written| w.joined.iter().map(|j| format!("{}|{}|{}|{}", j.from, j.out, j.to, j.into)).collect::<Vec<_>>();
    let (was, bad) = made(&house);
    for f in house["floors"].as_array().unwrap() { for r in f["rooms"].as_array().unwrap() {
        let r = r.as_str().unwrap();
        let (p, went) = apply(&house, &Do::CopyRoom(r.into(), "Twin".into())).unwrap_or_else(|e| panic!("{r}: {e}"));
        let (now, b) = made(&p);
        // Control4's own parts are not here, so some lights cannot do anything, also those of the copy. Nothing else is wrong with it.
        let more: Vec<&String> = b.iter().filter(|x| !bad.contains(x) && !x.contains("cannot do that") && !x.contains("there is no \"")).collect();
        assert!(more.is_empty(), "{r}: {more:?}");
        let (old, new) = (ends(&was), ends(&now));
        assert!(old.iter().all(|e| new.contains(e)), "{r}: a connection of the house changed: {:?}", old.iter().filter(|e| !new.contains(e)).collect::<Vec<_>>());
        // What is joined inside the room is joined inside the copy.
        let own: Vec<String> = old.iter().filter(|e| { let v: Vec<&str> = e.split('|').collect(); [v[0], v[2]].iter().all(|x| *x == r || x.starts_with(&format!("{r}/"))) }).map(|e| e.replace(&format!("{r}/"), "Twin/").replace(&format!("|{r}|"), "|Twin|")).collect();
        assert!(own.iter().all(|e| new.contains(e)), "{r}: {own:?} in {:?}", new.iter().filter(|e| e.contains("Twin")).collect::<Vec<_>>());
        let n = |p: &Value, r: &str| p["devices"].as_array().unwrap().iter().filter(|d| d["room"] == r).count();
        assert_eq!((n(&p, r), n(&p, "Twin")), (n(&house, r), n(&house, r)), "{r}");
        if r == "Living Room" { assert!(new.len() > old.len() + 3 && went.connections == 1, "{went:?}") }
    } }
    assert!(apply(&house, &Do::CopyRoom("Kitchen".into(), "hall".into())).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------- the running house beside its plan

/// The plan read as a house, with the driver files at hand.
fn beside(plan: &Value, live: &str) -> (Vec<c4_area_plan::house::Row>, tempfile::TempDir) {
    use c4_area_plan::house::{differ, House};
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    let at = dir.path().to_path_buf();
    let rows = {
        let d = Drivers::new(|f| Some(at.join(f)).filter(|p| p.is_file()));
        let w = write(plan, &d, &Stamp { now: "2026-01-02".into(), project: "P".into(), places: "T".into() }).unwrap();
        let (p, h) = (House::read(&Element::parse(&w.xml).unwrap(), &d), House::read(&Element::parse(live).unwrap(), &d));
        differ(plan, &w, &p, &h, &d)
    };
    (rows, dir)
}
fn full() -> Value {
    with(json!({
        "zip": "01101", "timezone": "America/New_York", "country": "US", "scale": "FAHRENHEIT", "city": "Springfield",
        "rooms": { "Kitchen": { "watch": "TV" } },
        "scenes": [{ "name": "Bright", "lights": { "Cans": 100 } }, { "name": "Night", "seconds": 2, "lights": { "Cans": 0, "Lamp": 5 }, "then": "bright" }],
        "keypads": { "Keypad": [{ "name": "Cans", "size": 2, "toggle": "Cans", "engraving": "Kitchen | Cans" }, { "name": "Night", "scene toggle": "Night" }, { "name": "Lamp", "on": "Lamp", "off color": "101010" }] },
        "variables": [{ "name": "Away", "kind": "yes/no", "value": "no" }, { "name": "Guests", "kind": "number", "value": 2 }],
        "schedules": [{ "name": "Dusk", "at": "sunset", "minutes": -15, "days": "weekends" }, { "name": "Up", "at": "06:30" }]
    }))
}
/// The controller gives its own numbers, and its own order.
fn renumbered(xml: &str) -> String {
    let mut x = Element::parse(xml).unwrap();
    fn go(e: &mut Element) {
        for c in &mut e.children {
            if ["id", "deviceid", "device_id"].contains(&c.name.as_str()) { if let Ok(n @ 2..=99_999) = c.text.trim().parse::<i64>() { c.text = (n + 5000).to_string() } }
            if c.name == "state" { if let Ok(mut s) = Element::parse(&c.text) { go(&mut s); c.text = s.to_xml() } }
            go(c);
        }
    }
    go(&mut x);
    x.to_xml()
}

#[test]
fn a_plan_made_from_a_house_is_that_house() {
    use c4_area_plan::house::{plan, House};
    let (w, _) = run(full()).unwrap();
    let live = renumbered(&w.xml);
    // The plan it was loaded from finds nothing to say.
    let (rows, dir) = beside(&full(), &live);
    assert!(rows.is_empty(), "{:#?}", rows.iter().map(|r| r.told()).collect::<Vec<_>>());
    let d = Drivers::new(|f| Some(dir.path().join(f)).filter(|p| p.is_file()));
    let (made, left) = plan(&House::read(&Element::parse(&live).unwrap(), &d), &d);
    assert!(!left.iter().any(|l| l.contains("connection")), "{left:?}");
    assert_eq!(made["keypads"]["Kitchen/Keypad"][0], json!({ "name": "Cans", "size": 2, "engraving": "Kitchen | Cans", "toggle": "Kitchen/Cans" }));
    assert_eq!((&made["schedules"], &made["variables"][0]["value"], &made["scenes"][1]["seconds"]), (&full()["schedules"], &json!("no"), &json!(2.0)));
    // Loading it would make the same house once more, and it is no other one by its own words either.
    let (rows, _) = beside(&made, &live);
    assert!(rows.is_empty(), "{:#?}", rows.iter().map(|r| r.told()).collect::<Vec<_>>());
    // Programming is not in it, and that is said first.
    let (w, _) = run(with(json!({ "variables": [{ "name": "V" }], "scripts": [{ "when": { "variable": "V" }, "do": [{ "light": "Lamp" }] }] }))).unwrap();
    let (_, left) = plan(&House::read(&Element::parse(&w.xml).unwrap(), &d), &d);
    assert!(left[0].starts_with("Programming: 1 script is on the controller (Variables)"), "{left:?}");
}

#[test]
fn the_programming_is_pulled_into_the_plan_line_for_line_but_stays_on_the_controller() {
    use c4_area_plan::house::{plan, House};
    // One event, its empty shell line and three steps: an on step, a switched-off step, and an If with a nested step.
    let project = "<currentstate>\
        <systemitems><item><id>1</id><name>House</name><type>1</type><itemdata/></item></systemitems>\
        <event_mgr><event><deviceid>100001</deviceid><eventid>7</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>5</id><device>100</device><type>1</type><display>Turn on</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>6</id><device>100</device><type>1</type><display>Turn off</display><cmdcond></cmdcond><enabled>False</enabled></codeitem>\
            <codeitem><id>7</id><device>0</device><type>2</type><display>if</display><cmdcond><x/></cmdcond><enabled>True</enabled>\
                <subitems><codeitem><id>8</id><device>100</device><type>1</type><display>Nested</display><cmdcond></cmdcond><enabled>True</enabled></codeitem></subitems>\
            </codeitem>\
        </event></event_mgr></currentstate>";
    let d = Drivers::new(|_: &str| None::<std::path::PathBuf>);
    let (made, left) = plan(&House::read(&Element::parse(project).unwrap(), &d), &d);
    let prog = &made["programming"];
    assert_eq!((&prog[0]["on"], &prog[0]["event"]), (&json!("Variables"), &json!(7)));
    let steps = prog[0]["script"].as_array().unwrap();
    assert_eq!(steps.len(), 3, "the shell line is taken off; the three real steps are kept: {prog:#}");
    // The switched-off step keeps its state, so a load of this plan would not quietly turn it back on.
    assert_eq!((steps[0].get("enabled"), &steps[1]["enabled"]), (None, &json!(false)));
    // Nesting is kept: the If holds its step.
    assert_eq!(steps[2]["steps"][0]["display"], json!("Nested"));
    // The script is in the plan for reading, and the safety-stop note still says a load leaves it on the controller.
    assert!(left.iter().any(|l| l.starts_with("Programming:") && l.contains("under \"programming\"")), "{left:?}");
}

#[test]
fn each_difference_goes_either_way() {
    let live = renumbered(&run(full()).unwrap().0.xml);
    let house = Element::parse(&live).unwrap();
    let mut p = full();
    // Another name, another input, an engraving, a new lamp, a scene with another level, an address, one thing less.
    p["devices"][2]["name"] = json!("Floor Lamp");
    p["scenes"][1]["lights"] = json!({ "Cans": 10, "Floor Lamp": 5 });
    p["keypads"]["Keypad"][2]["on"] = json!("Floor Lamp");
    p["keypads"]["Keypad"][0]["engraving"] = json!("Cans");
    p["keypads"]["Keypad"][1] = json!({ "name": "Night", "scene": "Night" });
    p["devices"][4]["address"] = json!("10.0.0.77");
    p["devices"].as_array_mut().unwrap().push(json!({ "name": "Second TV", "room": "Rack", "driver": "screen.c4i" }));
    for c in p["cables"].as_array_mut().unwrap() { for k in ["from", "to"] { if c[k] == "Lamp" { c[k] = json!("Floor Lamp") } } }
    p["devices"].as_array_mut().unwrap().retain(|d| d["name"] != "Gate");
    p["variables"].as_array_mut().unwrap().remove(1);
    p["timezone"] = json!("America/Denver");
    let (rows, _dir) = beside(&p, &live);
    let row = |id: &str| rows.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("no {id} in {:#?}", rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>()));
    let lamp = id(&house, "Lamp", "6").parse::<i64>().unwrap();
    let pad = id(&house, "Keypad", "7").parse::<i64>().unwrap();
    assert_eq!(row("device:kitchen/floor lamp/name").send, [json!({ "area": "system", "op": "rename", "args": { "id": lamp, "name": "Floor Lamp" } })]);
    assert_eq!(row("button:kitchen/keypad/0/engraving").send[0]["args"], json!({ "texts": [{ "id": pad, "button": 0, "text": "Cans" }] }));
    // Scene 1 is joined at 3 + 1 (on) where it was at 3 + 3 (toggle).
    let agent = id(&house, "Advanced Lighting", "9").parse::<i64>().unwrap();
    assert_eq!(row("button:kitchen/keypad/2/line").send, [json!({ "area": "connections", "op": "connect", "args": { "device": pad, "binding": 306, "to_device": agent, "to_binding": 4, "class": "BUTTON_LINK", "replace": true } })]);
    assert_eq!(row("scene:night/lights").send, [json!({ "area": "agents", "op": "scene_apply", "args": { "scene_id": 1, "device_ids": [id(&house, "Cans", "7").parse::<i64>().unwrap()], "set": { "level": 10, "level_rate": 2000 } } })]);
    assert_eq!((row("address:kitchen/tv").house.as_str(), &row("address:kitchen/tv").send[0]["args"]["address"]), ("10.0.0.9", &json!("10.0.0.77")));
    assert_eq!(row("device:rack/second tv").send[0]["args"]["driver"], "screen.c4i");
    assert_eq!(row("place:timezone").send[0]["args"], json!({ "field": "timezone", "value": "America/Denver", "confirm": true }));
    // What only the house has is never deleted there, and can come into the plan.
    for only in ["device:rack/gate", "variable:guests"] { assert!(row(only).send.is_empty() && !row(only).take.is_empty(), "{only}") }
    // Taken all of it, the plan is the house again: only what the plan alone has stays.
    let (now, _, left) = c4_area_plan::house::taken(&p, &rows.iter().filter(|r| !r.take.is_empty()).collect::<Vec<_>>());
    assert!(left.is_empty(), "{left:?}");
    let (rest, _) = beside(&now, &live);
    assert_eq!(rest.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["device:rack/second tv"], "{now:#}");
}

#[test]
fn an_input_that_moved_replaces_the_old_connection() {
    let live = renumbered(&run(full()).unwrap().0.xml);
    let house = Element::parse(&live).unwrap();
    let mut p = full();
    let n = p["cables"].as_array().unwrap().iter().position(|c| c["to"].as_str().unwrap().contains("TV")).unwrap();
    p["cables"][n]["to"] = json!("TV:HDMI 1");
    let (rows, _dir) = beside(&p, &live);
    let say: Vec<(&str, &str, &str)> = rows.iter().map(|r| (r.name.as_str(), r.plan.as_str(), r.house.as_str())).collect();
    assert_eq!(say, [("Kitchen TV, HDMI 1", "Rack Player, HDMI Out", "Nothing"), ("Kitchen TV, HDMI 2", "Nothing", "Rack Player, HDMI Out")]);
    let tv = id(&house, "TV", "7");
    let _ = tv;
    assert_eq!((rows[0].send[0]["op"].as_str(), rows[1].send[0]["op"].as_str()), (Some("connect"), Some("disconnect")));
    let (now, _, left) = c4_area_plan::house::taken(&p, &rows.iter().filter(|r| !r.take.is_empty()).collect::<Vec<_>>());
    assert!(left.is_empty(), "{left:?}");
    assert!(beside(&now, &live).0.is_empty(), "{now:#}");
}

#[test]
fn an_engraving_has_room_for_what_fits_its_button() {
    let key = |size: i64, text: &str| run(with(json!({ "keypads": { "Keypad": [{ "name": "A", "size": size, "engraving": text }] } })));
    let (_, x) = key(2, "Movie | Night").unwrap();
    let state = Element::parse(item(&x, "Keypad", "7").child_text("state").unwrap()).unwrap();
    assert_eq!(state.iter("ENGRAVING").next().unwrap().text, "Movie\nNight", "a controller keeps the lines apart like this");
    assert!(key(1, "Movie | Night").unwrap_err()[0].contains("one line only"));
    assert!(key(1, "A very long text for one button").unwrap().0.guessed.iter().any(|g| g.contains("too long")));
}

#[test]
fn a_plan_that_carries_captured_programming_still_saves() {
    // from_house adds a "programming" block: the house's scripts, read for comparing, not written
    // back. The writer must know it as a part of a plan, not refuse the whole plan over it.
    // Regression: 0.2.16 wrote the key but left it out of the allowed-parts list, so save, check,
    // compare and differences all refused any plan captured from a house that has programming.
    let p = with(json!({
        "programming": [
            { "on": "Kitchen/Keypad", "device": 448, "event": 1, "script": [
                { "scene": "Evening", "set": "on" },
                { "enabled": false, "device": "Lamp", "command": "off" }
            ] }
        ],
        "programming names": { "item:448": "Kitchen/Keypad", "entry:300,7": "Evening" }
    }));
    let r = run(p);
    assert!(r.is_ok(), "a plan carrying captured programming was refused: {:?}", r.err());
}

#[test]
fn captured_programming_carries_a_name_for_each_id_it_uses() {
    use c4_area_plan::house::{plan, House};
    // The script turns a device on and presses one of its parts; both are in the project, so from_house
    // names them, keyed as programming/export's names are (item:<id>). A device (type 6) and its part
    // (type 7) share a name, so the part is told apart by its number and file — the write-back needs that.
    let project = "<currentstate>\
        <systemitems><item><id>1</id><name>House</name><type>1</type><itemdata/>\
            <subitems><item><id>9</id><name>Theater</name><type>8</type>\
                <subitems><item><id>100</id><name>Receiver</name><type>6</type>\
                    <subitems><item><id>101</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems>\
                </item></subitems></item></subitems></item></systemitems>\
        <event_mgr><event><deviceid>100001</deviceid><eventid>7</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>5</id><device>100</device><type>1</type><display>Turn on</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>6</id><device>101</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
        </event></event_mgr></currentstate>";
    let d = Drivers::new(|_: &str| None::<std::path::PathBuf>);
    let made = plan(&House::read(&Element::parse(project).unwrap(), &d), &d).0;
    let names = &made["programming names"];
    assert!(names["item:100"]["name"].as_str().is_some_and(|s| s.contains("Receiver")), "the device the script uses carries its name: {names:#}");
    assert!(names["item:100"].get("part").is_none(), "the device itself is not marked as a part: {names:#}");
    assert_eq!(names["item:101"]["part"], json!(1), "the part the script uses carries its number: {names:#}");
    assert_eq!(names["item:101"]["file"], json!("tv.c4i"), "the part carries its driver file, telling it from the device: {names:#}");
}

#[test]
fn captured_programming_names_the_owner_of_every_script() {
    use c4_area_plan::house::{plan, House};
    // Every script has an owner (the event's deviceid): the device or agent it runs on. A step need
    // not refer to the owner, so the owner's id was missing from "programming names" and the write-back
    // step could not place the script. Now each owner is in the block, keyed item:<owner> and marked
    // agent_owner: a device owner carries its name; an agent the backup does not name (e.g. the Custom
    // Buttons agent 100111) is kept unresolved, never dropped and never given a wrong name.
    let project = "<currentstate>\
        <systemitems><item><id>1</id><name>House</name><type>1</type><itemdata/>\
            <subitems><item><id>9</id><name>Theater</name><type>8</type>\
                <subitems><item><id>100</id><name>Receiver</name><type>6</type>\
                    <subitems><item><id>101</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems>\
                </item></subitems></item></subitems></item></systemitems>\
        <event_mgr>\
            <event><deviceid>100</deviceid><eventid>3</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>5</id><device>101</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event>\
            <event><deviceid>100111</deviceid><eventid>4</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>101</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event>\
        </event_mgr></currentstate>";
    let d = Drivers::new(|_: &str| None::<std::path::PathBuf>);
    let made = plan(&House::read(&Element::parse(project).unwrap(), &d), &d).0;
    let names = &made["programming names"];
    // A device that owns a script but no step refers to it: kept, with its name and marked as the owner.
    assert!(names["item:100"]["name"].as_str().is_some_and(|s| s.contains("Receiver")), "a device owner carries its name: {names:#}");
    assert_eq!(names["item:100"]["agent_owner"], json!(true), "a device owner is marked as the owner: {names:#}");
    assert!(names["item:100"].get("part").is_none(), "the device owner is the device, not a part: {names:#}");
    // An agent the backup does not name (Custom Buttons): kept unresolved and marked, never dropped.
    assert_eq!(names["item:100111"]["unresolved"], json!(true), "an unnamed agent owner is kept unresolved: {names:#}");
    assert_eq!(names["item:100111"]["agent_owner"], json!(true), "the unnamed owner is marked as the owner: {names:#}");
    // A step still names what it refers to, with no owner mark put on a plain reference.
    assert_eq!(names["item:101"]["part"], json!(1), "the referred-to part keeps its number: {names:#}");
    assert!(names["item:101"].get("agent_owner").is_none(), "a plain reference is not marked as an owner: {names:#}");
}

/// #60: a device with two parts, and what the house calls them.
#[test]
fn parts_keep_the_names_the_house_gave_them() {
    use c4_area_plan::house::{plan, House};
    let dir = tempfile::tempdir().unwrap();
    drivers(dir.path());
    std::fs::write(dir.path().join("twin.c4i"), driver("<proxies><proxy proxybindingid=\"5001\" name=\"Screen\">tv</proxy><proxy proxybindingid=\"5002\" name=\"Intercom\">keypad_proxy</proxy></proxies>", &[conn(5001, "Screen", 2, false, "TV"), conn(5002, "Intercom", 2, false, "KEYPAD")])).unwrap();
    let d = Drivers::new(|f| Some(dir.path().join(f)).filter(|p| p.is_file()));
    let made = |p: &Value| Element::parse(&write(p, &d, &Stamp { now: "N".into(), project: "P".into(), places: "T".into() }).unwrap().xml).unwrap();
    let back = |x: &Element| { let p = plan(&House::read(x, &d), &d).0; let at = p["devices"].as_array().unwrap().iter().find(|x| x["name"] == "Panel").unwrap().clone(); (p, at) };
    let with_names = |names: Value| { let mut h = house(); let mut p = json!({ "name": "Panel", "room": "Kitchen", "driver": "twin.c4i" }); if !names.is_null() { p["part names"] = names } h["devices"].as_array_mut().unwrap().push(p); h };
    // As the driver calls them: not a word about it in the plan.
    let plain = made(&with_names(Value::Null));
    item(&plain, "Intercom", "7");
    assert!(back(&plain).1["part names"].is_null());
    // Renamed in the house: it is in the plan, and in the project that is made from it.
    let mine = made(&with_names(json!(["Hall Screen", ""])));
    let (whole, panel) = back(&mine);
    assert_eq!(panel["part names"], json!(["Hall Screen", ""]));
    let again = made(&whole);
    (item(&again, "Hall Screen", "7"), item(&again, "Intercom", "7"));
    // The only part of a device is called like the device, whatever stands there.
    assert!(whole["devices"].as_array().unwrap().iter().filter(|x| x["name"] != "Panel").all(|x| x["part names"].is_null()));
}

/// #59: agents of a house that a plan has no words for were left out without a word.
#[test]
fn agents_a_plan_does_not_carry_are_named() {
    use c4_area_plan::house::{plan, House};
    let agent = |id: u32, name: &str, file: &str, state: &str| format!("<item><id>{id}</id><name>{name}</name><type>9</type><itemdata><config_data_file>{file}</config_data_file></itemdata><state>{state}</state></item>");
    let all = agent(70, "Scheduler", "control4_agent_scheduler.c4i", "") + &agent(71, "Color", "control4_agent_color.c4i", "") + &agent(72, "Daylight", "control4_agent_daylight.c4z", "") + &agent(100_001, "Variables", "control4_agent_variables.c4i", "")
        + &agent(73, "Timers", "control4_agent_timer.c4i", "&lt;timers&gt;&lt;timer&gt;&lt;name&gt;Fan&lt;/name&gt;&lt;timeval&gt;60000&lt;/timeval&gt;&lt;/timer&gt;&lt;/timers&gt;");
    let x = Element::parse(&format!("<currentstate><systemitems><item><id>1</id><name>H</name><type>1</type><subitems>{all}</subitems></item></systemitems></currentstate>")).unwrap();
    let d = Drivers::new(|_: &str| None::<std::path::PathBuf>);
    let (made, left) = plan(&House::read(&x, &d), &d);
    let said: Vec<&String> = left.iter().filter(|l| l.contains("Agents of this house")).collect();
    assert_eq!(said.len(), 1, "{left:?}");
    assert!(said[0].contains(": Color, Daylight."), "{}", said[0]);
    assert_eq!(made["timers"][0]["name"], "Fan");
    // It is a word to the reader, not one that stops a load.
    assert!(!said[0].starts_with("Agents:") && !said[0].starts_with("Programming:"));
}
