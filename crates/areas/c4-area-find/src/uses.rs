//! Where something is used, and what is wrong with the programming.

use crate::model::{flat, refs, Line, Ref, World, CONTROL, VARIABLES};
use c4_ctx::c4_core::decode::{self, Binding};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// What was asked about: exactly one of these arguments.
pub fn target(a: &Args) -> AreaResult<Ref> {
    if let Some(v) = a.opt_i64("variable")? { return Ok(Ref::Var(a.i64_or("device", VARIABLES)?, v)) }
    for (k, f) in [("device", Ref::Item as fn(i64) -> Ref), ("scene", Ref::Scene), ("timer", Ref::Timer), ("macro", Ref::Macro), ("schedule", Ref::Schedule), ("push", Ref::Push), ("email", Ref::Email), ("announcement", Ref::Announcement)] {
        if let Some(i) = a.opt_i64(k)? { return Ok(f(i)) }
    }
    Err(AreaError::bad_request("Say what to look for: device, variable, scene, timer, macro, schedule, push, email or announcement."))
}

pub fn kind_word(k: i64) -> &'static str { match k { 2 => "if", 3 => "while", 4 => "else", 5 => "comment", _ => "command" } }
fn plural(n: usize, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {many}") } }

pub async fn bindings(ctx: &Ctx) -> AreaResult<Arc<Vec<Binding>>> {
    ctx.cached("find:bindings", Duration::from_secs(20), || async { Ok(decode::bindings(&ctx.director().await?.get_bindings().await?.check()?.root)) }).await
}

/// The stored state of the agents this program has no page for, by agent id.
async fn agent_states(ctx: &Ctx, w: &World) -> AreaResult<Arc<HashMap<i64, Element>>> {
    let known = [w.agents.lighting, w.agents.scheduler, w.agents.timer, w.agents.macros];
    let agents: HashSet<i64> = w.items.of_type(9).iter().map(|n| n.id).filter(|i| !known.contains(&Some(*i))).collect();
    ctx.cached("find:states", Duration::from_secs(60), || async move {
        let r = ctx.director().await?.get_items(None).await?.check()?;
        let mut out = HashMap::new();
        for i in r.root.iter("item") {
            let Some(id) = i.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()).filter(|i| agents.contains(i)) else { continue };
            if let Some(e) = i.child_text("state").and_then(|t| Element::parse(t.trim()).ok()) { out.insert(id, e); }
        }
        Ok(out)
    }).await
}

/// A device or room is named in an agent's own data: `<device_id>31</device_id>` and the like.
fn named_in(e: &Element, ids: &HashSet<i64>) -> bool {
    let says = |n: &str| { let n = n.to_ascii_lowercase(); n.contains("device") || n.contains("room") };
    e.descendants().any(|x| {
        says(&x.name) && x.children.is_empty() && x.text.split(',').any(|t| t.trim().parse().is_ok_and(|i| ids.contains(&i)))
            || x.attrs.iter().any(|(k, v)| says(k) && v.trim().parse().is_ok_and(|i| ids.contains(&i)))
    })
}

/// Is this end of a connection a use of what was asked about? `own`: the device the connection starts at, with its
/// parts. A device is joined to its own parts for as long as it is there: that is no use of it (it showed as "3
/// connections" for one real one). And a cable between two things that are both asked about is told from one end.
pub fn is_a_use(own: &[i64], asked: &HashSet<i64>, from: (i64, i64), to: (i64, i64)) -> bool {
    !own.contains(&to.0) && !(asked.contains(&to.0) && to < from)
}

pub struct Uses { pub scripts: Vec<Value>, pub connections: Vec<Value>, pub scenes: Vec<Value>, pub agents: Vec<Value>, pub ids: Vec<i64> }

pub async fn collect(ctx: &Ctx, w: &World, want: Ref, inside: bool) -> AreaResult<Uses> {
    let ids: Vec<i64> = match want { Ref::Item(i) if inside => w.inside(i), Ref::Item(i) => w.parts(i), _ => vec![] };
    let set: HashSet<i64> = ids.iter().copied().collect();
    let mut out = Uses { scripts: vec![], connections: vec![], scenes: vec![], agents: vec![], ids };
    for e in w.code.iter().filter(|e| !e.steps.is_empty()) {
        let row = |step: Option<(usize, &Line)>, how: &str| json!({
            "device": e.device_id, "event": e.event_id, "title": w.title(e.device_id, e.event_id), "how": how,
            "step": step.map(|(_, s)| s.id), "text": step.map(|(i, s)| w.line(e, i, s)), "kind": step.map(|(_, s)| kind_word(s.kind)), "enabled": step.is_none_or(|(_, s)| s.enabled),
        });
        let owns = match want { Ref::Item(_) => set.contains(&e.device_id), r => w.agents.owner(e.device_id, e.event_id) == Some(r) };
        if owns { out.scripts.push(row(None, "event")) }
        for (i, (_, s)) in flat(&e.steps).into_iter().enumerate() {
            let hit: Vec<Ref> = refs(s, &w.agents).into_iter().filter(|r| World::hits(*r, want, &set)).collect();
            if hit.is_empty() { continue }
            let how = if hit.contains(&Ref::Item(s.device)) { "acts on it" } else if s.kind == 1 { "uses it" } else { "tests it" };
            out.scripts.push(row(Some((i, s)), if s.kind != 1 { "tests it" } else { how }));
        }
    }
    if let Ref::Item(_) = want {
        for b in bindings(ctx).await?.iter().filter(|b| set.contains(&b.device_id) && !b.bound.is_empty()) {
            let own = w.parts(b.device_id);
            for o in b.bound.iter().filter(|o| is_a_use(&own, &set, (b.device_id, b.binding_id), (o.device_id, o.binding_id))) {
                out.connections.push(json!({ "device": b.device_id, "binding": b.binding_id, "name": b.name, "provider": b.provider, "class": o.classes.first().or(b.classes.first().map(|c| &c.class)), "to": w.name(Ref::Item(o.device_id)), "to_device": o.device_id, "to_binding": o.binding_id, "to_name": o.name }))
            }
        }
        for s in &w.lists.scenes {
            if s["member_ids"].as_array().into_iter().flatten().any(|m| m.as_i64().is_some_and(|m| set.contains(&m))) { out.scenes.push(json!({ "scene": s["scene_id"], "name": s["name"] })) }
        }
        // Best effort: this is a look into data of agents that differ from version to version.
        if let Ok(states) = agent_states(ctx, w).await {
            let mut hit: Vec<_> = states.iter().filter(|(id, e)| !set.contains(id) && named_in(e, &set)).map(|(id, _)| *id).collect();
            hit.sort_unstable();
            for id in hit { out.agents.push(json!({ "agent": id, "name": w.name(Ref::Item(id)) })) }
        }
    }
    Ok(out)
}

pub async fn uses(ctx: &Ctx, a: &Args) -> AreaResult {
    let want = target(a)?;
    let w = World::load(ctx).await?;
    if w.exists(want) == Some(false) && !a.bool_or("missing", false)? { return Err(AreaError::not_found(format!("{} is not in the project.", w.name(want)))) }
    let u = collect(ctx, &w, want, a.bool_or("inside", false)?).await?;
    let own = u.scripts.iter().filter(|r| r["how"] == "event").count();
    let steps = u.scripts.len() - own;
    let mut lose = Vec::new();
    if own > 0 { lose.push(plural(own, "script that runs on its events", "scripts that run on its events")) }
    if steps > 0 { lose.push(plural(steps, "line in a script", "lines in scripts")) }
    if !u.connections.is_empty() { lose.push(plural(u.connections.len(), "connection", "connections")) }
    if !u.scenes.is_empty() { lose.push(plural(u.scenes.len(), "lighting scene", "lighting scenes")) }
    Ok(json!({ "name": w.name(want), "ids": u.ids, "scripts": u.scripts, "connections": u.connections, "scenes": u.scenes, "agents": u.agents, "count": own + steps + u.connections.len() + u.scenes.len() + u.agents.len(), "lose": lose }))
}

/// Words in any order, in sentences, steps, and the names of everything.
pub async fn search(ctx: &Ctx, a: &Args) -> AreaResult {
    let text = a.str("text")?.to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() { return Err(AreaError::bad_request("Type what to look for.")) }
    let limit = a.i64_or("limit", 300)?.clamp(1, 5000) as usize;
    let w = World::load(ctx).await?;
    let hit = |s: &str| fits(s, &words);
    let (mut scripts, mut things) = (Vec::new(), Vec::new());
    for e in w.code.iter().filter(|e| !e.steps.is_empty()) {
        let title = w.title(e.device_id, e.event_id);
        if hit(&title) { scripts.push(json!({ "device": e.device_id, "event": e.event_id, "title": title, "step": null, "text": null, "how": "event", "enabled": true })) }
        for (i, (_, s)) in flat(&e.steps).into_iter().enumerate() {
            let line = w.line(e, i, s);
            if hit(&line) || hit(&s.command()) || turns_off(s) && hit(&format!("{line} off")) { scripts.push(json!({ "device": e.device_id, "event": e.event_id, "title": title, "step": s.id, "text": line, "kind": kind_word(s.kind), "how": "step", "enabled": s.enabled })) }
        }
    }
    for n in w.items.all().into_iter().filter(|n| n.item_type != 6 || n.children.iter().all(|c| c.item_type != 7)) {
        let name = w.name(Ref::Item(n.id));
        if hit(&format!("{name} {} {}", n.id, n.driver_file.as_deref().unwrap_or(""))) { things.push(json!({ "kind": c4_ctx::item_type_name(n.item_type), "device": n.id, "name": name })) }
    }
    for v in w.vars.iter().filter(|v| v.device_id == VARIABLES || !v.hidden) { let r = Ref::Var(v.device_id, v.variable_id); if hit(&w.name(r)) { things.push(json!({ "kind": "variable", "device": v.device_id, "variable": v.variable_id, "name": w.name(r) })) } }
    for (list, kind, key) in [(&w.lists.scenes, "scene", "scene_id"), (&w.lists.timers, "timer", "id"), (&w.lists.schedules, "schedule", "event_id")] {
        for v in list { let n = v["name"].as_str().unwrap_or(""); if hit(n) { things.push(json!({ "kind": kind, kind: v[key], "name": n })) } }
    }
    for (i, n) in &w.lists.macros { if hit(n) { things.push(json!({ "kind": "macro", "macro": i, "name": n })) } }
    for (list, kind) in [(&w.lists.pushes, "push"), (&w.lists.emails, "email"), (&w.lists.announcements, "announcement")] {
        for (i, n) in list { if hit(n) { things.push(json!({ "kind": kind, kind: i, "name": n })) } }
    }
    let (ns, nt) = (scripts.len(), things.len());
    scripts.truncate(limit);
    things.truncate(limit);
    Ok(json!({ "scripts": scripts, "things": things, "script_count": ns, "thing_count": nt }))
}

/// Every word is in the text, in any order. "off" and "on" are words of their own: they stand inside Office and Front too.
fn fits(text: &str, words: &[&str]) -> bool {
    let t = text.to_lowercase();
    words.iter().all(|x| if matches!(*x, "on" | "off") { t.split(|c: char| !c.is_alphanumeric()).any(|w| w == *x) } else { t.contains(x) })
}
/// A line that takes a light to 0 turns it off, whatever its sentence says.
fn turns_off(s: &Line) -> bool {
    if !matches!(s.command().as_str(), "RAMP_TO_LEVEL" | "SET_LEVEL" | "SET_BRIGHTNESS_TARGET") { return false }
    let Ok(e) = Element::parse(&s.xml) else { return false };
    let zero = e.iter("param").any(|p| p.child_text("name").is_some_and(|n| n.trim() == "LEVEL") && p.find_text("value/static").or_else(|| p.child_text("value")).is_some_and(|v| v.trim().parse::<f64>() == Ok(0.0)));
    zero
}

/// Everything with a name that programming uses, and how often.
pub async fn lists(ctx: &Ctx) -> AreaResult {
    let w = World::load(ctx).await?;
    // How many places: a step that names a thing twice counts once.
    let mut n: HashMap<Ref, usize> = HashMap::new();
    let mut own: HashMap<Ref, usize> = HashMap::new();
    for e in w.code.iter().filter(|e| !e.steps.is_empty()) {
        if let Some(r) = w.agents.owner(e.device_id, e.event_id) { *own.entry(r).or_default() += e.count_steps() }
        for (_, s) in flat(&e.steps) { for r in refs(s, &w.agents) { *n.entry(r).or_default() += 1 } }
    }
    let count = |r: Ref| json!({ "uses": n.get(&r).copied().unwrap_or(0), "steps": own.get(&r).copied().unwrap_or(0) });
    let with = |mut v: Value, r: Ref| { let c = count(r); v["uses"] = c["uses"].clone(); v["steps"] = c["steps"].clone(); v };
    let var = |v: &decode::Variable| with(json!({ "device": v.device_id, "id": v.variable_id, "name": v.name, "type": v.var_type, "value": v.value.chars().take(200).collect::<String>(), "readonly": v.readonly, "description": v.description }), Ref::Var(v.device_id, v.variable_id));
    let id = |v: &Value, k: &str| v[k].as_i64().unwrap_or(0);
    let mut unknown = w.lists.unknown.clone();
    if w.agents.macros.is_none() { unknown.push("macro") }
    let told = |l: &[(i64, String)], f: fn(i64) -> Ref| l.iter().map(|(i, n)| with(json!({ "id": i, "name": n }), f(*i))).collect::<Vec<_>>();
    Ok(json!({
        "variables": w.vars.iter().filter(|v| v.device_id == VARIABLES).map(var).collect::<Vec<_>>(),
        "timers": w.lists.timers.iter().map(|t| with(json!({ "id": t["id"], "name": t["name"], "interval_ms": t["interval_ms"], "repeating": t["repeating"], "state": t["state"] }), Ref::Timer(id(t, "id")))).collect::<Vec<_>>(),
        "scenes": w.lists.scenes.iter().map(|t| with(json!({ "id": t["scene_id"], "name": t["name"] }), Ref::Scene(id(t, "scene_id")))).collect::<Vec<_>>(),
        "schedules": w.lists.schedules.iter().filter(|t| t["hidden"] != true).map(|t| with(json!({ "id": t["event_id"], "name": t["name"], "enabled": t["enabled"], "creator": t["creator"] }), Ref::Schedule(id(t, "event_id")))).collect::<Vec<_>>(),
        "macros": w.lists.macros.iter().map(|(i, n)| with(json!({ "id": i, "name": n }), Ref::Macro(*i))).collect::<Vec<_>>(),
        "pushes": told(&w.lists.pushes, Ref::Push), "emails": told(&w.lists.emails, Ref::Email), "announcements": told(&w.lists.announcements, Ref::Announcement),
        "push_agent": w.agents.push, "email_agent": w.agents.email, "announcement_agent": w.agents.announcements,
        "macros_agent": w.agents.macros, "timer_agent": w.agents.timer, "scenes_agent": w.agents.lighting, "scheduler_agent": w.agents.scheduler, "unknown": unknown,
    }))
}

fn has_delay(s: &Line) -> bool { s.steps.iter().any(|c| c.device == CONTROL && c.command() == "DELAY" || has_delay(c)) }
fn delay_ms(s: &Line) -> Option<i64> {
    if s.device != CONTROL || s.command() != "DELAY" { return None }
    let e = Element::parse(&s.xml).ok()?;
    let p = e.iter("param").next()?;
    p.find_text("value/static").or_else(|| p.child_text("value")).unwrap_or(&p.text).trim().parse().ok()
}

/// What is broken for certain (`error`) and what is probably not what was meant (`warning`).
pub async fn problems(ctx: &Ctx) -> AreaResult {
    let w = World::load(ctx).await?;
    let mut out: Vec<Value> = Vec::new();
    for e in w.code.iter().filter(|e| !e.steps.is_empty()) {
        let title = w.title(e.device_id, e.event_id);
        let mut add = |level: &str, what: &str, step: Option<(usize, &Line)>, why: String| out.push(json!({ "level": level, "what": what, "device": e.device_id, "event": e.event_id, "title": title, "step": step.map(|s| s.1.id), "text": step.map(|(i, s)| w.line(e, i, s)), "why": why }));
        if e.device_id != VARIABLES && w.items.by_id(e.device_id).is_none() { add("error", "missing", None, "The device of this script is no longer in the project, so it never runs.".into()) }
        else if let Some(r) = w.agents.owner(e.device_id, e.event_id) { if w.exists(r) == Some(false) { add("error", "missing", None, format!("{} is gone, so this script never runs.", w.name(r))) } }
        let all = flat(&e.steps);
        for (i, (_, s)) in all.iter().enumerate() {
            for r in refs(s, &w.agents) { if w.exists(r) == Some(false) { add("error", "missing", Some((i, s)), format!("{} is no longer in the project.", w.name(r))) } }
            if s.kind == 3 && !has_delay(s) { add("warning", "loop", Some((i, s)), "This loop has no delay in it. It can keep the controller busy until it hangs.".into()) }
            if matches!(s.kind, 2 | 3) && s.steps.is_empty() { add("warning", "empty", Some((i, s)), "Nothing is inside it, so it does nothing. What stands below it at the same level always runs.".into()) }
            if let Some(ms) = delay_ms(s).filter(|ms| *ms > 60_000) { add("warning", "delay", Some((i, s)), format!("A delay of {} minutes cannot be canceled. A timer can.", ms / 60_000)) }
            if s.kind == 1 && e.device_id == VARIABLES && s.device == VARIABLES && s.xml.contains(&format!("owneriditem=\"{}\"", e.event_id)) { add("warning", "itself", Some((i, s)), "It changes the variable that started this script, so it can start itself again.".into()) }
        }
        // What comes after a Stop or a Break at the same level.
        fn after(steps: &[Line], found: &mut Vec<i64>) {
            if let Some(i) = steps.iter().position(|s| s.enabled && s.device == CONTROL && matches!(s.command().as_str(), "RETURN" | "BREAK")) { if let Some(n) = steps.get(i + 1) { found.push(n.id) } }
            for s in steps { after(&s.steps, found) }
        }
        let mut found = Vec::new();
        after(&e.steps, &mut found);
        for id in found { if let Some((i, (_, s))) = all.iter().enumerate().find(|(_, (_, s))| s.id == id) { add("warning", "never", Some((i, s)), "A Stop or Break stands above it at the same level, so this never runs.".into()) } }
    }
    let errors = out.iter().filter(|p| p["level"] == "error").count();
    out.sort_by_key(|p| p["level"] != "error");
    Ok(json!({ "errors": errors, "warnings": out.len() - errors, "scripts": w.code.iter().filter(|e| !e.steps.is_empty()).count(), "problems": out, "unknown": w.lists.unknown }))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The page's own example found the Cans of the Office and none of the lines that turn Cans off.
    #[test]
    fn off_is_a_word_and_a_level_of_nothing() {
        assert!(!fits("Office->Cans", &["cans", "off"]) && fits("Turn off Office->Cans", &["cans", "off"]) && fits("Bathroom Fan", &["room"]) && !fits("Front Door", &["on"]));
        let s = |c: &str, v: &str| Line { xml: format!("<devicecommand><command>{c}</command><params><param><name>LEVEL</name><value type=\"INTEGER\"><static>{v}</static></value></param><param><name>RATE</name><value type=\"INTEGER\"><static>0</static></value></param></params></devicecommand>"), ..Default::default() };
        assert!(turns_off(&s("SET_BRIGHTNESS_TARGET", "0")) && !turns_off(&s("SET_BRIGHTNESS_TARGET", "40")) && !turns_off(&s("SET_VOLUME_LEVEL", "0")));
    }
    #[test]
    fn reads_the_length_of_a_delay() {
        let s = |x: &str| Line { device: CONTROL, xml: x.into(), ..Default::default() };
        assert_eq!(delay_ms(&s("<devicecommand><command>DELAY</command><params><param><name>time</name><value type=\"INT\"><static>300000</static></value></param></params></devicecommand>")), Some(300_000));
        assert_eq!(delay_ms(&s("<devicecommand><command>DELAY</command></devicecommand>")), None);
    }
    /// Seen by the judge: Sconces showed "3 connections" for the one cable it has.
    #[test]
    fn a_device_joined_to_its_own_part_is_not_a_use() {
        // Device 33 with its light part 34; the light is on keypad 50, button 301.
        let asked = HashSet::from([33, 34]);
        assert!(!is_a_use(&[33, 34], &asked, (33, 5001), (34, 5001)), "the device to its own part");
        assert!(!is_a_use(&[34, 33], &asked, (34, 5001), (33, 5001)), "and the part to its device");
        assert!(is_a_use(&[34, 33], &asked, (34, 300), (50, 301)), "the keypad button is a real use");
        // A room with two devices that are joined to each other: one cable, told once.
        let room = HashSet::from([33, 34, 50, 51]);
        let ends = [((34, 300), (51, 301), vec![34, 33]), ((51, 301), (34, 300), vec![51, 50])];
        assert_eq!(ends.iter().filter(|(from, to, own)| is_a_use(own, &room, *from, *to)).count(), 1);
    }
    #[test]
    fn looks_into_agent_data_by_name_not_by_number() {
        let e = Element::parse("<state><count>31</count><rooms><room_id>19</room_id></rooms><x device=\"40\"/></state>").unwrap();
        assert!(!named_in(&e, &[31].into()));
        assert!(named_in(&e, &[19].into()) && named_in(&e, &[40].into()));
    }
}
