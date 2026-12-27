//! Wake/Sleep: wakes a room at a time with light, music and shades, and lets it fall asleep again.
//!
//! One record per room (F4 of `FACTS-TESTED-AGENTS.md`). The agent checks nothing: an hour 30 and a
//! room that is not there are stored, and a second record for a room is dropped without a word. So
//! everything is checked here. What people set on their touch screen (on or off, their own time) is a
//! second record, read with `GET_WAKEUPGOODNIGHT_LIST`.

use crate::extra::{ask, changed, find, flag, lost, send, try_send};
use crate::state::{truthy, Names};
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

const DAYS: &[&str] = &["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

#[derive(Debug, Clone, PartialEq)]
struct Wake {
    id: i64, room: i64, hour: i64, minute: i64,
    /// In week order; all seven is the agent's `all`.
    days: Vec<&'static str>,
    sleep: i64,
    /// Shown to the people, used when they change nothing, which light (0: all), seconds to full.
    lights: (bool, bool, i64, i64),
    media: (bool, bool), tv_only: bool, media_type: String, source: i64, item: i64,
    /// Which shade, 0: all.
    shades: (bool, bool, i64),
    /// Only hotels have it. Sent back as it was read.
    temp: (bool, bool, String, i64),
}
fn days(s: &str) -> Vec<&'static str> {
    let s = s.to_ascii_lowercase();
    DAYS.iter().copied().filter(|d| s.trim().is_empty() || s.contains("all") || s.split(',').any(|x| x.trim() == *d)).collect()
}
impl Wake {
    fn new(room: i64) -> Wake {
        Wake { id: 0, room, hour: 7, minute: 0, days: DAYS[..5].to_vec(), sleep: 30, lights: (true, true, 0, 10), media: (true, false), tv_only: true, media_type: "watch".into(), source: 0, item: 0, shades: (true, false, 0), temp: (false, false, "Cool".into(), 72) }
    }
    fn read(s: &Element) -> Wake {
        let part = |t: &str| s.child(t);
        let n = |t: &str, k: &str| part(t).and_then(|e| e.attr(k)).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        let b = |t: &str, k: &str| part(t).and_then(|e| e.attr(k)).is_some_and(truthy);
        let w = |t: &str, k: &str| part(t).and_then(|e| e.attr(k)).unwrap_or("").trim().to_string();
        let own = |k: &str| s.attr(k).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        Wake {
            id: own("id"), room: own("roomid"), hour: n("wakeuptime_default", "hour"), minute: n("wakeuptime_default", "min"), days: days(&w("wakeuptime_default", "days_default")), sleep: n("goodnighttime_default", "min"),
            lights: (b("lights", "visible"), b("lights", "enabled_default"), n("lights", "lightid_default"), n("lights", "ramprate_default")),
            media: (b("media", "visible"), b("media", "enabled_default")), tv_only: b("media", "tvonly"), media_type: w("media", "type_default"), source: n("media", "sourceid_default"), item: n("media", "mediaid_default"),
            shades: (b("blinds", "visible"), b("blinds", "enabled_default"), n("blinds", "blindid_default")),
            temp: (b("temp", "visible"), b("temp", "enabled_default"), w("temp", "mode_default"), n("temp", "setpoint_default")),
        }
    }
    fn xml(&self) -> String {
        let days = if self.days.len() == 7 { "all".to_string() } else { self.days.join(",") };
        let one = |b: bool| if b { 1 } else { 0 };
        format!(
            "<scene id=\"{}\" roomid=\"{}\"><wakeuptime_default hour=\"{}\" min=\"{}\" days_default=\"{days}\"/><goodnighttime_default min=\"{}\"/>\
             <lights visible=\"{}\" enabled_default=\"{}\" lightid_default=\"{}\" ramprate_default=\"{}\"/>\
             <media visible=\"{}\" enabled_default=\"{}\" mediaid_default=\"{}\" sourceid_default=\"{}\" tvonly=\"{}\" type_default=\"{}\"/>\
             <blinds visible=\"{}\" enabled_default=\"{}\" blindid_default=\"{}\"/><temp visible=\"{}\" enabled_default=\"{}\" mode_default=\"{}\" setpoint_default=\"{}\"/></scene>",
            self.id, self.room, self.hour, self.minute, self.sleep, one(self.lights.0), one(self.lights.1), self.lights.2, self.lights.3,
            one(self.media.0), one(self.media.1), self.item, self.source, flag(self.tv_only), c4_ctx::c4_core::xml::esc(&self.media_type),
            one(self.shades.0), one(self.shades.1), self.shades.2, one(self.temp.0), one(self.temp.1), c4_ctx::c4_core::xml::esc(&self.temp.2), self.temp.3,
        )
    }
    fn json(&self, names: &Names) -> Value {
        json!({
            "id": self.id, "room_id": self.room, "room": names.label(self.room), "hour": self.hour, "minute": self.minute, "days": self.days, "sleep_minutes": self.sleep,
            "lights_shown": self.lights.0, "lights_on": self.lights.1, "light_id": self.lights.2, "light": if self.lights.2 == 0 { "All lights".to_string() } else { names.label(self.lights.2) }, "ramp_s": self.lights.3,
            "media_shown": self.media.0, "media_on": self.media.1, "tv_only": self.tv_only, "media_type": self.media_type, "source_id": self.source, "item_id": self.item,
            "shades_shown": self.shades.0, "shades_on": self.shades.1, "shade_id": self.shades.2, "shade": if self.shades.2 == 0 { "All shades".to_string() } else { names.label(self.shades.2) },
        })
    }
    /// The temperature is shown in hotels only, whatever is sent.
    fn same(&self, kept: &Wake) -> bool { let mut k = kept.clone(); k.id = self.id; k.temp.0 = self.temp.0; *self == k }
}

async fn agent(ctx: &Ctx) -> AreaResult<i64> { find(ctx, "agent_wakeup", "Wake/Sleep").await }
async fn all(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Wake>> { Ok(send(ctx, agent, "GET_WAKEUPGOODNIGHTSCENE_LIST", &[]).await?.iter("scene").map(Wake::read).collect()) }
/// The room of a wake-up.
pub(crate) async fn room_of(ctx: &Ctx, agent: i64, id: i64) -> AreaResult<Option<i64>> { Ok(all(ctx, agent).await?.iter().find(|w| w.id == id).map(|w| w.room)) }
/// Whether the room's wake-up is switched on, by record number.
async fn on(ctx: &Ctx, agent: i64) -> AreaResult<Vec<(i64, bool)>> {
    let r = try_send(ctx, agent, "GET_WAKEUPGOODNIGHT_LIST").await?;
    let list = r.iter("wakeup").filter_map(|w| Some((w.attr("sceneid")?.trim().parse().ok()?, truthy(w.attr("enabled").unwrap_or(""))))).collect();
    Ok(list)
}

/// `wakes`: every room that wakes and sleeps, and the rooms that do not yet.
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let (all, on) = (all(ctx, agent).await?, on(ctx, agent).await?);
    let status = try_send(ctx, agent, "GET_AGENT_STATUS").await?;
    let hotel = status.descendants().any(|e| e.name == "hospitality_mode" && e.attr("active").is_some_and(truthy));
    let rows: Vec<Value> = all.iter().map(|w| { let mut v = w.json(&names); v["on"] = json!(on.iter().find(|o| o.0 == w.id).map(|o| o.1)); v }).collect();
    let mut rooms: Vec<Value> = ctx.items().await?.rooms().iter().map(|r| json!({ "id": r.id, "name": r.name })).collect();
    rooms.sort_by_key(|r| r["name"].as_str().unwrap_or("").to_lowercase());
    Ok(json!({ "agent_id": agent, "wakes": rows, "rooms": rooms, "hotel": hotel }))
}
/// `wake_choices`: the lights, shades and sources one room can wake with. Without `source_id` the
/// channels or stations are left out.
pub async fn choices(ctx: &Ctx, args: &Args) -> AreaResult {
    let room = args.i64("room_id")?;
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let items = ctx.items().await?;
    let here = |part: &[&str]| -> Vec<Value> {
        items.of_type(item_type::PROXY).iter().filter(|n| names.room_id(n.id) == room && part.contains(&crate::state::driver_base(n.driver_file.as_deref().unwrap_or("")).as_str()))
            .map(|n| json!({ "id": n.id, "name": n.name })).collect()
    };
    let id = room.to_string();
    let r = send(ctx, agent, "GET_MEDIA_SOURCES", &[("TYPE", "ALL"), ("ROOMID", &id)]).await?;
    let sources: Vec<Value> = r.iter("source").filter_map(|s| Some(json!({ "id": s.attr("id")?.trim().parse::<i64>().ok()?, "type": s.attr("type").unwrap_or("").to_ascii_lowercase(), "name": s.attr("name").unwrap_or("") }))).collect();
    let mut media = Vec::new();
    if let Some(s) = args.opt_i64("source_id")? {
        let kind = args.str_or("type", "watch")?;
        let r = send(ctx, agent, "GET_MEDIA_ITEMS_FOR_SOURCE", &[("TYPE", kind), ("ROOMID", &id), ("ID", &s.to_string())]).await?;
        media = r.iter("item").filter_map(|s| Some(json!({ "id": s.attr("id")?.trim().parse::<i64>().ok()?, "name": s.attr("name").unwrap_or("") }))).collect();
    }
    Ok(json!({ "room_id": room, "lights": here(&["light", "light_v2", "outlet_light"]), "shades": here(&["blind", "blindv2"]), "sources": sources, "items": media }))
}

fn change(w: &mut Wake, args: &Args) -> AreaResult<()> {
    for (k, min, max, to) in [("hour", 0, 23, &mut w.hour), ("minute", 0, 59, &mut w.minute), ("sleep_minutes", 1, 60, &mut w.sleep), ("ramp_s", 0, 600, &mut w.lights.3)] {
        if let Some(n) = args.opt_i64(k)? {
            if !(min..=max).contains(&n) { return Err(AreaError::bad_request(format!("{k} goes from {min} to {max}."))) }
            *to = n;
        }
    }
    for (k, to) in [("lights_shown", &mut w.lights.0), ("lights_on", &mut w.lights.1), ("media_shown", &mut w.media.0), ("media_on", &mut w.media.1), ("tv_only", &mut w.tv_only), ("shades_shown", &mut w.shades.0), ("shades_on", &mut w.shades.1)] {
        if let Some(b) = args.opt_bool(k)? { *to = b; }
    }
    for (k, to) in [("light_id", &mut w.lights.2), ("shade_id", &mut w.shades.2), ("source_id", &mut w.source), ("item_id", &mut w.item)] { if let Some(n) = args.opt_i64(k)? { *to = n; } }
    if let Some(t) = args.opt_str("media_type")? {
        if !["watch", "listen"].contains(&t) { return Err(AreaError::bad_request("media_type is watch or listen.")) }
        w.media_type = t.to_string();
    }
    if let Some(d) = args.get("days") {
        let list: Vec<String> = d.as_array().ok_or_else(|| AreaError::bad_request("days is a list of mon, tue, wed, thu, fri, sat, sun."))?.iter().filter_map(|x| x.as_str()).map(|x| x.to_ascii_lowercase()).collect();
        if let Some(x) = list.iter().find(|x| !DAYS.contains(&x.as_str())) { return Err(AreaError::bad_request(format!("\"{x}\" is not a day: mon, tue, wed, thu, fri, sat, sun."))) }
        if list.is_empty() { return Err(AreaError::bad_request("Pick at least one day. To stop it for a while, switch the wake-up off.")) }
        w.days = DAYS.iter().copied().filter(|x| list.iter().any(|l| l == x)).collect();
    }
    Ok(())
}
/// `wake_save`: without `id` a new one for a room. What is not given stays.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let there = all(ctx, agent).await?;
    let old = match args.opt_i64("id")? { Some(i) => Some(there.iter().find(|w| w.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no wake-up {i}.")))?), None => None };
    let room = match (&old, args.opt_i64("room_id")?) { (Some(o), None) => o.room, (_, Some(r)) => r, (None, None) => return Err(AreaError::bad_request("Say which room wakes.")) };
    let items = ctx.items().await?;
    if !items.rooms().iter().any(|r| r.id == room) { return Err(AreaError::not_found(format!("There is no room {room}."))) }
    if there.iter().any(|w| w.room == room && Some(w.id) != old.as_ref().map(|o| o.id)) { return Err(AreaError::conflict(format!("{} already has a wake-up. Each room has one.", names.label(room)))) }
    let mut w = old.clone().unwrap_or_else(|| Wake::new(room));
    w.room = room;
    change(&mut w, args)?;
    for (id, what) in [(w.lights.2, "light"), (w.shades.2, "shade")] { if id != 0 && names.room_id(id) != room { return Err(AreaError::bad_request(format!("That {what} is not in {}.", names.label(room)))) } }
    let (cmd, says) = if old.is_some() { ("MODIFY_WAKEUPGOODNIGHTSCENE", "scene_modified") } else { ("ADD_WAKEUPGOODNIGHTSCENE", "scene_added") };
    ask(ctx, agent, cmd, &[("scene", &w.xml())], &[says]).await?;
    changed(ctx);
    let kept = all(ctx, agent).await?.into_iter().find(|k| k.room == room).ok_or_else(|| lost("the room is not in the list"))?;
    if !w.same(&kept) { return Err(lost("the room keeps something else than what was sent").with_detail(kept.json(&names))) }
    let mut v = kept.json(&names);
    v["undo"] = match old { None => json!([{ "op": "wake_remove", "args": { "id": kept.id } }]), Some(o) => json!([{ "op": "wake_save", "args": back(&o, &names) }]) };
    Ok(v)
}
/// The arguments that make a room wake as it did.
fn back(o: &Wake, names: &Names) -> Value {
    let mut v = o.json(names);
    for k in ["room", "light", "shade"] { v.as_object_mut().unwrap().remove(k); }
    v
}
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let old = all(ctx, agent).await?.into_iter().find(|w| w.id == id).ok_or_else(|| AreaError::not_found(format!("There is no wake-up {id}.")))?;
    let mut make = back(&old, &names);
    make.as_object_mut().unwrap().remove("id");
    let mut gone = vec![];
    match on(ctx, agent).await { Ok(l) => make["on"] = json!(l.contains(&(id, true))), Err(e) => gone.push(format!("Whether {} was switched on could not be read ({}).", names.label(old.room), e.message)) }
    // Only a hotel shows it.
    if old.temp.0 || old.temp.1 { gone.push(format!("The temperature {} wakes with.", names.label(old.room))) }
    let kept = crate::back::keep(ctx, "wake", agent, id, &names.label(old.room), make, gone).await;
    ask(ctx, agent, "DELETE_WAKEUPGOODNIGHTSCENE", &[("sceneid", &id.to_string())], &["scene_deleted"]).await?;
    changed(ctx);
    if all(ctx, agent).await?.iter().any(|w| w.id == id) { return Err(lost("the wake-up is still there")) }
    Ok(kept.answer(ctx, json!({ "id": id, "room": names.label(old.room), "removed": true })).await)
}
/// `wake_switch`: the wake-up of a room on or off, as people do it on their touch screen.
pub async fn switch(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, want) = (args.i64("id")?, args.bool("on")?);
    let agent = agent(ctx).await?;
    let w = all(ctx, agent).await?.into_iter().find(|w| w.id == id).ok_or_else(|| AreaError::not_found(format!("There is no wake-up {id}.")))?;
    let was = on(ctx, agent).await?.iter().any(|o| *o == (id, true));
    ask(ctx, agent, if want { "ENABLE_WAKEUP" } else { "DISABLE_WAKEUP" }, &[("ROOMID", &w.room.to_string())], if was == want { &[] } else { &["wakeup_modified"] }).await?;
    changed(ctx);
    if !on(ctx, agent).await?.contains(&(id, want)) { return Err(lost(if want { "the wake-up is still off" } else { "the wake-up is still on" })) }
    Ok(json!({ "id": id, "on": want, "unchanged": was == want, "undo": if was == want { json!([]) } else { json!([{ "op": "wake_switch", "args": { "id": id, "on": was } }]) } }))
}
/// `wake_run`: do it now, to real lights and speakers.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, what) = (args.i64("id")?, args.str("what")?);
    let cmd = match what { "wake" => "EXECUTE_WAKEUP", "sleep" => "EXECUTE_GOODNIGHT", _ => return Err(AreaError::bad_request("what is wake or sleep.")) };
    let agent = agent(ctx).await?;
    if !all(ctx, agent).await?.iter().any(|w| w.id == id) { return Err(AreaError::not_found(format!("There is no wake-up {id}."))) }
    send(ctx, agent, cmd, &[("sceneid", &id.to_string())]).await?;
    Ok(json!({ "id": id, "sent": true, "note": "The lights and speakers of the room follow. The agent does not report it." }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What 4.3.0 gave back (F4).
    const KEPT: &str = r#"<scene id="1" roomid="23"><wakeuptime_default hour="7" min="30" days_default="mon,tue,wed,thu,fri"/><goodnighttime_default min="30"/><lights visible="true" enabled_default="true" lightid_default="0" ramprate_default="10"/><media visible="true" enabled_default="false" tvonly="true" sourceid_default="0" mediaid_default="0" type_default="watch"/><blinds visible="false" enabled_default="false" blindid_default="0"/><temp visible="false" enabled_default="false" mode_default="Cool" setpoint_default="72"/></scene>"#;

    #[test]
    fn a_record_survives_reading_and_writing() {
        let w = Wake::read(&Element::parse(KEPT).unwrap());
        assert_eq!((w.id, w.room, w.hour, w.minute, w.days.len(), w.sleep, w.lights), (1, 23, 7, 30, 5, 30, (true, true, 0, 10)));
        assert_eq!(Wake::read(&Element::parse(&w.xml()).unwrap()), w);
        let mut hotel = w.clone(); hotel.temp.0 = true;
        assert!(hotel.same(&w));
    }
    #[test]
    fn days_are_all_or_a_list() {
        assert_eq!((days("all").len(), days("").len(), days("sat, sun")), (7, 7, vec!["sat", "sun"]));
        let mut w = Wake::new(5);
        change(&mut w, &Args::new(json!({ "days": ["sun", "mon"], "hour": 23 }))).unwrap();
        assert_eq!((w.days.clone(), w.hour), (vec!["mon", "sun"], 23));
        assert!(w.xml().contains("days_default=\"mon,sun\""));
        for bad in [json!({ "days": [] }), json!({ "days": ["funday"] }), json!({ "hour": 24 }), json!({ "sleep_minutes": 0 }), json!({ "media_type": "smell" })] { assert!(change(&mut w, &Args::new(bad.clone())).is_err(), "{bad}"); }
    }
}
