//! The Network tab: which device has which network address, and whether it answers.
//!
//! Director calls used (all read-only, all read live on the lab):
//! `GetNetworkBindings` (one entry per device that has a network connection: address type,
//! address or unique id, status), `GetNetworkConnections` (the same devices as the Director
//! holds their link: port, firmware, state; plus the programs connected to the Director
//! itself, which carry no device id), their per-device variants, `FindNetworkBinding`,
//! `GetNetworkServers`, `GetSDDPDevices`, `GetDiscoveredDevices`.
//!
//! Network connections are not part of `GetBindings`: the network lists come from these
//! calls alone.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};

use crate::model::{self, address_type_label, network_kind, NetConn, NetEntry};
use crate::names::Names;
use crate::CACHE;

const TTL: Duration = Duration::from_secs(10);

/// Every network address of the project (`GetNetworkBindings`), shared between ops.
pub async fn entries(ctx: &Ctx) -> AreaResult<Arc<Vec<NetEntry>>> {
    ctx.cached(&format!("{CACHE}net:entries"), TTL, || async {
        let reply = ctx.director().await?.get_network_bindings(None).await?.check()?;
        Ok(model::net_entries(&reply.root, None))
    })
    .await
}

/// What a driver's own file says of the device: its model, and the kinds it looks for on the
/// network (the first of them is Composer's column "Type").
#[derive(Default)]
struct About {
    model: String,
    search_type: String,
}

/// [`About`] for every device of the list, read once per driver (`GetItem`) and kept: a driver's
/// file does not change while it is in the project.
async fn about(ctx: &Ctx, entries: &[NetEntry], names: &Names<'_>) -> AreaResult<HashMap<i64, Arc<About>>> {
    let d = ctx.director().await?;
    let mut out = HashMap::new();
    for e in entries {
        let id = names.driver_item(e.device_id);
        let Some(file) = names.get(id).and_then(|n| n.driver_file.clone()) else { continue };
        let one = ctx
            .cached(&format!("connections-driver:{file}"), Duration::from_secs(3600), || async {
                let reply = d.get_item(id).await?.check()?;
                let text = |e: Option<&c4_ctx::c4_core::Element>| e.map(|e| e.text.trim().to_string()).unwrap_or_default();
                let data = reply.root.iter("devicedata").next();
                Ok(About {
                    model: data.and_then(|d| d.child_text("model")).unwrap_or("").trim().to_string(),
                    search_type: text(data.and_then(|d| d.child("search_types")).and_then(|s| s.child("type")).or_else(|| data.and_then(|d| d.child("search_type")))),
                })
            })
            .await;
        // The address list is worth showing without it.
        if let Ok(one) = one {
            out.insert(e.device_id, one);
        }
    }
    Ok(out)
}

fn row(e: &NetEntry, conn: Option<&NetConn>, names: &Names, about: Option<&Arc<About>>) -> Value {
    let room = names.room(e.device_id);
    let shown = names.name(e.device_id);
    // The link carries the device's own name when it knows no model; the driver's name is the
    // model then, as everywhere else.
    let model = conn.map(|c| c.name.trim().to_string()).filter(|n| !n.is_empty() && *n != shown)
        .or_else(|| about.map(|a| a.model.clone()).filter(|m| !m.is_empty())).or_else(|| names.model(e.device_id));
    json!({
        "key": format!("{}:{}", e.device_id, e.binding_id),
        "device_id": e.device_id,
        "node_id": names.node_id(e.device_id),
        "device_name": shown,
        "device_kind": names.kind(e.device_id),
        "driver": names.kind_file(e.device_id),
        "model": model,
        "room_id": room.map(|r| r.id),
        "room": room.map(|r| r.name.clone()),
        // Where the device stands in the project tree, to list it in that order.
        "place": names.place(e.device_id),
        "binding_id": e.binding_id,
        "network": network_kind(e.address_type),
        "address_type": e.address_type,
        "address_type_label": address_type_label(e.address_type),
        "address": e.address(),
        "addr": e.addr,
        "uuid": e.uuid,
        // A discovered device is held by its unique id; the link knows its IP address.
        "ip": if e.addr.parse::<std::net::IpAddr>().is_ok() { e.addr.clone() } else {
            conn.map(|c| c.address.clone()).filter(|a| a.parse::<std::net::IpAddr>().is_ok()).unwrap_or_default()
        },
        "ssdp_type": e.ssdp_type,
        "search_type": about.map(|a| a.search_type.as_str()).unwrap_or_default(),
        "status": e.status,
        "online": e.online(),
        "identified": e.identified(),
        "port": conn.and_then(|c| c.port),
        "firmware": conn.map(|c| c.firmware.clone()).unwrap_or_default(),
        "gateway": conn.map(|c| c.gateway.clone()).unwrap_or_default(),
        "link_up": conn.map(|c| c.up()),
        "extra": Value::Object(e.extra.clone()),
    })
}

fn session(c: &NetConn) -> Value {
    json!({
        "name": c.name,
        "address_type": c.address_type,
        "address": c.address,
        "port": c.port,
        "up": c.up(),
    })
}

fn rows(entries: &[NetEntry], conns: &[NetConn], names: &Names, about: &HashMap<i64, Arc<About>>) -> Vec<Value> {
    let by_point: HashMap<(i64, i64), &NetConn> = conns
        .iter()
        .filter_map(|c| Some(((c.device_id?, c.binding_id?), c)))
        .collect();
    entries
        .iter()
        .map(|e| row(e, by_point.get(&(e.device_id, e.binding_id)).copied(), names, about.get(&e.device_id)))
        .collect()
}

/// `network`: every device that has a network address entry, with its address, port and
/// status, and the programs connected to the Director.
pub async fn network(ctx: &Ctx, fresh: bool) -> AreaResult {
    if fresh {
        ctx.invalidate(CACHE);
    }
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let entries = entries(ctx).await?;
    let conns = {
        let reply = ctx.director().await?.get_network_connections().await?.check()?;
        model::net_conns(&reply.root)
    };
    let rows = rows(&entries, &conns, &names, &about(ctx, &entries, &names).await?);

    let mut totals: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for r in &rows {
        let t = totals.entry(r["network"].as_str().unwrap_or("other").to_string()).or_default();
        t.0 += 1;
        if r["identified"] == json!(true) {
            t.1 += 1;
        }
        if r["online"] == json!(true) {
            t.2 += 1;
        }
    }
    Ok(json!({
        "rows": rows,
        "sessions": conns.iter().filter(|c| c.device_id.is_none()).map(session).collect::<Vec<_>>(),
        "totals": totals.into_iter().map(|(network, (total, identified, online))| json!({
            "network": network, "total": total, "identified": identified, "online": online,
        })).collect::<Vec<_>>(),
    }))
}

/// `network_device`: the network addresses of one device (`GetNetworkBindingsByDevice`,
/// `GetNetworkConnectionsByDevice`). A driver item and its first proxy are asked together.
pub async fn network_device(ctx: &Ctx, id: i64) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    if names.get(id).is_none() {
        return Err(AreaError::not_found(format!("There is no item {id} in the project.")));
    }
    let d = ctx.director().await?;
    let mut entries: Vec<NetEntry> = Vec::new();
    let mut conns: Vec<NetConn> = Vec::new();
    for part in names.group(id) {
        let b = d.get_network_bindings_by_device(part).await?.check()?;
        entries.extend(model::net_entries(&b.root, Some(part)));
        let c = d.get_network_connections_by_device(part).await?.check()?;
        conns.extend(model::net_conns(&c.root));
    }
    Ok(json!({
        "item": names.describe(names.node_id(id)),
        "rows": rows(&entries, &conns, &names, &about(ctx, &entries, &names).await?),
    }))
}

/// `network_find`: which device has this unique id or this IP address
/// (`FindNetworkBinding`).
pub async fn network_find(ctx: &Ctx, uuid: Option<&str>, address: Option<&str>) -> AreaResult {
    let uuid = uuid.map(str::trim).filter(|s| !s.is_empty());
    let address = address.map(str::trim).filter(|s| !s.is_empty());
    if uuid.is_none() && address.is_none() {
        return Err(AreaError::bad_request("Give a unique id or an IP address to look for."));
    }
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let reply = ctx.director().await?.find_network_binding(uuid, address).await?.check()?;
    let entries = model::net_entries(&reply.root, None);
    Ok(json!({
        "found": !entries.is_empty(),
        "rows": rows(&entries, &[], &names, &about(ctx, &entries, &names).await?),
    }))
}

/// `available`: devices that announce themselves on the network (`GetSDDPDevices`,
/// `GetDiscoveredDevices`), each marked with the project device that already uses it.
pub async fn available(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let d = ctx.director().await?;
    let sddp = d.get_sddp_devices(None).await?.check()?;
    let discovered = d.get_discovered_devices().await?.check()?;
    let entries = entries(ctx).await?;

    let used: HashMap<&str, &NetEntry> = entries
        .iter()
        .filter(|e| !e.uuid.is_empty())
        .map(|e| (e.uuid.as_str(), e))
        .collect();

    let mut seen: std::collections::HashSet<String> = Default::default();
    let mut devices: Vec<Value> = Vec::new();
    for root in [&sddp.root, &discovered.root] {
        for e in root.iter("sddpdevice") {
            let get = |k: &str| e.child_text(k).unwrap_or("").trim().to_string();
            let uuid = get("uuid");
            if !uuid.is_empty() && !seen.insert(uuid.clone()) {
                continue;
            }
            let user = used.get(uuid.as_str());
            devices.push(json!({
                "source": "SDDP",
                "uuid": uuid,
                "host": get("host"),
                "address": get("address"),
                "type": get("devicetype"),
                "manufacturer": get("manufacturer"),
                "model": get("model"),
                "driver": get("driver"),
                "primary_proxy": get("primary_proxy"),
                "used_by": user.map(|u| json!({ "device_id": u.device_id, "device_name": names.name(u.device_id) })),
            }));
        }
    }
    // What the reply holds besides SDDP (UPnP, DDDP, Z-Wave lists), so nothing is hidden.
    let mut other: BTreeMap<String, usize> = BTreeMap::new();
    for list in ["upnpdevices", "dddpdevices", "zwavedevices"] {
        if let Some(l) = discovered.root.iter(list).next() {
            other.insert(list.to_string(), l.children.len());
        }
    }
    Ok(json!({ "devices": devices, "other": other }))
}

/// `servers`: the ports drivers listen on (`GetNetworkServers`): device, port, protocol.
pub async fn servers(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let reply = ctx.director().await?.get_network_servers().await?.check()?;
    let list: Vec<Value> = reply
        .root
        .iter("server")
        .map(|s| {
            let id = s.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok());
            let room = id.and_then(|i| names.room(i));
            json!({
                "device_id": id,
                "node_id": id.map(|i| names.node_id(i)),
                "device_name": id.map(|i| names.name(i)),
                "room": room.map(|r| r.name.clone()),
                "port": s.child_text("port").and_then(|t| t.trim().parse::<i64>().ok()),
                "protocol": s.child_text("type").unwrap_or("").trim(),
                "clients": s.child("connections").map(|c| c.children.len()).unwrap_or(0),
            })
        })
        .collect();
    Ok(json!({ "servers": list }))
}
