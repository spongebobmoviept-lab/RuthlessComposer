//! What plays where, with volume, mute and rooms. The Media Sessions agent only keeps the top of the volume slider. The
//! sessions belong to the controller's own session manager, which has a call of its own
//! (`control4_agent_media_sessions.c4a.dll.cs:589`): asked at the agent, the same commands answer with nothing and do
//! nothing.
//!
//! Measured: a volume moves there in steps, a loud one takes some seconds; it never goes above the top of the slider; a
//! session that is over answers with nothing. `GET_SESSION_ROOMS` also names the rooms that could join; OS 3
//! answered it with an empty list for a while, so volume and mute of a room come from the room itself.

use crate::extra::{changed, find, first, lost, send};
use crate::state::{child_i64, truthy, Names};
use c4_ctx::c4_core::{payload, xml::Element, Param};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::HashMap;
use std::time::Duration;

async fn manager(ctx: &Ctx, command: &str, params: &[(&str, &str)]) -> AreaResult<Element> {
    let px: String = params.iter().map(|(n, v)| payload::cmd_param(n, v, if v.parse::<i64>().is_ok() { "INTEGER" } else { "STRING" })).collect();
    let r = ctx.call("SendToMediaSessionManager", &[Param::number("iddevice", 0), Param::raw("data", payload::simple_command(command, &px))]).await?;
    let why = r.root.iter("error").next().map(|e| e.text.trim().to_string());
    match why {
        Some(why) if why.contains("another navigator") => Err(AreaError::conflict("Somebody else is moving this volume right now. Try again in a moment.")),
        Some(why) => Err(AreaError::fault(command, why)),
        None => Ok(r.root),
    }
}

/// Volume and mute. `None`: the devices only know louder and quieter, or no mute. A volume of -1 has not been said yet.
fn heard(volume: Option<&str>, muted: Option<&str>) -> Value {
    json!({ "volume": volume.and_then(|v| v.trim().parse::<i64>().ok()).filter(|v| *v >= 0), "takes_number": volume.is_some(), "muted": muted.map(truthy) })
}
fn sound(e: &Element) -> Value {
    let when = |has: &str, t: &'static str| truthy(first(e, has)).then(|| first(e, t));
    heard(when("has_discrete_volume", "volume_level"), when("has_discrete_mute", "muted"))
}
async fn room_sound(ctx: &Ctx, room: i64) -> AreaResult<Value> {
    let r = ctx.director().await?.get_variables_by_device(room).await?.check()?;
    let var = |name: &str| r.root.iter("variable").find(|v| v.attr("name") == Some(name)).map(|v| v.text.as_str());
    let when = |has: &str, t: &str| var(has).is_some_and(truthy).then(|| var(t)).flatten();
    Ok(heard(when("HAS_DISCRETE_VOLUME", "CURRENT_VOLUME"), when("HAS_DISCRETE_MUTE", "IS_MUTED")))
}
fn room_ids(e: &Element) -> Vec<i64> { first(e, "roomids").split([',', ' ']).filter_map(|x| x.parse().ok()).collect() }

fn said(rooms: &HashMap<i64, Value>) -> bool { rooms.values().any(|r| r["volume"].is_i64()) }
async fn room_sounds(ctx: &Ctx, e: &Element) -> AreaResult<HashMap<i64, Value>> {
    let mut rooms = HashMap::new();
    for id in room_ids(e) { rooms.insert(id, room_sound(ctx, id).await?); }
    Ok(rooms)
}

/// `rooms`: volume and mute of each room of the session; `known`: the answer of `GET_SESSION_ROOMS`.
fn session_json(e: &Element, rooms: &HashMap<i64, Value>, known: &Element, names: &Names) -> Value {
    let media = e.iter("mediainfo").next();
    let m = |t: &str| media.map(|m| first(m, t)).unwrap_or("");
    let device = [m("medSrcDev"), m("deviceid"), first(e, "deviceid")].iter().filter_map(|x| x.parse::<i64>().ok()).find(|x| *x > 0).unwrap_or(0);
    let name = |id: i64| names.name(id).unwrap_or("").to_string();
    let inside = room_ids(e);
    let room = |id: &i64| { let mut r = rooms.get(id).cloned().unwrap_or_else(|| json!({})); r["id"] = json!(id); r["name"] = json!(name(*id)); r };
    let more: Vec<Value> = known.iter("room").filter_map(|x| child_i64(x, "id")).filter(|id| !inside.contains(id)).map(|id| json!({ "id": id, "name": name(id) })).collect();
    let title = ["channel", "title", "description"].iter().map(|t| m(t)).find(|t| !t.is_empty()).unwrap_or("");
    let mut out = sound(e);
    // Rooms that have not said a volume yet count as 0 in the volume of the session.
    if !said(rooms) { out["volume"] = Value::Null }
    for (k, v) in [("id", json!(child_i64(e, "sessionid"))), ("device_id", json!(device)), ("device", json!(name(device))), ("title", json!(title)), ("artist", json!(m("artist"))), ("rooms", inside.iter().map(room).collect()), ("more", json!(more))] { out[k] = v }
    out
}

/// The top of the volume slider, and what it may be.
async fn limits(ctx: &Ctx, agent: i64) -> AreaResult<(i64, i64, i64)> {
    let info = send(ctx, agent, "GET_AGENT_INFO", &[]).await?;
    let n = |t: &str, or: i64| first(&info, t).parse::<i64>().unwrap_or(or);
    Ok((n("upper_volume_threshold", 100), n("min_upper_volume_threshold", 0), n("max_upper_volume_threshold", 100)))
}

pub async fn sessions(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "agent_media_sessions", "Media Sessions").await?;
    let (limit, min, max) = limits(ctx, agent).await?;
    let names = Names::load(ctx).await?;
    // The core holds this question back on a system that is look only: it does not know that it only asks.
    let playing = match manager(ctx, "GET_SESSIONS", &[]).await { Ok(r) => Some(r), Err(e) if e.code == "read_only" => None, Err(e) => return Err(e) };
    let mut out = Vec::new();
    for e in playing.iter().flat_map(|r| r.iter("mediasession")) {
        let known = manager(ctx, "GET_SESSION_ROOMS", &[("SESSION_ID", first(e, "sessionid"))]).await?;
        out.push(session_json(e, &room_sounds(ctx, e).await?, &known, &names));
    }
    Ok(json!({ "agent_id": agent, "limit": limit, "min": min, "max": max, "seen": playing.is_some(), "sessions": out }))
}

pub async fn volume_limit_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let v = args.i64("value")?;
    let agent = find(ctx, "agent_media_sessions", "Media Sessions").await?;
    let (was, min, max) = limits(ctx, agent).await?;
    if v < min || v > max { return Err(AreaError::bad_request(format!("The limit goes from {min} to {max}."))) }
    send(ctx, agent, "SET_UPPER_VOLUME_THRESHOLD", &[("upper_volume_threshold", &v.to_string())]).await?;
    changed(ctx);
    let (now, ..) = limits(ctx, agent).await?;
    if now != v { return Err(lost(&format!("the limit is still {now}"))) }
    Ok(json!({ "value": v, "undo": [{ "op": "volume_limit_set", "args": { "value": was } }] }))
}

async fn session(ctx: &Ctx, id: i64) -> AreaResult<Option<Element>> {
    Ok(manager(ctx, "GET_SESSIONS", &[]).await?.iter("mediasession").find(|e| child_i64(e, "sessionid") == Some(id)).cloned())
}
async fn playing(ctx: &Ctx, id: i64) -> AreaResult<Element> { session(ctx, id).await?.ok_or_else(|| AreaError::not_found("This is not playing any more.")) }
/// Looks at the session until it is as asked, or has not moved for two seconds.
async fn until(ctx: &Ctx, id: i64, done: impl Fn(Option<&Element>) -> bool) -> AreaResult<bool> {
    let (mut now, mut still) = (session(ctx, id).await?, 0);
    while !done(now.as_ref()) {
        if still == 7 { return Ok(false) }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let next = session(ctx, id).await?;
        still = if next == now { still + 1 } else { 0 };
        now = next;
    }
    Ok(true)
}

/// Volume (to a number, or one step), mute, and which rooms play along.
pub async fn session_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("session_id")?;
    let was = playing(ctx, id).await?;
    let sid = id.to_string();
    let old = sound(&was);
    let back = |what: Value| { let mut a = what; a["session_id"] = json!(id); json!([{ "op": "session_set", "args": a }]) };
    let undo = if let Some(v) = args.opt_i64("volume")? {
        let (limit, ..) = limits(ctx, find(ctx, "agent_media_sessions", "Media Sessions").await?).await?;
        if !(0..=limit).contains(&v) { return Err(AreaError::bad_request(format!("The volume goes from 0 to {limit}, the top of the volume slider."))) }
        if old["takes_number"] == false { return Err(AreaError::conflict("What plays here only knows louder and quieter, not a number.")) }
        let known = said(&room_sounds(ctx, &was).await?);
        let v = v.to_string();
        let p = [("SESSION_ID", sid.as_str()), ("VOL_LEVEL", &v), ("NAV_ID", "composer")];
        // A room that has not said its volume yet counts as -1 and lands one too low, the second time it is right.
        let mut there = false;
        for _ in 0..2 {
            manager(ctx, "BEGIN_VOL_SLIDER", &p).await?;
            manager(ctx, "END_VOL_SLIDER", &p).await?;
            there = until(ctx, id, |e| e.is_none_or(|e| first(e, "volume_level") == v)).await?;
            if there { break }
        }
        if !there { return Err(lost("the volume did not get there")) }
        known.then(|| back(json!({ "volume": old["volume"] })))
    } else if let Some(step) = args.opt_str("step")? {
        let command = match step { "up" => "PULSE_VOL_UP", "down" => "PULSE_VOL_DOWN", _ => return Err(AreaError::bad_request("A step is \"up\" or \"down\".")) };
        manager(ctx, command, &[("SESSION_ID", &sid)]).await?;
        None
    } else if let Some(on) = args.opt_bool("muted")? {
        if old["muted"].is_null() { return Err(AreaError::conflict("What plays here cannot be muted.")) }
        manager(ctx, "SET_MUTE_STATE", &[("SESSION_ID", &sid), ("MUTE_STATE", if on { "1" } else { "0" })]).await?;
        if !until(ctx, id, |e| e.is_none_or(|e| truthy(first(e, "muted")) == on)).await? { return Err(lost(if on { "the sound is still on" } else { "it is still muted" })) }
        Some(back(json!({ "muted": !on })))
    } else {
        let room = args.i64("room_id").map_err(|_| AreaError::bad_request("Say what to change: volume, step, muted, or room_id with plays."))?;
        let plays = args.bool("plays")?;
        if room_ids(&was).contains(&room) == plays { return Ok(json!({ "session_id": id })) }
        if !plays && room_ids(&was).len() == 1 { return Err(AreaError::conflict("This is the last room. Turn the session off instead.")) }
        manager(ctx, if plays { "ADD_ROOMS" } else { "REMOVE_ROOMS" }, &[("SESSION_ID", &sid), ("ROOM_IDS", &room.to_string())]).await?;
        if !until(ctx, id, |e| e.is_none_or(|e| room_ids(e).contains(&room) == plays)).await? { return Err(lost(if plays { "the room does not play along" } else { "the room still plays" })) }
        Some(back(json!({ "room_id": room, "plays": !plays })))
    };
    changed(ctx);
    Ok(match undo { Some(u) => json!({ "session_id": id, "undo": u }), None => json!({ "session_id": id }) })
}

/// Off in every room of one session, or in the whole house.
pub async fn sessions_off(ctx: &Ctx, args: &Args) -> AreaResult {
    let one = args.opt_i64("session_id")?;
    let was: Vec<i64> = match one {
        Some(id) => { playing(ctx, id).await?; vec![id] }
        None => manager(ctx, "GET_SESSIONS", &[]).await?.iter("mediasession").filter_map(|e| child_i64(e, "sessionid")).collect(),
    };
    match one {
        Some(id) => manager(ctx, "SESSION_OFF", &[("SESSION_ID", &id.to_string())]).await?,
        None => manager(ctx, "ALL_SESSIONS_OFF", &[]).await?,
    };
    let mut on = Vec::new();
    for id in &was { if !until(ctx, *id, |e| e.is_none()).await? { on.push(*id) } }
    changed(ctx);
    if !on.is_empty() { return Err(lost(if one.is_some() { "it still plays" } else { "something still plays" })) }
    Ok(json!({ "off": was.len() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_with_its_rooms() {
        let e = Element::parse("<mediasession><sessionid>1003</sessionid><deviceid>84</deviceid><roomids>15,28</roomids><has_discrete_volume>True</has_discrete_volume><volume_level>20</volume_level><has_discrete_mute>False</has_discrete_mute><muted>False</muted><mediainfo><title>Blue</title><deviceid>84</deviceid></mediainfo></mediasession>").unwrap();
        let known = Element::parse("<rooms><room><id>15</id></room><room><id>17</id></room><room><id>28</id></room></rooms>").unwrap();
        let rooms = HashMap::from([(15, heard(Some("20"), Some("1"))), (28, heard(Some("-1"), None))]);
        let names = Names::from_pairs(&[(15, "Kitchen", 0, ""), (17, "Living Room", 0, ""), (28, "Patio", 0, ""), (84, "Music Player", 13, "Rack")]);
        let v = session_json(&e, &rooms, &known, &names);
        assert_eq!((&v["device"], &v["title"], &v["volume"], &v["muted"]), (&json!("Music Player"), &json!("Blue"), &json!(20), &Value::Null));
        assert_eq!(v["rooms"], json!([{ "id": 15, "name": "Kitchen", "volume": 20, "takes_number": true, "muted": true }, { "id": 28, "name": "Patio", "volume": null, "takes_number": true, "muted": null }]));
        assert_eq!(v["more"], json!([{ "id": 17, "name": "Living Room" }]));
    }
}
