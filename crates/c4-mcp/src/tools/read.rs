//! Connections and devices: bindings, network, driver facts, device state, commands.

use super::{body_json, director, format_param, name_arg, read_reply, tool, wants_xml, write_reply, Proof};
use crate::schema::{bool_, int, str_, P};
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{decode, Director, Element, Response};
use c4_ctx::{json, AreaError, AreaResult, Args};

fn binding_format() -> P {
    str_(
        "format",
        "rows (default): one decoded row per connection point with what it is connected to. json / xml: the Director's reply.",
    )
    .default("rows")
    .one_of(&["rows", "json", "xml"])
}

#[derive(Clone, Copy, PartialEq)]
enum BindFmt {
    Rows,
    Json,
    Xml,
}

fn binding_fmt(a: &Args) -> AreaResult<BindFmt> {
    match a.str_or("format", "rows")?.trim().to_ascii_lowercase().as_str() {
        "rows" | "" => Ok(BindFmt::Rows),
        "json" => Ok(BindFmt::Json),
        "xml" | "raw" => Ok(BindFmt::Xml),
        other => Err(AreaError::bad_request(format!(
            "argument 'format' must be rows, json or xml, not '{other}'"
        ))),
    }
}

fn binding_reply(r: Response, fmt: BindFmt) -> ToolResult {
    let r = r.check()?;
    Ok(match fmt {
        BindFmt::Xml => Out::Text(r.raw),
        BindFmt::Json => Out::Json(body_json(&r)),
        BindFmt::Rows => {
            let rows = decode::bindings(&r.root);
            Out::Json(json!({ "total": rows.len(), "bindings": rows }))
        }
    })
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        // ------------------------------------------------------------ connections
        tool!(
            "all_bindings",
            "connections",
            Read,
            "Every connection",
            "Every connection (binding) in the project in one reply. Large on a real project; device_bindings is the per-device form.",
            [binding_format()],
            all_bindings
        ),
        tool!(
            "device_bindings",
            "connections",
            Read,
            "One device's connections",
            "One device's connections (bindings): both what it provides and what it consumes, with the classes each offers and what each is connected to.",
            [int("iddevice", "Item id of the device").req(), binding_format()],
            device_bindings
        ),
        tool!(
            "bindings_by_type",
            "connections",
            Read,
            "Connections of one type",
            "Bindings of one numeric type (as in <binding><type>). The Director returns one side per call: consumer bindings by default, provider bindings with provider_side=true.",
            [
                int("binding_type", "Binding type number").req(),
                bool_("provider_side", "true = the provider side").default(false),
                binding_format(),
            ],
            bindings_by_type
        ),
        tool!(
            "connections_by_class",
            "connections",
            Read,
            "Connections of one class",
            "All bindings of one class name exactly as the drivers spell it (BUTTON_LINK, AUDIO_SELECTION, VIDEO_SELECTION, IR_OUT, HDMI, ...). The Director returns one side per call: consumer bindings by default, provider bindings with provider_side=true.",
            [
                str_("bind_class", "Class name").default("BUTTON_LINK"),
                bool_("provider_side", "true = the provider side").default(false),
                binding_format(),
            ],
            connections_by_class
        ),
        tool!(
            "find_network_binding",
            "connections",
            Read,
            "Find a network binding",
            "Which device a discovered thing is bound to: look up by SDDP uuid or by IP address.",
            [
                str_("uuid", "SDDP uuid").default(""),
                str_("address", "IP address").default(""),
                format_param(),
            ],
            find_network_binding
        ),
        tool!(
            "network_connections",
            "connections",
            Read,
            "Network connections",
            "Network connections of the whole project (IP and serial device wiring, with addresses). device_network is the per-device form.",
            [format_param()],
            network_connections
        ),
        tool!(
            "device_network",
            "connections",
            Read,
            "One device's network wiring",
            "One device's network connections and network bindings (its IP or serial end-point).",
            [int("iddevice", "Item id of the device").req(), format_param()],
            device_network
        ),
        tool!(
            "add_binding",
            "connections",
            Write,
            "Connect two devices",
            "Create a connection (binding) between a provider binding and a consumer binding. device_bindings shows the binding ids and classes of each device. The wire shape is from a real Composer capture, but a read-back has never been completed: the one live try (a BUTTON_LINK on the lab) hung the controller. Use with care on a real system.",
            [
                int("prov_dev", "Device id of the provider (output) side").req(),
                int("prov_bind", "Binding id on the provider").req(),
                int("cons_dev", "Device id of the consumer (input) side").req(),
                int("cons_bind", "Binding id on the consumer").req(),
                str_("bindclass", "Class both sides offer, exactly as spelled").req(),
            ],
            add_binding
        )
        .untested(),
        tool!(
            "remove_binding",
            "connections",
            Write,
            "Disconnect",
            "Remove a connection (binding). id_device / id_binding are the CONSUMER side of the connection. The wire names come from the Director's own handler, not from a completed round trip.",
            [
                int("id_device", "Device id of the consumer side").req(),
                int("id_binding", "Binding id on the consumer").req(),
                str_("binding_class", "Class of the connection").req(),
            ],
            remove_binding
        )
        .destructive()
        .untested(),
        // ------------------------------------------------------------ devices
        tool!(
            "send_device_command",
            "devices",
            Control,
            "Send a command to a device",
            "Send a driver command to a device or agent now (SendToDevice): the control primitive. iddevice = item id from list_items (usually the proxy row). command = for example ON, OFF, SET_LEVEL, or a read such as GET_ENDPOINT_LIST; driver_info lists what a driver has. params_xml holds the parameters, each as <param><name>LEVEL</name><value type=\"INTEGER\"><static>50</static></value></param>. Never guess a command name: an unknown one is accepted and ignored.",
            [
                int("iddevice", "Item id of the device or agent").req(),
                str_("command", "Command name exactly as the driver spells it").req(),
                str_("params_xml", "The <param> elements of the command").default(""),
                bool_("wait_async", "Send as SendToDeviceAsync: the device's answer then arrives as an OnDataToUI event (watch_events). A command to a room always goes this way").default(false),
                format_param(),
            ],
            send_device_command
        ),
        tool!(
            "identify_device",
            "devices",
            Control,
            "Identify a device",
            "Composer's Identify for a device: the controller waits until somebody presses the identify button on it, and then takes its address. One call per request, never in a loop. connections/identify_cancel stops it.",
            [int("iddevice", "Item id of the device").req()],
            identify_device
        )
        .untested(),
        tool!(
            "device_state",
            "devices",
            Read,
            "A device's saved state",
            "A device's or agent's saved state blob (for example every scene of the Advanced Lighting agent). An empty reply means the device keeps no state.",
            [int("iddevice", "Item id of the device or agent").req(), format_param()],
            device_state
        ),
        tool!(
            "driver_info",
            "devices",
            Read,
            "What a driver offers",
            "What a driver file used by the project offers: its commands with their parameters, connections, events, properties (the <devicedata>). driver_file is the full file name, for example 'light_v2.c4i'; list_items shows each item's driver file.",
            [str_("driver_file", "Full driver file name").req(), format_param()],
            driver_info
        ),
        tool!(
            "devices_by_driver",
            "devices",
            Read,
            "Devices made from a driver",
            "Every device in the project made from one driver file, with its room. '.c4i' is added when the name has no extension.",
            [str_("driver_file", "Driver file name").req(), format_param()],
            devices_by_driver
        ),
        tool!(
            "devices_by_interface",
            "devices",
            Read,
            "Devices by interface",
            "Device ids that implement a Director interface GUID (default: the System Manager one).",
            [
                str_("guid", "Interface GUID").default(Director::SYSMAN_INTERFACE_GUID),
                format_param(),
            ],
            devices_by_interface
        ),
        tool!(
            "memory_usage",
            "devices",
            Read,
            "Memory use",
            "The Director's memory report; pass a device id for that driver's memory use instead.",
            [int("iddevice", "Device id; 0 = the Director itself").default(0), format_param()],
            memory_usage
        ),
        tool!(
            "discovered_devices",
            "devices",
            Read,
            "Devices the controller discovered",
            "Devices the controller has discovered by itself (Composer's Discovered tab): SDDP, SSDP and physical devices.",
            [format_param()],
            discovered_devices
        ),
        tool!(
            "list_timers",
            "devices",
            Read,
            "Timers",
            "All project timers (the Timer agent's entries).",
            [format_param()],
            list_timers
        ),
    ]
}

async fn all_bindings(s: &Server, a: &Args) -> ToolResult {
    let fmt = binding_fmt(a)?;
    binding_reply(director(s).await?.get_bindings().await?, fmt)
}

async fn device_bindings(s: &Server, a: &Args) -> ToolResult {
    let (id, fmt) = (a.i64("iddevice")?, binding_fmt(a)?);
    binding_reply(director(s).await?.get_bindings_by_device(id).await?, fmt)
}

async fn bindings_by_type(s: &Server, a: &Args) -> ToolResult {
    let (t, prov, fmt) = (a.i64("binding_type")?, a.bool_or("provider_side", false)?, binding_fmt(a)?);
    binding_reply(director(s).await?.get_bindings_by_type(t, prov.then_some(true)).await?, fmt)
}

async fn connections_by_class(s: &Server, a: &Args) -> ToolResult {
    let class = a.str_or("bind_class", "BUTTON_LINK")?.trim().to_string();
    let (prov, fmt) = (a.bool_or("provider_side", false)?, binding_fmt(a)?);
    if class.is_empty() {
        return Err(AreaError::bad_request("argument 'bind_class' may not be empty"));
    }
    binding_reply(director(s).await?.get_bindings_by_class(&class, prov.then_some(true)).await?, fmt)
}

async fn find_network_binding(s: &Server, a: &Args) -> ToolResult {
    let (uuid, address, xml) = (a.str_or("uuid", "")?.trim(), a.str_or("address", "")?.trim(), wants_xml(a)?);
    if uuid.is_empty() && address.is_empty() {
        return Err(AreaError::bad_request("Give a 'uuid' or an 'address' to look up."));
    }
    read_reply(
        director(s)
            .await?
            .find_network_binding(Some(uuid), Some(address))
            .await?,
        xml,
    )
}

async fn network_connections(s: &Server, a: &Args) -> ToolResult {
    let xml = wants_xml(a)?;
    read_reply(director(s).await?.get_network_connections().await?, xml)
}

async fn device_network(s: &Server, a: &Args) -> ToolResult {
    let (id, xml) = (a.i64("iddevice")?, wants_xml(a)?);
    let d = director(s).await?;
    let connections = d.get_network_connections_by_device(id).await?.check()?;
    let bindings = d.get_network_bindings_by_device(id).await?.check()?;
    Ok(Out::Json(if xml {
        json!({ "connections": connections.raw, "bindings": bindings.raw })
    } else {
        json!({ "connections": body_json(&connections), "bindings": body_json(&bindings) })
    }))
}

async fn device_bindings_now(d: &Director, id: i64) -> AreaResult<Vec<decode::Binding>> {
    Ok(decode::bindings(&d.get_bindings_by_device(id).await?.check()?.root))
}

fn classes_of(b: &decode::Binding) -> Vec<&str> {
    b.classes.iter().map(|c| c.class.as_str()).collect()
}

async fn add_binding(s: &Server, a: &Args) -> ToolResult {
    let (pd, pb, cd, cb) = (a.i64("prov_dev")?, a.i64("prov_bind")?, a.i64("cons_dev")?, a.i64("cons_bind")?);
    let class = name_arg(a, "bindclass")?.trim();
    let d = director(s).await?;
    // Both ends must exist and offer the class: a connection the Director cannot make is
    // exactly what must never be sent.
    let prov = device_bindings_now(&d, pd).await?;
    let cons = device_bindings_now(&d, cd).await?;
    let p = prov
        .iter()
        .find(|b| b.binding_id == pb && b.provider)
        .ok_or_else(|| AreaError::not_found(format!("Device {pd} has no provider binding {pb}. device_bindings shows its bindings.")))?;
    let c = cons
        .iter()
        .find(|b| b.binding_id == cb && !b.provider)
        .ok_or_else(|| AreaError::not_found(format!("Device {cd} has no consumer binding {cb}. device_bindings shows its bindings.")))?;
    for (side, b) in [("provider", p), ("consumer", c)] {
        if !classes_of(b).contains(&class) {
            return Err(AreaError::bad_request(format!(
                "The {side} binding '{}' does not offer class '{class}'. It offers: {}.",
                b.name,
                classes_of(b).join(", ")
            )));
        }
    }
    if c.bound.iter().any(|e| e.device_id == pd && e.binding_id == pb) {
        return Err(AreaError::conflict("These two bindings are already connected."));
    }
    let r = d.add_binding(pd, pb, cd, cb, class).await?.check()?;
    let now = device_bindings_now(&d, cd).await?;
    let made = now
        .iter()
        .find(|b| b.binding_id == cb && !b.provider)
        .is_some_and(|b| b.bound.iter().any(|e| e.device_id == pd && e.binding_id == pb));
    let proof = if made {
        Proof::yes(format!("Binding {cb} of device {cd} reads back connected to binding {pb} of device {pd}."))
    } else {
        Proof::no(format!(
            "The Director accepted the call, but binding {cb} of device {cd} is not connected to binding {pb} of device {pd}."
        ))
    };
    write_reply(&r, None, proof, json!({}))
}

async fn remove_binding(s: &Server, a: &Args) -> ToolResult {
    let (dev, bind) = (a.i64("id_device")?, a.i64("id_binding")?);
    let class = name_arg(a, "binding_class")?.trim();
    let d = director(s).await?;
    let before = device_bindings_now(&d, dev).await?;
    let b = before
        .iter()
        .find(|b| b.binding_id == bind && !b.provider)
        .ok_or_else(|| AreaError::not_found(format!("Device {dev} has no consumer binding {bind}. device_bindings shows its bindings.")))?;
    if b.bound.is_empty() {
        return Err(AreaError::conflict(format!(
            "Binding {bind} '{}' of device {dev} is not connected to anything.",
            b.name
        )));
    }
    let was = json!(b.bound);
    let r = d.remove_binding(dev, bind, class).await?.check()?;
    let now = device_bindings_now(&d, dev).await?;
    let still = now
        .iter()
        .find(|b| b.binding_id == bind && !b.provider)
        .is_some_and(|b| !b.bound.is_empty());
    let proof = if still {
        Proof::no(format!("The Director accepted the call, but binding {bind} of device {dev} is still connected."))
    } else {
        Proof::yes(format!("Binding {bind} of device {dev} reads back not connected."))
    };
    write_reply(&r, None, proof, json!({ "was_connected_to": was }))
}

async fn send_device_command(s: &Server, a: &Args) -> ToolResult {
    let (id, command) = (a.i64("iddevice")?, name_arg(a, "command")?.trim());
    let params = a.str_or("params_xml", "")?;
    if !params.trim().is_empty() {
        Element::parse(&format!("<params>{params}</params>"))
            .map_err(|e| AreaError::bad_request(format!("argument 'params_xml' is not valid XML: {e}")))?;
    }
    let (wait_async, xml) = (a.bool_or("wait_async", false)?, wants_xml(a)?);
    let r = if wait_async {
        director(s).await?.send_to_device_async(id, command, params).await?
    } else {
        s.ctx().command(id, command, params).await?
    };
    let sent = r.root.children.is_empty() && r.text().is_empty();
    match read_reply(r, xml)? {
        // A device command has no answer of its own: nothing back is how it looks when it worked.
        Out::Json(_) if sent => Ok(Out::Json(json!({ "sent": true, "note": "The Director took the command. It does not say whether the device did it: read the device's state or its variables to see." }))),
        out => Ok(out),
    }
}

async fn identify_device(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("iddevice")?;
    super::native::c4_call(s, &Args::new(json!({ "area": "connections", "op": "identify", "args": { "device": id }, "confirm": true }))).await
}

async fn device_state(s: &Server, a: &Args) -> ToolResult {
    let (id, xml) = (a.i64("iddevice")?, wants_xml(a)?);
    read_reply(director(s).await?.get_device_state(id).await?, xml)
}

fn driver_file_arg<'a>(a: &'a Args) -> AreaResult<&'a str> {
    let f = name_arg(a, "driver_file")?.trim();
    if f.contains('/') || f.contains('\\') {
        return Err(AreaError::bad_request("argument 'driver_file' must be a plain file name"));
    }
    Ok(f)
}

async fn driver_info(s: &Server, a: &Args) -> ToolResult {
    let (file, xml) = (driver_file_arg(a)?, wants_xml(a)?);
    let r = director(s).await?.get_project_c4i(Some(file)).await?.check()?;
    if r.is_empty() {
        return Err(AreaError::not_found(format!(
            "The project uses no driver file named '{file}'. Give the full name with its extension, as list_items shows it."
        )));
    }
    read_reply(r, xml)
}

async fn devices_by_driver(s: &Server, a: &Args) -> ToolResult {
    let (file, xml) = (driver_file_arg(a)?, wants_xml(a)?);
    let lower = file.to_ascii_lowercase();
    let file = if lower.ends_with(".c4i") || lower.ends_with(".c4z") {
        file.to_string()
    } else {
        format!("{file}.c4i")
    };
    read_reply(director(s).await?.get_devices_by_c4i(&file).await?, xml)
}

async fn devices_by_interface(s: &Server, a: &Args) -> ToolResult {
    let (guid, xml) = (a.str_or("guid", Director::SYSMAN_INTERFACE_GUID)?.trim(), wants_xml(a)?);
    read_reply(director(s).await?.get_devices_by_interface(guid).await?, xml)
}

async fn memory_usage(s: &Server, a: &Args) -> ToolResult {
    let (id, xml) = (a.i64_or("iddevice", 0)?, wants_xml(a)?);
    let d = director(s).await?;
    let r = if id != 0 {
        d.get_device_memory_usage(Some(id)).await?
    } else {
        d.get_director_memory_usage().await?
    };
    read_reply(r, xml)
}

async fn discovered_devices(s: &Server, a: &Args) -> ToolResult {
    let xml = wants_xml(a)?;
    let d = director(s).await?;
    let discovered = d.get_discovered_devices().await?.check()?;
    let sddp = d.get_sddp_devices(None).await?.check()?;
    let physical = d.get_physical_devices().await?.check()?;
    Ok(Out::Json(if xml {
        json!({ "discovered": discovered.raw, "sddp": sddp.raw, "physical": physical.raw })
    } else {
        json!({ "discovered": body_json(&discovered), "sddp": body_json(&sddp), "physical": body_json(&physical) })
    }))
}

async fn list_timers(s: &Server, a: &Args) -> ToolResult {
    let xml = wants_xml(a)?;
    read_reply(director(s).await?.get_timers().await?, xml)
}
