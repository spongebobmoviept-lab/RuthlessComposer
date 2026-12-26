//! Shades, locks, doors and gates, relays, sensors and the alarm: what they say and how they are worked.
//!
//! Every command here was sent on a sealed Director 4.3.0 and its effect seen in the variables of the part:
//!
//! | Part | Commands | What shows it |
//! |---|---|---|
//! | `blind` | `SET_LEVEL_TARGET` {LEVEL_TARGET} or {LEVEL_TARGET_PRESET_ID 1 open, 2 closed}, `STOP`, `TOGGLE` | `Target Level` at once, `Level` on arrival, `Opening`, `Closing` |
//! | `blindV2` | `BLINDS_OPEN`, `BLINDS_CLOSE`, `BLINDS_STOP`, `BLINDS_TOGGLE`, `BLINDS_GOTO_LEVEL` {LEVEL} | `BlindsCurrentLevel`, only on arrival |
//! | `lock` | `LOCK`, `UNLOCK` | `LockStatus` |
//! | `relaysingle_...` | `OPEN`, `CLOSE`, `TOGGLE` | `RelayState`, 1 is closed |
//! | `relaycontact_...` | the same; open when it is open sends no push | `RelayState` follows the door's own sensor: "closed" when it is down |
//! | `contactsingle_...` | none | `ContactState`, 1 is closed |
//! | `keypad_proxy` | `KEYPAD_BUTTON_ACTION` {BUTTON_ID, ACTION 1 push, 0 release, 2 single tap} | nothing: what a button does is in the programming |
//! | `security` | `PARTITION_ARM` {ArmType, UserCode, InterfaceID, Bypass}, `PARTITION_DISARM` {UserCode, InterfaceID} | `PARTITION_STATE`, `ARMED_TYPE`; a wrong code changes nothing |
//!
//! The words of the 36 kinds of contacts and relays follow the sentences in their own files: which of the two
//! states of a gas fireplace is "on" is not the same as for a door lock.

use crate::model::{As, Kind, VarIndex, Watch, truthy};
use crate::{device_vars, need_kind, not_confirmed, send, soft_result, var_bool, var_int, var_text, wait_for};
use base64::Engine;
use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::{cmd_param, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// How a contact or relay is spoken of: the words for open and closed, and which of the two deserves a look.
pub struct Words {
    /// Shown while it is open (value 0).
    pub open: &'static str,
    /// Shown while it is closed (value 1).
    pub closed: &'static str,
    /// The button that opens it; empty for something that only reports.
    pub to_open: &'static str,
    /// The button that closes it.
    pub to_close: &'static str,
    /// Which state stands out: "open", "closed" or nothing.
    pub tells: &'static str,
    /// The state that stands out is a danger (smoke, water, gas).
    pub alarm: bool,
    /// Whether opening it lets somebody in: worth a question first.
    pub way_in: bool,
}

/// The words of a relay or contact of the project. A plain relay has no part that says what it switches, so
/// "Open" and "Closed" is all the controller knows; when its own name says it is a fireplace, a fountain, a pump,
/// a heater, a sprinkler or a fan it is spoken of as a switch, closed being on, as Control4's own parts for these do.
pub fn words_of(proxy: &str, name: &str) -> Words {
    // "relaysingle_relay_c4" is Control4's plain relay part.
    let plain = matches!(proxy.strip_suffix("_c4").unwrap_or(proxy), "relay" | "relaysingle" | "relaysingle_relay");
    let name = name.to_ascii_lowercase();
    if plain && ["fireplace", "fountain", "pump", "heater", "sprinkler", "fan"].iter().any(|w| name.contains(w)) {
        return words("relaysingle_gasfireplace_c4");
    }
    words(proxy)
}

/// The words of one kind of contact or relay, by the name of its part.
pub fn words(proxy: &str) -> Words {
    let w = |open, closed, to_open, to_close, tells| Words { open, closed, to_open, to_close, tells, alarm: false, way_in: false };
    let sees = |open, closed| w(open, closed, "", "", "open");
    let danger = |open, closed| Words { alarm: true, ..sees(open, closed) };
    let door = || Words { way_in: true, ..w("Open", "Closed", "Open", "Close", "open") };
    let name = proxy.strip_suffix("_c4").unwrap_or(proxy);
    let (family, kind) = name.split_once('_').unwrap_or((name, ""));
    match (family, kind) {
        ("contactsingle", "carbonmonoxidedetector") => danger("Carbon monoxide", "Clear"),
        ("contactsingle", "smokedetector") => danger("Smoke", "Clear"),
        ("contactsingle", "watersensor") => danger("Water", "Dry"),
        ("contactsingle", "glassbreakdetector") => danger("Broken glass", "Clear"),
        ("contactsingle", "heatdetector") => danger("Too hot", "Normal"),
        ("contactsingle", "humiditysensor") => sees("Too humid", "Normal"),
        ("contactsingle", "motionsensor") | ("motionsensor", _) => sees("Motion", "No motion"),
        ("contactsingle", "drivewaysensor") => sees("Vehicle", "No vehicle"),
        ("contactsingle", "pressuresensor") => sees("Pressure", "No pressure"),
        ("contactsingle", "irbeam") => sees("Beam broken", "Clear"),
        ("contactsingle", "doorbell") => w("Not pressed", "Pressed", "", "", "closed"),
        ("relaysingle", "door" | "garagedoor" | "electronicgate") | ("relaycontact", _) => door(),
        ("relaysingle", "doorlock") => Words { way_in: true, ..w("Locked", "Unlocked", "Lock", "Unlock", "closed") },
        ("relaysingle", "drivewayheater" | "fan" | "fountain" | "gasfireplace" | "gasfireplaceswitch" | "pump" | "radiantfloor" | "sprinklers") => w("Off", "On", "Turn off", "Turn on", "closed"),
        ("relaysingle", "motorizedlift" | "motorizedscreen") => w("Up", "Down", "Up", "Down", "closed"),
        ("relaysingle", "drapes") => w("Open", "Closed", "Open", "Close", ""),
        ("relaysingle" | "relay", _) => w("Relay open", "Relay closed", "Open Relay", "Close Relay", "closed"),
        _ => sees("Open", "Closed"),
    }
}

/// What a shade or an alarm says it can do, from its own part of the project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Able {
    /// A shade that can stand at any level.
    pub level: bool,
    /// A shade that can be stopped on its way.
    pub stop: bool,
    /// The ends of a shade's travel.
    pub ends: (i64, i64),
    /// How an alarm can be armed (`Home`, `Away`, ...).
    pub arm: Vec<String>,
    /// Arming asks for the code too.
    pub code_to_arm: bool,
    /// A thermostat that says whether it has an outside sensor (`has_outdoor_temperature`). Without one it still
    /// reports an outside temperature: 0.
    pub outdoor: Option<bool>,
    /// How many speeds a fan has, off not counted.
    pub speeds: Option<i64>,
    /// The buttons of a keypad: number and name.
    pub buttons: Vec<(i64, String)>,
    /// A keypad that tells a tap from a push.
    pub taps: bool,
}

/// The buttons in the saved state of a keypad. The state is elements, or the same as text.
fn buttons(item: &Element) -> Vec<(i64, String)> {
    let Some(s) = item.child("state") else { return Vec::new() };
    let Some(state) = s.children.first().cloned().or_else(|| Element::parse(s.text.trim()).ok()) else { return Vec::new() };
    let mut out: Vec<(i64, String)> = state
        .iter("KEYPAD_BUTTON_INFO")
        .filter_map(|b| {
            let n = b.child_text("BUTTON_ID")?.trim().parse::<i64>().ok()?;
            let name = b.child_text("NAME").map(str::trim).filter(|t| !t.is_empty());
            Some((n, name.map_or_else(|| format!("Button {}", n + 1), str::to_string)))
        })
        .collect();
    out.sort_by_key(|b| b.0);
    out.dedup_by_key(|b| b.0);
    out
}

/// Read the abilities out of one `<item>`.
pub fn able(item: &Element) -> Able {
    let caps: Vec<&Element> = item.iter("capabilities").collect();
    let get = |n: &str| caps.iter().find_map(|c| c.child_text(n)).map(str::trim).unwrap_or("");
    let yes = |n: &str| truthy(get(n));
    let num = |n: &str| get(n).parse::<f64>().ok().map(|v| v.round() as i64);
    let (a, b) = (num("level_closed").unwrap_or(0), num("level_open").unwrap_or(100));
    // Some shades close at both ends of their travel.
    let far = num("level_closed_secondary").filter(|_| yes("has_level_closed_secondary")).unwrap_or(b);
    Able {
        level: yes("level_discrete_control") || yes("can_designate_blinds_level"),
        stop: yes("can_stop") || yes("can_stop_blinds"),
        ends: (a.min(b).min(far), a.max(b).max(far)),
        arm: get("arm_states").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        code_to_arm: yes("needs_code_to_arm"),
        outdoor: Some(get("has_outdoor_temperature")).filter(|t| !t.is_empty()).map(truthy),
        speeds: num("discrete_levels").or_else(|| Some(get("speed_names").split(',').filter(|s| !s.trim().is_empty()).count() as i64 - 1)).filter(|n| *n > 0),
        buttons: buttons(item),
        taps: yes("click_support"),
    }
}

/// How long the abilities are kept: they only change with the driver.
const ABLE_TTL: Duration = Duration::from_secs(60);

/// The abilities of every shade, alarm, thermostat, fan and keypad of the project, in one read.
pub async fn abilities(ctx: &Ctx, items: &Items) -> AreaResult<Arc<HashMap<i64, Able>>> {
    let ids: Vec<i64> = items.all().iter().filter(|n| matches!(crate::model::classify(&crate::model::proxy_name(n)), Kind::Shade | Kind::Security | Kind::Thermostat | Kind::Fan | Kind::Keypad)).map(|n| n.id).collect();
    let c = ctx.clone();
    ctx.cached(&format!("navigator:able:{ids:?}"), ABLE_TTL, || async move {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let reply = c.director().await?.get_multiple_items(&ids, None).await?.check()?;
        Ok(reply.root.iter("item").filter_map(|e| Some((e.child_text("id")?.trim().parse::<i64>().ok()?, able(e)))).filter(|(i, _)| ids.contains(i)).collect())
    })
    .await
}

/// Newer shades (`blind`) name their variables in words, older ones (`blindV2`) do not.
fn new_shade(v: &VarIndex, id: i64) -> bool {
    v.has(id, "Target Level")
}

/// A device of a room that is not a light, thermostat or fan, with what it reports.
pub fn other(vars: &VarIndex, watch: &mut Watch, room: i64, node: &ItemNode, model: Option<&str>, able: Option<&Able>) -> Value {
    let id = node.id;
    let proxy = crate::model::proxy_name(node);
    let kind = match crate::model::classify(&proxy) {
        // A wireless sensor or relay has its own part, but reports the same way.
        Kind::Other if vars.has(id, "ContactState") => Kind::Sensor,
        Kind::Other if vars.has(id, "RelayState") => Kind::Relay,
        k => k,
    };
    let mut o = serde_json::Map::new();
    let mut put = |k: &str, v: Value| { o.insert(k.into(), v); };
    put("id", json!(id));
    put("name", json!(node.name));
    // The item that has the network address.
    put("driver", json!(node.parent));
    put("model", json!(model));
    put("kind", json!(kind.as_str()));
    put("proxy", json!(proxy));
    match kind {
        Kind::Shade => {
            let a = able.cloned().unwrap_or(Able { stop: true, ends: (0, 100), ..Able::default() });
            put("can", json!({ "level": a.level, "stop": a.stop, "low": a.ends.0, "high": a.ends.1 }));
        }
        Kind::Security => {
            let a = able.cloned().unwrap_or_default();
            put("can", json!({ "arm": a.arm, "code_to_arm": a.code_to_arm }));
        }
        Kind::Keypad => {
            let list = able.map(|a| a.buttons.as_slice()).unwrap_or_default();
            put("buttons", list.iter().map(|(n, name)| json!({ "id": n, "name": name })).collect());
        }
        Kind::Sensor | Kind::Relay => {
            let w = words_of(&proxy, &node.name);
            put("words", json!({ "open": w.open, "closed": w.closed, "to_open": w.to_open, "to_close": w.to_close, "tells": w.tells, "alarm": w.alarm, "way_in": w.way_in }));
        }
        _ => {}
    }
    let mut bind = |var: &str, field: &str, conv: As| { watch.bind(vars, &mut o, "other", id, room, id, var, field, conv); };
    match kind {
        Kind::Shade if new_shade(vars, id) => {
            bind("Level", "level", As::Int);
            bind("Target Level", "target", As::Int);
            bind("Opening", "opening", As::Bool);
            bind("Closing", "closing", As::Bool);
        }
        Kind::Shade => {
            bind("BlindsCurrentLevel", "level", As::Int);
        }
        Kind::Lock => {
            bind("LockStatus", "lock", As::Text);
            bind("BatteryStatus", "battery", As::Text);
            bind("LastActionDescription", "last", As::Text);
        }
        Kind::Sensor => bind("ContactState", "closed", As::Bool),
        Kind::Relay => bind("RelayState", "closed", As::Bool),
        Kind::Security => {
            for (var, field, conv) in [("PARTITION_STATE", "state", As::Text), ("ARMED_TYPE", "armed", As::Text), ("DISPLAY_TEXT", "text", As::Text), ("TROUBLE_TEXT", "trouble", As::Text), ("ALARM_TYPE", "alarm", As::Text), ("DELAY_TIME_REMAINING", "delay", As::Int), ("OPEN_ZONE_COUNT", "open_zones", As::Int), ("LAST_ARM_FAILED", "arm_failed", As::Text)] {
                bind(var, field, conv)
            }
        }
        _ => {}
    }
    Value::Object(o)
}

// ------------------------------------------------------------------ working them

/// What a shade reports.
fn shade_state(v: &VarIndex, id: i64) -> Value {
    if new_shade(v, id) {
        json!({ "id": id, "level": var_int(v, id, "Level"), "target": var_int(v, id, "Target Level"), "opening": var_bool(v, id, "Opening"), "closing": var_bool(v, id, "Closing") })
    } else {
        json!({ "id": id, "level": var_int(v, id, "BlindsCurrentLevel") })
    }
}

/// The command for a shade and what the target must then be.
fn shade_command(newer: bool, a: &Able, what: Option<&str>, level: Option<i64>, name: &str) -> AreaResult<(&'static str, String, Option<i64>)> {
    if let Some(l) = level {
        if !(a.ends.0..=a.ends.1).contains(&l) {
            return Err(AreaError::bad_request(format!("The level must be between {} and {}.", a.ends.0, a.ends.1)));
        }
        if !a.level {
            return Err(AreaError::bad_request(format!("\"{name}\" cannot stand at a level. Open or close it instead.")));
        }
        return Ok(if newer { ("SET_LEVEL_TARGET", cmd_param("LEVEL_TARGET", l, "INTEGER"), Some(l)) } else { ("BLINDS_GOTO_LEVEL", cmd_param("LEVEL", l, "INTEGER"), Some(l)) });
    }
    let preset = |n: i64| cmd_param("LEVEL_TARGET_PRESET_ID", n, "INTEGER");
    Ok(match (what, newer) {
        (Some("open"), true) => ("SET_LEVEL_TARGET", preset(1), None),
        (Some("close"), true) => ("SET_LEVEL_TARGET", preset(2), None),
        (Some("toggle"), true) => ("TOGGLE", String::new(), None),
        (Some("open"), false) => ("BLINDS_OPEN", String::new(), None),
        (Some("close"), false) => ("BLINDS_CLOSE", String::new(), None),
        (Some("toggle"), false) => ("BLINDS_TOGGLE", String::new(), None),
        (Some("stop"), _) if !a.stop => return Err(AreaError::bad_request(format!("\"{name}\" cannot be stopped on its way."))),
        (Some("stop"), true) => ("STOP", String::new(), None),
        (Some("stop"), false) => ("BLINDS_STOP", String::new(), None),
        (Some(x), _) => return Err(AreaError::bad_request(format!("\"{x}\" is not a move. Use open, close, stop or toggle."))),
        (None, _) => return Err(AreaError::bad_request("Say what to do: move (open, close, stop or toggle) or level (0 to 100).")),
    })
}

/// Whether what a shade reports now shows that it does what it was told.
fn shade_moves(before: &VarIndex, v: &VarIndex, id: i64, what: Option<&str>, target: Option<i64>, ends: (i64, i64)) -> bool {
    let (level, was) = if new_shade(v, id) { (var_int(v, id, "Level"), var_int(before, id, "Level")) } else { (var_int(v, id, "BlindsCurrentLevel"), var_int(before, id, "BlindsCurrentLevel")) };
    let aims = var_int(v, id, "Target Level");
    let moving = var_bool(v, id, "Opening") == Some(true) || var_bool(v, id, "Closing") == Some(true);
    match (what, target) {
        (_, Some(t)) => aims == Some(t) || level == Some(t),
        (Some("stop"), _) => !moving,
        (Some("open"), _) => var_bool(v, id, "Opening") == Some(true) || level == Some(ends.1),
        (Some("close"), _) => var_bool(v, id, "Closing") == Some(true) || level == Some(ends.0),
        _ => moving || level != was,
    }
}

const SLOW_SHADE: &str = "Sent. This shade says where it is only when it has arrived.";

/// Move one shade.
pub async fn shade(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let (what, level) = (args.opt_str("move")?, args.opt_i64("level")?);
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Shade, "a shade")?;
    let a = abilities(ctx, &items).await?.get(&id).cloned().unwrap_or(Able { level: true, stop: true, ends: (0, 100), ..Able::default() });
    let before = device_vars(ctx, id).await?;
    let (command, params, target) = shade_command(new_shade(&before, id), &a, what, level, &name)?;
    send(ctx, id, command, &params).await?;
    let (vars, ok) = wait_for(ctx, id, |v| shade_moves(&before, v, id, what, target, a.ends)).await?;
    // A newer shade shows at once where it is going. One that does not has not taken the command.
    if !ok && new_shade(&vars, id) {
        return Err(not_confirmed(&format!("\"{name}\" does not show that it moves"), json!({ "sent": command, "state": shade_state(&vars, id) })));
    }
    Ok(soft_result(command, ok, shade_state(&vars, id), SLOW_SHADE))
}

/// Open, close or stop every shade of a room.
pub async fn shades_all(ctx: &Ctx, room: i64, what: &str) -> AreaResult {
    let items = ctx.items().await?;
    let project = crate::model::Project::new(&items.tree);
    let node = crate::need_room(&project, room)?;
    let shades: Vec<(i64, String)> = node.walk().into_iter().filter(|n| n.item_type == c4_ctx::c4_core::item_type::PROXY && project.kind(n.id) == Kind::Shade).map(|n| (n.id, n.name.clone())).collect();
    if shades.is_empty() {
        return Err(AreaError::conflict(format!("\"{}\" has no shades.", node.name)));
    }
    let able = abilities(ctx, &items).await?;
    let mut before = HashMap::new();
    let mut left_out = Vec::new();
    for (id, name) in &shades {
        let a = able.get(id).cloned().unwrap_or(Able { stop: true, ends: (0, 100), ..Able::default() });
        let v = device_vars(ctx, *id).await?;
        // One that cannot be stopped is no reason to leave the others running.
        match shade_command(new_shade(&v, *id), &a, Some(what), None, name) {
            Ok((command, params, _)) => { send(ctx, *id, command, &params).await?; before.insert(*id, (v, a)); }
            Err(e) if what == "stop" => { let _ = e; left_out.push(name.clone()) }
            Err(e) => return Err(e),
        }
    }
    tokio::time::sleep(Duration::from_millis(700)).await;
    let (mut states, mut unconfirmed) = (Vec::new(), Vec::new());
    for (id, name) in &shades {
        let Some((was, a)) = before.get(id) else { continue };
        let v = device_vars(ctx, *id).await?;
        // The older kind says nothing until it has arrived: that is no fault.
        if new_shade(&v, *id) && !shade_moves(was, &v, *id, Some(what), None, a.ends) { unconfirmed.push(name.clone()) }
        states.push(shade_state(&v, *id));
    }
    ctx.invalidate("navigator:vars");
    Ok(json!({ "sent": what, "room": room, "count": before.len(), "confirmed": before.len() - unconfirmed.len(), "unconfirmed": unconfirmed, "cannot_stop": left_out, "states": states }))
}

fn lock_state(v: &VarIndex, id: i64) -> Value {
    json!({ "id": id, "lock": var_text(v, id, "LockStatus"), "battery": var_text(v, id, "BatteryStatus"), "last": var_text(v, id, "LastActionDescription") })
}

/// Lock or unlock a door lock. Only its own report counts: a door is never called locked because it was told to.
pub async fn lock(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let on = args.bool("locked")?;
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Lock, "a door lock")?;
    let (command, want) = if on { ("LOCK", "locked") } else { ("UNLOCK", "unlocked") };
    send(ctx, id, command, "").await?;
    let is = |v: &VarIndex| var_text(v, id, "LockStatus").is_some_and(|s| s.eq_ignore_ascii_case(want));
    let (mut vars, mut ok) = wait_for(ctx, id, is).await?;
    // The bolt has to move, and a battery lock listens only now and then.
    if !ok { (vars, ok) = wait_for(ctx, id, is).await?; }
    if !ok {
        return Err(not_confirmed(&format!("\"{name}\" did not report that it is {want}. Do not count on it"), json!({ "sent": command, "state": lock_state(&vars, id) })));
    }
    Ok(json!({ "sent": command, "confirmed": true, "state": lock_state(&vars, id) }))
}

/// Open, close or toggle a relay: a door, a gate, a fireplace, a screen.
pub async fn relay(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let what = args.str("move")?;
    let items = ctx.items().await?;
    let project = crate::model::Project::new(&items.tree);
    let node = project.item(id).ok_or_else(|| AreaError::not_found(format!("There is no device {id}.")))?;
    let before = device_vars(ctx, id).await?;
    let Some(was) = var_bool(&before, id, "RelayState") else { return Err(AreaError::bad_request(format!("\"{}\" is not a relay.", node.name))) };
    let (command, want) = match what {
        "open" => ("OPEN", false),
        "close" => ("CLOSE", true),
        "toggle" => ("TOGGLE", !was),
        x => return Err(AreaError::bad_request(format!("\"{x}\" is not a move. Use open, close or toggle."))),
    };
    let proxy = crate::model::proxy_name(node);
    let w = words_of(&proxy, &node.name);
    send(ctx, id, command, "").await?;
    let state = |v: &VarIndex| { let closed = var_bool(v, id, "RelayState"); json!({ "id": id, "closed": closed, "is": closed.map(|c| if c { w.closed } else { w.open }) }) };
    let (vars, ok) = wait_for(ctx, id, |v| var_bool(v, id, "RelayState") == Some(want)).await?;
    let word = if want { w.closed } else { w.open }.to_lowercase();
    if !ok && !proxy.starts_with("relaycontact") {
        return Err(not_confirmed(&format!("\"{}\" did not report that it is {word}", node.name), json!({ "sent": command, "state": state(&vars) })));
    }
    // A door with a sensor says "closed" when it is down, and that takes its time.
    Ok(soft_result(command, ok, state(&vars), &format!("Sent. Its sensor does not say \"{word}\" yet: a door needs its time, and it shows here as soon as it does.")))
}

/// Press one button of a keypad the way a finger does: push, let go, and the tap that makes of the two.
pub async fn keypad(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, button) = (args.i64("id")?, args.i64("button")?);
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Keypad, "a keypad")?;
    // Read now: a button may have been taken off, and pressing one that is not there is not safe to try.
    let reply = ctx.director().await?.get_multiple_items(&[id], None).await?.check()?;
    let a = reply.root.iter("item").find(|e| e.child_text("id").is_some_and(|t| t.trim() == id.to_string())).map(able).unwrap_or_default();
    let Some((_, label)) = a.buttons.iter().find(|b| b.0 == button) else {
        return Err(AreaError::not_found(format!("\"{name}\" has no button {button}.")));
    };
    for action in taps(a.taps) {
        send(ctx, id, "KEYPAD_BUTTON_ACTION", &format!("{}{}", cmd_param("BUTTON_ID", button, "INTEGER"), cmd_param("ACTION", action, "INTEGER"))).await?;
    }
    Ok(json!({ "sent": "KEYPAD_BUTTON_ACTION", "confirmed": Value::Null, "button": label, "note": format!("\"{label}\" pressed. What it does is in the programming and the connections of the keypad.") }))
}

/// The actions of one press: 1 push, 0 release, 2 single tap.
fn taps(knows_taps: bool) -> &'static [i64] {
    if knows_taps { &[1, 0, 2] } else { &[1, 0] }
}

fn alarm_state(v: &VarIndex, id: i64) -> Value {
    json!({
        "id": id, "state": var_text(v, id, "PARTITION_STATE"), "armed": var_text(v, id, "ARMED_TYPE"), "text": var_text(v, id, "DISPLAY_TEXT"), "trouble": var_text(v, id, "TROUBLE_TEXT"),
        "delay": var_int(v, id, "DELAY_TIME_REMAINING"), "open_zones": var_int(v, id, "OPEN_ZONE_COUNT"), "alarm": var_text(v, id, "ALARM_TYPE"),
    })
}

/// Where a camera is and who signs in to it. Its address is a setting of the camera itself, not a connection.
pub async fn camera(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let (name, state) = camera_state(ctx, id).await?;
    let c = CameraSet::of(state.as_ref());
    Ok(json!({ "id": id, "name": name, "address": c.address, "has_sign_in": c.sign_in, "user": c.user }))
}
async fn camera_state(ctx: &Ctx, id: i64) -> AreaResult<(String, Option<Element>)> {
    let name = need_kind(&*ctx.items().await?, id, Kind::Camera, "a camera")?;
    let r = ctx.director().await?.get_item(id).await?.check()?;
    Ok((name, r.root.child("item").and_then(|i| i.child_text("state")).and_then(|t| Element::parse(t.trim()).ok())))
}
/// What the project has set for a camera. The password is only taken out to sign in with.
#[derive(Debug, Default, PartialEq)]
struct CameraSet { address: String, sign_in: bool, user: String }
impl CameraSet {
    fn of(state: Option<&Element>) -> CameraSet {
        let text = |k: &str| state.and_then(|s| s.child_text(k)).unwrap_or("").trim().to_string();
        let sign_in = truthy(&text("authentication_required"));
        CameraSet { address: text("address"), sign_in, user: if sign_in { text("username") } else { String::new() } }
    }
}
/// The password of a camera stands in the project as base64 and nothing more.
fn camera_password(state: Option<&Element>) -> Option<String> {
    let t = state?.child_text("password")?.trim();
    base64::engine::general_purpose::STANDARD.decode(t).ok().and_then(|b| String::from_utf8(b).ok()).filter(|p| !p.is_empty())
}
/// `camera_sign_in`: this computer signs in to the camera as the project does. The password goes from the project to the
/// camera and is in no answer, no screen and no log.
pub async fn camera_sign_in(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let (name, state) = camera_state(ctx, id).await?;
    let c = CameraSet::of(state.as_ref());
    if c.address.is_empty() {
        return Err(AreaError::conflict(format!("\"{name}\" has no address in the project yet.")));
    }
    let password = camera_password(state.as_ref()).filter(|_| c.sign_in && !c.user.is_empty());
    let Some(password) = password else {
        return Err(AreaError::conflict(format!("The project has no user name and password for \"{name}\".")));
    };
    let sent = json!({ "address": c.address, "user": c.user, "password": password, "remember": false });
    match c4_area_net::dispatch("camera_sign_in", sent, ctx).await {
        Ok(_) => Ok(json!({ "id": id, "signed_in": true, "user": c.user })),
        // Which of the two is wrong matters: the touch screens use the same one.
        Err(e) if e.code == "sign_in_refused" => Err(AreaError::new(e.status, e.code, format!("The camera does not accept the user name and password the project has (user {}). Touch screens get no picture with it either. Correct it in the project, or sign in here with another one.", c.user))),
        Err(e) => Err(e),
    }
}

/// Arm or disarm an alarm partition. The code is sent and forgotten: it is in no log and in no answer.
pub async fn alarm(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let (arm, disarm) = (args.opt_str("arm")?, args.opt_bool("disarm")?.unwrap_or(false));
    let code = args.opt_str("user_code")?.unwrap_or("").trim().to_string();
    let bypass = args.opt_bool("bypass")?.unwrap_or(false);
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Security, "an alarm")?;
    let before = device_vars(ctx, id).await?;
    if !before.has(id, "PARTITION_STATE") {
        return Err(AreaError::bad_request(format!("\"{name}\" is the alarm panel. Arm and disarm one of its partitions.")));
    }
    let text = |k: &str, v: &str| cmd_param(k, v, "STRING");
    let state = |v: &VarIndex| var_text(v, id, "PARTITION_STATE").unwrap_or_default().to_uppercase();
    let (command, params) = match (arm, disarm) {
        (Some(_), true) | (None, false) => return Err(AreaError::bad_request("Say what to do: arm (one of its ways, for example Away) or disarm: true.")),
        (Some(kind), _) => {
            let a = abilities(ctx, &items).await?.get(&id).cloned().unwrap_or_default();
            let Some(kind) = a.arm.iter().find(|k| k.eq_ignore_ascii_case(kind.trim())) else {
                return Err(AreaError::bad_request(if a.arm.is_empty() { format!("\"{name}\" does not say how it can be armed.") } else { format!("\"{name}\" can be armed to: {}.", a.arm.join(", ")) }));
            };
            if a.code_to_arm && code.is_empty() { return Err(AreaError::bad_request("This alarm asks for the code when it is armed.")) }
            ("PARTITION_ARM", format!("{}{}{}{}", text("ArmType", kind), text("UserCode", &code), text("InterfaceID", "Composer"), text("Bypass", if bypass { "true" } else { "false" })))
        }
        (None, true) => {
            if code.is_empty() { return Err(AreaError::bad_request("Disarming asks for the code.")) }
            ("PARTITION_DISARM", format!("{}{}", text("UserCode", &code), text("InterfaceID", "Composer")))
        }
    };
    send(ctx, id, command, &params).await?;
    let (mut vars, mut ok) = (before, false);
    // Panels answer over a slow line: look for up to six seconds.
    for _ in 0..2 {
        (vars, ok) = wait_for(ctx, id, |v| { let s = state(v); if disarm { s.starts_with("DISARMED") } else { s.starts_with("ARMED") || s == "EXIT_DELAY" } }).await?;
        if ok { break }
    }
    if !ok {
        let open = var_int(&vars, id, "OPEN_ZONE_COUNT").unwrap_or(0);
        let why = if disarm { "Check the code.".to_string() } else if open > 0 { format!("{open} {} open.", if open == 1 { "zone is" } else { "zones are" }) } else { "Look at the panel.".to_string() };
        // A code that is not taken is the panel's answer (409), not something that broke.
        return Err(AreaError::new(409, "not_confirmed", format!("\"{name}\" is not {}. {why}", if disarm { "disarmed" } else { "armed" })).with_detail(json!({ "sent": command, "state": alarm_state(&vars, id) })));
    }
    Ok(json!({ "sent": command, "confirmed": true, "state": alarm_state(&vars, id) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use c4_ctx::c4_core::decode::{self, Variable};

    fn vars(list: &[(i64, &str, &str)]) -> VarIndex {
        VarIndex::new(&list.iter().enumerate().map(|(n, (d, name, value))| Variable { device_id: *d, variable_id: n as i64 + 1000, name: name.to_string(), value: value.to_string(), ..Default::default() }).collect::<Vec<_>>())
    }

    #[test]
    fn the_words_follow_the_files_of_the_parts() {
        // From the sentences of the files: 0 is open, 1 is closed.
        for (p, open, closed) in [("relaysingle_gasfireplace_c4", "Off", "On"), ("relaysingle_doorlock_c4", "Locked", "Unlocked"), ("relaysingle_motorizedscreen_c4", "Up", "Down"), ("relaycontact_garagedoor_c4", "Open", "Closed"), ("contactsingle_motionsensor", "Motion", "No motion"), ("contactsingle_motionsensor_c4", "Motion", "No motion"), ("contactsingle_doorbell_c4", "Not pressed", "Pressed"), ("contactsingle_smokedetector_c4", "Smoke", "Clear"), ("contactsingle_windowcontactsensor_c4", "Open", "Closed"), ("control4_wirelesscontact", "Open", "Closed")] {
            let w = words(p);
            assert_eq!((w.open, w.closed), (open, closed), "{p}");
        }
        // A plain relay is a switch when its name says what it switches; a part that knows better is left alone.
        assert_eq!((words_of("relay", "Fireplace").open, words_of("relay", "Fireplace").closed, words_of("relay", "Fireplace").to_close), ("Off", "On", "Turn on"));
        assert_eq!(words_of("relaysingle_relay_c4", "Patio Fountain").closed, "On");
        assert_eq!((words_of("relay", "Gate Relay").closed, words_of("relay", "Gate Relay").to_close), ("Relay closed", "Close Relay"));
        assert_eq!(words_of("relaysingle_doorlock_c4", "Pump Room Door").closed, "Unlocked");
        assert!(words("relaycontact_garagedoor_c4").way_in && words("relaysingle_doorlock_c4").way_in && !words("relaysingle_gasfireplace_c4").way_in);
        assert!(words("contactsingle_watersensor_c4").alarm && !words("contactsingle_motionsensor_c4").alarm);
        assert!(words("contactsingle_doorcontactsensor_c4").to_open.is_empty());
    }

    #[test]
    fn a_shade_gets_the_command_its_part_knows() {
        let a = Able { level: true, stop: true, ends: (0, 99), ..Default::default() };
        let cmd = |newer, a: &Able, what, level| shade_command(newer, a, what, level, "Shades").map(|c| (c.0, c.1.contains("INTEGER"), c.2));
        assert_eq!(cmd(true, &a, Some("open"), None).unwrap(), ("SET_LEVEL_TARGET", true, None));
        assert_eq!(cmd(true, &a, None, Some(40)).unwrap(), ("SET_LEVEL_TARGET", true, Some(40)));
        assert_eq!(cmd(false, &a, None, Some(40)).unwrap(), ("BLINDS_GOTO_LEVEL", true, Some(40)));
        assert_eq!(cmd(false, &a, Some("stop"), None).unwrap().0, "BLINDS_STOP");
        // A shade whose highest level is 99 does nothing at 100 and says nothing about it.
        assert!(cmd(true, &a, None, Some(100)).unwrap_err().message.contains("between 0 and 99"));
        assert!(cmd(true, &Able { ends: (0, 100), ..Default::default() }, None, Some(10)).unwrap_err().message.contains("cannot stand at a level"));
        assert!(cmd(true, &Able { ends: (0, 100), ..Default::default() }, Some("stop"), None).is_err());
        assert!(cmd(true, &a, Some("wave"), None).is_err() && cmd(true, &a, None, None).is_err());
    }

    #[test]
    fn a_shade_on_its_way_counts_as_working() {
        let still = vars(&[(1, "Level", "0"), (1, "Target Level", "0"), (1, "Opening", "0"), (1, "Closing", "0")]);
        let going = vars(&[(1, "Level", "0"), (1, "Target Level", "100"), (1, "Opening", "1"), (1, "Closing", "0")]);
        assert!(!shade_moves(&still, &still, 1, Some("open"), None, (0, 100)) && shade_moves(&still, &going, 1, Some("open"), None, (0, 100)));
        // Closed already: told to close, it stays, and that is right.
        assert!(shade_moves(&still, &still, 1, Some("close"), None, (0, 100)));
        assert!(shade_moves(&still, &going, 1, None, Some(100), (0, 100)) && !shade_moves(&still, &still, 1, None, Some(100), (0, 100)));
        assert!(!shade_moves(&still, &going, 1, Some("stop"), None, (0, 100)) && shade_moves(&going, &still, 1, Some("stop"), None, (0, 100)));
        let old = |l: &str| vars(&[(1, "BlindsCurrentLevel", l)]);
        assert!(!shade_moves(&old("0"), &old("0"), 1, Some("open"), None, (0, 100)) && shade_moves(&old("0"), &old("100"), 1, Some("open"), None, (0, 100)));
    }

    #[test]
    fn abilities_come_from_the_part_itself() {
        let e = Element::parse("<item><id>5</id><itemdata><devicedata><capabilities><can_stop>True</can_stop><level_discrete_control>True</level_discrete_control><level_open>50</level_open><level_closed>0</level_closed><has_level_closed_secondary>True</has_level_closed_secondary><level_closed_secondary>100</level_closed_secondary></capabilities></devicedata></itemdata></item>").unwrap();
        assert_eq!(able(&e), Able { level: true, stop: true, ends: (0, 100), arm: vec![], code_to_arm: false, outdoor: None, speeds: None, buttons: vec![], taps: false });
        let k = Element::parse("<item><capabilities><click_support>True</click_support></capabilities><state>&lt;State&gt;&lt;KEYPAD_BUTTON_INFO&gt;&lt;BUTTON_ID&gt;2&lt;/BUTTON_ID&gt;&lt;NAME/&gt;&lt;/KEYPAD_BUTTON_INFO&gt;&lt;KEYPAD_BUTTON_INFO&gt;&lt;BUTTON_ID&gt;0&lt;/BUTTON_ID&gt;&lt;NAME&gt;Welcome&lt;/NAME&gt;&lt;/KEYPAD_BUTTON_INFO&gt;&lt;/State&gt;</state></item>").unwrap();
        assert_eq!(able(&k).buttons, [(0, "Welcome".to_string()), (2, "Button 3".to_string())], "a button without a name goes by its place");
        assert_eq!((taps(able(&k).taps), taps(false)), (&[1, 0, 2][..], &[1, 0][..]));
        let fan = |x: &str| able(&Element::parse(&format!("<item><capabilities>{x}</capabilities></item>")).unwrap()).speeds;
        assert_eq!(fan("<discrete_levels>4</discrete_levels>"), Some(4));
        assert_eq!(fan("<speed_names>Off,Low,Medium,High</speed_names>"), Some(3), "off is a name, not a speed");
        assert_eq!(fan("<can_reverse>True</can_reverse>"), None);
        // A thermostat says whether it has an outside sensor; one that says nothing is not called blind.
        let t = Element::parse("<item><id>9</id><capabilities><has_outdoor_temperature>False</has_outdoor_temperature></capabilities></item>").unwrap();
        assert_eq!(able(&t).outdoor, Some(false));
        let e = Element::parse("<item><id>5</id><devicedata><capabilities><arm_states>Home, Away,</arm_states><needs_code_to_arm>True</needs_code_to_arm></capabilities></devicedata></item>").unwrap();
        assert_eq!((able(&e).arm, able(&e).code_to_arm), (vec!["Home".to_string(), "Away".to_string()], true));
    }

    #[test]
    fn a_room_tells_what_its_doors_and_sensors_say() {
        let root = Element::parse(r#"<items><item><id>1</id><name>House</name><type>1</type><subitems><item><id>8</id><name>Entry</name><type>8</type><subitems>
            <item><id>10</id><name>Front Door</name><type>6</type><subitems><item><id>11</id><name>Front Door</name><type>7</type><itemdata><config_data_file>lock.c4i</config_data_file></itemdata></item></subitems></item>
            <item><id>12</id><name>Garage</name><type>6</type><subitems><item><id>13</id><name>Garage Door</name><type>7</type><itemdata><config_data_file>relaycontact_garagedoor_c4.c4i</config_data_file></itemdata></item></subitems></item>
            <item><id>14</id><name>Cellar</name><type>6</type><subitems><item><id>15</id><name>Cellar Window</name><type>7</type><itemdata><config_data_file>control4_wirelesscontact.c4i</config_data_file></itemdata></item></subitems></item>
            </subitems></item></subitems></item></items>"#).unwrap();
        let tree = decode::item_tree(&root);
        let v = [(11, "LockStatus", "locked"), (11, "BatteryStatus", "normal"), (13, "RelayState", "0"), (15, "ContactState", "1")].iter().enumerate().map(|(n, (d, name, value))| Variable { device_id: *d, variable_id: n as i64 + 1000, name: name.to_string(), value: value.to_string(), ..Default::default() }).collect::<Vec<_>>();
        let m = crate::model::build(&tree, &v, |_| None, |_| None);
        let o = m["rooms"][0]["others"].as_array().unwrap();
        assert_eq!((o[0]["kind"].as_str(), o[0]["lock"].as_str(), o[0]["battery"].as_str()), (Some("lock"), Some("locked"), Some("normal")));
        assert_eq!((o[1]["kind"].as_str(), o[1]["closed"].as_bool(), o[1]["words"]["to_close"].as_str()), (Some("relay"), Some(false), Some("Close")));
        // A wireless part nobody has a name for, but it reports like a contact.
        assert_eq!((o[2]["kind"].as_str(), o[2]["closed"].as_bool()), (Some("sensor"), Some(true)));
        assert_eq!(m["watch"]["13:1002"]["field"], "closed");
        assert_eq!(m["watch"]["13:1002"]["group"], "other");
    }
}

#[cfg(test)]
mod camera_tests {
    use super::*;
    #[test]
    fn a_camera_tells_its_address_and_never_its_password() {
        let e = Element::parse("<state><address>camera.example</address><authentication_required>True</authentication_required><username>u</username><password>c2VjcmV0</password></state>").unwrap();
        let c = CameraSet::of(Some(&e));
        assert_eq!(c, CameraSet { address: "camera.example".into(), sign_in: true, user: "u".into() });
        assert!(!format!("{c:?}").contains("secret"));
        assert_eq!(CameraSet::of(None), CameraSet::default());
        // Only to sign in with is it read.
        assert_eq!(camera_password(Some(&e)).as_deref(), Some("secret"));
        // Switched off in the project: then nobody signs in, whatever name still stands there.
        let off = Element::parse("<state><address>camera.example</address><authentication_required>False</authentication_required><username>u</username><password></password></state>").unwrap();
        assert_eq!((CameraSet::of(Some(&off)).user.as_str(), camera_password(Some(&off))), ("", None));
    }
}
