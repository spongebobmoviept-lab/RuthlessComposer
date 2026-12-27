//! Making and removing connections and network addresses.
//!
//! Proven on a sealed 4.3.0 controller (2026-12-23) with a read-back in a second session, all but
//! what a device has to answer itself (`IdentifyDevice` makes it wait; nothing is there to press).
//! Never on the lab: `AddBinding` hung it once and it cannot be reset from here. What is known:
//!
//! - `AddBinding(idproviderdevice, idproviderbinding, idconsumerdevice, idconsumerbinding,
//!   class)`: wire form captured from real Composer making a connection.
//! - `RemoveBinding(idconsumerdevice, idconsumerbinding, class)`, `AddNetworkBinding(iddevice,
//!   networkbindingid, type, address, searchtype)`, `RemoveNetworkBinding(iddevice,
//!   networkbindingid)`: parameter names read from the Director's own request handlers
//!   (`coverage/SYSTEM-CALLS.md`).
//! - `IdentifyDevice(iddevice, type, types, idbinding)` and `CancelIdentify(iddevice, types,
//!   addresstype)`: captured from real Composer. The Director answers with an event.
//!
//! Every op here checks what it is asked against a fresh read first, so a call the Director
//! would silently ignore is refused with a plain reason instead; every op takes
//! `dry_run: true`, which does the checks and answers what would be sent without sending
//! it; and every op reads back afterwards and answers `not_confirmed` when the proof is
//! missing.

use std::time::Duration;

use c4_ctx::c4_core::Param;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

use crate::av::{device_points, one_point};
use crate::model::{self, address_type, NetEntry, Point};
use crate::{led, load};
use crate::names::Names;
use crate::{CACHE, KEY};

/// How often and how long to look for the proof after a write. `AddBinding` is sent
/// asynchronously by Composer, so the change may land a moment after the reply.
const READ_BACK_TRIES: usize = 6;
const READ_BACK_PAUSE: Duration = Duration::from_millis(700);

fn label(names: &Names, p: &Point) -> String {
    format!("{}->{}", names.name(p.device_id), p.name)
}

fn changed(ctx: &Ctx, what: &str, detail: Value) {
    ctx.invalidate(CACHE);
    ctx.emit(KEY, "changed", json!({ "what": what, "detail": detail }));
}

// ---------------------------------------------------------------------------- connect

/// `connect`: join two connection points. The two ends may be given in either order; the
/// output (provider) and input (consumer) are worked out from the project. An input takes
/// one output, and a physical port one connection: when there is another one the call is refused, unless `replace` is
/// true, in which case the old connection is removed first and that is confirmed before
/// the new one is made.
///
/// Sends `AddBinding`, and `RemoveBinding` when replacing.
pub async fn connect(ctx: &Ctx, args: &Args) -> AreaResult {
    let (a_dev, a_bind) = (args.i64("device")?, args.i64("binding")?);
    let (b_dev, b_bind) = (args.i64("to_device")?, args.i64("to_binding")?);
    let wanted_class = args.opt_str("class")?.map(str::trim).filter(|c| !c.is_empty());
    let replace = args.bool_or("replace", false)?;
    let dry_run = args.bool_or("dry_run", false)?;

    let items = ctx.items().await?;
    let names = Names::new(&items);
    let (a, a_all) = one_point(ctx, a_dev, a_bind).await?;
    let (b, b_all) = one_point(ctx, b_dev, b_bind).await?;

    if a.device_id == b.device_id && a.binding_id == b.binding_id {
        return Err(AreaError::bad_request("A connection point cannot be connected to itself."));
    }
    if a.provider == b.provider {
        let side = if a.provider { "outputs" } else { "inputs" };
        return Err(AreaError::bad_request(format!(
            "\"{}\" and \"{}\" are both {side}. A connection joins an output to an input.",
            label(&names, &a),
            label(&names, &b)
        )));
    }
    let (provider, consumer) = if a.provider { (&a, &b) } else { (&b, &a) };

    let shared: Vec<&str> = provider.shared_classes(consumer).collect();
    if shared.is_empty() {
        return Err(AreaError::bad_request(format!(
            "\"{}\" ({}) and \"{}\" ({}) have no connection type in common.",
            label(&names, provider),
            provider.class_label(),
            label(&names, consumer),
            consumer.class_label()
        )));
    }
    let class = match wanted_class {
        Some(c) if shared.contains(&c) => c,
        Some(c) => {
            return Err(AreaError::bad_request(format!(
                "These two points cannot be joined as {c}. They share: {}.",
                shared.join(", ")
            )))
        }
        None if shared.len() == 1 => shared[0],
        None => {
            return Err(AreaError::bad_request(format!(
                "These two points can be joined in more than one way. Say which: {}.",
                shared.join(", ")
            ))
            .with_detail(json!({ "classes": shared })))
        }
    };

    if consumer.is_bound_to(provider.device_id, provider.binding_id) {
        return Err(AreaError::conflict(format!(
            "\"{}\" is already connected to \"{}\".",
            label(&names, consumer),
            label(&names, provider)
        )));
    }
    // An input takes one output. If it has another one, that connection goes first, and
    // only when the caller said so.
    if !consumer.bound.is_empty() && !replace {
        let other = &consumer.bound[0];
        return Err(AreaError::conflict(format!(
            "\"{}\" is already connected to \"{}->{}\". Disconnect it first, or ask to replace it.",
            label(&names, consumer),
            names.name(other.device_id),
            other.name
        )));
    }
    // A channel of a panel module carries one light, and drops the old one without a word.
    let full = load::channel(provider) && !provider.bound.is_empty();
    if full && !replace {
        let other = &provider.bound[0];
        return Err(AreaError::conflict(format!(
            "\"{}\" is already connected to \"{}->{}\", and a channel carries one light. Disconnect it first, or ask to replace it.",
            label(&names, provider),
            names.name(other.device_id),
            other.name
        )));
    }
    if let Some(why) = load::verdict(consumer, provider, if a.provider { &a_all } else { &b_all }) {
        return Err(AreaError::bad_request(format!("\"{}\" cannot go on \"{}\". {why}", names.name(consumer.device_id), label(&names, provider))));
    }
    // Points that share one physical port ("SERIAL 1" and "IR OUT 1" of a controller): the Director
    // keeps one connection on it and drops the other without a word (seen on a sealed 4.3.0,
    // 2026-12-23). So it goes here in sight, with a way back, and only when the caller said so.
    if provider.shares_port_with(consumer) {
        return Err(AreaError::bad_request(format!(
            "\"{}\" and \"{}\" share one port, so they cannot be connected to each other.",
            label(&names, provider),
            label(&names, consumer)
        )));
    }
    let shared: Vec<&Point> = [(&a, &a_all), (&b, &b_all)]
        .into_iter()
        .flat_map(|(p, all)| all.iter().filter(move |s| p.shares_port_with(s) && !s.bound.is_empty()))
        .collect();
    if let (Some(s), false) = (shared.first(), replace) {
        let other = &s.bound[0];
        return Err(AreaError::conflict(format!(
            "\"{}\" shares its port with \"{}\", which is connected to \"{}->{}\". Only one of them can be connected. Disconnect it first, or ask to replace it.",
            if s.device_id == provider.device_id && provider.shares_port_with(s) { label(&names, provider) } else { label(&names, consumer) },
            label(&names, s),
            names.name(other.device_id),
            other.name
        )));
    }
    /// A connection that goes to make room for the new one.
    struct Old {
        output: (i64, i64),
        input: (i64, i64),
        class: String,
        /// The end that stays, and the end it loses.
        stays: String,
        text: String,
    }
    let class_of = |e: &model::End, p: &Point| {
        e.classes.first().cloned().or_else(|| p.classes.first().map(|c| c.class.clone())).unwrap_or_else(|| class.to_string())
    };
    let mut removes: Vec<Old> = Vec::new();
    for e in &consumer.bound {
        removes.push(Old {
            output: (e.device_id, e.binding_id),
            input: (consumer.device_id, consumer.binding_id),
            class: class_of(e, consumer),
            stays: label(&names, consumer),
            text: format!("{}->{}", names.name(e.device_id), e.name),
        });
    }
    if full {
        for e in &provider.bound {
            removes.push(Old {
                output: (provider.device_id, provider.binding_id),
                input: (e.device_id, e.binding_id),
                class: class_of(e, provider),
                stays: label(&names, provider),
                text: format!("{}->{}", names.name(e.device_id), e.name),
            });
        }
    }

    for s in &shared {
        for e in &s.bound {
            let (here, there) = ((s.device_id, s.binding_id), (e.device_id, e.binding_id));
            let (output, input) = if s.provider { (here, there) } else { (there, here) };
            if !removes.iter().any(|o| (o.output, o.input) == (output, input)) {
                removes.push(Old { output, input, class: class_of(e, s), stays: label(&names, s), text: format!("{}->{}", names.name(e.device_id), e.name) });
            }
        }
    }

    let add = json!({
        "method": "AddBinding",
        "params": {
            "idproviderdevice": provider.device_id,
            "idproviderbinding": provider.binding_id,
            "idconsumerdevice": consumer.device_id,
            "idconsumerbinding": consumer.binding_id,
            "class": class,
        },
    });
    let mut steps: Vec<Value> = removes
        .iter()
        .map(|o| {
            json!({
                "method": "RemoveBinding",
                "params": { "idconsumerdevice": o.input.0, "idconsumerbinding": o.input.1, "class": o.class },
            })
        })
        .collect();
    steps.push(add.clone());
    let plan = json!({
        "method": "AddBinding",
        "params": add["params"],
        "steps": steps,
        "output": label(&names, provider),
        "input": label(&names, consumer),
        "replaces": removes.iter().map(|o| o.text.clone()).collect::<Vec<_>>(),
        "removed": removes.iter().map(|o| format!("{} from {}", o.stays, o.text)).collect::<Vec<_>>(),
        "warnings": [],
    });
    // The calls that put everything back as it was.
    let mut undo = vec![json!({ "op": "disconnect", "args": {
        "device": consumer.device_id, "binding": consumer.binding_id,
        "from_device": provider.device_id, "from_binding": provider.binding_id,
    }})];
    undo.extend(removes.iter().map(|o| connect_call(o.output, o.input, &o.class)));
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan, "undo": undo }));
    }

    let lights = led::before(ctx, &names, class, [a.device_id, b.device_id]).await;
    let d = ctx.director().await?;
    for (n, o) in removes.iter().enumerate() {
        let (stays, text) = (&o.stays, &o.text);
        d.remove_binding(o.input.0, o.input.1, &o.class).await?.check()?;
        let mut gone = false;
        for attempt in 0..READ_BACK_TRIES {
            if attempt > 0 {
                tokio::time::sleep(READ_BACK_PAUSE).await;
            }
            let now = device_points(ctx, o.input.0).await?;
            if now.iter().any(|p| p.binding_id == o.input.1 && p.bound.is_empty()) {
                gone = true;
                break;
            }
        }
        if !gone {
            changed(ctx, "connect", plan.clone());
            return Err(AreaError::not_confirmed(format!(
                "The Director accepted the request, but \"{stays}\" is still connected to \"{text}\". {}",
                if n == 0 { "Nothing else was changed.".to_string() } else { format!("The connection to \"{}\" is already removed.", removes[0].text) }
            ))
            .with_detail(json!({ "plan": plan, "undo": undo[1..=n] })));
        }
    }
    // From here on an old connection is gone: every error has to say so.
    let lost = match removes.first() {
        Some(o) => format!(" The old connection to \"{}\" is already removed.", o.text),
        None => String::new(),
    };
    let sent = match d
        .add_binding(
            provider.device_id,
            provider.binding_id,
            consumer.device_id,
            consumer.binding_id,
            class,
        )
        .await
    {
        Ok(r) => r.check().map(|_| ()),
        Err(e) => Err(e),
    };
    if let Err(e) = sent {
        changed(ctx, "connect", plan.clone());
        let mut e = AreaError::from(e);
        e.message.push_str(&lost);
        return Err(e.with_detail(json!({ "plan": plan, "undo": undo[1..] })));
    }

    let mut proof = false;
    for attempt in 0..READ_BACK_TRIES {
        if attempt > 0 {
            tokio::time::sleep(READ_BACK_PAUSE).await;
        }
        let now = device_points(ctx, consumer.device_id).await?;
        if now
            .iter()
            .any(|p| p.binding_id == consumer.binding_id && p.is_bound_to(provider.device_id, provider.binding_id))
        {
            proof = true;
            break;
        }
    }
    changed(ctx, "connect", plan.clone());
    if !proof {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the connection, but \"{}\" still does not show \"{}\".{lost}",
            label(&names, consumer),
            label(&names, provider)
        ))
        .with_detail(json!({ "plan": plan, "undo": undo[1..] })));
    }
    // Whatever else the Director let go of on these two devices belongs in the way back too.
    let mut dropped: Vec<String> = Vec::new();
    let mut seen: Vec<((i64, i64), (i64, i64))> = removes.iter().map(|o| (o.output, o.input)).collect();
    for (device, before) in [(a.device_id, &a_all), (b.device_id, &b_all)] {
        if before.iter().all(|p| p.bound.is_empty()) {
            continue;
        }
        let now = device_points(ctx, device).await?;
        for p in before {
            for e in &p.bound {
                let (here, there) = ((p.device_id, p.binding_id), (e.device_id, e.binding_id));
                let (output, input) = if p.provider { (here, there) } else { (there, here) };
                let still = now.iter().any(|n| n.binding_id == p.binding_id && n.is_bound_to(e.device_id, e.binding_id));
                if !still && !seen.contains(&(output, input)) {
                    seen.push((output, input));
                    undo.push(connect_call(output, input, &class_of(e, p)));
                    dropped.push(format!("{} from {}->{}", label(&names, p), names.name(e.device_id), e.name));
                }
            }
        }
    }
    // The light of a button last: an old connection that comes back changes it once more.
    undo.extend(led::after(ctx, &names, &lights).await);
    Ok(json!({ "connected": true, "sent": plan, "undo": undo, "dropped": dropped }))
}

/// The `connect` call that joins an output to an input.
fn connect_call(output: (i64, i64), input: (i64, i64), class: &str) -> Value {
    json!({ "op": "connect", "args": {
        "device": output.0, "binding": output.1, "to_device": input.0, "to_binding": input.1, "class": class,
    }})
}

/// `connect_many`, `disconnect_many`: the same call for a list. Every entry is checked
/// before the first one is sent, so a mistake in the list changes nothing. The first one
/// that fails stops the rest, and the answer says how far it came.
///
pub async fn many(ctx: &Ctx, args: &Args, join: bool) -> AreaResult {
    let key = if join { "pairs" } else { "points" };
    let list = args.value(key)?.as_array().filter(|l| !l.is_empty()).cloned().ok_or_else(|| {
        AreaError::bad_request(format!("\"{key}\" is a list with at least one entry."))
    })?;
    let dry_run = args.bool_or("dry_run", false)?;
    let one = |entry: &Value, dry: bool| {
        let mut entry = entry.clone();
        if let Some(o) = entry.as_object_mut() {
            o.insert("dry_run".into(), json!(dry));
        }
        Args::new(entry)
    };
    let mut plans = Vec::with_capacity(list.len());
    for (i, entry) in list.iter().enumerate() {
        let a = one(entry, true);
        let r = if join { connect(ctx, &a).await } else { disconnect(ctx, &a).await };
        plans.push(r.map_err(|e| numbered(e, i, list.len(), "Nothing was changed."))?);
    }
    // Two outputs for one input in the same list: the second would undo the first.
    if join {
        let mut inputs = std::collections::HashSet::new();
        for (i, p) in plans.iter().enumerate() {
            let q = &p["would_send"]["params"];
            if !inputs.insert((q["idconsumerdevice"].as_i64(), q["idconsumerbinding"].as_i64())) {
                let input = p["would_send"]["input"].as_str().unwrap_or("this input");
                let e = AreaError::bad_request(format!("\"{input}\" is in the list twice. An input takes one output."));
                return Err(numbered(e, i, list.len(), "Nothing was changed."));
            }
        }
    }
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plans }));
    }
    let mut done = Vec::with_capacity(list.len());
    let mut undo: Vec<Value> = Vec::new();
    for (i, entry) in list.iter().enumerate() {
        let a = one(entry, false);
        let r = if join { connect(ctx, &a).await } else { disconnect(ctx, &a).await };
        match r {
            Ok(v) => {
                // Taken back in the opposite order.
                undo.splice(0..0, v["undo"].as_array().cloned().unwrap_or_default());
                done.push(v);
            }
            Err(e) => {
                let e = numbered(e, i, list.len(), &format!("{i} were done before it, the rest was not tried."));
                return Err(e.with_detail(json!({ "done": done, "undo": led::lamps_last(undo) })));
            }
        }
        ctx.emit(KEY, "progress", json!({ "what": key, "done": i + 1, "of": list.len() }));
    }
    Ok(json!({ "done": done.len(), "results": done, "undo": led::lamps_last(undo) }))
}

fn numbered(mut e: AreaError, i: usize, of: usize, then: &str) -> AreaError {
    if of > 1 {
        e.message = format!("Number {} of {of}: {} {then}", i + 1, e.message);
    }
    e
}

// ---------------------------------------------------------------------------- disconnect

/// `disconnect`: remove a connection. Give one end; when that end is an output joined to
/// several inputs, also say which input (`from_device`, `from_binding`) or `all: true`.
///
/// Sends `RemoveBinding` for the input side of each connection.
pub async fn disconnect(ctx: &Ctx, args: &Args) -> AreaResult {
    let (dev, bind) = (args.i64("device")?, args.i64("binding")?);
    let other = match (args.opt_i64("from_device")?, args.opt_i64("from_binding")?) {
        (Some(d), Some(b)) => Some((d, b)),
        (None, None) => None,
        _ => return Err(AreaError::bad_request("Give both from_device and from_binding, or neither.")),
    };
    let all = args.bool_or("all", false)?;
    let dry_run = args.bool_or("dry_run", false)?;

    let items = ctx.items().await?;
    let names = Names::new(&items);
    let (point, _) = one_point(ctx, dev, bind).await?;
    if point.bound.is_empty() {
        return Err(AreaError::conflict(format!(
            "\"{}\" is not connected to anything.",
            label(&names, &point)
        )));
    }
    let ends: Vec<&model::End> = match other {
        Some((d, b)) => {
            let hit: Vec<&model::End> = point
                .bound
                .iter()
                .filter(|e| e.device_id == d && e.binding_id == b)
                .collect();
            if hit.is_empty() {
                return Err(AreaError::not_found(format!(
                    "\"{}\" is not connected to point {b} of \"{}\".",
                    label(&names, &point),
                    names.name(d)
                )));
            }
            hit
        }
        None if point.bound.len() == 1 || all => point.bound.iter().collect(),
        None => {
            return Err(AreaError::bad_request(format!(
                "\"{}\" has {} connections. Say which one to remove, or all of them.",
                label(&names, &point),
                point.bound.len()
            )))
        }
    };

    // One RemoveBinding per connection, always named from its input (consumer) side.
    struct Cut {
        consumer: (i64, i64),
        provider: (i64, i64),
        class: String,
        text: String,
    }
    let mut cuts: Vec<Cut> = Vec::new();
    for e in &ends {
        let class = e
            .classes
            .first()
            .cloned()
            .or_else(|| point.classes.first().map(|c| c.class.clone()))
            .ok_or_else(|| {
                AreaError::internal(format!(
                    "The Director did not say how \"{}\" is connected, so it cannot be removed safely.",
                    label(&names, &point)
                ))
            })?;
        let here = (point.device_id, point.binding_id);
        let there = (e.device_id, e.binding_id);
        let (consumer, provider) = if point.provider { (there, here) } else { (here, there) };
        cuts.push(Cut {
            consumer,
            provider,
            class,
            text: format!("{} <-> {}->{}", label(&names, &point), names.name(e.device_id), e.name),
        });
    }
    let plan: Vec<Value> = cuts
        .iter()
        .map(|c| {
            json!({
                "method": "RemoveBinding",
                "params": { "idconsumerdevice": c.consumer.0, "idconsumerbinding": c.consumer.1, "class": c.class },
                "connection": c.text,
            })
        })
        .collect();
    let mut undo: Vec<Value> = cuts.iter().map(|c| connect_call(c.provider, c.consumer, &c.class)).collect();
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan, "undo": undo }));
    }

    for c in &cuts {
        for call in led::kept(ctx, &names, &c.class, [c.provider, c.consumer]).await {
            if !undo.contains(&call) {
                undo.push(call);
            }
        }
    }
    let d = ctx.director().await?;
    let mut failed: Vec<String> = Vec::new();
    for c in &cuts {
        d.remove_binding(c.consumer.0, c.consumer.1, &c.class).await?.check()?;
        let mut gone = false;
        for attempt in 0..READ_BACK_TRIES {
            if attempt > 0 {
                tokio::time::sleep(READ_BACK_PAUSE).await;
            }
            let now = device_points(ctx, c.consumer.0).await?;
            let still = now
                .iter()
                .any(|p| p.binding_id == c.consumer.1 && p.is_bound_to(c.provider.0, c.provider.1));
            if !still {
                gone = true;
                break;
            }
        }
        if !gone {
            failed.push(c.text.clone());
        }
    }
    changed(ctx, "disconnect", json!(plan));
    if !failed.is_empty() {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the request, but this connection is still there: {}.",
            failed.join("; ")
        ))
        .with_detail(json!(plan)));
    }
    Ok(json!({ "disconnected": cuts.len(), "sent": plan, "undo": undo }))
}

// ---------------------------------------------------------------------------- network

async fn device_entries(ctx: &Ctx, device: i64) -> AreaResult<Vec<NetEntry>> {
    let reply = ctx
        .director()
        .await?
        .get_network_bindings_by_device(device)
        .await?
        .check()?;
    Ok(model::net_entries(&reply.root, Some(device)))
}

/// True when the device really has this network connection point: the Director lists an
/// address entry or a network link for it.
async fn has_network_port(ctx: &Ctx, device: i64, binding: i64, entries: &[NetEntry]) -> AreaResult<bool> {
    if entries.iter().any(|e| e.binding_id == binding) {
        return Ok(true);
    }
    let reply = ctx
        .director()
        .await?
        .get_network_connections_by_device(device)
        .await?
        .check()?;
    Ok(model::net_conns(&reply.root)
        .iter()
        .any(|c| c.device_id == Some(device) && c.binding_id == Some(binding)))
}

/// Whether an address can be one of this sort, said in words when it cannot. Asked by the screen
/// before it sends anything, so a slip of the finger is never an error of the controller.
pub fn check_address(address_type: i64, address: &str) -> Result<(), AreaError> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_');
    match address_type {
        address_type::IP | address_type::HOSTNAME | address_type::SSL | address_type::SSL_HOSTNAME => {
            let is_ip = address.parse::<std::net::IpAddr>().is_ok();
            let is_host = !address.is_empty()
                && address.len() <= 253
                && address.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
                && address.chars().any(|c| c.is_ascii_alphabetic());
            if is_ip || is_host {
                Ok(())
            } else {
                Err(AreaError::bad_request(format!(
                    "\"{address}\" is not an IP address or a host name."
                )))
            }
        }
        // The controller takes an IP address here and then never connects.
        address_type::SDDP if address.parse::<std::net::IpAddr>().is_ok() => Err(AreaError::bad_request(format!(
            "\"{address}\" is an IP address. A discovered device is found by the unique name it announces; leave the type out to use the address."
        ))),
        address_type::SDDP => {
            if !address.is_empty() && address.chars().all(plain) {
                Ok(())
            } else {
                Err(AreaError::bad_request("The unique id of the discovered device is needed."))
            }
        }
        address_type::ZIGBEE => {
            if address.len() == 16 && address.chars().all(|c| c.is_ascii_hexdigit()) {
                Ok(())
            } else {
                Err(AreaError::bad_request(
                    "A Zigbee address is 16 characters: digits and the letters a to f.",
                ))
            }
        }
        // Composer takes it apart at the colons: the second part is the mesh, the third the node, which
        // it shows as "Node ID: 0x..". With fewer parts it is no address for it.
        address_type::ZWAVE => {
            let parts: Vec<&str> = address.split(':').collect();
            let hex = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit());
            if address.chars().all(plain) && parts.len() >= 3 && parts.iter().all(|p| !p.is_empty()) && hex(parts[2]) {
                Ok(())
            } else {
                Err(AreaError::bad_request(format!(
                    "\"{address}\" is not a Z-Wave address. It has three parts with a colon between them: the kind, the mesh and the node. The node is digits and the letters a to f."
                )))
            }
        }
        _ => Err(AreaError::bad_request(
            "The address type is 1 (discovered device), 2 (IP address), 3 (Zigbee), 4 (host name), 5 (IP address over SSL), 6 (host name over SSL) or 8 (Z-Wave). Leave it out and it is worked out.",
        )),
    }
}

/// `network_set`: give a device its network address.
///
/// Sends `AddNetworkBinding` the way real Composer does for a typed address (captured
/// 2026-12-23): `idDevice`, and in `searchtypes` every kind the driver looks for. The unique
/// id of a discovered device goes with its one `searchtype`, as proven on 4.3.0. The address
/// type numbers are the ones `GetNetworkBindings` reports.
pub async fn network_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let binding = args.i64("binding")?;
    let address = args.str("address")?.trim().to_string();
    let asked = args.opt_i64("type")?;
    let search_type = args.str_or("search_type", "")?.trim().to_string();
    let dry_run = args.bool_or("dry_run", false)?;

    let items = ctx.items().await?;
    let names = Names::new(&items);
    if names.get(device).is_none() {
        return Err(AreaError::not_found(format!("There is no item {device} in the project.")));
    }
    let before = device_entries(ctx, device).await?;
    // Which sort of address this is follows from the text and from what the device has now, so a device
    // that is reached over SSL stays so. Only a discovered device's unique id has to be named as such.
    let now = before.iter().find(|e| e.binding_id == binding).map_or(address_type::IP, |e| e.address_type);
    let atype = match asked {
        Some(n @ (address_type::SDDP | address_type::ZIGBEE | address_type::ZWAVE)) => n,
        Some(n) => address_type::typed(n, &address),
        None => address_type::typed(now, &address),
    };
    // An address that a device had is given back as it was, whatever it looks like.
    if !args.bool_or("back", false)? {
        check_address(atype, &address)?;
    }
    if !has_network_port(ctx, device, binding, &before).await? {
        return Err(AreaError::not_found(format!(
            "\"{}\" has no network connection point {binding}.",
            names.name(device)
        )));
    }

    let old = before.iter().find(|e| e.binding_id == binding && e.identified());
    let undo = vec![match old {
        Some(e) => set_call(e),
        None => json!({ "op": "network_clear", "args": { "device": device, "binding": binding } }),
    }];
    let kinds = if atype == address_type::SDDP { None } else { Some(types_xml(&search_types(ctx, device).await?)) };
    let plan = json!({
        "method": "AddNetworkBinding",
        "params": match &kinds {
            Some(t) => json!({ "idDevice": device, "networkbindingid": binding, "type": atype, "address": address, "searchtypes": t }),
            None => json!({ "iddevice": device, "networkbindingid": binding, "type": atype, "address": address, "searchtype": search_type }),
        },
        "device": names.name(device),
        "before": old.map(|e| e.address().to_string()),
    });
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan, "undo": undo }));
    }

    match kinds {
        Some(t) => {
            ctx.call("AddNetworkBinding", &[Param::number("idDevice", device), Param::number("networkbindingid", binding), Param::number("type", atype), Param::string("address", address.as_str()), Param::raw("searchtypes", t)]).await?;
        }
        None => {
            ctx.director().await?.add_network_binding(device, binding, atype, &address, &search_type).await?.check()?;
        }
    }

    let mut proof = false;
    for attempt in 0..READ_BACK_TRIES {
        if attempt > 0 {
            tokio::time::sleep(READ_BACK_PAUSE).await;
        }
        let now = device_entries(ctx, device).await?;
        if now
            .iter()
            .any(|e| e.binding_id == binding && holds(e, &address))
        {
            proof = true;
            break;
        }
    }
    changed(ctx, "network_set", plan.clone());
    if !proof {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the address, but \"{}\" still does not show {address}.",
            names.name(device)
        ))
        .with_detail(plan));
    }
    Ok(json!({ "set": true, "sent": plan, "undo": undo }))
}

/// The entry carries this address: as its IP or ZigBee address, or as its unique id (a
/// discovered device can have both).
fn holds(e: &NetEntry, address: &str) -> bool {
    e.addr.eq_ignore_ascii_case(address) || e.uuid.eq_ignore_ascii_case(address)
}

/// The `network_set` call that gives a device back the address it has now.
fn set_call(e: &NetEntry) -> Value {
    let by_id = e.address_type == address_type::SDDP && !e.uuid.is_empty();
    json!({ "op": "network_set", "args": {
        "device": e.device_id, "binding": e.binding_id, "type": e.address_type,
        "address": if by_id { e.uuid.as_str() } else { e.address() }, "search_type": e.ssdp_type, "back": true,
    }})
}

async fn clear_one(ctx: &Ctx, device: i64, binding: i64) -> AreaResult<bool> {
    ctx.director()
        .await?
        .remove_network_binding(device, binding)
        .await?
        .check()?;
    for attempt in 0..READ_BACK_TRIES {
        if attempt > 0 {
            tokio::time::sleep(READ_BACK_PAUSE).await;
        }
        let now = device_entries(ctx, device).await?;
        if !now.iter().any(|e| e.binding_id == binding && e.identified()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `network_clear`: take a device's network address away (Composer: Disconnect).
///
/// Sends `RemoveNetworkBinding`.
pub async fn network_clear(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let binding = args.i64("binding")?;
    let dry_run = args.bool_or("dry_run", false)?;

    let items = ctx.items().await?;
    let names = Names::new(&items);
    let before = device_entries(ctx, device).await?;
    let entry = before
        .iter()
        .find(|e| e.binding_id == binding && e.identified())
        .ok_or_else(|| {
            AreaError::conflict(format!(
                "\"{}\" has no network address on connection point {binding}.",
                names.name(device)
            ))
        })?;
    let plan = json!({
        "method": "RemoveNetworkBinding",
        "params": { "iddevice": device, "networkbindingid": binding },
        "device": names.name(device),
        "address": entry.address(),
    });
    let undo = vec![set_call(entry)];
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan, "undo": undo }));
    }
    let gone = clear_one(ctx, device, binding).await?;
    changed(ctx, "network_clear", plan.clone());
    if !gone {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the request, but \"{}\" still has its address.",
            names.name(device)
        ))
        .with_detail(plan));
    }
    Ok(json!({ "cleared": true, "sent": plan, "undo": undo }))
}

/// `network_clear_all`: take the address away from every device of one network (Composer:
/// Disconnect All IP / ZigBee / Z-Wave). `expect` must be the number of addresses the
/// caller saw, so a stale screen can never clear more than was shown.
///
/// Sends `RemoveNetworkBinding` once per device.
pub async fn network_clear_all(ctx: &Ctx, args: &Args) -> AreaResult {
    let network = args.str("network")?.trim().to_ascii_lowercase();
    if !matches!(network.as_str(), "ip" | "zigbee" | "zwave") {
        return Err(AreaError::bad_request("The network is ip, zigbee or zwave."));
    }
    let expect = args.i64("expect")?;
    let dry_run = args.bool_or("dry_run", false)?;

    ctx.invalidate(CACHE);
    let listing = crate::net::network(ctx, true).await?;
    // What the entries were, to give every device its address back.
    let undo: Vec<Value> = crate::net::entries(ctx)
        .await?
        .iter()
        .filter(|e| model::network_kind(e.address_type) == network && e.identified())
        .map(set_call)
        .collect();
    let targets: Vec<(i64, i64, String, String)> = listing["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter(|r| r["network"] == json!(network) && r["identified"] == json!(true))
                .map(|r| {
                    (
                        r["device_id"].as_i64().unwrap_or(0),
                        r["binding_id"].as_i64().unwrap_or(0),
                        r["device_name"].as_str().unwrap_or("").to_string(),
                        r["address"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if targets.len() as i64 != expect {
        return Err(AreaError::conflict(format!(
            "The project now has {} on this network, not {expect}. Read the list again and decide again.",
            if targets.len() == 1 { "1 address".to_string() } else { format!("{} addresses", targets.len()) }
        )));
    }
    let plan: Vec<Value> = targets
        .iter()
        .map(|(device, binding, name, address)| {
            json!({
                "method": "RemoveNetworkBinding",
                "params": { "iddevice": device, "networkbindingid": binding },
                "device": name,
                "address": address,
            })
        })
        .collect();
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan, "undo": undo }));
    }
    let mut failed: Vec<String> = Vec::new();
    for (i, (device, binding, name, _)) in targets.iter().enumerate() {
        match clear_one(ctx, *device, *binding).await {
            Ok(true) => {}
            Ok(false) => failed.push(name.clone()),
            Err(e) => {
                changed(ctx, "network_clear_all", json!(plan));
                return Err(e);
            }
        }
        ctx.emit(KEY, "progress", json!({ "what": "network_clear_all", "done": i + 1, "of": targets.len() }));
    }
    changed(ctx, "network_clear_all", json!(plan));
    if !failed.is_empty() {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the requests, but these devices still have their address: {}.",
            failed.join(", ")
        )));
    }
    Ok(json!({ "cleared": targets.len(), "sent": plan, "undo": undo }))
}

/// The kinds of device a driver looks for (`search_types` of its file), in the order the file has them.
async fn search_types(ctx: &Ctx, device: i64) -> AreaResult<Vec<String>> {
    let reply = ctx.director().await?.get_item(device).await?.check()?;
    let mut out: Vec<String> = Vec::new();
    let several = reply.root.iter("search_types").flat_map(|s| s.children_named("type"));
    for e in several.chain(reply.root.iter("search_type")) {
        let t = e.text.trim();
        if !t.is_empty() && !out.iter().any(|o| o == t) {
            out.push(t.to_string());
        }
    }
    Ok(out)
}

/// `<search_types>` with these in it, the way Composer sends them.
fn types_xml(types: &[String]) -> String {
    if types.is_empty() {
        return "<search_types />".to_string();
    }
    let inner: String = types.iter().map(|t| format!("<type>{}</type>", c4_ctx::c4_core::xml::esc(t))).collect();
    format!("<search_types>{inner}</search_types>")
}

/// How long the Director may take to say that it waits. It answers within milliseconds.
const WAITS_WITHIN: Duration = Duration::from_secs(4);

/// The event with this name about this device, or `false` when none comes in time.
async fn heard(events: &mut tokio::sync::broadcast::Receiver<c4_ctx::c4_core::Event>, name: &str, device: i64) -> bool {
    use tokio::sync::broadcast::error::RecvError;
    let wait = async {
        loop {
            match events.recv().await {
                Ok(e) if e.name == name && e.device_id() == Some(device) => return true,
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return false,
            }
        }
    };
    tokio::time::timeout(WAITS_WITHIN, wait).await.unwrap_or(false)
}

/// Which network connection point of a device is meant: the one that was named, else its first.
async fn network_point(ctx: &Ctx, names: &Names<'_>, device: i64, asked: Option<i64>) -> AreaResult<NetEntry> {
    let entries = device_entries(ctx, device).await?;
    entries
        .into_iter()
        .find(|e| asked.is_none_or(|b| b == e.binding_id))
        .ok_or_else(|| AreaError::not_found(format!("The controller lists no network address for \"{}\", so there is nothing to identify.", names.name(device))))
}

/// `identify`: ask the Director to wait for this device to announce itself (press its
/// identify button), which gives it its address. One call per click, never in a loop.
///
/// Sends `IdentifyDevice` the way real Composer does (captured 2026-12-23): the device, the
/// first kind its driver looks for, the other kinds, and the connection point. With the device
/// alone the Director answers success and does nothing at all. That it really waits it says
/// itself, with `OnDevicePreIdentify`; without that this is an error.
pub async fn identify(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let dry_run = args.bool_or("dry_run", false)?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    if names.get(device).is_none() {
        return Err(AreaError::not_found(format!("There is no item {device} in the project.")));
    }
    let entry = network_point(ctx, &names, device, args.opt_i64("binding")?).await?;
    let types = search_types(ctx, device).await?;
    let first = types.first().cloned().unwrap_or_default();
    let rest = types_xml(types.get(1..).unwrap_or(&[]));
    let plan = json!({ "method": "IdentifyDevice", "params": { "iddevice": device, "type": first, "types": rest, "idbinding": entry.binding_id }, "device": names.name(device) });
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan }));
    }
    let mut events = ctx.events();
    ctx.director().await?.identify_device(device, &first, &rest, entry.binding_id).await?.check()?;
    if !heard(&mut events, "OnDevicePreIdentify", device).await {
        return Err(AreaError::not_confirmed(format!(
            "The controller took the request, but did not say that it waits for \"{}\". Try again, or type the address with Set address.",
            names.name(device)
        ))
        .with_detail(plan));
    }
    Ok(json!({ "waiting": true, "confirmed": true, "sent": plan }))
}

/// `identify_cancel`: stop waiting for a device to announce itself.
///
/// Sends `CancelIdentify` as captured from real Composer: the device, every kind its driver
/// looks for, and the sort of address. The Director says `OnDeviceCancelIdentify` when it let go.
pub async fn identify_cancel(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let dry_run = args.bool_or("dry_run", false)?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let entry = network_point(ctx, &names, device, args.opt_i64("binding")?).await?;
    let types = types_xml(&search_types(ctx, device).await?);
    let plan = json!({ "method": "CancelIdentify", "params": { "iddevice": device, "types": types, "addresstype": entry.address_type } });
    if dry_run {
        return Ok(json!({ "dry_run": true, "would_send": plan }));
    }
    let mut events = ctx.events();
    ctx.director().await?.cancel_identify(device, &types, entry.address_type).await?.check()?;
    let confirmed = heard(&mut events, "OnDeviceCancelIdentify", device).await;
    Ok(json!({ "cancelled": true, "confirmed": confirmed, "sent": plan }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked_before_anything_is_sent() {
        assert!(check_address(address_type::IP, "192.0.2.10").is_ok());
        assert!(check_address(address_type::IP, "2001:db8::1").is_ok());
        assert!(check_address(address_type::IP, "amp.example.net").is_ok());
        assert!(check_address(address_type::IP, "").is_err());
        assert!(check_address(address_type::IP, "192.0.2").is_err());
        assert!(check_address(address_type::IP, "not an address").is_err());
        assert!(check_address(address_type::SDDP, "example-uuid:01").is_ok());
        assert!(check_address(address_type::SDDP, "").is_err());
        assert!(check_address(address_type::SDDP, "192.0.2.10").is_err());
        assert!(check_address(address_type::ZIGBEE, "000fff0000000001").is_ok());
        assert!(check_address(address_type::ZIGBEE, "000fff").is_err());
        assert!(check_address(9, "192.0.2.10").is_err());
        assert!(check_address(address_type::ZWAVE, "zwave:0a1b2c3d:1f").is_ok());
        assert!(check_address(address_type::ZWAVE, "zwave:0a1b2c3d:05:1").is_ok());
        for wrong in ["", "xx", "05", "zwave:05", "zwave::05", "zwave:0a1b2c3d:", "zwave:0a1b2c3d:xx", "zwave 0a1b 05"] {
            assert!(check_address(address_type::ZWAVE, wrong).unwrap_err().message.contains("three parts"), "{wrong}");
        }
    }
}
