//! What a removal took, kept so that Undo can make it again.
//!
//! The controller has no call that brings an item back: it can only be made again, and then it has
//! other numbers. So `remove` first writes down what it is about to take (`keep`): where everything
//! stood, what was set in each driver and on each page, the connections, the scripts on its events,
//! the scripts elsewhere that name it, the lighting scenes, the load groups, the menus of the rooms
//! and the network addresses. `put_back` makes the items again and gives all of that back, with the
//! new numbers in place of the old ones, and says what it could not bring back.
//!
//! It is kept in memory, as the undo list itself is: a copy of the settings of a device can hold
//! what it knows of the house, and nothing of it is written to a file here. The project file that
//! `remove` saves first stays the way back for another day.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use c4_area_programming::again::{self, Swap, Was as Lines};

use c4_ctx::c4_core::decode::{self, ItemNode};
use c4_ctx::c4_core::item_type as t;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use tokio::sync::OnceCell;

use crate::bulk;
use crate::menus::Entry;
use crate::replace::{self, ask};
use crate::setup::{self, Take, Taken, Was};
use crate::write::{self, back};
use crate::{detail, lists, menus, model, KEY};

/// One device as it was.
struct Device {
    /// Its driver item and its row in the tree.
    old: i64,
    shown: i64,
    file: String,
    name: String,
    /// Its parts in order, the row first: number and name.
    parts: Vec<(i64, String)>,
    /// What was set in its driver (`bulk::set_in_driver`).
    properties: Vec<Value>,
    /// What stood on the pages of each part.
    pages: Vec<(i64, Was)>,
    /// When it is a load group: the part, its lights and the certain one.
    groups: Vec<(i64, Vec<i64>, Option<i64>)>,
    /// The load groups of others that worked one of its lights: group, light.
    in_groups: Vec<(i64, i64)>,
    /// Its network addresses, as `connections/network_device` tells them.
    net: Vec<Value>,
    /// The menus of the rooms that offered a part: part, then room, menu and everything in it.
    menus: Vec<(i64, Vec<(i64, &'static str, Vec<Entry>)>)>,
}
/// A site, building, floor or room as it was, with what was in it.
struct Place {
    old: i64,
    kind: &'static str,
    name: String,
    template: Option<&'static str>,
    /// The settings of a room.
    room: Value,
    inside: Vec<Piece>,
}
enum Piece {
    Device(Box<Device>),
    Place(Place),
}
/// A script that is about something that goes, and what it is called.
struct Script {
    was: Lines,
    title: String,
    /// The device or agent its event belongs to, by name.
    on: String,
    /// How each line reads, by its number.
    said: HashMap<i64, String>,
}
/// A connection: the end that gives, the end that takes, and what goes over it.
#[derive(Clone, Debug, PartialEq)]
struct Joint {
    from: (i64, i64),
    to: (i64, i64),
    classes: Vec<String>,
}
/// Every menu of a room: its name and what is in it.
type RoomMenus = Vec<(&'static str, Vec<menus::Line>)>;
/// What an agent has, by name: to see afterwards whether something is missing or came by itself.
const LISTS: [(&str, &str, &str); 6] = [("scenes", "scenes", "lighting scene"), ("macros", "macros", "macro"), ("timers", "timers", "timer"), ("schedule", "entries", "scheduled event"), ("announcements", "announcements", "announcement"), ("media_scenes", "scenes", "media scene")];
/// Whether `now` is `before` with nothing but lines left out.
pub(crate) fn only_less(before: &str, now: &str) -> bool {
    let mut old = before.lines().map(str::trim).filter(|l| !l.is_empty());
    now.lines().map(str::trim).filter(|l| !l.is_empty()).all(|l| old.any(|o| o == l))
}
pub(crate) struct Gone {
    token: u64,
    system: String,
    /// Each with the place it stood in and what came after it there.
    tops: Vec<(Piece, i64, Option<i64>)>,
    /// Every item that went: its place and its name. A driver with parts has no name of its own here.
    inside: BTreeMap<i64, (i64, Option<String>)>,
    /// The bands of the house (Cable TV, UHF/VHF) that did not go with it: number, place, driver file.
    bands: Vec<(i64, i64, String)>,
    /// Connections with others and among them. Nothing when they could not be read.
    links: Option<Vec<Joint>>,
    scripts: Vec<Script>,
    /// The menus of the rooms that go.
    rooms: Vec<(i64, String, RoomMenus)>,
    /// Announcements and media scenes that play in a room that goes: the op that lists them, the one that writes them.
    records: Vec<(&'static str, &'static str, Value)>,
    /// The names in [`LISTS`].
    lists: Vec<Option<Vec<String>>>,
    /// Lighting scenes: scene, its name, the light, and what the light did in it.
    scenes: Vec<(i64, String, i64, Value)>,
    /// Said when it is kept: what will not come back.
    lost: Vec<String>,
    /// The controllers that go, by name, and the scheduled events that look for updates: a controller makes these when it is
    /// added and leaves the ones there are, so they come twice. Known beforehand, and told with the removal.
    controllers: Vec<String>,
    updates: Vec<String>,
}

static GONE: Mutex<Vec<Gone>> = Mutex::new(Vec::new());
/// How many removals can be taken back. The undo list is longer, and says so when one is too old.
const KEPT: usize = 40;

fn next_token() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn template_of(n: &ItemNode) -> Option<&'static str> {
    let kind = model::kind(n);
    let image = n.small_image.as_deref().unwrap_or("").rsplit(['\\', '/']).next().unwrap_or("").to_string();
    crate::catalog::TEMPLATES.iter().find(|x| x.kind == kind && x.image == image).map(|x| x.name)
}

/// One row of the tree with everything that is needed to make it again. What cannot be read is
/// said in `lost`; it never stops a removal.
async fn piece(ctx: &Ctx, items: &Items, n: &ItemNode, stored: &OnceCell<menus::Stored>, lost: &mut Vec<String>) -> Piece {
    let name = model::shown(n).name.clone();
    if !matches!(n.item_type, t::DRIVER | t::PROXY) {
        let room = match n.item_type {
            t::ROOM => match detail::get_item(ctx, n.id).await {
                Ok(i) => detail::room_values(model::state_of(&i).as_ref()),
                Err(e) => {
                    lost.push(format!("The settings of {name} could not be read ({}), they do not come back.", e.message));
                    Value::Null
                }
            },
            _ => Value::Null,
        };
        let mut inside = Vec::new();
        for c in n.children.iter().filter(|c| c.item_type != t::AGENT) {
            inside.push(Box::pin(piece(ctx, items, c, stored, lost)).await);
        }
        return Piece::Place(Place { old: n.id, kind: model::kind(n), name, template: template_of(n), room, inside });
    }
    let shown = model::shown(n);
    let proxies = model::resolve(items, n).proxies;
    let parts: Vec<(i64, String)> = if proxies.is_empty() { vec![(n.id, n.name.clone())] } else { proxies.iter().map(|p| (p.id, p.name.clone())).collect() };
    let properties = match bulk::set_in_driver(ctx, items, n.id).await {
        Ok(p) => p,
        Err(e) => {
            lost.push(format!("{name}: the settings of its driver could not be read ({}), it comes back with those of a new one.", e.message));
            Vec::new()
        }
    };
    for p in properties.iter().filter(|p| p["password"] == true && p["has_value"] == true) {
        lost.push(format!("{name}: \"{}\" is a password, enter it again.", p["name"].as_str().unwrap_or("")));
    }
    let mut d = Device { old: n.id, shown: shown.id, file: model::driver_file(items, n).unwrap_or_default(), name: name.clone(), parts, properties, pages: Vec::new(), groups: Vec::new(), in_groups: Vec::new(), net: Vec::new(), menus: Vec::new() };
    for (part, _) in d.parts.clone() {
        match setup::was(ctx, part).await {
            Ok(w) => d.pages.push((part, w)),
            Err(e) => lost.push(format!("{name}: what is set on its page could not be read ({}).", e.message)),
        }
        if items.by_id(part).is_some_and(|p| p.driver_file.as_deref() == Some("light_v2.c4i")) {
            if let Ok(Some((lights, certain))) = Box::pin(lists::group_of(ctx, part)).await {
                d.groups.push((part, lights, certain));
            }
            if let Ok(all) = Box::pin(lists::groups_with(ctx, items, part)).await {
                d.in_groups.extend(all.into_iter().filter(|g| g.0 != part).map(|g| (g.0, part)));
            }
        }
        if let Ok(known) = stored.get_or_try_init(|| menus::stored_in(ctx, items)).await {
            if let Ok(m) = Box::pin(menus::standing(ctx, items, part, known)).await {
                if !m.is_empty() {
                    d.menus.push((part, m));
                }
            }
        }
    }
    if let Ok(v) = ask(ctx, "connections", "network_device", json!({ "id": n.id })).await {
        d.net = v["rows"].as_array().into_iter().flatten().filter(|r| r["identified"] == true).cloned().collect();
    }
    Piece::Device(Box::new(d))
}

fn every_device<'a>(p: &'a Piece, out: &mut Vec<&'a Device>) {
    match p {
        Piece::Device(d) => out.push(d),
        Piece::Place(pl) => pl.inside.iter().for_each(|c| every_device(c, out)),
    }
}

/// The device an item is a part of.
fn device_of(items: &Items) -> impl Fn(i64) -> Option<i64> + '_ {
    move |id| items.by_id(id).map(|n| model::resolve(items, n).device.id)
}

/// The connections of these items with others and with each other. Not the ones inside one device.
fn joined(device: &dyn Fn(i64) -> Option<i64>, ends: &[decode::Binding], inside: &HashSet<i64>) -> Vec<Joint> {
    let mut out: BTreeMap<((i64, i64), (i64, i64)), Vec<String>> = BTreeMap::new();
    for b in ends.iter().filter(|b| b.is_bound) {
        for o in &b.bound {
            if device(b.device_id) == device(o.device_id) || !(inside.contains(&b.device_id) || inside.contains(&o.device_id)) {
                continue;
            }
            let (a, z) = ((b.device_id, b.binding_id), (o.device_id, o.binding_id));
            let list = out.entry(if b.provider { (a, z) } else { (z, a) }).or_default();
            let classes = if o.classes.is_empty() { b.classes.iter().take(1).map(|c| c.class.clone()).collect() } else { o.classes.clone() };
            for c in classes {
                if !list.contains(&c) {
                    list.push(c);
                }
            }
        }
    }
    out.into_iter().map(|((from, to), classes)| Joint { from, to, classes }).collect()
}

/// The names in one of [`LISTS`]: none when the project does not have that agent, nothing when it could not be read.
async fn names_in(ctx: &Ctx, at: usize) -> Option<Vec<String>> {
    let (op, key, _) = LISTS[at];
    if matches!(op, "scenes" | "announcements" | "media_scenes") {
        let ctx = ctx.clone();
        // A task of its own, as in `ask`.
        return match tokio::spawn(c4_ctx::carry(async move { c4_area_agents::names(&ctx, op).await })).await.ok()? {
            Ok(names) => Some(names),
            Err(e) if e.code == "not_found" => Some(Vec::new()),
            Err(_) => None,
        };
    }
    let v = match ask(ctx, "agents", op, json!({})).await {
        Ok(v) => v,
        Err(e) if e.code == "not_found" => return Some(Vec::new()),
        Err(_) => return None,
    };
    Some(v[key].as_array()?.iter().filter_map(|x| x["name"].as_str()).map(str::to_string).collect())
}
/// What is in `a` and not in `b`; the same name twice counts twice.
fn less(a: &[String], b: &[String]) -> Vec<String> {
    let mut b = b.to_vec();
    a.iter().filter(|n| match b.iter().position(|x| x == *n) { Some(i) => { b.remove(i); false } None => true }).cloned().collect()
}
/// The agents that have a script for a room under a number made of the number of the room: the room of such an event.
fn room_of_event(file: &str, event: i64) -> Option<i64> {
    if file.contains("agent_custombuttons") {
        return Some(event / 1000);
    }
    if file.contains("agent_wakeup") {
        return [60_000, 70_000].iter().map(|n| event - n).find(|r| (1..10_000).contains(r));
    }
    None
}

/// How a script reads now; empty when it has no lines.
pub(crate) async fn reads(ctx: &Ctx, device: i64, event: i64) -> String {
    match ask(ctx, "programming", "export", json!({ "device": device, "event": event })).await {
        Ok(v) => v["text"].as_str().unwrap_or("").to_string(),
        Err(_) => String::new(),
    }
}

/// The controller does not answer: then nothing is removed, as nothing could bring it back. Anything else that cannot be read,
/// such as an agent that refuses or was silent before (`fresh`: since this removal began), keeps nobody from a removal.
fn silent(e: AreaError, fresh: bool, what: &str) -> Result<String, AreaError> {
    if matches!(e.code.as_str(), "timeout" | "director_unreachable") || fresh && e.code == "quiet" {
        return Err(stands_still(what));
    }
    Ok(e.message)
}
fn stands_still(what: &str) -> AreaError {
    AreaError::new(503, "controller_silent", format!("Nothing was removed: the controller did not answer while {what} were written down for Undo. Wait half a minute and try again."))
}

/// Write down everything about these rows before they are removed. Fails only when the controller does not answer: what else
/// could not be read is told in the answer of `remove`.
pub(crate) async fn keep(ctx: &Ctx, items: &Items, tops: &[&ItemNode]) -> Result<Gone, AreaError> {
    let d = crate::director(ctx).await?;
    let began = d.gave_up();
    let fresh = || d.gave_up() != began;
    let mut lost = Vec::new();
    let inside = bulk::everything_in(tops);
    let mut out = Gone { token: next_token(), system: bulk::system(ctx), tops: Vec::new(), inside: BTreeMap::new(), bands: Vec::new(), links: None, scripts: Vec::new(), rooms: Vec::new(), records: Vec::new(), lists: Vec::new(), scenes: Vec::new(), lost: Vec::new(), controllers: Vec::new(), updates: Vec::new() };
    for id in &inside {
        let Some(n) = items.by_id(*id) else { continue };
        let parts = n.item_type == t::DRIVER && n.children.iter().any(|c| c.item_type == t::PROXY);
        out.inside.insert(*id, (n.parent, (!parts).then(|| n.name.clone())));
    }
    out.bands = items.all().iter().filter(|n| !inside.contains(&n.id) && bulk::node_band_class(n).is_some()).map(|n| (n.id, n.parent, n.driver_file.clone().unwrap_or_default())).collect();
    // What the rooms store is read once for all devices, and only when there is one.
    let stored = OnceCell::new();
    for n in tops {
        // Where it stands: before the next of its neighbours, or last.
        let next = items.by_id(n.parent).and_then(|p| {
            let at = p.children.iter().position(|c| c.id == n.id)?;
            p.children[at + 1..].iter().find(|c| c.item_type != t::AGENT && !inside.contains(&c.id)).map(|c| model::shown(c).id)
        });
        out.tops.push((Box::pin(piece(ctx, items, n, &stored, &mut lost)).await, n.parent, next));
    }
    let all: Vec<i64> = inside.iter().copied().collect();
    match bulk::ends_of(ctx, &all).await {
        Ok(ends) => out.links = Some(joined(&device_of(items), &ends, &inside)),
        Err(e) => lost.push(format!("Its connections could not be read ({}), make them again.", silent(e, true, "its connections")?)),
    }
    let file = |id: i64| items.by_id(id).and_then(|n| n.driver_file.clone()).unwrap_or_default();
    match again::all(ctx).await {
        Ok(all) => {
            let all: Vec<Lines> = all.into_iter().filter(|w| {
                // What stands under a number that is nobody's was left by an earlier removal, and is not this one's.
                // (Programming Control and Variables have a number and are no items.)
                let dead = w.device > 0 && w.device < i64::from(i32::MAX) && items.by_id(w.device).is_none() && !matches!(w.device, 100_000 | 100_001);
                !dead && (inside.contains(&w.device) || again::items_in(&w.script).is_ok_and(|i| !i.is_disjoint(&inside)))
            }).collect();
            let mut said = if all.is_empty() { Vec::new() } else { again::read_out(ctx, &all).await.unwrap_or_default() }.into_iter();
            for was in all {
                let on = items.by_id(was.device).map(|n| detail::with_room(items, n)).unwrap_or_else(|| "Variables".into());
                let (title, said) = said.next().unwrap_or_else(|| (on.clone(), HashMap::new()));
                // The room of its event has another number afterwards, and the agent has nothing for that.
                if !inside.contains(&was.device) && room_of_event(&file(was.device), was.event).is_some_and(|r| inside.contains(&r)) {
                    lost.push(format!("The script \"{title}\" does not come back: it belongs to a list of the room that went."));
                    continue;
                }
                out.scripts.push(Script { was, title, on, said });
            }
        }
        Err(e) => lost.push(format!("The programming could not be read ({}), it does not come back.", silent(e, true, "the scripts")?)),
    }
    // What agents have for a room that goes.
    for r in inside.iter().filter_map(|id| items.by_id(*id)).filter(|n| n.item_type == t::ROOM) {
        match Box::pin(menus::whole(ctx, r.id)).await {
            Ok(m) => out.rooms.push((r.id, r.name.clone(), m)),
            Err(e) => lost.push(format!("The menus of {} could not be read ({}).", r.name, silent(e, true, "the menus of the room")?)),
        }
    }
    if !out.rooms.is_empty() {
        let rooms: Vec<i64> = out.rooms.iter().map(|r| r.0).collect();
        let has = |part: &str| items.all().iter().any(|n| n.item_type == t::AGENT && n.driver_file.as_deref().is_some_and(|f| f.contains(part)));
        for (agent, op, key, write) in [("agent_announcements", "announcements", "announcements", "announcement_save"), ("agent_audioscenes", "media_scenes", "scenes", "media_scene_save")] {
            if !has(agent) {
                continue;
            }
            // Which rooms have sound is a question to each room of the house, and is not needed here.
            let args = if op == "announcements" { json!({ "sound": false }) } else { json!({}) };
            match ask(ctx, "agents", op, args).await {
                Ok(v) => out.records.extend(v[key].as_array().into_iter().flatten().filter(|x| x["rooms"].as_array().is_some_and(|l| l.iter().any(|r| r["id"].as_i64().is_some_and(|r| rooms.contains(&r))))).map(|x| (op, write, x.clone()))),
                Err(e) => lost.push(format!("The {} could not be read ({}): see whether they still play in the room.", op.replace('_', " "), silent(e, fresh(), &format!("the {}", op.replace('_', " ")))?)),
            }
        }
        if has("agent_custombuttons") {
            match ask(ctx, "agents", "button_screens", json!({})).await {
                Ok(v) => for x in v["screens"].as_array().into_iter().flatten().filter(|x| x["room_id"].as_i64().is_some_and(|r| rooms.contains(&r))) {
                    lost.push(format!("The custom buttons \"{}\" of the room do not come back.", x["name"].as_str().unwrap_or("")));
                },
                Err(e) => lost.push(format!("The custom buttons could not be read ({}): the ones of the room do not come back.", silent(e, fresh(), "the custom buttons")?)),
            }
        }
        if has("agent_wakeup") {
            match ask(ctx, "agents", "wakes", json!({})).await {
                Err(e) => lost.push(format!("What wakes and sleeps could not be read ({}): what was set up for the room does not come back.", silent(e, fresh(), "the times to wake and sleep")?)),
                Ok(v) => for (id, name, _) in &out.rooms {
                    if v.as_object().into_iter().flatten().filter_map(|(_, l)| l.as_array()).flatten().any(|w| w["room_id"] == *id) {
                        lost.push(format!("What was set up to wake and sleep in {name} does not come back."));
                    }
                }
            }
        }
    }
    for at in 0..LISTS.len() {
        out.lists.push(names_in(ctx, at).await);
    }
    if fresh() && out.lists.iter().any(Option::is_none) {
        return Err(stands_still("the lists of the agents"));
    }
    out.controllers = inside.iter().filter_map(|id| items.by_id(*id)).filter(|n| n.item_type == t::DRIVER && model::driver_file(items, n).is_some_and(|f| is_controller(&f))).map(|n| model::shown(n).name.clone()).collect();
    if !out.controllers.is_empty() {
        out.updates = update_events(ctx).await;
    }
    // Lighting scenes: what each light did in them.
    let lights: Vec<i64> = inside.iter().copied().filter(|id| items.by_id(*id).is_some_and(|n| n.driver_file.as_deref() == Some("light_v2.c4i"))).collect();
    if !lights.is_empty() && items.all().iter().any(|n| n.driver_file.as_deref() == Some("control4_agent_adv_lighting.c4i")) {
        match ask(ctx, "agents", "scenes", json!({})).await {
            Err(e) => out.lost.push(format!("The lighting scenes could not be read ({}): put its lights into them again.", silent(e, fresh(), "the lighting scenes")?)),
            Ok(all) => for s in all["scenes"].as_array().into_iter().flatten() {
                let mine: Vec<i64> = lights.iter().copied().filter(|l| s["member_ids"].as_array().is_some_and(|m| m.iter().any(|m| m == l))).collect();
                let (Some(scene), false) = (s["scene_id"].as_i64(), mine.is_empty()) else { continue };
                let full = match ask(ctx, "agents", "scene", json!({ "scene_id": scene })).await {
                    Ok(full) => full,
                    Err(e) => {
                        out.lost.push(format!("The lighting scene {} could not be read ({}): put its lights into it again.", s["name"].as_str().unwrap_or(""), silent(e, fresh(), "the lighting scenes")?));
                        continue;
                    }
                };
                for l in mine {
                    if let Some(m) = full["members"].as_array().into_iter().flatten().find(|m| m["device_id"] == l) {
                        out.scenes.push((scene, s["name"].as_str().unwrap_or("").to_string(), l, m.clone()));
                    }
                }
            }
        }
    }
    lost.append(&mut out.lost);
    out.lost = lost;
    Ok(out)
}

/// After the removal: it takes its place in the list of what can be put back. Answers the way back.
pub(crate) fn kept(gone: Gone) -> Value {
    let token = gone.token;
    // Where it stood. The history looks at these before it runs this, so nothing is made in another house.
    let mut under: Vec<i64> = gone.tops.iter().map(|t| t.1).collect();
    under.dedup();
    let mut list = GONE.lock().unwrap();
    if list.len() >= KEPT {
        list.remove(0);
    }
    list.push(gone);
    back("put_back", json!({ "what": token, "under": under }))
}
/// What is known at the removal already: what does not come back, and what comes twice.
pub(crate) fn lost(gone: &Gone) -> Vec<String> {
    let twice = (!gone.updates.is_empty()).then(|| format!("When {} is put back, the controller adds its scheduled events for updates by itself, and the old ones stay too: {}.", gone.controllers.join(", "), gone.updates.join(", ")));
    gone.lost.iter().cloned().chain(twice).collect()
}
/// The driver of a controller: `control4_ea5.c4z`, `core3.c4z`, `hc800.c4i`. The rule of `tools/report`, which stands above
/// this area.
fn is_controller(file: &str) -> bool {
    let f = file.trim().to_ascii_lowercase();
    let f = f.strip_prefix("control4_").or_else(|| f.strip_prefix("control4-")).unwrap_or(&f);
    ["core", "ea", "hc", "ca", "mc"].iter().filter_map(|kind| f.strip_prefix(kind)).any(|rest| rest.strip_prefix(['_', '-']).unwrap_or(rest).starts_with(|c: char| c.is_ascii_digit()))
}
/// The names of the scheduled events that look for updates. No person made them.
async fn update_events(ctx: &Ctx) -> Vec<String> {
    let Ok(v) = ask(ctx, "agents", "schedule", json!({})).await else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for name in v["entries"].as_array().into_iter().flatten().filter(|e| e["creator_id"].as_i64().is_some_and(|c| c > 0)).filter_map(|e| e["name"].as_str()) {
        if name.to_ascii_lowercase().contains("update") && !out.iter().any(|o| o == name) {
            out.push(name.to_string());
        }
    }
    out
}
impl Gone {
    /// Whether anything that goes has a script of its own.
    pub(crate) fn has_own(&self) -> bool { self.scripts.iter().any(|s| self.inside.contains_key(&s.was.device)) }
}
/// Just before the removal: the scripts on the events of what goes are emptied. What is full at that moment stays in the project
/// for good, under a number that is nothing any more; what is empty does not (seen on a virtual controller). They are in `gone`,
/// so an undo gives them back. One that is not what was kept is left, and so is one the controller does not empty: the
/// removal goes on, and `left_behind` tells what stayed.
pub(crate) async fn empty_own(ctx: &Ctx, gone: &Gone) {
    let own: Vec<&Script> = gone.scripts.iter().filter(|s| gone.inside.contains_key(&s.was.device)).collect();
    if own.is_empty() { return }
    let Ok(all) = again::all(ctx).await else { return };
    for s in own {
        let Some(now) = all.iter().find(|a| (a.device, a.event) == (s.was.device, s.was.event)) else { continue };
        if again::as_before(&s.was, Some(now), &Swap::default()).unwrap_or(false) { let _ = again::empty_dead(ctx, &s.was, now, &Swap::default()).await; }
    }
}
/// The removal did not happen, or not all of it: what is still there gets its scripts back. Answers the ones that did not.
pub(crate) async fn own_back(ctx: &Ctx, gone: &Gone, items: &Items) -> Vec<String> {
    let mut left = Vec::new();
    for s in gone.scripts.iter().filter(|s| gone.inside.contains_key(&s.was.device) && items.by_id(s.was.device).is_some()) {
        if let Err(e) = again::give_back(ctx, &s.was, (s.was.device, s.was.event), &Swap::default()).await {
            left.push(format!("The script \"{}\" of {} was emptied for the removal and could not be given back: {}", s.title, s.on, e.message));
        }
    }
    left
}
/// What the removal left in the programming that is about nothing now: the script, its lines, and whether it is one of the
/// removed things' own. It is told and nothing else: `put_back` needs it as it is.
pub(crate) async fn left_behind(ctx: &Ctx, gone: &Gone) -> Vec<Value> {
    if gone.scripts.is_empty() {
        return Vec::new();
    }
    let inside: HashSet<i64> = gone.inside.keys().copied().collect();
    let mut last: Option<Vec<Value>> = None;
    // The controller takes lines out by itself, a moment later.
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let Ok(all) = again::all(ctx).await else { break };
        let now: Vec<Value> = gone.scripts.iter().filter_map(|s| {
            let is = all.iter().find(|a| (a.device, a.event) == (s.was.device, s.was.event))?;
            let own = inside.contains(&is.device);
            // On an event of something that went nothing runs any more, whatever the line is about.
            let lines = again::lines_on(&is.script, (!own).then_some(&inside));
            let steps: Vec<&String> = lines.iter().filter_map(|l| s.said.get(l)).collect();
            (!lines.is_empty()).then(|| json!({ "script": s.title, "on": s.on, "lines": lines.len(), "steps": steps, "of_what_went": own }))
        }).collect();
        if last.as_ref() == Some(&now) {
            break;
        }
        last = Some(now);
    }
    last.unwrap_or_default()
}

/// Old numbers and the new ones that stand for them.
#[derive(Default)]
struct Made {
    ids: HashMap<i64, i64>,
    /// What was made again before this: its old numbers can stand in what was kept.
    earlier: HashMap<i64, i64>,
    /// Everything that was in the project before the first piece was made.
    start: HashSet<i64>,
    rows: Vec<i64>,
    names: Vec<String>,
    notes: Vec<String>,
    holds: Vec<bulk::Hold>,
}
impl Made {
    fn now(&self, old: i64) -> i64 {
        self.ids.get(&old).or_else(|| self.earlier.get(&old)).copied().unwrap_or(old)
    }
}

/// A device with this driver that the controller made in this room by itself while the others were made.
async fn came_along(ctx: &Ctx, d: &Device, parent: i64, out: &Made) -> AreaResult<Option<(i64, i64)>> {
    // They come a moment after the television itself (seen on 3.4.2: not yet there when its add has answered), so these
    // two are waited for. When none comes, the house has them in another room, and this one is made.
    const BROUGHT: [&str; 2] = ["rf_cable.c4i", "rf_uhf_vhf.c4i"];
    let waits = !out.ids.is_empty() && BROUGHT.iter().any(|f| d.file.eq_ignore_ascii_case(f));
    let taken = |id: i64| out.start.contains(&id) || out.ids.values().any(|v| *v == id);
    for turn in 0..if waits { 12 } else { 1 } {
        if turn > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        // The controller tells when one comes. The last look asks all the same.
        let items = if turn == 11 { crate::items_fresh(ctx).await? } else if waits { crate::items_current(ctx).await? } else { crate::items(ctx).await? };
        let Some(room) = items.by_id(parent) else { return Ok(None) };
        let one = room.children.iter().find(|c| matches!(c.item_type, t::DRIVER | t::PROXY) && !taken(c.id) && !taken(model::shown(c).id) && model::shown(c).name == d.name && model::driver_file(&items, c).is_some_and(|f| f.eq_ignore_ascii_case(&d.file)));
        if let Some(c) = one {
            return Ok(Some((model::shown(c).id, c.id)));
        }
    }
    Ok(None)
}

/// Make one piece again below `parent`. Answers its row.
async fn make(ctx: &Ctx, p: &Piece, parent: i64, top: bool, out: &mut Made) -> AreaResult<i64> {
    match p {
        Piece::Place(pl) => {
            let v = write::add_location(ctx, &Args::new(json!({ "kind": pl.kind, "parent": parent, "name": pl.name, "template": pl.template })), false).await?;
            let new = v["id"].as_i64().unwrap_or(0);
            out.ids.insert(pl.old, new);
            if top {
                out.rows.push(new);
                out.names.push(pl.name.clone());
            }
            if let Some(want) = pl.room.as_object() {
                let now = detail::room_values(model::state_of(&detail::get_item(ctx, new).await?).as_ref());
                for (key, value) in want.iter().filter(|(k, v)| !v.is_null() && now[k.as_str()] != **v) {
                    if let Err(e) = write::set_room(ctx, new, key, value).await {
                        out.notes.push(format!("{}: \"{key}\" was not put back ({}).", pl.name, e.message));
                    }
                }
            }
            for c in &pl.inside {
                // One device that cannot be made again does not stop the rest.
                if let Err(e) = Box::pin(make(ctx, c, new, false, out)).await {
                    let name = match c { Piece::Device(d) => d.name.clone(), Piece::Place(p) => p.name.clone() };
                    out.notes.push(format!("{name} was not put back: {}", e.message));
                }
            }
            Ok(new)
        }
        Piece::Device(d) => {
            // The first television of a house brings "Cable TV" and "UHF/VHF" along: what the controller made
            // by itself a moment ago is the one that stood here, not a second one.
            let (row, new) = match came_along(ctx, d, parent, out).await? {
                Some(ids) => ids,
                None => {
                    let v = Box::pin(write::add_device(ctx, &Args::new(json!({ "parent": parent, "driver": d.file, "name": d.name })), false)).await?;
                    (v["id"].as_i64().unwrap_or(0), v["deviceId"].as_i64().unwrap_or(0))
                }
            };
            out.ids.insert(d.old, new);
            out.ids.insert(d.shown, row);
            if top {
                out.rows.push(row);
                out.names.push(d.name.clone());
            }
            let fresh = crate::items(ctx).await?;
            let made: Vec<(i64, String)> = fresh.by_id(new).map(|n| model::resolve(&fresh, n).proxies.iter().map(|p| (p.id, p.name.clone())).collect()).unwrap_or_default();
            let made = if made.is_empty() { vec![(new, d.name.clone())] } else { made };
            if made.len() != d.parts.len() {
                out.notes.push(format!("{}: it has {} parts now and had {}. What belonged to the others was not put back.", d.name, made.len(), d.parts.len()));
            }
            for (a, b) in d.parts.iter().zip(&made) {
                out.ids.insert(a.0, b.0);
            }
            let mut taken = Taken::default();
            match Box::pin(bulk::give_properties(ctx, d.properties.clone(), new, false, &mut taken)).await {
                Ok(h) => out.holds.extend(h),
                Err(e) => taken.left.push(format!("the settings of its driver were not put back ({})", e.message)),
            }
            for (part, was) in &d.pages {
                let to = out.now(*part);
                if let Err(e) = Box::pin(setup::carry_from(ctx, was, to, Take { look: false, buttons: true, own: true }, &mut taken)).await {
                    taken.left.push(format!("not all of its settings were put back ({})", e.message));
                }
            }
            // A password was said when it was removed.
            out.notes.extend(taken.left.into_iter().filter(|l| !l.contains("is a password")).map(|l| format!("{}: {l}.", d.name)));
            // The first part has the name already. The others get theirs back.
            for (a, b) in d.parts.iter().zip(&made).skip(1).filter(|(a, b)| a.1 != b.1) {
                if let Err(e) = write::rename(ctx, b.0, &a.1).await {
                    out.notes.push(format!("{}: \"{}\" kept the name \"{}\" ({}).", d.name, a.1, b.1, e.message));
                }
            }
            Ok(row)
        }
    }
}

/// The connections of what was made again, as they are now.
async fn joints_now(ctx: &Ctx, out: &Made) -> AreaResult<Vec<Joint>> {
    let new: Vec<i64> = out.ids.values().copied().collect();
    let items = crate::items(ctx).await?;
    let ends = bulk::ends_of(ctx, &new).await?;
    let all = joined(&device_of(&items), &ends, &new.iter().copied().collect());
    Ok(all)
}

/// The bands the house needs come a moment after a television is made. Waits for the ones that can come.
async fn bands_came(ctx: &Ctx, out: &Made, wait: bool) -> AreaResult<Vec<i64>> {
    let new: Vec<i64> = out.ids.values().copied().collect();
    let made: HashSet<i64> = new.iter().copied().collect();
    // Who does not wait need not know for what.
    let ends = if wait { bulk::ends_of(ctx, &new).await? } else { Vec::new() };
    let wants: HashSet<String> = ends.iter().filter(|b| made.contains(&b.device_id) && !b.provider).flat_map(|b| b.classes.iter()).filter(|c| bulk::is_band_class(&c.class)).map(|c| c.class.to_ascii_uppercase()).collect();
    let mut came = Vec::new();
    for turn in 0..if wants.is_empty() { 1 } else { 12 } {
        if turn > 0 {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let items = if turn == 11 { crate::items_fresh(ctx).await? } else { crate::items_current(ctx).await? };
        let now: Vec<(i64, String)> = items.all().iter().filter(|n| !out.start.contains(&n.id)).filter_map(|n| Some((n.id, bulk::node_band_class(n)?))).collect();
        // The driver of one that was made is ours as well, and only its proxy is in the list.
        let ours = |id: &i64| made.contains(id) || items.by_id(*id).is_some_and(|n| n.children.iter().any(|c| made.contains(&c.id)));
        came = now.iter().map(|n| n.0).filter(|id| !ours(id)).collect();
        if wants.iter().all(|w| now.iter().any(|n| n.1 == *w)) {
            break;
        }
    }
    Ok(came)
}

/// Take away the bands that came by themselves and were not there before. One that did stand in the house and went with the
/// removal is the old one again.
async fn only_the_bands_there_were(ctx: &Ctx, gone: &Gone, out: &mut Made, wait: bool) -> AreaResult<()> {
    let came = bands_came(ctx, out, wait).await?;
    if came.is_empty() {
        return Ok(());
    }
    let items = crate::items_current(ctx).await?;
    let d = crate::director(ctx).await?;
    for id in came {
        let Some(n) = items.by_id(id) else { continue };
        let lost = gone.bands.iter().find(|b| n.driver_file.as_deref() == Some(b.2.as_str()) && !out.start.contains(&out.now(b.0)) && !out.ids.contains_key(&b.0));
        if let Some((old, place, _)) = lost {
            out.ids.insert(*old, id);
            let place = out.now(*place);
            if n.parent != place && items.by_id(place).is_some() {
                write::move_item(ctx, &Args::new(json!({ "id": id, "parent": place }))).await?;
            }
            continue;
        }
        d.remove_item(id).await?.check()?;
    }
    ctx.invalidate("connections:");
    Ok(())
}

/// The connections as they were: what the controller made by itself goes, and what is missing is made. Answers what still
/// differs. It is run a second time at the end, for what came in the meantime.
/// `look`: whether it is read again at the end, and what differs is told. The first time nobody asks for that: the second
/// one begins with it.
/// The lamps of the buttons are put back too, and `lamps` says which could not be: a connection that is made changes them.
async fn join_again(ctx: &Ctx, want: &[Joint], out: &Made, lamps: &mut Vec<String>, look: bool) -> AreaResult<Vec<String>> {
    let mut colors: Vec<Value> = Vec::new();
    let d = crate::director(ctx).await?;
    let mut why: HashMap<((i64, i64), (i64, i64)), String> = HashMap::new();
    let mark = d.tree().mark();
    let there = joints_now(ctx, out).await?;
    let pair = |j: &Joint| (j.from, j.to);
    for j in there.iter().filter(|j| !want.iter().any(|w| pair(w) == pair(j))) {
        for class in &j.classes {
            if let Err(e) = d.remove_binding(j.to.0, j.to.1, class).await?.check() {
                why.insert(pair(j), e.to_string());
            }
        }
        ctx.invalidate("connections:");
    }
    for w in want {
        let has = there.iter().find(|j| pair(j) == pair(w));
        for (n, class) in w.classes.iter().enumerate().filter(|(_, c)| !has.is_some_and(|h| h.classes.contains(c))) {
            if n == 0 {
                let mut args = json!({ "device": w.from.0, "binding": w.from.1, "to_device": w.to.0, "to_binding": w.to.1 });
                if !class.is_empty() {
                    args["class"] = json!(class);
                }
                match ask(ctx, "connections", "connect", args).await {
                    Ok(v) => {
                        colors.extend(v["undo"].as_array().into_iter().flatten().filter(|c| c["op"] == "set_button").map(|c| c["args"].clone()));
                        continue;
                    }
                    Err(e) => why.insert(pair(w), e.message),
                };
                // Some are not offered to a person, like the one of a controller to Digital Media. It was there, so it is made
                // the way it was, unless that input has something else by now.
                let taken = decode::bindings(&d.get_bindings_by_device(w.to.0).await?.check()?.root).iter().any(|b| (b.device_id, b.binding_id) == w.to && b.is_bound);
                if taken {
                    continue;
                }
            }
            if let Err(e) = d.add_binding(w.from.0, w.from.1, w.to.0, w.to.1, class).await?.check() {
                why.insert(pair(w), e.to_string());
            }
            ctx.invalidate("connections:");
        }
    }
    for c in colors {
        match Box::pin(crate::setup::buttons::set(ctx, &Args::new(c))).await {
            Ok(v) => lamps.extend(v["not_back"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string))),
            Err(e) => lamps.push(format!("The lamp of a button was not put back: {}", e.message)),
        }
    }
    if !look {
        return Ok(Vec::new());
    }
    // When nothing had to be changed, what was read at the beginning is how it is now.
    let now = if d.tree().no_writes_since(mark) { there } else { joints_now(ctx, out).await? };
    let items = crate::items(ctx).await?;
    let name = |id: i64| items.by_id(id).map(|n| detail::with_room(&items, n)).unwrap_or_else(|| format!("item {id}"));
    let because = |j: &Joint| why.get(&pair(j)).map(|w| format!(": {w}")).unwrap_or_else(|| ".".into());
    let mut left: Vec<String> = Vec::new();
    for w in want {
        match now.iter().find(|j| pair(j) == pair(w)) {
            None => left.push(format!("The connection between {} and {} was not made again{}", name(w.from.0), name(w.to.0), because(w))),
            Some(j) if w.classes.iter().any(|c| !j.classes.contains(c)) => left.push(format!("The connection between {} and {} does not carry everything it did ({}).", name(w.from.0), name(w.to.0), w.classes.join(", "))),
            Some(_) => {}
        }
    }
    left.extend(now.iter().filter(|j| !want.iter().any(|w| pair(w) == pair(j))).map(|j| format!("The controller connected {} to {} by itself, and that was not so before{}", name(j.from.0), name(j.to.0), because(j))));
    Ok(left)
}

/// Every script about what went, as it was, with the new numbers. What the controller left behind under an old number goes.
/// Answers how many are right, and what is not.
async fn scripts_again(ctx: &Ctx, gone: &Gone, swap: &Swap) -> (usize, Vec<String>) {
    let mut why: Vec<Option<String>> = gone.scripts.iter().map(|_| Some(String::new())).collect();
    for turn in 0..3 {
        if turn > 0 {
            // The controller takes lines about a removed item out a moment later, also from what was just written.
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
        let all = match again::all(ctx).await {
            Ok(a) => a,
            Err(e) => {
                why = why.iter().map(|_| Some(e.message.clone())).collect();
                break;
            }
        };
        let mut wrote = false;
        for (s, why) in gone.scripts.iter().zip(&mut why) {
            let to = swap.place(s.was.device, s.was.event);
            let find = |k: (i64, i64)| all.iter().find(|a| (a.device, a.event) == k);
            let old = (s.was.device, s.was.event);
            let left = find(old).filter(|_| to.0 != old.0);
            let right = again::as_before(&s.was, find(to), swap).unwrap_or(false);
            if right && left.is_none() {
                *why = None;
                continue;
            }
            // The last look only looks.
            if turn == 2 {
                let text = if right { "it is right again, but the controller also keeps the old one under a number that is nothing any more, and did not let go of it when it was asked to. It never runs" } else { "it is not as it was" };
                if why.as_deref().is_none_or(str::is_empty) {
                    *why = Some(text.into());
                }
                continue;
            }
            wrote = true;
            *why = Some(String::new());
            if !right {
                if let Err(e) = again::give_back(ctx, &s.was, to, swap).await {
                    *why = Some(e.message);
                    continue;
                }
            }
            if let Some(dead) = left {
                match again::empty_dead(ctx, &s.was, dead, swap).await {
                    Ok(true) => {}
                    Ok(false) => *why = Some("the old one is still there too, under a number that is nothing any more. It has lines that were not in it before, so it was left".into()),
                    Err(e) => *why = Some(format!("the old one is still there too ({})", e.message)),
                }
            }
        }
        if !wrote && turn > 0 {
            break;
        }
    }
    let left: Vec<String> = gone.scripts.iter().zip(&why).filter_map(|(s, w)| Some(format!("The script \"{}\" of {}: {}", s.title, s.on, w.as_ref()?))).collect();
    (gone.scripts.len() - left.len(), left)
}

/// Announcements and media scenes play in the room again.
async fn records_again(ctx: &Ctx, gone: &Gone, out: &Made, items: &Items) -> Vec<String> {
    let mut left = Vec::new();
    for (op, write, was) in &gone.records {
        let name = was["name"].as_str().unwrap_or("");
        let key = if *op == "media_scenes" { "scenes" } else { "announcements" };
        let what = if *op == "media_scenes" { "media scene" } else { "announcement" };
        let want: Vec<Value> = was["rooms"].as_array().into_iter().flatten().filter_map(|r| {
            let id = out.now(r["id"].as_i64()?);
            items.by_id(id)?;
            let mut r = r.clone();
            r["id"] = json!(id);
            r.as_object_mut()?.remove("name");
            Some(r)
        }).collect();
        let mine: Vec<i64> = was["rooms"].as_array().into_iter().flatten().filter_map(|r| r["id"].as_i64()).filter(|r| out.ids.contains_key(r)).map(|r| out.now(r)).collect();
        let args = || if *op == "announcements" { json!({ "sound": false }) } else { json!({}) };
        let r = async {
            let find = |v: &Value| v[key].as_array().into_iter().flatten().find(|x| x["name"] == was["name"]).cloned();
            let has = |x: &Value| mine.iter().all(|m| x["rooms"].as_array().is_some_and(|l| l.iter().any(|r| r["id"] == *m)));
            let Some(now) = find(&ask(ctx, "agents", op, args()).await?) else { return Err(AreaError::conflict("it is not there any more")) };
            if has(&now) {
                return Ok(());
            }
            ask(ctx, "agents", write, json!({ "id": now["id"], "rooms": want })).await?;
            match find(&ask(ctx, "agents", op, args()).await?) {
                Some(x) if has(&x) => Ok(()),
                _ => Err(AreaError::not_confirmed("the controller took it and does not have it")),
            }
        };
        if let Err(e) = Box::pin(r).await {
            left.push(format!("The {what} {name} does not play in the room again: {}", e.message));
        }
    }
    left
}

/// The menus of a room that went: the same in the same order, as far as the room offers it.
async fn menus_again(ctx: &Ctx, gone: &Gone, out: &Made, swap: &Swap, items: &Items) -> Vec<String> {
    let mut left = Vec::new();
    for (old, name, all) in &gone.rooms {
        let room = out.now(*old);
        if items.by_id(room).is_none() {
            continue;
        }
        for (menu, was) in all {
            let is = |id: i64| if *menu == "Lighting Scenes" { swap.entries.iter().find(|e| e.family == "scene" && e.was == id).map_or(id, |e| e.is) } else { out.now(id) };
            let want: Vec<Entry> = was.iter().map(|l| (is(l.id), l.hidden)).collect();
            match Box::pin(menus::give(ctx, room, menu, &want)).await {
                Ok(missing) => left.extend(missing.iter().filter(|id| *menu == "Lighting Scenes" || items.by_id(**id).is_some()).map(|id| {
                    let what = was.iter().find(|l| is(l.id) == *id).and_then(|l| l.name.clone()).or_else(|| items.by_id(*id).map(|n| n.name.clone())).unwrap_or_else(|| format!("item {id}"));
                    format!("The {menu} menu of {name} does not offer {what} any more.")
                })),
                Err(e) => left.push(format!("The {menu} menu of {name} was not put back ({}).", e.message)),
            }
        }
    }
    left
}

/// What is in the project now and was not, and the other way round, by name.
async fn compare(ctx: &Ctx, gone: &Gone, out: &Made, start: &[Option<Vec<String>>]) -> AreaResult<Vec<String>> {
    let items = crate::items_fresh(ctx).await?;
    let mut left = Vec::new();
    for (old, (place, name)) in &gone.inside {
        let label = name.clone().unwrap_or_else(|| "A driver".into());
        let Some(n) = out.ids.get(old).and_then(|id| items.by_id(*id)) else {
            // A driver without its name stands behind its parts: they are named.
            if name.is_some() {
                left.push(format!("{label} is not in the project again."));
            }
            continue;
        };
        if name.as_ref().is_some_and(|name| *name != n.name) {
            left.push(format!("{label} is called {} now.", n.name));
        }
        if n.parent != out.now(*place) {
            left.push(format!("{label} does not stand where it stood."));
        }
    }
    let made: HashSet<i64> = out.ids.values().copied().collect();
    for n in items.all() {
        let ours = items.path(n.id).iter().any(|p| p.item_type != t::ROOM && p.item_type != t::FLOOR && p.item_type != t::BUILDING && p.item_type != t::SITE && made.contains(&p.id)) || made.contains(&n.id);
        if !out.start.contains(&n.id) && !ours {
            left.push(format!("{} came by itself, it was not there before.", detail::with_room(&items, n)));
        }
    }
    for (at, before) in gone.lists.iter().enumerate() {
        let what = LISTS[at].2;
        let Some(before) = before else {
            left.push(format!("The {what}s could not be read before the removal, so nobody can say if they are the same."));
            continue;
        };
        let mut now = names_in(ctx, at).await;
        // A controller makes its events for updates a moment after it was added.
        if what == "scheduled event" && !gone.updates.is_empty() {
            let more = |now: &Option<Vec<String>>| now.as_ref().zip(start.get(at).and_then(Option::as_ref)).map_or(0, |(n, s)| less(n, s).len());
            for _ in 0..10 {
                if more(&now) >= gone.updates.len() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                now = names_in(ctx, at).await;
            }
            if more(&now) < gone.updates.len() {
                left.push(format!("The controller can still add its scheduled events for updates by itself ({}). Then they are there twice: look in the Scheduler.", gone.updates.join(", ")));
            }
        }
        match now {
            None => left.push(format!("The {what}s could not be compared.")),
            Some(now) => {
                left.extend(less(before, &now).into_iter().map(|n| format!("The {what} {n} was there before the removal and is not now.")));
                if let Some(start) = start.get(at).and_then(Option::as_ref) {
                    left.extend(less(&now, start).into_iter().filter(|n| !before.contains(n) || less(&now, before).contains(n)).map(|n| format!("The controller added the {what} {n} by itself.")));
                }
            }
        }
    }
    Ok(left)
}

/// What was in the project when the first piece was made, besides what comes back.
struct Rest {
    joints: Option<Vec<Joint>>,
    scripts: Option<Vec<Lines>>,
}
/// Every connection of the project.
async fn all_joints(ctx: &Ctx) -> AreaResult<Vec<Joint>> {
    let items = crate::items(ctx).await?;
    let ends = decode::bindings(&crate::director(ctx).await?.get_bindings().await?.check()?.root);
    let every: HashSet<i64> = ends.iter().map(|e| e.device_id).collect();
    let all = joined(&device_of(&items), &ends, &every);
    Ok(all)
}
/// What this undo changed besides what it made again: connections among the others, scripts that nobody asked for, and
/// scripts that still have a number that means nothing now.
async fn the_rest(ctx: &Ctx, gone: &Gone, out: &Made, swap: &Swap, before: &Rest) -> Vec<String> {
    let mut left = Vec::new();
    let made: HashSet<i64> = out.ids.values().copied().collect();
    let old: HashSet<i64> = out.ids.iter().filter(|(a, b)| a != b).map(|(a, _)| *a).collect();
    let items = match crate::items(ctx).await {
        Ok(i) => i,
        Err(e) => return vec![format!("The project could not be read at the end ({}).", e.message)],
    };
    let name = |id: i64| items.by_id(id).map(|n| detail::with_room(&items, n)).unwrap_or_else(|| format!("item {id}"));
    match (&before.joints, all_joints(ctx).await) {
        (Some(was), Ok(now)) => {
            let other = |j: &&Joint| !made.contains(&j.from.0) && !made.contains(&j.to.0);
            let has = |all: &[Joint], j: &Joint| all.iter().any(|x| (x.from, x.to) == (j.from, j.to));
            left.extend(was.iter().filter(other).filter(|j| !has(&now, j)).map(|j| format!("{} and {} are not connected any more.", name(j.from.0), name(j.to.0))));
            left.extend(now.iter().filter(other).filter(|j| !has(was, j)).map(|j| format!("The controller connected {} to {} by itself, and that was not so before.", name(j.from.0), name(j.to.0))));
        }
        _ => left.push("The connections of the other devices could not be compared.".into()),
    }
    let (Some(was), Ok(now)) = (&before.scripts, again::all(ctx).await) else {
        left.push("The other scripts could not be compared.".into());
        return left;
    };
    let ours: HashSet<(i64, i64)> = gone.scripts.iter().flat_map(|s| [(s.was.device, s.was.event), swap.place(s.was.device, s.was.event)]).collect();
    let mut odd: Vec<((i64, i64), &str)> = Vec::new();
    for s in now.iter().filter(|s| !ours.contains(&(s.device, s.event))) {
        let at = (s.device, s.event);
        let same = was.iter().find(|w| (w.device, w.event) == at);
        if old.contains(&s.device) {
            odd.push((at, "stands under a number that is nothing any more"));
        } else if again::items_in(&s.script).is_ok_and(|i| !i.is_disjoint(&old)) {
            odd.push((at, "names something by a number that is nothing any more"));
        } else if same.is_none() {
            odd.push((at, "was not there before"));
        } else if !again::as_before(same.unwrap(), Some(s), &Swap::default()).unwrap_or(false) {
            odd.push((at, "is not what it was"));
        }
    }
    odd.extend(was.iter().map(|w| (w.device, w.event)).filter(|at| !ours.contains(at) && !now.iter().any(|s| (s.device, s.event) == *at)).map(|at| (at, "is not there any more")));
    if !odd.is_empty() {
        let titles = ask(ctx, "programming", "all", json!({})).await.unwrap_or_default();
        for (at, what) in odd {
            let title = titles["events"].as_array().into_iter().flatten().find(|e| e["device"] == at.0 && e["event"] == at.1).and_then(|e| e["title"].as_str()).map_or_else(|| name(at.0), str::to_string);
            left.push(format!("The script \"{title}\" {what}."));
        }
    }
    left
}

/// What was made again is in the project. The controller can take a call and do nothing.
fn all_there(items: &Items, out: &Made) -> AreaResult<()> {
    let missing: Vec<&str> = out.rows.iter().zip(&out.names).filter(|(id, _)| items.by_id(**id).is_none()).map(|(_, n)| n.as_str()).collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(AreaError::not_confirmed(format!("The controller accepted it, and still these are not in the project: {}.", missing.join(", "))))
}

/// `put_back`: make again what a removal took, and give it back what hung on it.
///
/// `moved`: scenes, macros and the like that have another number than when it was removed. What the controller does by
/// itself when something is made is taken away again, and at the end the project is compared with the one before the removal:
/// what differs is in `not_back`, in words.
pub async fn put_back(ctx: &Ctx, token: u64, moved: Option<&Value>) -> AreaResult {
    // Always by its token, never by its place in the list: others come and go there while this waits for the controller.
    let away = || AreaError::conflict("This removal cannot be taken back: it was put back already, the program was started again since, or too many removals came after it. The project from before it is saved on this computer (Tools, Backup).");
    let (system, tops) = {
        let list = GONE.lock().unwrap();
        let g = list.iter().find(|g| g.token == token).ok_or_else(away)?;
        let name = |p: &Piece| match p { Piece::Device(d) => d.name.clone(), Piece::Place(p) => p.name.clone() };
        (g.system.clone(), g.tops.iter().map(|(p, parent, _)| (name(p), *parent)).collect::<Vec<_>>())
    };
    if system != bulk::system(ctx) {
        return Err(AreaError::conflict("This was removed from another project than the one that is open now, so it is not put back here."));
    }
    let items = crate::items(ctx).await?;
    let earlier = bulk::renumbered(ctx, &items);
    let place = |id: i64| earlier.get(&id).copied().unwrap_or(id);
    if let Some((name, _)) = tops.iter().find(|(_, parent)| items.by_id(place(*parent)).is_none()) {
        return Err(AreaError::conflict(format!("\"{name}\" cannot be put back: the place it was in is not in the project any more.")));
    }
    // It is taken out of the list while it is made, so that it is never made twice at once.
    let gone = {
        let mut list = GONE.lock().unwrap();
        let at = list.iter().position(|g| g.token == token).ok_or_else(away)?;
        list.remove(at)
    };
    let mut out = Made { earlier: earlier.clone(), start: items.all().iter().map(|n| n.id).collect(), ..Default::default() };
    let mut start = Vec::new();
    for at in 0..LISTS.len() {
        start.push(names_in(ctx, at).await);
    }
    // The rest of the house: nothing of it may be another way afterwards.
    let rest = Rest { joints: all_joints(ctx).await.ok(), scripts: again::all(ctx).await.ok() };
    let mut failed = None;
    for (p, parent, _) in &gone.tops {
        if let Err(e) = Box::pin(make(ctx, p, place(*parent), true, &mut out)).await {
            failed = Some(e);
            break;
        }
    }
    if let Some(e) = failed {
        let undo = if out.rows.is_empty() { json!([]) } else { back("remove", json!({ "ids": out.rows, "keep_copy": false })) };
        // Nothing of it was made: it can be tried again.
        if out.rows.is_empty() {
            GONE.lock().unwrap().push(gone);
        }
        return Err(AreaError { message: format!("It could not be put back: {}", e.message), ..e }.with_detail(json!({ "undo": undo })));
    }
    let mut items = crate::items_current(ctx).await?;
    // Where it stood.
    for ((_, parent, next), row) in gone.tops.iter().zip(out.rows.clone()) {
        let Some(next) = next.map(place).filter(|n| items.by_id(*n).is_some()) else { continue };
        if let Err(e) = Box::pin(write::move_item(ctx, &Args::new(json!({ "id": row, "parent": place(*parent), "before": next })))).await {
            out.notes.push(format!("It stands at the end of its place, not where it was ({}).", e.message));
        }
        items = crate::items(ctx).await?;
    }
    let mut devices = Vec::new();
    gone.tops.iter().for_each(|t| every_device(&t.0, &mut devices));

    // A driver that worked with something that was removed with it works with what stands for it now.
    for (id, key, value, variable) in std::mem::take(&mut out.holds) {
        let twin = |v: &str| v.trim().parse::<i64>().ok().map_or_else(|| v.to_string(), |old| out.now(old).to_string());
        let want = match value.split_once(',').filter(|_| variable) {
            Some((device, var)) => format!("{},{var}", twin(device)),
            None => value.split(',').map(twin).collect::<Vec<_>>().join(","),
        };
        if want != value {
            if let Err(e) = write::set_property(ctx, id, &key, &want).await {
                out.notes.push(format!("\"{key}\" does not name what it worked with ({}).", e.message));
            }
        }
    }
    // Load groups: its own lights, and the groups of others that worked one of its lights.
    for d in &devices {
        for (part, lights, certain) in &d.groups {
            let (group, want): (i64, Vec<i64>) = (out.now(*part), lights.iter().map(|l| out.now(*l)).filter(|l| items.by_id(*l).is_some()).collect());
            let r = async {
                if !want.is_empty() {
                    lists::set_group(ctx, group, &want).await?;
                    if let Some(c) = certain.map(|c| out.now(c)).filter(|c| want.contains(c)) {
                        setup::set(ctx, group, "group.SPECIFIC_LOAD", &json!(c.to_string())).await?;
                    }
                }
                Ok::<(), AreaError>(())
            };
            if let Err(e) = Box::pin(r).await {
                out.notes.push(format!("{}: its lights were not set ({}).", d.name, e.message));
            }
        }
        for (group, light) in &d.in_groups {
            let group = out.now(*group);
            let r = async {
                let Some((lights, _)) = lists::group_of(ctx, group).await? else { return Ok(()) };
                let mut want: Vec<i64> = lights.iter().map(|l| out.now(*l)).filter(|l| items.by_id(*l).is_some()).collect();
                if !want.contains(&out.now(*light)) {
                    want.push(out.now(*light));
                }
                lists::set_group(ctx, group, &want).await.map(drop)
            };
            if let Err(e) = Box::pin(r).await {
                let name = items.by_id(group).map(|n| n.name.clone()).unwrap_or_default();
                out.notes.push(format!("The load group {name} does not work {} again ({}).", d.name, e.message));
            }
        }
    }
    let mut swap = Swap::of(ctx, moved).await.unwrap_or_default();
    swap.items = earlier.iter().chain(&out.ids).map(|(a, b)| (*a, *b)).collect();
    // Connections. A television took every free input of its room as it was made, so what came by itself goes first.
    if let Err(e) = Box::pin(only_the_bands_there_were(ctx, &gone, &mut out, true)).await {
        out.notes.push(format!("The controller added a source by itself that was not there before, and it could not be taken out ({}).", e.message));
    }
    swap.items.extend(out.ids.iter().map(|(a, b)| (*a, *b)));
    let mut items = crate::items_current(ctx).await?;
    let lighting = |id: i64| items.by_id(id).is_some_and(|n| n.driver_file.as_deref().is_some_and(|f| f.contains("agent_adv_lighting")));
    let end = |(device, point): (i64, i64)| {
        // A scene has three points on its agent, by its number.
        let scene = lighting(device).then(|| swap.entries.iter().find(|e| e.family == "scene" && e.agent == device && e.was == (point - 1).div_euclid(3))).flatten();
        (out.now(device), scene.map_or(point, |e| point + 3 * (e.is - e.was)))
    };
    let want: Option<Vec<Joint>> = gone.links.as_ref().map(|l| l.iter().map(|j| Joint { from: end(j.from), to: end(j.to), classes: j.classes.clone() }).collect());
    let mut lamps = Vec::new();
    if let Some(want) = &want {
        // What still differs is looked at again at the end, and named then.
        let _ = Box::pin(join_again(ctx, want, &out, &mut lamps, false)).await;
        items = crate::items_current(ctx).await?;
    }
    // Network addresses.
    for d in &devices {
        for r in &d.net {
            let (Some(device), Some(binding)) = (r["device_id"].as_i64().map(|i| out.now(i)), r["binding_id"].as_i64()) else { continue };
            let by_id = r["address_type"] == 1 && r["uuid"].as_str().is_some_and(|u| !u.is_empty());
            let address = if by_id { r["uuid"].clone() } else { r["address"].clone() };
            let send = json!({ "device": device, "binding": binding, "type": r["address_type"], "address": address, "search_type": r["ssdp_type"] });
            if let Err(e) = ask(ctx, "connections", "network_set", send).await {
                out.notes.push(format!("{}: it did not get its network address back ({}). Identify it again.", d.name, e.message));
            }
        }
    }
    // Lighting scenes.
    let mut scenes = 0;
    for (scene, name, light, was) in &gone.scenes {
        let new = out.now(*light);
        let scene = &swap.entries.iter().find(|e| e.family == "scene" && e.was == *scene).map_or(*scene, |e| e.is);
        let r = async {
            ask(ctx, "agents", "scene_members_add", json!({ "scene_id": scene, "device_ids": [new] })).await?;
            let s = ask(ctx, "agents", "scene", json!({ "scene_id": scene })).await?;
            let member = |id: i64| s["members"].as_array().into_iter().flatten().find(|m| m["device_id"] == id).cloned();
            let Some(is) = member(new) else { return Err(AreaError::not_confirmed("the light did not come into it")) };
            let (light_now, _) = replace::fitted(was, &is);
            ask(ctx, "agents", "scene_lights_put", json!({ "scene_id": scene, "lights": [light_now] })).await?;
            if !ask(ctx, "agents", "scene", json!({ "scene_id": scene })).await?["members"].as_array().is_some_and(|m| m.iter().any(|m| m["device_id"] == new)) {
                return Err(AreaError::not_confirmed("the light is not in it"));
            }
            // What the scene still held of the one that is gone.
            if member(*light).is_some() && new != *light {
                let _ = ask(ctx, "agents", "scene_member_remove", json!({ "scene_id": scene, "device_id": light })).await;
            }
            Ok::<(), AreaError>(())
        };
        match Box::pin(r).await {
            Ok(()) => scenes += 1,
            Err(e) => out.notes.push(format!("The lighting scene {name} does not have the light again: {}", e.message)),
        }
    }
    // The menus of the rooms: where it stood, shown or hidden. It keeps its old number here: `stand_in` puts the new one in
    // its place, and with the new number already there it would take that for something that came since.
    for d in &devices {
        for (part, places) in &d.menus {
            let places: Vec<(i64, &'static str, Vec<Entry>)> = places.iter().map(|(room, menu, all)| (out.now(*room), *menu, all.iter().map(|e| (if e.0 == *part { e.0 } else { out.now(e.0) }, e.1)).collect())).filter(|p| items.by_id(p.0).is_some()).collect();
            if let Err(e) = Box::pin(menus::stand_in(ctx, &places, *part, out.now(*part))).await {
                out.notes.push(format!("{}: its place in the menus of the rooms was not put back ({}).", d.name, e.message));
            }
        }
    }
    // One that came later than the first look.
    if let Err(e) = Box::pin(only_the_bands_there_were(ctx, &gone, &mut out, false)).await {
        out.notes.push(format!("Whether the controller added a source by itself could not be seen ({}).", e.message));
    }
    swap.items.extend(out.ids.iter().map(|(a, b)| (*a, *b)));
    let notes = Box::pin(menus_again(ctx, &gone, &out, &swap, &items)).await;
    out.notes.extend(notes);
    let notes = Box::pin(records_again(ctx, &gone, &out, &items)).await;
    out.notes.extend(notes);
    // Programming: its own scripts, and the lines in the scripts of others. Late, because the controller still takes lines out.
    let (scripts, notes) = Box::pin(scripts_again(ctx, &gone, &swap)).await;
    out.notes.extend(notes);
    bulk::renumber(ctx, &out.ids);
    write::told(ctx, "added", out.rows.first().copied().unwrap_or(0));
    all_there(&*crate::items_current(ctx).await?, &out)?;
    // The project against the one before the removal. What does not say is told too: not knowing is not the same as nothing.
    let mut connected = 0;
    if let Some(want) = &want {
        match Box::pin(join_again(ctx, want, &out, &mut lamps, true)).await {
            Ok(left) => {
                connected = want.len() - left.iter().filter(|l| l.starts_with("The connection between")).count();
                out.notes.extend(left);
            }
            Err(e) => out.notes.push(format!("Its connections could not be compared with the ones before ({}).", e.message)),
        }
    }
    out.notes.extend(lamps);
    match Box::pin(compare(ctx, &gone, &out, &start)).await {
        Ok(left) => out.notes.extend(left),
        Err(e) => out.notes.push(format!("The project could not be compared with the one before ({}).", e.message)),
    }
    // Once more, in what `compare` read from the controller at the very end.
    if let Ok(last) = crate::items(ctx).await {
        all_there(&last, &out)?;
    }
    let notes = Box::pin(the_rest(ctx, &gone, &out, &swap, &rest)).await;
    out.notes.extend(notes);
    out.notes.extend(gone.lost.iter().cloned());
    let mut told = HashSet::new();
    out.notes.retain(|n| told.insert(n.clone()));
    // The screen shows it again and says what did not come back.
    ctx.emit(KEY, "put_back", json!({ "id": out.rows.first(), "names": out.names, "notes": out.notes }));
    Ok(json!({
        "id": out.rows.first(), "ids": out.rows, "names": out.names,
        "connections": connected, "connections_before": gone.links.as_ref().map_or(0, Vec::len),
        "scripts": scripts, "scripts_before": gone.scripts.len(),
        "scenes": scenes, "scenes_before": gone.scenes.len(),
        "numbers": out.ids.iter().map(|(old, new)| json!({ "was": old, "is": new })).collect::<Vec<_>>(),
        "notes": out.notes,
        "not_back": out.notes,
        "undo": back("remove", json!({ "ids": out.rows, "keep_copy": false })),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found on the controller: it takes the lines about a removed device out of other scripts a moment
    /// after the removal, not at once. Such a script is still untouched.
    #[test]
    fn a_script_with_lines_left_out_is_untouched_and_one_with_new_lines_is_not() {
        let before = "If the Lamp is on\n    Turn off the Den->Lamp\n    Turn on the Hall->Fan\nDelay 2 seconds";
        assert!(only_less(before, before), "the controller has not taken them out yet");
        assert!(only_less(before, "Turn on the Hall->Fan\nDelay 2 seconds"), "it took the lines about the lamp out");
        assert!(only_less(before, ""), "nothing is left of it");
        assert!(!only_less(before, "Turn on the Hall->Fan\nDelay 5 seconds"), "somebody changed a line");
        assert!(!only_less(before, "Delay 2 seconds\nTurn on the Hall->Fan"), "somebody moved a line");
        assert!(!only_less("", "Turn on the Hall->Fan"));
    }

    #[test]
    fn connections_are_kept_once_with_their_class() {
        let end = |device: i64, binding: i64, provider: bool, to: (i64, i64), class: &str| decode::Binding {
            device_id: device, binding_id: binding, provider, is_bound: true,
            classes: vec![decode::BindingClass { class: class.into(), rank: 0, autobind: false }],
            bound: vec![decode::BoundEnd { device_id: to.0, binding_id: to.1, name: String::new(), classes: vec![class.into()] }],
            ..Default::default()
        };
        // 20 and 21 are parts of one device: what joins them is its own wiring, not a connection of the house.
        let device = |id: i64| Some(if id == 21 { 20 } else { id });
        // Seen from both of its ends, one inside the device, and one that has nothing to do with what goes.
        let ends = [end(50, 1, true, (20, 300), "BUTTON_LINK"), end(20, 300, false, (50, 1), "BUTTON_LINK"), end(20, 5001, true, (21, 5002), "KEYPAD"), end(7, 1, true, (8, 2), "HDMI")];
        assert_eq!(joined(&device, &ends, &HashSet::from([20, 21])), [Joint { from: (50, 1), to: (20, 300), classes: vec!["BUTTON_LINK".into()] }]);
    }
}
