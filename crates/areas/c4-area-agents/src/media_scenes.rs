//! Media Scenes: rooms that play together and share source, volume, mute and off.
//!
//! The record is Composer's (`control4_agent_audioscenes`), tried on 4.3.0 and 3.4.2: adding answers with
//! the new number, 0 when the name is taken; a change answers nothing, a record without `<rooms>` keeps its
//! rooms; a name that is taken and a volume of 101 are stored, so both are checked here. Whether a scene
//! plays now is only said in a notice (`SceneStatus`).

use crate::extra::{ask, changed, find, flag, lost, named, send, text};
use crate::state::{child_i64, truthy, Names};
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// What a room shares with the others: our word, the agent's element.
const LINKS: &[(&str, &str)] = &[("source", "selectionsLinked"), ("volume", "volumeLinked"), ("mute", "muteLinked"), ("off", "roomOffLinked")];
#[derive(Debug, Clone, PartialEq)]
struct Room { id: i64, links: [bool; 4], start: Option<i64> }
#[derive(Debug, Clone, PartialEq)]
struct Scene { id: i64, name: String, always: bool, one_volume: bool, volume: i64, rooms: Vec<Room> }
impl Scene {
    fn read(s: &Element) -> Scene {
        Scene {
            id: child_i64(s, "sceneid").unwrap_or(0), name: text(s, "name"), always: truthy(&text(s, "AlwaysActive")), one_volume: truthy(&text(s, "HasDiscreteVolume")), volume: child_i64(s, "sceneInitialVolume").unwrap_or(0),
            rooms: s.find_all("rooms/room").into_iter().map(|r| Room {
                id: child_i64(r, "deviceid").unwrap_or(0), links: std::array::from_fn(|i| truthy(&text(r, LINKS[i].1))),
                start: truthy(&text(r, "setInitialVolume")).then(|| child_i64(r, "volumeLevel").unwrap_or(0)),
            }).collect(),
        }
    }
    fn xml(&self) -> String {
        let one = |b: bool| if b { 1 } else { 0 };
        let rooms: String = self.rooms.iter().map(|r| {
            let links: String = LINKS.iter().zip(r.links).map(|((_, e), on)| format!("<{e}>{}</{e}>", one(on))).collect();
            format!("<room><deviceid>{}</deviceid><volumeLevel>{}</volumeLevel>{links}<setInitialVolume>{}</setInitialVolume></room>", r.id, r.start.unwrap_or(0), one(r.start.is_some()))
        }).collect();
        format!("<scene><name>{}</name><sceneid>{}</sceneid><rooms>{rooms}</rooms></scene>", esc(&self.name), self.id)
    }
    fn json(&self, names: &Names) -> Value {
        json!({
            "id": self.id, "name": self.name, "always_on": self.always, "one_volume": self.one_volume, "volume": self.volume,
            "rooms": self.rooms.iter().map(|r| json!({ "id": r.id, "name": names.label(r.id), "source": r.links[0], "volume": r.links[1], "mute": r.links[2], "off": r.links[3], "start_volume": r.start })).collect::<Vec<_>>(),
        })
    }
}
async fn agent(ctx: &Ctx) -> AreaResult<i64> { find(ctx, "agent_audioscenes", "Media Scenes").await }
async fn all(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Scene>> { Ok(send(ctx, agent, "GET_SCENE_LIST", &[]).await?.iter("scene").map(Scene::read).collect()) }
/// Playing now, and the volume it plays at.
async fn status(ctx: &Ctx, agent: i64, id: i64) -> AreaResult<Option<(bool, i64)>> {
    let (_, n) = ask(ctx, agent, "GET_SCENE_STATUS", &[("SCENE_ID", &id.to_string())], &["SceneStatus"]).await?;
    Ok(n.filter(|n| child_i64(n, "SceneID") == Some(id)).map(|n| (truthy(&text(&n, "IsActive")), child_i64(&n, "CurrentSceneVolume").unwrap_or(0))))
}
pub async fn all_names(ctx: &Ctx) -> AreaResult<Vec<String>> { Ok(all(ctx, agent(ctx).await?).await?.into_iter().map(|s| s.name).collect()) }
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let mut rows = Vec::new();
    for s in all(ctx, agent).await? {
        let mut v = s.json(&names);
        if let Some((on, volume)) = status(ctx, agent, s.id).await? { v["on"] = json!(on); v["volume_now"] = json!(volume); }
        rows.push(v);
    }
    let mut rooms: Vec<Value> = ctx.items().await?.rooms().iter().map(|r| json!({ "id": r.id, "name": r.name })).collect();
    rooms.sort_by_key(|r| r["name"].as_str().unwrap_or("").to_lowercase());
    Ok(json!({ "agent_id": agent, "scenes": rows, "rooms": rooms }))
}

fn rooms_of(v: &Value, old: &[Room]) -> AreaResult<Vec<Room>> {
    let list = v.as_array().ok_or_else(|| AreaError::bad_request("rooms is a list of { id, source, volume, mute, off, start_volume }."))?;
    let mut out: Vec<Room> = Vec::new();
    for r in list {
        let id = r["id"].as_i64().or(r.as_i64()).ok_or_else(|| AreaError::bad_request("Every room needs its id."))?;
        // A room that comes in shares everything, as in Composer.
        let mut room = old.iter().find(|o| o.id == id).cloned().unwrap_or(Room { id, links: [true; 4], start: None });
        for (i, (k, _)) in LINKS.iter().enumerate() { if let Some(b) = r[*k].as_bool() { room.links[i] = b; } }
        if let Some(v) = r.get("start_volume") { room.start = v.as_i64(); }
        if room.start.is_some_and(|v| !(0..=100).contains(&v)) { return Err(AreaError::bad_request("A volume goes from 0 to 100.")) }
        if !out.iter().any(|o| o.id == id) { out.push(room); }
    }
    Ok(out)
}
/// `media_scene_save`: without `id` a new one, which starts like `copy_of`. What is not given stays.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = agent(ctx).await?;
    let there = all(ctx, agent).await?;
    let one = |i: i64| there.iter().find(|s| s.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no media scene {i}.")));
    let old = args.opt_i64("id")?.map(one).transpose()?;
    let mut s = match (&old, args.opt_i64("copy_of")?) { (Some(o), _) => o.clone(), (None, Some(i)) => Scene { id: 0, ..one(i)? }, _ => Scene { id: 0, name: String::new(), always: false, one_volume: false, volume: 0, rooms: vec![] } };
    if old.is_none() || args.has("name") { s.name = named(args, "A media scene")?.to_string(); }
    if s.name.chars().count() > 26 && old.as_ref().is_none_or(|o| o.name != s.name) { return Err(AreaError::bad_request("The name of a media scene has at most 26 letters.")) }
    if there.iter().any(|o| o.id != s.id && o.name.eq_ignore_ascii_case(&s.name)) { return Err(AreaError::conflict(format!("There is already a media scene called \"{}\".", s.name))) }
    if let Some(r) = args.get("rooms") { s.rooms = rooms_of(r, &s.rooms)?; }
    let items = ctx.items().await?;
    if let Some(r) = s.rooms.iter().find(|r| !items.rooms().iter().any(|n| n.id == r.id) && !old.as_ref().is_some_and(|o| o.rooms.iter().any(|x| x.id == r.id))) { return Err(AreaError::not_found(format!("There is no room {}.", r.id))) }
    if let Some(b) = args.opt_bool("always_on")? { s.always = b; }
    if let Some(b) = args.opt_bool("one_volume")? { s.one_volume = b; }
    if let Some(v) = args.opt_i64("volume")? { if !(0..=100).contains(&v) { return Err(AreaError::bad_request("A volume goes from 0 to 100.")) } s.volume = v; }
    if old.is_none() {
        s.id = send(ctx, agent, "ADD_SCENE", &[("SCENE_XML", &s.xml())]).await?.descendants().find(|e| e.name == "sceneid").and_then(|e| e.text.trim().parse().ok()).unwrap_or(0);
        if s.id == 0 { return Err(AreaError::fault("ADD_SCENE", "The controller did not take the new scene.")) }
    }
    let id = s.id.to_string();
    let was = old.clone().unwrap_or(Scene { always: false, one_volume: false, volume: 0, ..s.clone() });
    if (&s.name, &s.rooms) != (&was.name, &was.rooms) { send(ctx, agent, "MODIFY_SCENE", &[("SCENE_ID", &id), ("SCENE_XML", &s.xml())]).await?; }
    if s.one_volume != was.one_volume { send(ctx, agent, "SET_SCENE_DISCRETE", &[("SCENE_ID", &id), ("DISCRETE_VALUE", flag(s.one_volume))]).await?; }
    if s.volume != was.volume { send(ctx, agent, "SET_INITIAL_VOLUME", &[("SCENE_ID", &id), ("INITIAL_SCENE_VOLUME", &s.volume.to_string())]).await?; }
    if s.always != was.always { send(ctx, agent, "SET_SCENE_ALWAYS_ACTIVE", &[("SCENE_ID", &id), ("ALWAYS_ACTIVE", flag(s.always))]).await?; }
    changed(ctx);
    let names = Names::load(ctx).await?;
    let kept = all(ctx, agent).await?.into_iter().find(|k| k.id == s.id).ok_or_else(|| lost("the scene is not in the list"))?;
    if kept != s { return Err(lost("the scene was kept differently").with_detail(kept.json(&names))) }
    let mut v = kept.json(&names);
    v["undo"] = match old { None => json!([{ "op": "media_scene_remove", "args": { "id": s.id } }]), Some(o) => json!([{ "op": "media_scene_save", "args": o.json(&names) }]) };
    Ok(v)
}
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let old = all(ctx, agent).await?.into_iter().find(|s| s.id == id).ok_or_else(|| AreaError::not_found(format!("There is no media scene {id}.")))?;
    let mut make = old.json(&Names::load(ctx).await?);
    make.as_object_mut().unwrap().remove("id");
    let kept = crate::back::keep(ctx, "media_scene", agent, id, &old.name, make, vec![]).await;
    send(ctx, agent, "DELETE_SCENE", &[("SCENE_ID", &id.to_string())]).await?;
    changed(ctx);
    if all(ctx, agent).await?.iter().any(|s| s.id == id) { return Err(lost("the scene is still there")) }
    Ok(kept.answer(ctx, json!({ "id": id, "removed": true })).await)
}
/// `media_scene_run`: switch it on or off, or set the volume it plays at. Real rooms follow.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let s = all(ctx, agent).await?.into_iter().find(|s| s.id == id).ok_or_else(|| AreaError::not_found(format!("There is no media scene {id}.")))?;
    let n = id.to_string();
    let volume = args.opt_i64("volume")?;
    if let Some(v) = volume {
        if !(0..=100).contains(&v) { return Err(AreaError::bad_request("A volume goes from 0 to 100.")) }
        if !s.one_volume { return Err(AreaError::conflict("This scene has no volume of its own. Switch \"One volume for all rooms\" on first.")) }
        send(ctx, agent, "SET_CURRENT_VOLUME", &[("SCENE_ID", &n), ("CURRENT_SCENE_VOLUME", &v.to_string())]).await?;
    }
    let on = args.opt_bool("on")?;
    if let Some(on) = on { send(ctx, agent, if on { "ACTIVATE_SCENE" } else { "DEACTIVATE_SCENE" }, &[("SCENE_ID", &n)]).await?; }
    if volume.is_none() && on.is_none() { return Err(AreaError::bad_request("Say what to do: on or volume.")) }
    changed(ctx);
    let now = status(ctx, agent, id).await?.ok_or_else(|| lost("it does not say what the scene does now"))?;
    if on.is_some_and(|on| on != now.0) { return Err(lost(if now.0 { "the scene is still on" } else { "the scene is still off" })) }
    if volume.is_some_and(|v| v != now.1) { return Err(lost(&format!("the volume is {}", now.1))) }
    Ok(json!({ "id": id, "on": now.0, "volume_now": now.1 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_survives_reading_and_writing() {
        let kept = Element::parse("<scene><sceneid>1</sceneid><name>Party</name><AlwaysActive>True</AlwaysActive><HasDiscreteVolume>True</HasDiscreteVolume><sceneInitialVolume>44</sceneInitialVolume><rooms><room><deviceid>14</deviceid><volumeLevel>35</volumeLevel><selectionsLinked>1</selectionsLinked><volumeLinked>1</volumeLinked><muteLinked>0</muteLinked><roomOffLinked>1</roomOffLinked><setInitialVolume>1</setInitialVolume></room><room><deviceid>15</deviceid><volumeLevel>20</volumeLevel><selectionsLinked>1</selectionsLinked><volumeLinked>0</volumeLinked><muteLinked>0</muteLinked><roomOffLinked>0</roomOffLinked><setInitialVolume>0</setInitialVolume></room></rooms></scene>").unwrap();
        let s = Scene::read(&kept);
        assert_eq!(s.rooms, [Room { id: 14, links: [true, true, false, true], start: Some(35) }, Room { id: 15, links: [true, false, false, false], start: None }]);
        assert!(s.always && s.one_volume && s.volume == 44);
        let b = Scene::read(&Element::parse(&s.xml()).unwrap());
        assert_eq!((b.id, b.name, b.rooms), (s.id, s.name.clone(), s.rooms.clone()));
        let more = rooms_of(&json!([{ "id": 14, "mute": true }, { "id": 16 }]), &s.rooms).unwrap();
        assert_eq!(more, [Room { id: 14, links: [true; 4], start: Some(35) }, Room { id: 16, links: [true; 4], start: None }]);
        assert!(rooms_of(&json!([{ "id": 14, "start_volume": 101 }]), &[]).is_err());
    }
}
