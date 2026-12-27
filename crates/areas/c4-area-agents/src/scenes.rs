//! Advanced Lighting scenes.
//!
//! Everything here travels on the agent-request channel: `SendToDevice` to the Advanced
//! Lighting agent with a bare `<devicecommand>` (see `protocol/WRITE-PROTOCOL.md`, "Agent UI
//! requests"). Reads: `GET_SCENE_LIST`, `GET_SCENE`. Writes are the field-by-field commands
//! of `engine/build_from_template.py` (`NEW_SCENE`, `EDIT_SCENE` with `SCENE_ID` and one
//! field, `ADD_MEMBERS`, `EDIT_MEMBER`, `ADD_ELEMENT`, `EDIT_ELEMENT`, `DELETE_ELEMENT`,
//! `DELETE_SCENE`, `LOCK_SCENE_LOADS`). A bare `SCENE_XML` does nothing, so it is not used.
//!
//! Every write is followed by a read-back of the scene and fails with `not_confirmed` when
//! the scene does not show the change.

use crate::scene_toggle::Second;
use crate::state::{agent_failure, agent_item, child_f64, child_i64, driver_base, find_agent, truthy, Names};
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::Response;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// `toggle_id` of a scene that has no toggle scene.
pub const NO_SCENE: i64 = 65535;

/// `track_level_tracking`: what "this scene is active" means for one load.
pub const LEVEL_TRACKING: &[(i64, &str)] = &[
    (0, "Do not track"),
    (1, "Is off"),
    (2, "Is on"),
    (3, "At a specific level"),
    (4, "At scene final level"),
];

/// `track_color_tracking`.
pub const COLOR_TRACKING: &[(i64, &str)] = &[(0, "Do not track"), (1, "At a specific color"), (2, "At scene final color")];

pub(crate) async fn request(ctx: &Ctx, agent: i64, command: &str, params: &[(&str, &str)]) -> AreaResult<Response> {
    let d = ctx.director().await?;
    let r = d.agent_request(agent, command, params).await?.check()?;
    if let Some(why) = agent_failure(&r.root) {
        if why == "No such scene" { let id = params.iter().find(|p| p.0 == "SCENE_ID").map_or("", |p| p.1); return Err(AreaError::not_found(format!("There is no scene {id}. The op scenes lists them."))) }
        return Err(AreaError::fault(command, why));
    }
    Ok(r)
}

pub(crate) fn changed(ctx: &Ctx) {
    ctx.invalidate("agents:item:");
    ctx.invalidate("programming:agents");
    ctx.invalidate("agents:scene");
    ctx.emit(crate::KEY, "scenes_changed", json!({}));
}

/// The scenes in which a light shows this preset of the Color agent.
pub(crate) async fn with_preset(ctx: &Ctx, preset: i64) -> AreaResult<Vec<Value>> {
    let agent = agent_item(ctx, find_agent(ctx, "lighting").await?).await?;
    Ok(agent.state.as_ref().map(|s| showing(s, preset)).unwrap_or_default())
}
fn showing(state: &Element, preset: i64) -> Vec<Value> {
    let has = |s: &Element| s.iter("element").any(|e| child_i64(e, "colorPresetID") == Some(preset) && child_i64(e, "colorPresetOrigin") == Some(2));
    state.iter("AdvScene").filter(|s| has(s)).map(|s| json!({ "scene_id": child_i64(s, "scene_id"), "name": s.child_text("name").unwrap_or("").trim() })).collect()
}

fn element_json(index: usize, e: &Element) -> Value {
    json!({
        "index": index,
        "delay": child_i64(e, "delay").unwrap_or(0),
        "level_enabled": truthy(e.child_text("levelEnabled").unwrap_or("")),
        "level_rate": child_i64(e, "levelRate").unwrap_or(0),
        "level": child_i64(e, "level").unwrap_or(0),
        "level_preset_id": child_i64(e, "levelPresetID").unwrap_or(0),
        "color_enabled": truthy(e.child_text("colorEnabled").unwrap_or("")),
        "color_rate": child_i64(e, "colorRate").unwrap_or(0),
        "color_x": child_f64(e, "colorX"),
        "color_y": child_f64(e, "colorY"),
        "color_mode": child_i64(e, "colorMode").unwrap_or(0),
        "color_hue": child_i64(e, "colorHue"),
        "color_saturation": child_i64(e, "colorSaturation"),
        "color_temperature": child_i64(e, "colorTemperature"),
        "color_preset_id": child_i64(e, "colorPresetID").unwrap_or(0),
        "color_preset_origin": child_i64(e, "colorPresetOrigin").unwrap_or(0),
    })
}

fn member_json(m: &Element, names: &Names) -> Value {
    let id = child_i64(m, "device_id").unwrap_or(0);
    let elements: Vec<Value> = m
        .find_all("all_elements/element")
        .into_iter()
        .enumerate()
        .map(|(i, e)| element_json(i, e))
        .collect();
    json!({
        "device_id": id,
        "name": names.name(id).map(str::to_string).unwrap_or_else(|| format!("Item {id}")),
        "known": names.name(id).is_some(),
        "room_id": names.room_id(id),
        "room": names.room(id),
        "track_level_tracking": child_i64(m, "track_level_tracking").unwrap_or(0),
        "track_level": child_i64(m, "track_level").unwrap_or(0),
        "track_color_tracking": child_i64(m, "track_color_tracking").unwrap_or(0),
        "track_color_x": child_f64(m, "track_color_x"),
        "track_color_y": child_f64(m, "track_color_y"),
        "track_color_mode": child_i64(m, "track_color_mode").unwrap_or(0),
        "flash": truthy(m.child_text("flash").unwrap_or("")),
        "ignore_ramp": truthy(m.child_text("ignore_ramp").unwrap_or("")),
        "elements": elements,
    })
}

/// Decode one `<AdvScene>`.
pub fn scene_json(s: &Element, names: &Names) -> Value {
    let color = |n: &str| s.child_text(n).map(|t| t.trim().to_ascii_lowercase());
    let opt_bool = |n: &str| s.child_text(n).map(truthy);
    let toggle = child_i64(s, "toggle_id").unwrap_or(NO_SCENE);
    let members: Vec<Value> = s
        .find_all("all_members/AdvSceneMember")
        .into_iter()
        .map(|m| member_json(m, names))
        .collect();
    json!({
        "scene_id": child_i64(s, "scene_id").unwrap_or(-1),
        "name": s.child_text("name").unwrap_or("").trim(),
        "track_mode": child_i64(s, "track_mode").unwrap_or(0),
        "hold_rate_up": child_i64(s, "hold_rate_up").unwrap_or(0),
        "hold_rate_down": child_i64(s, "hold_rate_down").unwrap_or(0),
        "toggle_id": if toggle == NO_SCENE { Value::Null } else { json!(toggle) },
        "off_toggle": matches!(Second::of(s), Second::Off(_)),
        "is_active": opt_bool("is_active"),
        "full_on": opt_bool("full_on"),
        "full_off": opt_bool("full_off"),
        "ramp_capable": opt_bool("ramp_capable"),
        "lock_loads": opt_bool("lock_loads"),
        "user_defined": opt_bool("user_defined"),
        "colors": {
            "top": { "active": color("top_active_color"), "inactive": color("top_inactive_color") },
            "bottom": { "active": color("btm_active_color"), "inactive": color("btm_inactive_color") },
            "toggle": { "active": color("toggle_active_color"), "inactive": color("toggle_inactive_color") },
        },
        "members": members,
    })
}

pub(crate) async fn read_scene_element(ctx: &Ctx, agent: i64, scene_id: i64) -> AreaResult<Element> {
    let gone = || AreaError::not_found(format!("There is no lighting scene {scene_id}. It may have been deleted: look at the list of scenes again."));
    let r = ctx.director().await?.agent_request(agent, "GET_SCENE", &[("SCENE_ID", &scene_id.to_string())]).await?.check()?;
    // The agent's own words for it are "No such scene": said here as a sentence, not as a refusal of the controller.
    match agent_failure(&r.root) { Some(why) if why.eq_ignore_ascii_case("No such scene") => return Err(gone()), Some(why) => return Err(AreaError::fault("GET_SCENE", why)), None => {} }
    let found = r.root.iter("AdvScene").next().cloned();
    found.ok_or_else(gone)
}

/// The names of [`list`].
pub async fn all_names(ctx: &Ctx) -> AreaResult<Vec<String>> {
    let agent = find_agent(ctx, "lighting").await?;
    let r = request(ctx, agent, "GET_SCENE_LIST", &[]).await?;
    let name = |i: &Element| Some(i.child_text("name")?.trim().to_string()).filter(|n| !n.is_empty() && child_i64(i, "scene_id").unwrap_or(-1) >= 0);
    Ok(r.root.iter("scene_info").filter_map(name).collect())
}

/// `scenes`: every scene with its state and the loads in it (for the room and device filters).
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    let r = request(ctx, agent, "GET_SCENE_LIST", &[]).await?;
    // Members per scene come from the agent's stored state: one read instead of one per scene.
    let stored = agent_item(ctx, agent).await.ok();
    let stored_scenes: Vec<&Element> = stored
        .as_ref()
        .and_then(|a| a.state.as_ref())
        .map(|s| s.iter("AdvScene").collect())
        .unwrap_or_default();
    let mut scenes = Vec::new();
    for info in r.root.iter("scene_info") {
        let id = child_i64(info, "scene_id").unwrap_or(-1);
        let name = info.child_text("name").unwrap_or("").trim().to_string();
        if id < 0 || name.is_empty() {
            continue;
        }
        let st = stored_scenes.iter().find(|s| child_i64(s, "scene_id") == Some(id));
        let member_ids: Vec<i64> = st
            .map(|s| s.iter("AdvSceneMember").filter_map(|m| child_i64(m, "device_id")).collect())
            .unwrap_or_default();
        let mut rooms: Vec<i64> = member_ids.iter().map(|m| names.room_id(*m)).filter(|r| *r > 0).collect();
        rooms.sort_unstable();
        rooms.dedup();
        let toggle = st.and_then(|s| child_i64(s, "toggle_id")).filter(|t| *t != NO_SCENE);
        scenes.push(json!({
            "scene_id": id,
            "name": name,
            "is_active": info.child_text("is_active").map(truthy),
            "ramp_capable": info.child_text("ramp_capable").map(truthy),
            "toggle_id": toggle,
            // What a second press does without a toggle scene: this scene's own "all off". Null when it is not known.
            "off_toggle": st.map(|s| matches!(Second::of(s), Second::Off(_))),
            "member_ids": member_ids,
            "room_ids": rooms,
            "members_known": st.is_some(),
        }));
    }
    scenes.sort_by(|a, b| {
        let (x, y) = (a["name"].as_str().unwrap_or(""), b["name"].as_str().unwrap_or(""));
        x.to_lowercase().cmp(&y.to_lowercase())
    });
    Ok(json!({ "agent_id": agent, "scenes": scenes }))
}

/// Whether the scene list says that a scene can be dimmed and brightened by holding a button.
fn ramps_in_list(list: &Element, scene_id: i64) -> Option<bool> {
    list.iter("scene_info").find(|i| child_i64(i, "scene_id") == Some(scene_id))?.child_text("ramp_capable").map(truthy)
}

/// `scene`: one scene in full.
pub async fn get(ctx: &Ctx, scene_id: i64) -> AreaResult {
    let agent = find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    let e = read_scene_element(ctx, agent, scene_id).await?;
    let mut v = scene_json(&e, &names);
    for m in v["members"].as_array_mut().into_iter().flatten() {
        let l = load(ctx, m["device_id"].as_i64().unwrap_or(0)).await;
        m["level_presets"] = json!(l.level);
        m["color_presets"] = json!(l.color);
        m["load"] = json!(l.kind);
        m["one_action"] = json!(l.one_action);
        m["can_flash"] = json!(l.can_flash);
        m["colors"] = json!(l.colors);
        m["whites"] = json!(l.whites);
        m["color_fade"] = json!(l.color_fade);
    }
    // A copy says "cannot ramp" in its own record until its lights have answered once, while the list is right
    // from the start, and the copy does ramp (seen on 4.3.0: 40, 30 and 60 % went to 32, 24 and 48).
    if v["ramp_capable"] == json!(false) {
        let l = request(ctx, agent, "GET_SCENE_LIST", &[]).await?;
        if let Some(can) = ramps_in_list(&l.root, scene_id) { v["ramp_capable"] = json!(can) }
    }
    v["agent_id"] = json!(agent);
    v["level_tracking"] = json!(LEVEL_TRACKING.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>());
    v["color_tracking"] = json!(COLOR_TRACKING.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>());
    Ok(v)
}

/// A light as a scene needs to know it. Its presets for brightness and for color: a scene can name one instead
/// of a value of its own; it then follows the light when the preset is changed there. `kind`: a dimmer has a
/// level in percent, a switch is off (0) or on (100), a fan has a speed from 0 (off) to 4 (high)
/// (adv_lighting.cs:2510, 3433). `one_action`: the old light driver takes no second one and does not flash (7638).
/// `colors`: any color; `whites`: white from this to this temperature. `color_fade`: 0 the color does not fade,
/// 1 it fades with the brightness, 2 on its own (2630). What a light cannot be asked is taken as one that can do everything.
pub(crate) struct Load { pub level: Vec<Value>, pub color: Vec<Value>, pub kind: &'static str, pub one_action: bool, pub can_flash: bool, pub colors: bool, pub whites: Option<(i64, i64)>, pub color_fade: i64 }
impl Default for Load { fn default() -> Load { Load { level: Vec::new(), color: Vec::new(), kind: "dimmer", one_action: false, can_flash: true, colors: true, whites: Some((1700, 10_000)), color_fade: 2 } } }
pub(crate) async fn load(ctx: &Ctx, id: i64) -> std::sync::Arc<Load> {
    ctx.cached(&format!("agents:load:{id}"), std::time::Duration::from_secs(20), || async {
        let r = ctx.director().await?.get_item(id).await?.check()?;
        let item = r.root.iter("item").find(|i| child_i64(i, "id") == Some(id));
        Ok(item.map(load_of).unwrap_or_default())
    }).await.unwrap_or_default()
}
fn load_of(item: &Element) -> Load {
    let (level, color) = light_presets(item);
    let says = |k: &str| item.iter(k).next().map(|e| truthy(e.text.trim()));
    let driver = driver_base(item.iter("config_data_file").next().map(|e| e.text.trim()).unwrap_or(""));
    let kind = if driver == "fan" { "fan" } else if says("dimmer") == Some(false) { "switch" } else { "dimmer" };
    let one_action = says("reduced_als_support").unwrap_or(driver == "light");
    let number = |k: &str, none: i64| item.iter(k).next().and_then(|e| e.text.trim().parse().ok()).unwrap_or(none);
    let whites = (says("supports_color_correlated_temperature") == Some(true)).then(|| (number("color_correlated_temperature_min", 1700), number("color_correlated_temperature_max", 10_000)));
    Load { level, color, kind, one_action, can_flash: !one_action && says("disable_flash") != Some(true), colors: says("supports_color") == Some(true), whites, color_fade: number("color_rate_behavior", 0) }
}
/// Whether a load can have this level.
fn fits(kind: &str, level: i64) -> AreaResult<()> {
    match kind {
        "fan" if level > 4 => Err(AreaError::bad_request("A fan has the speeds 0 (off) to 4 (high).")),
        "switch" if level != 0 && level != 100 => Err(AreaError::bad_request("This light does not dim: 0 is off, 100 is on.")),
        _ => Ok(()),
    }
}
fn light_presets(item: &Element) -> (Vec<Value>, Vec<Value>) {
    let all = c4_ctx::c4_core::agents::state_values(item);
    let of = |what: &str| {
        let mut l: Vec<Value> = all.get(&format!("c4type::Light {what}::preset::Light {what}presets")).and_then(Value::as_object).into_iter().flatten().filter_map(|(name, p)| {
            // "Previous On" and the two of the daylight agent are not for scenes (Composer leaves them out too).
            let id = p["id"].as_i64().filter(|i| ![0, 10, 999].contains(i))?;
            Some(if what == "Level" { json!({ "id": id, "name": name, "level": p["level"].as_f64().unwrap_or(0.0).round() as i64 }) } else { json!({ "id": id, "origin": 1, "name": name, "x": p["colorX"], "y": p["colorY"] }) })
        }).collect();
        l.sort_by_key(|p| p["id"].as_i64());
        l
    };
    (of("Level"), of("Color"))
}

/// `scene_lights`: everything of the project that can be a load of a scene, by room: `light_v2`, `light`
/// and `outlet_light`, and from OS 4 on a `fan` (3.4.2 refuses it, F10).
///
/// With `types`, `load` says what each is: "dimmer", "switch" or "fan". Every light is asked for that, a few at a time,
/// so a list that only needs the names does without it.
pub async fn lights(ctx: &Ctx, args: &Args) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::load(ctx).await?;
    let old = crate::extra::os3(ctx);
    let mut out = Vec::new();
    for n in items.of_type(item_type::PROXY) {
        let kind = driver_base(n.driver_file.as_deref().unwrap_or(""));
        if crate::scene_file::is_load(&kind, old) {
            out.push(json!({ "id": n.id, "name": n.name, "room_id": names.room_id(n.id), "room": names.room(n.id), "kind": kind }));
        }
    }
    if args.bool_or("types", false)? {
        let mut asked = tokio::task::JoinSet::new();
        let turns = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
        for (n, l) in out.iter().enumerate() {
            let (ctx, id, turns) = (ctx.clone(), l["id"].as_i64().unwrap_or(0), turns.clone());
            asked.spawn(async move { let _turn = turns.acquire().await; (n, load(&ctx, id).await.kind) });
        }
        while let Some(r) = asked.join_next().await { if let Ok((n, kind)) = r { out[n]["load"] = json!(kind) } }
    }
    out.sort_by(|a, b| {
        let k = |v: &Value| (v["room"].as_str().unwrap_or("").to_lowercase(), v["name"].as_str().unwrap_or("").to_lowercase());
        k(a).cmp(&k(b))
    });
    Ok(json!({ "lights": out }))
}

pub(crate) fn scene_ids(r: &Response) -> Vec<(i64, String)> {
    r.root
        .iter("scene_info")
        .filter_map(|i| Some((child_i64(i, "scene_id")?, i.child_text("name").unwrap_or("").trim().to_string())))
        .collect()
}

pub(crate) fn check_name(name: &str) -> AreaResult<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AreaError::bad_request("A scene needs a name."));
    }
    Ok(name)
}

/// `scene_add`: a new, empty scene. `NEW_SCENE` with `name`; the agent answers with the new id.
pub async fn add(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = check_name(args.str("name")?)?;
    let agent = find_agent(ctx, "lighting").await?;
    let before = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if before.iter().any(|(_, n)| n.eq_ignore_ascii_case(name)) {
        return Err(AreaError::conflict(format!("There is already a scene called \"{name}\".")));
    }
    crate::scene_rooms::forget_deleted(ctx).await;
    let r = request(ctx, agent, "NEW_SCENE", &[("name", name)]).await?;
    let told = r.root.iter("scene_id").next().and_then(|e| e.text.trim().parse::<i64>().ok());
    changed(ctx);
    let after = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    let found = after
        .iter()
        .find(|(id, n)| n == name && !before.iter().any(|(b, _)| b == id))
        .map(|(id, _)| *id);
    match found {
        Some(id) => Ok(json!({ "scene_id": id, "name": name, "reported_id": told, "undo": [{ "op": "scene_delete", "args": { "scene_id": id } }] })),
        None => Err(AreaError::not_confirmed(
            "The Director accepted the new scene but it is not in the scene list.",
        )),
    }
}

/// `scene_duplicate`: copy a scene under a new name. `DUPLICATE_SCENE` with `name` and
/// `SCENE_ID` is what Composer's own editor sends; confirmed on the lab by read-back on a test scene.
pub async fn duplicate(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let name = check_name(args.str("name")?)?;
    let agent = find_agent(ctx, "lighting").await?;
    let before = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if !before.iter().any(|(id, _)| *id == scene_id) {
        return Err(AreaError::not_found(format!("There is no lighting scene {scene_id}.")));
    }
    if before.iter().any(|(_, n)| n.eq_ignore_ascii_case(name)) {
        return Err(AreaError::conflict(format!("There is already a scene called \"{name}\".")));
    }
    crate::scene_rooms::forget_deleted(ctx).await;
    request(ctx, agent, "DUPLICATE_SCENE", &[("name", name), ("SCENE_ID", &scene_id.to_string())]).await?;
    changed(ctx);
    let after = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    match after.iter().find(|(id, n)| n == name && !before.iter().any(|(b, _)| b == id)) {
        Some((id, _)) => {
            crate::scene_toggle::own_off(ctx, agent, *id).await?;
            Ok(json!({ "scene_id": id, "name": name, "undo": [{ "op": "scene_delete", "args": { "scene_id": id } }] }))
        }
        None => Err(AreaError::not_confirmed(
            "The Director accepted the copy but the new scene is not in the scene list.",
        )),
    }
}

/// `scene_rename`: `EDIT_SCENE` with `SCENE_ID` and `RENAME`.
pub async fn rename(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let name = check_name(args.str("name")?)?;
    let agent = find_agent(ctx, "lighting").await?;
    let before = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if !before.iter().any(|(id, _)| *id == scene_id) {
        return Err(AreaError::not_found(format!("There is no lighting scene {scene_id}.")));
    }
    if before.iter().any(|(id, n)| *id != scene_id && n.eq_ignore_ascii_case(name)) {
        return Err(AreaError::conflict(format!("There is already a scene called \"{name}\".")));
    }
    request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &scene_id.to_string()), ("RENAME", name)]).await?;
    changed(ctx);
    let after = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    match after.iter().find(|(id, _)| *id == scene_id) {
        Some((_, n)) if n == name => {
            let old = before.iter().find(|(id, _)| *id == scene_id).map(|b| b.1.clone()).unwrap_or_default();
            let undo = if old == name || old.is_empty() { json!([]) } else { json!([{ "op": "scene_rename", "args": { "scene_id": scene_id, "name": old } }]) };
            Ok(json!({ "scene_id": scene_id, "name": name, "unchanged": old == name, "undo": undo }))
        }
        _ => Err(AreaError::not_confirmed(
            "The Director accepted the rename but the scene still has its old name.",
        )),
    }
}

/// `scene_delete`: `DELETE_SCENE` with `SCENE_ID`.
pub async fn delete(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let agent = find_agent(ctx, "lighting").await?;
    let before = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if !before.iter().any(|(id, _)| *id == scene_id) {
        return Err(AreaError::not_found(format!("There is no lighting scene {scene_id}.")));
    }
    let (name, all) = crate::back::scene(ctx, agent, scene_id).await?;
    let kept = crate::back::keep(ctx, "scene", agent, scene_id, &name, all, vec![]).await;
    request(ctx, agent, "DELETE_SCENE", &[("SCENE_ID", &scene_id.to_string())]).await?;
    changed(ctx);
    let after = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if after.iter().any(|(id, _)| *id == scene_id) {
        return Err(AreaError::not_confirmed(
            "The Director accepted the delete but the scene is still in the list.",
        ));
    }
    // Composer leaves that to the room, which goes on showing the number until somebody asks it again. The next scene
    // gets the lowest free number, and would stand in the menus of this one.
    crate::scene_rooms::forget_deleted(ctx).await;
    Ok(kept.answer(ctx, json!({ "scene_id": scene_id, "deleted": true })).await)
}

fn bool_text(v: &Value) -> AreaResult<&'static str> {
    match v {
        Value::Bool(b) => Ok(if *b { "True" } else { "False" }),
        Value::String(s) => Ok(if truthy(s) { "True" } else { "False" }),
        Value::Number(n) => Ok(if n.as_i64().unwrap_or(0) != 0 { "True" } else { "False" }),
        _ => Err(AreaError::bad_request("This setting is on or off.")),
    }
}

pub(crate) fn int_value(v: &Value, what: &str, min: i64, max: i64) -> AreaResult<i64> {
    let n = match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .ok_or_else(|| AreaError::bad_request(format!("{what} must be a whole number.")))?;
    if n < min || n > max {
        return Err(AreaError::bad_request(format!("{what} must be between {min} and {max}.")));
    }
    Ok(n)
}

fn hex_color(v: &Value) -> AreaResult<String> {
    let s = v.as_str().unwrap_or("").trim().trim_start_matches('#').to_ascii_lowercase();
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(s)
    } else {
        Err(AreaError::bad_request("A button color is six hex digits, for example 0000ff."))
    }
}

/// The colors of a scene's keypad buttons as they are sent: color, parameter, button.
pub(crate) fn colors(c: &Value) -> Vec<(&str, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (button, number) in [("top", "0"), ("bottom", "1"), ("toggle", "2")] { for (k, w) in [("active", "ACTIVE_COLOR"), ("inactive", "INACTIVE_COLOR")] {
        if let Some(hex) = c[button][k].as_str().filter(|h| h.len() == 6) { out.push((hex, w, number)) }
    } }
    out
}
/// `scene_colors_put`: the same button colors in several scenes (Composer: Apply To, adv_lighting.cs:9155).
pub async fn colors_put(ctx: &Ctx, args: &Args) -> AreaResult {
    let (ids, want) = (args.list_i64("scene_ids")?, args.value("colors")?);
    if ids.is_empty() || colors(want).is_empty() { return Err(AreaError::bad_request("Pick at least one scene and one color.")) }
    let agent = find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    let read = |id: i64| { let names = &names; async move { Ok::<Value, AreaError>(scene_json(&read_scene_element(ctx, agent, id).await?, names)["colors"].clone()) } };
    let mut undo = Vec::new();
    for id in &ids {
        let was = read(*id).await?;
        for (hex, w, button) in colors(want) { request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &id.to_string()), (w, hex), ("BUTTON_ID", button)]).await?; }
        changed(ctx);
        let now = read(*id).await?;
        if colors(want).iter().any(|c| !colors(&now).iter().any(|n| n.0.eq_ignore_ascii_case(c.0) && n.1 == c.1 && n.2 == c.2)) { return Err(AreaError::not_confirmed(format!("The controller took the colors, but scene {id} still shows others."))) }
        if now != was { undo.push(json!({ "op": "scene_colors_put", "args": { "scene_ids": [id], "colors": was } })) }
    }
    Ok(json!({ "scene_ids": ids, "unchanged": undo.is_empty(), "undo": undo }))
}

/// `scene_set`: change one setting of a scene. `EDIT_SCENE` with `SCENE_ID` and one field:
/// `HOLD_RATE_UP`, `HOLD_RATE_DOWN` (milliseconds), `TRACK_MODE` (0 all loads, 1 any load),
/// `ACTIVE_COLOR` / `INACTIVE_COLOR` with `BUTTON_ID` (0 top, 1 bottom, 2 toggle), or
/// `user_defined` (Composer's "Run as Navigator": sends `user_defined_scene`).
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let field = args.str("field")?;
    let value = args.get("value").filter(|v| !v.is_null()).ok_or_else(|| AreaError::bad_request("missing argument 'value'"))?;
    let agent = find_agent(ctx, "lighting").await?;
    let sid = scene_id.to_string();
    // (wire params, element to read back, expected text)
    let (params, tag, want): (Vec<(String, String)>, String, String) = match field {
        "hold_rate_up" | "hold_rate_down" => {
            let ms = int_value(value, "The hold rate", 0, 3_600_000)?;
            (vec![(field.to_ascii_uppercase(), ms.to_string())], field.to_string(), ms.to_string())
        }
        "track_mode" => {
            let m = int_value(value, "Tracking", 0, 1)?;
            (vec![("TRACK_MODE".into(), m.to_string())], "track_mode".into(), m.to_string())
        }
        "color" => {
            let button = args.str("button")?;
            let (button_id, prefix) = match button {
                "top" => (0, "top"),
                "bottom" => (1, "btm"),
                "toggle" => (2, "toggle"),
                _ => return Err(AreaError::bad_request("The button is top, bottom or toggle.")),
            };
            let state = match args.str("state")? {
                "active" => "active",
                "inactive" => "inactive",
                _ => return Err(AreaError::bad_request("The state is active or inactive.")),
            };
            let hex = hex_color(value)?;
            (
                vec![(format!("{}_COLOR", state.to_ascii_uppercase()), hex.clone()), ("BUTTON_ID".into(), button_id.to_string())],
                format!("{prefix}_{state}_color"),
                hex,
            )
        }
        "user_defined" => {
            // Composer's "Run as Navigator": the scene is marked user-defined so it shows in the resident's Navigator.
            let on = value.as_bool().or_else(|| value.as_str().map(|s| matches!(s, "true" | "True" | "1"))).ok_or_else(|| AreaError::bad_request("Run as Navigator is on or off."))?;
            (vec![("user_defined_scene".into(), on.to_string())], "user_defined".into(), on.to_string())
        }
        other => return Err(AreaError::bad_request(format!("'{other}' is not a scene setting that can be changed here."))),
    };
    let mut wire: Vec<(&str, &str)> = vec![("SCENE_ID", sid.as_str())];
    wire.extend(params.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    let was = read_scene_element(ctx, agent, scene_id).await?.child_text(&tag).unwrap_or("").trim().to_ascii_lowercase();
    request(ctx, agent, "EDIT_SCENE", &wire).await?;
    changed(ctx);
    let after = read_scene_element(ctx, agent, scene_id).await?;
    let got = after.child_text(&tag).unwrap_or("").trim().to_ascii_lowercase();
    if got != want.to_ascii_lowercase() {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the change but the scene still shows {tag} = \"{got}\"."
        )));
    }
    Ok(json!({ "scene_id": scene_id, "field": field, "value": want, "unchanged": was == got, "undo": if was == got { json!([]) } else { set_back(args, scene_id, field, &was) } }))
}
/// The call that gives a scene setting its old value back. `was` is how the scene had it. Nothing when it had none that can be sent.
fn set_back(args: &Args, scene_id: i64, field: &str, was: &str) -> Value {
    let mut a = json!({ "scene_id": scene_id, "field": field });
    a["value"] = match field {
        "color" => { (a["button"], a["state"]) = (args.get("button").cloned().unwrap_or_default(), args.get("state").cloned().unwrap_or_default()); json!(was) }
        "user_defined" => json!(truthy(was)),
        _ => match was.parse::<i64>() { Ok(n) => json!(n), Err(_) => return json!([]) },
    };
    if was.is_empty() { json!([]) } else { json!([{ "op": "scene_set", "args": a }]) }
}

fn member_of<'a>(scene: &'a Element, device_id: i64) -> Option<&'a Element> {
    scene.iter("AdvSceneMember").find(|m| child_i64(m, "device_id") == Some(device_id))
}

/// `scene_members_add`: add lights to a scene. `ADD_MEMBERS` with `SCENE_ID` and `members`
/// (`<MEMBER_ID>id</MEMBER_ID>` per light).
pub async fn members_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let ids = args.list_i64("device_ids")?;
    if ids.is_empty() {
        return Err(AreaError::bad_request("Pick at least one light."));
    }
    let agent = find_agent(ctx, "lighting").await?;
    let items = ctx.items().await?;
    for id in &ids {
        let Some(n) = items.by_id(*id) else { return Err(AreaError::not_found(format!("There is no item {id} in this project."))) };
        if crate::extra::os3(ctx) && driver_base(n.driver_file.as_deref().unwrap_or("")) == "fan" { return Err(AreaError::bad_request("OS 3 takes no fans in scenes.")) }
    }
    let before = read_scene_element(ctx, agent, scene_id).await?;
    let fresh: Vec<i64> = ids.iter().copied().filter(|id| member_of(&before, *id).is_none()).collect();
    if fresh.is_empty() {
        return Err(AreaError::conflict("Those lights are already in the scene."));
    }
    let members: String = fresh.iter().map(|id| format!("<MEMBER_ID>{id}</MEMBER_ID>")).collect();
    request(ctx, agent, "ADD_MEMBERS", &[("SCENE_ID", &scene_id.to_string()), ("members", &members)]).await?;
    changed(ctx);
    let after = read_scene_element(ctx, agent, scene_id).await?;
    let missing: Vec<i64> = fresh.iter().copied().filter(|id| member_of(&after, *id).is_none()).collect();
    if !missing.is_empty() {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the lights but {} of {} did not join the scene (it only takes lights it can drive).",
            missing.len(),
            fresh.len()
        ))
        .with_detail(json!({ "missing": missing })));
    }
    Ok(json!({ "scene_id": scene_id, "added": fresh, "undo": [{ "op": "scene_member_remove", "args": { "scene_id": scene_id, "device_ids": fresh } }] }))
}

/// `scene_member_remove`: take lights out of a scene. `DELETE_MEMBER` with `SCENE_ID` and
/// `MEMBER_ID` is what Composer's own editor sends.
pub async fn member_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let ids = if args.has("device_ids") { args.list_i64("device_ids")? } else { vec![args.i64("device_id")?] };
    let agent = find_agent(ctx, "lighting").await?;
    let before = read_scene_element(ctx, agent, scene_id).await?;
    if ids.is_empty() || ids.iter().any(|id| member_of(&before, *id).is_none()) {
        return Err(AreaError::not_found("That light is not in the scene."));
    }
    for id in &ids { request(ctx, agent, "DELETE_MEMBER", &[("SCENE_ID", &scene_id.to_string()), ("MEMBER_ID", &id.to_string())]).await?; }
    changed(ctx);
    let after = read_scene_element(ctx, agent, scene_id).await?;
    if ids.iter().any(|id| member_of(&after, *id).is_some()) {
        return Err(AreaError::not_confirmed(
            "The Director accepted the removal but the light is still in the scene.",
        ));
    }
    Ok(json!({ "scene_id": scene_id, "removed": ids, "undo": as_before(ctx, scene_id, &before, &ids).await? }))
}
/// The call that gives lights back what they had in `before`, values, actions and all.
async fn as_before(ctx: &Ctx, scene_id: i64, before: &Element, ids: &[i64]) -> AreaResult {
    let names = Names::load(ctx).await?;
    let lights: Vec<Value> = ids.iter().filter_map(|id| member_of(before, *id)).map(|m| member_json(m, &names)).collect();
    Ok(json!([{ "op": "scene_lights_put", "args": { "scene_id": scene_id, "lights": lights } }]))
}
/// The answer to a change of a scene that was read before it. When the scene is as it was, there is nothing to take back.
pub(crate) async fn unless_same(ctx: &Ctx, scene_id: i64, before: &Element, mut v: Value) -> AreaResult {
    if read_scene_element(ctx, find_agent(ctx, "lighting").await?, scene_id).await?.to_xml() == before.to_xml() {
        (v["unchanged"], v["undo"]) = (json!(true), json!([]));
    }
    Ok(v)
}
/// [`as_before`], and the lights that were not in the scene go out of it.
pub(crate) async fn lights_back(ctx: &Ctx, scene_id: i64, before: &Element, ids: &[i64]) -> AreaResult {
    let (had, new): (Vec<i64>, Vec<i64>) = ids.iter().partition(|id| member_of(before, **id).is_some());
    let mut undo = if had.is_empty() { json!([]) } else { as_before(ctx, scene_id, before, &had).await? };
    if !new.is_empty() { undo.as_array_mut().unwrap().push(json!({ "op": "scene_member_remove", "args": { "scene_id": scene_id, "device_ids": new } })) }
    Ok(undo)
}

fn num_equal(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < 0.0005,
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// `scene_member_set`: one setting of a light in a scene. `EDIT_MEMBER` with `SCENE_ID`,
/// `MEMBER_ID` and one of `flash`, `ignore_ramp`, `track_level_tracking`, `track_level`,
/// `track_color_tracking`. Flash replaces the actions of the light by two of its own, on and a second
/// later off, and leaves these when it is switched off again.
pub async fn member_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let device_id = args.i64("device_id")?;
    let field = args.str("field")?;
    let value = args.value("value")?;
    let text = match field {
        "flash" | "ignore_ramp" => bool_text(value)?.to_string(),
        "track_level_tracking" => int_value(value, "Brightness tracking", 0, 4)?.to_string(),
        "track_color_tracking" => int_value(value, "Color tracking", 0, 2)?.to_string(),
        "track_level" => int_value(value, "The tracked level", 0, 100)?.to_string(),
        other => return Err(AreaError::bad_request(format!("'{other}' is not a load setting that can be changed here."))),
    };
    let agent = find_agent(ctx, "lighting").await?;
    let before = read_scene_element(ctx, agent, scene_id).await?;
    if member_of(&before, device_id).is_none() {
        return Err(AreaError::not_found("That light is not in the scene."));
    }
    if field == "flash" && text == "True" && !load(ctx, device_id).await.can_flash { return Err(AreaError::conflict("This light cannot flash.")) }
    request(
        ctx,
        agent,
        "EDIT_MEMBER",
        &[("SCENE_ID", &scene_id.to_string()), ("MEMBER_ID", &device_id.to_string()), (field, &text)],
    )
    .await?;
    changed(ctx);
    let after = read_scene_element(ctx, agent, scene_id).await?;
    let got = member_of(&after, device_id).and_then(|m| m.child_text(field)).unwrap_or("").to_string();
    if !num_equal(&got, &text) {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the change but the scene still shows \"{got}\"."
        )));
    }
    // The step that goes off keeps the "On" preset of the light beside its level 0. A light that goes by the
    // preset would stay on; the level sent once more takes it away.
    let off = member_of(&after, device_id).and_then(|m| m.find_all("all_elements/element").get(1).map(|e| child_i64(e, "level") == Some(0) && child_i64(e, "levelPresetID").unwrap_or(0) != 0));
    if field == "flash" && text == "True" && off == Some(true) {
        request(ctx, agent, "EDIT_ELEMENT", &[("SCENE_ID", &scene_id.to_string()), ("MEMBER_ID", &device_id.to_string()), ("ELEMENT_ID", "1"), ("level", "0")]).await?;
    }
    let mut out = json!({ "scene_id": scene_id, "device_id": device_id, "field": field, "value": text });
    out["undo"] = if field == "flash" { as_before(ctx, scene_id, &before, &[device_id]).await? } else {
        let was = member_of(&before, device_id).and_then(|m| m.child_text(field)).unwrap_or("").to_string();
        let was = if field == "ignore_ramp" { json!(crate::state::truthy(&was)) } else { json!(was.trim().parse::<f64>().unwrap_or(0.0) as i64) };
        json!([{ "op": "scene_member_set", "args": { "scene_id": scene_id, "device_id": device_id, "field": field, "value": was } }])
    };
    Ok(out)
}

const MOST_ACTIONS: usize = 16;
const FLASHES: &str = "A flashing light has two actions of its own. Switch Flash off first.";
/// `scene_element_add`: one more action (a timed step) for a light. `ADD_ELEMENT` with
/// `SCENE_ID` and `MEMBER_ID`. The agent takes any number of them, and more for a flashing light;
/// Composer does not (adv_lighting.cs:3098, 4284).
pub async fn element_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let device_id = args.i64("device_id")?;
    let agent = find_agent(ctx, "lighting").await?;
    let count = |s: &Element| member_of(s, device_id).map(|m| m.find_all("all_elements/element").len());
    let scene = read_scene_element(ctx, agent, scene_id).await?;
    let before = count(&scene).ok_or_else(|| AreaError::not_found("That light is not in the scene."))?;
    if flashes(&scene, device_id) { return Err(AreaError::conflict(FLASHES)) }
    if load(ctx, device_id).await.one_action { return Err(AreaError::conflict("This light takes only one action.")) }
    if before >= MOST_ACTIONS { return Err(AreaError::conflict(format!("A light has {MOST_ACTIONS} actions at most."))) }
    request(ctx, agent, "ADD_ELEMENT", &[("SCENE_ID", &scene_id.to_string()), ("MEMBER_ID", &device_id.to_string())]).await?;
    changed(ctx);
    let after = count(&read_scene_element(ctx, agent, scene_id).await?).unwrap_or(0);
    if after != before + 1 {
        return Err(AreaError::not_confirmed("The Director accepted the new action but the light still has the same actions."));
    }
    Ok(json!({ "scene_id": scene_id, "device_id": device_id, "elements": after, "undo": [{ "op": "scene_element_remove", "args": { "scene_id": scene_id, "device_id": device_id, "element": after - 1 } }] }))
}
fn flashes(scene: &Element, device_id: i64) -> bool { member_of(scene, device_id).and_then(|m| m.child_text("flash")).is_some_and(truthy) }

/// `scene_element_remove`: remove one action of a light. `DELETE_ELEMENT` with `SCENE_ID`,
/// `MEMBER_ID` and `ELEMENT_ID` (counted from 0).
pub async fn element_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let device_id = args.i64("device_id")?;
    let element = args.i64("element")?;
    let agent = find_agent(ctx, "lighting").await?;
    let count = |s: &Element| member_of(s, device_id).map(|m| m.find_all("all_elements/element").len());
    let scene = read_scene_element(ctx, agent, scene_id).await?;
    let before = count(&scene).ok_or_else(|| AreaError::not_found("That light is not in the scene."))?;
    if flashes(&scene, device_id) { return Err(AreaError::conflict(FLASHES)) }
    if element < 0 || element as usize >= before {
        return Err(AreaError::not_found("That light has no such action."));
    }
    if before <= 1 {
        return Err(AreaError::conflict("A light keeps at least one action. Remove the light from the scene instead."));
    }
    request(
        ctx,
        agent,
        "DELETE_ELEMENT",
        &[("SCENE_ID", &scene_id.to_string()), ("MEMBER_ID", &device_id.to_string()), ("ELEMENT_ID", &element.to_string())],
    )
    .await?;
    changed(ctx);
    let after = count(&read_scene_element(ctx, agent, scene_id).await?).unwrap_or(0);
    if after + 1 != before {
        return Err(AreaError::not_confirmed("The Director accepted the removal but the light still has the same actions."));
    }
    Ok(json!({ "scene_id": scene_id, "device_id": device_id, "elements": after, "undo": as_before(ctx, scene_id, &scene, &[device_id]).await? }))
}

/// `scene_element_set`: one value of one action. `EDIT_ELEMENT` with `SCENE_ID`,
/// `MEMBER_ID`, `ELEMENT_ID` and one of `level` (0-100), `level_rate`, `color_rate`,
/// `delay` (milliseconds), `level_enabled`, `color_enabled`, `level_preset_id`,
/// `color_mode`; `color` sends `color_x` and `color_y` together; `color_preset` sends
/// `color_preset_id` and `color_preset_origin` together. A value of its own takes a preset away. The
/// agent keeps any number as a preset, with level 0 (4.3.0), so only what the light has is sent.
pub async fn element_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let device_id = args.i64("device_id")?;
    let element = args.i64("element")?;
    let field = args.str("field")?;
    let value = args.value("value")?;
    // (wire name, text, element tag to read back)
    let sets: Vec<(&str, String, &str)> = match field {
        "level" => vec![("level", int_value(value, "The level", 0, 100)?.to_string(), "level")],
        "level_rate" => vec![("level_rate", int_value(value, "The rate", 0, 86_400_000)?.to_string(), "levelRate")],
        "color_rate" => vec![("color_rate", int_value(value, "The rate", 0, 86_400_000)?.to_string(), "colorRate")],
        "delay" => vec![("delay", int_value(value, "The delay", 0, 86_400_000)?.to_string(), "delay")],
        "level_enabled" => vec![("level_enabled", bool_text(value)?.to_string(), "levelEnabled")],
        "color_enabled" => vec![("color_enabled", bool_text(value)?.to_string(), "colorEnabled")],
        "level_preset_id" => vec![("level_preset_id", int_value(value, "The preset", 0, 65535)?.to_string(), "levelPresetID")],
        "color_mode" => vec![("color_mode", int_value(value, "The color mode", 0, 8)?.to_string(), "colorMode")],
        "color" => {
            let x = value.get("x").and_then(Value::as_f64);
            let y = value.get("y").and_then(Value::as_f64);
            match (x, y) {
                (Some(x), Some(y)) if (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) => {
                    vec![("color_x", format!("{x:.6}"), "colorX"), ("color_y", format!("{y:.6}"), "colorY")]
                }
                _ => return Err(AreaError::bad_request("A color is { x, y }, each between 0 and 1.")),
            }
        }
        "color_preset" => {
            let id = value.get("id").map(|v| int_value(v, "The preset", 0, 65535)).transpose()?;
            let origin = value.get("origin").map(|v| int_value(v, "The preset origin", 0, 8)).transpose()?;
            match (id, origin) {
                (Some(id), Some(origin)) => vec![
                    ("color_preset_id", id.to_string(), "colorPresetID"),
                    ("color_preset_origin", origin.to_string(), "colorPresetOrigin"),
                ],
                _ => return Err(AreaError::bad_request("A color preset is { id, origin }.")),
            }
        }
        other => return Err(AreaError::bad_request(format!("'{other}' is not an action setting that can be changed here."))),
    };
    if field == "level" { fits(load(ctx, device_id).await.kind, sets[0].1.parse().unwrap_or(0))?; }
    let wanted = match field { "level_preset_id" => value.as_i64().map(|i| (i, 1)), "color_preset" => value["id"].as_i64().zip(value["origin"].as_i64()), _ => None };
    if let Some((id, 1)) = wanted {
        let l = load(ctx, device_id).await;
        if !(if field == "color_preset" { &l.color } else { &l.level }).iter().any(|p| p["id"] == id) { return Err(AreaError::bad_request("The light has no such preset.")) }
    }
    // The presets of the Color agent have numbers of their own. When it does not answer, the scene says what it took.
    if let Some((id, 2)) = wanted {
        if crate::extra::has_preset(ctx, id).await == Some(false) { return Err(AreaError::bad_request("The Color agent has no such preset.")) }
    }
    let agent = find_agent(ctx, "lighting").await?;
    let find = |s: &Element| {
        member_of(s, device_id).and_then(|m| m.find_all("all_elements/element").get(element.max(0) as usize).map(|e| (*e).clone()))
    };
    let before = read_scene_element(ctx, agent, scene_id).await?;
    if find(&before).is_none() {
        return Err(AreaError::not_found("That light has no such action in this scene."));
    }
    let (sid, mid, eid) = (scene_id.to_string(), device_id.to_string(), element.to_string());
    let mut wire: Vec<(&str, &str)> = vec![("SCENE_ID", &sid), ("MEMBER_ID", &mid), ("ELEMENT_ID", &eid)];
    wire.extend(sets.iter().map(|(k, v, _)| (*k, v.as_str())));
    request(ctx, agent, "EDIT_ELEMENT", &wire).await?;
    changed(ctx);
    let after = find(&read_scene_element(ctx, agent, scene_id).await?)
        .ok_or_else(|| AreaError::not_confirmed("The action is gone after the change."))?;
    for (_, want, tag) in &sets {
        let got = after.child_text(tag).unwrap_or("");
        if !num_equal(got, want) {
            return Err(AreaError::not_confirmed(format!(
                "The Director accepted the change but the scene still shows {tag} = \"{}\".",
                got.trim()
            )));
        }
    }
    let undo = as_before(ctx, scene_id, &before, &[device_id]).await?;
    unless_same(ctx, scene_id, &before, json!({ "scene_id": scene_id, "device_id": device_id, "element": element, "field": field, "undo": undo })).await
}

/// `scene_run`: activate or deactivate a scene now: `ACTIVATE_SCENE` / `DEACTIVATE_SCENE`
/// with an integer `SCENE_ID`, in the form stored scene programming has on the lab
/// (`owneridtype="agent"`, `owneriditem` = the scene id). It moves real lights.
/// Proven with pretend lights, on 3.4.2 and 4.3.0.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    use c4_ctx::c4_core::{cmd_param, device_command, Param};
    let scene_id = args.i64("scene_id")?;
    let command = match args.str("action")? {
        "activate" => "ACTIVATE_SCENE",
        "deactivate" => "DEACTIVATE_SCENE",
        _ => return Err(AreaError::bad_request("The action is activate or deactivate.")),
    };
    let agent = find_agent(ctx, "lighting").await?;
    let before = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if !before.iter().any(|(id, _)| *id == scene_id) {
        return Err(AreaError::not_found(format!("There is no lighting scene {scene_id}.")));
    }
    if command == "DEACTIVATE_SCENE" && Second::of(&read_scene_element(ctx, agent, scene_id).await?) == Second::Nothing { return Err(AreaError::conflict("Nothing happens when this scene is deactivated. Choose first what a second press does.")) }
    let data = device_command(command, &cmd_param("SCENE_ID", scene_id, "INTEGER"), "agent", &scene_id.to_string());
    ctx.call("SendToDevice", &[Param::number("iddevice", agent), Param::raw("data", data)])
        .await?;
    changed(ctx);
    Ok(json!({ "scene_id": scene_id, "sent": command, "note": "Sent. The scene list shows the new state once the lights have answered." }))
}

/// `scene_capture`: take the levels or colors the lights have now into the scene.
/// `EDIT_SCENE` with `USE_CURRENT_LEVELS` / `USE_CURRENT_COLORS`.
pub async fn capture(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let field = match args.str("what")? { "levels" => "USE_CURRENT_LEVELS", "colors" => "USE_CURRENT_COLORS", _ => return Err(AreaError::bad_request("what is levels or colors.")) };
    let agent = find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    let before = read_scene_element(ctx, agent, scene_id).await?;
    request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &scene_id.to_string()), (field, "True")]).await?;
    changed(ctx);
    let mut out = scene_json(&read_scene_element(ctx, agent, scene_id).await?, &names);
    let lights: Vec<i64> = before.iter("AdvSceneMember").filter_map(|m| child_i64(m, "device_id")).collect();
    out["unchanged"] = json!(lights.is_empty());
    out["undo"] = if lights.is_empty() { json!([]) } else { as_before(ctx, scene_id, &before, &lights).await? };
    Ok(out)
}

/// `scene_sync`: write the scene to its lights again. `SYNC_SCENE`; without an id every scene.
/// The controller does not report the result.
pub async fn sync(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find_agent(ctx, "lighting").await?;
    let all = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    let ids: Vec<i64> = match args.opt_i64("scene_id")? { Some(id) if all.iter().any(|(i, _)| *i == id) => vec![id], Some(id) => return Err(AreaError::not_found(format!("There is no lighting scene {id}."))), None => all.into_iter().map(|(i, _)| i).collect() };
    for id in &ids { request(ctx, agent, "SYNC_SCENE", &[("SCENE_ID", &id.to_string())]).await?; }
    Ok(json!({ "sent": ids, "note": "Sent. The controller does not report when the lights have it." }))
}

/// `scene_ramp`: hold to brighten or dim, as a keypad button does. Moves real lights.
pub async fn ramp(ctx: &Ctx, args: &Args) -> AreaResult {
    in_turn(ramp_now(ctx, args)).await
}
/// Ramp commands go out one after the other, in the order they came. After a quick tap the "stop"
/// could otherwise overtake its "down", and the lights would dim all the way. A start that fails
/// or is given up on does not hold up the stop.
async fn in_turn<T>(work: impl std::future::Future<Output = T>) -> T {
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = TURN.lock().await;
    work.await
}
async fn ramp_now(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let command = match args.str("action")? { "up" => "RAMP_SCENE_UP", "down" => "RAMP_SCENE_DOWN", "stop" => "STOP_RAMP_SCENE", _ => return Err(AreaError::bad_request("The action is up, down or stop.")) };
    let agent = find_agent(ctx, "lighting").await?;
    read_scene_element(ctx, agent, scene_id).await?;
    request(ctx, agent, command, &[("SCENE_ID", &scene_id.to_string())]).await?;
    Ok(json!({ "scene_id": scene_id, "sent": command }))
}

/// `scene_apply`: the same values for many lights at once. `set` holds fields of
/// `scene_element_set` (for action `element`, 0 is the first) and of `scene_member_set`. A light that
/// does not dim goes on for every level but 0. Stops at the first one that is not confirmed and says how far it came.
pub async fn apply(ctx: &Ctx, args: &Args) -> AreaResult {
    let scene_id = args.i64("scene_id")?;
    let ids = args.list_i64("device_ids")?;
    let element = args.i64_or("element", 0)?;
    let set = args.value("set")?.as_object().cloned().filter(|s| !s.is_empty()).ok_or_else(|| AreaError::bad_request("set is { level: 40, level_rate: 2000, .. }."))?;
    const MEMBER: &[&str] = &["flash", "ignore_ramp", "track_level_tracking", "track_level", "track_color_tracking"];
    let before = read_scene_element(ctx, find_agent(ctx, "lighting").await?, scene_id).await?;
    // Also when it stops halfway: the lights before that one were changed.
    let undo = as_before(ctx, scene_id, &before, &ids).await?;
    let mut done = 0;
    for id in &ids {
        for (field, value) in &set {
            let on = json!(100);
            let value = if field == "level" && value.as_i64().is_some_and(|v| v > 0) && load(ctx, *id).await.kind == "switch" { &on } else { value };
            let a = Args::new(json!({ "scene_id": scene_id, "device_id": id, "element": element, "field": field, "value": value }));
            let r = if MEMBER.contains(&field.as_str()) { member_set(ctx, &a).await } else { element_set(ctx, &a).await };
            if let Err(e) = r { return Err(AreaError::new(e.status, e.code, if ids.len() == 1 { e.message } else { format!("{done} of {} lights are done, then: {}", ids.len(), e.message) }).with_detail(json!({ "device_id": id, "field": field, "undo": undo }))) }
        }
        done += 1;
    }
    unless_same(ctx, scene_id, &before, json!({ "scene_id": scene_id, "lights": done, "undo": undo })).await
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_quick_stop_never_overtakes_its_start() {
        use std::time::Duration;
        let sent = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let run = |what: &'static str, ms: u64| {
            let sent = sent.clone();
            tokio::spawn(super::in_turn(async move { tokio::time::sleep(Duration::from_millis(ms)).await; sent.lock().unwrap().push(what) }))
        };
        let down = run("down", 60);
        tokio::time::sleep(Duration::from_millis(10)).await;
        let stop = run("stop", 0);
        down.await.unwrap(); stop.await.unwrap();
        assert_eq!(*sent.lock().unwrap(), ["down", "stop"]);
        // One that is given up on lets the next one through.
        let _ = tokio::time::timeout(Duration::from_millis(5), super::in_turn(std::future::pending::<()>())).await;
        tokio::time::timeout(Duration::from_secs(1), super::in_turn(async {})).await.expect("the stop still goes");
    }

    use super::*;

    const SCENE: &str = "<AdvScene><name>Evening</name><track_mode>0</track_mode>\
        <top_active_color>0000FF</top_active_color><top_inactive_color>000000</top_inactive_color>\
        <btm_active_color>000000</btm_active_color><btm_inactive_color>0000ff</btm_inactive_color>\
        <toggle_active_color>0000ff</toggle_active_color><toggle_inactive_color>000000</toggle_inactive_color>\
        <hold_rate_up>5000</hold_rate_up><hold_rate_down>4000</hold_rate_down><scene_id>6</scene_id>\
        <toggle_id>65535</toggle_id><is_active>False</is_active><ramp_capable>True</ramp_capable>\
        <all_members><AdvSceneMember><device_id>40</device_id><track_level_tracking>4</track_level_tracking>\
        <track_level>100</track_level><track_color_x>0</track_color_x><track_color_y>0</track_color_y>\
        <track_color_mode>0</track_color_mode><track_color_tracking>2</track_color_tracking><flash>False</flash>\
        <ignore_ramp>False</ignore_ramp><all_elements><element><delay>0</delay><levelEnabled>True</levelEnabled>\
        <levelRate>750</levelRate><level>40</level><levelPresetID>0</levelPresetID><colorEnabled>True</colorEnabled>\
        <colorRate>750</colorRate><colorX>0.356698</colorX><colorY>0.360442</colorY><colorMode>1</colorMode>\
        <colorPresetID>1</colorPresetID><colorPresetOrigin>1</colorPresetOrigin></element>\
        <element><delay>2000</delay><levelEnabled>True</levelEnabled><levelRate>0</levelRate><level>0</level>\
        <levelPresetID>0</levelPresetID><colorEnabled>False</colorEnabled><colorRate>0</colorRate></element>\
        </all_elements></AdvSceneMember></all_members></AdvScene>";

    #[test]
    fn a_scene_is_found_by_a_preset_of_the_color_agent_only() {
        let own = Element::parse(&format!("<x>{SCENE}</x>")).unwrap();
        assert!(showing(&own, 1).is_empty(), "that is preset 1 of the light itself");
        let agent = Element::parse(&format!("<x>{}</x>", SCENE.replace("<colorPresetOrigin>1<", "<colorPresetOrigin>2<"))).unwrap();
        assert_eq!(showing(&agent, 1).iter().map(|s| s["name"].clone()).collect::<Vec<_>>(), [json!("Evening")]);
    }

    #[test]
    fn a_light_tells_its_presets() {
        let item = Element::parse("<item><id>9</id><state_values><value name=\"c4type::Light Level::preset::Light Levelpresets\">{\"Movie\":{\"id\":1000,\"level\":15.0},\"On\":{\"id\":1,\"level\":100.0},\"Previous On\":{\"id\":10,\"level\":40.0}}</value></state_values></item>").unwrap();
        assert_eq!(light_presets(&item), (vec![json!({ "id": 1, "name": "On", "level": 100 }), json!({ "id": 1000, "name": "Movie", "level": 15 })], vec![]));
    }

    #[test]
    fn a_light_tells_what_it_can_do() {
        let of = |driver: &str, can: &str| load_of(&Element::parse(&format!("<item><id>9</id><itemdata><config_data_file>{driver}</config_data_file></itemdata><devicedata><capabilities>{can}</capabilities></devicedata></item>")).unwrap());
        let color = of("light_v2.c4i", "<dimmer>True</dimmer><supports_color>True</supports_color><supports_color_correlated_temperature>True</supports_color_correlated_temperature><color_correlated_temperature_min>2000</color_correlated_temperature_min><color_correlated_temperature_max>6500</color_correlated_temperature_max><color_rate_behavior>2</color_rate_behavior>");
        assert_eq!((color.kind, color.colors, color.whites, color.color_fade, color.one_action, color.can_flash), ("dimmer", true, Some((2000, 6500)), 2, false, true));
        let switch = of("light_v2.c4i", "<dimmer>False</dimmer><disable_flash>True</disable_flash>");
        assert_eq!((switch.kind, switch.colors, switch.whites, switch.can_flash), ("switch", false, None, false));
        let (fan, old) = (of("fan.c4i", ""), of("light.c4i", "<dimmer>True</dimmer>"));
        assert_eq!((fan.kind, fan.one_action, old.kind, old.one_action, old.can_flash), ("fan", false, "dimmer", true, false));
        assert!(fits("fan", 4).is_ok() && fits("fan", 5).is_err() && fits("switch", 40).is_err() && fits("switch", 100).is_ok() && fits("dimmer", 40).is_ok());
    }

    /// What 4.3.0 sent right after `DUPLICATE_SCENE`: the list says the copy ramps, its own record does not yet.
    #[test]
    fn the_list_knows_that_a_fresh_copy_ramps() {
        let list = Element::parse("<c4soap><scenes><scene_info><scene_id>2</scene_id><name>Dinner</name><is_active>False</is_active><ramp_capable>True</ramp_capable></scene_info><scene_info><scene_id>5</scene_id><name>Dinner copy</name><is_active>False</is_active><ramp_capable>True</ramp_capable></scene_info><scene_info><scene_id>7</scene_id><name>Switches</name><ramp_capable>False</ramp_capable></scene_info></scenes></c4soap>").unwrap();
        assert_eq!([ramps_in_list(&list, 5), ramps_in_list(&list, 7), ramps_in_list(&list, 9)], [Some(true), Some(false), None]);
    }

    #[test]
    fn decodes_a_scene() {
        let names = Names::from_pairs(&[(40, "Pendants", 21, "Kitchen")]);
        let v = scene_json(&Element::parse(SCENE).unwrap(), &names);
        assert_eq!(v["scene_id"], 6);
        assert_eq!(v["name"], "Evening");
        assert_eq!(v["toggle_id"], Value::Null);
        assert_eq!(v["hold_rate_down"], 4000);
        assert_eq!(v["is_active"], false);
        assert_eq!(v["lock_loads"], Value::Null);
        assert_eq!(v["colors"]["top"]["active"], "0000ff");
        let m = &v["members"][0];
        assert_eq!((m["device_id"].as_i64(), m["name"].as_str(), m["room"].as_str()), (Some(40), Some("Pendants"), Some("Kitchen")));
        assert_eq!(m["track_level_tracking"], 4);
        assert_eq!(m["elements"].as_array().unwrap().len(), 2);
        assert_eq!(m["elements"][0]["level"], 40);
        assert_eq!(m["elements"][0]["color_x"], 0.356698);
        assert_eq!(m["elements"][1]["delay"], 2000);
        assert_eq!(m["elements"][1]["color_x"], Value::Null);
    }

    #[test]
    fn value_checks() {
        assert_eq!(bool_text(&json!(true)).unwrap(), "True");
        assert_eq!(bool_text(&json!("false")).unwrap(), "False");
        assert!(int_value(&json!(101), "The level", 0, 100).is_err());
        assert_eq!(int_value(&json!("42"), "The level", 0, 100).unwrap(), 42);
        assert_eq!(hex_color(&json!("#00FF7f")).unwrap(), "00ff7f");
        assert!(hex_color(&json!("blue")).is_err());
        assert!(num_equal("0.356698", "0.3567"));
        assert!(num_equal("True", "true"));
        assert!(!num_equal("40", "41"));
    }
}
