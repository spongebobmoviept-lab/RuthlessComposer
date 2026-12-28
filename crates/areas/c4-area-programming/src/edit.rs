//! The edits. Each one says how the script should look afterwards; `script::apply` does the rest.

use std::collections::HashSet;

use c4_ctx::{AreaError, AreaResult, Args, Ctx, Value, json};
use once_cell::sync::Lazy;
use tokio::sync::Mutex;

use crate::actions::{self, Proj};
use crate::model::{Cond, PROGRAMMING_CONTROL, VARIABLES_AGENT, bare, step_text};
use crate::script::{self, COMMAND, COMMENT, ELSE, Event, IF, Line, WHILE, find, find_mut, insert, locate, take, under};
use crate::{KEY, build_from, history, load, read_script, remember, script_json};

/// `step` or `steps`.
fn ids(a: &Args) -> AreaResult<Vec<i64>> {
    let l = if a.has("steps") { a.list_i64("steps")? } else { vec![a.i64("step")?] };
    if l.is_empty() { Err(AreaError::bad_request("Pick at least one line.")) } else { Ok(l) }
}

pub fn check_event(p: &Proj, device: i64, event: i64) -> AreaResult<()> {
    if device != VARIABLES_AGENT && device != PROGRAMMING_CONTROL && p.items.by_id(device).is_none() {
        return Err(AreaError::not_found(format!("There is no item {device} in the project.")));
    }
    // One that stands in the list of events only to say why there is none (a keypad without buttons) says the same here.
    if event < 0 { if let Some(why) = actions::why_not(p, device, event) { return Err(AreaError::bad_request(why)) } }
    if event < 0 || (device, event) == crate::run::SCRATCH { return Err(AreaError::bad_request("That is not an event.")) }
    Ok(())
}
fn gone() -> AreaError { AreaError::not_found("That line is no longer in this script. Read the script again.") }
fn have<'a>(l: &'a [Line], id: i64) -> AreaResult<&'a Line> { find(l, id).ok_or_else(gone) }

/// One edit at a time: two of them would each work from a script the other is changing.
static ONE: Lazy<Mutex<()>> = Lazy::new(Default::default);

/// Do one of the edits of [`work`] on the controller. `extra`: the lines to put in, for the ops
/// that bring them from somewhere else.
pub async fn run(ctx: &Ctx, op: &str, a: &Args, extra: Vec<Line>) -> AreaResult {
    let mut p = Box::pin(load(ctx)).await?;
    crate::know(ctx, &mut p, a.i64("device")?).await;
    run_in(ctx, p, op, a, extra).await
}
/// The same with a project that was read already.
pub(crate) async fn run_in(ctx: &Ctx, mut p: Proj, op: &str, a: &Args, extra: Vec<Line>) -> AreaResult {
    let (device, event, expect) = (a.i64("device")?, a.i64("event")?, a.opt_str("expect")?);
    check_event(&p, device, event)?;
    let d = ctx.director().await?;
    let _one = ONE.lock().await;
    let old = read_script(&d, device, event).await?;
    // A script only goes where something can start it: on an event nobody knows it would stand there and never run.
    if old.is_empty() && matches!(op, "add_step" | "paste" | "copy_steps") && !actions::has_event(&p, device, event) {
        // It may be a moment old: a new macro, timer, scene or variable.
        for k in ["programming:agents", "programming:vars", "programming:decl", "programming:told", "programming:setups"] { ctx.invalidate(k) }
        p = Box::pin(load(ctx)).await?;
        crate::know(ctx, &mut p, device).await;
        if !actions::has_event(&p, device, event) {
            return Err(AreaError::bad_request(format!("{} has no event {event}, so a script there would never run. Pick one of the events it has.", p.names.device_path(device))).with_detail(json!({ "events": "the op \"events\" lists the events of an item, each with its id" })));
        }
    }
    if expect.is_some_and(|e| e != script::print(&old)) {
        remember(ctx, &p, device, event, &old, None).await;
        ctx.emit(KEY, "changed", json!({ "device": device, "event": event }));
        return Err(AreaError::conflict("Somebody else changed this script in the meantime, so nothing was done. Look at it as it is now and try again."));
    }
    if let Some(action) = a.get("action") { crate::ready_for(ctx, &mut p, action).await }
    // The room that takes the lines over says first what it can play.
    if op == "replace_device" { crate::ready_for(ctx, &mut p, &json!({ "key": "room.media", "device": a.i64("with")? })).await }
    let mut want = old.clone();
    let what = work(&p, &mut want, op, a, extra)?;
    let wire = Event { d: &d, device, event };
    let done = if script::same(&old, &want) { Ok(script::Applied { now: old.clone(), added: vec![] }) } else { Box::pin(script::apply(&wire, &old, &want)).await };
    let done = match done {
        Ok(x) => script::Applied { added: asked(a, &x.now, x.added), now: x.now },
        Err(e) => {
            ctx.invalidate(crate::CODE);
            ctx.emit(KEY, "changed", json!({ "device": device, "event": event }));
            return Err(e);
        }
    };
    remember(ctx, &p, device, event, &done.now, None).await;
    if !script::same(&old, &done.now) {
        history::note(ctx, device, event, &old, &done.now, &what);
        ctx.emit(KEY, "changed", json!({ "device": device, "event": event }));
    }
    let mut out = answer(&p, (device, event), &old, &done, &what);
    out["last"] = history::last(ctx, device, event, &done.now);
    Ok(out)
}
/// Composer's "Disable Event": the shell around the lines of an event (its line 0) is switched off with `EnableCodeItem`, and the
/// script no longer runs when the event happens. Tried on 4.3.0: a script on "variable changes" ran, did not run while it was
/// off, and ran again afterwards; `GetCodeItems` shows the shell with `<enabled>False</enabled>`.
pub async fn enable_event(ctx: &Ctx, device: i64, event: i64, on: bool) -> AreaResult {
    let p = Box::pin(load(ctx)).await?;
    enable_event_in(ctx, p, device, event, on).await
}
pub(crate) async fn enable_event_in(ctx: &Ctx, p: Proj, device: i64, event: i64, on: bool) -> AreaResult {
    check_event(&p, device, event)?;
    let d = ctx.director().await?;
    let _one = ONE.lock().await;
    let (lines, was_off) = crate::read_event(&d, device, event).await?;
    if lines.is_empty() { return Err(AreaError::bad_request("This event has no script, so there is nothing to switch off.")) }
    if was_off == on { d.enable_code_item(device, event, 0, on).await?.check()?; }
    let (now, off) = crate::read_event(&d, device, event).await?;
    if off == on { return Err(AreaError::not_confirmed(format!("The controller did not switch the event {}. It is as it was.", if on { "on" } else { "off" }))) }
    remember(ctx, &p, device, event, &now, Some(off)).await;
    ctx.emit(KEY, "changed", json!({ "device": device, "event": event }));
    let mut out = script_json(&p, device, event, &now);
    (out["event_off"], out["what"]) = (json!(off), json!(if on { "switch the event on" } else { "switch the event off" }));
    if was_off != off { out["undo"] = json!([{ "op": "enable_event", "args": { "device": device, "event": event, "enabled": !on } }]) }
    Ok(out)
}
/// Composer's "Change Owner": `UpdateCodeItemCreator` with 3 for the customer and 0 for the dealer, read back from the line.
pub async fn set_owner(ctx: &Ctx, a: &Args) -> AreaResult {
    let (device, event, owner) = (a.i64("device")?, a.i64("event")?, a.str("owner")?);
    let creator = match owner { "customer" => 3, "dealer" => 0, _ => return Err(AreaError::bad_request("The owner is \"customer\" or \"dealer\".")) };
    let ids = ids(a)?;
    let p = Box::pin(load(ctx)).await?;
    check_event(&p, device, event)?;
    let d = ctx.director().await?;
    let _one = ONE.lock().await;
    let old = read_script(&d, device, event).await?;
    for id in &ids {
        // Composer offers it for these only: they are what the customer's own programming shows.
        if !matches!(have(&old, *id)?.kind, COMMAND | COMMENT) || locate(&old, *id, 0).is_none_or(|at| at.0 != 0) { return Err(AreaError::bad_request("Only a command or a comment at the top level of a script can change its owner.")) }
    }
    let change: Vec<(i64, i64)> = ids.iter().map(|id| (*id, have(&old, *id).map_or(0, |l| l.creator))).filter(|x| x.1 != creator).collect();
    for (id, _) in &change { d.update_code_item_creator(device, event, *id, creator).await?.check()?; }
    let now = read_script(&d, device, event).await?;
    if change.iter().any(|(id, _)| find(&now, *id).is_none_or(|l| l.creator != creator)) {
        ctx.invalidate(crate::CODE);
        return Err(AreaError::not_confirmed("The controller did not change the owner of the line. Read the script again."));
    }
    remember(ctx, &p, device, event, &now, None).await;
    if !change.is_empty() { ctx.emit(KEY, "changed", json!({ "device": device, "event": event })) }
    let mut out = script_json(&p, device, event, &now);
    out["what"] = json!(format!("give {} to the {owner}", said_all(&p, &ids.iter().filter_map(|id| find(&now, *id).cloned()).collect::<Vec<_>>())));
    // Back to whose it was. A line an agent made keeps that agent's number only as long as nobody changes it.
    let back: Vec<Value> = [("customer", 3), ("dealer", 0)].into_iter().filter_map(|(word, c)| { let l: Vec<i64> = change.iter().filter(|x| (x.1 == 3) == (c == 3)).map(|x| x.0).collect(); (!l.is_empty()).then(|| json!({ "op": "set_owner", "args": { "device": device, "event": event, "steps": l, "owner": word } })) }).collect();
    if !back.is_empty() { out["undo"] = json!(back) }
    Ok(out)
}
/// The lines behind a Delay go into the script of a timer, and the timer is started where the Delay was: `(this script, that of
/// the timer, what to call it)`.
fn onto_timer(p: &Proj, old: &[Line], timer_has: &[Line], step: i64, timer: i64) -> AreaResult<(Vec<Line>, Vec<Line>, String)> {
    let (parent, _) = crate::check::after_delay(old, step).map_err(AreaError::bad_request)?;
    let agent = crate::agent_id(&p.items, TIMER).ok_or_else(|| AreaError::not_found("The project has no Timer agent."))?;
    let start = new_line(p, &json!({ "device": agent, "key": "timer.RestartTimer", "values": { "timer": timer.to_string() } }))?;
    let mut now = old.to_vec();
    let at = locate(&now, step, 0).ok_or_else(gone)?.1;
    let behind: HashSet<i64> = under(&now, parent).ok_or_else(gone)?[at + 1..].iter().map(|l| l.id).collect();
    let moved = script::without_ids(&take(&mut now, &behind));
    let l = find_mut(&mut now, step).ok_or_else(gone)?;
    (l.device, l.display, l.xml) = (start.device, start.display, start.xml);
    let what = format!("use a timer instead of the Delay: {}", said_all(p, &moved));
    let mut then = timer_has.to_vec();
    then.extend(moved);
    script::sound(&now)?;
    script::sound(&then)?;
    Ok((now, then, what))
}
const TIMER: &str = "control4_agent_timer.c4i";
/// `delay_to_timer`. The script of the timer is written first: when the second half does not work, it is put back.
pub async fn delay_to_timer(ctx: &Ctx, a: &Args) -> AreaResult {
    let (device, event, step, timer) = (a.i64("device")?, a.i64("event")?, a.i64("step")?, a.i64("timer")?);
    let mut p = Box::pin(load(ctx)).await?;
    // Mostly the timer was made a moment ago.
    if !p.agents.timers.iter().any(|t| t.0 == timer) { ctx.invalidate("programming:agents"); p = Box::pin(load(ctx)).await? }
    if !p.agents.timers.iter().any(|t| t.0 == timer) { return Err(AreaError::not_found("This timer is not in the project.")) }
    check_event(&p, device, event)?;
    let at = (crate::agent_id(&p.items, TIMER).ok_or_else(|| AreaError::not_found("The project has no Timer agent."))?, 100_000 + timer);
    if at == (device, event) { return Err(AreaError::bad_request("Pick another timer: this script is its own.")) }
    let d = ctx.director().await?;
    let _one = ONE.lock().await;
    let (old, had) = (read_script(&d, device, event).await?, read_script(&d, at.0, at.1).await?);
    if a.opt_str("expect")?.is_some_and(|e| e != script::print(&old)) { return Err(AreaError::conflict("Somebody else changed this script in the meantime, so nothing was done. Look at it as it is now and try again.")) }
    let (want, then, what) = onto_timer(&p, &old, &had, step, timer)?;
    let (here, there) = (Event { d: &d, device, event }, Event { d: &d, device: at.0, event: at.1 });
    let two = Box::pin(script::apply(&there, &had, &then)).await?;
    let one = match Box::pin(script::apply(&here, &old, &want)).await {
        Ok(x) => x,
        Err(e) => {
            let back = Box::pin(script::apply(&there, &two.now, &had)).await;
            ctx.invalidate(crate::CODE);
            for (device, event) in [(device, event), at] { ctx.emit(KEY, "changed", json!({ "device": device, "event": event })) }
            return Err(if back.is_ok() { e } else { AreaError::not_confirmed(format!("{} The lines stand in the script of the timer as well now: delete them there.", e.message)) })
        }
    };
    for ((device, event), was, now) in [(at, &had, &two.now), ((device, event), &old, &one.now)] {
        remember(ctx, &p, device, event, now, None).await;
        history::note(ctx, device, event, was, now, &what);
        ctx.emit(KEY, "changed", json!({ "device": device, "event": event }));
    }
    let mut out = answer(&p, (device, event), &old, &one, &what);
    if let Some(u) = out["undo"].as_array_mut() { u.push(json!({ "op": "restore", "args": { "device": at.0, "event": at.1, "script": script::lines_json(&had), "expect": script::print(&two.now) } })); for c in u { c["area"] = json!(KEY) } }
    out["redo"] = json!([{ "area": KEY, "op": "delay_to_timer", "args": { "device": device, "event": event, "step": step, "timer": timer } }]);
    Ok(out)
}
/// What was added is what was asked for, not the Else that was made for it.
pub fn asked(a: &Args, now: &[Line], added: Vec<i64>) -> Vec<i64> {
    if !a.bool_or("otherwise", false).unwrap_or(false) { return added }
    added.into_iter().flat_map(|id| match find(now, id) { Some(l) if l.kind == ELSE && !l.steps.is_empty() => l.steps.iter().map(|s| s.id).collect(), _ => vec![id] }).collect()
}
/// The script as it is now, what is new in it, and the way back.
pub fn answer(p: &Proj, (device, event): (i64, i64), old: &[Line], done: &script::Applied, what: &str) -> Value {
    let mut out = script_json(p, device, event, &done.now);
    out["what"] = json!(what);
    match done.added[..] { [] => {} [id] => out["added"] = json!(id), _ => out["added"] = json!(done.added) }
    let (was, is) = (old.iter().map(Line::count).sum::<usize>(), done.now.iter().map(Line::count).sum::<usize>());
    if was > is { out["removed"] = json!(was - is) }
    if !script::same(old, &done.now) {
        out["undo"] = json!([{ "op": "restore", "args": { "device": device, "event": event, "script": script::lines_json(old), "expect": out["mark"] } }]);
    }
    out
}

/// How a script looks after an edit. Nothing is sent here. Gives what to call the change.
pub fn work(p: &Proj, l: &mut Vec<Line>, op: &str, a: &Args, extra: Vec<Line>) -> AreaResult<String> {
    let what = change(p, l, op, a, extra)?;
    fn unnumbered(l: &mut [Line]) { for x in l { if x.id < 0 { x.id = 0 } unnumbered(&mut x.steps) } }
    unnumbered(l);
    Ok(what)
}
/// The number of an Else that is made on the way.
const NEW: i64 = -1;
/// Where lines go: in what, and before which one. With `otherwise` it is the Else of the If
/// `parent`; it is made when there is none.
fn place(p: &Proj, l: &mut Vec<Line>, a: &Args) -> AreaResult<(i64, i64)> {
    let (parent, before) = (a.i64_or("parent", 0)?, a.i64_or("before", 0)?);
    if !a.bool_or("otherwise", false)? { return Ok((parent, before)) }
    if have(l, parent)?.kind != IF { return Err(AreaError::bad_request("Only an If has an Else.")) }
    let (up, at) = locate(l, parent, 0).ok_or_else(gone)?;
    let next = under(l, up).and_then(|s| s.get(at + 1)).map_or((0, 0), |n| (n.id, n.kind));
    if next.1 == ELSE { return Ok((next.0, before)) }
    let mut e = new_line(p, &json!({ "device": 0, "key": "flow.else" }))?;
    e.id = NEW;
    insert(l, up, next.0, vec![e])?;
    Ok((NEW, 0))
}
fn change(p: &Proj, l: &mut Vec<Line>, op: &str, a: &Args, extra: Vec<Line>) -> AreaResult<String> {
    match op {
        // An If or While with several conditions at once.
        "add_step" if a.has("condition") => {
            let c = cond_from(p, a.value("condition")?)?;
            let looped = a.bool_or("loop", false)?;
            if looped && c.leaves().len() > 1 { return Err(AreaError::bad_request("A While tests one condition only. Use an If for And / Or, or put an If with a Break inside the While.")) }
            let mut new = Line::new(if looped { WHILE } else { IF }, 0, "", "");
            put_test(&mut new, &c)?;
            let what = format!("add {}", said(p, &new));
            let (parent, before) = place(p, l, a)?;
            insert(l, parent, before, vec![new])?;
            Ok(what)
        }
        "add_step" => {
            let action = a.value("action")?;
            if let (Some(id), None, Some(key)) = (action["device"].as_i64(), action["variable"].as_i64(), action["key"].as_str()) && let Some(why) = actions::not_for(p, id, key, false) { return Err(AreaError::bad_request(why)) }
            let new = new_line(p, action)?;
            let what = format!("add {}", said(p, &new));
            let (parent, before) = place(p, l, a)?;
            insert(l, parent, before, vec![new])?;
            Ok(what)
        }
        "update_step" => update(p, l, a.i64("step")?, a.opt_i64("test")?, a.value("action")?),
        "join_condition" => join(p, l, a.i64("step")?, a.str("join")?, &if a.has("condition") { a.value("condition")?.clone() } else { json!({ "action": a.value("action")? }) }),
        "set_condition" => condition(p, l, a.i64("step")?, a.value("condition")?),
        "set_kind" => kind(l, a.i64("step")?, a.str("kind")?),
        "enable_step" => enable(p, l, ids(a)?, a.bool("enabled")?),
        "move_step" => {
            let ids = ids(a)?;
            if a.bool_or("otherwise", false)? && ids.contains(&a.i64("parent")?) { return Err(AreaError::bad_request("An If cannot be moved into its own Else.")) }
            let (parent, before) = place(p, l, a)?;
            shift(p, l, ids, parent, before)
        }
        "remove_step" => {
            let ids = ids(a)?;
            for id in &ids { have(l, *id)?; }
            let out = take(l, &ids.iter().copied().collect());
            Ok(format!("delete {}", said_all(p, &out)))
        }
        "clear_event" => { l.clear(); Ok("delete the whole script".into()) }
        "copy_steps" | "paste" => {
            if extra.is_empty() { return Err(AreaError::bad_request("There is nothing to put in.")) }
            let what = format!("{} {}", if op == "paste" { "paste" } else { "copy" }, said_all(p, &extra));
            if a.bool_or("replace", false)? {
                *l = extra;
                return Ok("replace the script".into());
            }
            let (parent, before) = place(p, l, a)?;
            insert(l, parent, before, extra)?;
            Ok(what)
        }
        "replace_device" => replace(p, l, (a.i64("find")?, a.opt_i64("find_variable")?), (a.i64("with")?, a.opt_i64("with_variable")?), if a.has("steps") { Some(a.list_i64("steps")?) } else { None }, a.bool_or("alone", false)?),
        "restore" => { *l = script::lines_from_json(a.value("script")?)?; Ok("put the script back".into()) }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// Composer's Find and Replace: the lines about one device or room act on another one. A line goes over when the other one can
/// do the very same; what it cannot do stays as it is and is counted. `only`: these lines, with what is inside them.
/// With a variable on both sides the lines about that variable use the other one.
fn replace(p: &Proj, l: &mut [Line], from: (i64, Option<i64>), to: (i64, Option<i64>), only: Option<Vec<i64>>, alone: bool) -> AreaResult<String> {
    if from.1.is_some() == to.1.is_some() && !lives(p, from) { return replace_gone(p, l, from, to, only, alone) }
    if let (Some(a), Some(b)) = (from.1, to.1) { return replace_variable(p, l, (from.0, a), (to.0, b), only, alone) }
    if from.1.is_some() || to.1.is_some() { return Err(AreaError::bad_request("A variable is replaced with a variable, a device with a device.")) }
    let (from, to) = (from.0, to.0);
    for id in [from, to] { if p.items.by_id(id).is_none() { return Err(AreaError::not_found(format!("There is no item {id} in the project."))) } }
    let (group, name) = (p.group(from), |id: i64| p.names.device_path(id));
    if p.group(to).iter().any(|i| group.contains(i)) { return Err(AreaError::bad_request("Pick another device to replace it with.")) }
    // Its variables go along: the one of the same name and type on the other device.
    let same = |d: i64, v: i64| -> Option<(i64, i64)> {
        if !group.contains(&d) { return None }
        let a = p.vars.iter().find(|x| (x.device_id, x.variable_id) == (d, v))?;
        p.group(to).into_iter().find_map(|i| p.vars.iter().find(|x| x.device_id == i && x.var_type == a.var_type && x.name.eq_ignore_ascii_case(&a.name))).map(|x| (x.device_id, x.variable_id))
    };
    let source = |a: &Value| a["values"]["source"].as_str().and_then(|t| t.split_once(',')).and_then(|(d, v)| Some((d.parse::<i64>().ok()?, v.parse::<i64>().ok()?)));
    let about = |x: &Line| group.contains(&x.device) || x.xml.to_ascii_lowercase().contains("variable") && actions::action_of(p, if x.kind == COMMAND { COMMAND } else { IF }, x.device, &x.display, &x.xml).and_then(|a| source(&a)).is_some_and(|s| group.contains(&s.0));
    // The same action on the other one, when it has it.
    let other = |x: &Line, kind: i64| -> Option<Line> {
        let mut a = actions::action_of(p, kind, x.device, &x.display, &x.xml)?;
        if let Some(s) = source(&a) && group.contains(&s.0) { let n = same(s.0, s.1)?; a["values"]["source"] = json!(format!("{},{}", n.0, n.1)) }
        if !group.contains(&x.device) { return new_line(p, &a).ok() }
        if let Some(v) = a["variable"].as_i64() {
            let n = same(x.device, v)?;
            if kind == COMMAND && p.vars.iter().any(|x| (x.device_id, x.variable_id) == n && x.readonly) { return None }
            (a["device"], a["variable"]) = (json!(n.0), json!(n.1));
            return new_line(p, &a).ok()
        }
        let key = a["key"].as_str()?;
        if actions::not_for(p, to, key, true).is_some() { return None }
        let b = actions::build(p, to, None, key, &a["values"], false).ok()?;
        Some(Line::new(b.kind, b.device, b.display, b.xml))
    };
    go_over(l, only, alone, &name(from), &name(to), &about, &other)
}
/// An item, or a variable, that the project still has.
fn lives(p: &Proj, (d, v): (i64, Option<i64>)) -> bool {
    match v { None => d == VARIABLES_AGENT || d == PROGRAMMING_CONTROL || p.items.by_id(d).is_some(), Some(v) => p.vars.iter().any(|x| (x.device_id, x.variable_id) == (d, v)) }
}
/// A line about something that is no longer in the project, said of something that is. Nobody can tell any more what the old one
/// was, but the line still holds its command or question: whatever has that very same one can take its place.
fn revive(p: &Proj, x: &Line, kind: i64, from: (i64, Option<i64>), to: (i64, Option<i64>)) -> Option<Line> {
    if let Some(v) = to.1 && kind == COMMAND && variable_of(x) == from.1.map(|f| (from.0, f)) && p.vars.iter().any(|y| (y.device_id, y.variable_id) == (to.0, v) && y.readonly) { return None }
    let parts = if to.1.is_some() { vec![to.0] } else { p.group(to.0) };
    parts.into_iter().find_map(|d| {
        let n = crate::paste::instead(p, x, from, (d, to.1));
        let a = actions::action_of(p, kind, n.device, &n.display, &n.xml)?;
        if a["variable"].is_null() && actions::not_for(p, n.device, a["key"].as_str()?, true).is_some() { return None }
        new_line(p, &a).ok()
    })
}
/// What a gone thing is called: only its number is left.
fn gone_name((d, v): (i64, Option<i64>)) -> String { match v { None => format!("Missing device {d}"), Some(v) => format!("Missing variable {v}") } }
fn replace_gone(p: &Proj, l: &mut [Line], from: (i64, Option<i64>), to: (i64, Option<i64>), only: Option<Vec<i64>>, alone: bool) -> AreaResult<String> {
    if !lives(p, to) { return Err(AreaError::not_found("Pick something the project has to put in its place.")) }
    let name = match to.1 { Some(v) => p.names.var_path(to.0, v), None => p.names.device_path(to.0) };
    go_over(l, only, alone, &gone_name(from), &name, &|x| crate::paste::about(x, from), &|x, kind| revive(p, x, kind, from, to))
}
/// The things that can say every kind of line about a gone one, or at least one of them; those with the most lines first.
fn revivers(p: &Proj, l: &[Line], from: (i64, Option<i64>)) -> Vec<(i64, Option<i64>)> {
    let mut lines: Vec<(Line, i64)> = vec![];
    fn walk(l: &[Line], from: (i64, Option<i64>), out: &mut Vec<(Line, i64)>) {
        for s in l {
            let parts: Vec<Line> = if s.is_test() { Cond::of(s).leaves().into_iter().cloned().collect() } else if s.kind == COMMAND { vec![s.clone()] } else { vec![] };
            for x in parts { if crate::paste::about(&x, from) && !out.iter().any(|o| o.0.xml == x.xml && o.0.device == x.device) { out.push((x, if s.kind == COMMAND { COMMAND } else { IF })) } }
            walk(&s.steps, from, out);
        }
    }
    walk(l, from, &mut lines);
    let all: Vec<(i64, Option<i64>)> = match from.1 {
        None => p.items.all().iter().filter(|x| matches!(x.item_type, 6..=8) && p.group(x.id)[0] == x.id).map(|x| (x.id, None)).collect(),
        Some(_) => p.vars.iter().filter(|x| !x.hidden).map(|x| (x.device_id, Some(x.variable_id))).collect(),
    };
    let mut out: Vec<(usize, String, (i64, Option<i64>))> = all.into_iter().filter_map(|to| {
        let n = lines.iter().filter(|(x, kind)| revive(p, x, *kind, from, to).is_some()).count();
        (n > 0).then(|| (lines.len() - n, match to.1 { Some(v) => p.names.var_path(to.0, v), None => p.names.device_path(to.0) }.to_lowercase(), to))
    }).collect();
    out.sort();
    out.into_iter().map(|x| x.2).collect()
}
/// Which variable a line or one of its conditions sets or asks.
fn variable_of(l: &Line) -> Option<(i64, i64)> { let c = crate::model::parse_cmdcond(&l.xml)?; if c.owner_type == "variable" { Some((l.device, c.owner.parse().ok()?)) } else { None } }
fn replace_variable(p: &Proj, l: &mut [Line], from: (i64, i64), to: (i64, i64), only: Option<Vec<i64>>, alone: bool) -> AreaResult<String> {
    let of = |x: (i64, i64)| p.vars.iter().find(|v| (v.device_id, v.variable_id) == x).ok_or_else(|| AreaError::not_found(format!("There is no variable {} of item {}.", x.1, x.0)));
    let (a, b) = (of(from)?, of(to)?);
    if from == to { return Err(AreaError::bad_request("Pick another variable to replace it with.")) }
    if a.var_type != b.var_type { return Err(AreaError::bad_request("The two variables are not of the same type.")) }
    let word = |x: (i64, i64)| format!("{},{}", x.0, x.1);
    let act = |x: &Line, kind: i64| actions::action_of(p, kind, x.device, &x.display, &x.xml);
    let about = |x: &Line| variable_of(x) == Some(from) || act(x, if x.kind == COMMAND { COMMAND } else { IF }).is_some_and(|a| a["values"]["source"] == word(from).as_str());
    let other = |x: &Line, kind: i64| -> Option<Line> {
        let mut a = act(x, kind)?;
        if variable_of(x) == Some(from) { if b.readonly && kind == COMMAND { return None } (a["device"], a["variable"]) = (json!(to.0), json!(to.1)) }
        if a["values"]["source"] == word(from).as_str() { a["values"]["source"] = json!(word(to)) }
        new_line(p, &a).ok()
    };
    go_over(l, only, alone, &p.names.var_path(from.0, from.1), &p.names.var_path(to.0, to.1), &about, &other)
}
/// What the lines of a script are about, and with `find` what can stand in for it: things of the same type, as in Composer.
pub fn replace_list(p: &Proj, l: &[Line], find: Option<(i64, Option<i64>)>) -> Value {
    fn walk(p: &Proj, l: &[Line], out: &mut Vec<((i64, Option<i64>), Vec<i64>)>) {
        for s in l {
            let mut add = |k: (i64, Option<i64>)| match out.iter_mut().find(|x| x.0 == k) { Some(x) => if !x.1.contains(&s.id) { x.1.push(s.id) }, None => out.push((k, vec![s.id])) };
            let parts: Vec<Line> = if s.is_test() { Cond::of(s).leaves().into_iter().cloned().collect() } else if s.kind == COMMAND { vec![s.clone()] } else { vec![] };
            for x in parts {
                // Replacing a device takes its variables along, so their lines count for it as well.
                let thing = |d: i64| p.items.by_id(d).is_some_and(|n| matches!(n.item_type, 6..=8)).then(|| (p.group(d)[0], None));
                if let Some(k) = thing(x.device) { add(k) }
                // What the project no longer has: the line shows it as a mistake, and here is its way out.
                for (d, v) in crate::check::refs(&x) { if !lives(p, (d, None)) { add((d, None)) } else if v != 0 && !lives(p, (d, Some(v))) { add((d, Some(v))) } }
                if let Some(v) = variable_of(&x) && lives(p, (v.0, Some(v.1))) { add((v.0, Some(v.1))) }
                if let Some(a) = actions::action_of(p, if s.kind == COMMAND { COMMAND } else { IF }, x.device, &x.display, &x.xml) && let Some((d, v)) = a["values"]["source"].as_str().and_then(|t| t.split_once(',')) && let (Ok(d), Ok(v)) = (d.parse(), v.parse()) { if let Some(k) = thing(d) { add(k) } add((d, Some(v))) }
            }
            walk(p, &s.steps, out);
        }
    }
    let mut used = vec![];
    walk(p, l, &mut used);
    let row = |d: i64, v: Option<i64>| match v {
        _ if !lives(p, (d, v)) => json!({ "device": d, "variable": v, "name": gone_name((d, v)), "room": if v.is_some() && d == VARIABLES_AGENT { "Variables".into() } else if v.is_some() { p.names.device_path(d) } else { String::new() }, "gone": true }),
        Some(v) => json!({ "device": d, "variable": v, "name": p.vars.iter().find(|x| (x.device_id, x.variable_id) == (d, v)).map_or(String::new(), |x| x.name.clone()), "room": if d == crate::model::VARIABLES_AGENT { "Variables".into() } else { p.names.device_path(d) } }),
        None => json!({ "device": d, "variable": null, "name": p.names.item_name(d).unwrap_or(""), "room": p.names.room_of(d).filter(|r| *r != d).and_then(|r| p.names.item_name(r)).unwrap_or("") }),
    };
    let kind = |id: i64| p.group(id).into_iter().map(|i| crate::proxies::control(&p.decl, i)).find(|k| !k.is_empty()).unwrap_or_default();
    let mut fits = vec![];
    match find {
        Some(x) if !lives(p, x) => fits = revivers(p, l, x).into_iter().map(|(d, v)| row(d, v)).collect(),
        Some((d, Some(v))) => if let Some(a) = p.vars.iter().find(|x| (x.device_id, x.variable_id) == (d, v)) {
            // The project's own variables first.
            let mut l: Vec<_> = p.vars.iter().filter(|x| x.var_type == a.var_type && !x.hidden && (x.device_id, x.variable_id) != (d, v)).collect();
            l.sort_by_cached_key(|x| (x.device_id != crate::model::VARIABLES_AGENT, p.names.var_path(x.device_id, x.variable_id).to_lowercase()));
            fits = l.into_iter().map(|x| row(x.device_id, Some(x.variable_id))).collect();
        },
        Some((d, None)) => if let Some(n) = p.items.by_id(d) {
            let (group, mine, room) = (p.group(d), kind(d), n.item_type == 8);
            let mut l: Vec<i64> = p.items.all().iter().filter(|x| if room { x.item_type == 8 } else { matches!(x.item_type, 6 | 7) }).map(|x| x.id).filter(|x| !group.contains(x) && p.group(*x)[0] == *x && kind(*x) == mine).collect();
            l.sort_by_cached_key(|x| p.names.device_path(*x).to_lowercase());
            fits = l.into_iter().map(|x| row(x, None)).collect();
        },
        None => {}
    }
    json!({ "used": used.into_iter().map(|((d, v), steps)| { let mut r = row(d, v); r["steps"] = json!(steps); r }).collect::<Vec<_>>(), "fits": fits })
}
fn go_over(l: &mut [Line], only: Option<Vec<i64>>, alone: bool, from: &str, to: &str, about: &dyn Fn(&Line) -> bool, other: &dyn Fn(&Line, i64) -> Option<Line>) -> AreaResult<String> {
    let (mut done, mut stay) = (0usize, 0usize);
    let mut todo: Vec<(&mut Line, bool)> = l.iter_mut().map(|s| (s, false)).collect();
    while let Some((s, inside)) = todo.pop() {
        let chosen = inside || only.as_ref().is_none_or(|o| o.contains(&s.id));
        if chosen && s.is_test() {
            let mut c = Cond::of(s);
            // An If with two conditions about it is one line.
            let (mut changed, mut left) = (false, false);
            for leaf in c.leaves_mut() {
                if !about(leaf) { continue }
                match other(leaf, IF) { Some(n) => { *leaf = Line { kind: IF, display: bare(&n.display), ..n }; changed = true } None => left = true }
            }
            done += usize::from(changed);
            stay += usize::from(left);
            if changed { put_test(s, &c)? }
        } else if chosen && s.kind == COMMAND && about(s) {
            match other(s, COMMAND) { Some(n) => { (s.device, s.display, s.xml) = (n.device, n.display, n.xml); done += 1 } None => stay += 1 }
        }
        todo.extend(s.steps.iter_mut().map(|x| (x, chosen && only.is_some() && !alone)));
    }
    let lines = |n: usize| if n == 1 { "1 line".to_string() } else { format!("{n} lines") };
    match (done, stay) {
        (0, 0) => Err(AreaError::bad_request(format!("No line here is about {from}."))),
        // Composer: "Cannot replace code item since the target differs in type."
        (0, _) => Err(AreaError::bad_request(format!("{to} cannot do what these lines tell {from} to do, so nothing was replaced."))),
        (_, 0) => Ok(format!("replace {from} with {to} in {}", lines(done))),
        _ => Ok(format!("replace {from} with {to} in {}; {} about it stay, {to} cannot do those", lines(done), lines(stay))),
    }
}

/// A line's sentence, cut short, for "Undo delete '...'".
fn said(p: &Proj, l: &Line) -> String {
    let t = step_text(l, &p.names);
    if t.chars().count() > 48 { t.chars().take(47).collect::<String>() + "\u{2026}" } else { t }
}
fn said_all(p: &Proj, l: &[Line]) -> String {
    let n: usize = l.iter().map(Line::count).sum();
    if n == 1 { said(p, &l[0]) } else { format!("{n} lines") }
}
pub fn new_line(p: &Proj, action: &Value) -> AreaResult<Line> {
    let b = build_from(p, action)?;
    Ok(Line::new(b.kind, b.device, b.display, b.xml))
}

fn update(p: &Proj, l: &mut [Line], step: i64, test: Option<i64>, action: &Value) -> AreaResult<String> {
    let new = new_line(p, action)?;
    let cur = find_mut(l, step).ok_or_else(gone)?;
    let what = |new: &Line| { let (a, b) = (said(p, cur), said(p, new)); if a == b { format!("change {a}") } else { format!("change {a} to {b}") } };
    let what = what(&new);
    if cur.is_test() && matches!(new.kind, IF | WHILE) {
        let mut c = Cond::of(cur);
        let n = c.leaves().len();
        if n > 1 && test.is_none() { return Err(AreaError::bad_request("This line has several conditions. Say which one to change (test: 0, 1, ...), or use set_condition.")) }
        let at = usize::try_from(test.unwrap_or(0)).unwrap_or(usize::MAX);
        let leaf = c.leaves_mut().into_iter().nth(at).ok_or_else(|| AreaError::not_found("That condition is no longer in this line."))?;
        *leaf = Line { kind: IF, display: bare(&new.display), ..new };
        put_test(cur, &c)?;
    } else if cur.kind == new.kind && matches!(cur.kind, COMMAND | COMMENT) {
        (cur.device, cur.display, cur.xml) = (new.device, new.display, new.xml);
    } else {
        return Err(AreaError::bad_request("A line keeps its kind when it is edited: a command stays a command, an If stays an If. Delete it and add the other kind instead."));
    }
    Ok(what)
}

// ------------------------------------------------------------------------------ conditions

pub fn cond_json(p: &Proj, c: &Cond) -> Value {
    match c {
        Cond::All(v) => json!({ "all": v.iter().map(|c| cond_json(p, c)).collect::<Vec<_>>() }),
        Cond::Any(v) => json!({ "any": v.iter().map(|c| cond_json(p, c)).collect::<Vec<_>>() }),
        Cond::One(l) => {
            let mut v = json!({ "device": l.device, "display": l.display, "xml": l.xml, "text": c.text(&p.names) });
            if let Some(a) = actions::action_of(p, IF, l.device, &l.display, &l.xml) { v["action"] = a }
            v
        }
    }
}
pub fn cond_from(p: &Proj, v: &Value) -> AreaResult<Cond> {
    for (key, all) in [("all", true), ("any", false)] {
        let Some(l) = v.get(key).and_then(Value::as_array) else { continue };
        let mut c: Vec<Cond> = l.iter().map(|x| cond_from(p, x)).collect::<AreaResult<_>>()?;
        return match c.len() { 0 => Err(AreaError::bad_request("A group of conditions is empty.")), 1 => Ok(c.remove(0)), _ => Ok(if all { Cond::All(c) } else { Cond::Any(c) }.flat()) };
    }
    if let Some(xml) = v.get("xml").and_then(Value::as_str) {
        let l = Line::new(IF, v.get("device").and_then(Value::as_i64).unwrap_or(0), bare(v.get("display").and_then(Value::as_str).unwrap_or("")), xml);
        if !crate::model::parse_cmdcond(xml).is_some_and(|c| c.tag == "deviceconditional") { return Err(AreaError::bad_request("One of the conditions is not a condition.")) }
        return Ok(Cond::One(l));
    }
    let l = new_line(p, v.get("action").ok_or_else(|| AreaError::bad_request("A condition is { all: [..] }, { any: [..] } or { action: {..} }."))?)?;
    if !l.is_test() { return Err(AreaError::bad_request("That is a command, not a condition.")) }
    Ok(Cond::One(Line { kind: IF, display: bare(&l.display), ..l }))
}
/// Write a condition into an If or While, keeping the ids of the tests that stay.
pub fn put_test(cur: &mut Line, c: &Cond) -> AreaResult<()> {
    let n = c.line(cur.kind).ok_or_else(|| AreaError::bad_request("The controller has no brackets, so this condition has to be written out in full, and that makes more than 64 groups. Split it over two Ifs, one inside the other."))?;
    (cur.device, cur.display, cur.xml, cur.expr) = (n.device, n.display, n.xml, n.expr);
    Ok(())
}

fn join(p: &Proj, l: &mut [Line], step: i64, how: &str, cond: &Value) -> AreaResult<String> {
    let all = match how.to_ascii_lowercase().as_str() { "and" => true, "or" => false, _ => return Err(AreaError::bad_request("join is \"and\" or \"or\".")) };
    let new = cond_from(p, cond)?;
    let cur = find_mut(l, step).ok_or_else(gone)?;
    if cur.kind == WHILE { return Err(AreaError::bad_request("A While tests one condition only — And / Or on a While is ignored when it runs. For a loop that checks more than one thing, put an If with a Break inside the While.")) }
    if !cur.is_test() { return Err(AreaError::bad_request("And / Or can only be added to an If.")) }
    let c = vec![Cond::of(cur), new];
    put_test(cur, &if all { Cond::All(c) } else { Cond::Any(c) }.flat())?;
    Ok(format!("add {} to the condition", if all { "And" } else { "Or" }))
}

fn condition(p: &Proj, l: &mut [Line], step: i64, v: &Value) -> AreaResult<String> {
    let c = cond_from(p, v)?;
    let cur = find_mut(l, step).ok_or_else(gone)?;
    if !cur.is_test() { return Err(AreaError::bad_request("Only an If or a While has a condition.")) }
    if cur.kind == WHILE && c.leaves().len() > 1 { return Err(AreaError::bad_request("A While tests one condition only. Use an If for And / Or, or put an If with a Break inside the While.")) }
    put_test(cur, &c)?;
    Ok("change the condition".into())
}

fn kind(l: &mut [Line], step: i64, to: &str) -> AreaResult<String> {
    let to = match to { "if" => IF, "while" => WHILE, _ => return Err(AreaError::bad_request("kind is \"if\" or \"while\".")) };
    let (up, at) = locate(l, step, 0).ok_or_else(gone)?;
    if to == WHILE && under(l, up).and_then(|s| s.get(at + 1)).is_some_and(|n| n.kind == ELSE) { return Err(AreaError::bad_request("This If has an Else, and a While cannot have one. Remove the Else first.")) }
    let cur = find_mut(l, step).ok_or_else(gone)?;
    if !cur.is_test() { return Err(AreaError::bad_request("Only an If can become a While, or the other way round.")) }
    if to == WHILE && !cur.expr.is_empty() { return Err(AreaError::bad_request("This If tests And / Or, and a While tests one condition only (And / Or on a While is ignored when it runs). Make it one condition first, or put an If with a Break inside the While.")) }
    let c = Cond::of(cur);
    cur.kind = to;
    put_test(cur, &c)?;
    Ok(if to == IF { "turn While into If" } else { "turn If into While" }.into())
}

// ------------------------------------------------------------------------------ lines

fn enable(p: &Proj, l: &mut [Line], ids: Vec<i64>, on: bool) -> AreaResult<String> {
    for id in &ids { find_mut(l, *id).ok_or_else(gone)?.enabled = on }
    let what = if ids.len() == 1 { said(p, have(l, ids[0])?) } else { format!("{} lines", ids.len()) };
    Ok(format!("{} {what}", if on { "enable" } else { "disable" }))
}

fn shift(p: &Proj, l: &mut Vec<Line>, ids: Vec<i64>, parent: i64, before: i64) -> AreaResult<String> {
    let set: HashSet<i64> = ids.iter().copied().collect();
    for id in &ids {
        let me = have(l, *id)?;
        if parent != 0 && me.contains(parent) { return Err(AreaError::bad_request("A line cannot be moved inside itself.")) }
        if me.kind == ELSE {
            let (up, at) = locate(l, *id, 0).ok_or_else(gone)?;
            let mine = at.checked_sub(1).and_then(|i| under(l, up).and_then(|s| s.get(i))).map_or(0, |i| i.id);
            if !set.contains(&mine) { return Err(AreaError::bad_request("An Else moves with its If. Move the If instead.")) }
        }
    }
    // The line to stand before may be one that moves itself: then the next one that stays.
    let sib = under(l, parent).ok_or_else(gone)?;
    let mut before = before;
    if before != 0 {
        let at = sib.iter().position(|s| s.id == before).ok_or_else(|| AreaError::not_found("The line to insert before is not at that place in the script. Read the script again."))?;
        before = (at..sib.len()).find(|i| !(set.contains(&sib[*i].id) || *i > 0 && sib[*i].kind == ELSE && set.contains(&sib[*i - 1].id))).map_or(0, |i| sib[i].id);
    }
    let moved = take(l, &set);
    let what = format!("move {}", said_all(p, &moved));
    insert(l, parent, before, moved)?;
    Ok(what)
}

/// Some lines of a script with everything in them, an If with its Else, without their ids.
pub fn picked(source: &[Line], ids: &[i64]) -> AreaResult<Vec<Line>> {
    for id in ids { have(source, *id)?; }
    let mut out = take(&mut source.to_vec(), &ids.iter().copied().collect());
    // An Else alone is nothing.
    let mut last = 0;
    out.retain(|l| { let keep = l.kind != ELSE || last == IF; last = l.kind; keep });
    if out.is_empty() { return Err(AreaError::bad_request("An Else is copied with its If. Copy the If instead.")) }
    Ok(script::without_ids(&out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::fake::Fake;

    /// One edit, worked out and brought onto a pretend controller. The outline of what is there then.
    async fn go(p: &Proj, f: &Fake, op: &str, a: Value) -> AreaResult<String> {
        fn outline(l: &[Line]) -> String { l.iter().map(|l| { let i = outline(&l.steps); let k = match l.kind { IF => "if", WHILE => "while", ELSE => "else", _ => "do" }; if i.is_empty() { format!("{k}{}", l.id) } else { format!("{k}{}({i})", l.id) } }).collect::<Vec<_>>().join(" ") }
        let old = f.lines.lock().unwrap().clone();
        let mut want = old.clone();
        work(p, &mut want, op, &Args::new(a), vec![])?;
        script::apply(f, &old, &want).await.map(|d| outline(&d.now))
    }
    #[tokio::test]
    async fn the_else_is_made_on_the_way() {
        let (p, f) = (crate::sample::house(0), Fake::default());
        let act = |device: i64, key: &str| json!({ "device": device, "key": key });
        assert_eq!(go(&p, &f, "add_step", json!({ "action": act(50, "cond:IS_LOCKED") })).await.unwrap(), "if1");
        assert_eq!(go(&p, &f, "add_step", json!({ "action": act(21, "cmd:ON") })).await.unwrap(), "if1 do2");
        // Several conditions at once are one line.
        let g = Fake::default();
        assert_eq!(go(&p, &g, "add_step", json!({ "condition": { "any": [{ "all": [{ "action": act(50, "cond:IS_LOCKED") }, { "action": act(21, "cond:LOAD_ON") }] }] } })).await.unwrap(), "if1");
        assert_eq!(g.lines.lock().unwrap()[0].expr.len(), 2);
        // A While tests one condition only: And / Or on a While is refused (it is ignored at run time).
        assert!(go(&p, &g, "add_step", json!({ "loop": true, "condition": { "any": [{ "action": act(50, "cond:IS_LOCKED") }, { "action": act(21, "cond:LOAD_ON") }] } })).await.is_err());
        // A single-condition While is fine.
        assert_eq!(go(&p, &g, "add_step", json!({ "loop": true, "condition": { "action": act(50, "cond:IS_LOCKED") } })).await.unwrap(), "if1 while4");
        // An old line moves into an Else that was not there, and keeps its number.
        assert_eq!(go(&p, &f, "move_step", json!({ "step": 2, "parent": 1, "otherwise": true })).await.unwrap(), "if1 else3(do2)");
        // The second one goes into the same Else, before the first.
        assert_eq!(go(&p, &f, "add_step", json!({ "parent": 1, "before": 2, "otherwise": true, "action": act(41, "cmd:OFF") })).await.unwrap(), "if1 else3(do4 do2)");
        // A new line right into a new Else, with another line behind the If.
        assert_eq!(go(&p, &f, "add_step", json!({ "action": act(50, "cond:IS_LOCKED") })).await.unwrap(), "if1 else3(do4 do2) if5");
        assert_eq!(go(&p, &f, "add_step", json!({ "action": act(21, "cmd:OFF") })).await.unwrap(), "if1 else3(do4 do2) if5 do6");
        assert_eq!(go(&p, &f, "add_step", json!({ "parent": 5, "otherwise": true, "action": act(41, "cmd:ON") })).await.unwrap(), "if1 else3(do4 do2) if5 else7(do8) do6");
        assert!(go(&p, &f, "move_step", json!({ "step": 5, "parent": 5, "otherwise": true })).await.is_err(), "not into itself");
        assert!(go(&p, &f, "add_step", json!({ "parent": 6, "otherwise": true, "action": act(41, "cmd:ON") })).await.is_err(), "a command has no Else");
    }
    /// A driver that was deleted leaves lines behind that name only its number. They can be pointed at another device.
    #[test]
    fn a_line_of_a_gone_device_finds_a_new_one() {
        let p = crate::sample::house(0);
        let gone = |l: Line| Line { device: 999, ..l };
        let line = |v: Value| new_line(&p, &v).unwrap();
        let mut l = vec![
            Line { id: 1, ..gone(line(json!({ "device": 21, "key": "cmd:ON" }))) },
            Line { id: 2, steps: vec![Line { id: 3, ..gone(line(json!({ "device": 21, "key": "cmd:OFF" }))) }], ..gone(line(json!({ "device": 21, "key": "cond:LOAD_ON" }))) },
            Line { id: 4, ..gone(line(json!({ "device": 50, "key": "cmd:LOCK" }))) },
        ];
        let v = replace_list(&p, &l, Some((999, None)));
        assert_eq!((&v["used"][0]["name"], &v["used"][0]["gone"], &v["used"][0]["steps"]), (&json!("Missing device 999"), &json!(true), &json!([1, 2, 3, 4])));
        let fits: Vec<i64> = v["fits"].as_array().unwrap().iter().map(|x| x["device"].as_i64().unwrap()).collect();
        assert!(fits.contains(&41) && fits.last() == Some(&50), "those that can do most of it first, and nothing that can do none of it: {fits:?}");
        let run = |l: &mut Vec<Line>, v: Value| work(&p, l, "replace_device", &Args::new(v), vec![]);
        assert!(run(&mut l.clone(), json!({ "find": 999, "with": 998 })).is_err());
        assert_eq!(run(&mut l, json!({ "find": 999, "with": 41 })).unwrap(), "replace Missing device 999 with Hall->Lights in 3 lines; 1 line about it stay, Hall->Lights cannot do those");
        assert_eq!((l[0].device, l[1].device, l[1].steps[0].device, l[2].device), (41, 41, 41, 999));
        // A variable that was deleted.
        let mut l = vec![Line { id: 1, ..line(json!({ "device": 100_001, "variable": 325, "key": "var.add", "values": { "value": 1 } })) }];
        l[0].xml = l[0].xml.replace("325", "777");
        let v = replace_list(&p, &l, Some((100_001, Some(777))));
        assert_eq!(v["used"][0]["name"], "Missing variable 777");
        assert!(v["fits"].as_array().unwrap().iter().any(|x| x["variable"] == 326) && !v["fits"].as_array().unwrap().iter().any(|x| x["variable"] == 324), "a number, not a yes or no: {v}");
        run(&mut l, json!({ "find": 100_001, "find_variable": 777, "with": 100_001, "with_variable": 326 })).unwrap();
        assert!(l[0].xml.contains("326"));
    }
    /// "A Delay cannot be stopped. A timer can": the lines go over only where it is the same afterwards.
    #[test]
    fn a_timer_takes_the_place_of_a_long_delay() {
        let p = crate::sample::house(0);
        let line = |id: i64, v: Value| Line { id, ..new_line(&p, &v).unwrap() };
        let on = |id| line(id, json!({ "device": 21, "key": "cmd:ON" }));
        let off = |id| line(id, json!({ "device": 21, "key": "cmd:OFF" }));
        let wait = |id| line(id, json!({ "device": 0, "key": "flow.delay", "values": { "amount": 5, "unit": "minutes" } }));
        let test = |id, steps| Line { steps, ..line(id, json!({ "device": 50, "key": "cond:IS_LOCKED" })) };
        let old = vec![on(1), test(2, vec![wait(3), off(4)])];
        let w = crate::check::warnings(&p, 100_001, 324, &old);
        assert_eq!(w.iter().find(|w| w["short"] == "long delay").unwrap()["delay"], json!({ "ms": 300_000, "lines": 1 }));
        let (now, then, what) = onto_timer(&p, &old, &[on(9)], 3, 5).unwrap();
        assert_eq!(now[1].steps.len(), 1);
        assert!(step_text(&now[1].steps[0], &p.names).contains("Hall Timer") && now[1].steps[0].xml.contains("RestartTimer"), "{:?}", now[1].steps[0]);
        assert_eq!((then.len(), then[0].id, step_text(&then[1], &p.names)), (2, 9, step_text(&off(0), &p.names)));
        assert!(what.contains("Turn off"), "{what}");
        // Something runs after the block, it goes round, or nothing waits: no.
        for bad in [vec![test(2, vec![wait(3), off(4)]), on(5)], vec![Line { kind: WHILE, ..test(2, vec![wait(3), off(4)]) }], vec![off(1), wait(3)]] {
            assert!(onto_timer(&p, &bad, &[], 3, 5).is_err());
            assert!(crate::check::warnings(&p, 100_001, 324, &bad).iter().all(|w| w["delay"].is_null()));
        }
    }
}
