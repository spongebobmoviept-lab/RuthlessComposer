//! One device takes the place of another: what is programmed with it, its connections, its
//! lighting scenes, its settings, its name and its room. For the day a dimmer is exchanged.
//!
//! The find area moves programming and connections (`swap`) and reads all of it back. An old
//! wireless light or keypad counts its buttons and events in another way than a new one, and an old
//! light has other commands. That is translated here, before `swap` does the rest.
//!
//! The controller has commands of its own for it, `REPLACE_LIGHT` and `REPLACE_KEYPAD`. The table
//! below is what they write (3.4.2, every command and condition of an old light). They are not used
//! for the work itself, because they lose things and answer `<SUCCESS/>` all the same:
//! * Steps that were changed after they were added are skipped.
//! * A level that comes from a variable becomes a fixed 0.
//! * To a script that they copied nothing can be added at first, without a word: they count its
//!   lines from 1 again.
//! * With the numbers of the parts instead of the driver items they do nothing.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use c4_ctx::c4_core::decode::{self, Binding, ItemNode};
use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use crate::detail::{get_item, not_found, with_room};
use crate::model;
use crate::setup::{self, Take, Taken};
use crate::{bulk, lists, menus, write, KEY};

/// The events of an old light, and those of a new one that say the same.
const LIGHT: &[(i64, i64)] = &[(1, 5002), (2, 5001), (3, 5007), (4, 5006), (5, 5000)];
/// The connection point of an old keypad's first button.
const LINK: i64 = 200;

/// What the old one is, when the controller has to translate.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Old {
    No,
    Light,
    Keypad,
}

struct Two {
    /// The driver items, and the rows they have in the tree.
    old: i64,
    new: i64,
    from: i64,
    to: i64,
    kind: Old,
    same_driver: bool,
    /// Parts that do the same, a light and a light, and whether what is set on one fits the other.
    parts: Vec<(i64, i64, bool)>,
    /// Every item of both.
    all: HashSet<i64>,
}

fn file(n: &ItemNode) -> &str {
    n.driver_file.as_deref().unwrap_or("")
}

fn two(items: &Items, id: i64, with: i64) -> AreaResult<Two> {
    let one = |id: i64| {
        let n = items.by_id(id).ok_or_else(|| not_found(id))?;
        if !matches!(n.item_type, t::DRIVER | t::PROXY) {
            return Err(AreaError::bad_request("Only a device can take the place of a device."));
        }
        Ok(model::resolve(items, n))
    };
    let (a, b) = (one(id)?, one(with)?);
    if a.device.id == b.device.id {
        return Err(AreaError::bad_request("Pick two different devices."));
    }
    let has = |r: &model::Resolved, f: &str| r.proxies.iter().any(|p| file(p) == f);
    let driver = |n: &ItemNode| model::driver_file(items, n).unwrap_or_default();
    let kind = if has(&a, "light.c4i") && has(&b, "light_v2.c4i") {
        Old::Light
    } else if driver(a.device).starts_with("control4_keypad_kpz-") && has(&b, "keypad_proxy.c4i") {
        Old::Keypad
    } else {
        Old::No
    };
    let same_driver = driver(a.device) == driver(b.device);
    let mut free = b.proxies.clone();
    let mut parts = Vec::new();
    for p in &a.proxies {
        let twin = if kind == Old::Light && file(p) == "light.c4i" { "light_v2.c4i" } else { file(p) };
        if let Some(i) = free.iter().position(|q| file(q) == twin) {
            let q = free.remove(i);
            parts.push((p.id, q.id, file(p) == twin));
        }
    }
    let (from, to) = (model::shown(a.device).id, model::shown(b.device).id);
    // The two rows belong together when nothing better was found for them.
    if parts.iter().all(|p| p.0 != from && p.1 != to) {
        parts.insert(0, (from, to, same_driver));
    }
    let all = a.device.walk().iter().chain(b.device.walk().iter()).map(|n| n.id).collect();
    Ok(Two { old: a.device.id, new: b.device.id, from, to, kind, same_driver, parts, all })
}

/// The way back: blocks of calls, the last one is run first.
#[derive(Default)]
struct Back(Vec<Vec<Value>>);
impl Back {
    /// Remember what an op of an area said about its own way back.
    fn add(&mut self, area: &str, undo: &Value) {
        let mut calls = undo.as_array().cloned().unwrap_or_default();
        for c in calls.iter_mut().filter(|c| c["area"].is_null() && area != KEY) {
            c["area"] = json!(area);
        }
        // A move that changed no script says so with an empty list, and that cannot be sent.
        calls.retain(|c| !(c["op"] == "restore" && c["args"]["scripts"].as_array().is_some_and(Vec::is_empty)));
        if !calls.is_empty() {
            self.0.push(calls);
        }
    }
    fn calls(&self) -> Vec<Value> {
        c4_area_connections::lamps_last(self.0.iter().rev().flatten().cloned().collect())
    }
    /// The same for the history: before anything is undone it is looked at whether all of it still can be.
    fn way(&self, about: &[i64]) -> Vec<Value> {
        let all = self.calls();
        if all.is_empty() {
            return all;
        }
        let scripts = all.iter().any(|c| c["area"] == "find");
        let first = json!({ "op": "take_back", "args": { "about": about, "scripts": scripts } });
        std::iter::once(first).chain(all.iter().map(wrapped)).collect()
    }
}
/// A call of another area, sent through `take_back`: only this area knows the new numbers of what was put back.
fn wrapped(c: &Value) -> Value {
    match c["area"].as_str().filter(|a| *a != KEY) {
        Some(area) => json!({ "op": "take_back", "args": { "area": area, "op": c["op"], "args": c["args"] } }),
        None => c.clone(),
    }
}
/// `take_back`: one step of undoing a replacement.
pub async fn take_back(ctx: &Ctx, args: &Args) -> AreaResult {
    let map = if bulk::any_renumbered(ctx) { bulk::renumbered(ctx, &*crate::items(ctx).await?) } else { HashMap::new() };
    if args.has("about") {
        let about: Vec<i64> = args.value("about")?.as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let items = crate::items(ctx).await?;
        let now = |id: &i64| map.get(id).copied().unwrap_or(*id);
        // The scripts of before name the device by its number of before, and they are put back as they were.
        let scripts = args.bool_or("scripts", false)?;
        if scripts && about.iter().any(|id| now(id) != *id) || about.iter().any(|id| items.by_id(now(id)).is_none()) {
            return Err(AreaError::new(404, "not_found", "One of the two devices was deleted since then. Nothing was changed."));
        }
        return Ok(json!({ "can": true, "undo": [{ "op": "take_back", "args": { "about": about, "scripts": scripts } }] }));
    }
    let mut send = args.value("args")?.clone();
    bulk::with_new_numbers_of(&mut send, &map, &["id", "device", "to_device", "device_id", "device_ids", "lights"]);
    let mut v = ask(ctx, args.str("area")?, args.str("op")?, send).await?;
    let area = args.str("area")?.to_string();
    if let Some(undo) = v["undo"].as_array_mut() {
        for c in undo.iter_mut() {
            if c["area"].is_null() {
                c["area"] = json!(area);
            }
            *c = wrapped(c);
        }
    }
    Ok(v)
}

/// An op of another area. It gets a task of its own: these call further ops themselves, and all of
/// them on one stack is more than a thread has in a debug build.
pub(crate) async fn ask(ctx: &Ctx, area: &str, op: &str, args: Value) -> AreaResult {
    let ctx = ctx.clone();
    let (to, what) = (area.to_string(), op.to_string());
    let task = tokio::spawn(c4_ctx::carry(async move {
        let op = what.as_str();
        match to.as_str() {
            "find" => Box::pin(c4_area_find::dispatch(op, args, &ctx)).await,
            "programming" => Box::pin(c4_area_programming::dispatch(op, args, &ctx)).await,
            "agents" => Box::pin(c4_area_agents::dispatch(op, args, &ctx)).await,
            _ => Box::pin(c4_area_connections::dispatch(op, args, &ctx)).await,
        }
    }));
    task.await.map_err(|e| AreaError::internal(format!("{area}/{op} broke off: {e}")))?
}
async fn ends(ctx: &Ctx, id: i64) -> AreaResult<Vec<Binding>> {
    Ok(decode::bindings(&crate::director(ctx).await?.get_bindings_by_device(id).await?.check()?.root))
}

// ---------------------------------------------------------------------------- buttons

/// The buttons of an old keypad and those of the new one that take their place.
struct Keys {
    /// The keypad part of the new one.
    part: i64,
    /// Number and name. The old ones are numbered from 0 too.
    old: Vec<(i64, String)>,
    new: Vec<(i64, String)>,
    pairs: Vec<(i64, i64)>,
    /// The new one has none yet: these are made. Position, height, name.
    make: Vec<(i64, i64, String)>,
}
impl Keys {
    fn new_name(&self, old: i64) -> Option<&str> {
        let n = self.pairs.iter().find(|p| p.0 == old)?.1;
        self.new.iter().find(|k| k.0 == n).map(|k| k.1.as_str())
    }
}

/// As many buttons as the old keypad had, filling the new one: position and height of each.
fn fill(n: usize) -> Vec<(i64, i64)> {
    let n = n.min(6) as i64;
    let high = (6 / n.max(1)).min(3);
    (0..n).map(|i| (i * high, high)).collect()
}

async fn keys(ctx: &Ctx, items: &Items, two: &Two, asked: Option<&Value>) -> AreaResult<Keys> {
    let part = items.by_id(two.new).into_iter().flat_map(|n| n.children.iter()).find(|c| file(c) == "keypad_proxy.c4i").map_or(two.to, |c| c.id);
    let link = |b: &Binding| b.classes.iter().any(|c| c.class == "BUTTON_LINK") && b.device_id == two.old;
    let mut old: Vec<(i64, String)> = ends(ctx, two.old).await?.iter().filter(|b| link(b)).map(|b| (b.binding_id - LINK, b.name.trim_end_matches(" Link").to_string())).collect();
    old.sort();
    old.dedup();
    let (free, new) = setup::keys(ctx, part).await?;
    let mut new: Vec<(i64, String)> = new.into_iter().map(|k| (k.button, k.name)).collect();
    new.sort();
    let mut make = Vec::new();
    if new.is_empty() && free {
        make = fill(old.len()).into_iter().zip(&old).map(|((at, high), o)| (at, high, o.1.clone())).collect();
        new = make.iter().map(|m| (m.0, m.2.clone())).collect();
    }
    let pairs = match asked {
        None => old.iter().zip(&new).map(|(a, b)| (a.0, b.0)).collect(),
        Some(v) => {
            let mut pairs: Vec<(i64, i64)> = Vec::new();
            for p in v.as_array().into_iter().flatten() {
                let (Some(a), Some(b)) = (p["old"].as_i64(), p["new"].as_i64()) else { return Err(AreaError::bad_request("buttons is a list of { old, new }.")) };
                if !old.iter().any(|o| o.0 == a) || !new.iter().any(|n| n.0 == b) {
                    return Err(AreaError::bad_request(format!("There is no button {a} on the old keypad or no button {b} on the new one. replace_plan lists both.")));
                }
                if pairs.iter().any(|q| q.0 == a || q.1 == b) {
                    return Err(AreaError::bad_request("Every button can be named once."));
                }
                pairs.push((a, b));
            }
            pairs
        }
    };
    Ok(Keys { part, old, new, pairs, make })
}

/// Whether what is set on the buttons of one part goes to the other. Not when the new keypad was
/// given buttons of its own in other places.
async fn takes_buttons(ctx: &Ctx, items: &Items, from: i64, to: i64) -> AreaResult<bool> {
    if items.by_id(to).map(file) != Some("keypad_proxy.c4i") {
        return Ok(true);
    }
    let (free, new) = setup::keys(ctx, to).await?;
    let (_, old) = setup::keys(ctx, from).await?;
    Ok(!free || new.iter().all(|n| old.iter().any(|o| (o.button, o.slots) == (n.button, n.slots))))
}

/// `(event of the old one, its part) -> (part, event)` of the new one, for what the controller translates.
fn events(two: &Two, keys: Option<&Keys>) -> Vec<((i64, i64), (i64, i64))> {
    match (two.kind, keys) {
        (Old::Light, _) => {
            let Some(p) = two.parts.iter().find(|p| !p.2) else { return Vec::new() };
            LIGHT.iter().map(|(a, b)| ((p.0, *a), (p.1, *b))).collect()
        }
        // Pushed is an odd number on an old keypad and ends in 1 on a new one, released comes next to it.
        (Old::Keypad, Some(k)) => k
            .pairs
            .iter()
            .flat_map(|(a, b)| [((two.from, 2 * a + 1), (k.part, 5001 + 100 * b)), ((two.from, 2 * a + 2), (k.part, 5000 + 100 * b))])
            .collect(),
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------- the plan

fn row(kind: &str, ok: bool, text: String, note: impl Into<String>) -> Value {
    json!({ "kind": kind, "ok": ok, "text": text, "note": note.into() })
}
const TAKEN: &str = "The new one already has a script on this event. Empty that one first.";
const NO_BUTTON: &str = "No button of the new one takes its place.";

/// `replace_plan`: what would move to the new device and what would stay behind. Changes nothing.
pub async fn plan(ctx: &Ctx, id: i64, with: i64, settings: bool, buttons: Option<&Value>) -> AreaResult {
    let items = crate::items(ctx).await?;
    let two = two(&items, id, with)?;
    let keys = match two.kind {
        Old::Keypad => Some(Box::pin(keys(ctx, &items, &two, buttons)).await?),
        _ if buttons.is_some() => return Err(AreaError::bad_request("buttons is for an old keypad only. The buttons of the others go to the ones with the same place.")),
        _ => None,
    };
    let name = |id: i64| items.by_id(id).map(|n| with_room(&items, n)).unwrap_or_default();

    // The settings, and the buttons of the new keypad that they make.
    let mut taken = Taken::default();
    let mut made: BTreeSet<i64> = BTreeSet::new();
    if settings {
        if two.same_driver {
            Box::pin(bulk::take_properties(ctx, &items, two.old, two.new, true, &mut taken)).await?;
        }
        for (a, b, _) in two.parts.iter().filter(|p| p.2) {
            let buttons = takes_buttons(ctx, &items, *a, *b).await?;
            if !buttons {
                taken.left.push("the new keypad keeps its own buttons, they stand in other places".into());
            } else if items.by_id(*b).map(file) == Some("keypad_proxy.c4i") && setup::keys(ctx, *b).await?.0 {
                made.extend(setup::keys(ctx, *a).await?.1.iter().map(|k| k.button));
            }
            Box::pin(setup::carry(ctx, *a, *b, Take { look: true, buttons, own: false }, &mut taken)).await?;
        }
    }

    let found = ask(ctx, "find", "swap_plan", json!({ "from": two.from, "to": two.to })).await?;
    let mut rows = found["rows"].as_array().cloned().unwrap_or_default();
    let map = events(&two, keys.as_ref());
    // Its own script stands there already.
    let scripts = scripts(ctx, &two.all).await?;
    let mut lines: BTreeMap<Script, Value> = BTreeMap::new();
    for k in scripts.iter().filter(|_| two.kind == Old::Light) {
        lines.insert(*k, read(ctx, *k).await?);
    }
    let words = ask(ctx, "programming", "events", json!({ "id": two.to })).await?;
    let said = |part: i64, event: i64| words["events"].as_array().into_iter().flatten().find(|e| e["device"] == part && e["id"] == event).and_then(|e| e["raw"].as_str()).map(|w| w.replace("NAME", found["to"].as_str().unwrap_or("")));
    // The connection points of buttons that are made on the new keypad.
    let mut links: Vec<String> = Vec::new();
    for (a, ..) in two.parts.iter().filter(|_| !made.is_empty()) {
        links.extend(ends(ctx, *a).await?.iter().filter(|b| made.iter().any(|m| setup::ends_of(*m).contains(&b.binding_id))).map(|b| b.name.clone()));
    }
    for r in &mut rows {
        // A step in a script of the new one that acts on the old one: afterwards it acts on the device
        // it belongs to. That is said, not found out later.
        if r["kind"] == "step" && r["ok"] == true && (r["device"] == two.new || two.parts.iter().any(|p| r["device"] == p.1)) {
            r["about_itself"] = json!(true);
        }
        // The presets go along with the settings.
        if settings && r["ok"] == true && r["kind"] == "step" && r["note"].as_str().is_some_and(|n| n.starts_with("It uses a preset.")) {
            r["note"] = json!("");
        }
        // The same event of the same kind of device: that needs no words.
        if two.kind == Old::No && r["ok"] == true && r["kind"] == "event" {
            r["note"] = json!("");
        }
        let (kind, note) = (r["kind"].as_str().unwrap_or("").to_string(), r["note"].as_str().unwrap_or("").to_string());
        let at = (r["device"].as_i64().unwrap_or(0), r["event"].as_i64().unwrap_or(0));
        // Events of an old kind are for the table alone: the same low numbers mean something else
        // on a new keypad.
        if r["ok"] == true && (kind != "event" || two.kind == Old::No) {
            continue;
        }
        let yes = match kind.as_str() {
            "event" => match map.iter().find(|m| m.0 == at).map(|m| m.1) {
                Some(new) if scripts.contains(&new) => {
                    r["note"] = json!(TAKEN);
                    None
                }
                Some(new) => Some(match keys.as_ref().and_then(|k| k.new_name((at.1 - 1) / 2)) {
                    Some(button) => format!("Goes to: {button} is {}", if at.1 % 2 == 1 { "pushed" } else { "released" }),
                    None => format!("Goes to: {}", said(new.0, new.1).unwrap_or_default()),
                }),
                None if at.1 >= 5000 && made.contains(&((at.1 - 5000) / 100)) => Some("Goes to the same button of the new one.".into()),
                None => {
                    if two.kind == Old::Keypad {
                        r["note"] = json!(NO_BUTTON);
                    }
                    None
                }
            },
            "step" if two.kind == Old::Light && (note.contains("has no command") || note.contains("cannot be asked")) => {
                // One condition can be made of several.
                let fits = |l: &Value| l["device"] != two.parts.iter().find(|p| !p.2).map_or(0, |p| p.0) || of_variable(l) || understood(l["xml"].as_str().unwrap_or(""));
                let l = lines.get(&at).and_then(|s| line(s, r["step"].as_i64()?));
                l.is_some_and(|l| fits(l) && l["expr"].as_array().into_iter().flatten().all(fits)).then(|| "It is written the way the new one understands it.".to_string())
            }
            "connection" if links.iter().any(|l| r["text"].as_str().is_some_and(|x| x.starts_with(l.as_str()))) => Some(String::new()),
            // Nothing is lost: the new one is in it.
            "scene" if note.contains("already in this scene") => Some(note),
            _ => None,
        };
        match yes {
            Some(note) => (r["ok"], r["note"]) = (json!(true), json!(note)),
            None => r["ok"] = json!(false),
        }
    }
    if let Some(k) = &keys {
        rows.retain(|r| r["kind"] != "connection");
        let from = ends(ctx, two.old).await?;
        for (button, b) in joined(k, &from, true) {
            for o in &b.bound {
                let text = format!("{} {} {}->{}", b.name, if b.provider { "to" } else { "from" }, name(o.device_id), o.name);
                rows.push(match k.new_name(button) {
                    Some(new) => row("connection", true, text, format!("Goes to: {new}")),
                    None => row("connection", false, text, NO_BUTTON),
                });
            }
        }
    }
    for (a, b, _) in two.parts.iter().filter(|p| p.2 && items.by_id(p.0).map(file) == Some("light_v2.c4i")) {
        for (group, lights, _) in Box::pin(lists::groups_with(ctx, &items, *a)).await? {
            rows.push(row("group", true, format!("Load group {}", name(group)), if lights.contains(b) { "The new one is already in this group." } else { "" }));
        }
    }
    let net = |id: i64| ask(ctx, "connections", "network_device", json!({ "id": id }));
    let network = match (net(two.old).await, net(two.new).await) {
        (Ok(a), Ok(b)) => {
            let (a, b) = (address(&a), address(&b));
            json!({ "address": a.as_ref().map(|a| a.2.clone()).filter(|a| !a.is_empty()), "can_take": a.is_some_and(|a| !a.2.is_empty()) && b.is_some_and(|b| b.2.is_empty()) })
        }
        _ => json!({ "address": null, "can_take": false }),
    };
    for r in rows.iter_mut().filter(|r| r["about_itself"] == true) {
        let was = r["note"].as_str().unwrap_or("").to_string();
        r["note"] = json!(format!("{}{}It is in a script of the new one: afterwards this step is about that device itself.", was, if was.is_empty() { "" } else { " " }));
    }
    let ready = rows.iter().filter(|r| r["ok"] == true).count();
    Ok(json!({
        "id": two.from, "with": two.to, "from": name(two.from), "to": name(two.to), "same_driver": two.same_driver,
        "rows": rows, "ready": ready, "left": rows.len() - ready,
        "settings": { "set": once(taken.set), "left": once(taken.left) },
        "buttons": keys.map(|k| json!({
            "old": k.old.iter().map(|o| json!({ "button": o.0, "name": o.1 })).collect::<Vec<_>>(),
            "new": k.new.iter().map(|o| json!({ "button": o.0, "name": o.1 })).collect::<Vec<_>>(),
            "pairs": k.pairs.iter().map(|p| json!({ "old": p.0, "new": p.1 })).collect::<Vec<_>>(),
            "made": !k.make.is_empty(),
        })),
        "network": network,
    }))
}

fn hanging(plan: &Value, which: impl Fn(&Value) -> bool) -> Vec<Value> {
    plan["rows"].as_array().into_iter().flatten().filter(|r| which(r)).cloned().collect()
}
fn once(all: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    all.into_iter().filter(|a| seen.insert(a.clone())).collect()
}
/// The address of a device in the house's own network: item, connection point, address (empty when it has none yet).
fn address(answer: &Value) -> Option<(i64, i64, String)> {
    let r = answer["rows"].as_array()?.iter().find(|r| r["network"] == "ip")?;
    // One that was found by its unique name: that name is its own, no other device answers to it.
    let own = r["uuid"].as_str().is_some_and(|u| !u.is_empty());
    let text = if own { "" } else { r["address"].as_str().unwrap_or("") };
    Some((r["device_id"].as_i64()?, r["binding_id"].as_i64()?, text.to_string()))
}

// ---------------------------------------------------------------------------- the work

pub(crate) type Script = (i64, i64);
/// Every script that belongs to one of these items or names one.
pub(crate) async fn scripts(ctx: &Ctx, ids: &HashSet<i64>) -> AreaResult<BTreeSet<Script>> {
    let r = crate::director(ctx).await?.get_code_items().await?.check()?;
    let n = |t: Option<&str>| t.and_then(|t| t.trim().parse::<i64>().ok());
    Ok(r.root
        .iter("event")
        .filter(|e| e.iter("codeitem").count() > 1)
        .filter_map(|e| Some(((n(e.child_text("deviceid"))?, n(e.child_text("eventid"))?), e)))
        .filter(|(k, e)| ids.contains(&k.0) || e.iter("device").any(|d| n(Some(&d.text)).is_some_and(|d| ids.contains(&d))))
        .map(|(k, _)| k)
        .collect())
}
fn restore(k: Script, lines: &Value) -> Value {
    json!({ "area": "programming", "op": "restore", "args": { "device": k.0, "event": k.1, "script": lines } })
}

/// One command or condition of an old light, as the controller writes it for a new one. Nothing
/// when it is called the same there. What a value comes from, a number or a variable, stays.
fn translated(xml: &str) -> Option<String> {
    let e = Element::parse(xml).ok()?;
    let name = e.child_text("command").or_else(|| e.child_text("name"))?.trim().to_string();
    let int = |name: &str, v: i64| format!("<param><name>{name}</name><value type=\"INT\"><static>{v}</static></value></param>");
    let color = |name: &str| {
        let value = e.iter("param").find(|p| p.child_text("name").map(str::trim) == Some("RGB")).and_then(|p| p.child("value")).map(Element::inner_xml).unwrap_or_default();
        format!("<param><name>{name}</name><value type=\"COLOR_STR\">{value}</value></param>")
    };
    let command = |name: &str, params: String| format!("<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>{name}</command><params>{params}</params></devicecommand>");
    let press = |button: i64, down: i64| command("BUTTON_ACTION", int("ACTION", down) + &int("BUTTON_ID", button));
    let led = |button: i64, which: &str| command("SET_BUTTON_COLOR", int("BUTTON_ID", button) + &color(which));
    let asks = |name: &str| {
        let params = e.child("params").map(|p| p.to_xml()).unwrap_or_else(|| "<params/>".into());
        format!("<deviceconditional owneridtype=\"\" owneriditem=\"-1\"><name>{name}</name>{params}</deviceconditional>")
    };
    Some(match (e.child("command").is_some(), name.as_str()) {
        (true, "PUSH_TOP_BUTTON") => press(0, 1),
        (true, "RELEASE_TOP_BUTTON") => press(0, 0),
        (true, "PUSH_BOTTOM_BUTTON") => press(1, 1),
        (true, "RELEASE_BOTTOM_BUTTON") => press(1, 0),
        (true, "PUSH_TOGGLE_BUTTON") => press(2, 1),
        (true, "RELEASE_TOGGLE_BUTTON") => press(2, 0),
        (true, "SET_ALL_LED") => command("SET_ALL_LED", color("COLOR")),
        (true, "SET_TOP_LED_ON") => led(0, "ON_COLOR"),
        (true, "SET_TOP_LED_OFF") => led(0, "OFF_COLOR"),
        (true, "SET_BOTTOM_LED_ON") => led(1, "ON_COLOR"),
        (true, "SET_BOTTOM_LED_OFF") => led(1, "OFF_COLOR"),
        (false, "ON") => asks("LOAD_ON"),
        (false, "OFF") => asks("LOAD_OFF"),
        (false, "LEVEL") => asks("IS_LEVEL"),
        _ => return None,
    })
}
/// Whether a new light understands it, once it is translated.
fn understood(xml: &str) -> bool {
    ["ON", "OFF", "TOGGLE", "SET_LEVEL", "RAMP_TO_LEVEL"].iter().any(|c| xml.contains(&format!("<command>{c}</command>"))) || translated(xml).is_some()
}
/// Works with a variable: `swap` looks for the same one of the new device.
fn of_variable(line: &Value) -> bool {
    line["xml"].as_str().is_some_and(|x| x.contains("owneridtype=\"variable\""))
}

/// A script with `f` done to every line of it, at any depth.
fn each_line(script: &Value, f: &dyn Fn(&mut Value)) -> Value {
    let mut out = script.clone();
    for l in out.as_array_mut().into_iter().flatten() {
        for inside in ["steps", "expr"] {
            if l[inside].is_array() {
                l[inside] = each_line(&l[inside], f);
            }
        }
        f(l);
    }
    out
}
/// A script with everything that acts on the old light written for the new one.
fn rewritten(script: &Value, old: i64, new: i64) -> Value {
    each_line(script, &|l| {
        let xml = l["xml"].as_str().unwrap_or("").to_string();
        if l["device"] == old && !of_variable(l) && understood(&xml) {
            l["device"] = json!(new);
            if let Some(x) = translated(&xml) {
                l["xml"] = json!(x);
            }
        }
    })
}
/// Steps and conditions name a preset by its number, and the same preset can have another number on
/// another light. `twin` tells it, for a list (`Level`, `Color`). Nothing when all of them stay.
fn renumbered(xml: &str, twin: &dyn Fn(&str, i64) -> Option<i64>) -> Option<String> {
    let mut e = Element::parse(xml).ok()?;
    let params = e.children.iter_mut().find(|c| c.name == "params")?;
    let number = |p: &Element| p.child("value")?.child_text("static")?.trim().parse::<i64>().ok();
    let all: Vec<(String, Option<i64>)> = params.children.iter().map(|p| (p.child_text("name").unwrap_or("").trim().to_string(), number(p))).collect();
    let mut changed = false;
    for (p, (name, now)) in params.children.iter_mut().zip(&all) {
        let Some(base) = name.strip_suffix("PRESET_ID") else { continue };
        let origin = all.iter().find(|a| a.0 == format!("{base}PRESET_ORIGIN"));
        // The presets of the colour agent are the same for every light.
        if origin.is_some_and(|o| o.1 != Some(1)) {
            continue;
        }
        let Some(new) = now.and_then(|n| twin(if origin.is_some() { "Color" } else { "Level" }, n)).filter(|n| Some(*n) != *now) else { continue };
        let at = p.children.iter_mut().find(|c| c.name == "value").and_then(|v| v.children.iter_mut().find(|c| c.name == "static"));
        if let Some(at) = at {
            at.text = new.to_string();
            changed = true;
        }
    }
    changed.then(|| e.to_xml())
}
/// A line of a script by its number, at any depth.
fn line(script: &Value, id: i64) -> Option<&Value> {
    script.as_array()?.iter().find_map(|l| if l["id"] == id { Some(l) } else { line(&l["steps"], id) })
}

/// The buttons of a keypad with their connections: number of the button, connection point, ends.
fn joined<'a>(k: &Keys, all: &'a [Binding], old: bool) -> impl Iterator<Item = (i64, &'a Binding)> + use<'a> {
    let numbers: Vec<i64> = if old { k.old.iter().map(|o| o.0).collect() } else { k.new.iter().map(|n| n.0).collect() };
    all.iter().filter(|b| b.classes.iter().any(|c| c.class == "BUTTON_LINK")).filter_map(move |b| {
        let of = |n: &&i64| if old { LINK + **n == b.binding_id } else { setup::ends_of(**n).contains(&b.binding_id) };
        numbers.iter().find(of).map(|n| (*n, b))
    })
}

async fn read(ctx: &Ctx, k: Script) -> AreaResult {
    Ok(ask(ctx, "programming", "script", json!({ "device": k.0, "event": k.1 })).await?["lines"].clone())
}
async fn write(ctx: &Ctx, k: Script, lines: Value) -> AreaResult {
    ask(ctx, "programming", "restore", json!({ "device": k.0, "event": k.1, "script": lines })).await
}

/// The presets that steps name get the number they have on the new light. `swap` moves the steps.
async fn presets(ctx: &Ctx, old: i64, new: i64, back: &mut Back) -> AreaResult<()> {
    let (a, b) = (get_item(ctx, old).await?, get_item(ctx, new).await?);
    let mut other: BTreeMap<(&str, i64), i64> = BTreeMap::new();
    for list in ["Level", "Color"] {
        let there = setup::presets(&b, list);
        for p in setup::presets(&a, list) {
            let twin = there.iter().find(|q| q["name"] == p["name"]).and_then(|q| q["id"].as_i64());
            if let (Some(was), Some(is)) = (p["id"].as_i64(), twin.filter(|t| p["id"] != *t)) {
                other.insert((list, was), is);
            }
        }
    }
    if other.is_empty() {
        return Ok(());
    }
    for k in scripts(ctx, &HashSet::from([old])).await? {
        let was = read(ctx, k).await?;
        let now = each_line(&was, &|l| {
            if l["device"] == old {
                if let Some(x) = l["xml"].as_str().and_then(|x| renumbered(x, &|list, id| other.get(&(list, id)).copied())) {
                    l["xml"] = json!(x);
                }
            }
        });
        if now != was {
            back.0.push(vec![restore(k, &was)]);
            write(ctx, k, now).await?;
        }
    }
    Ok(())
}

/// What an old light or keypad has that has another number or name on the new one: the scripts on
/// its events, the steps that act on it, the connections of its buttons. Says how many scripts and how many connections.
async fn translate(ctx: &Ctx, two: &Two, keys: Option<&Keys>, back: &mut Back) -> AreaResult<(usize, usize)> {
    let touched = scripts(ctx, &two.all).await?;
    let (map, light) = (events(two, keys), two.parts.iter().find(|p| two.kind == Old::Light && !p.2));
    let (mut n, mut m) = (0, 0);
    for k in &touched {
        let was = read(ctx, *k).await?;
        let now = light.map_or_else(|| was.clone(), |p| rewritten(&was, p.0, p.1));
        let to = map.iter().find(|m| m.0 == *k).map(|m| m.1).filter(|to| !touched.contains(to));
        match to {
            // Fill the new event before the old one is emptied.
            Some(to) => {
                back.0.push(vec![restore(to, &json!([]))]);
                write(ctx, to, now).await?;
                back.0.push(vec![restore(*k, &was)]);
                ask(ctx, "programming", "clear_event", json!({ "device": k.0, "event": k.1 })).await?;
            }
            None if now != was => {
                back.0.push(vec![restore(*k, &was)]);
                write(ctx, *k, now).await?;
            }
            None => continue,
        }
        n += 1;
    }
    let Some(k) = keys else { return Ok((n, m)) };
    let (from, to) = (ends(ctx, two.old).await?, ends(ctx, k.part).await?);
    for (button, b) in joined(k, &from, true) {
        let Some(new) = k.pairs.iter().find(|p| p.0 == button).and_then(|p| joined(k, &to, false).find(|j| j.0 == p.1)).map(|j| j.1).filter(|j| j.bound.is_empty()) else { continue };
        for o in &b.bound {
            let cut = if b.provider { json!({ "device": b.device_id, "binding": b.binding_id, "from_device": o.device_id, "from_binding": o.binding_id }) } else { json!({ "device": b.device_id, "binding": b.binding_id }) };
            let join = json!({ "device": new.device_id, "binding": new.binding_id, "to_device": o.device_id, "to_binding": o.binding_id, "class": "BUTTON_LINK" });
            for (op, args) in [("disconnect", cut), ("connect", join)] {
                let v = ask(ctx, "connections", op, args).await?;
                back.add("connections", &v["undo"]);
            }
            m += 1;
        }
    }
    Ok((n, m))
}

// ---------------------------------------------------------------------------- lighting scenes

/// What a light has in a scene (`m`, a member as the op `scene` tells it), for another light that is
/// in it too (`is`, with what it can do). A preset is the same one when it is called the same, whatever
/// its number. The second list says what is different on the new light.
pub(crate) fn fitted(m: &Value, is: &Value) -> (Value, Vec<&'static str>) {
    let (mut out, mut notes) = (m.clone(), Vec::new());
    let mut note = |t: &'static str| {
        if !notes.contains(&t) {
            notes.push(t);
        }
    };
    out["device_id"] = is["device_id"].clone();
    for k in ["name", "room", "room_id"] {
        out[k] = is[k].clone();
    }
    let (switch, colors) = (is["load"] == "switch", is["colors"] == true || !is["whites"].is_null());
    let twin = |list: &str, id: &Value| {
        let was = m[list].as_array()?.iter().find(|p| p["id"] == *id)?;
        is[list].as_array()?.iter().find(|p| p["name"] == was["name"]).cloned()
    };
    if is["one_action"] == true {
        if let Some(all) = out["elements"].as_array_mut().filter(|a| a.len() > 1) {
            all.truncate(1);
            note("takes only the first of its timed actions");
        }
    }
    for e in out["elements"].as_array_mut().into_iter().flatten() {
        if e["level_preset_id"].as_i64().is_some_and(|p| p > 0) {
            let new = twin("level_presets", &e["level_preset_id"]);
            // Without such a preset the level it stood for counts.
            e["level_preset_id"] = new.as_ref().map_or(json!(0), |p| p["id"].clone());
            if let Some(l) = new.map(|p| p["level"].clone()).filter(|l| !l.is_null()) {
                e["level"] = l;
            }
        }
        if let Some(l) = e["level"].as_i64().filter(|l| switch && *l > 0) {
            e["level"] = json!(100);
            if l < 100 && e["level_enabled"] == true {
                note("goes fully on: it does not dim");
            }
        }
        if e["color_enabled"] != true {
            continue;
        }
        if !colors {
            e["color_enabled"] = json!(false);
            note("has no color");
            continue;
        }
        // The presets of the colour agent (another origin) are the same for every light.
        if e["color_preset_id"].as_i64().is_some_and(|p| p > 0) && e["color_preset_origin"] == 1 {
            e["color_preset_id"] = twin("color_presets", &e["color_preset_id"]).map_or(json!(0), |p| p["id"].clone());
        }
        if is["color_fade"] != 2 && e["color_rate"] != e["level_rate"] {
            note("changes its color as fast as its level");
        }
    }
    if is["can_flash"] == false && m["flash"] == true {
        out["flash"] = json!(false);
        note("cannot flash");
    }
    (out, notes)
}

/// The new light takes the place of the old one in every lighting scene. Scenes it is in already
/// stay as they are.
async fn into_scenes(ctx: &Ctx, old: i64, new: i64, back: &mut Back, notes: &mut Vec<String>) -> AreaResult<usize> {
    // Without the agent there are no scenes.
    if !crate::items(ctx).await?.all().iter().any(|n| file(n) == "control4_agent_adv_lighting.c4i") {
        return Ok(0);
    }
    let has = |s: &Value, id: i64| s["member_ids"].as_array().is_some_and(|m| m.iter().any(|m| *m == id));
    let all = ask(ctx, "agents", "scenes", json!({})).await?;
    let mine: Vec<i64> = all["scenes"].as_array().into_iter().flatten().filter(|s| has(s, old) && !has(s, new)).filter_map(|s| s["scene_id"].as_i64()).collect();
    let member = |s: &Value, id: i64| s["members"].as_array().into_iter().flatten().find(|m| m["device_id"] == id).cloned();
    for scene in &mine {
        ask(ctx, "agents", "scene_members_add", json!({ "scene_id": scene, "device_ids": [new] })).await?;
        back.add("agents", &json!([{ "op": "scene_member_remove", "args": { "scene_id": scene, "device_id": new } }]));
        let s = ask(ctx, "agents", "scene", json!({ "scene_id": scene })).await?;
        let (Some(m), Some(is)) = (member(&s, old), member(&s, new)) else { return Err(AreaError::not_confirmed("The new light did not come into the lighting scene.")) };
        let (light, different) = fitted(&m, &is);
        ask(ctx, "agents", "scene_lights_put", json!({ "scene_id": scene, "lights": [light] })).await?;
        notes.extend(different.iter().map(|d| format!("In the scene {} the new light {d}.", s["name"].as_str().unwrap_or(""))));
        let v = ask(ctx, "agents", "scene_member_remove", json!({ "scene_id": scene, "device_id": old })).await?;
        back.add("agents", &v["undo"]);
    }
    Ok(mine.len())
}

/// `replace`: put a device in the place of another one.
pub async fn replace(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let with = args.opt_i64("with")?;
    let driver = args.opt_str("driver")?.map(str::trim).filter(|d| !d.is_empty());
    if with.is_some() == driver.is_some() {
        return Err(AreaError::bad_request("Say what takes its place: with, a device of the project, or driver, the file of a new one."));
    }
    let buttons = args.has("buttons").then(|| args.value("buttons")).transpose()?;
    let (settings, look) = (args.bool_or("settings", true)?, args.bool_or("dry_run", false)?);
    if look || !args.bool_or("confirm", false)? {
        let p = match with {
            Some(w) => Box::pin(plan(ctx, id, w, settings, buttons)).await?,
            None => return Err(AreaError::new(409, "needs_confirmation", "Nothing was changed. The new device is added first, then everything that fits it moves over. Send confirm: true to do it, or add it yourself and look at replace_plan.")),
        };
        if look {
            return Ok(p);
        }
        let stay: Vec<&str> = p["rows"].as_array().into_iter().flatten().filter(|r| r["ok"] == false).filter_map(|r| r["text"].as_str()).collect();
        let stays = if stay.is_empty() { "Nothing stays behind.".to_string() } else { format!("{} stay on the old one: {}.", stay.len(), stay.iter().take(5).copied().collect::<Vec<_>>().join("; ")) };
        let gone = if args.bool_or("remove", false)? { " The old one is removed after that, with what stays on it." } else { "" };
        return Err(AreaError::new(409, "needs_confirmation", format!("Nothing was changed. {} takes the place of {}: {} connections, steps, scripts and scenes move. {stays}{gone} Send confirm: true to do it.", p["to"].as_str().unwrap_or(""), p["from"].as_str().unwrap_or(""), p["ready"])).with_detail(p));
    }
    let mut back = Back::default();
    match Box::pin(work(ctx, args, id, with, driver, settings, buttons, &mut back)).await {
        Ok(v) => Ok(v),
        Err(e) if back.0.is_empty() => Err(e),
        Err(e) => {
            write::changed(ctx, "replaced", id);
            Err(AreaError { message: format!("{} It was not finished. Undo takes back what was done before that.", e.message), ..e }.with_detail(json!({ "undo": back.calls().iter().map(wrapped).collect::<Vec<_>>() })))
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn work(ctx: &Ctx, args: &Args, id: i64, with: Option<i64>, driver: Option<&str>, settings: bool, buttons: Option<&Value>, back: &mut Back) -> AreaResult {
    let mut items = crate::items(ctx).await?;
    let mut notes: Vec<String> = Vec::new();
    let with = match (with, driver) {
        (Some(w), _) => w,
        (None, file) => {
            let old = items.by_id(id).ok_or_else(|| not_found(id))?;
            let name = model::shown(model::resolve(&items, old).device).name.clone();
            let v = Box::pin(write::add_device(ctx, &Args::new(json!({ "parent": id, "driver": file, "name": name })), true)).await?;
            back.add(KEY, &v["undo"]);
            notes.extend(v["note"].as_str().map(str::to_string));
            items = crate::items_fresh(ctx).await?;
            v["id"].as_i64().unwrap_or(0)
        }
    };
    let two = two(&items, id, with)?;
    let mut keys = match two.kind {
        Old::Keypad => Some(Box::pin(keys(ctx, &items, &two, buttons)).await?),
        _ => None,
    };
    let mut remove = args.bool_or("remove", false)?;
    // What a person was told would stay. When it turns out to be more, nothing is removed. About a
    // device that was only added now nobody could be told anything.
    let told = if remove && driver.is_none() { hanging(&Box::pin(plan(ctx, id, with, settings, buttons)).await?, |r| r["ok"] == false).len() } else { 0 };
    // The rooms that show it, before anything moves: a player that is not connected any more is in no menu.
    let mut shown = Vec::new();
    for (a, b, _) in &two.parts {
        shown.push((*a, *b, Box::pin(menus::showing(ctx, *a)).await?));
    }

    // 1. What is set on it, with its buttons.
    let mut taken = Taken::default();
    if settings {
        let r = async {
            if two.same_driver {
                Box::pin(bulk::take_properties(ctx, &items, two.old, two.new, false, &mut taken)).await?;
            }
            for (a, b, _) in two.parts.iter().filter(|p| p.2) {
                let buttons = takes_buttons(ctx, &items, *a, *b).await?;
                Box::pin(setup::carry(ctx, *a, *b, Take { look: false, buttons, own: false }, &mut taken)).await?;
            }
            Ok::<(), AreaError>(())
        }
        .await;
        back.0.append(&mut taken.undo);
        r?;
    }
    if let Some(k) = keys.as_mut() {
        for (at, high, name) in std::mem::take(&mut k.make) {
            let v = Box::pin(setup::add_button(ctx, k.part, "button", Some(at), Some(&name), high)).await?;
            back.add(KEY, &v["undo"]);
        }
    }

    // 2. The names. Not only for people: a controller tells the buttons of a keypad in its list of
    // all items only after something in the project tree changed, and the next steps look there.
    let named = args.bool_or("name", true)?;
    for (a, b, _) in &two.parts {
        let of = |id: i64| items.by_id(id).map(|n| n.name.clone()).unwrap_or_default();
        let names = if named { vec![(*a, format!("{} (old)", of(*a))), (*b, of(*a))] } else { vec![(*b, format!("{} (new)", of(*b))), (*b, of(*b))] };
        for (id, name) in names {
            let v = Box::pin(write::rename(ctx, id, &name)).await?;
            back.add(KEY, &v["undo"]);
        }
    }

    // 3. Programming, connections and scenes.
    let light = |id: i64| items.by_id(id).map(file) == Some("light_v2.c4i");
    for (a, b, _) in two.parts.iter().filter(|p| light(p.0) && light(p.1)) {
        Box::pin(presets(ctx, *a, *b, back)).await?;
    }
    let (translated, joined) = if two.kind == Old::No { (0, 0) } else { Box::pin(translate(ctx, &two, keys.as_ref(), back)).await? };
    let which = json!({ "from": two.from, "to": two.to, "scenes": false, "events": two.kind == Old::No, "connections": two.kind != Old::Keypad });
    let mut moved = json!({ "scripts": translated, "connections": joined, "scenes": 0 });
    if ask(ctx, "find", "swap_plan", which.clone()).await?["ready"].as_i64().unwrap_or(0) > 0 {
        let mut go = which;
        go["confirm"] = json!(true);
        let v = match ask(ctx, "find", "swap", go).await {
            Ok(v) => v,
            Err(e) => {
                back.add("find", &e.detail.as_ref().map(|d| d["undo"].clone()).unwrap_or_default());
                return Err(e);
            }
        };
        moved["scripts"] = json!(v["scripts_changed"].as_u64().unwrap_or(0) + translated as u64);
        moved["connections"] = json!(v["connections_moved"].as_u64().unwrap_or(0) + joined as u64);
        back.add("find", &v["undo"]);
    }
    let mut scenes = 0;
    for (a, b, _) in two.parts.iter().filter(|p| items.by_id(p.1).map(file) == Some("light_v2.c4i")) {
        scenes += Box::pin(into_scenes(ctx, *a, *b, back, &mut notes)).await?;
    }
    moved["scenes"] = json!(scenes);

    // 4. The place in the tree: right behind the old one.
    items = crate::items_fresh(ctx).await?;
    if args.bool_or("room", true)? {
        let next = |id: i64| {
            let n = items.by_id(id)?;
            let all: Vec<i64> = items.by_id(n.parent)?.children.iter().filter(|c| c.item_type != t::AGENT).map(|c| c.id).collect();
            let at = all.iter().position(|c| *c == id)?;
            Some((n.parent, all.get(at + 1).copied()))
        };
        if let Some((room, after)) = next(two.old).filter(|n| n.1 != Some(two.new)) {
            let v = Box::pin(write::moved(ctx, &Args::new(json!({ "id": two.to, "parent": room, "before": after })))).await?;
            back.add(KEY, &v["undo"]);
            items = crate::items_fresh(ctx).await?;
        }
    }

    // 5. What else names it: load groups and the menus of the rooms. None of it stops the rest.
    for (a, b, _) in two.parts.iter().filter(|p| p.2 && items.by_id(p.0).map(file) == Some("light_v2.c4i")) {
        for (group, lights, certain) in Box::pin(lists::groups_with(ctx, &items, *a)).await? {
            let mut want: Vec<i64> = lights.iter().map(|l| if l == a { *b } else { *l }).collect();
            let mut seen = HashSet::new();
            want.retain(|l| seen.insert(*l));
            let r = async {
                let mut undo = Box::pin(lists::set_group(ctx, group, &want)).await?["undo"].clone();
                let r = if certain == Some(*a) { Some(Box::pin(setup::set(ctx, group, "group.SPECIFIC_LOAD", &json!(b.to_string()))).await) } else { None };
                // The certain light can only be named when it is in the group again.
                if let (Some(u), Some(Ok(v))) = (undo.as_array_mut(), &r) {
                    u.extend(v["undo"].as_array().into_iter().flatten().cloned());
                }
                back.add(KEY, &undo);
                r.transpose().map(drop)
            };
            if let Err(e) = r.await {
                let name = items.by_id(group).map(|n| n.name.clone()).unwrap_or_default();
                notes.push(format!("The load group {name} still works the old light: {}", e.message));
            }
        }
    }
    for (a, b, menus) in &shown {
        match Box::pin(menus::stand_in(ctx, menus, *a, *b)).await {
            Ok(undo) => back.add(KEY, &json!(undo)),
            Err(e) => notes.push(format!("Its place in the menus of the rooms was not taken over: {}", e.message)),
        }
    }
    if args.bool_or("address", false)? {
        let net = |id: i64| ask(ctx, "connections", "network_device", json!({ "id": id }));
        match (address(&net(two.old).await?), address(&net(two.new).await?)) {
            (Some(a), Some(b)) if !a.2.is_empty() => {
                for (op, send) in [("network_clear", json!({ "device": a.0, "binding": a.1 })), ("network_set", json!({ "device": b.0, "binding": b.1, "address": a.2 }))] {
                    let v = ask(ctx, "connections", op, send).await?;
                    back.add("connections", &v["undo"]);
                }
            }
            _ => notes.push("There was no network address to take over.".into()),
        }
    }

    // 6. What still hangs on the old one, asked again; then it goes, if it should.
    let left = hanging(&Box::pin(plan(ctx, two.from, two.to, false, buttons)).await?, |r| !r["note"].as_str().is_some_and(|n| n.contains("already in this")));
    let (mut copy, mut undo) = (Value::Null, json!(back.way(&[two.from, two.to])));
    if remove && left.len() > told {
        remove = false;
        notes.push(if driver.is_some() { "The old one was not removed, because not everything of it has a place on the new one." } else { "The old one was not removed: more stays on it than was to be expected." }.into());
    }
    if remove {
        let v = Box::pin(bulk::remove(ctx, &[two.from], None, args.bool_or("keep_copy", true)?, false)).await?;
        copy = v["copy"].clone();
        // What was removed cannot be put back by the controller, only by the saved project.
        undo = json!([]);
    }
    write::changed(ctx, "replaced", two.to);
    let items = crate::items_fresh(ctx).await?;
    let node = items.by_id(two.to).ok_or_else(|| not_found(two.to))?;
    Ok(json!({
        "id": two.to, "deviceId": two.new, "name": node.name, "place": with_room(&items, node), "moved": moved,
        "settings": { "set": once(taken.set), "left": once(taken.left) }, "left": left, "notes": notes,
        "old": if remove { Value::Null } else { json!(two.from) }, "copy": copy, "undo": undo,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(kind: Old) -> Two {
        Two { old: 10, new: 20, from: 11, to: 21, kind, same_driver: false, parts: vec![(11, 21, false)], all: HashSet::new() }
    }

    #[test]
    fn the_new_buttons_fill_the_keypad() {
        assert_eq!(fill(1), [(0, 3)]);
        assert_eq!(fill(2), [(0, 3), (3, 3)]);
        assert_eq!(fill(3), [(0, 2), (2, 2), (4, 2)]);
        assert_eq!(fill(6).len(), 6);
        assert_eq!(fill(0), []);
    }

    /// As the controller itself does it (3.4.2).
    #[test]
    fn events_of_old_kinds_get_the_number_that_says_the_same() {
        let light = events(&pair(Old::Light), None);
        assert!(light.contains(&((11, 1), (21, 5002))) && light.contains(&((11, 5), (21, 5000))));
        let k = Keys { part: 21, old: vec![], new: vec![(0, "Lamp".into()), (3, "Fan".into())], pairs: vec![(0, 0), (5, 3)], make: vec![] };
        assert_eq!(events(&pair(Old::Keypad), Some(&k)), [((11, 1), (21, 5001)), ((11, 2), (21, 5000)), ((11, 11), (21, 5301)), ((11, 12), (21, 5300))]);
        assert_eq!(k.new_name(5), Some("Fan"));
        assert_eq!(k.new_name(1), None);
        assert_eq!(events(&pair(Old::No), None), []);
    }

    /// What the controller's own `REPLACE_LIGHT` made of them (3.4.2).
    #[test]
    fn an_old_light_s_commands_are_written_for_a_new_one() {
        let step = |name: &str, params: &str| format!("<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>{name}</command><params>{params}</params></devicecommand>");
        let asks = |name: &str, params: &str| format!("<deviceconditional owneridtype=\"\" owneriditem=\"-1\"><name>{name}</name><params>{params}</params></deviceconditional>");
        let same = |a: Option<String>, b: String| assert_eq!(a.map(|a| Element::parse(&a).unwrap().to_xml()), Some(Element::parse(&b).unwrap().to_xml()));
        let int = |name: &str, v: &str| format!("<param><name>{name}</name><value type=\"INT\"><static>{v}</static></value></param>");
        same(translated(&step("PUSH_TOP_BUTTON", "")), step("BUTTON_ACTION", &(int("ACTION", "1") + &int("BUTTON_ID", "0"))));
        same(translated(&step("RELEASE_TOGGLE_BUTTON", "")), step("BUTTON_ACTION", &(int("ACTION", "0") + &int("BUTTON_ID", "2"))));
        let rgb = "<param><name>RGB</name><value type=\"COLOR_STR\"><static>ff0000</static></value></param>";
        same(translated(&step("SET_BOTTOM_LED_OFF", rgb)), step("SET_BUTTON_COLOR", &(int("BUTTON_ID", "1") + &rgb.replace("RGB", "OFF_COLOR"))));
        same(translated(&step("SET_ALL_LED", rgb)), step("SET_ALL_LED", &rgb.replace("RGB", "COLOR")));
        // A colour that comes from a variable stays one.
        let var = rgb.replace("<static>ff0000</static>", "<variable>1000</variable><device>7</device>");
        assert!(translated(&step("SET_TOP_LED_ON", &var)).unwrap().contains("<variable>1000</variable><device>7</device>"));
        same(translated(&asks("ON", "")), asks("LOAD_ON", ""));
        same(translated(&asks("LEVEL", &int("SETTING", "50"))), asks("IS_LEVEL", &int("SETTING", "50")));
        // Called the same on both, and unknown to a new one.
        for (name, fits) in [("ON", true), ("RAMP_TO_LEVEL", true), ("START_SOMETHING", false)] {
            assert_eq!(translated(&step(name, "")), None);
            assert_eq!(understood(&step(name, "")), fits, "{name}");
        }
    }

    #[test]
    fn a_script_is_written_for_the_new_light_at_every_depth() {
        let on = "<deviceconditional><name>ON</name><params/></deviceconditional>";
        let strange = "<devicecommand><command>START_SOMETHING</command><params/></devicecommand>";
        let of_a_variable = "<deviceconditional owneridtype=\"variable\" owneriditem=\"1000\"><name>ON</name><params/></deviceconditional>";
        let was = json!([
            { "id": 1, "device": 11, "xml": on, "expr": [], "steps": [{ "id": 2, "device": 11, "xml": "<devicecommand><command>OFF</command><params/></devicecommand>" }] },
            { "id": 3, "device": 100, "xml": "", "expr": [{ "id": 4, "device": 11, "xml": on }, { "id": 5, "device": 11, "xml": of_a_variable }], "steps": [] },
            { "id": 6, "device": 11, "xml": strange },
            { "id": 7, "device": 12, "xml": on },
        ]);
        let now = rewritten(&was, 11, 21);
        assert_eq!((&now[0]["device"], &now[0]["steps"][0]["device"]), (&json!(21), &json!(21)));
        assert!(now[0]["xml"].as_str().unwrap().contains("LOAD_ON"));
        assert_eq!(now[0]["steps"][0]["xml"], was[0]["steps"][0]["xml"]);
        assert_eq!((&now[1]["expr"][0]["device"], &now[1]["expr"][1]["device"]), (&json!(21), &json!(11)), "a variable is for swap");
        // What the new one cannot do stays where it is, and so does what belongs to others.
        assert_eq!((&now[2], &now[3]), (&was[2], &was[3]));
        assert_eq!(line(&was, 2).unwrap()["id"], 2);
        assert!(line(&was, 9).is_none());
    }

    #[test]
    fn a_preset_is_named_by_the_number_it_has_on_the_new_light() {
        let p = |name: &str, v: i64| format!("<param><name>{name}</name><value type=\"INTEGER\"><static>{v}</static></value></param>");
        let step = |params: String| format!("<devicecommand><command>SET</command><params>{params}</params></devicecommand>");
        let twin = |list: &str, id: i64| match (list, id) { ("Level", 1002) => Some(1001), ("Color", 2) => Some(5), _ => None };
        let is = |xml: String| renumbered(&xml, &twin);
        assert_eq!(is(step(p("RATE", 1002) + &p("LIGHT_BRIGHTNESS_TARGET_PRESET_ID", 1002))), Some(step(p("RATE", 1002) + &p("LIGHT_BRIGHTNESS_TARGET_PRESET_ID", 1001))));
        // A colour of the light itself, and one of the colour agent, which every light has.
        assert_eq!(is(step(p("PRESET_ID", 2) + &p("PRESET_ORIGIN", 1) + &p("FADE_PRESET_ID", 2) + &p("FADE_PRESET_ORIGIN", 2))), Some(step(p("PRESET_ID", 5) + &p("PRESET_ORIGIN", 1) + &p("FADE_PRESET_ID", 2) + &p("FADE_PRESET_ORIGIN", 2))));
        assert_eq!(is(step(p("PRESET_ID", 7))), None);
        assert_eq!(is("<devicecommand><command>ON</command></devicecommand>".into()), None);
    }

    #[test]
    fn a_light_is_in_a_scene_the_way_the_other_was() {
        let m = json!({ "device_id": 11, "name": "Old", "flash": true, "track_level": 100, "level_presets": [{ "id": 1002, "name": "Cozy", "level": 30 }, { "id": 1003, "name": "Mine", "level": 20 }], "color_presets": [{ "id": 4, "name": "Rose" }], "elements": [
            { "level_enabled": true, "level": 30, "level_preset_id": 1002, "level_rate": 750, "color_enabled": false, "color_rate": 1000 },
            { "level_enabled": true, "level": 20, "level_preset_id": 1003, "level_rate": 750, "color_enabled": true, "color_rate": 900, "color_preset_id": 4, "color_preset_origin": 1 },
            { "level_enabled": true, "level": 60, "level_preset_id": 0, "level_rate": 750, "color_enabled": true, "color_rate": 750, "color_preset_id": 4, "color_preset_origin": 2 },
        ] });
        let same = json!({ "device_id": 21, "name": "New", "load": "dimmer", "one_action": false, "can_flash": true, "colors": true, "color_fade": 2, "level_presets": [{ "id": 1000, "name": "Cozy", "level": 35 }], "color_presets": [{ "id": 8, "name": "Rose" }] });
        let (v, notes) = fitted(&m, &same);
        assert_eq!((&v["device_id"], &v["name"], &v["flash"], &v["track_level"]), (&json!(21), &json!("New"), &json!(true), &json!(100)));
        let e = |v: &Value, n: usize, k: &str| v["elements"][n][k].clone();
        // The preset by its own number and level; one it does not have is the level it stood for.
        assert_eq!((e(&v, 0, "level_preset_id"), e(&v, 0, "level"), e(&v, 1, "level_preset_id"), e(&v, 1, "level")), (json!(1000), json!(35), json!(0), json!(20)));
        assert_eq!((e(&v, 1, "color_preset_id"), e(&v, 2, "color_preset_id")), (json!(8), json!(4)), "those of the colour agent are everybody's");
        assert!(notes.is_empty(), "{notes:?}");
        // One that cannot do all of it gets what it can, and it is said.
        let mut less = same.clone();
        (less["load"], less["colors"], less["can_flash"]) = (json!("switch"), json!(false), json!(false));
        let (v, notes) = fitted(&m, &less);
        assert_eq!((e(&v, 0, "level"), e(&v, 2, "level"), e(&v, 2, "color_enabled"), &v["flash"]), (json!(100), json!(100), json!(false), &json!(false)));
        assert_eq!(notes, ["goes fully on: it does not dim", "has no color", "cannot flash"]);
        let mut old = same;
        (old["one_action"], old["color_fade"]) = (json!(true), json!(1));
        assert_eq!((fitted(&m, &old).0["elements"].as_array().unwrap().len(), fitted(&m, &old).1), (1, vec!["takes only the first of its timed actions"]));
    }

    #[test]
    fn the_way_back_runs_from_the_last_to_the_first() {
        let mut b = Back::default();
        b.add(KEY, &json!([{ "op": "rename", "args": 1 }]));
        b.add("programming", &json!([{ "op": "restore", "args": 2 }, { "op": "restore", "args": 3 }]));
        b.add("find", &Value::Null);
        assert_eq!(b.calls(), [json!({ "op": "restore", "args": 2, "area": "programming" }), json!({ "op": "restore", "args": 3, "area": "programming" }), json!({ "op": "rename", "args": 1 })]);
    }
}
