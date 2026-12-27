//! What a room can watch and listen to.
//!
//! Wire shapes, all read from Composer's own requests to the lab controller (they are what
//! Composer sends for Room > Audio Video Devices) and listed in
//! `coverage/wire-dictionary.json`:
//!
//! - `SendToDevice(room, GET_AUDIO_DEVICES)`, `GET_VIDEO_DEVICES`, `GET_VIDEO_AUDIO_DEVICES`,
//!   `GET_VIDEOWALL_DEVICES`: no params, answer
//!   `<sources><source><id>36</id><type>HDMI</type></source>..</sources>`.
//! - `SendToDevice(room, GET_DEFAULT_VOLUME_INFO)`: answers `<DefaultVolumeInfo>` with
//!   `UseDefaultVolumes`, `DefaultAudioVolume`, `DefaultVideoVolume`, `MuteWhenPaused`.
//! - `GetBindingsByDevice(room)`: the end-points (`VIDEO_SELECTION`, `AUDIO_SELECTION`,
//!   `AUDIO_VOLUME`).
//! - `GetVariablesByDevice(room)`: what is on now.
//! - `GetItem(room)`: the room's saved state, `<RoomDeviceData>` with the ordered menus
//!   (`OrderedWatchList`, `OrderedListenList`, ...) the customer sees.
//!
//! The room setters (`SET_USE_DEFAULT_VOLUMES` and friends) are the ones the Python engine
//! sends in `engine/device_setup.py`: string values, `1` or `0` for yes and no.

use crate::model::{self, item_ref};
use c4_ctx::c4_core::{decode, item_type, Director, Element};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

/// How long one room's answer is reused.
const ROOM_TTL: Duration = Duration::from_secs(20);
/// How long the all-rooms table is reused.
const MATRIX_TTL: Duration = Duration::from_secs(60);
/// The type of the connection points that a room itself has: end-points, volumes, temperature.
const ROOM_CONTROL: i64 = 7;

/// The binding classes of a room that carry sound and picture.
const AV_CLASSES: [&str; 4] = ["VIDEO_SELECTION", "AUDIO_SELECTION", "AUDIO_VOLUME", "ONSCREEN_SELECTION"];

/// The menus of a room, as `(state tag, key, label)`.
const MENUS: [(&str, &str, &str); 6] = [
    ("OrderedWatchList", "watch", "Watch"),
    ("OrderedListenList", "listen", "Listen"),
    ("OrderedTVList", "tv", "Channels (TV)"),
    ("OrderedRadioList", "radio", "Stations (Radio)"),
    ("OrderedMovieList", "movies", "Movies"),
    ("OrderedMusicList", "music", "Music"),
];

/// `<sources><source><id>..</id><type>..</type></source></sources>` -> `[(id, connection)]`.
pub fn parse_sources(root: &Element) -> Vec<(i64, String)> {
    root.iter("source")
        .filter_map(|s| {
            let id = s.child_text("id")?.trim().parse::<i64>().ok()?;
            Some((id, s.child_text("type").unwrap_or("").trim().to_string()))
        })
        .collect()
}

async fn sources(d: &Director, room: i64, command: &str) -> AreaResult<Vec<(i64, String)>> {
    let r = d.send_to_device(room, command, "").await?.check()?;
    Ok(parse_sources(&r.root))
}

/// Plain words for a connection class the Director names.
pub fn connection_label(class: &str) -> String {
    match class {
        "HDMI" => "HDMI".into(),
        "RF_MINI_APP" => "App on a player".into(),
        "AUDIO_SELECTION" => "Room Audio End-Point".into(),
        "VIDEO_SELECTION" => "Room Video End-Point".into(),
        "SPEAKER" => "Built into the receiver".into(),
        "DIGITAL_OPTICAL" => "Optical".into(),
        "DIGITAL_COAX" => "Digital coax".into(),
        "STEREO" => "Stereo".into(),
        "COMPONENT" => "Component".into(),
        "COMPOSITE" => "Composite".into(),
        "DIGITAL_AUDIO_CLIENT" | "DIGITAL_AUDIO_SERVER" => "Network audio".into(),
        other => other.replace('_', " "),
    }
}

fn source_rows(items: &Items, list: &[(i64, String)], with_audio: Option<&HashSet<i64>>) -> Vec<Value> {
    list.iter()
        .map(|(id, class)| {
            let mut row = item_ref(items, *id);
            row["connection"] = json!(class);
            row["connection_label"] = json!(connection_label(class));
            if let Some(a) = with_audio {
                row["audio_path"] = json!(a.contains(id));
            }
            row
        })
        .collect()
}

fn truthy(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

/// `<DefaultVolumeInfo>` -> JSON. `None` when the room did not answer it.
pub fn parse_volume_info(root: &Element) -> Option<Value> {
    let v = root.iter("DefaultVolumeInfo").next()?;
    let num = |n: &str| v.child_text(n).and_then(|t| t.trim().parse::<i64>().ok());
    Some(json!({
        "use_defaults": v.child_text("UseDefaultVolumes").map(truthy).unwrap_or(false),
        "audio": num("DefaultAudioVolume"),
        "video": num("DefaultVideoVolume"),
        "mute_when_paused": v.child_text("MuteWhenPaused").map(truthy).unwrap_or(false),
    }))
}

/// The ordered menus out of a room's `<RoomDeviceData>` state.
pub fn parse_menus(items: &Items, state: &Element) -> Vec<Value> {
    MENUS
        .iter()
        .filter_map(|(tag, key, label)| {
            let list = state.child(tag)?;
            let mut rows: Vec<(bool, i64, Value)> = list
                .children_named("device")
                .filter_map(|d| {
                    let id = d.child_text("deviceid")?.trim().parse::<i64>().ok()?;
                    // Ids past 2^31 are built-in entries of the navigators, not project items.
                    if id <= 0 || id > i64::from(i32::MAX) || items.by_id(id).is_none() {
                        return None;
                    }
                    let order = d.child_text("order").and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
                    let hidden = d.child_text("hidden").map(truthy).unwrap_or(false);
                    let mut row = item_ref(items, id);
                    row["hidden"] = json!(hidden);
                    row["order"] = json!(order);
                    Some((hidden, order, row))
                })
                .collect();
            rows.sort_by_key(|(hidden, order, _)| (*hidden, *order));
            let shown = rows.iter().filter(|r| !r.0).count();
            Some(json!({
                "key": key,
                "label": label,
                "shown": shown,
                "hidden": rows.len() - shown,
                "devices": rows.into_iter().map(|r| r.2).collect::<Vec<_>>(),
            }))
        })
        .collect()
}

/// The `<state>` of a `GetItem` reply, parsed (it arrives as escaped XML text).
pub fn item_state(root: &Element) -> Option<Element> {
    let st = root.iter("state").next()?;
    if let Some(first) = st.children.first() {
        return Some(first.clone());
    }
    let text = st.text.trim();
    if text.is_empty() {
        return None;
    }
    Element::parse(text).ok()
}

fn room_node(items: &Items, id: i64) -> AreaResult<&decode::ItemNode> {
    match items.by_id(id) {
        Some(n) if n.item_type == item_type::ROOM => Ok(n),
        Some(n) => Err(AreaError::bad_request(format!("\"{}\" is not a room.", n.name))),
        None => Err(AreaError::not_found(format!("There is no room {id} in this project."))),
    }
}

/// The devices a sound or a picture goes through, in the order the controller gives them (the source first).
/// `CURRENT_AUDIO_PATH` and `CURRENT_VIDEO_PATH` hold `<devices><device><id/><provider_binding_id/>
/// <consumer_binding_id/></device>..</devices>` (sealed 4.3.0, 2026-12-23). `None`: a text of another kind.
pub fn path_ids(text: &str) -> Option<Vec<i64>> {
    let root = Element::parse(text).ok()?;
    let list = root.iter("devices").next()?;
    let ids: Vec<i64> = list.children_named("device").filter_map(|d| d.child_text("id")?.trim().parse().ok()).collect();
    (ids.len() == list.children.len()).then_some(ids)
}

/// The rooms of `LINKED_ROOM_LIST` by name, when it is a list of room numbers; else the text as it is.
fn linked(items: &Items, text: &str) -> String {
    let names: Option<Vec<String>> = text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| items.by_id(t.parse().ok()?).filter(|n| n.item_type == item_type::ROOM).map(|n| n.name.clone())).collect();
    names.filter(|n| !n.is_empty()).map_or_else(|| text.to_string(), |n| n.join(", "))
}

/// What is on in the room right now, from its variables.
fn now_playing(items: &Items, vars: &[decode::Variable]) -> Value {
    let get = |name: &str| vars.iter().find(|v| v.name == name).map(|v| v.value.trim().to_string());
    let dev = |name: &str| {
        get(name)
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|id| *id > 0)
            .map(|id| item_ref(items, id))
    };
    let flag = |name: &str| get(name).map(|v| truthy(&v));
    let num = |name: &str| get(name).and_then(|v| v.parse::<i64>().ok());
    let media_info = get("CURRENT MEDIA INFO")
        .filter(|v| !v.is_empty())
        .and_then(|v| Element::parse(&v).ok())
        .map(|e| e.to_json());
    let raw = |name: &str| get(name).filter(|v| !v.is_empty());
    let path = |name: &str| raw(name).and_then(|t| path_ids(&t)).map(|ids| ids.into_iter().map(|id| item_ref(items, id)).collect::<Vec<_>>());
    json!({
        "power": flag("POWER_STATE"),
        "selected": dev("CURRENT_SELECTED_DEVICE"),
        "audio": dev("CURRENT_AUDIO_DEVICE"),
        "video": dev("CURRENT_VIDEO_DEVICE"),
        "playing_audio": dev("PLAYING_AUDIO_DEVICE"),
        "volume": num("CURRENT_VOLUME"),
        "muted": flag("IS_MUTED"),
        "media_scene_active": flag("MEDIA_SCENE_ACTIVE"),
        "linked_rooms": raw("LINKED_ROOM_LIST").map(|t| linked(items, &t)),
        "audio_path": path("CURRENT_AUDIO_PATH"),
        "video_path": path("CURRENT_VIDEO_PATH"),
        "audio_path_raw": raw("CURRENT_AUDIO_PATH"),
        "video_path_raw": raw("CURRENT_VIDEO_PATH"),
        "media_info": media_info,
    })
}

fn endpoints(items: &Items, bindings: &[decode::Binding]) -> Vec<Value> {
    bindings
        .iter()
        .filter(|b| b.classes.iter().any(|c| AV_CLASSES.contains(&c.class.as_str())))
        .map(|b| {
            json!({
                "binding_id": b.binding_id,
                "name": b.name,
                "class": b.classes.first().map(|c| c.class.clone()),
                "bound": b.bound.iter().map(|e| {
                    let mut row = item_ref(items, e.device_id);
                    row["binding"] = json!(e.name);
                    row
                }).collect::<Vec<_>>(),
            })
        })
        .collect()
}

async fn read_room(ctx: &Ctx, id: i64) -> AreaResult<Value> {
    let items = ctx.items().await?;
    let node = room_node(&items, id)?;
    let d = ctx.director().await?;

    let audio = sources(&d, id, "GET_AUDIO_DEVICES").await?;
    let video = sources(&d, id, "GET_VIDEO_DEVICES").await?;
    let video_audio: HashSet<i64> = sources(&d, id, "GET_VIDEO_AUDIO_DEVICES").await?.into_iter().map(|s| s.0).collect();
    let wall = sources(&d, id, "GET_VIDEOWALL_DEVICES").await?;
    let volumes = parse_volume_info(&d.send_to_device(id, "GET_DEFAULT_VOLUME_INFO", "").await?.check()?.root);
    let bindings = decode::bindings(&d.get_bindings_by_device(id).await?.check()?.root);
    let vars = decode::variables(&d.get_variables_by_device(id).await?.check()?.root);
    let item = d.get_item(id).await?.check()?;
    let menus = item_state(&item.root).map(|st| parse_menus(&items, &st)).unwrap_or_default();

    Ok(json!({
        "id": id,
        "name": node.name,
        "location": model::location_of(&items, id),
        "listen": source_rows(&items, &audio, None),
        "watch": source_rows(&items, &video, Some(&video_audio)),
        "video_wall": source_rows(&items, &wall, None),
        "endpoints": endpoints(&items, &bindings),
        "now": now_playing(&items, &vars),
        "volumes": volumes,
        "menus": menus,
    }))
}

/// Op `room`: everything about one room's sound and picture.
pub async fn room(ctx: &Ctx, id: i64, fresh: bool) -> AreaResult {
    let key = format!("media:room:{id}");
    if fresh {
        ctx.invalidate(&key);
    }
    let v = ctx.cached(&key, ROOM_TTL, || read_room(ctx, id)).await?;
    Ok((*v).clone())
}

/// Which channel, station, album or movie a room says is on: its type word and number, and the number of the variable that
/// tells it. The value of `CURRENT MEDIA INFO` is not a text but elements.
fn media_now(root: &Element) -> (Option<i64>, Option<(String, i64)>) {
    let Some(v) = root.iter("variable").find(|v| v.attr("name") == Some("CURRENT MEDIA INFO")) else { return (None, None) };
    let info = v.iter("mediainfo").next().and_then(|i| {
        let id = i.child_text("mediaid")?.trim().parse::<i64>().ok().filter(|n| *n > 0)?;
        Some((i.child_text("mediatype")?.trim().to_string(), id))
    });
    (v.attr("variableid").and_then(|t| t.trim().parse().ok()), info)
}

/// Op `now`: only what is on in a room, read now. One question to the controller.
pub async fn now(ctx: &Ctx, id: i64) -> AreaResult {
    let items = ctx.items().await?;
    let node = room_node(&items, id)?;
    let d = ctx.director().await?;
    let reply = d.get_variables_by_device(id).await?.check()?;
    let vars = decode::variables(&reply.root);
    let mut v = now_playing(&items, &vars);
    let (variable, on) = media_now(&reply.root);
    v["media_variable"] = json!(variable);
    if let Some((wire, media)) = on.filter(|_| !v["selected"].is_null()) {
        v["media"] = crate::store::titled(ctx, &wire, media).await?;
    }
    v["room"] = json!(id);
    v["name"] = json!(node.name);
    Ok(v)
}

/// The rooms with an audio and with a video end-point that is set, from one reply about all rooms (`GetBindingsByType`,
/// type 7). Only those can play something: a big house has many rooms without, and a Director answers one question
/// after the other. `None`: the reply says nothing about rooms.
pub fn parse_ends(root: &Element) -> Option<(HashSet<i64>, HashSet<i64>)> {
    let (mut audio, mut video, mut told) = (HashSet::new(), HashSet::new(), false);
    for b in root.iter("binding") {
        let Some(room) = b.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
        let name = b.child_text("name").unwrap_or("").trim();
        let to = if name.starts_with("Audio End-Point") { &mut audio } else if name.starts_with("Video End-Point") { &mut video } else { continue };
        told = true;
        if matches!(b.child_text("isbound").unwrap_or("").trim(), "1" | "True" | "true") {
            to.insert(room);
        }
    }
    told.then_some((audio, video))
}

/// What a room can listen to, and what it can watch.
async fn both(d: &Director, room: i64, ends: &Option<(HashSet<i64>, HashSet<i64>)>) -> AreaResult<(Vec<(i64, String)>, Vec<(i64, String)>)> {
    let (hears, sees) = ends.as_ref().map_or((true, true), |(a, v)| (a.contains(&room), v.contains(&room)));
    let audio = if hears { sources(d, room, "GET_AUDIO_DEVICES").await? } else { vec![] };
    let video = if sees { sources(d, room, "GET_VIDEO_DEVICES").await? } else { vec![] };
    Ok((audio, video))
}

async fn read_matrix(ctx: &Ctx) -> AreaResult<Value> {
    let items = ctx.items_named().await?;
    let d = ctx.director().await?;
    let rooms = items.rooms();
    // source id -> room id -> (listen, watch)
    let mut cells: BTreeMap<i64, BTreeMap<i64, (bool, bool)>> = BTreeMap::new();
    let mut order: Vec<i64> = Vec::new();
    let mut room_rows = Vec::new();
    // Not known: every room is asked.
    let ends = match d.get_bindings_by_type(ROOM_CONTROL, Some(false)).await.and_then(|r| r.check()) {
        Ok(r) => parse_ends(&r.root),
        Err(_) => None,
    };
    for r in &rooms {
        let (audio, video) = both(&d, r.id, &ends).await?;
        for (id, _) in &audio {
            if !cells.contains_key(id) {
                order.push(*id);
            }
            cells.entry(*id).or_default().entry(r.id).or_default().0 = true;
        }
        for (id, _) in &video {
            if !cells.contains_key(id) {
                order.push(*id);
            }
            cells.entry(*id).or_default().entry(r.id).or_default().1 = true;
        }
        room_rows.push(json!({
            "id": r.id,
            "name": r.name,
            "location": model::location_of(&items, r.id),
            "listen": audio.len(),
            "watch": video.len(),
        }));
    }
    let sources: Vec<Value> = order
        .iter()
        .map(|id| {
            let mut row = item_ref(&items, *id);
            let per_room: BTreeMap<String, Value> = cells[id]
                .iter()
                .map(|(room, (listen, watch))| (room.to_string(), json!({ "listen": listen, "watch": watch })))
                .collect();
            row["rooms"] = json!(per_room);
            row
        })
        .collect();
    Ok(json!({ "rooms": room_rows, "sources": sources }))
}

/// Op `matrix`: every source against every room.
pub async fn matrix(ctx: &Ctx, fresh: bool) -> AreaResult {
    if fresh {
        ctx.invalidate("media:matrix");
    }
    let v = ctx.cached("media:matrix", MATRIX_TTL, || read_matrix(ctx)).await?;
    Ok((*v).clone())
}

/// What the caller wants changed in a room's default volumes. Absent = leave as it is.
#[derive(Debug, Default, serde::Deserialize)]
pub struct VolumeChange {
    /// The room.
    pub room: i64,
    /// Use the default volumes when the room turns on.
    pub use_defaults: Option<bool>,
    /// Default volume for listening, 0 to 100.
    pub audio: Option<i64>,
    /// Default volume for watching, 0 to 100.
    pub video: Option<i64>,
    /// Mute the room while the source is paused.
    pub mute_when_paused: Option<bool>,
}

/// Op `room_volumes` (write): set a room's default volumes, then read them back.
///
/// Sent as the Python engine sends them (`engine/device_setup.py`, `room()`):
/// `SET_USE_DEFAULT_VOLUMES USE_DEFAULTS`, `SET_DEFAULT_AUDIO_VOLUME DEFAULT_VAL`,
/// `SET_DEFAULT_VIDEO_VOLUME DEFAULT_VAL`, `SET_MUTE_WHEN_PAUSED ENABLED`, yes and no as
/// `1` and `0`. Confirmed by `GET_DEFAULT_VOLUME_INFO`.
pub async fn set_volumes(ctx: &Ctx, change: VolumeChange) -> AreaResult {
    let id = change.room;
    let items = ctx.items().await?;
    let name = room_node(&items, id)?.name.clone();
    for (label, v) in [("listening", change.audio), ("watching", change.video)] {
        if let Some(v) = v {
            if !(0..=100).contains(&v) {
                return Err(AreaError::bad_request(format!(
                    "The default volume for {label} must be between 0 and 100."
                )));
            }
        }
    }
    if change.use_defaults.is_none()
        && change.audio.is_none()
        && change.video.is_none()
        && change.mute_when_paused.is_none()
    {
        return Err(AreaError::bad_request("Nothing to change."));
    }
    let d = ctx.director().await?;
    let yes_no = |b: bool| if b { "1" } else { "0" };
    // How it was, for the way back. A room that does not say so is changed all the same, and has none.
    let was = d.send_to_device(id, "GET_DEFAULT_VOLUME_INFO", "").await.ok().and_then(|r| r.check().ok()).and_then(|r| parse_volume_info(&r.root)).unwrap_or(Value::Null);
    let mut undo = json!({ "room": id });
    let mut known = true;
    for (key, given) in [("audio", change.audio.is_some()), ("video", change.video.is_some()), ("use_defaults", change.use_defaults.is_some()), ("mute_when_paused", change.mute_when_paused.is_some())] {
        if given {
            known &= !was[key].is_null();
            undo[key] = was[key].clone();
        }
    }
    if let Some(v) = change.audio {
        d.device_request(id, "SET_DEFAULT_AUDIO_VOLUME", &[("DEFAULT_VAL", &v.to_string())])
            .await?
            .check()?;
    }
    if let Some(v) = change.video {
        d.device_request(id, "SET_DEFAULT_VIDEO_VOLUME", &[("DEFAULT_VAL", &v.to_string())])
            .await?
            .check()?;
    }
    if let Some(v) = change.use_defaults {
        d.device_request(id, "SET_USE_DEFAULT_VOLUMES", &[("USE_DEFAULTS", yes_no(v))])
            .await?
            .check()?;
    }
    if let Some(v) = change.mute_when_paused {
        d.device_request(id, "SET_MUTE_WHEN_PAUSED", &[("ENABLED", yes_no(v))])
            .await?
            .check()?;
    }
    ctx.invalidate(&format!("media:room:{id}"));
    let after = parse_volume_info(&d.send_to_device(id, "GET_DEFAULT_VOLUME_INFO", "").await?.check()?.root)
        .ok_or_else(|| AreaError::not_confirmed(format!("\"{name}\" did not answer with its default volumes.")))?;
    let mut wrong = Vec::new();
    if let Some(v) = change.audio {
        if after["audio"] != json!(v) {
            wrong.push("the listening volume");
        }
    }
    if let Some(v) = change.video {
        if after["video"] != json!(v) {
            wrong.push("the watching volume");
        }
    }
    if let Some(v) = change.use_defaults {
        if after["use_defaults"] != json!(v) {
            wrong.push("\"use default volumes\"");
        }
    }
    if let Some(v) = change.mute_when_paused {
        if after["mute_when_paused"] != json!(v) {
            wrong.push("\"mute when paused\"");
        }
    }
    if !wrong.is_empty() {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the change, but \"{name}\" still has its old value for {}.",
            wrong.join(" and ")
        ))
        .with_detail(json!({ "volumes": after })));
    }
    let mut out = json!({ "room": id, "name": name, "volumes": after });
    if known {
        out["undo"] = json!([{ "op": "room_volumes", "args": undo }]);
    } else {
        out["note"] = json!("The room did not say what it was before, so this cannot be taken back.");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rooms_with_an_end_point_are_asked() {
        let point = |room: i64, name: &str, bound: &str| format!("<binding><type>7</type><name>{name}</name><deviceid>{room}</deviceid><bindingid>2</bindingid><isbound>{bound}</isbound><boundprovider><bound><deviceid>9</deviceid></bound></boundprovider></binding>");
        let all = [point(20, "Audio End-Point 1", "True"), point(20, "Video End-Point", "False"), point(21, "Audio End-Point 1", "0"), point(21, "Audio End-Point 2", "1"), point(22, "Video End-Point", "1"), point(23, "Video's Audio End-Point 1", "1"), point(23, "Audio End-Point 1", "False")].concat();
        let (audio, video) = parse_ends(&Element::parse(&format!("<c4soap><bindings>{all}</bindings></c4soap>")).unwrap()).unwrap();
        assert_eq!((audio, video), (HashSet::from([20, 21]), HashSet::from([22])));
        // A reply without a word about rooms: nobody is left out.
        assert!(parse_ends(&Element::parse("<c4soap><data>Invalid binding type</data></c4soap>").unwrap()).is_none());
    }
    #[test]
    fn a_room_names_what_it_plays() {
        // As a sealed 4.3.0 answers it.
        let of = |x: &str| media_now(&Element::parse(&format!("<c4soap><variables><variable deviceid=\"18\" variableid=\"1031\" name=\"CURRENT MEDIA INFO\" type=\"13\">{x}</variable></variables></c4soap>")).unwrap());
        assert_eq!(of("<mediainfo><deviceid>231</deviceid><queueid>0</queueid><mediaid>72</mediaid><mediatype>BROADCAST_AUDIO</mediatype></mediainfo>"), (Some(1031), Some(("BROADCAST_AUDIO".into(), 72))));
        assert_eq!(of(""), (Some(1031), None));
    }

    #[test]
    fn sources_are_read_from_a_room_reply() {
        let xml = "<c4soap name=\"SendToDevice\" result=\"1\"><sources>\
                   <source><id>36</id><type>HDMI</type></source>\
                   <source><id>405</id><type>RF_MINI_APP</type></source>\
                   <source><id>x</id><type>HDMI</type></source></sources></c4soap>";
        let root = Element::parse(xml).unwrap();
        assert_eq!(parse_sources(&root), vec![(36, "HDMI".to_string()), (405, "RF_MINI_APP".to_string())]);
        let empty = Element::parse("<c4soap name=\"SendToDevice\" result=\"1\"><sources/></c4soap>").unwrap();
        assert!(parse_sources(&empty).is_empty());
        let none = Element::parse("<c4soap name=\"SendToDevice\" result=\"1\"/>").unwrap();
        assert!(parse_sources(&none).is_empty());
    }

    #[test]
    fn a_path_is_read_into_its_devices() {
        // As a sealed 4.3.0 gave it: the player first, then the receiver it goes through.
        let t = "<devices><device><id>84</id><provider_binding_id>4000</provider_binding_id><consumer_binding_id>0</consumer_binding_id></device><device><id>74</id><provider_binding_id>7000</provider_binding_id><consumer_binding_id>3001</consumer_binding_id></device></devices>";
        assert_eq!(path_ids(t), Some(vec![84, 74]));
        assert_eq!(path_ids("<devices/>"), Some(vec![]));
        assert_eq!(path_ids("84,74"), None, "another kind of text is not guessed at");
        assert_eq!(path_ids("<devices><device><name>x</name></device></devices>"), None);
    }

    #[test]
    fn default_volumes_are_read() {
        let xml = "<c4soap name=\"SendToDevice\" result=\"1\"><DefaultVolumeInfo>\
                   <UseDefaultVolumes>True</UseDefaultVolumes><DefaultAudioVolume>25</DefaultAudioVolume>\
                   <DefaultVideoVolume>40</DefaultVideoVolume><MuteWhenPaused>False</MuteWhenPaused>\
                   </DefaultVolumeInfo></c4soap>";
        let v = parse_volume_info(&Element::parse(xml).unwrap()).unwrap();
        assert_eq!(v["use_defaults"], json!(true));
        assert_eq!(v["audio"], json!(25));
        assert_eq!(v["video"], json!(40));
        assert_eq!(v["mute_when_paused"], json!(false));
        assert!(parse_volume_info(&Element::parse("<c4soap result=\"1\"/>").unwrap()).is_none());
    }

    #[test]
    fn the_state_of_an_item_is_unescaped_and_parsed() {
        let xml = "<c4soap name=\"GetItem\" result=\"1\"><item><id>31</id><state>\
                   &lt;RoomDeviceData&gt;&lt;EqHidden&gt;True&lt;/EqHidden&gt;&lt;/RoomDeviceData&gt;\
                   </state></item></c4soap>";
        let st = item_state(&Element::parse(xml).unwrap()).unwrap();
        assert_eq!(st.name, "RoomDeviceData");
        assert_eq!(st.child_text("EqHidden"), Some("True"));
    }

    #[test]
    fn connection_classes_get_plain_words() {
        assert_eq!(connection_label("RF_MINI_APP"), "App on a player");
        assert_eq!(connection_label("SOME_NEW_CLASS"), "SOME NEW CLASS");
    }
}
