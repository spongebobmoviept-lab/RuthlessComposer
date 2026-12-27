//! Area `navigator`: the end-user side. Rooms with their lights, climate, fans, what the
//! room watches and listens to, volume, and an on-screen remote.
//!
//! Reads come from the project tree and the variables (see [`model`]). Writes are driver
//! commands sent with `SendToDevice`, to a device (a light, a thermostat) or to the room
//! (source selection, volume, remote keys). After every write whose result the Director
//! reports in a variable, the variable is read back; a write that is not confirmed in time
//! answers `not_confirmed`, never "ok".
//!
//! Where each command shape comes from:
//!
//! | Command | Sent to | Params | Source |
//! |---|---|---|---|
//! | `ON`, `OFF` | light | none | `engine/composer_web.py` |
//! | `SET_LEVEL` | light | `LEVEL` | `engine/composer_web.py` |
//! | `RAMP_TO_LEVEL` | light | `LEVEL`, `TIME` (ms) | Control4's light programming table; saved lab programming |
//! | `SET_COLOR_TARGET` | light | `LIGHT_COLOR_TARGET_X`, `_Y`, or `_COLOR_CORRELATED_TEMPERATURE`; `_MODE` (0 colour, 1 white), `_RATE` (ms) | tried on OS 4.3.0; x and y with mode 1 come back as mode 0, so a white is always sent in Kelvin |
//! | `SET_MODE_HVAC`, `SET_MODE_FAN`, `SET_MODE_HOLD` | thermostat | `MODE` | `engine/composer_web.py` header, `coverage/device-commands.json` |
//! | `INC_/DEC_SETPOINT_HEAT/COOL` | thermostat | none | Control4's thermostat programming table |
//! | `SET_SETPOINT_HEAT/COOL/SINGLE` | thermostat | `FAHRENHEIT` or `CELSIUS` | Control4's thermostat programming table (param named after the scale) |
//! | `ON`, `OFF`, `CYCLE_SPEED_UP/DOWN` | fan | none | `coverage/device-commands.json` (fan). The cycle starts over at both ends (seen on 4.3.0) |
//! | `SET_SPEED` | fan | `SPEED` (STRING) | the fan's programming line; 0 is off, read back on 4.3.0 in `CURRENT_SPEED` |
//! | `SELECT_VIDEO_DEVICE` | room | `deviceid` | `engine/composer_web.py` |
//! | `SELECT_AUDIO_DEVICE` | room | `deviceid` | Control4's room programming table (same shape as video) |
//! | `SELECT_AUDIO_MEDIA`, `SELECT_VIDEO_MEDIA` | room | `deselect` 1, `mediaid`, `type` | Composer's own programming line "Select Media"; read back on a sealed 4.3.0 in `CURRENT MEDIA INFO`, see [`room`] |
//! | `ROOM_OFF` | room | none | Control4's room programming table, `device-commands.json` |
//! | `SET_VOLUME_LEVEL` | room | `LEVEL` | Control4's room programming table (only offered when the room has `HAS_DISCRETE_VOLUME`) |
//! | `MUTE_ON`, `MUTE_OFF`, `MUTE_TOGGLE`, `PULSE_VOL_UP/DOWN`, remote keys | room | none | see [`keys`] |
//! | `SET_..._DEVICE_ORDER`, `SET_LIGHT_SCENE_ORDER` | room | `DEVICE_DATA_XML` | `engine/device_setup.py`, see [`menus`] |
//! | `GET_VIDEO_DEVICES`, `GET_AUDIO_DEVICES` | room | none | seen on the wire from Composer; reply `<sources><source><id/><type/>` read on the lab |
//!
//! "Control4's ... programming table" is the list of commands the Director 3.4.2 software
//! itself offers for that kind of device. A name from there is not a guess, but its effect
//! is only called proven here when a read-back showed it.

mod favorites;
mod halo;
mod home;
mod keys;
mod menus;
mod model;
mod room;

pub use menus::{look_by, Look};

use c4_ctx::c4_core::decode::{self, Variable};
use c4_ctx::c4_core::{cmd_param, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, OpInfo, Value};
use model::{truthy, Kind, Project, VarIndex};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The area key: `POST /api/navigator/<op>`.
pub const KEY: &str = "navigator";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read(
        "rooms",
        "Every room with its lights, thermostats, fans, shades, locks, doors, relays, sensors, alarm, other devices and live state (what is selected, volume, mute), plus the table that maps variable events to fields",
    ),
    OpInfo::read(
        "sources",
        "What one room can watch and listen to, asked from the Director, in the order of the room's Watch and Listen menus",
    )
    .args("{ room: number }"),
    OpInfo::read(
        "settings",
        "The Navigator settings of one room: hidden flags and, per menu, which devices are shown and in which order. Changes nothing: a menu with unmade: true has no saved order yet (menu_make makes it)",
    )
    .args("{ room: number }"),
    OpInfo::read("keys", "The keys of the on-screen remote with their commands and how sure each one is"),
    OpInfo::read("halos", "Every Halo remote of the project with its room and its three buttons: the name on the button, and the key (of the keys op) it sends to the room; key null: it sends nothing to the room"),
    OpInfo::write(
        "light",
        "Turn a light on or off, or set its level (0 to 100, optionally ramped over ramp_ms). Confirmed by reading the light's state back",
    )
    .args("{ id: number, on?: boolean, level?: number, ramp_ms?: number }"),
    OpInfo::read("camera", "The address of a camera (address is empty when it has none yet), has_sign_in, and the user name the project signs in with. The password is never in the answer").args("{ id: number }"),
    OpInfo::read("camera_sign_in", "Sign in to a camera on this computer with the user name and password the project has for it, as its touch screens do. Tried once. The password is never in the answer; nothing is changed in the project")
        .args("{ id: number }"),
    OpInfo::read("favorites", "What the app and the touch screens show first in one room, asked from the Identity agent for one user (without user: the one all screens share). known: false when the controller answered in a form that is not known. Empty: nobody picked anything there, so the screens show their standard icons")
        .args("{ room: number, user?: string }"),
    OpInfo::read("light_colors", "What colors a light can show: colors (any color), whites ([lowest, highest] in Kelvin, or null)").args("{ id: number }"),
    OpInfo::write("light_color", "Give a light a color (CIE x and y) or a white (kelvin). It does not turn the light on. Confirmed by reading the light's color back")
        .args("{ id: number, x?: number, y?: number, kelvin?: number }"),
    OpInfo::write(
        "lights_all",
        "Turn every light of a room on or off, one after the other, and say how many were confirmed",
    )
    .args("{ room: number, on: boolean }"),
    OpInfo::write(
        "climate",
        "Change one thing on a thermostat: hvac_mode, fan_mode or hold_mode (a name from its list), a setpoint (heat_setpoint, cool_setpoint, single_setpoint), or nudge (heat_up, heat_down, cool_up, cool_down). Confirmed by read-back. undo in the answer gives back what it was",
    )
    .args("{ id: number, hvac_mode?: string, fan_mode?: string, hold_mode?: string, heat_setpoint?: number, cool_setpoint?: number, single_setpoint?: number, nudge?: string }"),
    OpInfo::write("fan", "Turn a fan on or off, give it a speed (1 is the lowest, 0 is off), or step its speed up or down; a step stops at the highest and the lowest speed. Confirmed by read-back. undo in the answer gives back the speed it had")
        .args("{ id: number, on?: boolean, speed?: number, step?: 'up' | 'down' }"),
    OpInfo::write(
        "shade",
        "Move a shade or blind: open, close, stop, toggle, or to a level. A newer shade is confirmed when it reports where it is going; an older one says where it is only on arrival",
    )
    .args("{ id: number, move?: 'open' | 'close' | 'stop' | 'toggle', level?: number }"),
    OpInfo::write("shades_all", "Open, close or stop every shade of a room, and say how many were confirmed")
        .args("{ room: number, move: 'open' | 'close' | 'stop' }"),
    OpInfo::write("lock", "Lock or unlock a door lock. Answers only when the lock itself reports it, never because it was told to")
        .args("{ id: number, locked: boolean }"),
    OpInfo::write(
        "relay",
        "Work a relay: a garage door, a gate, a fireplace, a screen, a fountain. What open and closed mean for it is in words of the rooms op (for a gas fireplace closed is on). A door with a sensor reports closed when it is down",
    )
    .args("{ id: number, move: 'open' | 'close' | 'toggle' }"),
    OpInfo::write(
        "alarm",
        "Arm an alarm partition (arm: one of can.arm of the rooms op, for example Away) or disarm it (disarm: true). The code is sent and kept nowhere. bypass: true arms with zones open",
    )
    .args("{ id: number, arm?: string, disarm?: boolean, user_code?: string, bypass?: boolean }"),
    OpInfo::write("keypad", "Press one button of a keypad (buttons in the rooms op), as a finger does: push, release, tap. What it starts is in the programming, so it is not read back and has no undo")
        .args("{ id: number, button: number }"),
    OpInfo::write(
        "select",
        "Make a room watch or listen to a device (it must be in the room's sources). Confirmed when the room reports it as selected. undo in the answer puts the room back to what it watched and listened to",
    )
    .args("{ room: number, device: number, kind?: 'watch' | 'listen' }"),
    OpInfo::write(
        "room_off",
        "Turn off everything a room is watching or listening to. Confirmed when the room reports nothing selected. undo in the answer starts it again",
    )
    .args("{ room: number }"),
    OpInfo::write(
        "play",
        "Play one channel, station, album, movie or playlist in a room, by its number (media/library lists what a room can play). Confirmed when the room reports it. undo in the answer puts the room back",
    )
    .args("{ room: number, kind: 'channel' | 'station' | 'album' | 'movie' | 'playlist', id: number }"),
    OpInfo::write(
        "restore",
        "Put a room back to what it watched and what it listened to (device numbers, 0 for nothing), and to the channel or station that was on. A picture that was not on before goes off: the room is turned off for that, and what it listened to is started again. Read back",
    )
    .args("{ room: number, watch: number, listen: number, media?: { kind: string, id: number } }"),
    OpInfo::write(
        "volume",
        "Room volume: level (0 to 100, only when the room's volume device takes a level) or step ('up' / 'down'). Says whether the room reported the change",
    )
    .args("{ room: number, level?: number, step?: 'up' | 'down' }"),
    OpInfo::write("mute", "Room mute: on true or false, or leave on out to toggle. Says whether the room reported the change")
        .args("{ room: number, on?: boolean }"),
    OpInfo::write(
        "key",
        "Press a key of the on-screen remote in a room (ids from the keys op). action is pulse (default), start or stop; a started key is stopped by itself after 8 seconds. Volume and mute are read back unless check is false (for fast presses in a row). keys in place of key: several presses, sent one right after the other in this order; sent says how many went",
    )
    .args("{ room: number, key?: string, keys?: [string], action?: 'pulse' | 'start' | 'stop', check?: boolean }"),
    OpInfo::write(
        "menu_set",
        "Set which devices a room's menu shows the homeowner, and in which order (menu keys and ids from the settings op). Named devices come in the order given; what is not named keeps its place. hidden_order: the hidden ones take the order given too. Read back from the room",
    )
    .args("{ room: number, menu: string, devices: [{ id: number, hidden?: boolean }], hidden_order?: boolean }"),
    OpInfo::write(
        "menu_make",
        "Let a room make a menu it has not made yet (unmade: true in the settings op): the controller saves its first order in the project. Touch screens and Composer do the same the first time they open it",
    )
    .args("{ room: number, menu: string }"),
    OpInfo::write(
        "menu_apply",
        "Give other rooms the same menus as this one: visibility and order of the devices both rooms know. Overwrites the order set in those rooms. Read back per room",
    )
    .args("{ from: number, to: [number], menus?: [string] }"),
];

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let args = Args::new(args);
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "rooms" => rooms(ctx).await,
        "sources" => sources(ctx, args.i64("room")?).await,
        "settings" => settings(ctx, args.i64("room")?).await,
        "keys" => Ok(keys::catalog()),
        "halos" => halo::halos(ctx).await,
        "light" => light(ctx, &args).await,
        "light_colors" => light_colors(ctx, args.i64("id")?).await.map(|c| json!({ "colors": c.colors, "whites": c.whites.map(|(a, b)| [a, b]) })),
        "light_color" => light_color(ctx, &args).await,
        "lights_all" => lights_all(ctx, args.i64("room")?, args.bool("on")?).await,
        "climate" => climate(ctx, &args).await,
        "fan" => fan(ctx, &args).await,
        "shade" => home::shade(ctx, &args).await,
        "shades_all" => home::shades_all(ctx, args.i64("room")?, args.str("move")?).await,
        "lock" => home::lock(ctx, &args).await,
        "relay" => home::relay(ctx, &args).await,
        "alarm" => home::alarm(ctx, &args).await,
        "keypad" => home::keypad(ctx, &args).await,
        "camera" => home::camera(ctx, &args).await,
        "camera_sign_in" => home::camera_sign_in(ctx, &args).await,
        "favorites" => favorites::favorites(ctx, args.i64("room")?, args.opt_str("user")?).await,
        "play" => room::play(ctx, &args).await,
        "restore" => room::restore(ctx, &args).await,
        "select" => select(ctx, args.i64("room")?, args.i64("device")?, args.opt_str("kind")?).await,
        "room_off" => room_off(ctx, args.i64("room")?).await,
        "volume" => volume(ctx, &args).await,
        "mute" => mute(ctx, args.i64("room")?, args.opt_bool("on")?).await,
        "key" if args.has("keys") => keys_in_a_row(ctx, args.i64("room")?, args.value("keys")?).await,
        "key" => key(ctx, args.i64("room")?, args.str("key")?, args.str_or("action", "pulse")?, args.bool_or("check", true)?).await,
        "menu_set" => menus::set(ctx, &args).await,
        "menu_make" => menus::make(ctx, &args).await,
        "menu_apply" => menus::apply(ctx, &args).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

// ------------------------------------------------------------------ reading

/// How long one whole-project variable read is reused. Long enough to share between the
/// requests of one screen load, short enough that a reload shows fresh values.
const VARS_TTL: Duration = Duration::from_millis(1500);
/// How long a room's source lists are reused: only between the reads of one screen. A connection made a moment ago, here
/// or in another program, has to show at once.
const SOURCES_TTL: Duration = Duration::from_millis(1500);

async fn all_variables(ctx: &Ctx) -> AreaResult<Arc<Vec<Variable>>> {
    let c = ctx.clone();
    ctx.cached("navigator:vars", VARS_TTL, || async move {
        let reply = c.director().await?.get_variables(false).await?.check()?;
        Ok(decode::variables(&reply.root))
    })
    .await
}

/// How long the rooms' Navigator settings are reused: only between the reads of one screen,
/// because other areas and other programs change them too.
const ROOM_STATE_TTL: Duration = Duration::from_secs(3);

/// The Navigator settings text (`<state>`) of every room, by room id.
///
/// The shared item tree is read the way Composer reads it, which leaves the `<state>` blobs
/// out, so the rooms are asked for again here: only the rooms, in one call, with everything.
async fn room_states(ctx: &Ctx, items: &Items) -> AreaResult<Arc<HashMap<i64, String>>> {
    let ids: Vec<i64> = items.rooms().iter().map(|r| r.id).collect();
    let c = ctx.clone();
    ctx.cached("navigator:roomstate", ROOM_STATE_TTL, || async move {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let reply = c.director().await?.get_multiple_items(&ids, None).await?.check()?;
        Ok(model::room_states(&reply.root, &ids))
    })
    .await
}

/// The Navigator settings of one room, read now.
async fn read_room_state(ctx: &Ctx, room: i64) -> AreaResult<model::RoomSettings> {
    let reply = ctx.director().await?.get_multiple_items(&[room], None).await?.check()?;
    let states = model::room_states(&reply.root, &[room]);
    Ok(model::room_settings(states.get(&room).map(String::as_str).unwrap_or("")))
}

async fn rooms(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let vars = all_variables(ctx).await?;
    let states = room_states(ctx, &items).await?;
    let able = home::abilities(ctx, &items).await?;
    let mut m = model::build(&items.tree, &vars, |id| states.get(&id).map(String::as_str), |id| able.get(&id));
    if let Some(o) = m.as_object_mut() {
        o.insert("variables".into(), json!(vars.len()));
        o.insert("room_settings_read".into(), json!(states.len()));
    }
    Ok(m)
}

/// A room of the project, or a plain "no such room".
fn need_room<'a>(project: &Project<'a>, room: i64) -> AreaResult<&'a decode::ItemNode> {
    match project.item(room) {
        Some(n) if n.item_type == c4_ctx::c4_core::item_type::ROOM => Ok(n),
        Some(n) => Err(AreaError::bad_request(format!("\"{}\" is not a room.", n.name))),
        None => Err(AreaError::not_found(format!("There is no room {room}."))),
    }
}

/// The two lists the Director gives for a room, as (video, audio).
type SourceLists = (Vec<(i64, String)>, Vec<(i64, String)>);

async fn source_lists(ctx: &Ctx, room: i64) -> AreaResult<Arc<SourceLists>> {
    let c = ctx.clone();
    ctx.cached(&format!("navigator:sources:{room}"), SOURCES_TTL, || async move {
        let d = c.director().await?;
        let video = d.send_to_device(room, "GET_VIDEO_DEVICES", "").await?.check()?;
        let audio = d.send_to_device(room, "GET_AUDIO_DEVICES", "").await?.check()?;
        Ok((model::sources(&video.root), model::sources(&audio.root)))
    })
    .await
}

async fn sources(ctx: &Ctx, room: i64) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let lists = source_lists(ctx, room).await?;
    // The menu is what the room itself answers: what it has saved can be older, or have other devices.
    let saved = read_room_state(ctx, room).await?;
    let (watch, listen) = (menus::ask(ctx, room, "Watch", &saved).await?, menus::ask(ctx, room, "Listen", &saved).await?);
    let watch = watch.or_else(|| saved.menu("Watch").map(<[_]>::to_vec));
    let listen = listen.or_else(|| saved.menu("Listen").map(<[_]>::to_vec));
    Ok(json!({
        "room": room,
        "room_name": node.name,
        "watch": model::sources_json(&project, &lists.0, watch.as_deref()),
        "listen": model::sources_json(&project, &lists.1, listen.as_deref()),
        "watch_own": model::own_json(watch.as_deref()),
        "listen_own": model::own_json(listen.as_deref()),
        "watch_also": model::also_json(&project, &lists.0, watch.as_deref()),
        "listen_also": model::also_json(&project, &lists.1, listen.as_deref()),
        "menus_read": watch.is_some() && listen.is_some(),
        "hidden": model::hidden_everywhere(&[watch.as_deref().unwrap_or(&[]), listen.as_deref().unwrap_or(&[])]),
    }))
}

async fn settings(ctx: &Ctx, room: i64) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let s = menus::read(ctx, room).await?;
    Ok(json!({
        "settings_read": s != model::RoomSettings::default(),
        "room": room,
        "room_name": node.name,
        "hidden": s.room_hidden,
        "temp_hidden": s.temp_hidden,
        "eq_hidden": s.eq_hidden,
        "announcements_disabled": s.announcements_disabled,
        "use_default_volumes": s.use_default_volumes,
        "default_audio_volume": s.default_audio_volume,
        "default_video_volume": s.default_video_volume,
        "mute_when_paused": s.mute_when_paused,
        "menus": model::all_menus_json(&project, &s, &menus::scene_names(ctx, &items).await),
    }))
}

// ------------------------------------------------------------------ read-back

/// The variables of one device, read now.
async fn device_vars(ctx: &Ctx, device: i64) -> AreaResult<VarIndex> {
    let d = ctx.director().await?;
    let reply = d.get_variables_by_device(device).await?.check()?;
    let mut vars = decode::variables(&reply.root);
    // The reply normally names the device on every variable. Keep only this device's.
    vars.retain(|v| v.device_id == device || v.device_id == 0);
    for v in &mut vars {
        v.device_id = device;
    }
    Ok(VarIndex::new(&vars))
}

/// When to look again after a write: quick at first, for about three seconds in all.
const POLL_MS: &[u64] = &[150, 250, 350, 500, 750, 1000];

/// Read a device's variables until `done` says the write shows, or time runs out.
/// Returns the last read and whether it was confirmed.
async fn wait_for(ctx: &Ctx, device: i64, done: impl Fn(&VarIndex) -> bool) -> AreaResult<(VarIndex, bool)> {
    let mut last = VarIndex::default();
    for ms in POLL_MS {
        tokio::time::sleep(Duration::from_millis(*ms)).await;
        last = device_vars(ctx, device).await?;
        if done(&last) {
            ctx.invalidate("navigator:vars");
            return Ok((last, true));
        }
    }
    ctx.invalidate("navigator:vars");
    Ok((last, false))
}

fn var_bool(v: &VarIndex, device: i64, name: &str) -> Option<bool> {
    v.value(device, name).map(model::truthy)
}

fn var_int(v: &VarIndex, device: i64, name: &str) -> Option<i64> {
    v.value(device, name).and_then(model::number).map(|n| n.round() as i64)
}

fn var_num(v: &VarIndex, device: i64, name: &str) -> Option<f64> {
    v.value(device, name).and_then(model::number)
}

fn var_text(v: &VarIndex, device: i64, name: &str) -> Option<String> {
    v.value(device, name).map(|s| s.trim().to_string())
}

/// Send one driver command and turn a fault into an error.
async fn send(ctx: &Ctx, device: i64, command: &str, params_xml: &str) -> AreaResult<()> {
    ctx.command(device, command, params_xml).await?.check()?;
    Ok(())
}

/// The item must be a device of this kind. Stops a command from going to the wrong thing,
/// where the Director would accept it and do nothing.
fn need_kind(items: &Items, id: i64, kind: Kind, what: &str) -> AreaResult<String> {
    let project = Project::new(&items.tree);
    match project.item(id) {
        Some(n) if project.kind(id) == kind => Ok(n.name.clone()),
        Some(n) => Err(AreaError::bad_request(format!("\"{}\" is not {what}.", n.name))),
        None => Err(AreaError::not_found(format!("There is no device {id}."))),
    }
}

fn not_confirmed(what: &str, detail: Value) -> AreaError {
    AreaError::not_confirmed(format!(
        "The controller took the command, but {what}. The device may be offline or slow to answer."
    ))
    .with_detail(detail)
}

// ------------------------------------------------------------------ lights

fn light_state(v: &VarIndex, id: i64) -> Value {
    let level = var_int(v, id, "Brightness Percent");
    let on = var_bool(v, id, "LIGHT_STATE").or(level.map(|l| l > 0));
    json!({ "id": id, "on": on, "level": level })
}

fn light_is(v: &VarIndex, id: i64, want_on: bool) -> bool {
    let level = var_int(v, id, "Brightness Percent");
    match var_bool(v, id, "LIGHT_STATE") {
        Some(on) => on == want_on,
        None => level.map(|l| (l > 0) == want_on).unwrap_or(false),
    }
}

async fn light(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let on = args.opt_bool("on")?;
    let level = args.opt_i64("level")?;
    let ramp_ms = args.opt_i64("ramp_ms")?;
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Light, "a light")?;
    if level.is_some() && !device_vars(ctx, id).await?.has(id, "Brightness Percent") {
        // A switch takes SET_LEVEL as "on" whatever the number, which is not what was asked.
        return Err(AreaError::bad_request(format!("\"{name}\" does not dim. Turn it on or off instead.")));
    }
    let (command, params, want_on, want_level) = match (level, on) {
        (Some(l), _) => {
            if !(0..=100).contains(&l) {
                return Err(AreaError::bad_request("The level must be between 0 and 100."));
            }
            match ramp_ms {
                Some(ms) if ms > 0 => {
                    if ms > 600_000 {
                        return Err(AreaError::bad_request("The ramp time must be ten minutes or less."));
                    }
                    (
                        "RAMP_TO_LEVEL",
                        format!("{}{}", cmd_param("LEVEL", l, "STRING"), cmd_param("TIME", ms, "STRING")),
                        l > 0,
                        Some(l),
                    )
                }
                _ => ("SET_LEVEL", cmd_param("LEVEL", l, "STRING"), l > 0, Some(l)),
            }
        }
        (None, Some(true)) => ("ON", String::new(), true, None),
        (None, Some(false)) => ("OFF", String::new(), false, None),
        (None, None) => return Err(AreaError::bad_request("Say what to do: on (true or false) or level (0 to 100).")),
    };
    send(ctx, id, command, &params).await?;
    // A ramp reaches the level only at its end; on or off shows at once.
    let ramping = command == "RAMP_TO_LEVEL";
    let (vars, ok) = wait_for(ctx, id, |v| {
        if !light_is(v, id, want_on) {
            return false;
        }
        match (want_level, var_int(v, id, "Brightness Percent")) {
            // A dimmer may settle on its own limit (a maximum on-level), so "on with some
            // level" is the proof for a level above zero.
            (Some(l), Some(now)) if !ramping => l == 0 || now > 0 || now == l,
            _ => true,
        }
    })
    .await?;
    let state = light_state(&vars, id);
    if !ok {
        let goal = match (want_level, want_on) {
            (Some(l), _) => format!("\"{name}\" did not report level {l}"),
            (None, true) => format!("\"{name}\" did not report that it is on"),
            (None, false) => format!("\"{name}\" did not report that it is off"),
        };
        return Err(not_confirmed(&goal, json!({ "sent": command, "state": state })));
    }
    let settled = state.get("level").and_then(Value::as_i64);
    let note = match (want_level, settled) {
        (Some(l), Some(now)) if now != l && !ramping => Some(format!("The light settled at {now}%.")),
        _ => None,
    };
    Ok(json!({ "sent": command, "confirmed": true, "state": state, "note": note }))
}

/// What a light's driver says about colours.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Colors {
    colors: bool,
    whites: Option<(i64, i64)>,
}
fn colors_of(item: &Element) -> Colors {
    let says = |k: &str| item.iter(k).next().is_some_and(|e| truthy(e.text.trim()));
    let number = |k: &str| item.iter(k).next().and_then(|e| e.text.trim().parse::<i64>().ok()).filter(|v| *v > 0);
    // Without limits of its own: the ones the light agents work with.
    let whites = says("supports_color_correlated_temperature").then(|| (number("color_correlated_temperature_min").unwrap_or(1700), number("color_correlated_temperature_max").unwrap_or(10_000)));
    Colors { colors: says("supports_color"), whites }
}
async fn light_colors(ctx: &Ctx, id: i64) -> AreaResult<Colors> {
    let items = ctx.items().await?;
    need_kind(&items, id, Kind::Light, "a light")?;
    let r = ctx.director().await?.get_item(id).await?.check()?;
    let item = r.root.iter("item").find(|i| i.child_text("id").and_then(|t| t.trim().parse().ok()) == Some(id));
    Ok(item.map(colors_of).unwrap_or_default())
}

/// `x,y,mode` as the light reports it.
fn chroma(v: &VarIndex, id: i64) -> Option<(f64, f64)> {
    let mut n = v.value(id, "Current Color Chromaticity")?.split(',').map(|p| p.trim().parse::<f64>().ok());
    Some((n.next()??, n.next()??))
}

async fn light_color(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Light, "a light")?;
    let can = light_colors(ctx, id).await?;
    let (params, kelvin, xy) = if args.has("kelvin") {
        let k = args.i64("kelvin")?;
        let Some((low, high)) = can.whites else { return Err(AreaError::bad_request(format!("\"{name}\" has no whites to choose from."))) };
        if !(low..=high).contains(&k) {
            return Err(AreaError::bad_request(format!("\"{name}\" takes {low} to {high} K.")));
        }
        (format!("{}{}", cmd_param("LIGHT_COLOR_TARGET_COLOR_CORRELATED_TEMPERATURE", k, "INTEGER"), cmd_param("LIGHT_COLOR_TARGET_MODE", 1, "INTEGER")), Some(k), None)
    } else {
        let (x, y) = (args.f64("x")?, args.f64("y")?);
        if !can.colors {
            return Err(AreaError::bad_request(format!("\"{name}\" shows no colors.")));
        }
        if !(x > 0.0 && y > 0.0 && x + y <= 1.0) {
            return Err(AreaError::bad_request("x and y are above 0 and together at most 1."));
        }
        (format!("{}{}{}", cmd_param("LIGHT_COLOR_TARGET_X", x, "FLOAT"), cmd_param("LIGHT_COLOR_TARGET_Y", y, "FLOAT"), cmd_param("LIGHT_COLOR_TARGET_MODE", 0, "INTEGER")), None, Some((x, y)))
    };
    let was = chroma(&device_vars(ctx, id).await?, id);
    send(ctx, id, "SET_COLOR_TARGET", &format!("{params}{}", cmd_param("LIGHT_COLOR_TARGET_RATE", 0, "INTEGER"))).await?;
    let (vars, ok) = wait_for(ctx, id, |v| match (kelvin, xy, chroma(v, id)) {
        (Some(k), ..) => var_int(v, id, "Current CCT").is_some_and(|now| (now - k).abs() * 20 <= k),
        (_, Some((x, y)), Some((a, b))) => (a - x).abs() < 0.01 && (b - y).abs() < 0.01,
        _ => false,
    })
    .await?;
    let now = chroma(&vars, id);
    let state = json!({ "id": id, "chroma": vars.value(id, "Current Color Chromaticity"), "kelvin": var_int(&vars, id, "Current CCT") });
    // A light that cannot show it exactly goes to the nearest it has.
    if !ok && (now.is_none() || now == was) {
        return Err(not_confirmed(&format!("\"{name}\" did not report the new color"), json!({ "sent": "SET_COLOR_TARGET", "state": state })));
    }
    let note = (!ok).then(|| format!("{name} went to another color than the one asked for."));
    Ok(json!({ "sent": "SET_COLOR_TARGET", "confirmed": ok, "state": state, "note": note }))
}

async fn lights_all(ctx: &Ctx, room: i64, on: bool) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let ids: Vec<(i64, String)> = node
        .walk()
        .into_iter()
        .filter(|n| n.item_type == c4_ctx::c4_core::item_type::PROXY && project.kind(n.id) == Kind::Light)
        .map(|n| (n.id, n.name.clone()))
        .collect();
    if ids.is_empty() {
        return Err(AreaError::conflict(format!("\"{}\" has no lights.", node.name)));
    }
    let command = if on { "ON" } else { "OFF" };
    for (id, _) in &ids {
        send(ctx, *id, command, "").await?;
    }
    // One wait for all of them, then one look at each.
    tokio::time::sleep(Duration::from_millis(900)).await;
    let mut states = Vec::new();
    let mut unconfirmed = Vec::new();
    for (id, name) in &ids {
        let mut vars = device_vars(ctx, *id).await?;
        if !light_is(&vars, *id, on) {
            tokio::time::sleep(Duration::from_millis(900)).await;
            vars = device_vars(ctx, *id).await?;
        }
        if !light_is(&vars, *id, on) {
            unconfirmed.push(name.clone());
        }
        states.push(light_state(&vars, *id));
    }
    ctx.invalidate("navigator:vars");
    Ok(json!({
        "sent": command,
        "room": room,
        "count": ids.len(),
        "confirmed": ids.len() - unconfirmed.len(),
        "unconfirmed": unconfirmed,
        "states": states,
    }))
}

// ------------------------------------------------------------------ climate

fn scale_of(v: &VarIndex, id: i64) -> char {
    v.value(id, "SCALE")
        .and_then(|s| s.trim().chars().next())
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| *c == 'C' || *c == 'F')
        .unwrap_or('F')
}

fn thermostat_state(v: &VarIndex, id: i64) -> Value {
    let s = scale_of(v, id);
    json!({
        "id": id,
        "scale": s.to_string(),
        "temperature": var_num(v, id, &format!("TEMPERATURE_{s}")),
        "heat_setpoint": var_num(v, id, &format!("HEAT_SETPOINT_{s}")),
        "cool_setpoint": var_num(v, id, &format!("COOL_SETPOINT_{s}")),
        "single_setpoint": var_num(v, id, &format!("SINGLE_SETPOINT_{s}")),
        "hvac_mode": var_text(v, id, "HVAC_MODE"),
        "fan_mode": var_text(v, id, "FAN_MODE"),
        "hold_mode": var_text(v, id, "HOLD_MODE"),
        "hvac_state": var_text(v, id, "HVAC_STATE"),
    })
}

/// The spelling the thermostat itself uses for a mode, from its own list.
fn pick_mode(v: &VarIndex, id: i64, list_var: &str, wanted: &str, what: &str) -> AreaResult<String> {
    let list: Vec<String> = v
        .value(id, list_var)
        .unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if list.is_empty() {
        return Err(AreaError::conflict(format!("This thermostat does not list any {what} modes.")));
    }
    list.iter()
        .find(|m| m.eq_ignore_ascii_case(wanted.trim()))
        .cloned()
        .ok_or_else(|| {
            AreaError::bad_request(format!(
                "\"{wanted}\" is not a {what} mode of this thermostat. It has: {}.",
                list.join(", ")
            ))
        })
}

/// The call that sets one thermostat field back to what it was, or nothing when that was not known.
/// Mirrors `fan_undo`: the answer carries the value from before the change so Undo can restore it.
fn climate_undo(id: i64, field: &str, was: Option<Value>) -> Value {
    match was {
        Some(w) => {
            let mut a = json!({ "id": id });
            a[field] = w;
            json!([{ "op": "climate", "args": a }])
        }
        None => json!([]),
    }
}

async fn climate(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Thermostat, "a thermostat")?;
    let before = device_vars(ctx, id).await?;
    let scale = scale_of(&before, id);

    let modes: [(&str, &str, &str, &str, &str); 3] = [
        ("hvac_mode", "SET_MODE_HVAC", "HVAC_MODE", "HVAC_MODES_LIST", "system"),
        ("fan_mode", "SET_MODE_FAN", "FAN_MODE", "FAN_MODES_LIST", "fan"),
        ("hold_mode", "SET_MODE_HOLD", "HOLD_MODE", "HOLD_MODES_LIST", "hold"),
    ];
    for (arg, command, var, list_var, what) in modes {
        if let Some(wanted) = args.opt_str(arg)? {
            let mode = pick_mode(&before, id, list_var, wanted, what)?;
            let was = var_text(&before, id, var).filter(|m| !m.is_empty());
            send(ctx, id, command, &cmd_param("MODE", &mode, "STRING")).await?;
            let (vars, ok) = wait_for(ctx, id, |v| {
                var_text(v, id, var).map(|m| m.eq_ignore_ascii_case(&mode)).unwrap_or(false)
            })
            .await?;
            let state = thermostat_state(&vars, id);
            if !ok {
                return Err(not_confirmed(
                    &format!("\"{name}\" did not report {what} mode {mode}"),
                    json!({ "sent": command, "state": state }),
                ));
            }
            let undo = climate_undo(id, arg, was.map(Value::from));
            return Ok(json!({ "sent": command, "confirmed": true, "state": state, "undo": undo }));
        }
    }

    let setpoints: [(&str, &str, &str); 3] = [
        ("heat_setpoint", "SET_SETPOINT_HEAT", "HEAT_SETPOINT"),
        ("cool_setpoint", "SET_SETPOINT_COOL", "COOL_SETPOINT"),
        ("single_setpoint", "SET_SETPOINT_SINGLE", "SINGLE_SETPOINT"),
    ];
    for (arg, command, var) in setpoints {
        if args.has(arg) {
            let target = args.f64(arg)?;
            let (low, high) = if scale == 'F' { (32.0, 100.0) } else { (0.0, 38.0) };
            if !(low..=high).contains(&target) {
                return Err(AreaError::bad_request(format!(
                    "The setpoint must be between {low} and {high} degrees {scale}."
                )));
            }
            let var = format!("{var}_{scale}");
            if !before.has(id, &var) {
                return Err(AreaError::conflict("This thermostat does not have that setpoint."));
            }
            let was = var_num(&before, id, &var);
            // The parameter is named after the scale, as in Control4's own command table.
            // Untested live: the lab thermostat is not connected to a device.
            let param = if scale == 'F' { "FAHRENHEIT" } else { "CELSIUS" };
            send(ctx, id, command, &cmd_param(param, trim_number(target), "STRING")).await?;
            let (vars, ok) = wait_for(ctx, id, |v| {
                var_num(v, id, &var).map(|now| (now - target).abs() < 0.26).unwrap_or(false)
            })
            .await?;
            let state = thermostat_state(&vars, id);
            if !ok {
                return Err(not_confirmed(
                    &format!("\"{name}\" did not report the setpoint {}", trim_number(target)),
                    json!({ "sent": command, "state": state }),
                ));
            }
            let undo = climate_undo(id, arg, was.map(|w| json!(w)));
            return Ok(json!({ "sent": command, "confirmed": true, "state": state, "undo": undo }));
        }
    }

    if let Some(nudge) = args.opt_str("nudge")? {
        let (command, var, up) = match nudge {
            "heat_up" => ("INC_SETPOINT_HEAT", "HEAT_SETPOINT", true),
            "heat_down" => ("DEC_SETPOINT_HEAT", "HEAT_SETPOINT", false),
            "cool_up" => ("INC_SETPOINT_COOL", "COOL_SETPOINT", true),
            "cool_down" => ("DEC_SETPOINT_COOL", "COOL_SETPOINT", false),
            other => {
                return Err(AreaError::bad_request(format!(
                    "\"{other}\" is not a nudge. Use heat_up, heat_down, cool_up or cool_down."
                )))
            }
        };
        let var = format!("{var}_{scale}");
        let Some(was) = var_num(&before, id, &var) else {
            return Err(AreaError::conflict("This thermostat does not have that setpoint."));
        };
        send(ctx, id, command, "").await?;
        let (vars, ok) = wait_for(ctx, id, |v| {
            var_num(v, id, &var).map(|now| if up { now > was } else { now < was }).unwrap_or(false)
        })
        .await?;
        let state = thermostat_state(&vars, id);
        if !ok {
            return Err(not_confirmed(
                &format!("the setpoint of \"{name}\" did not move"),
                json!({ "sent": command, "state": state }),
            ));
        }
        // Undo restores the exact setpoint it had, not the opposite nudge (a nudge step may differ).
        let undo_field = if nudge.starts_with("heat") { "heat_setpoint" } else { "cool_setpoint" };
        let undo = climate_undo(id, undo_field, Some(json!(was)));
        return Ok(json!({ "sent": command, "confirmed": true, "state": state, "undo": undo }));
    }

    Err(AreaError::bad_request(
        "Say what to change: hvac_mode, fan_mode, hold_mode, heat_setpoint, cool_setpoint, single_setpoint or nudge.",
    ))
}

/// `72` for 72.0, `21.5` for 21.5.
fn trim_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

// ------------------------------------------------------------------ fans

/// What a fan is told to do: the command, its speed, and what shows that it happened.
#[derive(Debug, PartialEq)]
enum FanMove {
    /// `ON`: the fan picks its own speed (its preset, or the last one).
    On,
    Off,
    Speed(i64),
    /// `CYCLE_SPEED_UP` or `_DOWN`, for a fan that does not say how many speeds it has. Past the last one it starts over.
    Cycle(bool),
}

/// What to send for one of the words of the op, or why not. `now` is the speed the fan reports, 0 when it is off.
/// The Director's own step starts over at the ends: "faster" on the highest speed is the lowest one, so a step is
/// sent as the speed next to the one it has.
fn fan_move(name: &str, on: Option<bool>, speed: Option<i64>, step: Option<&str>, now: Option<i64>, top: Option<i64>) -> AreaResult<FanMove> {
    if let Some(n) = speed {
        if n < 0 || top.is_some_and(|t| n > t) {
            return Err(AreaError::bad_request(match top {
                Some(t) => format!("\"{name}\" has the speeds 1 to {t}, and 0 for off."),
                None => "The speed is a number from 1, or 0 for off.".to_string(),
            }));
        }
        return Ok(if n == 0 { FanMove::Off } else { FanMove::Speed(n) });
    }
    if let Some(on) = on {
        return Ok(if on { FanMove::On } else { FanMove::Off });
    }
    let up = match step {
        Some("up") => true,
        Some("down") => false,
        Some(other) => return Err(AreaError::bad_request(format!("\"{other}\" is not a step. Use up or down."))),
        None => return Err(AreaError::bad_request("Say what to do: on (true or false), speed or step (up or down).")),
    };
    let (Some(now), Some(top)) = (now, top) else { return Ok(FanMove::Cycle(up)) };
    match (up, now) {
        (true, n) if n >= top => Err(AreaError::conflict(format!("\"{name}\" is at its highest speed."))),
        (false, 0) => Err(AreaError::conflict(format!("\"{name}\" is off."))),
        (false, 1) => Err(AreaError::conflict(format!("\"{name}\" is at its lowest speed. Turn it off with its switch."))),
        (true, n) => Ok(FanMove::Speed(n + 1)),
        (false, n) => Ok(FanMove::Speed(n - 1)),
    }
}

/// The speed a fan has: 0 when it is off, whatever speed it still names.
fn fan_speed(v: &VarIndex, id: i64) -> Option<i64> {
    if var_bool(v, id, "IS_ON") == Some(false) {
        return Some(0);
    }
    var_int(v, id, "CURRENT_SPEED")
}

/// The call that gives a fan exactly what it had. Nothing when it did not say what it had.
fn fan_undo(id: i64, was: Option<i64>) -> Value {
    was.map_or(json!([]), |n| json!([{ "op": "fan", "args": { "id": id, "speed": n } }]))
}

async fn fan(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let (on, speed, step) = (args.opt_bool("on")?, args.opt_i64("speed")?, args.opt_str("step")?);
    let items = ctx.items().await?;
    let name = need_kind(&items, id, Kind::Fan, "a fan")?;
    let top = home::abilities(ctx, &items).await?.get(&id).and_then(|a| a.speeds);
    let state = |v: &VarIndex| json!({ "id": id, "on": var_bool(v, id, "IS_ON"), "speed": var_int(v, id, "CURRENT_SPEED") });
    let was = fan_speed(&device_vars(ctx, id).await?, id);
    let to = fan_move(&name, on, speed, step, was, top)?;
    let (command, params) = match to {
        FanMove::On => ("ON", String::new()),
        FanMove::Off => ("OFF", String::new()),
        FanMove::Speed(n) => ("SET_SPEED", cmd_param("SPEED", n, "STRING")),
        FanMove::Cycle(up) => (if up { "CYCLE_SPEED_UP" } else { "CYCLE_SPEED_DOWN" }, String::new()),
    };
    send(ctx, id, command, &params).await?;
    let (vars, ok) = wait_for(ctx, id, |v| match to {
        FanMove::On => var_bool(v, id, "IS_ON") == Some(true),
        FanMove::Off => var_bool(v, id, "IS_ON") == Some(false),
        FanMove::Speed(n) => fan_speed(v, id) == Some(n),
        FanMove::Cycle(_) => fan_speed(v, id).is_some_and(|n| Some(n) != was),
    })
    .await?;
    if !ok {
        let what = match to {
            FanMove::On => format!("\"{name}\" did not report that it is on"),
            FanMove::Off => format!("\"{name}\" did not report that it is off"),
            FanMove::Speed(n) => format!("\"{name}\" did not report speed {n}"),
            FanMove::Cycle(_) => format!("the speed of \"{name}\" did not change"),
        };
        return Err(not_confirmed(&what, json!({ "sent": command, "state": state(&vars) })));
    }
    Ok(json!({ "sent": command, "confirmed": true, "state": state(&vars), "undo": fan_undo(id, was) }))
}

// ------------------------------------------------------------------ rooms: sources, volume, keys

fn av_state(v: &VarIndex, room: i64) -> Value {
    json!({
        "room": room,
        "selected": var_int(v, room, "CURRENT_SELECTED_DEVICE"),
        "video": var_int(v, room, "CURRENT_VIDEO_DEVICE"),
        "audio": var_int(v, room, "CURRENT_AUDIO_DEVICE"),
        "power": var_bool(v, room, "POWER_STATE"),
        "volume": var_int(v, room, "CURRENT_VOLUME"),
        "muted": var_bool(v, room, "IS_MUTED"),
    })
}

async fn select(ctx: &Ctx, room: i64, device: i64, kind: Option<&str>) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let room_node = need_room(&project, room)?;
    let Some(dev) = project.item(device) else {
        return Err(AreaError::not_found(format!("There is no device {device}.")));
    };
    let lists = source_lists(ctx, room).await?;
    let in_video = lists.0.iter().any(|(id, _)| *id == device);
    let in_audio = lists.1.iter().any(|(id, _)| *id == device);
    let listen = match kind {
        Some("watch") | Some("video") => false,
        Some("listen") | Some("audio") => true,
        None => !in_video && in_audio,
        Some(other) => return Err(AreaError::bad_request(format!("\"{other}\" is not a kind. Use watch or listen."))),
    };
    if (listen && !in_audio) || (!listen && !in_video) {
        return Err(AreaError::bad_request(format!(
            "\"{}\" cannot {} \"{}\": there is no connection between them.",
            room_node.name,
            if listen { "listen to" } else { "watch" },
            dev.name
        )));
    }
    // SELECT_VIDEO_DEVICE with `deviceid` is the shape of the Python engine. The audio
    // command has the same shape in Control4's room command table.
    let command = if listen { "SELECT_AUDIO_DEVICE" } else { "SELECT_VIDEO_DEVICE" };
    let was = room::On::read(ctx, room).await?;
    send(ctx, room, command, &cmd_param("deviceid", device, "STRING")).await?;
    let (vars, ok) = wait_for(ctx, room, |v| {
        var_int(v, room, "CURRENT_SELECTED_DEVICE") == Some(device)
            || (listen && var_int(v, room, "CURRENT_AUDIO_DEVICE") == Some(device))
            || (!listen && var_int(v, room, "CURRENT_VIDEO_DEVICE") == Some(device))
    })
    .await?;
    let state = av_state(&vars, room);
    if !ok {
        return Err(not_confirmed(
            &format!("\"{}\" did not report \"{}\" as selected", room_node.name, dev.name),
            json!({ "sent": command, "state": state }),
        ));
    }
    Ok(json!({ "sent": command, "confirmed": true, "state": state, "undo": was.undo(room) }))
}

async fn room_off(ctx: &Ctx, room: i64) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let was = room::On::read(ctx, room).await?;
    send(ctx, room, "ROOM_OFF", "").await?;
    let (vars, ok) = wait_for(ctx, room, |v| {
        var_int(v, room, "CURRENT_SELECTED_DEVICE").unwrap_or(0) == 0
    })
    .await?;
    let state = av_state(&vars, room);
    if !ok {
        return Err(not_confirmed(
            &format!("\"{}\" still reports something selected", node.name),
            json!({ "sent": "ROOM_OFF", "state": state }),
        ));
    }
    Ok(json!({ "sent": "ROOM_OFF", "confirmed": true, "state": state, "undo": was.undo(room) }))
}

/// The answer for a room command whose effect the room may or may not report: sent for
/// sure, confirmed only if the variable moved.
fn soft_result(command: &str, confirmed: bool, state: Value, note: &str) -> Value {
    json!({
        "sent": command,
        "confirmed": confirmed,
        "state": state,
        "note": if confirmed { Value::Null } else { json!(note) },
    })
}

const NO_FEEDBACK: &str =
    "Sent. The room did not report a change: nothing is selected, the device is at its limit, or it gives no feedback.";

async fn volume(ctx: &Ctx, args: &Args) -> AreaResult {
    let room = args.i64("room")?;
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    need_room(&project, room)?;
    let before = device_vars(ctx, room).await?;
    let was = var_int(&before, room, "CURRENT_VOLUME");
    if let Some(level) = args.opt_i64("level")? {
        if !(0..=100).contains(&level) {
            return Err(AreaError::bad_request("The volume must be between 0 and 100."));
        }
        // Control4 offers "Set Volume" for a room only when its volume device takes a level.
        if var_bool(&before, room, "HAS_DISCRETE_VOLUME") != Some(true) {
            return Err(AreaError::conflict(
                "This room's volume can only be stepped up and down right now (its volume device takes no level, or nothing is selected).",
            ));
        }
        send(ctx, room, "SET_VOLUME_LEVEL", &cmd_param("LEVEL", level, "INTEGER")).await?;
        let (vars, ok) = wait_for(ctx, room, |v| var_int(v, room, "CURRENT_VOLUME") == Some(level)).await?;
        let state = av_state(&vars, room);
        if !ok {
            return Err(not_confirmed(
                &format!("the room did not report volume {level}"),
                json!({ "sent": "SET_VOLUME_LEVEL", "state": state }),
            ));
        }
        return Ok(json!({ "sent": "SET_VOLUME_LEVEL", "confirmed": true, "state": state }));
    }
    let Some(step) = args.opt_str("step")? else {
        return Err(AreaError::bad_request("Say what to do: level (0 to 100) or step (up or down)."));
    };
    let (command, up) = match step {
        "up" => ("PULSE_VOL_UP", true),
        "down" => ("PULSE_VOL_DOWN", false),
        other => return Err(AreaError::bad_request(format!("\"{other}\" is not a step. Use up or down."))),
    };
    send(ctx, room, command, "").await?;
    let (vars, ok) = quick_check(ctx, room, |v| {
        let now = var_int(v, room, "CURRENT_VOLUME");
        now.is_some() && now != was && (now > was) == up
    })
    .await?;
    let now = var_int(&vars, room, "CURRENT_VOLUME");
    let other = other_way(up, was, now);
    Ok(soft_result(command, ok, av_state(&vars, room), other.as_deref().unwrap_or(NO_FEEDBACK)))
}

/// A room that says a lower number after "up", or a higher one after "down": its amplifier or receiver counts from
/// a level of its own (seen after a script had set the volume on another output). The number shown is right, so say
/// where it comes from. A room that reports nothing says -1.
fn other_way(up: bool, was: Option<i64>, now: Option<i64>) -> Option<String> {
    let (was, now) = (was.filter(|v| *v >= 0)?, now.filter(|v| *v >= 0)?);
    (now != was && (now < was) == up).then(|| {
        format!("The room now reports {now}, it was {was}. Its volume device had another level than the room showed.")
    })
}

/// A shorter wait than [`wait_for`], for presses that often have nothing to report.
async fn quick_check(ctx: &Ctx, device: i64, done: impl Fn(&VarIndex) -> bool) -> AreaResult<(VarIndex, bool)> {
    let mut last = VarIndex::default();
    for ms in [200u64, 400] {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        last = device_vars(ctx, device).await?;
        if done(&last) {
            ctx.invalidate("navigator:vars");
            return Ok((last, true));
        }
    }
    ctx.invalidate("navigator:vars");
    Ok((last, false))
}

async fn mute(ctx: &Ctx, room: i64, on: Option<bool>) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    need_room(&project, room)?;
    let before = device_vars(ctx, room).await?;
    let was = var_bool(&before, room, "IS_MUTED");
    let command = match on {
        Some(true) => "MUTE_ON",
        Some(false) => "MUTE_OFF",
        None => "MUTE_TOGGLE",
    };
    send(ctx, room, command, "").await?;
    let (vars, ok) = quick_check(ctx, room, |v| {
        let now = var_bool(v, room, "IS_MUTED");
        match on {
            Some(want) => now == Some(want),
            None => now.is_some() && now != was,
        }
    })
    .await?;
    Ok(soft_result(command, ok, av_state(&vars, room), NO_FEEDBACK))
}

/// Keys that are down: (room, stop command) to the number of the press. A started key is
/// stopped by itself after [`HOLD_LIMIT`], so a lost "key up" cannot leave a volume ramping.
fn held() -> &'static Mutex<HashMap<(i64, &'static str), u64>> {
    static HELD: OnceLock<Mutex<HashMap<(i64, &'static str), u64>>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(HashMap::new()))
}

const HOLD_LIMIT: Duration = Duration::from_secs(8);

/// A key does not wait for the project to be read again: that a room is a room does not change, and somebody holds a remote.
async fn a_room(ctx: &Ctx, room: i64) -> AreaResult<()> {
    if ctx.items_known().is_some_and(|i| need_room(&Project::new(&i.tree), room).is_ok()) {
        return Ok(());
    }
    need_room(&Project::new(&ctx.items().await?.tree), room).map(|_| ())
}

/// The most presses in one call: ten seconds of a fast finger.
const MANY: usize = 60;

/// What the names in `keys` send. One that is unknown stops all of them, before anything is sent.
fn pulses(keys: &Value) -> AreaResult<Vec<&'static str>> {
    let bad = |t: String| Err(AreaError::bad_request(t));
    let Some(list) = keys.as_array().filter(|l| !l.is_empty()) else { return bad("keys is a list with at least one key.".into()) };
    if list.len() > MANY {
        return bad(format!("At most {MANY} presses at once."));
    }
    list.iter()
        .map(|k| {
            let name = k.as_str().unwrap_or("");
            keys::find(name).map(|k| k.pulse).ok_or_else(|| AreaError::bad_request(format!("\"{name}\" is not a key of the remote. The keys op lists them.")))
        })
        .collect()
}

/// Presses that waited for each other: one call, so that nothing else is asked in between.
async fn keys_in_a_row(ctx: &Ctx, room: i64, keys: &Value) -> AreaResult {
    let all = pulses(keys)?;
    a_room(ctx, room).await?;
    for (n, command) in all.iter().enumerate() {
        if let Err(e) = send(ctx, room, command, "").await {
            ctx.invalidate("navigator:vars");
            return Err(if n == 0 { e } else { AreaError::new(e.status, e.code, format!("{n} of {} keys went out, then: {}", all.len(), e.message)) });
        }
    }
    ctx.invalidate("navigator:vars");
    Ok(json!({ "sent": all.len(), "confirmed": Value::Null, "note": "Sent. A key press cannot be read back." }))
}

async fn key(ctx: &Ctx, room: i64, key_id: &str, action: &str, check: bool) -> AreaResult {
    let Some(k) = keys::find(key_id) else {
        return Err(AreaError::bad_request(format!(
            "\"{key_id}\" is not a key of the remote. The keys op lists them."
        )));
    };
    a_room(ctx, room).await?;
    match action {
        "pulse" => match k.id {
            // These report their result, so they go through the checked paths.
            "vol_up" | "vol_down" if check => {
                let step = if k.id == "vol_up" { "up" } else { "down" };
                volume(ctx, &Args::new(json!({ "room": room, "step": step }))).await
            }
            "mute" if check => mute(ctx, room, None).await,
            "mute_on" | "mute_off" if check => mute(ctx, room, Some(k.id == "mute_on")).await,
            _ => {
                send(ctx, room, k.pulse, "").await?;
                ctx.invalidate("navigator:vars");
                Ok(json!({
                    "sent": k.pulse,
                    "confirmed": Value::Null,
                    "note": "Sent. A key press cannot be read back.",
                }))
            }
        },
        "start" => {
            let (Some(start), Some(stop)) = (k.start, k.stop) else {
                return Err(AreaError::bad_request(format!("The {} key cannot be held.", k.label)));
            };
            let press = {
                let mut h = held().lock().unwrap();
                let n = h.get(&(room, stop)).copied().unwrap_or(0) + 1;
                h.insert((room, stop), n);
                n
            };
            send(ctx, room, start, "").await?;
            let c = ctx.clone();
            tokio::spawn(async move {
                tokio::time::sleep(HOLD_LIMIT).await;
                let still_down = held().lock().unwrap().get(&(room, stop)).copied() == Some(press);
                if still_down {
                    held().lock().unwrap().remove(&(room, stop));
                    if let Err(e) = send(&c, room, stop, "").await {
                        tracing::warn!(room, stop, error = %e.message, "could not stop a held key");
                    }
                }
            });
            Ok(json!({ "sent": start, "confirmed": Value::Null, "stops_after_ms": HOLD_LIMIT.as_millis() as u64 }))
        }
        "stop" => {
            let Some(stop) = k.stop else {
                return Err(AreaError::bad_request(format!("The {} key cannot be held.", k.label)));
            };
            held().lock().unwrap().remove(&(room, stop));
            send(ctx, room, stop, "").await?;
            Ok(json!({ "sent": stop, "confirmed": Value::Null }))
        }
        other => Err(AreaError::bad_request(format!(
            "\"{other}\" is not an action. Use pulse, start or stop."
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(xml: &str) -> VarIndex {
        VarIndex::new(&decode::variables(&Element::parse(xml).unwrap()))
    }

    #[test]
    fn every_dispatched_op_is_listed_once() {
        let mut names: Vec<&str> = OPS.iter().map(|o| o.name).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n);
        for op in OPS {
            assert!(!op.summary.is_empty());
            // Only these look: whatever comes new changes something until it is listed here.
            let looks = matches!(op.name, "ping" | "rooms" | "sources" | "settings" | "keys" | "halos" | "camera" | "camera_sign_in" | "favorites" | "light_colors");
            assert_eq!(op.write, !looks, "{}", op.name);
        }
    }

    #[test]
    fn presses_that_go_together_keep_their_order_and_one_unknown_stops_all() {
        assert_eq!(pulses(&json!(["mute_on", "mute_off"])).unwrap(), [keys::find("mute_on").unwrap().pulse, keys::find("mute_off").unwrap().pulse]);
        assert!(pulses(&json!(["mute_on", "no_such_key"])).unwrap_err().message.contains("no_such_key"));
        assert!(pulses(&json!([])).is_err() && pulses(&Value::Null).is_err() && pulses(&json!(vec!["mute"; MANY + 1])).is_err());
    }

    #[test]
    fn a_light_says_which_colors_it_has() {
        let of = |x: &str| colors_of(&Element::parse(&format!("<item><capabilities>{x}</capabilities></item>")).unwrap());
        assert_eq!(of("<supports_color>True</supports_color><supports_color_correlated_temperature>True</supports_color_correlated_temperature><color_correlated_temperature_min>2000</color_correlated_temperature_min><color_correlated_temperature_max>6500</color_correlated_temperature_max>"), Colors { colors: true, whites: Some((2000, 6500)) });
        assert_eq!(of("<supports_color>False</supports_color>"), Colors::default());
        let v = index("<variables><variable deviceid=\"42\" variableid=\"1200\" name=\"Current Color Chromaticity\" type=\"15\">0.708,0.292,0</variable></variables>");
        assert_eq!((chroma(&v, 42), chroma(&v, 43)), (Some((0.708, 0.292)), None));
    }

    #[test]
    fn light_read_back_rules() {
        let v = index(
            r#"<r><variable deviceid="5" variableid="1000" name="LIGHT_STATE">1</variable>
               <variable deviceid="5" variableid="1001" name="Brightness Percent">70</variable>
               <variable deviceid="6" variableid="1001" name="Brightness Percent">0</variable></r>"#,
        );
        assert!(light_is(&v, 5, true));
        assert!(!light_is(&v, 5, false));
        // No on/off variable: the level decides.
        assert!(light_is(&v, 6, false));
        assert!(!light_is(&v, 6, true));
        // Nothing known is never a confirmation.
        assert!(!light_is(&v, 7, true) && !light_is(&v, 7, false));
        assert_eq!(light_state(&v, 5), json!({ "id": 5, "on": true, "level": 70 }));
    }

    #[test]
    fn modes_use_the_thermostats_own_spelling() {
        let v = index(
            r#"<r><variable deviceid="9" variableid="1120" name="HVAC_MODES_LIST">Off,Heat,Cool,Auto</variable></r>"#,
        );
        assert_eq!(pick_mode(&v, 9, "HVAC_MODES_LIST", "cool", "system").unwrap(), "Cool");
        let e = pick_mode(&v, 9, "HVAC_MODES_LIST", "Dry", "system").unwrap_err();
        assert_eq!(e.status, 400);
        assert!(e.message.contains("Off, Heat, Cool, Auto"));
        let e = pick_mode(&v, 9, "FAN_MODES_LIST", "Auto", "fan").unwrap_err();
        assert_eq!(e.status, 409);
    }

    #[test]
    fn setpoint_numbers_are_sent_plainly() {
        assert_eq!(trim_number(72.0), "72");
        assert_eq!(trim_number(21.5), "21.5");
    }

    #[test]
    fn a_fan_steps_to_the_next_speed_and_stops_at_the_ends() {
        let go = |step: &str, now: Option<i64>, top| fan_move("Fan", None, None, Some(step), now, top);
        assert_eq!(go("up", Some(3), Some(4)).unwrap(), FanMove::Speed(4));
        assert_eq!(go("up", Some(0), Some(4)).unwrap(), FanMove::Speed(1));
        assert_eq!(go("down", Some(3), Some(4)).unwrap(), FanMove::Speed(2));
        // The Director itself would go on at the other end: from the highest to the lowest speed and back.
        assert!(go("up", Some(4), Some(4)).unwrap_err().message.contains("highest speed"));
        assert!(go("down", Some(1), Some(4)).unwrap_err().message.contains("lowest speed"));
        assert!(go("down", Some(0), Some(4)).unwrap_err().message.contains("is off"));
        // Without a number of speeds, or without a speed, all that is left is the fan's own step.
        assert_eq!(go("up", Some(4), None).unwrap(), FanMove::Cycle(true));
        assert_eq!(go("down", None, Some(4)).unwrap(), FanMove::Cycle(false));
        let to = |n| fan_move("Fan", None, Some(n), None, Some(1), Some(4));
        assert_eq!((to(0).unwrap(), to(4).unwrap()), (FanMove::Off, FanMove::Speed(4)));
        assert_eq!((to(5).unwrap_err().status, to(-1).unwrap_err().status), (400, 400));
        assert_eq!(fan_move("Fan", None, None, None, None, None).unwrap_err().status, 400);
    }

    #[test]
    fn a_fan_goes_back_to_the_speed_it_had() {
        let v = |on: i64, speed: i64| index(&format!(r#"<r><variable deviceid="5" variableid="1" name="IS_ON">{on}</variable><variable deviceid="5" variableid="2" name="CURRENT_SPEED">{speed}</variable></r>"#));
        assert_eq!(fan_undo(5, fan_speed(&v(1, 3), 5)), json!([{ "op": "fan", "args": { "id": 5, "speed": 3 } }]));
        assert_eq!(fan_undo(5, fan_speed(&v(0, 3), 5)), json!([{ "op": "fan", "args": { "id": 5, "speed": 0 } }]), "off is off, whatever speed it names");
        assert_eq!(fan_undo(5, fan_speed(&v(1, 3), 6)), json!([]), "it said nothing: there is no way back");
    }

    #[test]
    fn a_thermostat_goes_back_to_what_it_had() {
        // A setpoint is restored as its number, a mode as the spelling it had, nothing when it was not known.
        assert_eq!(climate_undo(95, "heat_setpoint", Some(json!(68.0))), json!([{ "op": "climate", "args": { "id": 95, "heat_setpoint": 68.0 } }]));
        assert_eq!(climate_undo(95, "cool_setpoint", Some(json!(75.0))), json!([{ "op": "climate", "args": { "id": 95, "cool_setpoint": 75.0 } }]));
        assert_eq!(climate_undo(95, "hvac_mode", Some(Value::from("Off".to_string()))), json!([{ "op": "climate", "args": { "id": 95, "hvac_mode": "Off" } }]));
        assert_eq!(climate_undo(95, "hvac_mode", None), json!([]), "it said nothing: there is no way back");
    }

    #[test]
    fn a_volume_that_goes_the_other_way_is_explained() {
        assert!(other_way(true, Some(30), Some(26)).unwrap().contains("reports 26, it was 30"));
        assert!(other_way(false, Some(26), Some(30)).is_some());
        assert_eq!(other_way(true, Some(30), Some(32)), None);
        assert_eq!(other_way(true, Some(30), Some(30)), None);
        assert_eq!(other_way(true, Some(-1), Some(26)), None);
        assert_eq!(other_way(false, Some(4), Some(-1)), None);
    }

    #[test]
    fn scale_defaults_to_fahrenheit() {
        let v = index(r#"<r><variable deviceid="9" variableid="1100" name="SCALE">Celsius</variable></r>"#);
        assert_eq!(scale_of(&v, 9), 'C');
        assert_eq!(scale_of(&v, 10), 'F');
    }

    #[tokio::test]
    async fn bad_arguments_are_refused_before_anything_is_sent() {
        // No Director is configured here, so anything that got past the checks would fail
        // with "not connected" instead of the 400 asserted below.
        let ctx = Ctx::new(c4_ctx::CtxConfig::default());
        let e = dispatch("key", json!({ "room": 1 }), &ctx).await.unwrap_err();
        assert_eq!(e.status, 400);
        let e = dispatch("key", json!({ "room": 1, "key": "warp" }), &ctx).await.unwrap_err();
        assert_eq!(e.status, 400);
        assert!(e.message.contains("warp"));
        let e = dispatch("nope", json!({}), &ctx).await.unwrap_err();
        assert_eq!(e.code, "unknown_op");
        for (op, args) in [("lock", json!({ "id": 1 })), ("shade", json!({ "move": "open" })), ("relay", json!({ "id": 1 })), ("shades_all", json!({ "room": 1 })), ("alarm", json!({ "arm": "Away" })), ("keypad", json!({ "id": 1 })), ("menu_make", json!({ "room": 1 })), ("menu_make", json!({ "room": 1, "menu": "nope" })), ("play", json!({ "room": 1, "kind": "song", "id": 2 })), ("restore", json!({ "room": 1, "watch": 5 }))] {
            assert_eq!(dispatch(op, args, &ctx).await.unwrap_err().status, 400, "{op}");
        }
        assert_eq!(dispatch("ping", json!({}), &ctx).await.unwrap()["pong"], true);
        assert!(dispatch("keys", json!({}), &ctx).await.unwrap()["keys"].as_array().unwrap().len() > 40);
    }
}
