//! Control and audio/video connections: the reads.
//!
//! Director calls used (all read-only, all checked live by the Python engine):
//! `GetBindings` (the whole project in one reply), `GetBindingsByDevice`,
//! `GetBindingsByClass`, `GetBindingsByType`, `GetBindingsByDeviceAndType`.
//! The by-class and by-type reads answer one side only: consumers unless `isprovider` is
//! true.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

use crate::model::{self, kind, type_label, Point};
use crate::load;
use crate::names::{display_tree, Count, Names};
use crate::CACHE;

/// How long a project-wide read is reused. Binding events drop it at once.
const TTL: Duration = Duration::from_secs(20);

/// Every connection point of the project (`GetBindings`), shared between ops.
pub async fn project_points(ctx: &Ctx) -> AreaResult<Arc<Vec<Point>>> {
    ctx.cached(&format!("{CACHE}all"), TTL, || async {
        let reply = ctx.director().await?.get_bindings().await?.check()?;
        Ok(model::points(&reply.root, None))
    })
    .await
}

/// The connection points of one item, read now (`GetBindingsByDevice`).
pub async fn device_points(ctx: &Ctx, id: i64) -> AreaResult<Vec<Point>> {
    let reply = ctx.director().await?.get_bindings_by_device(id).await?.check()?;
    Ok(model::points(&reply.root, Some(id)))
}

fn end_json(e: &model::End, names: &Names) -> Value {
    let room = names.room(e.device_id);
    let device = names.name(e.device_id);
    json!({
        "device_id": e.device_id,
        "node_id": names.node_id(e.device_id),
        "device_name": device,
        "device_kind": names.kind(e.device_id),
        "room_id": room.map(|r| r.id),
        "room": room.map(|r| r.name.clone()),
        "binding_id": e.binding_id,
        "name": e.name,
        "classes": e.classes,
        "label": format!("{device}->{}", e.name),
    })
}

/// The driver-item points that the device's first proxy repeats under the same id and name
/// (the controller's "Digital Audio" is on both). Composer lists such a point once.
pub fn mirrors(points: &[Point], names: &Names) -> HashSet<(i64, i64)> {
    let have: HashSet<(i64, i64, &str)> = points
        .iter()
        .map(|p| (p.device_id, p.binding_id, p.name.as_str()))
        .collect();
    points
        .iter()
        .filter(|p| {
            let group = names.group(p.device_id);
            // group = [driver, first proxy]; only the driver's copy is the mirror.
            group.len() == 2
                && group[0] == p.device_id
                && have.contains(&(group[1], p.binding_id, p.name.as_str()))
        })
        .map(|p| (p.device_id, p.binding_id))
        .collect()
}

/// What is connected at the other points of the same physical port: that goes when this one is
/// connected.
fn in_use_to<'a>(p: &Point, all: impl IntoIterator<Item = &'a Point>, names: &Names) -> Vec<String> {
    all.into_iter()
        .filter(|s| s.is_bound && p.shares_port_with(s))
        .flat_map(|s| s.bound.iter().map(|e| format!("{}->{}", names.name(e.device_id), e.name)).collect::<Vec<_>>())
        .collect()
}

/// One connection point as the UI shows it. `siblings` are the other points of the same
/// device, used for the "in use by" note of a shared port.
pub fn point_json(p: &Point, names: &Names, siblings: &[Point]) -> Value {
    let room = names.room(p.device_id);
    let in_use_by: Vec<&str> = siblings
        .iter()
        .filter(|s| s.is_bound && p.shares_port_with(s))
        .map(|s| s.name.as_str())
        .collect();
    json!({
        "key": format!("{}:{}", p.device_id, p.binding_id),
        "device_id": p.device_id,
        "node_id": names.node_id(p.device_id),
        "device_name": names.name(p.device_id),
        "device_kind": names.kind(p.device_id),
        "driver": names.kind_file(p.device_id),
        "room_id": room.map(|r| r.id),
        "room": room.map(|r| r.name.clone()),
        "binding_id": p.binding_id,
        "name": p.name,
        "type": p.btype,
        "type_label": type_label(p.btype),
        "provider": p.provider,
        "direction": p.direction(),
        "classes": p.classes.iter().map(|c| json!({ "class": c.class, "rank": c.rank, "autobind": c.autobind })).collect::<Vec<_>>(),
        "class_label": p.class_label(),
        "is_bound": p.is_bound,
        "bound": p.bound.iter().map(|e| end_json(e, names)).collect::<Vec<_>>(),
        "in_use_by": in_use_by,
        "in_use_to": in_use_to(p, siblings, names),
        "internal": p.btype == kind::PROXY,
        "mirror": false,
        "exclude": p.exclude,
        "flags": p.flags,
        "info": p.info,
        "load": load::json_of(p),
    })
}

/// The points as JSON; driver links and repeated points are marked `internal`.
fn points_json(points: &[Point], names: &Names) -> Vec<Value> {
    let mirror = mirrors(points, names);
    points
        .iter()
        .map(|p| {
            let mut v = point_json(p, names, points);
            if mirror.contains(&(p.device_id, p.binding_id)) {
                v["internal"] = json!(true);
                v["mirror"] = json!(true);
            }
            v
        })
        .collect()
}

/// True for what Composer lists: not a driver link, not a repeated point.
fn listed(p: &Point, mirror: &HashSet<(i64, i64)>) -> bool {
    p.btype != kind::PROXY && !mirror.contains(&(p.device_id, p.binding_id))
}

fn no_item(id: i64) -> AreaError {
    AreaError::not_found(format!("There is no item {id} in the project."))
}

// ---------------------------------------------------------------------------- tree

fn counts(points: &[Point], mirror: &HashSet<(i64, i64)>) -> HashMap<i64, Count> {
    let mut out: HashMap<i64, Count> = HashMap::new();
    for p in points.iter().filter(|p| listed(p, mirror)) {
        let c = out.entry(p.device_id).or_default();
        c.points += 1;
        if p.is_bound {
            c.bound += 1;
        }
    }
    out
}

/// `tree`: the project tree with, on every item, how many connection points it has and how
/// many are connected.
pub async fn tree(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let points = project_points(ctx).await?;
    let names = Names::new(&items);
    let mirror = mirrors(&points, &names);
    let counts = counts(&points, &mirror);
    let visible = points.iter().filter(|p| listed(p, &mirror));
    let total = visible.clone().count();
    let bound = visible.filter(|p| p.is_bound).count();
    Ok(json!({
        "tree": display_tree(&items.tree, &counts),
        "rooms": items.rooms().iter().map(|r| json!({ "id": r.id, "name": r.name })).collect::<Vec<_>>(),
        "totals": { "items": items.len(), "points": total, "bound": bound },
    }))
}

// ---------------------------------------------------------------------------- one item

/// `bindings`: the connection points of one item and what each is connected to. With
/// `parts` (the default) a device is its driver item and its first proxy together, as
/// Composer lists it; asked by either id the answer is the same.
pub async fn bindings(ctx: &Ctx, id: i64, parts: bool) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    if names.get(id).is_none() {
        return Err(no_item(id));
    }
    // Composer's order: the proxy's points (audio, video, room) first, then the driver's
    // (serial, IR, ...).
    let mut ids = if parts { names.group(id) } else { vec![id] };
    ids.reverse();
    let mut all: Vec<Point> = Vec::new();
    for part in &ids {
        all.extend(device_points(ctx, *part).await?);
    }
    let mirror = mirrors(&all, &names);
    let shown = all.iter().filter(|p| listed(p, &mirror));
    Ok(json!({
        "item": names.describe(if parts { names.node_id(id) } else { id }),
        "parts": ids.iter().map(|i| names.describe(*i)).collect::<Vec<_>>(),
        "points": points_json(&all, &names),
        "totals": {
            "points": shown.clone().count(),
            "bound": shown.filter(|p| p.is_bound).count(),
        },
    }))
}

/// Find one point of one device, read now.
pub async fn one_point(ctx: &Ctx, device_id: i64, binding_id: i64) -> AreaResult<(Point, Vec<Point>)> {
    let all = device_points(ctx, device_id).await?;
    match all.iter().find(|p| p.binding_id == binding_id) {
        Some(p) => Ok((p.clone(), all)),
        None => Err(AreaError::not_found(format!(
            "Item {device_id} has no connection point {binding_id}."
        ))),
    }
}

// ---------------------------------------------------------------------------- candidates

/// `candidates`: every point in the project the given point may be connected to: the other
/// direction and at least one class in common.
pub async fn candidates(ctx: &Ctx, id: i64, binding_id: i64) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let (point, siblings) = one_point(ctx, id, binding_id).await?;

    // One read of the project answers this for every class at once. Compared live with
    // `GetBindingsByClass` for all classes and both sides of the lab: the same points
    // (tests/live.rs).
    let project = project_points(ctx).await?;
    let mut found: Vec<&Point> = project
        .iter()
        .filter(|c| {
            c.provider != point.provider
                && (c.device_id, c.binding_id) != (point.device_id, point.binding_id)
                && point.shared_classes(c).next().is_some()
        })
        .collect();
    // A point the driver item and its proxy both have is offered once, on the proxy.
    let mirror = mirrors(&project, &names);
    found.retain(|c| listed(c, &mirror) || c.is_bound || point.btype == kind::PROXY);

    let rows: Vec<Value> = found
        .iter()
        .map(|c| {
            let room = names.room(c.device_id);
            let shared: Vec<&str> = point.shared_classes(c).collect();
            let here = c.is_bound_to(point.device_id, point.binding_id)
                || point.is_bound_to(c.device_id, c.binding_id);
            // An input takes one output. When the input of this pair already has another
            // one, connecting means replacing it.
            let input: &Point = if c.provider { &point } else { c };
            // A channel of a panel module carries one light, so there both ends count.
            let output: &Point = if c.provider { c } else { &point };
            let held = if load::channel(output) { output.bound.as_slice() } else { &[] };
            let taken = input.bound.iter().chain(held);
            let replaces: Vec<String> = if here { Vec::new() } else { taken.map(|e| format!("{}->{}", names.name(e.device_id), e.name)).collect() };
            let busy = !replaces.is_empty();
            let refused = if here { None } else if c.shares_port_with(&point) { Some("These two share one port, so they cannot be connected to each other.".to_string()) } else { load::verdict(input, output, project.iter()) };
            json!({
                "key": format!("{}:{}", c.device_id, c.binding_id),
                "device_id": c.device_id,
                "node_id": names.node_id(c.device_id),
                "device_name": names.name(c.device_id),
                "device_kind": names.kind(c.device_id),
                "driver": names.kind_file(c.device_id),
                "room_id": room.map(|r| r.id),
                "room": room.map(|r| r.name.clone()),
                "binding_id": c.binding_id,
                "name": c.name,
                "type": c.btype,
                "type_label": type_label(c.btype),
                "provider": c.provider,
                "classes": shared,
                "offers": c.classes.iter().map(|x| x.class.as_str()).collect::<Vec<_>>(),
                "is_bound": c.is_bound,
                "bound": c.bound.iter().map(|e| end_json(e, &names)).collect::<Vec<_>>(),
                "in_use_by": project.iter().filter(|s| s.is_bound && c.shares_port_with(s)).map(|s| s.name.as_str()).collect::<Vec<_>>(),
                "in_use_to": in_use_to(c, project.iter(), &names),
                "connections": c.bound.iter().map(|e| format!("{}->{}", names.name(e.device_id), e.name)).collect::<Vec<_>>(),
                "connected_here": here,
                "busy": busy,
                "replaces": replaces,
                "load": load::json_of(c),
                "refused": refused,
            })
        })
        .collect();

    let mut rooms: BTreeMap<String, i64> = BTreeMap::new();
    for c in &found {
        if let Some(r) = names.room(c.device_id) {
            rooms.insert(r.name.clone(), r.id);
        }
    }
    let side = if point.provider { "Input" } else { "Output" };
    Ok(json!({
        "point": point_json(&point, &names, &siblings),
        "wanted_side": side,
        "title": format!("{} {side} Devices", point.class_label()),
        "candidates": rows,
        "rooms": rooms.into_iter().map(|(name, id)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------- project-wide

/// `all`: every connection point of the project in one list (one `GetBindings`).
/// Without arguments it is the whole project; `filter`, `class`, `type`, `room`, `state`,
/// `internal` and `limit` cut it down, and `matched` says how many there were before `limit`.
pub async fn all(ctx: &Ctx, args: &Args) -> AreaResult {
    let words: Vec<String> = args.str_or("filter", "")?.to_lowercase().split_whitespace().map(str::to_string).collect();
    let class = args.opt_str("class")?;
    let (btype, room, limit) = (args.opt_i64("type")?, args.opt_i64("room")?, args.opt_i64("limit")?);
    let internal = args.bool_or("internal", true)?;
    let want_bound = match args.opt_str("state")? {
        None => None,
        Some("connected") => Some(true),
        Some("open") => Some(false),
        Some(other) => return Err(AreaError::bad_request(format!("\"{other}\" is not a state. It is \"connected\" or \"open\"."))),
    };
    if args.bool_or("fresh", false)? {
        ctx.invalidate(CACHE);
    }
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let points = project_points(ctx).await?;

    let mut by_device: HashMap<i64, Vec<&Point>> = HashMap::new();
    for p in points.iter() {
        by_device.entry(p.device_id).or_default().push(p);
    }
    let mirror = mirrors(&points, &names);
    let mut rows: Vec<Value> = Vec::with_capacity(points.len());
    for p in points.iter() {
        let siblings: Vec<Point> = if p.exclude.is_empty() {
            Vec::new()
        } else {
            by_device
                .get(&p.device_id)
                .map(|v| v.iter().map(|x| (*x).clone()).collect())
                .unwrap_or_default()
        };
        let mut row = point_json(p, &names, &siblings);
        if mirror.contains(&(p.device_id, p.binding_id)) {
            row["internal"] = json!(true);
            row["mirror"] = json!(true);
        }
        rows.push(row);
    }

    rows.retain(|r| {
        (internal || r["internal"] == json!(false))
            && want_bound.is_none_or(|b| r["is_bound"] == json!(b))
            && btype.is_none_or(|t| r["type"] == json!(t))
            && room.is_none_or(|id| r["room_id"] == json!(id))
            && class.is_none_or(|c| r["classes"].as_array().is_some_and(|l| l.iter().any(|x| x["class"] == json!(c))))
            && (words.is_empty() || {
                let to = r["bound"].as_array().map(|b| b.iter().filter_map(|e| e["label"].as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
                let t = ["device_name", "name", "room", "class_label", "type_label", "direction"].iter().filter_map(|k| r[*k].as_str()).collect::<Vec<_>>().join(" ");
                let t = format!("{t} {to}").to_lowercase();
                words.iter().all(|w| t.contains(w.as_str()))
            })
    });
    let matched = rows.len();
    if let Some(n) = limit {
        rows.truncate(n.max(0) as usize);
    }

    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut types: BTreeMap<i64, usize> = BTreeMap::new();
    for p in points.iter() {
        *types.entry(p.btype).or_default() += 1;
        for c in &p.classes {
            *classes.entry(c.class.clone()).or_default() += 1;
        }
    }
    Ok(json!({
        "points": rows,
        "matched": matched,
        "classes": classes.into_iter().map(|(class, count)| json!({ "class": class, "count": count })).collect::<Vec<_>>(),
        "types": types.into_iter().map(|(t, count)| json!({ "type": t, "label": type_label(t), "count": count })).collect::<Vec<_>>(),
        "totals": {
            "points": points.iter().filter(|p| listed(p, &mirror)).count(),
            "bound": points.iter().filter(|p| listed(p, &mirror) && p.is_bound).count(),
            "internal": points.iter().filter(|p| !listed(p, &mirror)).count(),
        },
    }))
}

/// The points of a room in the order they are looked at: where the picture comes out, where the
/// sound comes out, then the volumes. The controller answers them in another order each time.
const ROOM_ORDER: &[&str] = &[
    "Video End-Point",
    "Audio End-Point 1",
    "Video's Audio End-Point 1",
    "Video Volume 1",
    "Audio Volume 1",
    "On-Screen Device",
    "Video Volume 2",
    "Audio Volume 2",
    "Temperature",
    "Temperature Control",
    "Security System",
    "IR Input Control",
    "Audio End-Point 2",
    "Video's Audio End-Point 2",
];

/// `names` in the order of [`ROOM_ORDER`]; any other comes after these, by name.
fn in_room_order(mut names: Vec<String>) -> Vec<String> {
    names.sort_by_cached_key(|n| {
        let at = ROOM_ORDER.iter().position(|o| o == n).unwrap_or(ROOM_ORDER.len());
        (at, n.to_lowercase(), n.clone())
    });
    names
}

/// What a cell of the rooms grid says: the device alone, and which of its jacks only when the
/// device has more than one that this point of the room could go to.
fn short(point: &Point, e: &model::End, project: &[Point], names: &Names) -> String {
    let (device, node) = (names.name(e.device_id), names.node_id(e.device_id));
    let mut jacks: Vec<(i64, &str)> = project
        .iter()
        .filter(|p| p.provider != point.provider && names.node_id(p.device_id) == node && point.shared_classes(p).next().is_some())
        .map(|p| (p.binding_id, p.name.as_str()))
        .collect();
    // The driver and its proxy may both have the same point: that is one jack.
    jacks.sort_unstable();
    jacks.dedup();
    if jacks.len() < 2 {
        return device;
    }
    format!("{device}, {}", short_jack(&e.name))
}

/// The part of an output's name that tells it from the others of its device: "Zone 2 End-Point"
/// is "Zone 2", "Output Audio/Video End-Point" is "Audio/Video". A narrow cell has room for that.
fn short_jack(name: &str) -> &str {
    let s = name.trim();
    let s = s.strip_prefix("Room Selection - ").unwrap_or(s);
    let s = s.strip_suffix(" End-Point").unwrap_or(s);
    s.strip_prefix("Output ").filter(|r| !r.chars().all(|c| c.is_ascii_digit())).unwrap_or(s)
}

/// `rooms`: for every room, its own connection points (video end-point, audio end-point,
/// video's audio end-point, video and audio volume, on-screen device, ...) and what each is
/// set to. The columns always come in the same order; `short` is what a narrow cell says.
pub async fn rooms(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let points = project_points(ctx).await?;

    let mut columns: Vec<String> = Vec::new();
    let mut out: Vec<Value> = Vec::new();
    for room in items.rooms() {
        let own: Vec<Point> = points.iter().filter(|p| p.device_id == room.id).cloned().collect();
        for p in &own {
            if !columns.contains(&p.name) {
                columns.push(p.name.clone());
            }
        }
        let path: Vec<String> = items
            .path(room.id)
            .iter()
            .filter(|n| n.id != room.id && n.item_type != item_type::PROJECT)
            .map(|n| n.name.clone())
            .collect();
        let mut shown = points_json(&own, &names);
        for (v, p) in shown.iter_mut().zip(&own) {
            for (b, e) in v["bound"].as_array_mut().into_iter().flatten().zip(&p.bound) {
                b["short"] = json!(short(p, e, &points, &names));
            }
        }
        out.push(json!({
            "id": room.id,
            "name": room.name,
            "path": path,
            "points": shown,
            "set": own.iter().filter(|p| p.is_bound).count(),
        }));
    }
    Ok(json!({ "columns": in_room_order(columns), "rooms": out }))
}

/// `by_class`: one side of one class across the project (`GetBindingsByClass`).
pub async fn by_class(ctx: &Ctx, class: &str, provider: Option<bool>) -> AreaResult {
    let class = class.trim();
    if class.is_empty() {
        return Err(AreaError::bad_request("A class is needed, for example HDMI."));
    }
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let d = ctx.director().await?;
    let mut all: Vec<Point> = Vec::new();
    for side in sides(provider) {
        let reply = d.get_bindings_by_class(class, Some(side)).await?.check()?;
        all.extend(model::points(&reply.root, None));
    }
    Ok(json!({ "class": class, "points": points_json(&all, &names) }))
}

/// `by_type`: one side of one type across the project (`GetBindingsByType`), or of one
/// item when `id` is given (`GetBindingsByDeviceAndType`). The Director decides which type
/// numbers exist.
pub async fn by_type(ctx: &Ctx, btype: i64, id: Option<i64>, provider: Option<bool>) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    if let Some(id) = id {
        if names.get(id).is_none() {
            return Err(no_item(id));
        }
    }
    let d = ctx.director().await?;
    let mut all: Vec<Point> = Vec::new();
    for side in sides(provider) {
        let reply = match id {
            Some(id) => d.get_bindings_by_device_and_type(id, btype, Some(side)).await?,
            None => d.get_bindings_by_type(btype, Some(side)).await?,
        }
        .check()?;
        // An unknown type is answered as plain text, not as a fault.
        if reply.root.iter("data").any(|e| e.text.contains("Invalid binding type")) {
            return Err(AreaError::bad_request(format!(
                "The Director does not know connection type {btype}. Known here: 1 control, 2 driver link, 5 video, 6 audio, 7 room."
            )));
        }
        all.extend(model::points(&reply.root, id));
    }
    Ok(json!({ "type": btype, "label": type_label(btype), "id": id, "points": points_json(&all, &names) }))
}

/// Which sides to ask for: both when the caller did not choose.
fn sides(provider: Option<bool>) -> Vec<bool> {
    match provider {
        Some(p) => vec![p],
        None => vec![false, true],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_cell_says_which_output_it_is() {
        assert_eq!(short_jack("Output Audio/Video End-Point"), "Audio/Video");
        assert_eq!(short_jack("Zone 2 End-Point"), "Zone 2");
        assert_eq!(short_jack("Room Selection - Zone 2 Output"), "Zone 2 Output");
        assert_eq!(short_jack("Output 3"), "Output 3");
        assert_eq!(short_jack("Room Selection - Output"), "Output");
    }
    #[test]
    fn the_columns_of_the_rooms_always_come_in_the_same_order() {
        let told = |v: &[&str]| in_room_order(v.iter().map(|s| s.to_string()).collect());
        let want = ["Video End-Point", "Audio End-Point 1", "Video's Audio End-Point 1", "Video Volume 1", "Audio Volume 1", "Temperature", "Additional Video End-Point", "Zone Light"];
        assert_eq!(told(&["Zone Light", "Audio Volume 1", "Video End-Point", "Temperature", "Additional Video End-Point", "Video Volume 1", "Video's Audio End-Point 1", "Audio End-Point 1"]), want);
        assert_eq!(told(&["Temperature", "Audio End-Point 1", "Video's Audio End-Point 1", "Additional Video End-Point", "Audio Volume 1", "Zone Light", "Video Volume 1", "Video End-Point"]), want);
    }
}
