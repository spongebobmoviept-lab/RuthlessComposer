//! What a second press of a scene does, and Deactivate with it (Composer: Toggle Scene, Default Off Toggle and
//! Lock Loads on the scene's page, adv_lighting.cs:8933 and 9216).
//!
//! Tried with pretend lights on 3.4.2 and 4.3.0: a scene that has neither a toggle scene nor the default off does
//! nothing at all on Deactivate, and a second press activates it again. Only OS 4 has the default off: a scene of
//! the agent that is in no list, and that follows the lights of its scene. A toggle scene does not follow: a light
//! that comes later is not in it. The agent keeps one of the two, setting one takes the other away.

use crate::extra::{flag, os3};
use crate::scenes::{changed, int_value, read_scene_element, request, scene_ids, NO_SCENE as NONE};
use crate::state::{child_i64, find_agent, truthy};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Second { Nothing, Off(i64), Scene(i64) }
impl Second {
    pub(crate) fn of(s: &Element) -> Second {
        let id = |k: &str| child_i64(s, k).filter(|n| *n != NONE);
        match (id("toggle_id"), id("off_toggle_id")) { (Some(t), _) => Second::Scene(t), (_, Some(o)) => Second::Off(o), _ => Second::Nothing }
    }
    fn json(self) -> Value { match self { Second::Nothing => Value::Null, Second::Off(_) => json!("off"), Second::Scene(t) => json!(t) } }
}
fn locked(s: &Element) -> Option<bool> { s.child_text("lock_loads").map(truthy) }
/// The calls that make the toggle and the lock what they were in `was`. A toggle scene locks the lights, so a
/// scene that had one without the lock (from an older version) stays locked.
fn back(id: i64, was: &Element, now: &Element) -> Vec<Value> {
    let mut out = Vec::new();
    if Second::of(was).json() != Second::of(now).json() { out.push(json!({ "op": "scene_toggle_set", "args": { "scene_id": id, "to": Second::of(was).json() } })) }
    if locked(was) != locked(now) && (locked(was) == Some(true) || !matches!(Second::of(was), Second::Scene(_))) { out.push(json!({ "op": "scene_lock_loads", "args": { "scene_id": id, "lock": locked(was) } })) }
    out
}

/// `scene_toggle_set`: `to` is the number of another scene, "off", or null.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("scene_id")?;
    let agent = find_agent(ctx, "lighting").await?;
    let sid = id.to_string();
    let was = read_scene_element(ctx, agent, id).await?;
    let want = match args.get("to") { None | Some(Value::Null) => Value::Null, Some(v) if v == "off" => v.clone(), Some(v) => json!(int_value(v, "The scene", 0, NONE - 1)?) };
    if Second::of(&was).json() == want { return Ok(json!({ "scene_id": id, "to": want, "unchanged": true })) }
    match (&want, Second::of(&was)) {
        (Value::Null, Second::Off(o)) => { request(ctx, agent, "DELETE_OFF_TOGGLE_SCENE", &[("SCENE_ID", &o.to_string())]).await?; }
        (Value::Null, _) => { request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &sid), ("TOGGLE_ID", &NONE.to_string())]).await?; }
        (Value::String(_), _) if os3(ctx) => return Err(AreaError::bad_request("Turning the lights off by itself comes with OS 4. Make a toggle scene instead: the same lights, all off.")),
        (Value::String(_), _) => { request(ctx, agent, "CREATE_OFF_TOGGLE_SCENE", &[("SCENE_ID", &sid)]).await?; }
        (t, _) => {
            if *t == json!(id) { return Err(AreaError::bad_request("Pick another scene than this one.")) }
            if !scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?).iter().any(|s| json!(s.0) == *t) { return Err(AreaError::not_found(format!("There is no lighting scene {t}."))) }
            request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &sid), ("TOGGLE_ID", &t.to_string())]).await?;
        }
    }
    changed(ctx);
    let now = read_scene_element(ctx, agent, id).await?;
    if Second::of(&now).json() != want { return Err(AreaError::not_confirmed("The controller took the change, but a second press still does the same.")) }
    Ok(json!({ "scene_id": id, "to": want, "lock_loads": locked(&now), "undo": back(id, &was, &now) }))
}

/// `scene_toggle_create`: a new scene with the same lights, all off, made by the agent and used as the toggle scene.
pub async fn create(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("scene_id")?;
    let agent = find_agent(ctx, "lighting").await?;
    let was = read_scene_element(ctx, agent, id).await?;
    if matches!(Second::of(&was), Second::Scene(_)) { return Err(AreaError::conflict("The scene has a toggle scene already.")) }
    crate::scene_rooms::forget_deleted(ctx).await;
    request(ctx, agent, "CREATE_TOGGLE_SCENE", &[("SCENE_ID", &id.to_string())]).await?;
    changed(ctx);
    let now = read_scene_element(ctx, agent, id).await?;
    let Second::Scene(t) = Second::of(&now) else { return Err(AreaError::not_confirmed("The controller took it, but the scene still has no toggle scene.")) };
    let mut undo = back(id, &was, &now);
    undo.push(json!({ "op": "scene_delete", "args": { "scene_id": t } }));
    Ok(json!({ "scene_id": id, "toggle_id": t, "undo": undo }))
}

/// `scene_lock_loads`: whether homeowners can add and remove lights in the app and on the screens. The agent takes
/// the toggle scene away when it is unlocked, because a scene and its toggle scene must have the same lights.
pub async fn lock(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, lock) = (args.i64("scene_id")?, args.bool("lock")?);
    let agent = find_agent(ctx, "lighting").await?;
    let was = read_scene_element(ctx, agent, id).await?;
    if locked(&was).is_none() { return Err(AreaError::bad_request("The lock comes with OS 4.")) }
    request(ctx, agent, "LOCK_SCENE_LOADS", &[("SCENE_ID", &id.to_string()), ("lock_loads", flag(lock))]).await?;
    changed(ctx);
    let now = read_scene_element(ctx, agent, id).await?;
    if locked(&now) != Some(lock) { return Err(AreaError::not_confirmed("The controller took the change, but the lock is the same.")) }
    Ok(json!({ "scene_id": id, "lock_loads": lock, "to": Second::of(&now).json(), "undo": back(id, &was, &now) }))
}

/// A copy points at the default off of the first scene. Taking a light out of the copy would take it out of that
/// one too, and the first scene would leave it on: seen on 4.3.0. So the copy gets its own.
pub(crate) async fn own_off(ctx: &Ctx, agent: i64, copy: i64) -> AreaResult<()> {
    if !matches!(Second::of(&read_scene_element(ctx, agent, copy).await?), Second::Off(_)) { return Ok(()) }
    let sid = copy.to_string();
    request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &sid), ("OFF_TOGGLE_ID", &NONE.to_string())]).await?;
    request(ctx, agent, "CREATE_OFF_TOGGLE_SCENE", &[("SCENE_ID", &sid)]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(toggle: i64, off: i64, lock: &str) -> Element { Element::parse(&format!("<AdvScene><toggle_id>{toggle}</toggle_id><off_toggle_id>{off}</off_toggle_id><lock_loads>{lock}</lock_loads></AdvScene>")).unwrap() }
    #[test]
    fn a_toggle_scene_goes_before_the_default_off() {
        assert_eq!(Second::of(&scene(7, 65535, "True")), Second::Scene(7));
        assert_eq!(Second::of(&scene(65535, 9, "False")), Second::Off(9));
        assert_eq!(Second::of(&scene(65535, 65535, "False")), Second::Nothing);
        assert_eq!(Second::of(&Element::parse("<AdvScene><toggle_id>65535</toggle_id></AdvScene>").unwrap()), Second::Nothing, "OS 3 has no default off");
    }
    #[test]
    fn the_way_back_unlocks_after_the_toggle_scene_is_gone() {
        let ops = |was: &Element, now: &Element| back(1, was, now).iter().map(|c| format!("{} {}", c["op"].as_str().unwrap(), if c["args"]["lock"].is_null() { &c["args"]["to"] } else { &c["args"]["lock"] })).collect::<Vec<_>>();
        assert_eq!(ops(&scene(65535, 9, "False"), &scene(7, 65535, "True")), ["scene_toggle_set \"off\"", "scene_lock_loads false"]);
        assert_eq!(ops(&scene(7, 65535, "True"), &scene(65535, 65535, "False")), ["scene_toggle_set 7", "scene_lock_loads true"]);
        assert_eq!(ops(&scene(7, 65535, "False"), &scene(8, 65535, "True")), ["scene_toggle_set 7"], "it cannot have both");
    }
}
