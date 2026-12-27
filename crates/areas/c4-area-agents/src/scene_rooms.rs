//! In which rooms the screens and the app show a lighting scene (Composer: Add/Remove Rooms on the scene's
//! page, adv_lighting.cs:9079).
//!
//! The room keeps it, not the agent: its menu "Lighting Scenes", in its order, the hidden ones after the
//! others. Tried on 3.4.2 and 4.3.0: a room makes up its mind the first time it is asked after the scene got
//! lights. It shows the scene when one of the lights is in it. A light that comes later changes nothing any
//! more, so a scene that is put together room by room stands only in the first one. The order of a room is
//! changed where its other menus are, in System Design (`system/set_room_menu`); that is also the way back here.

use crate::scenes::{read_scene_element, scene_json};
use crate::state::{child_i64, find_agent, Names};
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::task::JoinSet;

const MENU: &str = "Lighting Scenes";
fn ids(answer: &Element) -> Vec<i64> { answer.iter("item").filter_map(|i| child_i64(i, "id")).collect() }
/// A room always answers with a list, an empty one too (`<scenes/>`, `<items>`). One that sends back nothing at
/// all has no room driver behind it: seen on 4.3.0 with every room of a project that was loaded from a plan in
/// one go (`GetItem` shows such a room without `<devicedata>` and `<state>`, a restart changes nothing, and a
/// room added the usual way on the same controller answers).
fn answers(answer: &Element) -> bool { !answer.children.is_empty() }
/// What to say about a room that does not answer, and what to do next.
pub(crate) fn silent(names: &[String]) -> String {
    let who = match names { [one] => format!("{one} does not answer"), [a, b] => format!("{a} and {b} do not answer"), [a, rest @ ..] => format!("{a} and {} more rooms do not answer", rest.len()), [] => "A room does not answer".into() };
    format!("{who} when asked for the lighting scenes. The controller holds such a room without its own driver (it happens to a project that was loaded from a plan in one go), so nothing can be shown or hidden there, lights and shades included. A room that is added in System Design works: add the room again there, move its devices over and remove the old one.")
}
/// The scenes a room shows, in order, and the ones it hides; nothing when the room does not answer.
async fn menu(ctx: &Ctx, room: i64) -> AreaResult<Option<(Vec<i64>, Vec<i64>)>> {
    let d = ctx.director().await?;
    let (on, off) = (d.agent_request(room, "GET_LIGHT_SCENES", &[("hidden", "0")]).await?.check()?, d.agent_request(room, "GET_LIGHT_SCENES", &[("hidden", "1")]).await?.check()?);
    Ok((answers(&on.root) || answers(&off.root)).then(|| (ids(&on.root), ids(&off.root))))
}
/// The menu of a room as it is sent, and as it has to come back: the shown ones first.
fn block(on: &[i64], off: &[i64]) -> String {
    let rows: String = on.iter().map(|s| (s, 0)).chain(off.iter().map(|s| (s, 1))).enumerate().map(|(n, (s, hidden))| format!("<device><deviceid>{s}</deviceid><order>{}</order><hidden>{hidden}</hidden></device>", n + 1)).collect();
    format!("<devicedata>{rows}</devicedata>")
}
/// The scene goes below the others that are shown, or to the hidden ones.
fn moved(now: &(Vec<i64>, Vec<i64>), scene: i64, show: bool) -> (Vec<i64>, Vec<i64>) {
    let (mut on, mut off) = now.clone();
    on.retain(|s| *s != scene);
    off.retain(|s| *s != scene);
    if show { on.push(scene) } else { off.push(scene) }
    (on, off)
}

/// Every room, and whether it shows this scene; nothing for a room that does not answer. All at once: one after
/// the other a large house takes seconds.
async fn showing(ctx: &Ctx, scene: i64) -> AreaResult<HashMap<i64, Option<bool>>> {
    let mut asked = JoinSet::new();
    for r in ctx.items().await?.rooms() {
        let (d, room) = (ctx.director().await?, r.id);
        asked.spawn(async move { d.agent_request(room, "GET_LIGHT_SCENES", &[("hidden", "0")]).await.and_then(|r| r.check()).map(|r| (room, answers(&r.root).then(|| ids(&r.root).contains(&scene)))) });
    }
    let mut out = HashMap::new();
    while let Some(r) = asked.join_next().await { let (room, on) = r.map_err(|e| AreaError::internal(e.to_string()))??; out.insert(room, on); }
    Ok(out)
}
/// Before a scene is made. A room remembers the number of a deleted scene until it is asked again, and the new
/// scene gets the lowest free number: it would stand in the rooms of the old one and not in its own.
pub(crate) async fn forget_deleted(ctx: &Ctx) { let _ = showing(ctx, -1).await; }

/// Every room that answers, with the scenes it shows and hides. All at once, as above.
pub(crate) async fn menus(ctx: &Ctx) -> AreaResult<Vec<(i64, Vec<i64>, Vec<i64>)>> {
    let mut asked = JoinSet::new();
    for r in ctx.items().await?.rooms() { let (ctx, room) = (ctx.clone(), r.id); asked.spawn(async move { menu(&ctx, room).await.map(|m| (room, m)) }); }
    let mut out = Vec::new();
    while let Some(r) = asked.join_next().await { if let (room, Some((on, off))) = r.map_err(|e| AreaError::internal(e.to_string()))?? { out.push((room, on, off)) } }
    out.sort();
    Ok(out)
}
/// The scenes of a room as they were, by the numbers they have now. One that is not there any more is left out, one
/// that came since stays behind the others.
pub(crate) async fn stand(ctx: &Ctx, room: i64, on: &[i64], off: &[i64], mine: i64) -> AreaResult<()> {
    let silent = || AreaError::not_confirmed("the room does not answer.");
    let now = menu(ctx, room).await?.ok_or_else(silent)?;
    let there = |s: &i64| now.0.contains(s) || now.1.contains(s);
    let known = |s: &i64| on.contains(s) || off.contains(s);
    let want = |old: &[i64], new: &[i64]| -> Vec<i64> { old.iter().filter(|s| there(s)).chain(new.iter().filter(|s| !known(s))).copied().collect() };
    let next = (want(on, &now.0), want(off, &now.1));
    if next != now {
        ctx.director().await?.agent_request(room, "SET_LIGHT_SCENE_ORDER", &[("DEVICE_DATA_XML", &block(&next.0, &next.1))]).await?.check()?;
        ctx.invalidate(&format!("system:menu:{room}:{MENU}"));
        ctx.emit("system", "changed", json!({ "what": "menu", "id": room }));
    }
    let shown = |m: &(Vec<i64>, Vec<i64>)| m.0 == next.0 && next.1.iter().all(|s| m.1.contains(s));
    for wait in 0..6u64 {
        tokio::time::sleep(Duration::from_millis(100 * wait)).await;
        if menu(ctx, room).await?.is_some_and(|m| shown(&m)) { return if there(&mine) || !known(&mine) { Ok(()) } else { Err(AreaError::not_confirmed("the room does not list it.")) } }
    }
    Err(AreaError::not_confirmed("the room still shows its scenes in another way."))
}

/// `scene_rooms`: every room, whether it shows the scene, and how many of its lights are in it.
pub async fn rooms(ctx: &Ctx, scene: i64) -> AreaResult {
    let agent = find_agent(ctx, "lighting").await?;
    let s = scene_json(&read_scene_element(ctx, agent, scene).await?, &Names::load(ctx).await?);
    let lights = |room: i64| s["members"].as_array().into_iter().flatten().filter(|m| m["room_id"] == room).count();
    let items = ctx.items().await?;
    let shown = showing(ctx, scene).await?;
    let mut quiet: Vec<String> = Vec::new();
    let rows: Vec<Value> = items.rooms().iter().map(|r| {
        let floor = items.path(r.id).iter().rev().find(|p| p.item_type == item_type::FLOOR).map(|f| f.name.clone());
        let on = shown.get(&r.id).copied().flatten();
        if on.is_none() { quiet.push(r.name.clone()) }
        json!({ "id": r.id, "name": r.name, "floor": floor, "shown": on, "answers": on.is_some(), "lights": lights(r.id) })
    }).collect();
    let mut out = json!({ "scene_id": scene, "rooms": rows });
    // In plain words for whoever reads it, a person or an AI.
    if !quiet.is_empty() { out["silent"] = json!(silent(&quiet)) }
    Ok(out)
}

/// `scene_rooms_set`: show the scene in these rooms, or hide it there.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let (scene, show, rooms) = (args.i64("scene_id")?, args.bool("shown")?, args.list_i64("rooms")?);
    let items = ctx.items().await?;
    if rooms.is_empty() || rooms.iter().any(|r| items.by_id(*r).map_or(true, |n| n.item_type != item_type::ROOM)) { return Err(AreaError::bad_request("Pick at least one room.")) }
    // The agent knows whether the scene is there; a room that says nothing does not.
    read_scene_element(ctx, find_agent(ctx, "lighting").await?, scene).await?;
    // Rooms that do not answer are named before anything is changed, all of them in one sentence.
    let known = showing(ctx, scene).await?;
    let quiet: Vec<String> = rooms.iter().filter(|r| known.get(r).copied().flatten().is_none()).filter_map(|r| items.by_id(*r).map(|n| n.name.clone())).collect();
    if !quiet.is_empty() { return Err(AreaError::conflict(silent(&quiet))) }
    let mut back: Vec<Value> = Vec::new();
    for (n, room) in rooms.iter().enumerate() {
        let done = one(ctx, *room, scene, show).await;
        // The page of the room in System Design shows the same menu.
        ctx.invalidate(&format!("system:menu:{room}:{MENU}"));
        ctx.emit("system", "changed", json!({ "what": "menu", "id": room }));
        match done {
            Ok(Some(before)) => back.push(json!({ "area": "system", "op": "set_room_menu", "args": { "id": room, "menu": MENU, "devices": before } })),
            Ok(None) => {}
            // One room has nothing "done before it": only say how far it came when there were more.
            Err(e) if rooms.len() > 1 => return Err(AreaError::new(e.status, e.code, format!("{n} of {} rooms are done, then: {}", rooms.len(), e.message)).with_detail(json!({ "undo": back }))),
            Err(e) => return Err(e),
        }
    }
    ctx.emit(crate::KEY, "scenes_changed", json!({}));
    Ok(json!({ "scene_id": scene, "shown": show, "rooms": rooms, "undo": back }))
}
/// One room; what it had before, or nothing when it was so already.
async fn one(ctx: &Ctx, room: i64, scene: i64, show: bool) -> AreaResult<Option<Value>> {
    let Some(now) = menu(ctx, room).await? else {
        let name = ctx.items().await?.by_id(room).map(|r| r.name.clone()).unwrap_or_else(|| format!("Room {room}"));
        return Err(AreaError::conflict(silent(&[name])));
    };
    if now.0.contains(&scene) == show && (show || now.1.contains(&scene)) { return Ok(None) }
    if !now.0.contains(&scene) && !now.1.contains(&scene) { return Err(AreaError::not_found(format!("There is no lighting scene {scene}."))) }
    let next = moved(&now, scene, show);
    ctx.director().await?.agent_request(room, "SET_LIGHT_SCENE_ORDER", &[("DEVICE_DATA_XML", &block(&next.0, &next.1))]).await?.check()?;
    for wait in 0..6u64 {
        tokio::time::sleep(Duration::from_millis(100 * wait)).await;
        if menu(ctx, room).await?.is_some_and(|m| m.0 == next.0) {
            return Ok(Some(json!(now.0.iter().map(|s| (s, false)).chain(now.1.iter().map(|s| (s, true))).map(|(id, hidden)| json!({ "id": id, "hidden": hidden })).collect::<Vec<_>>())));
        }
    }
    Err(AreaError::not_confirmed("The controller took the change, but the room still shows the same scenes."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_scene_goes_below_the_others() {
        let now = (vec![1, 3, 4], vec![0, 2]);
        assert_eq!(moved(&now, 2, true), (vec![1, 3, 4, 2], vec![0]));
        assert_eq!(moved(&now, 3, false), (vec![1, 4], vec![0, 2, 3]));
        assert_eq!(block(&[4, 2], &[0]), "<devicedata><device><deviceid>4</deviceid><order>1</order><hidden>0</hidden></device><device><deviceid>2</deviceid><order>2</order><hidden>0</hidden></device><device><deviceid>0</deviceid><order>3</order><hidden>1</hidden></device></devicedata>");
        assert_eq!(ids(&Element::parse("<items><item><id>1</id><name>Goodnight</name><version>2</version></item><item><id>5</id><name>Movie</name></item></items>").unwrap()), [1, 5]);
    }
    /// As the controller sent them (4.3.0): a room that works shows nothing with an empty list, a room without
    /// its driver sends nothing back at all. The second one is not "no scene".
    #[test]
    fn a_room_that_says_nothing_is_not_a_room_without_scenes() {
        let soap = |inside: &str| Element::parse(&format!("<c4soap name=\"SendToDevice\" result=\"1\">{inside}</c4soap>")).unwrap();
        assert!(answers(&soap("<scenes/>")) && answers(&soap("<items><item><id>0</id><name>Welcome</name></item></items>")));
        assert!(!answers(&Element::parse("<c4soap name=\"SendToDevice\" result=\"1\"/>").unwrap()));
        let one = silent(&["Kitchen".to_string()]);
        assert!(one.starts_with("Kitchen does not answer") && one.contains("System Design"), "{one}");
        assert!(silent(&["Kitchen".into(), "Hall".into()]).starts_with("Kitchen and Hall do not answer"));
        assert!(silent(&["Kitchen".into(), "Hall".into(), "Office".into()]).starts_with("Kitchen and 2 more rooms do not answer"));
    }
}
