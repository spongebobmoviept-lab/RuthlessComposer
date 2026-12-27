//! Macros: scripts with a name that other scripts run.
//!
//! Proven on a test controller: `ADD_MACRO {name}` and `DELETE_MACRO {id}` sent to the Macros agent,
//! `GET_MACROS` to read them back, `EXECUTE_MACRO {id}` to run one. The script of a macro is stored
//! under the agent with the macro's id as the event. No command that renames one is known, so
//! renaming makes a new macro with the same script, points every step at it, and deletes the old one.
//! Deleting a macro also takes out the steps that run it: the controller does that by itself.

use crate::model::{forget, macros_of, refs, retarget, flat, Line, Ref, World};
use crate::script::{apply, changed, note, remember, write_all};
use c4_ctx::c4_core::{cmd_param, device_command, CodeItemSpec, CodeItemType};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

const FILE: &str = "control4_agent_macros.c4i";

fn agent(w: &World) -> AreaResult<i64> {
    w.agents.macros.ok_or_else(|| AreaError::conflict("The project has no Macros agent yet.").with_detail(json!({ "add_agent": true })))
}
/// The macro that is meant, by `id` or by `name`. By name is what undo uses: ids are never used again.
fn which(w: &World, a: &Args) -> AreaResult<(i64, String)> {
    let (id, name) = (a.opt_i64("id")?, a.opt_str("name")?);
    w.lists.macros.iter().find(|m| id.map_or(name == Some(m.1.as_str()), |i| m.0 == i)).cloned().ok_or_else(|| AreaError::not_found("That macro is no longer there."))
}
fn good_name(w: &World, name: &str) -> AreaResult<String> {
    let n = name.trim();
    if n.is_empty() { return Err(AreaError::bad_request("A macro needs a name.")) }
    if w.lists.macros.iter().any(|m| m.1.eq_ignore_ascii_case(n)) { return Err(AreaError::conflict(format!("There already is a macro called \"{n}\"."))) }
    Ok(n.to_string())
}
async fn create(ctx: &Ctx, agent: i64, name: &str, had: &[(i64, String)]) -> AreaResult<i64> {
    ctx.director().await?.agent_request(agent, "ADD_MACRO", &[("name", name)]).await?.check()?;
    let now = macros_of(ctx, agent).await?;
    now.iter().find(|m| m.1 == name && !had.iter().any(|h| h.0 == m.0)).map(|m| m.0).ok_or_else(|| AreaError::not_confirmed("The controller did not make the macro."))
}
async fn erase(ctx: &Ctx, agent: i64, id: i64) -> AreaResult<()> {
    // Its script goes first: whether the agent takes it along is not known.
    apply(ctx, agent, id, &[]).await?;
    ctx.director().await?.agent_request(agent, "DELETE_MACRO", &[("id", &id.to_string())]).await?.check()?;
    if macros_of(ctx, agent).await?.iter().any(|m| m.0 == id) { return Err(AreaError::not_confirmed("The controller did not delete the macro. Its script was emptied; the history has it.")) }
    Ok(())
}
fn told(ctx: &Ctx) { forget(ctx); ctx.emit(crate::KEY, "macros_changed", json!({})); }

/// Every script with a step that runs `from`, pointed at `to`.
fn repoint(w: &World, from: (i64, &str), to: (i64, &str)) -> Vec<((i64, i64), Vec<Line>)> {
    let names = [(from.1.to_string(), to.1.to_string())];
    w.code.iter().filter(|e| flat(&e.steps).iter().any(|(_, s)| refs(s, &w.agents).contains(&Ref::Macro(from.0)))).map(|e| {
        let new: Vec<Line> = e.steps.iter().map(|s| retarget(s, &w.agents, &|r| (r == Ref::Macro(from.0)).then_some(Ref::Macro(to.0)), &names)).collect();
        ((e.device_id, e.event_id), new)
    }).collect()
}
/// Agents that keep lists of macros by id, which this program cannot change.
fn keepers(w: &World) -> Vec<String> {
    w.items.all().into_iter().filter(|n| n.driver_file.as_deref() == Some("agent-quick-actions.c4z")).map(|n| n.name.clone()).collect()
}

pub async fn add(ctx: &Ctx, a: &Args) -> AreaResult {
    forget(ctx);
    let mut w = World::load(ctx).await?;
    let name = good_name(&w, a.str("name")?)?;
    if w.agents.macros.is_none() && a.bool_or("add_agent", false)? {
        let item = format!("<item><itemdata><config_data_file>{FILE}</config_data_file><large_image>devices_lg\\c4.gif</large_image><small_image>devices_sm\\c4.gif</small_image></itemdata></item>");
        let project = w.items.of_type(1).first().map_or(1, |n| n.id);
        ctx.director().await?.add_agent_item(project, "Macros", &item).await?.0.check()?;
        ctx.invalidate_items();
        ctx.items_fresh().await?;
        forget(ctx);
        w = World::load(ctx).await?;
    }
    let ag = agent(&w)?;
    let id = create(ctx, ag, &name, &w.lists.macros).await?;
    told(ctx);
    // Undo of a delete: give it its script back, and the steps that ran it.
    if let Some(v) = a.opt_str("version")?.filter(|v| !v.is_empty()) { crate::script::restore(ctx, &Args::new(json!({ "scripts": [{ "device": ag, "event": id, "version": v }], "force": true }))).await?; }
    if let Some(was) = a.opt_i64("was")? {
        #[derive(serde::Deserialize)]
        struct One { device: i64, event: i64, version: String }
        let list: Vec<One> = if a.has("scripts") { a.parse_key("scripts")? } else { vec![] };
        let w = World::load(ctx).await?;
        let dir = crate::script::folder(ctx)?;
        let mut want = Vec::new();
        for o in list {
            let steps = crate::script::kept(&dir, &o.version)?.steps;
            want.push(((o.device, o.event), steps.iter().map(|s| retarget(s, &w.agents, &|r| (r == Ref::Macro(was)).then_some(Ref::Macro(id)), &[])).collect::<Vec<Line>>()));
        }
        if !want.is_empty() { write_all(ctx, &w, &want).await?; }
    }
    told(ctx);
    // Older steps that name the macro by its number find it under the new one.
    let moved: Vec<Value> = a.opt_i64("was")?.filter(|was| *was != id).map(|was| json!({ "family": "macro", "was": was, "is": id })).into_iter().collect();
    Ok(json!({ "id": id, "name": name, "agent": ag, "renumbered": moved, "undo": [{ "area": "find", "op": "macro_delete", "args": { "name": name, "confirm": true } }], "redo": [{ "area": "find", "op": "macro_add", "args": { "name": name, "version": a.opt_str("version")? } }] }))
}

pub async fn rename(ctx: &Ctx, a: &Args) -> AreaResult {
    forget(ctx);
    let w = World::load(ctx).await?;
    let ag = agent(&w)?;
    let (id, old) = which(&w, a)?;
    let new = a.str("to")?.trim();
    // Only the case changes: the old one stands in the way of the check, not of the controller.
    let new = if new.eq_ignore_ascii_case(&old) && new != old { new.to_string() } else { good_name(&w, new)? };
    let uses = repoint(&w, (id, &old), (0, &new)).len();
    let keep = keepers(&w);
    let warn = (!keep.is_empty()).then(|| format!("If {} shows this macro, pick it there again: it is a new macro to that agent.", keep.join(", ")));
    if a.bool_or("dry_run", false)? { return Ok(json!({ "scripts": uses, "note": warn })) }
    let nid = create(ctx, ag, &new, &w.lists.macros).await?;
    let mut want: Vec<_> = repoint(&w, (id, &old), (nid, &new));
    // Its own script last, with the steps in it that run the macro itself already changed.
    let own = want.iter().position(|(k, _)| *k == (ag, id)).map(|i| want.remove(i).1).or_else(|| w.code.iter().find(|e| (e.device_id, e.event_id) == (ag, id)).map(|e| e.steps.clone()));
    if let Some(s) = own.filter(|s| !s.is_empty()) { want.insert(0, ((ag, nid), s)) }
    if let Err(e) = write_all(ctx, &w, &want).await { told(ctx); return Err(AreaError { message: format!("{} Both macros, \"{old}\" and \"{new}\", are there now.", e.message), ..e }) }
    remember(ctx, &w, &[(ag, id)]).await?;
    erase(ctx, ag, id).await?;
    // The controller takes out steps it still counts to the old macro. Put back what went.
    for (k, steps) in &want { apply(ctx, k.0, k.1, steps).await?; }
    told(ctx);
    let _ = note(ctx).await;
    let call = |from: &str, to: &str| json!([{ "area": "find", "op": "macro_rename", "args": { "name": from, "to": to } }]);
    Ok(json!({ "id": nid, "name": new, "scripts": uses, "note": warn, "undo": call(&new, &old), "redo": call(&old, &new) }))
}

pub async fn delete(ctx: &Ctx, a: &Args) -> AreaResult {
    forget(ctx);
    let w = World::load(ctx).await?;
    let ag = agent(&w)?;
    let (id, name) = which(&w, a)?;
    let others: Vec<(i64, i64)> = repoint(&w, (id, &name), (0, &name)).into_iter().map(|x| x.0).filter(|k| *k != (ag, id)).collect();
    let uses = others.len();
    let steps = w.code.iter().find(|e| (e.device_id, e.event_id) == (ag, id)).map_or(0, |e| e.count_steps());
    let lose = json!({ "steps": steps, "scripts": uses });
    if a.bool_or("dry_run", false)? { return Ok(lose) }
    if !a.bool_or("confirm", false)? { return Err(AreaError::bad_request(format!("Deleting \"{name}\" loses its {steps} lines, and the line that runs it in {uses} other scripts. Send confirm: true to do it.")).with_detail(lose)) }
    let version = remember(ctx, &w, &[(ag, id)]).await?[0]["version"].clone();
    let scripts = remember(ctx, &w, &others).await?;
    erase(ctx, ag, id).await?;
    told(ctx);
    let _ = note(ctx).await;
    Ok(json!({ "deleted": name, "steps": steps, "scripts": uses, "undo": [{ "area": "find", "op": "macro_add", "args": { "name": name, "version": version, "was": id, "scripts": scripts } }], "redo": [{ "area": "find", "op": "macro_delete", "args": { "name": name, "confirm": true } }] }))
}

pub async fn run(ctx: &Ctx, a: &Args) -> AreaResult {
    let w = World::load(ctx).await?;
    let (ag, (id, name)) = (agent(&w)?, which(&w, a)?);
    ctx.director().await?.agent_request(ag, "EXECUTE_MACRO", &[("id", &id.to_string())]).await?.check()?;
    // The controller tells nobody that a macro ran, so this only says it was asked.
    Ok(json!({ "asked": name, "confirmed": false }))
}

/// The Else of an If. It is made when there is none.
async fn otherwise(ctx: &Ctx, dev: i64, ev: i64, of: i64) -> AreaResult<i64> {
    // In what the If is, and the line after it.
    fn seek(l: &[Line], up: i64, of: i64) -> Option<(i64, i64, bool)> {
        l.iter().enumerate().find_map(|(i, s)| if s.id == of { Some((up, l.get(i + 1).map_or(0, |n| n.id), l.get(i + 1).is_some_and(|n| n.kind == 4))) } else { seek(&s.steps, s.id, of) })
    }
    let now = crate::script::read(&ctx.director().await?, dev, ev).await?;
    let (up, next, els) = seek(&now, 0, of).ok_or_else(|| AreaError::not_found("That If is no longer in the script."))?;
    if els { return Ok(next) }
    let done = Box::pin(c4_area_programming::dispatch("add_step", json!({ "device": dev, "event": ev, "parent": up, "before": next, "action": { "device": 0, "key": "flow.else" } }), ctx)).await?;
    done["added"].as_i64().ok_or_else(|| AreaError::not_confirmed("The controller did not store the Else."))
}
/// Put "run this macro" into a script.
pub async fn step(ctx: &Ctx, a: &Args) -> AreaResult {
    forget(ctx);
    let w = World::load(ctx).await?;
    let ag = agent(&w)?;
    let (dev, ev) = (a.i64("device")?, a.i64("event")?);
    let id = a.i64("macro")?;
    let (id, name) = w.lists.macros.iter().find(|m| m.0 == id).cloned().ok_or_else(|| AreaError::not_found("That macro is no longer there."))?;
    if (dev, ev) == (ag, id) { return Err(AreaError::bad_request("A macro that runs itself never ends.")) }
    let mut s = CodeItemSpec::new(dev, ev, device_command("EXECUTE_MACRO", &cmd_param("id", id, "INTEGER"), "agent", &id.to_string()));
    s.display = format!("Run macro '{name}'");
    s.kind = CodeItemType::Action;
    (s.id_parent, s.id_before) = (a.i64_or("parent", 0)?, a.i64_or("before", 0)?);
    s.id_cmdcond_device = ag;
    let d = ctx.director().await?;
    if a.bool_or("otherwise", false)? { s.id_parent = otherwise(ctx, dev, ev, s.id_parent).await? }
    let (r, step) = d.add_code_item(&s).await?;
    r.check()?;
    let now = crate::script::read(&d, dev, ev).await?;
    changed(ctx, dev, ev);
    let step = step.filter(|i| flat(&now).iter().any(|(_, s)| s.id == *i && s.device == ag)).ok_or_else(|| AreaError::not_confirmed("The controller did not store the line."))?;
    Ok(json!({ "step": step, "undo": [{ "area": "programming", "op": "remove_step", "args": { "device": dev, "event": ev, "step": step, "confirm": true } }], "redo": [{ "area": "find", "op": "macro_step", "args": Value::Object(serde_json::Map::from_iter([("device".into(), json!(dev)), ("event".into(), json!(ev)), ("parent".into(), json!(s.id_parent)), ("before".into(), json!(s.id_before)), ("macro".into(), json!(id))])) }] }))
}
