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

use c4_ctx::c4_core::decode::{self, ItemNode};
use c4_ctx::c4_core::item_type as t;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use crate::bulk::{self, Link};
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
/// A script as `programming/export` gave it, and how it read then. The controller takes the lines
/// about what is removed out of the scripts of others by itself, a moment later: a script that reads
/// like the old one with lines left out is untouched. One with anything else in it was changed since.
struct Script {
    device: i64,
    event: i64,
    xml: String,
    text: String,
}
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
    /// Connections with others and among them, with the class each was made with.
    links: Vec<(Link, String)>,
    scripts: Vec<Script>,
    /// Lighting scenes: scene, its name, the light, and what the light did in it.
    scenes: Vec<(i64, String, i64, Value)>,
    /// Said when it is kept: what will not come back.
    lost: Vec<String>,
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
async fn piece(ctx: &Ctx, items: &Items, n: &ItemNode, lost: &mut Vec<String>) -> Piece {
    let name = model::shown(n).name.clone();
    if !matches!(n.item_type, t::DRIVER | t::PROXY) {
        let room = match n.item_type {
            t::ROOM => detail::get_item(ctx, n.id).await.map(|i| detail::room_values(model::state_of(&i).as_ref())).unwrap_or(Value::Null),
            _ => Value::Null,
        };
        let mut inside = Vec::new();
        for c in n.children.iter().filter(|c| c.item_type != t::AGENT) {
            inside.push(Box::pin(piece(ctx, items, c, lost)).await);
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
        if let Ok(m) = Box::pin(menus::standing(ctx, part)).await {
            if !m.is_empty() {
                d.menus.push((part, m));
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

/// The connections of these items with others and with each other, lower end first, with the class
/// each was made with. Not the ones inside one device.
fn joined(device: &dyn Fn(i64) -> Option<i64>, ends: &[decode::Binding], inside: &HashSet<i64>) -> Vec<(Link, String)> {
    let mut out: BTreeMap<Link, String> = BTreeMap::new();
    for b in ends.iter().filter(|b| b.is_bound) {
        for o in &b.bound {
            if device(b.device_id) == device(o.device_id) || !(inside.contains(&b.device_id) || inside.contains(&o.device_id)) {
                continue;
            }
            let (a, z) = ((b.device_id, b.binding_id), (o.device_id, o.binding_id));
            let (a, z) = if a < z { (a, z) } else { (z, a) };
            let class = o.classes.first().cloned().or_else(|| b.classes.first().map(|c| c.class.clone())).unwrap_or_default();
            out.entry((a.0, a.1, z.0, z.1)).or_insert(class);
        }
    }
    out.into_iter().collect()
}

/// How a script reads now; empty when it has no lines.
pub(crate) async fn reads(ctx: &Ctx, device: i64, event: i64) -> String {
    match ask(ctx, "programming", "export", json!({ "device": device, "event": event })).await {
        Ok(v) => v["text"].as_str().unwrap_or("").to_string(),
        Err(_) => String::new(),
    }
}

/// Write down everything about these rows before they are removed. Never fails: what could not be
/// read is told in the answer of `remove`.
pub(crate) async fn keep(ctx: &Ctx, items: &Items, tops: &[&ItemNode]) -> Gone {
    let mut lost = Vec::new();
    let inside = bulk::everything_in(tops);
    let mut out = Gone { token: next_token(), system: bulk::system(ctx), tops: Vec::new(), links: Vec::new(), scripts: Vec::new(), scenes: Vec::new(), lost: Vec::new() };
    for n in tops {
        // Where it stands: before the next of its neighbours, or last.
        let next = items.by_id(n.parent).and_then(|p| {
            let at = p.children.iter().position(|c| c.id == n.id)?;
            p.children[at + 1..].iter().find(|c| c.item_type != t::AGENT && !inside.contains(&c.id)).map(|c| model::shown(c).id)
        });
        out.tops.push((Box::pin(piece(ctx, items, n, &mut lost)).await, n.parent, next));
    }
    let all: Vec<i64> = inside.iter().copied().collect();
    match bulk::ends_of(ctx, &all).await {
        Ok(ends) => out.links = joined(&device_of(items), &ends, &inside),
        Err(e) => lost.push(format!("Its connections could not be read ({}), make them again.", e.message)),
    }
    match replace::scripts(ctx, &inside).await {
        Ok(all) => {
            for (device, event) in all {
                if let Ok(v) = ask(ctx, "programming", "export", json!({ "device": device, "event": event })).await {
                    out.scripts.push(Script { device, event, xml: v["xml"].as_str().unwrap_or("").to_string(), text: v["text"].as_str().unwrap_or("").to_string() });
                }
            }
        }
        Err(e) => lost.push(format!("The programming could not be read ({}), it does not come back.", e.message)),
    }
    // Lighting scenes: what each light did in them.
    let lights: Vec<i64> = inside.iter().copied().filter(|id| items.by_id(*id).is_some_and(|n| n.driver_file.as_deref() == Some("light_v2.c4i"))).collect();
    if !lights.is_empty() && items.all().iter().any(|n| n.driver_file.as_deref() == Some("control4_agent_adv_lighting.c4i")) {
        if let Ok(all) = ask(ctx, "agents", "scenes", json!({})).await {
            for s in all["scenes"].as_array().into_iter().flatten() {
                let mine: Vec<i64> = lights.iter().copied().filter(|l| s["member_ids"].as_array().is_some_and(|m| m.iter().any(|m| m == l))).collect();
                let (Some(scene), false) = (s["scene_id"].as_i64(), mine.is_empty()) else { continue };
                let Ok(full) = ask(ctx, "agents", "scene", json!({ "scene_id": scene })).await else { continue };
                for l in mine {
                    if let Some(m) = full["members"].as_array().into_iter().flatten().find(|m| m["device_id"] == l) {
                        out.scenes.push((scene, s["name"].as_str().unwrap_or("").to_string(), l, m.clone()));
                    }
                }
            }
        }
    }
    out.lost = lost;
    out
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
pub(crate) fn lost(gone: &Gone) -> Vec<String> {
    gone.lost.clone()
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
        let items = if waits { crate::items_fresh(ctx).await? } else { crate::items(ctx).await? };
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
            let fresh = crate::items_fresh(ctx).await?;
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

/// The `map` of `programming/paste` for one script: every old item and every variable of an old
/// item that its head names, with what stands for it now.
pub(crate) fn paste_map(xml: &str, ids: &HashMap<i64, i64>) -> Value {
    let mut map = serde_json::Map::new();
    for key in xml.split("<uses key=\"").skip(1).filter_map(|rest| rest.split('"').next()) {
        let Some((kind, what)) = key.split_once(':') else { continue };
        let mut numbers = what.split(',').map(|n| n.trim().parse::<i64>().ok());
        let (Some(Some(first)), second) = (numbers.next(), numbers.next().flatten()) else { continue };
        let Some(new) = ids.get(&first) else { continue };
        match (kind, second) {
            ("item", _) => map.insert(key.to_string(), json!(new.to_string())),
            ("var", Some(v)) => map.insert(key.to_string(), json!(format!("{new},{v}"))),
            _ => None,
        };
    }
    Value::Object(map)
}

/// `put_back`: make again what a removal took, and give it back what hung on it.
pub async fn put_back(ctx: &Ctx, token: u64) -> AreaResult {
    let Some(at) = GONE.lock().unwrap().iter().position(|g| g.token == token) else {
        return Err(AreaError::conflict("This removal cannot be taken back: it was put back already, the program was started again since, or too many removals came after it. The project from before it is saved on this computer (Tools, Backup)."));
    };
    if GONE.lock().unwrap()[at].system != bulk::system(ctx) {
        return Err(AreaError::conflict("This was removed from another project than the one that is open now, so it is not put back here."));
    }
    let items = crate::items(ctx).await?;
    let earlier = bulk::renumbered(ctx, &items);
    let place = |id: i64| earlier.get(&id).copied().unwrap_or(id);
    {
        let list = GONE.lock().unwrap();
        for (p, parent, _) in &list[at].tops {
            if items.by_id(place(*parent)).is_none() {
                let name = match p { Piece::Device(d) => &d.name, Piece::Place(p) => &p.name };
                return Err(AreaError::conflict(format!("\"{name}\" cannot be put back: the place it was in is not in the project any more.")));
            }
        }
    }
    // It is taken out of the list while it is made, so that it is never made twice at once.
    let gone = GONE.lock().unwrap().remove(at);
    let mut out = Made { earlier: earlier.clone(), start: items.all().iter().map(|n| n.id).collect(), ..Default::default() };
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
    let mut items = crate::items_fresh(ctx).await?;
    // Where it stood.
    for ((_, parent, next), row) in gone.tops.iter().zip(out.rows.clone()) {
        let Some(next) = next.map(place).filter(|n| items.by_id(*n).is_some()) else { continue };
        if let Err(e) = Box::pin(write::move_item(ctx, &Args::new(json!({ "id": row, "parent": place(*parent), "before": next })))).await {
            out.notes.push(format!("It stands at the end of its place, not where it was ({}).", e.message));
        }
        items = crate::items_fresh(ctx).await?;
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
    // Connections: the ones that are not there by themselves.
    let mut connected = 0;
    if !gone.links.is_empty() {
        let new: Vec<i64> = out.ids.values().copied().collect();
        let there: HashSet<Link> = match bulk::ends_of(ctx, &new).await {
            Ok(ends) => joined(&device_of(&items), &ends, &new.iter().copied().collect()).into_iter().map(|l| l.0).collect(),
            Err(_) => HashSet::new(),
        };
        for ((a, ab, z, zb), class) in &gone.links {
            let (a, z) = ((out.now(*a), *ab), (out.now(*z), *zb));
            let (a, z) = if a < z { (a, z) } else { (z, a) };
            if there.contains(&(a.0, a.1, z.0, z.1)) {
                connected += 1;
                continue;
            }
            let mut args = json!({ "device": a.0, "binding": a.1, "to_device": z.0, "to_binding": z.1 });
            if !class.is_empty() {
                args["class"] = json!(class);
            }
            match ask(ctx, "connections", "connect", args).await {
                Ok(_) => connected += 1,
                Err(e) => {
                    let name = |id: i64| items.by_id(id).map(|n| detail::with_room(&items, n)).unwrap_or_else(|| format!("item {id}"));
                    out.notes.push(format!("The connection between {} and {} was not made again: {}", name(a.0), name(z.0), e.message));
                }
            }
        }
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
    // Programming: its own scripts, and the lines in the scripts of others.
    let mut scripts = 0;
    for s in &gone.scripts {
        let device = out.now(s.device);
        // A script of something that stayed: only when nobody changed it since.
        if !out.ids.contains_key(&s.device) && !only_less(&s.text, &reads(ctx, device, s.event).await) {
            let name = items.by_id(device).map(|n| detail::with_room(&items, n)).unwrap_or_default();
            out.notes.push(format!("A script of {name} was changed since, so its lines about what was removed were not put back there."));
            continue;
        }
        let args = json!({ "device": device, "event": s.event, "replace": true, "xml": s.xml, "map": paste_map(&s.xml, &earlier.iter().chain(&out.ids).map(|(a, b)| (*a, *b)).collect()) });
        match ask(ctx, "programming", "paste", args).await {
            Ok(_) => scripts += 1,
            Err(e) => {
                let name = items.by_id(device).map(|n| detail::with_room(&items, n)).unwrap_or_default();
                out.notes.push(format!("A script of {name} was not put back: {}", e.message));
            }
        }
    }
    // Lighting scenes.
    let mut scenes = 0;
    for (scene, name, light, was) in &gone.scenes {
        let new = out.now(*light);
        let r = async {
            ask(ctx, "agents", "scene_members_add", json!({ "scene_id": scene, "device_ids": [new] })).await?;
            let s = ask(ctx, "agents", "scene", json!({ "scene_id": scene })).await?;
            let member = |id: i64| s["members"].as_array().into_iter().flatten().find(|m| m["device_id"] == id).cloned();
            let Some(is) = member(new) else { return Err(AreaError::not_confirmed("the light did not come into it")) };
            let (light_now, _) = replace::fitted(was, &is);
            ask(ctx, "agents", "scene_lights_put", json!({ "scene_id": scene, "lights": [light_now] })).await?;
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
    bulk::renumber(ctx, &out.ids);
    write::changed(ctx, "added", out.rows.first().copied().unwrap_or(0));
    let fresh = crate::items_fresh(ctx).await?;
    let missing: Vec<&String> = out.rows.iter().zip(&out.names).filter(|(id, _)| fresh.by_id(**id).is_none()).map(|(_, n)| n).collect();
    if !missing.is_empty() {
        return Err(AreaError::not_confirmed(format!("The controller accepted it, and still these are not in the project: {}.", missing.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", "))));
    }
    out.notes.extend(gone.lost.iter().cloned());
    // The screen shows it again and says what did not come back.
    ctx.emit(KEY, "put_back", json!({ "id": out.rows.first(), "names": out.names, "notes": out.notes }));
    Ok(json!({
        "id": out.rows.first(), "ids": out.rows, "names": out.names,
        "connections": connected, "connections_before": gone.links.len(),
        "scripts": scripts, "scripts_before": gone.scripts.len(),
        "scenes": scenes, "scenes_before": gone.scenes.len(),
        "numbers": out.ids.iter().map(|(old, new)| json!({ "was": old, "is": new })).collect::<Vec<_>>(),
        "notes": out.notes,
        // The same under the name every undo has for it.
        "not_back": out.notes,
        "undo": back("remove", json!({ "ids": out.rows, "keep_copy": false })),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_names_what_stands_for_the_removed_items() {
        let xml = "<codeitems>\n<names project=\"x\">\n<uses key=\"item:120\" name=\"Den-&gt;Lamp\" driver=\"light_v2.c4i\"/>\n<uses key=\"item:44\" name=\"Hall-&gt;Pad\" driver=\"\"/>\n<uses key=\"var:120,1001\" name=\"Lamp level\" driver=\"\"/>\n<uses key=\"var:44,7\" name=\"x\" driver=\"\"/>\n<uses key=\"entry:9,3\" name=\"Evening\" driver=\"\"/>\n</names>\n</codeitems>";
        let ids = HashMap::from([(120, 300), (119, 299)]);
        // Only what was removed is named: the rest is found as it is.
        assert_eq!(paste_map(xml, &ids), json!({ "item:120": "300", "var:120,1001": "300,1001" }));
        assert_eq!(paste_map("<codeitems/>", &ids), json!({}));
    }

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
        assert_eq!(joined(&device, &ends, &HashSet::from([20, 21])), [((20, 300, 50, 1), "BUTTON_LINK".to_string())]);
    }
}
