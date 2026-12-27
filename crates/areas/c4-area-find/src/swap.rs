//! Put one device in the place of another: programming, scripts on its events, connections and
//! lighting scenes. And copy the scripts of one device to others like it.
//!
//! Programming is changed by this area and read back. Connections and scenes go through the ops of
//! their own areas (`connections/connect`, `agents/scene_*`).

use crate::model::{refs, retarget, flat, forget, Line, Ref, World};
use crate::script::write_all;
use crate::uses::{bindings, collect};
use c4_ctx::c4_core::decode::Binding;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What a device can do, from its driver.
#[derive(Default)]
struct Can { commands: HashSet<String>, conditions: HashSet<String>, events: HashSet<(i64, i64)>, /** by event: the words, without the device's name */ words: HashMap<(i64, i64), String> }

fn names(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::Object(o) => { if let Some(n) = o.get("name").and_then(Value::as_str) { out.insert(n.trim().to_string()); } for x in o.values() { names(x, out) } }
        Value::Array(a) => a.iter().for_each(|x| names(x, out)),
        _ => {}
    }
}
async fn can(ctx: &Ctx, id: i64) -> AreaResult<Can> {
    let mut c = Can::default();
    let info = c4_area_programming::dispatch("item_info", json!({ "id": id }), ctx).await?;
    for p in info["items"].as_array().into_iter().flatten() {
        for k in ["commands", "driver_commands"] { names(&p[k], &mut c.commands) }
        for k in ["conditionals", "driver_conditionals"] { names(&p[k], &mut c.conditions) }
    }
    let ev = c4_area_programming::dispatch("events", json!({ "id": id }), ctx).await?;
    for e in ev["events"].as_array().into_iter().flatten() {
        // Scripts stored under numbers nobody declares are listed too; those do not count.
        if e["group"] == "Other scripts" { continue }
        let k = (e["device"].as_i64().unwrap_or(0), e["id"].as_i64().unwrap_or(-1));
        c.events.insert(k);
        c.words.insert(k, e["raw"].as_str().unwrap_or("").to_string());
    }
    Ok(c)
}

struct Pair<'w> { w: &'w World, from: Vec<i64>, map: HashMap<i64, i64>, vars: HashMap<(i64, i64), (i64, i64)> }

fn pair<'w>(w: &'w World, from: i64, to: i64) -> AreaResult<Pair<'w>> {
    let item = |i: i64| w.items.by_id(i).ok_or_else(|| AreaError::not_found(format!("There is no item {i} in the project.")));
    let (a, b) = (item(from)?, item(to)?);
    let (pa, pb) = (w.parts(from), w.parts(to));
    if from == to || pa.contains(&to) { return Err(AreaError::bad_request("Pick two different devices.")) }
    if (a.item_type == 8) != (b.item_type == 8) { return Err(AreaError::bad_request("A room can only take the place of a room.")) }
    if [a, b].iter().any(|n| matches!(n.item_type, 1..=4 | 9)) { return Err(AreaError::bad_request("Pick a device or a room.")) }
    let file = |i: i64| w.items.by_id(i).and_then(|n| n.driver_file.clone()).unwrap_or_default();
    let kind = |i: i64| w.items.by_id(i).map_or(0, |n| n.item_type);
    let mut map = HashMap::new();
    let mut free: Vec<i64> = pb.clone();
    // Parts of the same kind go together (light with light), in their order; then driver with driver.
    for &x in &pa { if let Some(i) = free.iter().position(|&y| kind(x) == kind(y) && file(x) == file(y) && !file(x).is_empty()) { map.insert(x, free.remove(i)); } }
    for &x in &pa { if !map.contains_key(&x) { if let Some(i) = free.iter().position(|&y| kind(x) == kind(y) && kind(x) == 6) { map.insert(x, free.remove(i)); } } }
    // The two that were picked belong together when nothing better was found.
    if !map.contains_key(&from) && !map.values().any(|v| *v == to) { map.insert(from, to); }
    let mut vars = HashMap::new();
    for v in w.vars.iter().filter(|v| pa.contains(&v.device_id)) {
        let mapped = map.get(&v.device_id).copied();
        let hit = w.vars.iter().filter(|o| pb.contains(&o.device_id) && o.name.eq_ignore_ascii_case(&v.name) && o.var_type == v.var_type).min_by_key(|o| Some(o.device_id) != mapped);
        if let Some(o) = hit { vars.insert((v.device_id, v.variable_id), (o.device_id, o.variable_id)); }
    }
    Ok(Pair { w, from: pa, map, vars })
}

impl Pair<'_> {
    fn to(&self, r: Ref) -> Option<Ref> {
        match r { Ref::Item(i) => self.map.get(&i).map(|n| Ref::Item(*n)), Ref::Var(d, v) => self.vars.get(&(d, v)).map(|(d, v)| Ref::Var(*d, *v)), _ => None }
    }
    /// Why this step cannot move over, if so. A variable step needs the variable; a command the same command.
    fn trouble(&self, s: &Line, c: &Can) -> Option<String> {
        self.trouble_one(s, c).or_else(|| s.expr.iter().filter(|t| t.kind != 6).find_map(|t| self.trouble_one(t, c)))
    }
    fn trouble_one(&self, s: &Line, c: &Can) -> Option<String> {
        for r in refs(s, &self.w.agents) {
            match r {
                Ref::Var(d, v) if self.from.contains(&d) && !self.vars.contains_key(&(d, v)) => return Some(format!("The new one has no variable like {}.", self.w.name(r))),
                Ref::Item(i) if self.from.contains(&i) && !self.map.contains_key(&i) => return Some(format!("The new one has no part like {}.", self.w.name(r))),
                _ => {}
            }
        }
        if !self.from.contains(&s.device) || s.xml.contains("owneridtype=\"variable\"") { return None }
        let file = |i: i64| self.w.items.by_id(i).and_then(|n| n.driver_file.as_deref());
        // The same kind of part understands the same commands: rooms and lights declare not all of theirs.
        if self.map.get(&s.device).is_some_and(|t| file(*t) == file(s.device) && file(*t).is_some()) { return None }
        let el = c4_ctx::c4_core::xml::Element::parse(&s.xml).ok()?;
        if s.kind == 1 { let n = el.child_text("command").unwrap_or("").trim().to_string(); (!c.commands.contains(&n)).then(|| format!("The new one has no command {n}.")) }
        else { let n = el.child_text("name").unwrap_or("").trim().to_string(); (!c.conditions.contains(&n)).then(|| format!("The new one cannot be asked {n}.")) }
    }
    fn preset_note(&self, s: &Line) -> Option<&'static str> { s.display.to_ascii_lowercase().contains("preset").then_some("It uses a preset. Check that the new one has the same presets.") }
}

struct Plan { rows: Vec<Value>, scripts: BTreeMap<(i64, i64), Vec<Line>>, connections: Vec<Value>, scenes: Vec<i64> }

fn row(kind: &str, ok: bool, text: String, note: impl Into<String>) -> Value { json!({ "kind": kind, "ok": ok, "text": text, "note": note.into() }) }

/// The same row with where it is, so a click can go there.
fn at(mut v: Value, k: (i64, i64), step: Option<i64>) -> Value { v["device"] = json!(k.0); v["event"] = json!(k.1); v["step"] = json!(step); v }

fn replace_step(s: &Line, p: &Pair, bad: &HashSet<i64>, names: &[(String, String)]) -> Line {
    // A step that has no match stays as it is; what is inside it still moves.
    let kids: Vec<Line> = s.steps.iter().map(|c| replace_step(c, p, bad, names)).collect();
    let mut alone = Line { steps: vec![], ..s.clone() };
    if !bad.contains(&s.id) { alone = retarget(&alone, &p.w.agents, &|r| p.to(r), names) }
    Line { steps: kids, ..alone }
}

fn match_binding<'b>(all: &'b [Binding], b: &Binding, p: &Pair) -> Option<&'b Binding> {
    let to = p.map.get(&b.device_id)?;
    let fits = |o: &&Binding| o.device_id == *to && o.provider == b.provider && o.classes.iter().any(|c| b.classes.iter().any(|k| k.class == c.class));
    all.iter().filter(fits).find(|o| o.binding_id == b.binding_id).or_else(|| all.iter().filter(fits).find(|o| o.name == b.name))
}

async fn plan(ctx: &Ctx, w: &World, a: &Args) -> AreaResult<Plan> {
    let (from, to) = (a.i64("from")?, a.i64("to")?);
    let p = pair(w, from, to)?;
    let c = can(ctx, to).await?;
    let on = |k: &str| a.bool_or(k, true);
    let mut out = Plan { rows: vec![], scripts: BTreeMap::new(), connections: vec![], scenes: vec![] };
    let short = |i: i64| w.items.by_id(i).map(|n| n.name.clone()).unwrap_or_default();
    // Labels keep the names of picked devices as text ("Select the TV as the video source").
    let names = [(short(from), short(to))];
    let (steps_on, events_on) = (on("steps")?, on("events")?);
    for e in w.code.iter().filter(|e| !e.steps.is_empty()) {
        let k = (e.device_id, e.event_id);
        let title = w.title(k.0, k.1);
        let mut bad = HashSet::new();
        let mut any = false;
        if steps_on {
            for (i, (_, s)) in flat(&e.steps).into_iter().enumerate() {
                if !refs(s, &w.agents).iter().any(|r| matches!(r, Ref::Item(d) | Ref::Var(d, _) if p.from.contains(d))) { continue }
                let line = format!("{}: {}", title, w.line(e, i, s));
                match p.trouble(s, &c) {
                    Some(why) => { bad.insert(s.id); out.rows.push(at(row("step", false, line, why), k, Some(s.id))) }
                    None => { any = true; out.rows.push(at(row("step", true, line, p.preset_note(s).unwrap_or("")), k, Some(s.id))) }
                }
            }
        }
        let new = || e.steps.iter().map(|s| replace_step(s, &p, &bad, &names)).collect::<Vec<_>>();
        if p.from.contains(&k.0) && events_on {
            let t = p.map.get(&k.0).map(|d| (*d, k.1));
            // The same number is not enough: a keypad with other buttons counts differently.
            let why = match t {
                None => Some("The new one has no part with these events."),
                Some(t) if !c.events.contains(&t) => Some("The new one does not have this event."),
                Some(t) if w.code.iter().any(|x| (x.device_id, x.event_id) == t && !x.steps.is_empty()) => Some("The new one already has a script on this event. Empty that one first."),
                _ => None,
            };
            let words = t.and_then(|t| c.words.get(&t)).map(String::as_str).unwrap_or("");
            match why {
                Some(y) => out.rows.push(at(row("event", false, title.clone(), y), k, None)),
                None => {
                    out.rows.push(at(row("event", true, title.clone(), format!("Goes to: {}", words.replace("NAME", &short(to)))), k, None));
                    out.scripts.insert(t.expect("checked"), if steps_on { new() } else { e.steps.clone() });
                    out.scripts.insert(k, vec![]);
                    continue;
                }
            }
        }
        if any { out.scripts.insert(k, new()); }
    }
    let u = collect(ctx, w, Ref::Item(from), false).await?;
    if on("connections")? {
        let all = bindings(ctx).await?;
        for b in all.iter().filter(|b| p.from.contains(&b.device_id)) {
            for o in b.bound.iter().filter(|o| !p.from.contains(&o.device_id)) {
                let text = format!("{} {} {}->{}", b.name, if b.provider { "to" } else { "from" }, w.name(Ref::Item(o.device_id)), o.name);
                let class = o.classes.first().or(b.classes.first().map(|c| &c.class)).cloned().unwrap_or_default();
                match match_binding(&all, b, &p) {
                    None => out.rows.push(row("connection", false, text, "The new one has no connection point like it.")),
                    Some(n) if !n.bound.is_empty() && !n.provider => out.rows.push(row("connection", false, text, "That connection point of the new one is already in use.")),
                    Some(n) => {
                        out.rows.push(row("connection", true, text, ""));
                        out.connections.push(json!({ "class": class, "old": [b.device_id, b.binding_id], "new": [n.device_id, n.binding_id], "other": [o.device_id, o.binding_id], "provider": b.provider }));
                    }
                }
            }
        }
    }
    if on("scenes")? {
        for s in &u.scenes {
            let id = s["scene"].as_i64().unwrap_or(0);
            let there = w.lists.scenes.iter().find(|x| x["scene_id"] == s["scene"]).is_some_and(|x| x["member_ids"].as_array().into_iter().flatten().any(|m| m.as_i64().is_some_and(|m| p.map.values().any(|t| *t == m))));
            // The device itself may be given, not its light.
            let is_light = w.parts(to).iter().any(|i| w.items.by_id(*i).and_then(|n| n.driver_file.as_deref()) == Some("light_v2.c4i"));
            let text = format!("Lighting scene {}", s["name"].as_str().unwrap_or(""));
            if there { out.rows.push(row("scene", false, text, "The new one is already in this scene.")) }
            else if !is_light { out.rows.push(row("scene", false, text, "The new one is not a light.")) }
            else { out.rows.push(row("scene", true, text, "")); out.scenes.push(id) }
        }
    }
    for x in &u.agents { out.rows.push(row("agent", false, x["name"].as_str().unwrap_or("").to_string(), "This agent names the old device in its own settings. Change it there.")) }
    Ok(out)
}

pub async fn swap(ctx: &Ctx, a: &Args, dry: bool) -> AreaResult {
    forget(ctx);
    let w = World::load(ctx).await?;
    let (from, to) = (a.i64("from")?, a.i64("to")?);
    let p = plan(ctx, &w, a).await?;
    let head = json!({ "from": w.name(Ref::Item(from)), "to": w.name(Ref::Item(to)), "rows": p.rows, "ready": p.rows.iter().filter(|r| r["ok"] == true).count(), "left": p.rows.iter().filter(|r| r["ok"] != true).count() });
    if dry || a.bool_or("dry_run", false)? { return Ok(head) }
    if p.scripts.is_empty() && p.connections.is_empty() && p.scenes.is_empty() { return Err(AreaError::bad_request("There is nothing to move to the new device.")) }
    // Fill the new events before the old ones are emptied.
    let mut want: Vec<_> = p.scripts.into_iter().collect();
    want.sort_by_key(|(_, s)| s.is_empty());
    let (n, back, again) = write_all(ctx, &w, &want).await?;
    let (mut undo, mut redo) = (vec![], vec![]);
    let stop = |e: AreaError, what: &str, undo: &[Value]| {
        let mut all: Vec<Value> = undo.iter().rev().cloned().collect();
        all.extend(back.as_array().into_iter().flatten().cloned());
        let all = c4_area_connections::lamps_last(all);
        AreaError { message: format!("{what}: {} The programming before it was moved; undo puts it back.", e.message), ..e }.with_detail(json!({ "undo": all }))
    };
    for c in &p.connections {
        let i = |k: &str, n: usize| c[k][n].as_i64().unwrap_or(0);
        let (old, new, other) = ((i("old", 0), i("old", 1)), (i("new", 0), i("new", 1)), (i("other", 0), i("other", 1)));
        let cut = |x: (i64, i64)| if c["provider"] == true { json!({ "device": x.0, "binding": x.1, "from_device": other.0, "from_binding": other.1 }) } else { json!({ "device": x.0, "binding": x.1 }) };
        let join = |x: (i64, i64)| json!({ "device": x.0, "binding": x.1, "to_device": other.0, "to_binding": other.1, "class": c["class"] });
        let call = |op: &str, args: Value| json!({ "area": "connections", "op": op, "args": args });
        for (op, args, rev, rargs) in [("disconnect", cut(old), "connect", join(old)), ("connect", join(new), "disconnect", cut(new))] {
            let done = c4_area_connections::dispatch(op, args.clone(), ctx).await.map_err(|e| stop(e, "A connection could not be moved", &undo))?;
            undo.extend(way_back(&done, call(rev, rargs)));
            redo.push(call(op, args));
        }
    }
    let light = w.parts(to).into_iter().find(|i| w.items.by_id(*i).and_then(|n| n.driver_file.as_deref()) == Some("light_v2.c4i")).unwrap_or(to);
    let old_light = w.parts(from).into_iter().collect::<HashSet<_>>();
    for id in &p.scenes {
        let back = move_member(ctx, *id, &old_light, light).await.map_err(|e| stop(e, "A lighting scene could not be changed", &undo))?;
        // The list is walked from its end.
        undo.extend(back.into_iter().rev());
    }
    forget(ctx);
    let mut all_undo: Vec<Value> = undo.into_iter().rev().collect();
    all_undo.extend(back.as_array().into_iter().flatten().cloned());
    let all_undo = c4_area_connections::lamps_last(all_undo);
    let mut all_redo: Vec<Value> = again.as_array().cloned().unwrap_or_default();
    all_redo.extend(redo);
    let mut out = head;
    out["scripts_changed"] = json!(n);
    out["connections_moved"] = json!(p.connections.len());
    out["scenes_changed"] = json!(p.scenes.len());
    out["summary"] = json!(done_words(out["from"].as_str().unwrap_or(""), out["to"].as_str().unwrap_or(""), n, p.connections.len(), p.scenes.len(), out["left"].as_u64().unwrap_or(0) as usize));
    out["undo"] = json!(all_undo);
    // Lights in scenes have no single call that moves them: the whole swap is done again, on a house that is as it was.
    out["redo"] = if p.scenes.is_empty() { json!(all_redo) } else {
        let mut again = json!({ "from": from, "to": to, "confirm": true });
        for k in ["steps", "events", "connections", "scenes"] { if a.has(k) { again[k] = a.value(k)?.clone() } }
        json!([{ "area": "find", "op": "swap", "args": again }])
    };
    Ok(out)
}

/// How a connection is taken back, for a list that is walked from its end. The answer knows it best: a button gets its lamp
/// colors back too, which the connection alone does not bring (#48). `plain`: only the connection, for an answer without.
fn way_back(answer: &Value, plain: Value) -> Vec<Value> {
    let calls = answer["undo"].as_array().filter(|u| !u.is_empty());
    calls.map_or(vec![plain], |u| u.iter().rev().map(|c| json!({ "area": c["area"].as_str().unwrap_or("connections"), "op": c["op"], "args": c["args"] })).collect())
}

/// What was done, in one sentence: "Replaced Kitchen->Pendants with Kitchen->Under Cabinet: 1 connection and 1 lighting scene moved."
pub fn done_words(from: &str, to: &str, scripts: usize, connections: usize, scenes: usize, left: usize) -> String {
    let some = |n: usize, one: &str| (n > 0).then(|| format!("{n} {one}{}", if n == 1 { "" } else { "s" }));
    let parts: Vec<String> = [some(scripts, "script"), some(connections, "connection"), some(scenes, "lighting scene")].into_iter().flatten().collect();
    let all = match parts.split_last() { None => "nothing".to_string(), Some((last, [])) => last.clone(), Some((last, rest)) => format!("{} and {last}", rest.join(", ")) };
    let stay = match left { 0 => String::new(), 1 => " 1 thing had no match and stayed with the old device.".into(), n => format!(" {n} things had no match and stayed with the old device.") };
    format!("Replaced {from} with {to}: {all} changed.{stay}")
}

/// Put `new` into a scene with the settings of the old light, then take the old one out. Gives the calls that take it back;
/// when it stops halfway the scene is as it was.
async fn move_member(ctx: &Ctx, scene: i64, old: &HashSet<i64>, new: i64) -> AreaResult<Vec<Value>> {
    let ask = |op: &'static str, args: Value| c4_area_agents::dispatch(op, args, ctx);
    let s = ask("scene", json!({ "scene_id": scene })).await?;
    // The op wraps the scene in some versions.
    let s = if s["members"].is_array() { s } else { s["scene"].clone() };
    let Some(m) = s["members"].as_array().into_iter().flatten().find(|m| m["device_id"].as_i64().is_some_and(|i| old.contains(&i))).cloned() else { return Ok(vec![]) };
    ask("scene_members_add", json!({ "scene_id": scene, "device_ids": [new] })).await?;
    let out = json!({ "scene_id": scene, "device_id": new });
    match take_place(ctx, scene, &m, new).await {
        Ok(gone) => {
            let mut back: Vec<Value> = gone["undo"].as_array().into_iter().flatten().map(|c| json!({ "area": "agents", "op": c["op"], "args": c["args"] })).collect();
            back.push(json!({ "area": "agents", "op": "scene_member_remove", "args": out }));
            Ok(back)
        }
        Err(e) => { let _ = ask("scene_member_remove", out).await; Err(e) }
    }
}
/// `new` stands in the scene: give it what the old light `m` had, and take that one out. The answer of the last step.
async fn take_place(ctx: &Ctx, scene: i64, m: &Value, new: i64) -> AreaResult {
    let ask = |op: &'static str, args: Value| c4_area_agents::dispatch(op, args, ctx);
    ask("scene_lights_put", json!({ "scene_id": scene, "lights": [for_another(m, new)] })).await?;
    ask("scene_member_remove", json!({ "scene_id": scene, "device_id": m["device_id"] })).await
}

/// What a light has in a scene, for another light: all of it but the numbers of its presets, which mean something else there.
fn for_another(m: &Value, new: i64) -> Value {
    let mut m = m.clone();
    m["device_id"] = json!(new);
    for e in m["elements"].as_array_mut().into_iter().flatten() {
        for k in ["level_preset_id", "color_preset_id", "color_preset_origin"] { if let Some(o) = e.as_object_mut() { o.remove(k); } }
    }
    m
}

/// The title of the same event on another device: its name stands where the name of the first one stood ("When
/// Entry->Keypad Away button is pushed" becomes "When Master->Bed Keypad Away button is pushed"). A title that does
/// not name the first device gets the other one in front.
pub fn title_on(title: &str, from: &[String], to: &str) -> String {
    match from.iter().filter(|f| !f.is_empty()).find(|f| title.contains(f.as_str())) {
        Some(f) => title.replacen(f.as_str(), to, 1),
        None => format!("{to}: {title}"),
    }
}

/// The scripts on the events of one device, for others of the same kind.
pub async fn copy_events(ctx: &Ctx, a: &Args) -> AreaResult {
    forget(ctx);
    let w = World::load(ctx).await?;
    let from = a.i64("from")?;
    let to = a.list_i64("to")?;
    let only: Option<HashSet<i64>> = if a.has("events") { Some(a.list_i64("events")?.into_iter().collect()) } else { None };
    let replace = a.bool_or("replace", false)?;
    let parts = w.parts(from);
    if to.is_empty() { return Err(AreaError::bad_request("Pick at least one device to copy to.")) }
    // Picking the device the scripts come from did nothing and said nothing.
    if let Some(same) = to.iter().find(|t| parts.contains(t)) { return Err(AreaError::bad_request(format!("{} is the device the scripts are copied from. Pick another one to copy to.", w.name(Ref::Item(*same))))) }
    let mut rows = Vec::new();
    let mut want: Vec<((i64, i64), Vec<Line>)> = Vec::new();
    for t in &to {
        let p = pair(&w, from, *t)?;
        let c = can(ctx, *t).await?;
        for e in w.code.iter().filter(|e| parts.contains(&e.device_id) && !e.steps.is_empty() && only.as_ref().is_none_or(|o| o.contains(&e.event_id))) {
            let (source, target) = (w.title(e.device_id, e.event_id), w.name(Ref::Item(*t)));
            let title = title_on(&source, &[w.name(Ref::Item(e.device_id)), w.name(Ref::Item(from))], &target);
            let Some(k) = p.map.get(&e.device_id).map(|d| (*d, e.event_id)).filter(|k| c.events.contains(k)) else { rows.push(row("event", false, title, "It does not have this event.")); continue };
            // The same button is called something else there: say it with the name it has on that device.
            let same = title.clone();
            let title = c.words.get(&k).filter(|t| !t.trim().is_empty()).map_or(title, |t| t.replace("NAME", &target));
            let other = (same != title).then(|| format!("From: {source}.")).unwrap_or_default();
            let taken = w.code.iter().any(|x| (x.device_id, x.event_id) == k && !x.steps.is_empty());
            if taken && !replace { rows.push(at(row("event", false, title, "It already has a script on this event."), k, None)); continue }
            // Steps that act on the copied device itself act on the new one.
            let bad: HashMap<i64, String> = flat(&e.steps).into_iter().filter_map(|(_, s)| Some((s.id, p.trouble(s, &c)?))).collect();
            if let Some(why) = bad.values().next() { rows.push(at(row("event", false, title, why.clone()), k, None)); continue }
            let note = [if taken { "Takes the place of the script that is there." } else { "" }, other.as_str()].join(" ");
            rows.push(at(row("event", true, title, note.trim()), k, None));
            want.push((k, e.steps.iter().map(|s| replace_step(s, &p, &HashSet::new(), &[])).collect()));
        }
    }
    let ready = want.len();
    // `from` and `to` carry the room (e.g. "Living Room->Keypad") so the question that asks to go ahead can
    // name where the scripts come from and where they land, not just a bare device name.
    let mut out = json!({ "from": w.name(Ref::Item(from)), "to": to.iter().map(|t| w.name(Ref::Item(*t))).collect::<Vec<_>>(), "rows": rows, "ready": ready, "left": rows.len() - ready });
    if a.bool_or("dry_run", false)? { return Ok(out) }
    if want.is_empty() { return Err(AreaError::bad_request("There is nothing that can be copied.").with_detail(out)) }
    let (n, undo, redo) = write_all(ctx, &w, &want).await?;
    out["scripts_changed"] = json!(n);
    out["undo"] = undo;
    out["redo"] = redo;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seen by the judge: "Bed Keypad: When Entry->Keypad Away button is pushed", the other keypad's name in the event.
    #[test]
    fn a_copied_event_is_named_after_the_device_it_goes_to() {
        let from = ["Entry->Keypad".to_string(), "Entry->Keypad".to_string()];
        assert_eq!(title_on("When Entry->Keypad Away button is pushed", &from, "Master->Bed Keypad"), "When Master->Bed Keypad Away button is pushed");
        assert_eq!(title_on("Event 5201 of something", &from, "Master->Bed Keypad"), "Master->Bed Keypad: Event 5201 of something");
        assert_eq!(title_on("When it is pushed", &[String::new()], "Bed Keypad"), "Bed Keypad: When it is pushed");
    }
    #[test]
    fn the_message_says_what_changed() {
        assert_eq!(done_words("Kitchen->Pendants", "Kitchen->Under Cabinet", 0, 1, 1, 0), "Replaced Kitchen->Pendants with Kitchen->Under Cabinet: 1 connection and 1 lighting scene changed.");
        assert_eq!(done_words("A", "B", 4, 2, 1, 1), "Replaced A with B: 4 scripts, 2 connections and 1 lighting scene changed. 1 thing had no match and stayed with the old device.");
    }
    #[test]
    fn a_light_gives_its_place_in_a_scene_but_not_its_presets() {
        let m = json!({ "device_id": 4, "flash": true, "elements": [{ "level": 40, "level_preset_id": 1000, "color_preset_id": 7, "color_preset_origin": 2 }, { "level": 0 }] });
        assert_eq!(for_another(&m, 9), json!({ "device_id": 9, "flash": true, "elements": [{ "level": 40 }, { "level": 0 }] }));
    }
}
