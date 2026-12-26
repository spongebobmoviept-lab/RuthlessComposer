//! What the devices behind the parts bring to scripts, where Composer Pro has a page for them: dimmers and keypads (backlight, switching off
//! by itself), the low voltage output of a contact board, infrared codes, shade motors, pools, players, music sessions and the small wireless
//! keypads. Names, numbers and sentences are those of its `*.c4d.dll` with the same name.
use std::collections::HashMap;

use c4_ctx::c4_core::xml::Element;

use crate::actions::Proj;
use crate::proxies::{Cmp, Prm, Row, cmd, color, fixed, get, is, list, num, range, row, yes};

type Choices = Vec<(String, String)>;
fn words(l: &[&str]) -> Choices { l.iter().map(|x| (x.to_string(), x.to_string())).collect() }
fn csv(s: &str) -> Choices { words(&s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>()) }

pub(crate) fn rows(kind: &str, c: &Element, asked: Option<&(Element, Element)>) -> Vec<Row> {
    let mut o = vec![];
    match kind {
        "control4_lights_gen3" | "control4_lights_gen3_dualload" | "control4_lights_gen3_split_light" | "fan_speed_controller" | "control4_wired_keypad" => {
            const G: &str = "Hardware";
            if kind != "control4_lights_gen3_split_light" { o.push(cmd("SET_BACKLIGHT_COLOR", G, "Set the color of the backlight", "Set backlight color on NAME to {0}", vec![color("COLOR")])) }
            // A keypad without a load has nothing to switch off, and two loads have no time of their own.
            if !matches!(kind, "control4_wired_keypad" | "control4_lights_gen3_dualload") && !get(c, "has_load").eq_ignore_ascii_case("false") {
                o.push(cmd("SET_AUTO_OFF", G, "Let it switch off by itself", "Set the auto-off time on NAME to {0} seconds", vec![range("TIME", "After", "INTEGER", 30.0, 14_400.0, "seconds").start(300.0)]));
                o.push(cmd("SET_AUTO_OFF", G, "Never let it switch off by itself", "Turn off auto-off functionality on NAME", vec![fixed("TIME", "INTEGER", "0")]));
                o.push(cmd("RESTART_AUTO_OFF", G, "Start the time until it switches off again", "Restart auto-off timer on NAME", vec![]));
            }
        }
        "control4_dry_contact" => {
            const G: &str = "Low voltage output";
            for (v, w) in [("True", "ON"), ("False", "OFF")] { o.push(cmd("Power12vOutput", G, &format!("Switch the low voltage output {}", w.to_lowercase()), &format!("Turn {w} the Low Voltage output on NAME"), vec![fixed("power_12v", "STRING", v)])) }
            o.push(cmd("Toggle12vOutput", G, "Toggle the low voltage output", "Toggle the Low Voltage output on NAME", vec![]));
        }
        // Its driver file has the codes.
        "av_gen" => if let Some((codes, _)) = asked {
            const G: &str = "Codes";
            for (part, code, group, word) in [("irsection", "ircodes", "ircodemacros", "IR"), ("serialsection", "serialcodes", "serialcodemacros", "Serial")] {
                let all = |n: &str, id: &str| -> Choices { codes.child(part).and_then(|s| s.child(n)).map(|l| l.children.iter().map(|x| (get(x, id), get(x, "name"))).filter(|x| !x.0.is_empty()).collect()).unwrap_or_default() };
                let (one, more) = (all(code, "id"), all(group, "name"));
                if !one.is_empty() { o.push(cmd("EMIT_CODE", G, &format!("Send one {word} code"), &format!("Emit {word} Code: {{0}} on NAME"), vec![list("ID", "Code", "INTEGER", one)])) }
                if !more.is_empty() { o.push(cmd("EMIT_MACRO", G, &format!("Send a row of {word} codes"), &format!("Emit {word} Macro: {{0}} on NAME"), vec![list("NAME", "Row", "STRING", more)])) }
            }
        },
        "blind_mechoshade_zigbee" => {
            const G: &str = "Shade motor";
            let port = || list("PORT", "Motor on port", "INTEGER", vec![("0".into(), "A".into()), ("1".into(), "B".into())]);
            let go = |how: &str| fixed("COMMAND", "STRING", how);
            for (how, label, text) in [("UP", "Open", "Open"), ("DOWN", "Close", "Close"), ("STOP", "Stop", "Stop")] { o.push(cmd("SHADE_COMMAND", G, label, &format!("{text} Shade Motor on Port {{0}} of NAME"), vec![port(), go(how)])) }
            o.push(cmd("SHADE_COMMAND", G, "Go to a midpoint", "Send Shade Motor on Port {0} of NAME to Midpoint {1}", vec![port(), go("PRESET"), range("PRESET", "Midpoint", "INTEGER", 1.0, 5.0, "")]));
            o.push(cmd("SHADE_COMMAND", G, "Go to a position", "Send Shade Motor on Port {0} of NAME to Position {1}%", vec![port(), go("POSITION"), range("POSITION", "Position", "INTEGER", 0.0, 100.0, "%")]));
        }
        "pool" => if let Some((s, p)) = asked { pool(&mut o, s, p) },
        "media" | "ipod" => player(&mut o, kind, c),
        "puck_keypad" | "puck_light" => puck(&mut o, &buttons(kind, c)),
        _ => {}
    }
    o
}

/// The codes of a driver file, by number and name. The signals themselves are not kept.
pub(crate) fn codes(file: &Element) -> Element {
    let sections = ["irsection", "serialsection"].iter().filter_map(|n| file.iter(n).next().cloned()).map(|mut s| {
        for one in s.children.iter_mut().flat_map(|l| l.children.iter_mut()) { one.children.retain(|c| matches!(c.name.as_str(), "id" | "name")) }
        s
    }).collect();
    Element { name: "codes".into(), children: sections, ..Element::default() }
}
fn pool(o: &mut Vec<Row>, s: &Element, p: &Element) {
    let has = |n: &str| !get(p, n).eq_ignore_ascii_case("false");
    let (lo, hi) = (num(s, "temp_min").unwrap_or(40.0), num(s, "temp_max").unwrap_or(106.0));
    let heaters = |n: &str| -> Choices { s.child(n).map(|l| l.children_named("mode").map(|m| (get(m, "id"), get(m, "text"))).collect()).unwrap_or_default() };
    for (has, g, of, modes, heat, pump, temp, warm, said) in [
        (has("haspool"), "Pool", "pool_pumpmodes", ("SET_POOL_PUMPMODE", "Set the Pump Mode of NAME to '{0}'"), "pool_heat_modes", ("IF_PUMPMODE", "PUMPMODE", "the NAME Pool Pump Mode is {0}"), "IF_POOL_TEMPERATURE", ("SET_POOL_SETPOINT", "IF_POOL_SETPOINT", "SET_POOL_HEATMODE"), "Pool"),
        (has("hasspa"), "Spa", "spa_pumpmodes", ("SET_SPA_PUMPMODE", "Set the Spa Pump Mode of NAME to '{0}'"), "spa_heat_modes", ("IF_SPAMODE", "SPAMODE", "the NAME SPA Pump Mode is {0}"), "IF_SPA_TEMPERATURE", ("SET_SPA_SETPOINT", "IF_SPA_SETPOINT", "SET_SPA_HEATMODE"), "Spa"),
    ] {
        if !has { continue }
        let on = csv(&get(s, of));
        let what = said.to_lowercase();
        if !on.is_empty() {
            o.push(cmd(modes.0, g, &format!("Set the pump of the {what}"), modes.1, vec![list("PUMPMODE", "To", "STRING", on.clone())]));
            o.push(row(true, pump.0, g, &format!("The pump of the {what}"), pump.2, Cmp::No, vec![list(pump.1, "Is", "STRING", on)]));
        }
        o.push(cmd(warm.0, g, &format!("Set the temperature of the {what}"), &format!("Set the {said} Temperature of NAME to '{{0}}'"), vec![Prm { ty: "STRING", ..range("SETPOINT", "To", "INTEGER", lo, hi, "\u{b0}") }]));
        o.push(row(true, warm.1, g, &format!("The temperature set for the {what}"), &format!("the NAME {said} Set Point is {{op}} {{0}}"), Cmp::All, vec![range("SETPOINT", "Temperature", "INTEGER", lo, hi, "\u{b0}")]));
        o.push(row(true, temp, g, &format!("The temperature of the {what}"), &format!("the NAME {said} Temperature is {{op}} {{0}}"), Cmp::All, vec![range("TEMPERATURE", "Temperature", "INTEGER", 0.0, 120.0, "\u{b0}")]));
        let l = heaters(heat);
        if !l.is_empty() { o.push(cmd(warm.2, g, &format!("Switch a heater of the {what}"), &format!("Set the NAME {said} {{0}} Mode to '{{1}}'"), vec![list("ID", "Heater", "STRING", l), list("MODE", "To", "STRING", words(&["On", "Off"]))])) }
    }
    if has("hasair") { o.push(row(true, "IF_AIR_TEMPERATURE", "Air", "The temperature of the air", "the NAME Air Temperature is {op} {0}", Cmp::All, vec![range("TEMPERATURE", "Temperature", "INTEGER", 0.0, 120.0, "\u{b0}")])) }
    // Each sort of extra has its own choices.
    let extras: Vec<&Element> = p.iter("item").filter(|i| !get(i, "id").is_empty()).collect();
    if extras.is_empty() { o.push(Row { no: Some("This pool has no extras yet. Name them in its properties first."), ..cmd("SET_AUX_MODE", "Extras", "Set an extra", "Set the NAME Auxiliary Mode", vec![]) }) }
    let mut sorts: Vec<String> = extras.iter().map(|i| get(i, "type")).collect();
    sorts.sort();
    sorts.dedup();
    for sort in &sorts {
        let of = s.iter("aux_type").find(|t| get(t, "name") == *sort);
        let modes = of.filter(|t| get(t, "type").eq_ignore_ascii_case("LIST")).map(|t| csv(&get(t, "items"))).filter(|l| !l.is_empty()).unwrap_or_else(|| words(&["On", "Off"]));
        let label = if sorts.len() > 1 { format!("Set an extra ({sort})") } else { "Set an extra".into() };
        o.push(cmd("SET_AUX_MODE", "Extras", &label, "Set the NAME Auxiliary Mode [{0}] to '{1}'", vec![list("ID", "Extra", "STRING", extras.iter().filter(|i| get(i, "type") == *sort).map(|i| (get(i, "id"), get(i, "item_text"))).collect()), list("MODE", "To", "STRING", modes)]));
    }
}

fn player(o: &mut Vec<Row>, kind: &str, c: &Element) {
    const G: &str = "Player";
    let old = kind == "ipod";
    let has = |n: &str| old || yes(c, n);
    let l: Vec<(bool, &'static str, &str)> = vec![
        (old, "PLAYPAUSE", "Play/Pause"), (!old && has("has_play"), "PLAY", "Play"), (!old && has("has_pause"), "PAUSE", "Pause"), (has("has_stop"), "STOP", "Stop"), (has("has_skip_fwd"), "SKIP_FWD", "Next Song"), (has("has_skip_rev"), "SKIP_REV", "Prev Song"),
        (has("has_scan_fwd"), "START_SCAN_FWD", "Start Scan Forward"), (has("has_scan_rev"), "START_SCAN_REV", "Start Scan Reverse"), (has("has_scan_fwd"), "STOP_SCAN_FWD", "Stop Scan"),
    ];
    o.extend(l.into_iter().filter(|x| x.0).map(|(_, name, said)| cmd(name, G, said, &format!("Send '{said}' to NAME"), vec![])));
    let own = |l: &[&str]| -> Choices { l.iter().enumerate().map(|(i, x)| (i.to_string(), x.to_string())).collect() };
    let (ty, shuffle, repeat) = if old { ("INTEGER", own(&["Off", "Shuffle Songs", "Shuffle Albums"]), own(&["Off", "Repeat One Track", "Repeat All Tracks"])) } else { ("STRING", csv(&get(c, "shuffle_modes")), csv(&get(c, "repeat_modes"))) };
    let said = |n: &str| if old { format!("Set NAME {n} Mode to {{0}}") } else { format!("Set the {} mode on NAME to {{0}}", n.to_lowercase()) };
    if has("has_shuffle") && !shuffle.is_empty() { o.push(cmd("SET_SHUFFLE", G, "Set shuffle", &said("Shuffle"), vec![list("SHUFFLE_MODE", "To", ty, shuffle)])) }
    if has("has_repeat") && !repeat.is_empty() { o.push(cmd("SET_REPEAT", G, "Set repeat", &said("Repeat"), vec![list("REPEAT_MODE", "To", ty, repeat)])) }
    o.push(is("ONLINE", G, "Is online", "NAME is Online"));
}

/// The two outside contacts and the buttons of a small wireless keypad: `(number, name, whether it is a contact)`.
fn buttons(kind: &str, c: &Element) -> Vec<(i64, String, bool)> {
    let outside = if kind == "puck_light" { "Aux" } else { "Contact" };
    let own = if kind == "puck_light" { 0 } else { num(c, "button_count").unwrap_or(0.0) as i64 };
    (0..2).map(|i| (i, format!("{outside} {}", i + 1), true)).chain((0..own).map(|i| (i, format!("Button {}", i + 1), false))).collect()
}
fn puck(o: &mut Vec<Row>, all: &[(i64, String, bool)]) {
    let of = |contact: bool| -> Choices { all.iter().filter(|b| b.2 == contact).map(|b| (b.0.to_string(), b.1.clone())).collect() };
    let (btn, out) = (|| list("BUTTON_NUMBER", "Button", "INTEGER", of(false)), || list("CONTACT_NUMBER", "Contact", "INTEGER", of(true)));
    for (name, contact, label, text) in [("PRESS_CNT", true, "Close a contact", "Press Contact"), ("RELEASE_CNT", true, "Open a contact", "Release Contact"), ("CLICK_CNT", true, "Tap a contact", "Click Contact")] {
        o.push(cmd(name, "Contacts", label, &format!("{text} NAME: {{0}}"), vec![if contact { out() } else { btn() }]));
    }
    if of(false).is_empty() { return }
    for (name, label, text) in [("PRESS_BTN", "Press a button", "Press button NAME: {0}"), ("RELEASE_BTN", "Release a button", "Release button NAME: {0}"), ("CLICK_BTN", "Tap a button", "Click button NAME: {0}")] { o.push(cmd(name, "Buttons", label, text, vec![btn()])) }
    for (name, how) in [("TURN_LED_ON", "on"), ("TURN_LED_OFF", "off")] { o.push(cmd(name, "LEDs", &format!("Turn a button's LED {how}"), &format!("Turn LED NAME: {{0}} {how}"), vec![btn()])) }
    for (one, all, when, said) in [("SET_CUR_COLOR", "SET_ALL_CUR_COLOR", "", "current"), ("SET_ON_COLOR", "SET_ALL_ON_COLOR", " when on", "on"), ("SET_OFF_COLOR", "SET_ALL_OFF_COLOR", " when off", "off")] {
        o.push(cmd(one, "LEDs", &format!("Set a button's color{when}"), &format!("Set LED NAME: {{0}} {said} color to {{1}}"), vec![btn(), color("COLOR")]));
        o.push(cmd(all, "LEDs", &format!("Set the color of all buttons{when}"), &format!("Set all NAME LED {said} colors to {{0}}"), vec![color("COLOR")]));
    }
    let ask = |name: &'static str, label: &str, text: &str, mut with: Vec<Prm>| { with.push(Prm { ty: "INT", ..btn() }); row(true, name, "LEDs", label, text, Cmp::Word(name), with) };
    o.extend([
        ask("ON", "A button's LED is on", "Button NAME: {0} is on", vec![]), ask("OFF", "A button's LED is off", "Button NAME: {0} is off", vec![]),
        // The controller's own file does not know these two and never says yes. Composer offers them; here they can only be read.
        Row { no: Some(""), ..ask("COLOR_EQUAL", "A button's color is", "Button NAME: {1} LED color is equal to {0}", vec![color("COLOR")]) }, Row { no: Some(""), ..ask("COLOR_NOT_EQUAL", "A button's color is not", "Button NAME: {1} LED color is not equal to {0}", vec![color("COLOR")]) },
    ]);
}

/// The music sessions of the rooms (Digital Media). Several rooms go in with several lines; a stored line may have more than one.
pub(crate) fn sessions(p: &Proj, stored: &[crate::model::CmdCond]) -> Vec<Row> {
    const G: &str = "Music in several rooms";
    let mut rooms: Choices = p.items.all().iter().filter(|n| n.item_type == 8).map(|n| (n.id.to_string(), p.names.item_name(n.id).unwrap_or_default().to_string())).collect();
    rooms.sort_by_key(|r| r.1.to_lowercase());
    let name: HashMap<&str, &str> = rooms.iter().map(|r| (r.0.as_str(), r.1.as_str())).collect();
    let mut several = rooms.clone();
    for l in stored.iter().flat_map(|c| &c.params).filter(|x| x.name == "ROOM_ID_LIST" && x.value.contains(',')).map(|x| x.value.clone()) {
        if !several.iter().any(|r| r.0 == l) { let said = l.split(',').map(|r| name.get(r.trim()).copied().unwrap_or("a room that is gone")).collect::<Vec<_>>().join(", "); several.push((l, said)) }
    }
    let of = |label| list("ROOM_ID", label, "INTEGER", rooms.clone());
    let mut o = vec![
        cmd("ADD_ROOMS_TO_SESSION", G, "Let a room play along", "Add rooms '{0}' to {1} session", vec![list("ROOM_ID_LIST", "Room", "STRING", several.clone()), of("Plays what plays in")]),
        cmd("REMOVE_ROOMS_FROM_SESSION", G, "Let a room stop playing along", "Remove rooms '{0}' from {1} session", vec![list("ROOM_ID_LIST", "Room", "STRING", several), of("Plays what plays in")]),
        cmd("REMOVE_QUEUE", G, "End the music of a room", "Delete session from {0}", vec![of("Room")]),
    ];
    for (command, name, label) in [("SHUFFLE", "Shuffle", "Switch shuffle on or off"), ("REPEAT", "Repeat", "Switch repeat on or off")] {
        let how = || list(command, name, "INTEGER", vec![("1".into(), "ON".into()), ("0".into(), "OFF".into())]);
        o.push(cmd(command, G, label, &format!("Set {name} to {{1}} for room {{0}}"), vec![of("Room"), how()]));
        o.push(cmd(command, G, &format!("{label} from the next music on"), &format!("Set {name} to {{1}} for room {{0}} without affecting current session"), vec![of("Room"), how(), fixed("SET_QUEUE", "INTEGER", "0")]));
    }
    for (command, label, how) in [("InSession", "A room plays along", "is in a session"), ("NotInSession", "A room does not play along", "is not in a session")] {
        o.push(row(true, command, G, label, &format!("the room {{0}} {how}"), Cmp::No, vec![list("room", "Room", "STRING", rooms.iter().map(|r| (format!("{},{}", r.0, r.1), r.1.clone())).collect()).sent("ROOM_ID,ROOM_NAME")]));
    }
    o
}

/// `(whether it can happen, number, sentence, group)`. `None`: this kind is not here.
pub(crate) fn events(kind: &str, c: &Element, asked: Option<&(Element, Element)>) -> Option<Vec<(bool, i64, String, &'static str)>> {
    let all = |l: &[(i64, &str)], g: &'static str| l.iter().map(|(i, t)| (true, *i, format!("When NAME {t}"), g)).collect::<Vec<_>>();
    Some(match kind {
        // The file lists three more, one without a name.
        "pool" => {
            let spa = asked.is_none_or(|a| !get(&a.1, "hasspa").eq_ignore_ascii_case("false"));
            [(true, 2, "Pump Mode", "Pool"), (true, 3, "Pool Set Point", "Pool"), (true, 5, "Pool Temperature", "Pool"), (spa, 1, "Spa Mode", "Spa"), (spa, 4, "Spa Set Point", "Spa"), (spa, 6, "Spa Temperature", "Spa"), (true, 8, "Air Temperature", "Air")]
                .map(|(on, i, what, g)| (on, i, format!("When NAME {what} has changed"), g)).into()
        }
        "media" => all(&[(0, "starts playing"), (1, "is stopped"), (2, "is paused")], "Player"),
        "ipod" => all(&[(0, "is docked"), (1, "is undocked"), (2, "starts playing"), (3, "is stopped"), (4, "is paused")], "Player"),
        "cardaccess_wirelesscontact" => {
            let at = if yes(c, "is_pir") { 10 } else { 0 };
            if yes(c, "is_relay") { vec![] } else { all(&[(at, "battery level becomes low"), (at + 1, "battery level becomes critical")], "Battery") }
        }
        "puck_keypad" | "puck_light" => {
            let mut o = vec![];
            for (n, name, contact) in buttons(kind, c) {
                // The first two in Composer's list are the contacts, and its buttons are counted behind them.
                let base = if contact { 6000 + 10 * n } else { 5000 + 10 * (n + 2) };
                for (i, how) in [(1, "pressed"), (0, "released"), (2, "single tapped"), (3, "double tapped"), (4, "triple tapped")] { o.push((true, base + i, format!("When NAME {name} is {how}"), if contact { "Contacts" } else { "Buttons" })) }
            }
            if kind == "puck_light" { o.push((true, 100, "When NAME light level changes".into(), "Light")) }
            o
        }
        _ => return None,
    })
}
/// When a room comes to a music session, leaves it, or its music ends.
pub(crate) fn session_events(p: &Proj) -> Vec<(i64, String, String)> {
    let mut o: Vec<(i64, String, String)> = vec![(1, "When a room enters a session".into(), "Music".into()), (2, "When a room leaves a session".into(), "Music".into())];
    o.extend(p.items.all().iter().filter(|n| n.item_type == 8).map(|n| (20 + n.id, format!("When session ends in room \"{}\"", p.names.item_name(n.id).unwrap_or_default()), "Music".into())));
    o
}
