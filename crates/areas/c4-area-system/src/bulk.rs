//! Changes to several items at once, copies, and what a removal would take with it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use c4_ctx::c4_core::decode::{self, CodeItem, ItemNode};
use c4_ctx::c4_core::item_type as t;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use crate::detail::{self, get_item, not_found};
use crate::model::{self, Defs};
use crate::setup::{Take, Taken};
use crate::write::{self, back, changed, whole_item};
use crate::KEY;

/// `id` or `ids`: the items an op is about.
pub fn ids(args: &Args) -> AreaResult<Vec<i64>> {
    let mut all = if args.has("ids") { args.list_i64("ids")? } else { vec![args.i64("id")?] };
    let mut seen = HashSet::new();
    all.retain(|i| seen.insert(*i));
    if all.is_empty() { Err(AreaError::bad_request("Say which items: id or ids.")) } else { Ok(all) }
}

/// The items that really go when these rows are removed: driver items, and nothing that is
/// inside another one of them.
pub(crate) fn outermost<'a>(items: &'a Items, ids: &[i64]) -> AreaResult<Vec<&'a ItemNode>> {
    let mut out: Vec<&ItemNode> = Vec::new();
    for id in ids {
        let n = whole_item(items, *id)?;
        match n.item_type {
            t::PROJECT => return Err(AreaError::bad_request("The project itself cannot be removed.")),
            t::AGENT => return Err(AreaError::bad_request("Agents are removed in the Agents view.")),
            _ => {}
        }
        if !out.iter().any(|o| o.id == n.id) {
            out.push(n);
        }
    }
    let all: Vec<i64> = out.iter().map(|n| n.id).collect();
    out.retain(|n| !items.path(n.id).iter().any(|p| p.id != n.id && all.contains(&p.id)));
    Ok(out)
}

fn acts_on(s: &CodeItem, inside: &HashSet<i64>) -> usize {
    inside.contains(&s.device) as usize + s.subitems.iter().map(|c| acts_on(c, inside)).sum::<usize>()
}

/// Both ends of a connection, the lower one first: device, connection, device, connection.
pub(crate) type Link = (i64, i64, i64, i64);

/// The connections of the items `inside` with others, and which of these the controller made by
/// itself: a new room to the thermostat of the house, a keypad to its driver.
pub(crate) fn links(items: &Items, ends: &[decode::Binding], inside: &HashSet<i64>) -> (HashSet<Link>, HashSet<Link>) {
    let (mut all, mut auto) = (HashSet::new(), HashSet::new());
    let device = |id: i64| items.by_id(id).map(|n| model::resolve(items, n).device.id);
    for b in ends.iter().filter(|b| b.is_bound) {
        for o in &b.bound {
            // The driver and its own parts are wired together; that is not something a person made.
            let own = device(b.device_id) == device(o.device_id);
            if !own && (inside.contains(&b.device_id) || inside.contains(&o.device_id)) {
                let (a, z) = ((b.device_id, b.binding_id), (o.device_id, o.binding_id));
                let (a, z) = if a < z { (a, z) } else { (z, a) };
                all.insert((a.0, a.1, z.0, z.1));
                if b.classes.iter().any(|c| c.autobind) {
                    auto.insert((a.0, a.1, z.0, z.1));
                }
            }
        }
    }
    (all, auto)
}

/// What hangs on some items.
struct Hangs {
    links: HashSet<Link>,
    auto: HashSet<Link>,
    ends: Vec<decode::Binding>,
    scripts: usize,
    steps: usize,
    lines: usize,
    elsewhere: BTreeMap<String, usize>,
}

async fn hangs(ctx: &Ctx, items: &Items, inside: &HashSet<i64>) -> AreaResult<Hangs> {
    let ends = decode::bindings(&crate::director(ctx).await?.get_bindings().await?.check()?.root);
    let (links, auto) = links(items, &ends, inside);
    let mut out = Hangs { links, auto, ends, scripts: 0, steps: 0, lines: 0, elsewhere: BTreeMap::new() };
    for e in detail::code(ctx).await?.iter().filter(|e| !e.steps.is_empty()) {
        let Some(owner) = detail::owner_of(items, e.device_id) else { continue };
        if inside.contains(&e.device_id) {
            out.scripts += 1;
            out.steps += e.count_steps();
        } else {
            let n: usize = e.steps.iter().map(|s| acts_on(s, inside)).sum();
            if n > 0 {
                out.lines += n;
                *out.elsewhere.entry(owner).or_default() += n;
            }
        }
    }
    Ok(out)
}

pub(crate) fn everything_in(tops: &[&ItemNode]) -> HashSet<i64> {
    tops.iter().flat_map(|n| n.walk()).map(|n| n.id).collect()
}

/// `loss`: what goes when these items are removed: the items, their connections, their own
/// scripts, and the lines of other scripts that use them. Changes nothing.
pub async fn loss(ctx: &Ctx, ids: &[i64]) -> AreaResult {
    let items = crate::items(ctx).await?;
    let tops = outermost(&items, ids)?;
    let count = |ty: i64| tops.iter().flat_map(|n| n.walk()).filter(|n| n.item_type == ty).count();
    let devices = tops
        .iter()
        .flat_map(|n| n.walk())
        .filter(|n| n.item_type == t::DRIVER || (n.item_type == t::PROXY && items.by_id(n.parent).is_some_and(|p| p.item_type != t::DRIVER)))
        .count();
    let gone = everything_in(&tops);
    let h = hangs(ctx, &items, &gone).await?;
    // Lighting scenes they are a member of. A project without that agent has none.
    let scenes = crate::replace::ask(ctx, "agents", "scenes", json!({})).await.unwrap_or_default();
    let scenes: Vec<&Value> = scenes["scenes"].as_array().into_iter().flatten()
        .filter(|s| s["member_ids"].as_array().is_some_and(|m| m.iter().any(|i| i.as_i64().is_some_and(|i| gone.contains(&i)))))
        .map(|s| &s["name"])
        .collect();
    Ok(json!({
        "scenes": scenes,
        "ids": tops.iter().map(|n| model::shown(n).id).collect::<Vec<_>>(),
        "names": tops.iter().map(|n| model::shown(n).name.clone()).collect::<Vec<_>>(),
        "floors": count(t::FLOOR), "rooms": count(t::ROOM), "devices": devices,
        "connections": h.links.len(), "automatic": h.auto.len(), "scripts": h.scripts, "steps": h.steps,
        "lines_elsewhere": h.lines,
        "used_by": h.elsewhere.into_iter().map(|(name, lines)| json!({ "name": name, "lines": lines })).collect::<Vec<_>>(),
    }))
}

/// How many projects saved before a removal are kept.
const COPIES: usize = 20;
const COPY_NAME: &str = "before-remove-";

/// Forget the oldest of the copies made here. Files with another name are never touched.
pub(crate) fn thin_out(dir: &Path, keep: usize) {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(COPY_NAME) && n.ends_with(".xml")))
        .collect();
    // The names carry the time, so they sort by age.
    all.sort();
    for p in all.iter().take(all.len().saturating_sub(keep)) {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(p.with_extension("json"));
    }
}
/// What the list of backups tells about a copy: of which project and controller it is, and what came after it.
fn about_copy(status: &Value, project: &str, why: &str) -> Value {
    json!({
        "project": project, "why": why,
        "controller": { "name": status["director"]["name"], "address": status["host"], "uuid": status["director"]["uuid"], "version": status["director"]["version"] },
    })
}

/// Save the whole project as it is now on this computer. A removal cannot be taken back by the
/// controller; with this file the project can be put back.
async fn save_copy(ctx: &Ctx, project: &str, why: &str) -> AreaResult<String> {
    let dir = ctx.data_dir("exports")?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let file = dir.join(format!("{COPY_NAME}{now:014}.xml"));
    let v = c4_ctx::session::dispatch("project_export", json!({ "file": file.to_string_lossy() }), ctx).await?;
    // Without this file beside it the copy is still a copy.
    let _ = std::fs::write(file.with_extension("json"), about_copy(&ctx.status(), project, why).to_string());
    thin_out(&dir, COPIES);
    Ok(v["file"].as_str().unwrap_or("").to_string())
}

/// What was added since the program started. Doing an undone add again (Redo) makes items with
/// other ids, while the history still names the first ones: this leads from those to the new ones.
struct Made {
    system: String,
    /// Type, parent and name of each.
    place: Vec<(i64, i64, String)>,
    /// Their rows, and every id in them.
    tops: Vec<i64>,
    all: Vec<i64>,
    /// What the controller made and connected by itself at the same time: the first cable box comes
    /// with "Cable TV", a controller is connected to the room it is in.
    with: Vec<i64>,
    links: HashSet<Link>,
    /// Every id that was in the project before it.
    before: HashSet<i64>,
    undone: bool,
}
static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());

/// What was removed and made again has another number, while the history (and an AI) still names the
/// first one. This leads from the old number to the one that stands for it now, for each system.
static NOW: Mutex<Vec<(String, HashMap<i64, i64>)>> = Mutex::new(Vec::new());

/// The shared room bands this session's adds made by themselves — a room's "Cable TV" and "UHF/VHF"
/// come with the first television — per system: the band's id, mapped to the ids that were already in
/// the project when that add was made (its `before`). Kept apart from each add's record so the undo of
/// a later add can still find a band an earlier add made, and so the undo never removes a band that was
/// there before this session. The before-set tells a device older than the band (which lived without
/// it, so does not keep it) from a newer one (which the controller let share it). Renumbered with the
/// rest on undo/redo.
static CREATED: Mutex<Vec<(String, HashMap<i64, HashSet<i64>>)>> = Mutex::new(Vec::new());

/// Whether `id` is a band this session's adds made on `system` (see [`CREATED`]).
fn session_made(system: &str, id: i64) -> bool {
    CREATED.lock().unwrap().iter().any(|(s, m)| s == system && m.contains_key(&id))
}

/// The ids that were in the project when this session's add made the band `id` on `system` — empty if
/// not recorded (then every consumer is treated as newer, so a band is kept rather than wrongly taken).
fn band_before(system: &str, id: i64) -> HashSet<i64> {
    CREATED.lock().unwrap().iter().find(|(s, _)| s == system).and_then(|(_, m)| m.get(&id)).cloned().unwrap_or_default()
}

/// Follow the numbers to the last one. `there`: whether a number is in the project; one that is there means itself.
pub(crate) fn follow(map: &HashMap<i64, i64>, id: i64, there: impl Fn(i64) -> bool) -> i64 {
    let mut at = id;
    for _ in 0..=map.len() {
        if there(at) {
            return at;
        }
        let Some(next) = map.get(&at) else { break };
        at = *next;
    }
    id
}
/// The old numbers of this system with what stands for each now, as far as that is in the project.
pub(crate) fn renumbered(ctx: &Ctx, items: &Items) -> HashMap<i64, i64> {
    let sys = system(ctx);
    let list = NOW.lock().unwrap();
    let Some((_, map)) = list.iter().find(|n| n.0 == sys) else { return HashMap::new() };
    let there = |id: i64| items.by_id(id).is_some();
    map.keys().map(|id| (*id, follow(map, *id, there))).filter(|(a, b)| a != b).collect()
}
pub(crate) fn any_renumbered(ctx: &Ctx) -> bool {
    let list = NOW.lock().unwrap();
    !list.is_empty() && { let sys = system(ctx); list.iter().any(|n| n.0 == sys) }
}
/// These items were made again under other numbers.
pub(crate) fn renumber(ctx: &Ctx, ids: &HashMap<i64, i64>) {
    ctx.undo().renumbered(ids);
    let sys = system(ctx);
    let mut list = NOW.lock().unwrap();
    match list.iter_mut().find(|n| n.0 == sys) {
        Some((_, map)) => map.extend(ids.iter().map(|(a, b)| (*a, *b))),
        None => list.push((sys.clone(), ids.clone())),
    }
    drop(list);
    // The session's bands and their before-sets follow the new numbers too, so a later undo still
    // finds them and still tells an older device from a newer one.
    {
        let remap = |id: &i64| ids.get(id).copied().unwrap_or(*id);
        let mut created = CREATED.lock().unwrap();
        if let Some((_, map)) = created.iter_mut().find(|(s, _)| *s == sys) {
            *map = map.iter().map(|(band, before)| (remap(band), before.iter().map(remap).collect())).collect();
        }
    }
    // The undo of the add that made them knows them by the new numbers too.
    let now = |id: &i64| ids.get(id).copied().unwrap_or(*id);
    let mut made = MADE.lock().unwrap();
    let again: Vec<Made> = made
        .iter()
        .filter(|m| m.system == sys && m.all.iter().any(|id| ids.contains_key(id)))
        .map(|m| Made {
            system: sys.clone(),
            place: m.place.iter().map(|(ty, parent, name)| (*ty, now(parent), name.clone())).collect(),
            tops: m.tops.iter().map(now).collect(),
            all: m.all.iter().map(now).collect(),
            with: m.with.iter().map(now).collect(),
            links: m.links.iter().map(|l| { let (a, z) = ((now(&l.0), l.1), (now(&l.2), l.3)); let (a, z) = if a < z { (a, z) } else { (z, a) }; (a.0, a.1, z.0, z.1) }).collect(),
            before: m.before.iter().map(now).collect(),
            undone: false,
        })
        .collect();
    made.extend(again);
}
/// The arguments of an op with the numbers that stand for removed items now. Only where an item is
/// meant: the number of a button or a level stays.
pub(crate) fn with_new_numbers(args: &mut Value, map: &HashMap<i64, i64>) {
    with_new_numbers_of(args, map, &["id", "ids", "parent", "before", "added", "with", "rooms", "lights", "devices", "screen", "texts"]);
}
/// `items`: the names of the arguments that hold numbers of items.
pub(crate) fn with_new_numbers_of(args: &mut Value, map: &HashMap<i64, i64>, items: &[&str]) {
    fn put(v: &mut Value, map: &HashMap<i64, i64>, items: &[&str]) {
        match v {
            Value::Number(n) => if let Some(new) = n.as_i64().and_then(|n| map.get(&n)) { *v = json!(new) },
            Value::Array(all) => all.iter_mut().for_each(|v| put(v, map, items)),
            Value::Object(_) => with_new_numbers_of(v, map, items),
            _ => {}
        }
    }
    for (key, v) in args.as_object_mut().into_iter().flatten() {
        if items.contains(&key.as_str()) {
            put(v, map, items);
        }
    }
}

pub(crate) fn system(ctx: &Ctx) -> String {
    ctx.project_key()
}

/// The broadcast RF bands a television or tuner's room gets as shared room devices, each one made by
/// the controller by itself and wrapped as `roomdevice.c4i-<file>-<n>`. The satellite/subscription RF
/// sources (rf_dish, rf_directv, rf_sirius, rf_xm, …) are devices a person adds, not these, and are
/// left off deliberately: the `roomdevice.c4i-` prefix alone also covers ordinary room devices such
/// as contact and motion sensors, so matching on it would risk deleting a real device.
const ROOM_BANDS: &[&str] = &["rf_am.c4i", "rf_am_fm.c4i", "rf_cable.c4i", "rf_fm.c4i", "rf_uhf_vhf.c4i"];

/// If `name` names a shared room band (see [`ROOM_BANDS`]), the connector class it offers
/// (`RF_UHF_VHF`, the class a TV's aerial input consumes); otherwise `None`. Accepts both forms the
/// controller uses: the plain driver file `rf_uhf_vhf.c4i` that `item_tree` reads from
/// `config_data_file` into [`ItemNode::driver_file`] (what the sweep actually sees), and the long
/// `device_data_ref` form `roomdevice.c4i-rf_uhf_vhf.c4i-5` the flat list shows. Matching the band
/// file exactly (never the bare `roomdevice.c4i-` prefix, which sensors share) keeps it precise.
fn room_band_class(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let stem = match lower.strip_prefix("roomdevice.c4i-").and_then(|rest| rest.split_once(".c4i")) {
        Some((stem, _)) => format!("{stem}.c4i"),
        None => lower,
    };
    ROOM_BANDS.contains(&stem.as_str()).then(|| stem.trim_end_matches(".c4i").to_ascii_uppercase())
}

/// Whether a connector class is one a shared room band offers.
pub(crate) fn is_band_class(class: &str) -> bool {
    ROOM_BANDS.iter().any(|b| b.trim_end_matches(".c4i").eq_ignore_ascii_case(class))
}

/// The room-band class a project item offers, from whichever field carries the driver file — the plain
/// `driver_file` (`item_tree`'s `config_data_file`) or the long `driver_ref` (`device_data_ref`).
pub(crate) fn node_band_class(n: &ItemNode) -> Option<String> {
    n.driver_file.as_deref().and_then(room_band_class).or_else(|| n.driver_ref.as_deref().and_then(room_band_class))
}

/// Whether this is a band a room gets by itself ("Cable TV", "UHF/VHF"): it belongs to the room and to no device.
pub fn is_room_band(n: &ItemNode) -> bool { node_band_class(n).is_some() }

/// Whether the undo of an add should take out a shared room band `band` that offers `class`, given
/// every binding in the project, `inside` (the ids being removed) and `band_before` (the ids that were
/// in the project when this session's add made the band). `is_band` says which ids are room bands (they
/// carry the class too and must not count as consumers), `programmed` which ids have programming of
/// their own. True only when: the band is not programmed; it is wired to nothing outside `inside`; a
/// device being removed has an input of `class`; and nothing that STAYS keeps it — a staying device
/// keeps the band only when it is newer than the band (not in `band_before`), since a device older than
/// the band lived without it and does not depend on it (the owner's EA-1 has TVs with free, unwired antenna
/// inputs that predate the band). A wired staying device is already caught by `wired_outside`. So an
/// older real device, another room's band, or a band that predates this session is kept.
fn band_goes(band: i64, class: &str, inside: &HashSet<i64>, bindings: &[decode::Binding], is_band: impl Fn(i64) -> bool, programmed: &HashSet<i64>, band_before: &HashSet<i64>) -> bool {
    if programmed.contains(&band) {
        return false;
    }
    let wired_outside = bindings.iter().any(|b| b.device_id == band && b.is_bound && b.bound.iter().any(|e| !inside.contains(&e.device_id)));
    if wired_outside {
        return false;
    }
    // A consumer of this class, never a band (a band's own input carries the class too).
    let wants = |dev: i64| !is_band(dev) && bindings.iter().any(|b| b.device_id == dev && !b.provider && b.classes.iter().any(|c| c.class.eq_ignore_ascii_case(class)));
    let devices: HashSet<i64> = bindings.iter().map(|b| b.device_id).collect();
    let removed_wants = devices.iter().any(|d| inside.contains(d) && wants(*d));
    // A staying device keeps the band only if it is newer than the band. One not in `band_before` is
    // treated as newer, so a missing record keeps the band (leaves an item) rather than deletes one.
    let staying_keeper = devices.iter().any(|d| !inside.contains(d) && !band_before.contains(d) && wants(*d));
    removed_wants && !staying_keeper
}

/// Remember these bands as made by an add of this session. `before`: what was in the project before that add.
fn came_with(system: &str, bands: Vec<i64>, before: &HashSet<i64>) {
    if bands.is_empty() {
        return;
    }
    let mut created = CREATED.lock().unwrap();
    if !created.iter().any(|(s, _)| s == system) {
        created.push((system.to_string(), HashMap::new()));
    }
    let map = &mut created.iter_mut().find(|(s, _)| s == system).unwrap().1;
    for b in bands {
        map.entry(b).or_insert_with(|| before.clone());
    }
}

/// Remember what adding made: `items` is the project now, `before` the one it was added to. The
/// answer is the way back (`undo`).
pub async fn made(ctx: &Ctx, before: &Items, items: &Items, tops: &[i64]) -> Value {
    let nodes: Vec<&ItemNode> = tops.iter().filter_map(|id| items.by_id(*id)).map(|n| model::resolve(items, n).device).collect();
    let all: Vec<i64> = nodes.iter().flat_map(|n| n.walk()).map(|n| n.id).collect();
    // Without an answer here only the undo gets more careful.
    let links = match ends_of(ctx, &all).await {
        Ok(ends) => links(items, &ends, &all.iter().copied().collect()).0,
        Err(_) => HashSet::new(),
    };
    let new = |id: &i64| before.by_id(*id).is_none() && !all.contains(id) && items.by_id(*id).is_some();
    let with: HashSet<i64> = links.iter().flat_map(|l| [l.0, l.2]).filter(new).collect();
    let place: Vec<(i64, i64, String)> = nodes.iter().map(|n| (n.item_type, n.parent, model::shown(n).name.clone())).collect();
    // The same in the same place as an add that was undone: it was done again.
    let sys = system(ctx);
    // A shared room band the controller made beside this add (a new item, not one of the add's own
    // rows, e.g. the room's UHF/VHF): remember it for the session with the ids that were here before
    // the add, so the undo can take it out when the last device that needs it goes — and never a band
    // that predates the session, nor one an older device merely has a free input for.
    let band_companions: Vec<i64> = items.all().into_iter().filter(|n| new(&n.id) && node_band_class(n).is_some()).map(|n| n.id).collect();
    let before_ids: HashSet<i64> = before.all().into_iter().map(|n| n.id).collect();
    came_with(&sys, band_companions, &before_ids);
    let again = MADE.lock().unwrap().iter().rev().find(|m| m.undone && m.system == sys && m.place == place && m.all.len() == all.len()).map(|m| m.all.clone());
    if let Some(old) = again.filter(|old| *old != all) {
        renumber(ctx, &old.into_iter().zip(all.iter().copied()).collect());
    }
    let mut list = MADE.lock().unwrap();
    if list.len() >= 500 {
        list.remove(0);
    }
    list.push(Made { system: system(ctx), place, tops: tops.to_vec(), all: all.clone(), with: with.into_iter().collect(), links, before: before_ids, undone: false });
    back("remove", json!({ "ids": tops, "added": all }))
}

/// The connections of a few items, or all of them when there are many to ask for.
pub(crate) async fn ends_of(ctx: &Ctx, ids: &[i64]) -> AreaResult<Vec<decode::Binding>> {
    let d = crate::director(ctx).await?;
    if ids.len() > 12 {
        return Ok(decode::bindings(&d.get_bindings().await?.check()?.root));
    }
    let mut out = Vec::new();
    for id in ids {
        out.extend(decode::bindings(&d.get_bindings_by_device(*id).await?.check()?.root));
    }
    Ok(out)
}

/// What the undo of an add takes away.
#[derive(Default)]
struct Undoes {
    rows: Vec<i64>,
    all: Vec<i64>,
    with: Vec<i64>,
    links: HashSet<Link>,
    /// What was in the project before the add, when that is known.
    before: Option<HashSet<i64>>,
}

/// What the undo of an add removes now: the items it names or, after it was undone and done again,
/// the ones made then. No rows when they are gone already.
fn still_there(ctx: &Ctx, items: &Items, tops: &[i64], added: &[i64]) -> Undoes {
    let there = |ids: &[i64]| ids.iter().copied().filter(|id| items.by_id(*id).is_some()).collect::<Vec<_>>();
    let take = |m: &Made| Undoes { rows: there(&m.tops), all: m.all.clone(), with: there(&m.with), links: m.links.clone(), before: Some(m.before.clone()) };
    let sys = system(ctx);
    let list = MADE.lock().unwrap();
    let now = there(tops);
    if !now.is_empty() {
        let known = list.iter().rev().find(|m| m.system == sys && m.all == added).map(take).unwrap_or_default();
        return Undoes { rows: now, all: added.to_vec(), ..known };
    }
    let Some(at) = list.iter().position(|m| m.undone && m.system == sys && m.all == added) else { return Default::default() };
    let later = list[at + 1..].iter().rev().filter(|m| m.system == sys && m.place == list[at].place);
    later.map(take).find(|u| !u.rows.is_empty()).unwrap_or_default()
}

/// `remove`: delete items and everything in them (`RemoveItem` for each), then confirm that they
/// are gone. A device row removes its driver item, which takes its other parts along.
///
/// The project is saved to a file first (`keep_copy: false` leaves that out). With `added`, the ids
/// that adding something made, it is the undo of that: refused when anything was put into it or
/// connected to it since, and nothing to do when it is gone already.
///
/// `undoable`: what it takes is written down first (`gone::keep`), and the answer says how it is put
/// back (`put_back`). Not for the undo of an add, which is taken back by adding again.
pub async fn remove(ctx: &Ctx, ids: &[i64], added: Option<Vec<i64>>, keep_copy: bool, undoable: bool) -> AreaResult {
    let items = crate::items(ctx).await?;
    let mut known = match &added {
        Some(added) => still_there(ctx, &items, ids, added),
        None => Undoes { rows: ids.to_vec(), ..Default::default() },
    };
    if known.rows.is_empty() {
        return Ok(json!({ "ids": ids, "removed": 0, "unchanged": true }));
    }
    if added.is_some() {
        let tops = outermost(&items, &known.rows)?;
        if let Some(n) = tops.iter().flat_map(|n| n.walk()).find(|n| !known.all.contains(&n.id)) {
            return Err(AreaError::conflict(format!("\"{}\" was put into it since. Remove it yourself if that is what you want.", model::shown(n).name)));
        }
        let inside = everything_in(&tops);
        let h = Box::pin(hangs(ctx, &items, &inside)).await?;
        if h.links.iter().any(|l| !h.auto.contains(l) && !known.links.contains(l)) || h.scripts > 0 || h.lines > 0 {
            return Err(AreaError::conflict("It was connected or programmed since. Remove it yourself if that is what you want."));
        }
        // What came with it goes too, unless something else uses it by now.
        known.with.retain(|w| links(&items, &h.ends, &HashSet::from([*w])).0.iter().all(|l| inside.contains(&l.0) || inside.contains(&l.2)));
        // A shared room band with no outside wire (e.g. "UHF/VHF", kept once for the whole project) is
        // reached through no connection the line above can see. Take one out only when all hold, so a
        // real device or another room's band is never lost: its driver is a known room band (not merely
        // the roomdevice.c4i- prefix, which motion/contact sensors share); this session's own add made
        // it (never one here before the session — undo must restore, not delete); and [band_goes] — it
        // is wired to nothing outside what we remove, a removed device has an input of its class while
        // nothing left in the project does (counting neither the band nor any other band), and it has
        // no programming of its own. `h.ends` already holds every binding in the project.
        let band_sys = system(ctx);
        let band_of = |id: i64| items.by_id(id).and_then(node_band_class);
        // The controller makes them a moment after the add was answered: such a one was not in the project then, was not
        // before it either, and is in the same room.
        if let Some(before) = &known.before {
            let rooms: HashSet<i64> = tops.iter().map(|n| n.parent).collect();
            let late = items.all().into_iter().filter(|n| rooms.contains(&n.parent) && !inside.contains(&n.id) && !before.contains(&n.id) && node_band_class(n).is_some());
            came_with(&band_sys, late.map(|n| n.id).collect(), before);
        }
        let candidates: Vec<(i64, String)> = items.all().into_iter().filter_map(|n| {
            let class = band_of(n.id)?;
            (!inside.contains(&n.id) && !known.with.contains(&n.id) && session_made(&band_sys, n.id)).then_some((n.id, class))
        }).collect();
        if !candidates.is_empty() {
            // A band with programming of its own (steps) is left, so the undo never drops it silently.
            let programmed: HashSet<i64> = detail::code(ctx).await?.iter().filter(|e| !e.steps.is_empty()).map(|e| e.device_id).collect();
            let take: Vec<i64> = candidates.into_iter()
                .filter(|(id, class)| band_goes(*id, class, &inside, &h.ends, |d| band_of(d).is_some(), &programmed, &band_before(&band_sys, *id)))
                .map(|(id, _)| id).collect();
            known.with.extend(take);
        }
    }
    let ids = &known.rows[..];
    let outer = outermost(&items, ids)?;
    let mut tops: Vec<(i64, String, usize)> = outer.iter().map(|n| (n.id, model::shown(n).name.clone(), n.walk().len())).collect();
    let gone = if undoable && added.is_none() { Some(Box::pin(crate::gone::keep(ctx, &items, &outer)).await?) } else { None };
    tops.extend(known.with.iter().filter_map(|w| items.by_id(*w)).map(|n| (n.id, n.name.clone(), n.walk().len())));
    let copy = if keep_copy && added.is_none() && !ctx.is_practice() {
        let names = tops.iter().map(|t| t.1.as_str()).collect::<Vec<_>>();
        let what = if names.len() > 3 { format!("{} items", names.len()) } else { names.join(", ") };
        let project = items.flat.iter().find(|i| i.item_type.as_deref() == Some("1")).map(|i| i.name.clone()).unwrap_or_default();
        let r = Box::pin(save_copy(ctx, &project, &format!("Before {} {what}", if undoable { "removing" } else { "replacing" }))).await;
        Some(r.map_err(|e| AreaError { message: format!("Nothing was removed: the project could not be saved on this computer first. {}", e.message), ..e })?)
    } else {
        None
    };
    let d = crate::director(ctx).await?;
    // A practice run stops at the first change, and that is to be the removal.
    let emptied = gone.as_ref().filter(|_| !ctx.is_practice());
    if let Some(g) = emptied { Box::pin(crate::gone::empty_own(ctx, g)).await }
    let mut fault = None;
    for (id, _, _) in &tops {
        let one = match write::answered(d.remove_item(*id).await) {
            Ok(Some(r)) => r.check().map(|_| ()).map_err(AreaError::from),
            Ok(None) => match write::once_it_answers(ctx).await {
                Ok(now) if now.by_id(*id).is_none() => Ok(()),
                _ => Err(AreaError::new(504, "timeout", "The controller did not answer in time. It may still be removing: look again in a minute.")),
            },
            Err(e) => Err(e),
        };
        if let Err(e) = one {
            fault = Some(e);
            break;
        }
    }
    changed(ctx, "removed", tops[0].0);
    let fresh = match crate::items_fresh(ctx).await {
        Ok(f) => f,
        // Whether it is gone is not known, so neither is whether its scripts are missed.
        Err(e) if emptied.is_some_and(|g| g.has_own()) => return Err(AreaError { message: format!("{} It is not known whether it was removed. If it is still there, its own scripts are empty now: take them from the copy of the project (Tools, Backup).", e.message), ..e }),
        Err(e) => return Err(e),
    };
    let still = tops.iter().any(|(id, _, _)| fresh.by_id(*id).is_some());
    let not_given = match emptied { Some(g) if still => Box::pin(crate::gone::own_back(ctx, g, &fresh)).await, _ => Vec::new() };
    let and = not_given.iter().map(|n| format!(" {n}")).collect::<String>();
    let left: Vec<&str> = tops.iter().filter(|(id, _, _)| fresh.by_id(*id).is_some()).map(|(_, n, _)| n.as_str()).collect();
    if let Some(e) = fault {
        return Err(AreaError { message: format!("{} Still in the project: {}.{and}", e.message, left.join(", ")), ..e });
    }
    if !left.is_empty() {
        return Err(AreaError::not_confirmed(format!("The controller accepted the removal but these are still in the project: {}.{and}", left.join(", "))));
    }
    if let Some(added) = &added {
        let sys = system(ctx);
        MADE.lock().unwrap().iter_mut().filter(|m| m.system == sys && m.all == *added).for_each(|m| m.undone = true);
    }
    // The way back: everything is made again, with what hung on it.
    let (undo, not_back, left_behind) = match gone {
        Some(g) => {
            let (lost, left) = (crate::gone::lost(&g), Box::pin(crate::gone::left_behind(ctx, &g)).await);
            (crate::gone::kept(g), lost, left)
        }
        None => (json!([]), Vec::new(), Vec::new()),
    };
    Ok(json!({
        "id": ids[0], "item": tops[0].0, "name": tops[0].1,
        "names": tops.iter().map(|t| t.1.clone()).collect::<Vec<_>>(),
        "removed": tops.iter().map(|t| t.2).sum::<usize>(),
        "copy": copy,
        "undo": undo, "not_back": not_back,
        // Scripts that still have lines about it: they do nothing now.
        "points_at_nothing": left_behind,
    }))
}

/// Whether an item did not take a setting because it does not have it: nothing went wrong then.
fn lacks(why: &str) -> bool {
    ["has no setting", "has no property called", "does not store", "These settings belong to"].iter().any(|w| why.contains(w))
}

/// `set_many`: the same change on several items. Items that cannot take it are listed with the
/// reason; the others are changed.
pub async fn set_many(ctx: &Ctx, ids: &[i64], what: &str, key: &str, value: &Value) -> AreaResult {
    let mut done = Vec::new();
    let mut failed = Vec::new();
    let mut undo = Vec::new();
    let items = crate::items(ctx).await?;
    for id in ids {
        let r = match what {
            "property" => Box::pin(write::set_property(ctx, *id, key, value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string()).as_str())).await,
            "light" => match value.as_i64() {
                Some(n) => Box::pin(write::set_light(ctx, *id, key, n)).await,
                None => Err(AreaError::bad_request("This setting is a whole number.")),
            },
            "room" => Box::pin(write::set_room(ctx, *id, key, value)).await,
            "setup" => Box::pin(crate::setup::set(ctx, *id, key, value)).await,
            _ => return Err(AreaError::bad_request("what is one of: property, light, room, setup.")),
        };
        let name = items.by_id(*id).map(|n| n.name.clone()).unwrap_or_default();
        match r {
            Ok(v) => {
                // What it had already is not a change, and there is nothing to take back.
                let same = v["unchanged"] == true || (!v["before"].is_null() && v["before"] == v["value"]);
                if !same {
                    undo.extend(v["undo"].as_array().into_iter().flatten().cloned());
                }
                done.push(json!({ "id": id, "name": name, "before": v["before"], "unchanged": same }));
            }
            Err(e) => failed.push(json!({ "id": id, "name": name, "missing": lacks(&e.message), "why": e.message })),
        }
    }
    if done.is_empty() {
        let why = failed.first().and_then(|f| f["why"].as_str()).unwrap_or("Nothing was changed.").to_string();
        return Err(AreaError::conflict(why).with_detail(json!({ "failed": failed })));
    }
    undo.reverse();
    Ok(json!({ "what": what, "key": key, "value": value, "done": done, "failed": failed, "undo": undo }))
}

/// `apply_settings`: several settings for several items, as one change with one way back.
pub async fn apply_settings(ctx: &Ctx, ids: &[i64], settings: &[Value]) -> AreaResult {
    if ids.is_empty() || settings.is_empty() {
        return Err(AreaError::bad_request("Say which items (ids) and which settings."));
    }
    let (mut undo, mut failed, mut changed, mut same) = (Vec::new(), Vec::new(), HashSet::new(), 0);
    let mut why = None;
    for s in settings {
        let (Some(what), Some(key)) = (s["what"].as_str(), s["key"].as_str()) else { return Err(AreaError::bad_request("Every setting needs what, key and value.")) };
        let label = s["label"].as_str().unwrap_or(key);
        match Box::pin(set_many(ctx, ids, what, key, &s["value"])).await {
            Ok(v) => {
                // Each way back was worked out just before its own change: the last one is run first.
                undo.splice(0..0, v["undo"].as_array().cloned().unwrap_or_default());
                for d in v["done"].as_array().into_iter().flatten() {
                    match d["unchanged"] == true {
                        true => same += 1,
                        false => drop(changed.insert(d["id"].as_i64().unwrap_or(0))),
                    }
                }
                failed.extend(v["failed"].as_array().into_iter().flatten().map(|f| json!({ "id": f["id"], "name": f["name"], "setting": label, "missing": f["missing"], "why": f["why"] })));
            }
            Err(e) => {
                let all = e.detail.as_ref().and_then(|d| d["failed"].as_array().cloned()).unwrap_or_default();
                failed.extend(all.iter().map(|f| json!({ "id": f["id"], "name": f["name"], "setting": label, "missing": f["missing"], "why": f["why"] })));
                if all.is_empty() {
                    failed.push(json!({ "id": Value::Null, "name": "", "setting": label, "why": e.message }));
                }
                why.get_or_insert(e.message);
            }
        }
    }
    if changed.is_empty() && same == 0 {
        let why = if failed.iter().all(|f| f["missing"] == true) { "None of them has any of these settings.".into() } else { why.unwrap_or_default() };
        return Err(AreaError::conflict(format!("Nothing was changed. {why}").trim_end().to_string()).with_detail(json!({ "failed": failed, "undo": undo })));
    }
    Ok(json!({ "ids": ids, "settings": settings.len(), "changed": changed.len(), "failed": failed, "undo": undo }))
}

/// `same_kind`: the other items one item's settings can be applied to: rooms for a room, devices
/// with the same driver file for a device, lights for a light.
pub async fn same_kind(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let defs = Defs::new(&items);
    let me = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    let file = model::driver_file(&items, me).unwrap_or_default().to_lowercase();
    let kind = model::proxy_kind(&items, &defs, me);
    let rows: Vec<Value> = items
        .all()
        .into_iter()
        .filter(|n| n.id != me.id && n.item_type == me.item_type)
        .filter_map(|n| {
            let room = items.path(n.id).iter().rev().find(|p| p.item_type == t::ROOM && p.id != n.id).map(|p| p.name.clone());
            let k = model::proxy_kind(&items, &defs, n);
            let same_driver = n.item_type == t::ROOM || model::driver_file(&items, n).unwrap_or_default().to_lowercase() == file;
            // Parts of one device that are not its row (a second tuner) are left out.
            let row = n.item_type == t::ROOM || model::shown(model::resolve(&items, n).device).id == n.id;
            (row && (same_driver || !kind.is_empty() && k == kind)).then(|| json!({ "id": n.id, "name": n.name, "room": room, "same_driver": same_driver }))
        })
        .collect();
    Ok(json!({ "id": me.id, "kind": kind, "items": rows }))
}

#[derive(Default)]
struct Copied {
    top: Option<i64>,
    ids: Vec<i64>,
    /// Properties a copy cannot carry (passwords) or that the new device refused.
    notes: Vec<String>,
    /// Each item that was copied, with its copy.
    pairs: Vec<(i64, i64)>,
    /// Settings of the copies that hold other items.
    holds: Vec<Hold>,
    /// Load groups among the copies: item, name, and what the original works.
    groups: Vec<(i64, String, (Vec<i64>, Option<i64>))>,
}

/// A setting that names other items: device, name of the setting, value, whether it is a variable.
pub(crate) type Hold = (i64, String, String, bool);

/// Give a device what is set in the driver of another one with the same driver. `look`: only say what.
pub(crate) async fn take_properties(ctx: &Ctx, items: &Items, from: i64, to: i64, look: bool, out: &mut Taken) -> AreaResult<Vec<Hold>> {
    let want = set_in_driver(ctx, items, from).await?;
    give_properties(ctx, want, to, look, out).await
}

/// What is set in the driver of a device, as its Properties page lists it.
pub(crate) async fn set_in_driver(ctx: &Ctx, items: &Items, from: i64) -> AreaResult<Vec<Value>> {
    let defs = Defs::new(items);
    let old = get_item(ctx, from).await?;
    let dd = old.child("devicedata").filter(|d| d.child("config").is_some()).or_else(|| items.by_id(from).and_then(|n| defs.of(n)));
    Ok(detail::properties(items, dd, model::state_of(&old).as_ref(), detail::said(ctx, from, dd).await.as_ref()))
}

/// Give a device what was set in the driver of another one (`set_in_driver`), which need not be there any more.
pub(crate) async fn give_properties(ctx: &Ctx, want: Vec<Value>, to: i64, look: bool, out: &mut Taken) -> AreaResult<Vec<Hold>> {
    let mut holds = Vec::new();
    let new = get_item(ctx, to).await?;
    let have = model::property_values(model::state_of(&new).as_ref());
    for p in want {
        let key = p["name"].as_str().unwrap_or("").to_string();
        if p["readonly"] == true || p["type"] == "LABEL" || p["stored"] != true {
            continue;
        }
        if p["password"] == true {
            if p["has_value"] == true {
                out.left.push(format!("\"{key}\" is a password, enter it again"));
            }
            continue;
        }
        let value = p["value"].as_str().unwrap_or("").to_string();
        if matches!(p["type"].as_str(), Some("DEVICE_SELECTOR" | "VARIABLE_SELECTOR")) && !value.is_empty() {
            holds.push((to, key.clone(), value.clone(), p["type"] == "VARIABLE_SELECTOR"));
        }
        if have.get(&key).map(String::as_str).unwrap_or(p["default"].as_str().unwrap_or("")) == value {
            continue;
        }
        match look {
            true => out.set.push(key),
            false => out.note(&key, write::set_property(ctx, to, &key, &value).await),
        }
    }
    Ok(holds)
}

/// Copy one device or one room (with what is in it) below `parent`.
async fn copy_one(ctx: &Ctx, items: &Items, node: &ItemNode, parent: i64, name: Option<&str>, out: &mut Copied) -> AreaResult<()> {
    let shown = model::shown(node);
    let name = name.unwrap_or(&shown.name).to_string();
    if matches!(node.item_type, t::DRIVER | t::PROXY) {
        let file = model::driver_file(items, node).ok_or_else(|| AreaError::unsupported(format!("\"{name}\" has no driver file to copy.")))?;
        let v = Box::pin(write::add_device(ctx, &Args::new(json!({ "parent": parent, "driver": file, "name": name })), false)).await?;
        let new = v["deviceId"].as_i64().unwrap_or(0);
        out.top = out.top.or(v["id"].as_i64());
        out.ids.push(v["id"].as_i64().unwrap_or(0));
        let mut taken = Taken::default();
        out.holds.extend(Box::pin(take_properties(ctx, items, node.id, new, false, &mut taken)).await?);
        out.notes.extend(taken.left.into_iter().map(|l| format!("{name}: {l}")));
        // Every part has pages of its own: a keypad dimmer is a light and a keypad. Read after the device was added, see `write::told`.
        let fresh = crate::items(ctx).await?;
        let parts = |items: &Items, id: i64| items.by_id(id).map(|n| model::resolve(items, n).proxies.iter().map(|p| (p.id, p.name.clone())).collect::<Vec<_>>()).unwrap_or_default();
        let (old, made) = (parts(items, node.id), parts(&fresh, new));
        let mut pairs: Vec<(i64, i64)> = old.iter().zip(&made).map(|(a, b)| (a.0, b.0)).collect();
        out.pairs.push((node.id, new));
        out.pairs.extend(&pairs);
        if pairs.is_empty() {
            pairs.push((node.id, new));
        }
        for (a, b) in pairs {
            // The lights of a load group are found once all copies are made.
            if items.by_id(a).is_some_and(|n| n.driver_file.as_deref() == Some("light_v2.c4i")) {
                if let Some(g) = Box::pin(crate::lists::group_of(ctx, a)).await? {
                    out.groups.push((b, name.clone(), g));
                }
            }
            let mut taken = Taken::default();
            if let Err(e) = Box::pin(crate::setup::carry(ctx, a, b, Take { look: false, buttons: true, own: false }, &mut taken)).await {
                taken.left.push(format!("not all of its settings were taken over ({}).", e.message));
            }
            out.notes.extend(taken.left.into_iter().map(|l| format!("{name}: {l}")));
        }
        // The first part has the name that was asked for. The others keep theirs, and one that was
        // called after its device ("Hall Panel (voiceinput)") is called after the copy.
        for (a, b) in old.iter().zip(&made).skip(1) {
            let want = a.1.strip_prefix(shown.name.as_str()).filter(|_| !shown.name.is_empty()).map_or_else(|| a.1.clone(), |rest| format!("{name}{rest}"));
            if want == b.1 {
                continue;
            }
            if let Err(e) = write::rename(ctx, b.0, &want).await {
                out.notes.push(format!("{name}: \"{want}\" kept the name \"{}\" ({}).", b.1, e.message));
            }
        }
        return Ok(());
    }
    let kind = model::kind(node);
    let image = node.small_image.as_deref().unwrap_or("").rsplit(['\\', '/']).next().unwrap_or("").to_string();
    let template = crate::catalog::TEMPLATES.iter().find(|x| x.kind == kind && x.image == image).map(|x| x.name);
    let v = write::add_location(ctx, &Args::new(json!({ "kind": kind, "parent": parent, "name": name, "template": template })), false).await?;
    let new = v["id"].as_i64().unwrap_or(0);
    out.top = out.top.or(Some(new));
    out.ids.push(new);
    out.pairs.push((node.id, new));
    if node.item_type == t::ROOM {
        let (old, now) = (detail::room_values(model::state_of(&get_item(ctx, node.id).await?).as_ref()), detail::room_values(model::state_of(&get_item(ctx, new).await?).as_ref()));
        for (key, want) in old.as_object().into_iter().flatten().filter(|(k, v)| !v.is_null() && now[k.as_str()] != **v) {
            if let Err(e) = write::set_room(ctx, new, key, want).await {
                out.notes.push(format!("{name}: \"{key}\" was not taken over ({}).", e.message));
            }
        }
    }
    for c in &node.children {
        if c.item_type != t::AGENT {
            // One device that cannot be made again does not stop the rest.
            if let Err(e) = Box::pin(copy_one(ctx, items, c, new, None, out)).await {
                out.notes.push(format!("{}: {}", model::shown(c).name, e.message));
            }
        }
    }
    Ok(())
}

/// `copy`: make devices or locations again under another parent, with their driver properties and
/// what is set on their pages (a keypad its buttons, a light its presets). Connections, network
/// addresses, passwords and programming belong to the original and are not copied.
pub async fn copy(ctx: &Ctx, ids: &[i64], parent: i64, name: Option<&str>) -> AreaResult {
    let items = crate::items(ctx).await?;
    let tops = outermost(&items, ids)?;
    let mut all = Vec::new();
    let mut notes = Vec::new();
    for n in &tops {
        let (want, words) = write::parent_type_for(n.item_type).ok_or_else(|| AreaError::bad_request("This item cannot be copied."))?;
        let asked = items.by_id(parent).ok_or_else(|| not_found(parent))?;
        if write::place_for(&items, n, asked, want).is_none() {
            return Err(AreaError::bad_request(format!("\"{}\" can only be copied to {words}, and \"{}\" is not one. Nothing was copied.", model::shown(n).name, model::shown(asked).name)));
        }
    }
    let (mut pairs, mut holds, mut groups) = (HashMap::new(), Vec::new(), Vec::new());
    for n in &tops {
        let mut out = Copied::default();
        let r = Box::pin(copy_one(ctx, &items, n, parent, name.filter(|_| tops.len() == 1), &mut out)).await;
        all.extend(out.top);
        pairs.extend(out.pairs);
        holds.extend(out.holds);
        groups.extend(out.groups);
        notes.extend(out.notes);
        if let Err(e) = r {
            if all.is_empty() {
                return Err(e);
            }
            notes.push(format!("{}: {}", model::shown(n).name, e.message));
        }
    }
    // A driver that works with a light of its own room works, in a copy of that room, with the copy
    // of that light.
    for (id, key, value, variable) in holds {
        let twin = |v: &str| v.trim().parse().ok().and_then(|v: i64| pairs.get(&v)).map_or_else(|| v.to_string(), |new: &i64| new.to_string());
        let want = match value.split_once(',').filter(|_| variable) {
            // "device,variable": the second number is not an item.
            Some((device, var)) => format!("{},{var}", twin(device)),
            None => value.split(',').map(twin).collect::<Vec<_>>().join(","),
        };
        if want == value {
            continue;
        }
        if let Err(e) = write::set_property(ctx, id, &key, &want).await {
            notes.push(format!("\"{key}\" still names what the original works with ({}).", e.message));
        }
    }
    // A load group works, in a copy of its room, with the copies of its lights. It never takes the
    // lights of the original: two groups would work the same ones.
    for (id, name, (lights, certain)) in groups {
        let twins: Vec<i64> = lights.iter().filter_map(|l| pairs.get(l).copied()).collect();
        let r = async {
            if !twins.is_empty() {
                crate::items_fresh(ctx).await?;
                crate::lists::set_group(ctx, id, &twins).await?;
                if let Some(c) = certain.and_then(|c| pairs.get(&c)) {
                    crate::setup::set(ctx, id, "group.SPECIFIC_LOAD", &json!(c.to_string())).await?;
                }
            }
            Ok::<(), AreaError>(())
        };
        if let Err(e) = Box::pin(r).await {
            notes.push(format!("{name}: its lights were not set ({}).", e.message));
        } else if twins.len() < lights.len() {
            notes.push(match twins.len() {
                0 => format!("{name}: it works no lights yet, choose them on its page."),
                n => format!("{name}: it works the {n} lights that were copied with it, the original works {}.", lights.len()),
            });
        }
    }
    ctx.emit(KEY, "changed", json!({ "what": "copied", "id": all.first() }));
    let fresh = crate::items_fresh(ctx).await?;
    // Report the copies' own names, not the originals' — the copy may be renamed or numbered.
    let names: Vec<String> = all.iter().filter_map(|id| fresh.by_id(*id).map(|n| model::shown(n).name.clone())).collect();
    let undo = Box::pin(made(ctx, &items, &fresh, &all)).await;
    Ok(json!({ "id": all.first(), "ids": all, "names": names, "notes": notes, "undo": undo }))
}

/// `move` for several rows: into one parent, before one of its children or at the end, keeping
/// their order.
pub async fn move_many(ctx: &Ctx, ids: &[i64], args: &Args) -> AreaResult {
    let mut moved = Vec::new();
    for id in ids {
        let mut one = args.raw().clone();
        if let Some(o) = one.as_object_mut() {
            o.remove("ids");
            o.insert("id".into(), json!(id));
        }
        match write::move_item(ctx, &Args::new(one)).await {
            Ok(v) => moved.push(v),
            Err(e) if moved.is_empty() => return Err(e),
            Err(e) => {
                let undo: Vec<Value> = moved.iter().rev().flat_map(|m| m["undo"].as_array().cloned().unwrap_or_default()).collect();
                return Err(AreaError { message: format!("{} of {} were moved. {}", moved.len(), ids.len(), e.message), ..e }.with_detail(json!({ "undo": undo })));
            }
        }
    }
    // Each way back was worked out just before its own move, so they are run last one first.
    let undo: Vec<Value> = moved.iter().rev().flat_map(|m| m["undo"].as_array().cloned().unwrap_or_default()).collect();
    Ok(json!({ "ids": ids, "parent": moved[0]["parent"], "moved": moved, "undo": undo }))
}

#[cfg(test)]
mod tests {
    /// Only a known shared room band is recognised, and its connector class is read from the file —
    /// from BOTH the plain driver file `item_tree` gives (`rf_uhf_vhf.c4i`, what the sweep sees) and the
    /// long `device_data_ref` the flat list gives. An ordinary room device that shares the
    /// roomdevice.c4i- prefix (a motion or contact sensor) and a satellite/subscription RF source are
    /// NOT bands — matching them could delete a real device.
    #[test]
    fn room_band_class_is_the_bands_only() {
        use super::room_band_class;
        // The plain driver file (config_data_file / ItemNode.driver_file) — the field the sweep reads.
        assert_eq!(room_band_class("rf_uhf_vhf.c4i").as_deref(), Some("RF_UHF_VHF"));
        assert_eq!(room_band_class("rf_cable.c4i").as_deref(), Some("RF_CABLE"));
        assert_eq!(room_band_class("RF_FM.C4I").as_deref(), Some("RF_FM"), "case does not matter");
        // The long device_data_ref form, too.
        assert_eq!(room_band_class("roomdevice.c4i-rf_uhf_vhf.c4i-5").as_deref(), Some("RF_UHF_VHF"));
        assert_eq!(room_band_class("roomdevice.c4i-rf_cable.c4i-3").as_deref(), Some("RF_CABLE"));
        // The room's own driver is not a band.
        assert_eq!(room_band_class("roomdevice.c4i"), None);
        // Ordinary room devices are not bands, in either form.
        assert_eq!(room_band_class("contactsingle_motionsensor_c4.c4i"), None);
        assert_eq!(room_band_class("roomdevice.c4i-contactsingle_contactswitch_c4.c4i-7"), None);
        // Satellite/subscription RF sources are devices a person adds, not auto-made bands.
        assert_eq!(room_band_class("rf_dish.c4i"), None);
        assert_eq!(room_band_class("roomdevice.c4i-rf_directv.c4i-1"), None);
        // Not a room device at all.
        assert_eq!(room_band_class("tv_ir_samsung_tx-p1430.c4i"), None);
        assert_eq!(room_band_class("light_v2.c4i"), None);
    }

    /// Through the REAL parser: `item_tree` fills `driver_file` from `config_data_file` (the plain band
    /// file) and `driver_ref` from `device_data_ref` (the long form). This is the path rc1–rc3 got wrong
    /// — the hand-typed unit test passed while the live sweep never saw a band. `node_band_class` must
    /// find the band from the item as the controller actually serialises it, and must not fire on the
    /// room itself or on a sensor that merely shares the roomdevice.c4i- prefix in its device_data_ref.
    #[test]
    fn node_band_class_from_real_item_tree() {
        use super::node_band_class;
        use c4_ctx::c4_core::{decode::item_tree, Element};
        // A room (roomdevice.c4i) holding a TV, the UHF/VHF band, and a motion sensor — shapes as the
        // EA-1 serialises them: config_data_file is the plain file, device_data_ref the long one.
        let xml = "<c4soap name=\"GetItems\" result=\"1\"><systemitems><item><id>1</id><name>Project</name><type>1</type><itemdata><uuid>x</uuid></itemdata>\
            <subitems><item><id>10</id><name>Room</name><type>8</type>\
            <itemdata><config_data_file>roomdevice.c4i</config_data_file></itemdata><device_data_ref>roomdevice.c4i</device_data_ref><subitems>\
            <item><id>11</id><name>TV</name><type>7</type><itemdata><config_data_file>tv_ir_samsung_tx-p1430.c4i</config_data_file></itemdata><device_data_ref>tv_ir_samsung_tx-p1430.c4i</device_data_ref></item>\
            <item><id>12</id><name>UHF/VHF</name><type>6</type><itemdata><config_data_file>rf_uhf_vhf.c4i</config_data_file></itemdata><device_data_ref>roomdevice.c4i-rf_uhf_vhf.c4i-5</device_data_ref></item>\
            <item><id>13</id><name>Motion</name><type>6</type><itemdata><config_data_file>contactsingle_motionsensor_c4.c4i</config_data_file></itemdata><device_data_ref>roomdevice.c4i-contactsingle_motionsensor_c4.c4i-2</device_data_ref></item>\
            </subitems></item></subitems></item></systemitems></c4soap>";
        let tree = item_tree(&Element::parse(xml).unwrap());
        let by_id = |id: i64| tree[0].walk().into_iter().find(|n| n.id == id).unwrap().clone();
        assert_eq!(node_band_class(&by_id(12)).as_deref(), Some("RF_UHF_VHF"), "the band is found from its real item");
        assert_eq!(node_band_class(&by_id(10)), None, "the room itself is not a band");
        assert_eq!(node_band_class(&by_id(11)), None, "a TV is not a band");
        assert_eq!(node_band_class(&by_id(13)), None, "a sensor sharing the roomdevice.c4i- prefix is not a band");
    }

    /// The undo sweep decides to take a band only in the right cases, on the real binding shapes Vitrea
    /// Max read off the EA-1: a band carries its own input of its class (not a consumer); a shared band
    /// may be wired only to the device being removed (then free to go); and a device older than the
    /// band — the owner's EA-1 has Sony TVs with free, unwired antenna inputs — must not keep it alive.
    #[test]
    fn band_goes_on_the_real_shapes() {
        use super::{band_goes, decode};
        use std::collections::HashSet;
        fn bind(device_id: i64, provider: bool, is_bound: bool, classes: &[&str], bound_to: &[i64]) -> decode::Binding {
            decode::Binding {
                device_id, provider, is_bound,
                classes: classes.iter().map(|c| decode::BindingClass { class: c.to_string(), ..Default::default() }).collect(),
                bound: bound_to.iter().map(|d| decode::BoundEnd { device_id: *d, ..Default::default() }).collect(),
                ..Default::default()
            }
        }
        let none: HashSet<i64> = HashSet::new();

        // Case 1: band 573 (UHF/VHF) has its own RF_UHF_VHF input (1000) and output (2000), both unbound;
        // TV 570 (being removed) has the RF_UHF_VHF input. The band's own input must not keep it.
        let c1 = [bind(573, false, false, &["RF_UHF_VHF"], &[]), bind(573, true, false, &["RF_UHF_VHF"], &[]), bind(570, false, false, &["RF_CABLE", "RF_UHF_VHF"], &[])];
        let inside: HashSet<i64> = [570].into();
        assert!(band_goes(573, "RF_UHF_VHF", &inside, &c1, |d| d == 573, &none, &none), "the band's own input must not block its own removal");

        // Case 3: Cable TV 572 is wired only to TV2 580, which is being removed → it becomes free.
        let c3 = [bind(572, true, true, &["RF_CABLE"], &[580]), bind(580, false, true, &["RF_CABLE"], &[572])];
        let inside: HashSet<i64> = [580].into();
        assert!(band_goes(572, "RF_CABLE", &inside, &c3, |d| d == 572, &none, &none), "a band wired only to the removed device is free");

        // Keep: the band is still wired to a device that stays.
        let inside: HashSet<i64> = [999].into();
        assert!(!band_goes(572, "RF_CABLE", &inside, &c3, |d| d == 572, &none, &none), "a band wired to a device that stays is kept");

        // The EA-1 case rc2 missed: the device that stays (581) is OLDER than the band (in band_before),
        // like the owner's Sony TVs with a free antenna input — it lived without the band, so the band goes.
        let c4 = [bind(573, false, false, &["RF_UHF_VHF"], &[]), bind(570, false, false, &["RF_UHF_VHF"], &[]), bind(581, false, false, &["RF_UHF_VHF"], &[])];
        let before: HashSet<i64> = [581].into();
        let inside: HashSet<i64> = [570].into();
        assert!(band_goes(573, "RF_UHF_VHF", &inside, &c4, |d| d == 573, &none, &before), "an older unwired consumer does not keep the band");

        // The same older device, this time WIRED to the band → the band stays whatever its age.
        let c5 = [bind(573, true, true, &["RF_UHF_VHF"], &[581]), bind(570, false, false, &["RF_UHF_VHF"], &[]), bind(581, false, true, &["RF_UHF_VHF"], &[573])];
        assert!(!band_goes(573, "RF_UHF_VHF", &inside, &c5, |d| d == 573, &none, &before), "an older device wired to the band keeps it");

        // A NEWER device that stays (not in band_before) still keeps the band, e.g. another room's TV.
        assert!(!band_goes(573, "RF_UHF_VHF", &inside, &c4, |d| d == 573, &none, &none), "a newer unwired consumer keeps the band");

        // Keep: the band has programming of its own.
        let programmed: HashSet<i64> = [573].into();
        assert!(!band_goes(573, "RF_UHF_VHF", &[570].into(), &c1, |d| d == 573, &programmed, &none), "a programmed band is kept");
    }

    /// The refusal for a light that has no single on-brightness is plain and falls on the right side of
    /// the Apply To split (round 5: it used to leak a raw key and the op name "set_setup").
    #[test]
    fn an_on_brightness_a_light_lacks_is_grouped_right_and_plain() {
        // A switch simply does not have it: Apply To lists it among the settings a device lacks.
        assert!(super::lacks(crate::write::no_on_level(false)));
        // A dimmer whose on level is a mode is a real refusal, shown with its own line, not as "missing".
        assert!(!super::lacks(crate::write::no_on_level(true)));
        for m in [crate::write::no_on_level(true), crate::write::no_on_level(false)] {
            assert!(!m.contains("set_setup") && !m.contains("preset_id") && !m.contains("light.light"), "{m}");
        }
    }
}
