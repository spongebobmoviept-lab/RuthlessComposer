//! Area `connections`: control, audio/video and network connections (bindings).
//!
//! Reads: the project tree with connection counts, the connection points of one item, who a
//! point may be connected to, the whole project in one list, the room summaries, and the
//! network addresses with their status. Writes: make and remove a connection, set and clear
//! a network address, identify.
//!
//! **The writes** are proven on a sealed 4.3.0 controller (2026-12-23), each read back in a second session:
//! connect, replace, disconnect one or all, lists of both, IP address and host name, and every way back. They
//! must never be run against the lab controller (a binding write hung it once and it cannot be reset from
//! here). They are guarded by checks against a fresh read, and each takes `dry_run: true`. See [`write`].

mod av;
mod led;
mod load;
mod model;
mod names;
mod net;
mod write;

pub use led::lamps_last;
pub use model::address_type::typed as address_kind;
pub use write::check_address;

use std::sync::atomic::{AtomicBool, Ordering};

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

/// The area key: `POST /api/connections/<op>`.
pub const KEY: &str = "connections";

/// Prefix of this area's cached values.
pub(crate) const CACHE: &str = "connections:";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read(
        "tree",
        "The project tree; every item says how many connection points it has and how many are connected",
    ),
    OpInfo::read(
        "bindings",
        "The connection points of one room or device (inputs, outputs) and what each is connected to. A device is its driver item plus its first proxy, as Composer lists it; parts: false gives the one item only",
    )
    .args("{ id: number, parts?: boolean }"),
    OpInfo::read(
        "candidates",
        "Every point in the project that one connection point may be connected to: the other direction and a connection type in common",
    )
    .args("{ id: number, binding: number }"),
    OpInfo::read(
        "all",
        "Every connection point of the project in one list, with the classes and types in use",
    )
    .args("{ fresh?: boolean, filter?: string (words, all must match), class?: string, type?: number, room?: number, state?: \"connected\" | \"open\", internal?: boolean (default true), limit?: number }"),
    OpInfo::read(
        "rooms",
        "For every room: video end-point, audio end-point, video's audio end-point, video and audio volume and the other room choices, and what each is set to",
    ),
    OpInfo::read(
        "by_class",
        "The connection points of one class (HDMI, IR_OUT, BUTTON_LINK, ...) across the project; provider true = outputs, false = inputs, left out = both",
    )
    .args("{ class: string, provider?: boolean }"),
    OpInfo::read(
        "by_type",
        "The connection points of one type (1 control, 2 driver link, 5 video, 6 audio, 7 room) across the project, or of one item when id is given",
    )
    .args("{ type: number, id?: number, provider?: boolean }"),
    OpInfo::read(
        "network",
        "Every device with a network address entry (IP, ZigBee): address type, address, port, status, plus the programs connected to the Director",
    )
    .args("{ fresh?: boolean }"),
    OpInfo::read(
        "network_device",
        "The network addresses and open network connections of one item",
    )
    .args("{ id: number }"),
    OpInfo::read("network_find", "Which device has this unique id or this IP address")
        .args("{ uuid?: string, address?: string }"),
    OpInfo::read(
        "available",
        "Devices that announce themselves on the network, each marked with the project device that already uses it",
    ),
    OpInfo::read("servers", "The network servers the Director runs"),
    OpInfo::read(
        "raw",
        "The Director's own reply to one of the connection reads, as XML and JSON",
    )
    .args("{ method: string, id?: number, binding?: number, class?: string, type?: number, provider?: boolean }"),
    OpInfo::write(
        "connect",
        "Join two connection points (an output and an input, in either order). replace: true first removes the connection the input already has. dry_run: true checks and answers what would be sent",
    )
    .args("{ device: number, binding: number, to_device: number, to_binding: number, class?: string, replace?: boolean, dry_run?: boolean }"),
    OpInfo::write(
        "disconnect",
        "Remove a connection. For an output with several inputs say which (from_device, from_binding) or all: true. dry_run: true checks and answers what would be sent",
    )
    .args("{ device: number, binding: number, from_device?: number, from_binding?: number, all?: boolean, dry_run?: boolean }"),
    OpInfo::write(
        "connect_many",
        "connect for a list. Every entry is checked before the first is sent; stops at the first that fails. The answer has undo: the calls that take it back",
    )
    .args("{ pairs: [{ device: number, binding: number, to_device: number, to_binding: number, class?: string, replace?: boolean }], dry_run?: boolean }"),
    OpInfo::write(
        "disconnect_many",
        "disconnect for a list, with the same rules as connect_many",
    )
    .args("{ points: [{ device: number, binding: number, from_device?: number, from_binding?: number, all?: boolean }], dry_run?: boolean }"),
    OpInfo::write(
        "network_set",
        "Give a device its network address: an IP address, a host name or a Zigbee address. Leave type out: it follows from the text and from what the device has now (a device reached over SSL stays so). type 1 = a discovered device, the address is then its unique id. back: true is for undo, it gives an address back as it was",
    )
    .args("{ device: number, binding: number, address: string, type?: number, search_type?: string, back?: boolean, dry_run?: boolean }"),
    OpInfo::write(
        "network_clear",
        "Take a device's network address away",
    )
    .args("{ device: number, binding: number, dry_run?: boolean }"),
    OpInfo::write(
        "network_clear_all",
        "Take the address away from every device of one network (ip or zigbee). expect = how many addresses you saw",
    )
    .args("{ network: string, expect: number, dry_run?: boolean }"),
    OpInfo::write(
        "identify",
        "Ask the Director to wait for this device to announce itself (press its identify button). It answers when the Director says that it waits. One call per click. Not yet tried with a real device",
    )
    .args("{ device: number, binding?: number, dry_run?: boolean }"),
    OpInfo::write(
        "identify_cancel",
        "Stop waiting for a device to announce itself",
    )
    .args("{ device: number, binding?: number, dry_run?: boolean }"),
];

/// Director events after which what this area cached is out of date.
const STALE_AFTER: &[&str] = &[
    "OnBindingAdded",
    "OnBindingRemoved",
    "OnBindingEntryAdded",
    "OnBindingEntryRemoved",
    "OnBindingEntryRenamed",
    "OnNetworkBindingRegistered",
    "OnNetworkBindingUnregistered",
    "OnNetworkBindingRemoved",
    "OnNetworkBindingStatusChanged",
    "OnSDDPDeviceDiscover",
    "OnSDDPDeviceStatus",
    "OnPhysicalDeviceRemoved",
    "OnItemAdded",
    "OnItemRemoved",
    "OnItemNameChanged",
    "OnItemMoved",
    "OnProjectChanged",
    "OnProjectLoaded",
];

/// Start, once, the task that drops this area's cached reads when the Director says
/// something changed. It lives as long as the program.
fn watch_events(ctx: &Ctx) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let mut events = ctx.events();
        loop {
            match events.recv().await {
                Ok(e) if STALE_AFTER.contains(&e.name.as_str()) => ctx.invalidate(CACHE),
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => ctx.invalidate(CACHE),
                Err(RecvError::Closed) => break,
            }
        }
    });
}

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let args = Args::new(args);
    if op != "ping" {
        watch_events(ctx);
    }
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "tree" => av::tree(ctx).await,
        "bindings" => av::bindings(ctx, args.i64("id")?, args.bool_or("parts", true)?).await,
        "candidates" => av::candidates(ctx, args.i64("id")?, args.i64("binding")?).await,
        "all" => av::all(ctx, &args).await,
        "rooms" => av::rooms(ctx).await,
        "by_class" => av::by_class(ctx, args.str("class")?, args.opt_bool("provider")?).await,
        "by_type" => {
            av::by_type(
                ctx,
                args.i64("type")?,
                args.opt_i64("id")?,
                args.opt_bool("provider")?,
            )
            .await
        }
        "network" => net::network(ctx, args.bool_or("fresh", false)?).await,
        "network_device" => net::network_device(ctx, args.i64("id")?).await,
        "network_find" => net::network_find(ctx, args.opt_str("uuid")?, args.opt_str("address")?).await,
        "available" => net::available(ctx).await,
        "servers" => net::servers(ctx).await,
        "raw" => raw(ctx, &args).await,
        "connect" => write::connect(ctx, &args).await,
        "disconnect" => write::disconnect(ctx, &args).await,
        "connect_many" => write::many(ctx, &args, true).await,
        "disconnect_many" => write::many(ctx, &args, false).await,
        "network_set" => write::network_set(ctx, &args).await,
        "network_clear" => write::network_clear(ctx, &args).await,
        "network_clear_all" => write::network_clear_all(ctx, &args).await,
        "identify" => write::identify(ctx, &args).await,
        "identify_cancel" => write::identify_cancel(ctx, &args).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// The read methods `raw` may send. Reads only: nothing in this list changes the project.
const RAW_METHODS: &[&str] = &[
    "GetBindings",
    "GetBindingsByDevice",
    "GetBindingsByClass",
    "GetBindingsByType",
    "GetBindingsByDeviceAndType",
    "GetNetworkBindings",
    "GetNetworkBindingsByDevice",
    "GetNetworkBinding",
    "GetNetworkConnections",
    "GetNetworkConnectionsByDevice",
    "GetNetworkServers",
    "GetSDDPDevices",
    "GetDiscoveredDevices",
    "GetPhysicalDevices",
    "GetUUIDToDeviceIdMap",
];

/// `raw`: one of the connection reads exactly as the Director answers it. For checking
/// what the other ops show against the source.
async fn raw(ctx: &Ctx, args: &Args) -> AreaResult {
    let method = args.str("method")?;
    let d = ctx.director().await?;
    let reply = match method {
        "GetBindings" => d.get_bindings().await?,
        "GetBindingsByDevice" => d.get_bindings_by_device(args.i64("id")?).await?,
        "GetBindingsByClass" => {
            d.get_bindings_by_class(args.str("class")?, args.opt_bool("provider")?)
                .await?
        }
        "GetBindingsByType" => {
            d.get_bindings_by_type(args.i64("type")?, args.opt_bool("provider")?)
                .await?
        }
        "GetBindingsByDeviceAndType" => {
            d.get_bindings_by_device_and_type(args.i64("id")?, args.i64("type")?, args.opt_bool("provider")?)
                .await?
        }
        "GetNetworkBindings" => d.get_network_bindings(args.opt_i64("type")?).await?,
        "GetNetworkBindingsByDevice" => d.get_network_bindings_by_device(args.i64("id")?).await?,
        "GetNetworkBinding" => {
            d.get_network_binding(args.i64("id")?, args.i64("binding")?)
                .await?
        }
        "GetNetworkConnections" => d.get_network_connections().await?,
        "GetNetworkConnectionsByDevice" => d.get_network_connections_by_device(args.i64("id")?).await?,
        "GetNetworkServers" => d.get_network_servers().await?,
        "GetSDDPDevices" => d.get_sddp_devices(None).await?,
        "GetDiscoveredDevices" => d.get_discovered_devices().await?,
        "GetPhysicalDevices" => d.get_physical_devices().await?,
        "GetUUIDToDeviceIdMap" => d.get_uuid_to_deviceid_map().await?,
        _ => {
            return Err(AreaError::bad_request(format!(
                "\"{method}\" is not one of the connection reads: {}.",
                RAW_METHODS.join(", ")
            )))
        }
    }
    .check()?;
    Ok(json!({
        "method": method,
        "xml": reply.body_raw(),
        "json": reply.root.to_json(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_op_is_listed_once_and_writes_are_marked() {
        let mut names: Vec<&str> = OPS.iter().map(|o| o.name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "an op is listed twice");
        for w in [
            "connect",
            "disconnect",
            "connect_many",
            "disconnect_many",
            "network_set",
            "network_clear",
            "network_clear_all",
            "identify",
            "identify_cancel",
        ] {
            assert!(OPS.iter().any(|o| o.name == w && o.write), "{w} must be a write");
        }
        for r in ["tree", "bindings", "candidates", "all", "rooms", "network", "raw"] {
            assert!(OPS.iter().any(|o| o.name == r && !o.write), "{r} must be a read");
        }
    }

    #[test]
    fn raw_never_lists_a_write() {
        for m in RAW_METHODS {
            assert!(m.starts_with("Get"), "{m} is not a read");
        }
    }
}
