//! The controllers of the project: what each one is, whether it can be the old or the new one, and why not.
use crate::{ask, rules, sysman, sysman::Line};
use c4_core::{decode, guard, item_type};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};
use futures_util::future::join_all;

#[derive(Clone, Debug, Default)]
pub struct Controller {
    pub id: i64, pub name: String, pub room: String, pub kind: String, pub address: String,
    /// It runs the project.
    pub main: bool,
    /// The Director says that it is offline.
    pub offline: bool,
    pub told: Option<sysman::Told>,
    /// Why its System Manager told nothing.
    pub silent: String,
    pub look_only: bool,
}
impl Controller {
    pub fn model(&self) -> String { rules::called(&self.kind) }
    pub fn version(&self) -> &str { self.told.as_ref().map_or("", |t| &t.version) }
    /// Whether a service is on. `None`: it has no such service.
    pub fn service(&self, name: &str) -> Option<bool> { self.told.as_ref()?.services.get(name).copied() }
}
/// The connected system.
#[derive(Clone, Debug, Default)]
pub struct System { pub os: String, pub uuid: String, pub host: String, pub port: u16, pub project: String, pub locked: bool, pub old_ones: Vec<String>, pub controllers: Vec<Controller> }

/// What is moved.
#[derive(Clone, Copy, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Moves { pub project: bool, pub wires: bool, pub zigbee: bool }

/// The drivers that own a controller, with the names of all their parts.
fn found(items: &Items) -> Vec<(&decode::ItemNode, String)> {
    let mut out: Vec<(&decode::ItemNode, String)> = vec![];
    for n in items.all() {
        let file = n.driver_file.as_deref().unwrap_or("");
        let file = file.to_ascii_lowercase();
        let part = n.item_type == item_type::PROXY && (file == "controller.c4i" || file.contains("-controller.c4i"));
        let owner = if part { items.by_id(n.parent).filter(|p| p.item_type == item_type::DRIVER) } else if n.item_type == item_type::DRIVER && n.proxy.as_deref() == Some("controller") { Some(n) } else { None };
        let Some(o) = owner else { continue };
        if out.iter().all(|(x, _)| x.id != o.id) { out.push((o, rules::kind_of(o.driver_file.as_deref().unwrap_or("")).unwrap_or_default())) }
    }
    out
}
pub fn is_ip(a: &str) -> bool { a.parse::<std::net::IpAddr>().is_ok() }

/// Everything about the controllers of the project, read now. Nothing is changed.
pub async fn system(ctx: &Ctx) -> AreaResult<System> {
    if ctx.status()["route"] == "remote" { return Err(AreaError::conflict("A project is moved on the network of the house, not through a remote connection. Connect there first.")) }
    let d = ctx.director().await?;
    let t = ctx.target().ok_or_else(|| AreaError::not_connected("Connect to the system first."))?;
    let versions = decode::versions(&d.version_info().await?.check()?.root);
    let os = versions.iter().find(|v| v.name.eq_ignore_ascii_case("Director")).or_else(|| versions.first()).map(|v| v.version.clone()).unwrap_or_default();
    let info = decode::director_info(&d.director_info().await?.check()?.root);
    let locked = d.call("IsProjectLocked", &[]).await.ok().and_then(|r| r.check().ok()).is_some_and(|r| matches!(r.root.text.trim(), "1" | "True" | "true"));
    let items = ctx.items_fresh().await?;
    let net = ask(ctx, "connections", "network", json!({ "fresh": true })).await?;
    let rows = net["rows"].as_array().cloned().unwrap_or_default();
    let mut all: Vec<Controller> = found(&items).into_iter().map(|(n, kind)| {
        let parts: Vec<i64> = n.walk().iter().map(|p| p.id).collect();
        let row = rows.iter().filter(|r| r["device_id"].as_i64().is_some_and(|i| parts.contains(&i))).max_by_key(|r| r["ip"].as_str().is_some_and(is_ip));
        Controller {
            id: n.id, name: n.name.clone(), kind, main: info.dev_id.trim().parse() == Ok(n.id),
            room: items.path(n.id).iter().rev().find(|p| p.item_type == item_type::ROOM).map(|r| r.name.clone()).unwrap_or_default(),
            address: row.and_then(|r| r["ip"].as_str()).unwrap_or("").into(), offline: row.is_some_and(|r| r["online"] == false), ..Default::default()
        }
    }).collect();
    // The Update Manager knows the address of a controller that the network page does not.
    if all.iter().any(|c| c.address.is_empty() && !c.main) && all.len() > 1 {
        if let Ok(v) = ask(ctx, "tools", "controllers_other", json!({})).await {
            for o in v["controllers"].as_array().into_iter().flatten() {
                if let Some(c) = all.iter_mut().find(|c| c.address.is_empty() && o["id"] == c.id) { c.address = o["address"].as_str().filter(|a| is_ip(a)).unwrap_or("").into() }
            }
        }
    }
    // Not every Director says which one it runs on: then it is the one at the address of this connection.
    if !all.iter().any(|c| c.main) { if let Some(c) = all.iter_mut().find(|c| c.address == t.host) { c.main = true } }
    for c in &mut all { if c.main { (c.address, c.offline) = (t.host.clone(), false) } c.look_only = !c.address.is_empty() && guard::is_host_read_only(&c.address) }
    let told = join_all(all.iter().map(|c| { let line = Line::new(&c.address, &t.identity); async move { if line.host.is_empty() { Err(String::new()) } else { line.told().await } } })).await;
    for (c, t) in all.iter_mut().zip(told) { match t { Ok(t) => c.told = Some(t), Err(e) => c.silent = e } }
    let old_ones = items.all().into_iter().filter(|n| n.item_type == item_type::DRIVER).filter_map(|n| Some((n, rules::kind_of(n.driver_file.as_deref()?)?))).filter(|(_, k)| rules::NO_ADVANCED_AUDIO.contains(&k.as_str())).map(|(n, k)| format!("{} ({})", n.name, rules::called(&k))).collect();
    Ok(System { os, uuid: info.uuid, host: t.host, port: t.port, project: items.tree.first().map(|n| n.name.clone()).unwrap_or_default(), locked, old_ones, controllers: all })
}

/// Why nothing can be moved in this system at all.
pub fn why_not_here(s: &System) -> Option<String> {
    if s.locked { return Some("The project is locked. Unlock it first, then come back.".into()) }
    if rules::too_old(&s.os) { return Some(format!("The system runs version {}. It has to be newer than 2.8.1: update it first.", rules::short(&s.os))) }
    if s.controllers.is_empty() { return Some("There is no controller in this project.".into()) }
    if !s.controllers.iter().any(|c| c.main) { return Some("It cannot be told which controller of the project you are connected to. Give it its address in Connections > Network, then look again.".into()) }
    if s.controllers.len() < 2 { return Some("There is only one controller in this project. Add the new one to the project and identify it first, as a second controller.".into()) }
    None
}
/// What both of them have to be.
fn ready(c: &Controller, s: &System) -> Option<String> {
    if c.kind.is_empty() { return Some("What kind of controller it is cannot be told from its driver.".into()) }
    if c.address.is_empty() { return Some("It has no address in the project. Identify it first in Connections > Network.".into()) }
    let Some(t) = &c.told else { return Some(format!("Its System Manager told nothing: {}.", c.silent)) };
    if c.look_only { return Some("It is marked Look Only on this computer.".into()) }
    match (rules::release(&t.version), rules::release(&s.os)) {
        (Some(a), Some(b)) if a == b => None,
        (Some(_), _) => Some(format!("It runs version {}, the system runs {}. Both have to be the same: update first.", rules::short(&t.version), rules::short(&s.os))),
        _ => Some("It did not tell its version.".into()),
    }
}
pub fn why_not_old(c: &Controller, s: &System) -> Option<String> {
    ready(c, s).or_else(|| (!s.controllers.iter().any(|t| t.id != c.id && rules::fits(&c.kind, &t.kind, c.main))).then(|| format!("No other controller of this project may take the place of {}.", model(c))))
}
fn model(c: &Controller) -> String { let m = c.model(); format!("{} {m}", if m.starts_with(['E', 'H']) { "an" } else { "a" }) }
/// Why `c` cannot take over from `old`.
pub fn why_not_new(old: &Controller, c: &Controller, s: &System, m: Moves) -> Option<String> {
    if c.id == old.id { return Some("It is the old one itself.".into()) }
    if c.main && (m.project || m.wires) { return Some("It is the main controller already. Only a Zigbee network can be moved to it.".into()) }
    if let Some(why) = ready(c, s) { return Some(why) }
    if c.address == old.address { return Some("It has the same address as the old one.".into()) }
    if rules::bad_build(c.version()) { return Some(format!("Its version {} is known to break a move. Update it first.", c.version())) }
    if !rules::fits(&old.kind, &c.kind, old.main) { return Some(format!("{} cannot take the place of {}.", capital(&model(c)), model(old))) }
    if m.project && c.service("director").is_none() { return Some("It has no Director that could run the project.".into()) }
    if old.main && old.service("director").is_none() && m.project { return Some("The old one has no Director that could be stopped.".into()) }
    None
}
pub fn capital(s: &str) -> String { let mut c = s.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()) }

pub fn told(c: &Controller) -> Value {
    json!({ "id": c.id, "name": c.name, "room": c.room, "model": c.model(), "address": c.address, "main": c.main, "version": rules::short(c.version()), "zigbee": rules::has_zigbee(&c.kind) })
}
/// `choices`: every controller, and for each whether it can be the old one and which others can take over.
pub async fn choices(ctx: &Ctx) -> AreaResult {
    let s = system(ctx).await?;
    let here = why_not_here(&s);
    let rows: Vec<Value> = s.controllers.iter().map(|c| {
        let why = here.clone().or_else(|| why_not_old(c, &s));
        let m = Moves { project: c.main, wires: true, zigbee: true };
        let to: Vec<Value> = s.controllers.iter().filter(|t| t.id != c.id).map(|t| { let why = here.clone().or_else(|| why_not_new(c, t, &s, m)); json!({ "id": t.id, "can": why.is_none(), "why_not": why }) }).collect();
        let mut v = told(c);
        (v["can_be_old"], v["why_not_old"], v["to"]) = (json!(why.is_none()), json!(why), json!(to));
        v
    }).collect();
    Ok(json!({ "project": s.project, "version": rules::short(&s.os), "can": here.is_none(), "why_not": here, "controllers": rows }))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn one(id: i64, kind: &str, main: bool) -> Controller {
        let services = [("director", main), ("broker", true)].iter().map(|(n, o)| (n.to_string(), *o)).collect();
        Controller { id, name: format!("Controller {id}"), kind: kind.into(), address: format!("192.0.2.{id}"), main, told: Some(sysman::Told { version: "4.3.0.1-res".into(), timezone: "UTC".into(), services }), ..Default::default() }
    }
    pub fn pair() -> System { System { os: "4.3.0.1-res".into(), uuid: "u".into(), host: "192.0.2.1".into(), port: 5021, project: "Example".into(), controllers: vec![one(1, "ea3", true), one(2, "core5", false)], ..Default::default() } }
    const ALL: Moves = Moves { project: true, wires: true, zigbee: true };

    #[test]
    fn a_good_pair_is_taken_and_every_no_has_its_reason() {
        let s = pair();
        assert!(why_not_here(&s).is_none() && why_not_old(&s.controllers[0], &s).is_none() && why_not_new(&s.controllers[0], &s.controllers[1], &s, ALL).is_none());
        let no = |f: &dyn Fn(&mut System)| { let mut s = pair(); f(&mut s); why_not_new(&s.controllers[0], &s.controllers[1], &s, ALL).unwrap_or_default() };
        assert!(no(&|s| s.controllers[1].told.as_mut().unwrap().version = "3.4.2.1".into()).contains("update first"));
        assert!(no(&|s| { s.controllers[1].told = None; s.controllers[1].silent = "it does not answer on the network".into() }).contains("does not answer"));
        assert!(no(&|s| s.controllers[1].address.clear()).contains("no address"));
        assert!(no(&|s| s.controllers[1].address = "192.0.2.1".into()).contains("same address"));
        assert!(no(&|s| s.controllers[1].look_only = true).contains("Look Only"));
        assert!(no(&|s| s.controllers[0].kind = "hc1000".into()).is_empty());
        assert_eq!(no(&|s| { s.controllers[0].kind = "hc1000".into(); s.controllers[1].kind = "core1".into() }), "A CORE 1 cannot take the place of an HC-1000.");
        assert!(no(&|s| { s.controllers[1].told.as_mut().unwrap().services.clear() }).contains("no Director"));
    }
    #[test]
    fn the_main_controller_takes_over_only_zigbee() {
        let s = pair();
        let (main, second) = (&s.controllers[0], &s.controllers[1]);
        assert!(why_not_new(second, main, &s, Moves { project: false, wires: true, zigbee: true }).unwrap().contains("main controller"));
        assert!(why_not_new(second, main, &s, Moves { zigbee: true, ..Default::default() }).is_none());
    }
    #[test]
    fn what_stops_the_whole_system_is_said_first() {
        let mut s = pair();
        s.locked = true;
        assert!(why_not_here(&s).unwrap().contains("locked"));
        s = pair(); s.controllers.pop();
        assert!(why_not_here(&s).unwrap().contains("only one"));
        s = pair(); s.os = "2.8.1.5".into();
        assert!(why_not_here(&s).unwrap().contains("2.8.1"));
        s = pair(); s.controllers[0].main = false;
        assert!(why_not_here(&s).unwrap().contains("connected to"));
    }
}
