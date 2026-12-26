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
    undone: bool,
}
static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());

/// What was removed and made again has another number, while the history (and an AI) still names the
/// first one. This leads from the old number to the one that stands for it now, for each system.
static NOW: Mutex<Vec<(String, HashMap<i64, i64>)>> = Mutex::new(Vec::new());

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
    let sys = system(ctx);
    let mut list = NOW.lock().unwrap();
    match list.iter_mut().find(|n| n.0 == sys) {
        Some((_, map)) => map.extend(ids.iter().map(|(a, b)| (*a, *b))),
        None => list.push((sys.clone(), ids.clone())),
    }
    drop(list);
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
    ctx.status()["director"]["uuid"].as_str().unwrap_or("").to_string()
}

/// Remember what adding made: `items` is the project now, `before` the one it was added to. The
/// answer is the way back (`undo`).
pub(crate) async fn made(ctx: &Ctx, before: &Items, items: &Items, tops: &[i64]) -> Value {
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
    let again = MADE.lock().unwrap().iter().rev().find(|m| m.undone && m.system == sys && m.place == place && m.all.len() == all.len()).map(|m| m.all.clone());
    if let Some(old) = again.filter(|old| *old != all) {
        renumber(ctx, &old.into_iter().zip(all.iter().copied()).collect());
    }
    let mut list = MADE.lock().unwrap();
    if list.len() >= 500 {
        list.remove(0);
    }
    list.push(Made { system: system(ctx), place, tops: tops.to_vec(), all: all.clone(), with: with.into_iter().collect(), links, undone: false });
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
}

/// What the undo of an add removes now: the items it names or, after it was undone and done again,
/// the ones made then. No rows when they are gone already.
fn still_there(ctx: &Ctx, items: &Items, tops: &[i64], added: &[i64]) -> Undoes {
    let there = |ids: &[i64]| ids.iter().copied().filter(|id| items.by_id(*id).is_some()).collect::<Vec<_>>();
    let take = |m: &Made| Undoes { rows: there(&m.tops), all: m.all.clone(), with: there(&m.with), links: m.links.clone() };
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
    }
    let ids = &known.rows[..];
    let outer = outermost(&items, ids)?;
    let mut tops: Vec<(i64, String, usize)> = outer.iter().map(|n| (n.id, model::shown(n).name.clone(), n.walk().len())).collect();
    let gone = if undoable && added.is_none() { Some(Box::pin(crate::gone::keep(ctx, &items, &outer)).await) } else { None };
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
    let fresh = crate::items_fresh(ctx).await?;
    let left: Vec<&str> = tops.iter().filter(|(id, _, _)| fresh.by_id(*id).is_some()).map(|(_, n, _)| n.as_str()).collect();
    if let Some(e) = fault {
        return Err(AreaError { message: format!("{} Still in the project: {}.", e.message, left.join(", ")), ..e });
    }
    if !left.is_empty() {
        return Err(AreaError::not_confirmed(format!("The controller accepted the removal but these are still in the project: {}.", left.join(", "))));
    }
    if let Some(added) = &added {
        let sys = system(ctx);
        MADE.lock().unwrap().iter_mut().filter(|m| m.system == sys && m.all == *added).for_each(|m| m.undone = true);
    }
    // The way back: everything is made again, with what hung on it.
    let (undo, not_back) = match gone {
        Some(g) => {
            let lost = crate::gone::lost(&g);
            (crate::gone::kept(g), lost)
        }
        None => (json!([]), Vec::new()),
    };
    Ok(json!({
        "id": ids[0], "item": tops[0].0, "name": tops[0].1,
        "names": tops.iter().map(|t| t.1.clone()).collect::<Vec<_>>(),
        "removed": tops.iter().map(|t| t.2).sum::<usize>(),
        "copy": copy,
        "undo": undo, "not_back": not_back,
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
        // Every part has pages of its own: a keypad dimmer is a light and a keypad.
        let fresh = crate::items_fresh(ctx).await?;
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
    let mut names = Vec::new();
    for n in &tops {
        let (want, words) = write::parent_type_for(n.item_type).ok_or_else(|| AreaError::bad_request("This item cannot be copied."))?;
        if !items.path(parent).iter().any(|p| p.item_type == want) {
            return Err(AreaError::bad_request(format!("\"{}\" can only be copied to {words}.", model::shown(n).name)));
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
        names.push(model::shown(n).name.clone());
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
            Err(e) => return Err(AreaError { message: format!("{} of {} were moved. {}", moved.len(), ids.len(), e.message), ..e }),
        }
    }
    // Each way back was worked out just before its own move, so they are run last one first.
    let undo: Vec<Value> = moved.iter().rev().flat_map(|m| m["undo"].as_array().cloned().unwrap_or_default()).collect();
    Ok(json!({ "ids": ids, "parent": moved[0]["parent"], "moved": moved, "undo": undo }))
}

#[cfg(test)]
mod tests {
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
