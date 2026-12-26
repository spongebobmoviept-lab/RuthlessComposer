//! The project tree as Composer's System Design draws it, and the List View of a branch.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use c4_ctx::c4_core::decode::{self, ItemNode};
use c4_ctx::c4_core::item_type as t;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};

use crate::model::{self, Defs};

fn text<'e>(e: Option<&'e c4_ctx::c4_core::xml::Element>, name: &str) -> &'e str {
    e.and_then(|e| e.child_text(name)).map(str::trim).unwrap_or("")
}

/// One device row. `device` is the driver item (or the item itself), `shown` the item the
/// row stands for (the driver's first proxy, or one of its other proxies).
pub fn device_node(items: &Items, defs: &Defs, device: &ItemNode, shown: &ItemNode, children: Vec<Value>) -> Value {
    let proxy = model::proxy_kind(items, defs, shown);
    let category = model::category(defs, device, shown);
    let dd = defs.of(device);
    let driver_name = {
        let n = text(dd, "name");
        if n.is_empty() { device.name.as_str() } else { n }
    };
    json!({
        "id": shown.id,
        "deviceId": device.id,
        "name": shown.name,
        "driverName": driver_name,
        "type": shown.item_type,
        "kind": "device",
        "proxy": proxy,
        "file": model::driver_file(items, shown),
        "category": category,
        "manufacturer": text(dd, "manufacturer"),
        "model": text(dd, "model"),
        "icon": model::icon("device", &proxy, &category),
        "image": shown.small_image.as_ref().or(device.small_image.as_ref()),
        "children": children,
    })
}

fn node(items: &Items, defs: &Defs, n: &ItemNode) -> Option<Value> {
    match n.item_type {
        t::AGENT => None,
        t::DRIVER => {
            let proxies: Vec<&ItemNode> = n.children.iter().filter(|c| c.item_type == t::PROXY).collect();
            let first = proxies.first().copied().unwrap_or(n);
            let mut children = Vec::new();
            for p in proxies.iter().skip(1) {
                let kids = p.children.iter().filter_map(|c| node(items, defs, c)).collect();
                children.push(device_node(items, defs, n, p, kids));
            }
            for c in n.children.iter().filter(|c| c.item_type != t::PROXY) {
                children.extend(node(items, defs, c));
            }
            if first.id != n.id {
                children.extend(first.children.iter().filter_map(|c| node(items, defs, c)));
            }
            Some(device_node(items, defs, n, first, children))
        }
        t::PROXY => {
            let kids = n.children.iter().filter_map(|c| node(items, defs, c)).collect();
            Some(device_node(items, defs, n, n, kids))
        }
        _ => {
            let kind = model::kind(n);
            Some(json!({
                "id": n.id,
                "deviceId": n.id,
                "name": n.name,
                "type": n.item_type,
                "kind": kind,
                "icon": model::icon(kind, "", ""),
                "image": n.small_image,
                "children": n.children.iter().filter_map(|c| node(items, defs, c)).collect::<Vec<_>>(),
            }))
        }
    }
}

fn collect(v: &Value, types: &mut BTreeSet<String>, cats: &mut BTreeSet<String>, devices: &mut usize) {
    if v["kind"] == "device" {
        *devices += 1;
        if let Some(p) = v["proxy"].as_str().filter(|p| !p.is_empty()) {
            types.insert(p.to_string());
        }
        if let Some(c) = v["category"].as_str().filter(|c| !c.is_empty()) {
            cats.insert(c.to_string());
        }
    }
    for c in v["children"].as_array().into_iter().flatten() {
        collect(c, types, cats, devices);
    }
}

/// `tree`: the whole project the way System Design shows it. A driver and its first proxy
/// are one row (`id` is the proxy, `deviceId` the driver); agents are left out.
pub async fn tree(ctx: &Ctx) -> AreaResult {
    let items = crate::items(ctx).await?;
    let defs = Defs::new(&items);
    let nodes: Vec<Value> = items.tree.iter().filter_map(|n| node(&items, &defs, n)).collect();
    let (mut types, mut cats, mut devices) = (BTreeSet::new(), BTreeSet::new(), 0usize);
    for n in &nodes {
        collect(n, &mut types, &mut cats, &mut devices);
    }
    let project = items.of_type(t::PROJECT).first().map(|p| json!({ "id": p.id, "name": p.name }));
    Ok(json!({
        "count": items.len(),
        "devices": devices,
        "rooms": items.rooms().len(),
        "agents": items.of_type(t::AGENT).len(),
        "project": project,
        "deviceTypes": types,
        "categories": cats,
        "tree": nodes,
    }))
}

/// Light levels and states by proxy id, from one `GetVariables` reply (kept 4 s).
async fn light_values(ctx: &Ctx) -> AreaResult<(HashMap<i64, (Option<i64>, Option<bool>)>, Vec<(String, i64, &'static str)>)> {
    let ctx2 = ctx.clone();
    let vars = ctx
        .cached("system:variables", Duration::from_secs(4), move || async move {
            let d = ctx2.director().await?;
            let r = d.get_variables(false).await?.check()?;
            Ok(decode::variables(&r.root))
        })
        .await?;
    Ok((light_readings(&vars), light_feeds(&vars)))
}

/// Which variable is what of which light, so a screen can follow the events of the controller.
fn light_feeds(vars: &[decode::Variable]) -> Vec<(String, i64, &'static str)> {
    vars.iter().filter_map(|v| Some((format!("{}:{}", v.device_id, v.variable_id), v.device_id, light_field(&v.name)?))).collect()
}

/// `light`: one light as it is now. Only its own variables are read, which matters in a big house.
pub async fn light(ctx: &Ctx, id: i64) -> AreaResult {
    let r = crate::director(ctx).await?.get_variables_by_device(id).await?.check()?;
    let vars = decode::variables(&r.root);
    let (level, on) = light_readings(&vars).get(&id).copied().unwrap_or_default();
    let watch: serde_json::Map<String, Value> = light_feeds(&vars).into_iter().filter(|f| f.1 == id).map(|f| (f.0, json!({ "id": id, "field": f.2 }))).collect();
    Ok(json!({ "rooms": [{ "devices": [{ "id": id, "level": level, "on": on.or(level.map(|l| l > 0)) }] }], "watch": watch }))
}

fn light_field(variable: &str) -> Option<&'static str> {
    match variable {
        "LIGHT_LEVEL" | "Brightness Percent" => Some("level"),
        "LIGHT_STATE" => Some("on"),
        _ => None,
    }
}

/// What the variables of lights say, by proxy id: the level in percent, and whether it is on.
pub(crate) fn light_readings(vars: &[decode::Variable]) -> HashMap<i64, (Option<i64>, Option<bool>)> {
    let mut out: HashMap<i64, (Option<i64>, Option<bool>)> = HashMap::new();
    for v in vars.iter() {
        match light_field(&v.name) {
            Some("level") => {
                if let Ok(n) = v.value.trim().parse::<f64>() {
                    out.entry(v.device_id).or_default().0 = Some(n.round() as i64);
                }
            }
            Some(_) => {
                out.entry(v.device_id).or_default().1 = Some(matches!(v.value.trim(), "1" | "True" | "true"));
            }
            None => {}
        }
    }
    out
}

/// A row and everything under it, one after the other.
fn spread(v: &mut Value, out: &mut Vec<Value>) {
    let kids = v["children"].take();
    out.push(v.take());
    if let Value::Array(kids) = kids {
        for mut k in kids {
            spread(&mut k, out);
        }
    }
}
/// How many devices List View shows for a place.
pub(crate) fn devices_in(items: &Items, defs: &Defs, place: &ItemNode) -> usize {
    let mut rows = Vec::new();
    for c in place.walk().into_iter().filter(|n| n.item_type == t::ROOM).flat_map(|r| &r.children) {
        if let Some(mut v) = node(items, defs, c) {
            spread(&mut v, &mut rows);
        }
    }
    rows.len()
}

/// `list_view`: every room under an item with its devices, as Composer's List View tab.
pub async fn list_view(ctx: &Ctx, id: i64) -> AreaResult {
    let items = crate::items(ctx).await?;
    let start = items
        .by_id(id)
        .ok_or_else(|| AreaError::not_found(format!("There is no item {id} in the project.")))?;
    // A device shows the room it is in.
    let branch = if matches!(start.item_type, t::DRIVER | t::PROXY) {
        items
            .path(id)
            .into_iter()
            .rev()
            .find(|n| n.item_type == t::ROOM)
            .unwrap_or(start)
    } else {
        start
    };
    let defs = Defs::new(&items);
    let (lights, feeds) = light_values(ctx).await.unwrap_or_default();
    let mut watch = serde_json::Map::new();
    let mut rooms = Vec::new();
    for room in branch.walk().into_iter().filter(|n| n.item_type == t::ROOM) {
        let path: Vec<Value> = items
            .path(room.id)
            .iter()
            .map(|n| json!({ "id": n.id, "name": n.name, "kind": model::kind(n) }))
            .collect();
        let mut devices = Vec::new();
        for c in &room.children {
            let Some(mut v) = node(&items, &defs, c) else { continue };
            let mut flat = Vec::new();
            spread(&mut v, &mut flat);
            for mut d in flat {
                d.as_object_mut().map(|o| o.remove("children"));
                let pid = d["id"].as_i64().unwrap_or(0);
                if d["icon"] == "light" {
                    if let Some((level, on)) = lights.get(&pid) {
                        d["level"] = json!(level);
                        d["on"] = json!(on.or(level.map(|l| l > 0)));
                        for f in feeds.iter().filter(|f| f.1 == pid) {
                            watch.insert(f.0.clone(), json!({ "id": pid, "field": f.2 }));
                        }
                    }
                }
                devices.push(d);
            }
        }
        rooms.push(json!({ "id": room.id, "name": room.name, "path": path, "devices": devices }));
    }
    Ok(json!({ "id": branch.id, "name": branch.name, "rooms": rooms, "watch": watch }))
}
