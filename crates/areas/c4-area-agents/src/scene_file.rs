//! Lighting scenes in a file on this computer, and back into this project or another one.
//!
//! A light is known by its name and its room, because the numbers of another project mean something
//! else. What does not match is asked for. A scene is made with the same commands as by hand and read
//! back whole; when one of them does not come out right, the ones made before it are taken away again.
//! The same way brings a light of a scene back that was taken out (`scene_lights_put`).

use crate::scenes::{changed, check_name, colors, load, read_scene_element, request, scene_ids, scene_json, Load};
use crate::state::{driver_base, find_agent, Names};
use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::HashMap;

const WHAT: &str = "Control4 lighting scenes";
/// The values of a step, one group in a command, as Composer sends them. What is not in use (a level that
/// is switched off, a color on a light without one) is refused by the agent, and means nothing.
fn step_values(e: &Value) -> Vec<&'static [&'static str]> {
    let mut v: Vec<&[&str]> = vec![&["delay"], &["color_enabled"], &["level_enabled"]];
    if e["level_enabled"] == true { v.extend([&["level_rate"][..], &["level"], &["level_preset_id"]]) }
    if e["color_enabled"] == true {
        v.extend([&["color_rate"][..], &["color_x", "color_y"], &["color_mode"]]);
        // "No preset" cannot be sent. A color of its own takes the preset away.
        if e["color_preset_id"].as_i64().unwrap_or(0) != 0 { v.push(&["color_preset_id", "color_preset_origin"]) }
    }
    v
}
fn light_values(m: &Value) -> Vec<&'static [&'static str]> {
    let mut v: Vec<&[&str]> = vec![&["track_level"], &["track_level_tracking"], &["ignore_ramp"], &["track_color_tracking"]];
    if m["track_color_tracking"] == 1 { v.push(&["track_color_x", "track_color_y"]) }
    v
}

/// The loads a scene can hold: lights, and from OS 4 on fans.
pub(crate) fn is_load(base: &str, old_os: bool) -> bool { matches!(base, "light" | "light_v2" | "outlet_light") || base == "fan" && !old_os }
struct Here { id: i64, name: String, room: String, kind: String }
impl Here {
    /// A fan stands for a fan and a light for a light: a speed is not a level.
    fn like(&self, m: &Value) -> bool { (self.kind == "fan") == (m["kind"] == "fan") }
}
async fn loads(ctx: &Ctx) -> AreaResult<Vec<Here>> {
    let names = Names::load(ctx).await?;
    let old = crate::extra::os3(ctx);
    Ok(ctx.items().await?.of_type(item_type::PROXY).iter().filter_map(|n| {
        let kind = driver_base(n.driver_file.as_deref().unwrap_or(""));
        is_load(&kind, old).then(|| Here { id: n.id, name: n.name.clone(), room: names.room(n.id).to_string(), kind })
    }).collect())
}
fn key(m: &Value) -> String { format!("{} > {}", m["room"].as_str().unwrap_or(""), m["name"].as_str().unwrap_or("")) }
fn text(v: &Value) -> String { match v { Value::Bool(b) => crate::extra::flag(*b).to_string(), Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() } }

/// `scene_export`: scenes with everything in them, in a file.
pub async fn export(ctx: &Ctx, args: &Args) -> AreaResult {
    let path = std::path::PathBuf::from(args.str("path")?.trim());
    let agent = find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    let all = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    let want = if args.has("scene_ids") { args.list_i64("scene_ids")? } else { all.iter().map(|s| s.0).collect() };
    let items = ctx.items().await?;
    let kind = |id: i64| items.by_id(id).map(|n| driver_base(n.driver_file.as_deref().unwrap_or(""))).unwrap_or_default();
    let by_id = |v: &Value| v.as_i64().and_then(|t| all.iter().find(|s| s.0 == t)).map(|s| s.1.clone());
    let mut scenes = Vec::new();
    for id in &want {
        let mut s = scene_json(&read_scene_element(ctx, agent, *id).await?, &names);
        s["toggle"] = json!(by_id(&s["toggle_id"]));
        for m in s["members"].as_array_mut().into_iter().flatten() {
            let light = m["device_id"].as_i64().unwrap_or(0);
            m["kind"] = json!(kind(light));
            // The number of a preset means something else on another light, its name does not.
            let l = load(ctx, light).await;
            for e in m["elements"].as_array_mut().into_iter().flatten() {
                for (k, list) in [("level_preset", &l.level), ("color_preset", &l.color)] { if let Some(n) = list.iter().find(|n| n["id"] == e[format!("{k}_id")]) { e[k] = n["name"].clone() } }
            }
            for k in ["device_id", "room_id", "known"] { m.as_object_mut().unwrap().remove(k); }
        }
        for k in ["scene_id", "toggle_id", "is_active", "full_on", "full_off", "ramp_capable", "user_defined"] { s.as_object_mut().unwrap().remove(k); }
        scenes.push(s);
    }
    if scenes.is_empty() { return Err(AreaError::conflict("There are no scenes to save.")) }
    let project = items.of_type(item_type::PROJECT).first().map(|p| p.name.clone()).unwrap_or_default();
    let data = serde_json::to_vec_pretty(&json!({ "what": WHAT, "version": 1, "project": project, "scenes": scenes })).unwrap_or_default();
    if path.exists() && !args.bool_or("replace", false)? { return Err(AreaError::conflict(format!("{} is there already. Send replace: true to write over it.", path.display()))) }
    std::fs::write(&path, data).map_err(|e| AreaError::bad_request(format!("The file cannot be written: {e}.")))?;
    Ok(json!({ "path": path.display().to_string(), "scenes": scenes.len() }))
}
fn read(args: &Args) -> AreaResult<Value> {
    let path = args.str("path")?.trim();
    let raw = std::fs::read(path).map_err(|e| AreaError::bad_request(format!("The file cannot be read: {e}.")))?;
    let v: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    if v["what"] != WHAT || !v["scenes"].is_array() { return Err(AreaError::bad_request("There are no lighting scenes in this file. Pick one that was saved here with Save to a File.")) }
    if v["version"].as_i64().unwrap_or(0) > 1 { return Err(AreaError::bad_request("This file comes from a newer version of this program.")) }
    Ok(v)
}
/// The light of the file as this light can be it: a preset that it has too, under that name, or the plain
/// value the preset had. What the color agent of the other project mixed becomes a color of its own.
/// A light that does not dim goes on for every level but 0.
fn fitted(m: &Value, l: &Load) -> Value {
    let mut m = m.clone();
    for e in m["elements"].as_array_mut().into_iter().flatten() {
        for (k, list) in [("level_preset", &l.level), ("color_preset", &l.color)] {
            let id = format!("{k}_id");
            if e[&id].as_i64().unwrap_or(0) == 0 { continue }
            let theirs = k == "color_preset" && e["color_preset_origin"].as_i64().unwrap_or(1) != 1;
            let hit = list.iter().find(|p| !theirs && if e[k].is_string() { p["name"] == e[k] } else { p["id"] == e[&id] });
            match hit {
                None => e[&id] = json!(0),
                // The light's own value counts, not the one of the other house.
                Some(p) => { e[&id] = p["id"].clone(); for v in ["level", "x", "y"] { if !p[v].is_null() { e[if v == "level" { v.to_string() } else { format!("color_{v}") }] = p[v].clone() } } }
            }
        }
        if l.kind == "switch" && e["level"].as_i64().is_some_and(|v| v > 0) { e["level"] = json!(100) }
    }
    if !l.can_flash { m["flash"] = json!(false) }
    m
}
fn same(a: &str, b: &str) -> bool { a.trim().eq_ignore_ascii_case(b.trim()) }
/// The one load with this name in this room.
fn find<'a>(loads: &'a [Here], m: &Value) -> Option<&'a Here> {
    let mut hit = loads.iter().filter(|l| l.like(m) && same(&l.name, m["name"].as_str().unwrap_or("")) && same(&l.room, m["room"].as_str().unwrap_or("")));
    hit.next().filter(|_| hit.next().is_none())
}

/// `scene_file`: what is in a file of scenes, and which light of this project stands for each of its lights.
/// `none` says why nothing here can.
pub async fn look(ctx: &Ctx, args: &Args) -> AreaResult {
    let f = read(args)?;
    let agent = find_agent(ctx, "lighting").await?;
    let have = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    let loads = loads(ctx).await?;
    let mut out: Vec<Value> = Vec::new();
    let scenes: Vec<Value> = f["scenes"].as_array().into_iter().flatten().map(|s| {
        let members = s["members"].as_array().cloned().unwrap_or_default();
        for m in &members {
            let k = key(m);
            if out.iter().any(|o| o["key"] == k) { continue }
            let hit = find(&loads, m);
            // Same name in another room first, then what else is in that room.
            let mut near: Vec<&Here> = loads.iter().filter(|l| l.like(m)).filter(|l| same(&l.name, m["name"].as_str().unwrap_or("")) || same(&l.room, m["room"].as_str().unwrap_or(""))).collect();
            near.sort_by_key(|l| !same(&l.name, m["name"].as_str().unwrap_or("")));
            let what = if m["kind"] == "fan" { "fan" } else { "light" };
            let none = if loads.iter().any(|l| l.like(m)) { String::new() } else if what == "fan" && crate::extra::os3(ctx) { "OS 3 takes no fans in scenes.".into() } else { format!("There is no {what} in this project.") };
            out.push(json!({ "key": k, "room": m["room"], "name": m["name"], "kind": m["kind"], "none": none, "id": hit.map(|h| h.id), "near": near.iter().map(|l| json!({ "id": l.id, "name": l.name, "room": l.room })).collect::<Vec<_>>() }));
        }
        let name = s["name"].as_str().unwrap_or("");
        json!({ "name": name, "lights": members.iter().map(key).collect::<Vec<_>>(), "taken": have.iter().any(|h| same(&h.1, name)) })
    }).collect();
    Ok(json!({ "project": f["project"], "scenes": scenes, "lights": out, "here": loads.iter().map(|l| json!({ "id": l.id, "name": l.name, "room": l.room, "kind": l.kind })).collect::<Vec<_>>() }))
}

/// `scene_import`: make the scenes of a file. `lights` says what stands for a light that does not match,
/// null: leave it out. `names` gives a scene another name.
pub async fn import(ctx: &Ctx, args: &Args) -> AreaResult {
    let f = read(args)?;
    let agent = find_agent(ctx, "lighting").await?;
    let have = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    let here = loads(ctx).await?;
    let only: Option<Vec<&str>> = args.get("scenes").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect());
    let (told, renamed) = (args.get("lights"), args.get("names"));
    let mut plan: Vec<(String, &Value, Vec<(i64, Value)>)> = Vec::new();
    let (mut taken, mut missing): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for s in f["scenes"].as_array().into_iter().flatten() {
        let old = s["name"].as_str().unwrap_or("");
        if only.as_ref().is_some_and(|o| !o.contains(&old)) { continue }
        let name = check_name(renamed.and_then(|r| r[old].as_str()).unwrap_or(old))?.to_string();
        if have.iter().any(|h| same(&h.1, &name)) || plan.iter().any(|p| same(&p.0, &name)) { taken.push(name.clone()) }
        let mut members = Vec::new();
        for m in s["members"].as_array().into_iter().flatten() {
            let k = key(m);
            let id = match told.and_then(|t| t.get(&k)) {
                Some(Value::Null) => continue,
                Some(v) => match v.as_i64().and_then(|i| here.iter().find(|l| l.id == i)) {
                    Some(l) if l.like(m) => l.id,
                    Some(l) => return Err(AreaError::bad_request(format!("{} is a {}, {} is not.", l.name, if l.kind == "fan" { "fan" } else { "light" }, key(m)))),
                    None => return Err(AreaError::not_found(format!("{v} is not a light of this project."))),
                },
                None => match find(&here, m) { Some(l) => l.id, None => { if !missing.contains(&k) { missing.push(k) } continue } },
            };
            if members.iter().any(|(i, _)| *i == id) { return Err(AreaError::bad_request(format!("Two lights of \"{name}\" would be the same light here."))) }
            members.push((id, fitted(m, &*load(ctx, id).await)));
        }
        plan.push((name, s, members));
    }
    if plan.is_empty() { return Err(AreaError::bad_request("Pick at least one scene.")) }
    if !taken.is_empty() { return Err(AreaError::conflict(format!("Already in this project: {}. Give another name.", taken.join(", "))).with_detail(json!({ "taken": taken }))) }
    if !missing.is_empty() { return Err(AreaError::conflict(format!("No light here matches: {}. Say which one it is, or leave it out.", missing.join(", "))).with_detail(json!({ "missing": missing }))) }

    let mut made: HashMap<String, i64> = HashMap::new();
    let done = make(ctx, agent, &Names::load(ctx).await?, &plan, &have, &mut made).await;
    changed(ctx);
    if let Err(e) = done {
        for id in made.values() { let _ = request(ctx, agent, "DELETE_SCENE", &[("SCENE_ID", &id.to_string())]).await; }
        changed(ctx);
        return Err(if made.is_empty() { e } else { AreaError::new(e.status, e.code, format!("{} The new scenes were taken away again.", e.message)).with_detail(e.detail.unwrap_or(Value::Null)) });
    }
    let rows: Vec<Value> = plan.iter().map(|(n, _, m)| json!({ "scene_id": made[n], "name": n, "lights": m.len() })).collect();
    let undo: Vec<Value> = rows.iter().map(|r| json!({ "op": "scene_delete", "args": { "scene_id": r["scene_id"] } })).collect();
    let off: Vec<&str> = plan.iter().filter(|p| p.1["off_toggle"] == true && crate::extra::os3(ctx)).map(|p| p.0.as_str()).collect();
    let note = (!off.is_empty()).then(|| format!("A second press does nothing yet for {}: OS 3 does not turn the lights off by itself. Make a toggle scene.", off.join(", ")));
    Ok(json!({ "scenes": rows, "note": note, "undo": undo }))
}

/// `scene_lights_put`: lights with everything they have in a scene, as `scene` gives them. A light that is
/// not in the scene is added. This is the way back after a light, an action or Flash was changed.
pub async fn put(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("scene_id")?;
    let lights: Vec<(i64, Value)> = args.value("lights")?.as_array().into_iter().flatten().filter_map(|m| Some((m["device_id"].as_i64()?, m.clone()))).collect();
    if lights.is_empty() || lights.iter().any(|l| l.1["elements"].as_array().map_or(true, Vec::is_empty)) { return Err(AreaError::bad_request("lights are those of scene: [{ device_id, elements, .. }].")) }
    let agent = find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    let ids: Vec<i64> = lights.iter().map(|l| l.0).collect();
    let before = read_scene_element(ctx, agent, id).await?;
    let undo = crate::scenes::lights_back(ctx, id, &before, &ids).await?;
    let done = fill(ctx, agent, &names, id, &lights).await;
    changed(ctx);
    done?;
    let got = scene_json(&read_scene_element(ctx, agent, id).await?, &names);
    if let Some(d) = difference(&Value::Null, &lights, &got) { return Err(AreaError::not_confirmed(format!("Not everything is as it was: {d}."))) }
    crate::scenes::unless_same(ctx, id, &before, json!({ "scene_id": id, "lights": lights.len(), "undo": undo })).await
}

/// Brings lights of a scene to these values, and into the scene when they are not there.
async fn fill(ctx: &Ctx, agent: i64, names: &Names, id: i64, lights: &[(i64, Value)]) -> AreaResult<()> {
    let sid = id.to_string();
    let scene = || async { Ok::<Value, AreaError>(scene_json(&read_scene_element(ctx, agent, id).await?, names)) };
    let light = |s: &Value, i: i64| s["members"].as_array().into_iter().flatten().find(|g| g["device_id"] == i).cloned();
    let now = scene().await?;
    let new: String = lights.iter().filter(|(i, _)| light(&now, *i).is_none()).map(|(i, _)| format!("<MEMBER_ID>{i}</MEMBER_ID>")).collect();
    if !new.is_empty() { request(ctx, agent, "ADD_MEMBERS", &[("SCENE_ID", &sid), ("members", &new)]).await?; }
    for (i, m) in lights {
        let mid = i.to_string();
        let there = || async { light(&scene().await?, *i).ok_or_else(|| AreaError::not_confirmed(format!("{} did not come into the scene.", key(m)))) };
        // Flash comes first: it brings two steps of its own along.
        let flash = m["flash"] == true;
        if there().await?["flash"] != flash { request(ctx, agent, "EDIT_MEMBER", &[("SCENE_ID", &sid), ("MEMBER_ID", &mid), ("flash", crate::extra::flag(flash))]).await?; }
        let have = there().await?["elements"].as_array().map_or(0, Vec::len);
        let want = m["elements"].as_array().map_or(1, Vec::len);
        for _ in have..want { request(ctx, agent, "ADD_ELEMENT", &[("SCENE_ID", &sid), ("MEMBER_ID", &mid)]).await?; }
        for n in (want..have).rev() { request(ctx, agent, "DELETE_ELEMENT", &[("SCENE_ID", &sid), ("MEMBER_ID", &mid), ("ELEMENT_ID", &n.to_string())]).await?; }
    }
    // Twice, because one value can change another.
    for _ in 0..2 {
        for (command, params, what) in orders(lights, &scene().await?) {
            let mut p = vec![("SCENE_ID", sid.as_str())];
            p.extend(params.iter().map(|(k, v)| (*k, v.as_str())));
            request(ctx, agent, command, &p).await.map_err(|e| AreaError::new(e.status, e.code.clone(), format!("{what} was refused: {}", e.message)))?;
        }
    }
    Ok(())
}
type Plan<'a> = [(String, &'a Value, Vec<(i64, Value)>)];
async fn make(ctx: &Ctx, agent: i64, names: &Names, plan: &Plan<'_>, have: &[(i64, String)], made: &mut HashMap<String, i64>) -> AreaResult<()> {
    crate::scene_rooms::forget_deleted(ctx).await;
    for (name, s, members) in plan {
        request(ctx, agent, "NEW_SCENE", &[("name", name)]).await?;
        let now = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
        let id = now.iter().find(|(i, n)| n == name && !have.iter().any(|h| h.0 == *i)).map(|n| n.0).ok_or_else(|| AreaError::not_confirmed(format!("The controller did not make \"{name}\".")))?;
        made.insert(name.clone(), id);
        let sid = id.to_string();
        fill(ctx, agent, names, id, members).await?;
        for (k, w) in [("hold_rate_up", "HOLD_RATE_UP"), ("hold_rate_down", "HOLD_RATE_DOWN"), ("track_mode", "TRACK_MODE")] { if !s[k].is_null() { request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &sid), (w, &text(&s[k]))]).await?; } }
        for (hex, w, button) in colors(&s["colors"]) { request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &sid), (w, hex), ("BUTTON_ID", button)]).await?; }
        if s["lock_loads"] == true && !crate::extra::os3(ctx) { request(ctx, agent, "LOCK_SCENE_LOADS", &[("SCENE_ID", &sid), ("lock_loads", "True")]).await?; }
    }
    // The scene a second press goes to can be one that was made after it.
    for (name, s, _) in plan {
        let sid = made[name].to_string();
        // OS 3 does not have it: `import` says so.
        if s["off_toggle"] == true && !crate::extra::os3(ctx) { request(ctx, agent, "CREATE_OFF_TOGGLE_SCENE", &[("SCENE_ID", &sid)]).await?; }
        let Some(t) = s["toggle"].as_str() else { continue };
        let new = plan.iter().find(|p| p.1["name"] == t).and_then(|p| made.get(&p.0)).copied();
        if let Some(to) = new.or_else(|| have.iter().find(|h| same(&h.1, t)).map(|h| h.0)) { request(ctx, agent, "EDIT_SCENE", &[("SCENE_ID", &sid), ("TOGGLE_ID", &to.to_string())]).await?; }
    }
    for (name, s, members) in plan {
        let got = scene_json(&read_scene_element(ctx, agent, made[name]).await?, names);
        if let Some(d) = difference(s, members, &got) { return Err(AreaError::not_confirmed(format!("\"{name}\" did not come out like in the file: {d}.")).with_detail(got)) }
    }
    Ok(())
}
/// One scene as `scene` gave it, made again under this name. `toggle` is the name of its toggle scene. Answers the number
/// the controller gave it. When something did not come out right the scene stays, and the error says what.
pub(crate) async fn again(ctx: &Ctx, name: &str, s: &Value) -> AreaResult<i64> {
    let agent = find_agent(ctx, "lighting").await?;
    let have = scene_ids(&request(ctx, agent, "GET_SCENE_LIST", &[]).await?);
    if have.iter().any(|h| same(&h.1, name)) { return Err(AreaError::conflict(format!("There is already a lighting scene called \"{name}\"."))) }
    let lights = s["members"].as_array().into_iter().flatten().filter_map(|m| Some((m["device_id"].as_i64()?, m.clone()))).collect();
    let mut made = HashMap::new();
    let done = make(ctx, agent, &Names::load(ctx).await?, &[(name.to_string(), s, lights)], &have, &mut made).await;
    changed(ctx);
    done?;
    let id = made[name];
    let now = scene_json(&read_scene_element(ctx, agent, id).await?, &Names::load(ctx).await?);
    if !s["user_defined"].is_null() && now["user_defined"] != s["user_defined"] { crate::scenes::set(ctx, &Args::new(json!({ "scene_id": id, "field": "user_defined", "value": s["user_defined"] }))).await?; }
    // What the controller has to have, or it says so.
    let now = scene_json(&read_scene_element(ctx, agent, id).await?, &Names::load(ctx).await?);
    let differs: Vec<&str> = [("the colors of its buttons", "colors"), ("the lock on its lights", "lock_loads")].into_iter().filter(|(_, k)| !s[*k].is_null() && s[*k] != now[*k]).map(|x| x.0).collect();
    if !differs.is_empty() { return Err(AreaError::not_confirmed(format!("{}.", differs.join(", ")))) }
    Ok(id)
}
/// What still has to be sent for the lights to be what the file says: command, values, and what to call it.
fn orders(members: &[(i64, Value)], got: &Value) -> Vec<(&'static str, Vec<(&'static str, String)>, String)> {
    let mut out = Vec::new();
    for (id, m) in members {
        let Some(g) = got["members"].as_array().into_iter().flatten().find(|g| g["device_id"] == *id) else { continue };
        let mut one = |command, step: Option<usize>, groups: Vec<&'static [&'static str]>, want: &Value, now: &Value| {
            let own_color = want["color_preset_id"] == 0 && now["color_preset_id"] != 0;
            for group in groups.into_iter().filter(|group| !group.iter().all(|k| is(&want[*k], &now[*k])) || own_color && group[0] == "color_x") {
                let mut p = vec![("MEMBER_ID", id.to_string())];
                p.extend(step.map(|n| ("ELEMENT_ID", n.to_string())));
                p.extend(group.iter().map(|k| (*k, text(&want[*k]))));
                out.push((command, p, format!("{} of {}", group[0].replace('_', " "), key(m))));
            }
        };
        for (n, e) in m["elements"].as_array().into_iter().flatten().enumerate() { one("EDIT_ELEMENT", Some(n), step_values(e), e, &g["elements"][n]) }
        one("EDIT_MEMBER", None, light_values(m), m, g);
    }
    out
}
/// What the file does not say is right either way.
fn is(want: &Value, got: &Value) -> bool { want.is_null() || match (want.as_f64(), got.as_f64()) { (Some(x), Some(y)) => (x - y).abs() < 0.001, _ => text(want).eq_ignore_ascii_case(&text(got)) } }
/// The first thing that is not as in the file, in words.
fn difference(s: &Value, members: &[(i64, Value)], got: &Value) -> Option<String> {
    for k in ["hold_rate_up", "hold_rate_down", "track_mode"] { if !is(&s[k], &got[k]) { return Some(format!("{k} is {}", got[k])) } }
    for (id, m) in members {
        let Some(g) = got["members"].as_array().into_iter().flatten().find(|g| g["device_id"] == *id) else { return Some(format!("{} is missing", key(m))) };
        if let Some(k) = light_values(m).into_iter().flatten().chain(&["flash"]).find(|k| !is(&m[**k], &g[**k])) { return Some(format!("{k} of {} is {}", key(m), g[*k])) }
        let (a, b) = (m["elements"].as_array().cloned().unwrap_or_default(), g["elements"].as_array().cloned().unwrap_or_default());
        if a.len() != b.len() { return Some(format!("{} has {} steps", key(m), b.len())) }
        // Lights that fade level and color together keep the rate of the level for both.
        for (a, b) in a.iter().zip(&b) { if let Some(k) = step_values(a).into_iter().flatten().filter(|k| **k != "color_rate").find(|k| !is(&a[**k], &b[**k])) { return Some(format!("{k} of {} is {}", key(m), b[*k])) } }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(id: i64, room: &str, name: &str) -> Here { Here { id, name: name.into(), room: room.into(), kind: "light_v2".into() } }
    #[test]
    fn lights_match_by_name_and_room() {
        let l = [here(1, "Kitchen", "Cans"), here(2, "Den", "Cans"), here(3, "Den", "Lamp"), here(4, "Den", "lamp ")];
        let at = |r: &str, n: &str| find(&l, &json!({ "room": r, "name": n })).map(|l| l.id);
        assert_eq!((at("den", "cans "), at("Hall", "Cans"), at("Den", "Lamp")), (Some(2), None, None), "two with one name are asked for");
        assert!(find(&l, &json!({ "room": "Den", "name": "Cans", "kind": "fan" })).is_none(), "a light is no fan");
    }
    #[test]
    fn fans_need_os_4() {
        assert!(is_load("fan", false) && !is_load("fan", true) && is_load("light", true) && !is_load("keypad_proxy", false) && !is_load("light_color", false));
    }
    #[test]
    fn differences_are_named() {
        let m = json!({ "room": "Den", "name": "Lamp", "track_level": 100, "elements": [{ "level_enabled": true, "color_enabled": false, "level": 40, "color_x": 0.3127 }] });
        let s = json!({ "track_mode": 1 });
        let got = |level: i64| json!({ "track_mode": 1, "members": [{ "device_id": 7, "track_level": 100, "elements": [{ "level_enabled": true, "color_enabled": false, "level": level, "color_x": 0.7 }] }] });
        assert_eq!(difference(&s, &[(7, m.clone())], &got(40)), None);
        assert_eq!(difference(&s, &[(7, m.clone())], &got(41)).unwrap(), "level of Den > Lamp is 41");
        assert_eq!(difference(&s, &[(8, m)], &got(40)).unwrap(), "Den > Lamp is missing");
    }
    #[test]
    fn a_preset_goes_by_its_name() {
        let m = json!({ "elements": [{ "level": 15, "level_preset_id": 1000, "level_preset": "Movie", "color_x": 0.3, "color_y": 0.3, "color_preset_id": 7, "color_preset_origin": 2 }, { "level": 100, "level_preset_id": 1, "color_preset_id": 0 }] });
        let level = [json!({ "id": 1, "name": "On", "level": 80 }), json!({ "id": 1004, "name": "Movie", "level": 20 })];
        let l = |level: &[Value], color: &[Value], kind| Load { level: level.to_vec(), color: color.to_vec(), kind, ..Load::default() };
        let f = fitted(&m, &l(&level, &[json!({ "id": 7, "origin": 1, "name": "x", "x": 0.5, "y": 0.5 })], "dimmer"));
        let e = |n: usize, k: &str| f["elements"][n][k].clone();
        assert_eq!((e(0, "level_preset_id"), e(0, "level"), e(0, "color_preset_id"), e(0, "color_x"), e(1, "level")), (json!(1004), json!(20), json!(0), json!(0.3), json!(80)));
        assert_eq!(fitted(&m, &l(&level[..1], &[], "dimmer"))["elements"][0]["level_preset_id"], 0, "its level stays 15");
        assert_eq!(fitted(&m, &l(&[], &[], "switch"))["elements"][0]["level"], 100, "a light that does not dim is on");
    }
}
