//! The plan of a move: what will happen, in words, before anything does. Nothing here changes anything.
use crate::look::{self, Controller, Moves, System};
use crate::state::{Saved, Side, Step, Whole};
use crate::wires::{self, At};
use crate::zigbee::{self, Mesh};
use crate::{ask, rules};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

pub struct Plan { pub saved: Saved, /** Why it cannot be done. */ pub why_not: Option<String>, pub registered: String }

fn step(key: &str, title: &str, does: String) -> Step { Step { key: key.into(), title: title.into(), does, ..Default::default() } }
fn side(c: &Controller) -> Side { Side { id: c.id, name: c.name.clone(), model: c.model(), kind: c.kind.clone(), address: c.address.clone(), version: rules::short(c.version()), main: c.main, uuid: String::new(), timezone: c.told.as_ref().map(|t| t.timezone.clone()).unwrap_or_default() } }

/// The steps, for what is moved.
pub fn steps(s: &Saved, registered: &str) -> Vec<Step> {
    let (o, n, m) = (&s.old.name, &s.new.name, s.moves);
    let mut v = vec![step("backup", "Back up the project", "Makes a whole backup on this computer and checks it. Nothing is changed.".into())];
    if m.project {
        let account = match registered { "yes" => format!("{o} is registered. You unregister it yourself, in Tools > Account Services or in OvrC. The move waits for you."), "no" => format!("{o} is not registered, so there is nothing to do."), _ => format!("Whether {o} is registered cannot be told. The move stops here and asks you.") };
        v.push(step("unregister", "Unregister the old controller", account));
        v.push(step("clear", "Clear the old controller", format!("Takes the project off {o}. The house stops working here, until the new controller runs.")));
        v.push(step("stop_old", "Stop the old Director", format!("Turns the Director of {o} off, so that two do not run the same house.")));
        v.push(step("start_new", "Start the new Director", format!("Turns the Director of {n} on and waits until it answers, {} minutes at the most.", s.wait)));
        v.push(step("connect", "Connect to the new controller", format!("This program connects to {n} at {}.", s.new.address)));
        v.push(step("restore", "Put the project on the new controller", format!("Puts the backup on {n}, reads the project back and compares it.")));
        v.push(step("register", "Register the new controller", format!("You register {n} yourself, with a new code or in OvrC. The rest does not wait for it.")));
    }
    if m.wires {
        let n_ = s.wires.iter().filter(|w| w.at == At::Old).count();
        v.push(step("wires", "Move the connections", if n_ == 0 { "There is no connection to move.".into() } else { format!("Moves {} from {o} to {n}, one after the other, each read back.", many(n_, "connection")) }));
    }
    if m.zigbee {
        v.push(step("zigbee", "Move the Zigbee network", match s.mesh {
            Mesh::Classic => format!("Moves the Zigbee network from {o} to {n} and looks that it is the same one."),
            Mesh::Three => "It is a Zigbee 3 network. This program cannot move it: you do it with Composer Pro, and the report says how.".into(),
            Mesh::None => format!("{o} runs no Zigbee network, so there is nothing to do."),
            Mesh::Unknown => format!("Whether {o} runs a Zigbee network cannot be told. The report says how to look and how to move it."),
        }));
    }
    v.push(step("proof", "Look at the result", "Reads both controllers once more and writes the report.".into()));
    v
}
pub fn many(n: usize, one: &str) -> String { format!("{n} {one}{}", if n == 1 { "" } else { "s" }) }

fn warnings(s: &System, old: &Controller, new: &Controller, m: Moves, mesh: Mesh) -> Vec<String> {
    let mut w = vec![];
    if m.project {
        w.push("The house does not work from the moment the old controller is cleared until the new one runs. Plan an hour.".into());
        w.push("Phones and touch screens keep looking for the old controller until it is unregistered and the new one is registered.".into());
        if new.service("director") == Some(true) { w.push(format!("{} runs a Director already. What is on it is replaced; a backup of it is made first.", new.name)) }
        let (a, b) = (old.told.as_ref().map_or("", |t| &t.timezone), new.told.as_ref().map_or("", |t| &t.timezone));
        if a != b && !a.is_empty() && !b.is_empty() { w.push(format!("{} is set to another time zone. It restarts by itself once the project is on it, which takes some minutes longer.", new.name)) }
    }
    if m.zigbee && mesh != Mesh::None { w.push("Check some Zigbee devices at the end. A device that stays offline has to be identified again.".into()) }
    if m.wires { w.push("Plug the cables themselves over too: this moves the connections in the project, not the wires in the rack.".into()) }
    w.push(format!("Programming that uses a port, relay or contact of {} itself is not changed. Find > Where Used shows it.", old.name));
    if new.offline && new.told.is_some() { w.push(format!("The project shows {} as offline, although it answers.", new.name)) }
    if !s.old_ones.is_empty() { w.push(format!("These old controllers keep Advanced Audio away from the project: {}.", s.old_ones.join(", "))) }
    w
}

/// `from` and `to` are the driver items. Everything is read now.
pub async fn make(ctx: &Ctx, a: &Args) -> AreaResult<Plan> {
    let (from, to) = (a.i64("from")?, a.i64("to")?);
    let wait = a.i64_or("wait_minutes", 12)?;
    if !(1..=60).contains(&wait) { return Err(AreaError::bad_request("wait_minutes goes from 1 to 60.")) }
    let skip: Vec<String> = match a.get("skip") { None | Some(Value::Null) => vec![], Some(v) => serde_json::from_value(v.clone()).map_err(|_| AreaError::bad_request("\"skip\" is a list of the keys of connections that stay where they are."))? };
    let s = look::system(ctx).await?;
    let get = |id: i64| s.controllers.iter().find(|c| c.id == id).ok_or_else(|| AreaError::not_found(format!("There is no controller {id} in this project. choices lists them.")));
    let (old, new) = (get(from)?, get(to)?);
    let m = Moves { project: a.bool_or("project", old.main)?, wires: a.bool_or("wires", true)?, zigbee: a.bool_or("zigbee", true)? };
    if m.project && !old.main { return Err(AreaError::bad_request(format!("The project is on the main controller, not on {}. Leave \"project\" out.", old.name))) }
    if m == Moves::default() { return Err(AreaError::bad_request("Nothing was chosen to be moved.")) }
    let mut why_not = look::why_not_here(&s).or_else(|| look::why_not_old(old, &s)).or_else(|| look::why_not_new(old, new, &s, m));

    let (mut w, mut alone) = (vec![], vec![]);
    if m.wires {
        let side = |id: i64| async move { ask(ctx, "connections", "bindings", json!({ "id": id })).await.map(|v| wires::points(&v)) };
        (w, alone) = wires::matching(&side(from).await?, &old.kind, &side(to).await?, &new.kind);
        if let Some(k) = skip.iter().find(|k| !w.iter().any(|w| w.key == **k)) { return Err(AreaError::bad_request(format!("There is no connection \"{k}\" to leave out. plan lists them."))) }
        for w in &mut w { if skip.contains(&w.key) { w.at = At::Left } }
    }
    let answers = if m.zigbee { zigbee::mesh(ctx, from).await } else { Mesh::Unknown };
    let mesh = if rules::has_zigbee(&old.kind) { answers } else { Mesh::None };
    let mut warnings = warnings(&s, old, new, m, mesh);
    if m.zigbee && !rules::has_zigbee(&new.kind) && mesh != Mesh::None {
        let why = format!("{} has no Zigbee radio, so it cannot take the Zigbee network of {}.", look::capital(&new.name), old.name);
        if mesh == Mesh::Unknown { warnings.push(why) } else { why_not = why_not.or(Some(format!("{why} Leave Zigbee out and use another controller for it."))) }
    }
    let registered = if m.project { ask(ctx, "tools", "account_state", json!({})).await.ok().and_then(|v| v["registered"].as_str().map(str::to_string)).unwrap_or_else(|| "unknown".into()) } else { String::new() };
    let (mut old_side, new_side) = (side(old), side(new));
    old_side.uuid = s.uuid.clone();
    let mut saved = Saved { project: s.project.clone(), old: old_side, new: new_side, host: s.host.clone(), port: s.port, moves: m, wires: w, alone, warnings, mesh, wait: wait as u64, was_registered: registered == "yes", is: Whole::Running, ..Default::default() };
    saved.steps = steps(&saved, &registered);
    Ok(Plan { saved, why_not, registered })
}

/// `plan`: everything that would happen.
pub async fn plan(ctx: &Ctx, a: &Args) -> AreaResult { Ok(told(&make(ctx, a).await?)) }
fn told(p: &Plan) -> Value {
    let s = &p.saved;
    json!({
        "can": p.why_not.is_none(), "why_not": p.why_not, "project": s.project, "from": s.old, "to": s.new, "moves": s.moves, "registered": p.registered,
        "steps": s.steps.iter().map(|x| json!({ "key": x.key, "title": x.title, "does": x.does })).collect::<Vec<_>>(),
        "wires": s.wires, "not_moved": s.alone, "zigbee": zigbee::told(s.mesh), "warnings": s.warnings, "changed": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::tests::pair;
    fn keys(m: Moves) -> Vec<String> { let s = Saved { moves: m, ..Default::default() }; steps(&s, "yes").into_iter().map(|s| s.key).collect() }
    #[test]
    fn the_steps_are_only_those_of_what_is_moved() {
        assert_eq!(keys(Moves { project: true, wires: true, zigbee: true }), ["backup", "unregister", "clear", "stop_old", "start_new", "connect", "restore", "register", "wires", "zigbee", "proof"]);
        assert_eq!(keys(Moves { wires: true, ..Default::default() }), ["backup", "wires", "proof"]);
    }
    #[test]
    fn the_warnings_tell_what_the_house_loses() {
        let mut s = pair();
        s.old_ones = vec!["Attic (HC-300)".into()];
        s.controllers[1].told.as_mut().unwrap().timezone = "Europe/Paris".into();
        let w = warnings(&s, &s.controllers[0], &s.controllers[1], Moves { project: true, wires: true, zigbee: true }, Mesh::Classic).join("\n");
        for t in ["does not work", "another time zone", "Attic (HC-300)", "Zigbee devices", "cables"] { assert!(w.contains(t), "{t}: {w}") }
        assert!(!warnings(&s, &s.controllers[0], &s.controllers[1], Moves { wires: true, ..Default::default() }, Mesh::None).join("\n").contains("house does not work"));
    }
}
