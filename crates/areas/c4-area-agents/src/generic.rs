//! A readable view of any agent: what it has stored, as sections of fields and tables.
//!
//! Native agents keep XML; it is laid out automatically (plain values become fields,
//! repeated elements become tables). The OS 4 Lua agents keep JSON; the ones decoded in
//! `engine/agents_os4.py` (Routines, Quick Actions, Home Screen, Timeline, Concierge,
//! Communications V2, Voice Coordinator, Data Analytics, the Wi-Fi QR agent) get the same
//! decoding here. Secrets never leave this module in readable form.

use crate::state::{
    decode_value, decoded_json, is_secret_name, pretty_xml, redact_element, redact_json, AgentItem, Decoded, Names,
    HIDDEN,
};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, Value};

/// `backup_schedule` -> `Backup schedule`, `colorPresetID` -> `Color preset ID`.
pub fn humanize(tag: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = tag.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '-' || c == ' ' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let prev_lower = i > 0 && (chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit());
        let next_lower = chars.get(i + 1).map(|n| n.is_lowercase()).unwrap_or(false);
        let prev_upper = i > 0 && chars[i - 1].is_uppercase();
        if c.is_uppercase() && !cur.is_empty() && (prev_lower || (prev_upper && next_lower)) {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let screaming = !tag.chars().any(|c| c.is_lowercase());
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let lower = w.to_lowercase();
        if matches!(lower.as_str(), "id" | "url" | "ip" | "os" | "ui" | "mac" | "uuid") {
            out.push_str(&lower.to_uppercase());
            continue;
        }
        let all_upper = w.len() > 1 && w.chars().all(|c| c.is_uppercase() || c.is_ascii_digit());
        if all_upper && !screaming && w.len() <= 4 && i > 0 {
            out.push_str(w);
        } else if i == 0 {
            let mut cs = lower.chars();
            if let Some(f) = cs.next() {
                out.extend(f.to_uppercase());
                out.push_str(cs.as_str());
            }
        } else {
            out.push_str(&lower);
        }
    }
    out
}

/// `Entry` -> `Entries`, `Screen` -> `Screens`.
fn plural(word: &str) -> String {
    if let Some(stem) = word.strip_suffix('y') {
        if !stem.ends_with(['a', 'e', 'i', 'o', 'u']) {
            return format!("{stem}ies");
        }
    }
    if word.ends_with('s') {
        return word.to_string();
    }
    format!("{word}s")
}

fn is_id_field(name: &str) -> bool {
    let n = name.to_ascii_lowercase().replace('_', "");
    matches!(
        n.as_str(),
        "deviceid" | "roomid" | "proxyid" | "device" | "room" | "internalid" | "creatorid" | "iddevice" | "idroom"
    )
}

/// A value for display: secrets hidden, ids followed by the item's name, True/False as words.
fn show(name: &str, text: &str, names: &Names) -> String {
    let t = text.trim();
    if is_secret_name(name) {
        return if t.is_empty() { String::new() } else { HIDDEN.to_string() };
    }
    if is_id_field(name) {
        if let Ok(id) = t.parse::<i64>() {
            if id > 0 {
                if let Some(n) = names.name(id) {
                    return format!("{n} ({id})");
                }
            }
        }
    }
    match t {
        "True" | "true" => "Yes".into(),
        "False" | "false" => "No".into(),
        _ => t.to_string(),
    }
}

fn fields_section(title: &str, rows: Vec<(String, String)>) -> Value {
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|(label, value)| json!({ "label": label, "value": value }))
        .collect();
    json!({ "title": title, "kind": "fields", "rows": rows })
}

fn table_section(title: &str, columns: Vec<String>, rows: Vec<Vec<String>>) -> Value {
    json!({ "title": title, "kind": "table", "columns": columns, "rows": rows })
}

fn note_section(title: &str, text: &str) -> Value {
    json!({ "title": title, "kind": "note", "text": text })
}

/// A short text for a nested element inside a table cell.
fn summarize(e: &Element) -> String {
    if e.children.is_empty() {
        return e.text.trim().to_string();
    }
    let named: Vec<&str> = e
        .children
        .iter()
        .filter_map(|c| c.child_text("name").or_else(|| c.attr("name")))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if !named.is_empty() && named.len() == e.children.len() {
        return named.join(", ");
    }
    if e.children.iter().all(|c| c.children.is_empty()) && e.children.len() <= 4 {
        return e
            .children
            .iter()
            .map(|c| format!("{} {}", humanize(&c.name).to_lowercase(), c.text.trim()))
            .collect::<Vec<_>>()
            .join(", ");
    }
    format!("{} items", e.children.len())
}

/// True when every child has the same name and there is more than a plain value in them.
fn is_list(e: &Element) -> bool {
    match e.children.first() {
        Some(first) => {
            e.children.iter().all(|c| c.name == first.name)
                && e.children.iter().any(|c| !c.children.is_empty() || !c.attrs.is_empty())
        }
        None => false,
    }
}

fn list_table(title: &str, rows_of: &[&Element], names: &Names) -> Value {
    let mut columns: Vec<String> = Vec::new();
    for r in rows_of {
        for (k, _) in &r.attrs {
            if !columns.contains(k) {
                columns.push(k.clone());
            }
        }
        for c in &r.children {
            if !columns.contains(&c.name) {
                columns.push(c.name.clone());
            }
        }
    }
    let rows: Vec<Vec<String>> = rows_of
        .iter()
        .map(|r| {
            columns
                .iter()
                .map(|col| {
                    if let Some(a) = r.attr(col) {
                        return show(col, a, names);
                    }
                    match r.child(col) {
                        Some(c) if is_secret_name(col) => show(col, &c.text_content(), names),
                        Some(c) if c.children.is_empty() => show(col, &c.text, names),
                        Some(c) => summarize(c),
                        None => String::new(),
                    }
                })
                .collect()
        })
        .collect();
    table_section(title, columns.iter().map(|c| humanize(c)).collect(), rows)
}

/// Lay out any XML tree as sections.
pub fn xml_sections(root: &Element, title: &str, names: &Names) -> Vec<Value> {
    let mut out = Vec::new();
    let mut plain: Vec<(String, String)> = Vec::new();
    let mut repeated: Vec<&str> = Vec::new();
    for c in &root.children {
        let same: Vec<&Element> = root.children_named(&c.name).collect();
        if same.len() > 1 && (c.children.len() + c.attrs.len() > 0) {
            if !repeated.contains(&c.name.as_str()) {
                repeated.push(&c.name);
                out.push(list_table(&plural(&humanize(&c.name)), &same, names));
            }
            continue;
        }
        if c.children.is_empty() {
            let mut text = c.text.clone();
            for (k, v) in &c.attrs {
                plain.push((humanize(&format!("{} {}", c.name, k)), show(k, v, names)));
            }
            // A value that is itself XML (History keeps its filters that way).
            if text.trim_start().starts_with('<') {
                if let Ok(inner) = Element::parse(text.trim()) {
                    text = summarize(&inner);
                }
            }
            if c.attrs.is_empty() || !text.trim().is_empty() {
                plain.push((humanize(&c.name), show(&c.name, &text, names)));
            }
        } else if is_list(c) {
            let rows: Vec<&Element> = c.children.iter().collect();
            out.push(list_table(&humanize(&c.name), &rows, names));
        } else if c.children.iter().all(|g| g.children.is_empty()) {
            let rows = c
                .children
                .iter()
                .map(|g| (humanize(&g.name), show(&g.name, &g.text, names)))
                .collect();
            out.push(fields_section(&humanize(&c.name), rows));
        } else {
            out.extend(xml_sections(c, &humanize(&c.name), names));
        }
    }
    if !plain.is_empty() {
        out.insert(0, fields_section(title, plain));
    }
    out
}

fn js(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "Yes" } else { "No" }).to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(js).collect::<Vec<_>>().join(", "),
        Value::Object(o) => format!("{} entries", o.len()),
    }
}

fn item_label(v: &Value, names: &Names) -> String {
    let id = v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
    match id {
        Some(id) => match names.name(id) {
            Some(_) => format!("{} ({id})", names.label(id)),
            None => format!("Item {id}"),
        },
        None => js(v),
    }
}

fn csv(text: Option<&String>) -> Vec<String> {
    text.map(|t| t.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Sections for the OS 4 Lua agents (port of `agents_os4.py`). `None` for an agent that
/// has no decoder of its own.
pub fn os4_sections(
    driver: &str,
    props: &[(String, String)],
    jpd: Option<&Value>,
    values: &[(String, Decoded)],
    names: &Names,
) -> Option<(String, Vec<Value>)> {
    let prop = |n: &str| props.iter().find(|(k, _)| k == n).map(|(_, v)| v);
    let val = |n: &str| {
        values.iter().find(|(k, _)| k == n).and_then(|(_, d)| match d {
            Decoded::Json(v) => Some(v),
            _ => None,
        })
    };
    let empty = Value::Null;
    let jpd = jpd.unwrap_or(&empty);
    let d = driver.to_ascii_lowercase();
    let mut out = Vec::new();

    let kind = if d.contains("agent-routines") {
        let routines = jpd.get("ROUTINES").and_then(Value::as_object);
        let room = jpd.get("RoutinesRoomId").cloned().or_else(|| prop("Add Routines To Room").map(|s| json!(s)));
        out.push(fields_section(
            "Routines",
            vec![
                ("Routines defined".into(), routines.map(|r| r.len()).unwrap_or(0).to_string()),
                ("Routines live in".into(), room.as_ref().map(|r| item_label(r, names)).unwrap_or_default()),
                ("Connect required".into(), prop("Connect Required for Routines").cloned().unwrap_or_default()),
                ("Connect subscription".into(), prop("Connect Subscription").cloned().unwrap_or_default()),
            ],
        ));
        let rows: Vec<Vec<String>> = routines
            .map(|r| {
                r.iter()
                    .map(|(id, def)| {
                        vec![
                            id.clone(),
                            def.get("name").map(js).unwrap_or_default(),
                            def.get("enabled").map(js).unwrap_or_default(),
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(table_section("Routine list", vec!["ID".into(), "Name".into(), "Enabled".into()], rows));
        out.push(note_section(
            "Where the steps are",
            "What a routine does is programming on this agent's events. Open it in Programming.",
        ));
        "Routines"
    } else if d.contains("agent-quick-actions") {
        for (title, key) in [
            ("Enabled actions", "Enabled Actions"),
            ("Disabled actions", "Disabled Actions"),
            ("Enabled macros", "Enabled Macros"),
            ("Disabled macros", "Disabled Macros"),
        ] {
            let rows: Vec<Vec<String>> = csv(prop(key)).into_iter().map(|f| vec![f]).collect();
            out.push(table_section(title, vec!["Driver".into()], rows));
        }
        "Quick Actions"
    } else if d.contains("homescreen_agent") {
        out.push(fields_section(
            "Home screen",
            vec![
                ("Temperature scale".into(), prop("Home Screen Temperature Scale").cloned().unwrap_or_default()),
                ("Home chips".into(), val("HomeChipsList").map(js).unwrap_or_default()),
                (
                    "Widgets".into(),
                    val("WidgetDefinitions")
                        .and_then(Value::as_object)
                        .map(|o| o.keys().cloned().collect::<Vec<_>>().join(", "))
                        .unwrap_or_default(),
                ),
            ],
        ));
        for (title, key) in [
            ("Listen", "ListenList"),
            ("Comfort", "ComfortList"),
            ("Security", "SecurityList"),
            ("Cameras", "CameraList"),
            ("Locks and sensors", "LocksSensorsList"),
            ("Pools", "PoolsList"),
        ] {
            let rows: Vec<Vec<String>> = val(key)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|e| vec![e.get("id").map(|i| item_label(i, names)).unwrap_or_default(), e.get("visible").map(js).unwrap_or_default()])
                        .collect()
                })
                .unwrap_or_default();
            out.push(table_section(title, vec!["Device".into(), "Visible".into()], rows));
        }
        let mut rooms: Vec<Vec<String>> = values
            .iter()
            .filter_map(|(k, d)| {
                let room = k.strip_prefix("RoomChipsList_")?;
                let Decoded::Json(v) = d else { return None };
                Some(vec![item_label(&json!(room), names), js(v)])
            })
            .collect();
        rooms.sort();
        out.push(table_section("Room chips", vec!["Room".into(), "Chips, in order".into()], rooms));
        "Home Screen"
    } else if d.contains("agent-timeline") {
        let count = |k: &str| {
            jpd.get(k)
                .map(|v| v.as_object().map(|o| o.len()).or_else(|| v.as_array().map(|a| a.len())).unwrap_or(0))
                .unwrap_or(0)
                .to_string()
        };
        out.push(fields_section(
            "Timeline",
            vec![
                ("Keep events for (days)".into(), prop("Maximum Age Of Events").cloned().unwrap_or_default()),
                ("Keep at most (events)".into(), prop("Maximum Number Of Events").cloned().unwrap_or_default()),
                ("Upcoming entries".into(), count("FUTURE")),
                ("Past entries".into(), count("PAST")),
            ],
        ));
        "Timeline"
    } else if d.contains("concierge_agent") {
        let devices = val("DiscoveryData").and_then(Value::as_array).cloned().unwrap_or_default();
        let rows: Vec<Vec<String>> = devices
            .iter()
            .map(|dv| {
                vec![
                    dv.get("name").map(js).unwrap_or_default(),
                    dv.get("room").map(js).unwrap_or_default(),
                    dv.get("type").map(js).unwrap_or_default(),
                    dv.get("proxy").map(js).unwrap_or_default(),
                    dv.get("enabled").map(js).unwrap_or_default(),
                    dv.get("capabilities")
                        .and_then(Value::as_object)
                        .map(|o| o.keys().cloned().collect::<Vec<_>>().join(", "))
                        .unwrap_or_default(),
                ]
            })
            .collect();
        out.push(fields_section(
            "Concierge",
            vec![
                ("Devices found".into(), devices.len().to_string()),
                (
                    "Voice scenes".into(),
                    val("VoiceSceneData").and_then(Value::as_object).map(|o| o.len()).unwrap_or(0).to_string(),
                ),
            ],
        ));
        out.push(table_section(
            "Devices found",
            vec!["Name".into(), "Room".into(), "Type".into(), "Proxy".into(), "Enabled".into(), "Can do".into()],
            rows,
        ));
        "Concierge"
    } else if d.contains("communication_agent_v2") {
        let ids = val("TouchPanelDeviceIds").and_then(Value::as_array).cloned().unwrap_or_default();
        let proxies = val("TouchPanelProxyIds");
        let pnames = val("TouchPanelNames");
        let rows: Vec<Vec<String>> = ids
            .iter()
            .map(|id| {
                let key = js(id);
                vec![
                    pnames.and_then(|p| p.get(&key)).map(js).unwrap_or_default(),
                    key.clone(),
                    proxies.and_then(|p| p.get(&key)).map(js).unwrap_or_default(),
                ]
            })
            .collect();
        out.push(fields_section(
            "Communications",
            vec![
                (
                    "Registered devices".into(),
                    val("RegisteredDevices").and_then(Value::as_object).map(|o| o.len()).unwrap_or(0).to_string(),
                ),
            ],
        ));
        out.push(table_section("Touch panels", vec!["Name".into(), "Device".into(), "Proxy".into()], rows));
        "Communications V2"
    } else if d.contains("voicecoordinator") {
        let services: Vec<(String, String)> = props.iter().filter(|(k, _)| k.ends_with("Service")).cloned().collect();
        if !services.is_empty() {
            out.push(fields_section("Voice services", services));
        }
        let rows: Vec<Vec<String>> = jpd
            .get("VC_Items")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(id, v)| {
                        vec![
                            item_label(&json!(id), names),
                            v.get("_DiscoveryName").map(js).unwrap_or_default(),
                            v.get("_IsVoiceEnabled").map(js).unwrap_or_default(),
                            v.get("_IncludeInDiscovery").map(js).unwrap_or_default(),
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push(table_section(
            "Voice items",
            vec!["Item".into(), "Spoken name".into(), "Voice enabled".into(), "In discovery".into()],
            rows,
        ));
        "Voice Coordinator"
    } else if d.contains("data_analytics_agent") {
        let rows: Vec<(String, String)> = props
            .iter()
            .filter(|(k, v)| (v == "Enabled" || v == "Disabled") && k != "Debug Mode")
            .cloned()
            .collect();
        out.push(fields_section("Data collection", rows));
        "Data Analytics"
    } else if d.contains("ovrc-wifi-qr") {
        let nets = val("Networks").and_then(Value::as_array).cloned().unwrap_or_default();
        let rows: Vec<Vec<String>> = nets
            .iter()
            .map(|n| {
                let has = n.get("passphrase").map(|p| !js(p).is_empty()).unwrap_or(false);
                vec![n.get("name").map(js).unwrap_or_default(), if has { HIDDEN.to_string() } else { String::new() }]
            })
            .collect();
        out.push(fields_section("Wi-Fi QR codes", vec![("Stored networks".into(), nets.len().to_string())]));
        out.push(table_section("Networks", vec!["Network name".into(), "Passphrase".into()], rows));
        "Wi-Fi QR Code"
    } else {
        return None;
    };
    Some((kind.to_string(), out))
}

/// A plain-words note for agents whose real editor is somewhere else or cannot be read.
fn agent_note(driver: &str) -> Option<&'static str> {
    let d = driver.to_ascii_lowercase();
    if d.contains("agent_color") {
        Some("Named colors and whites that lights and lighting scenes can use. The agent keeps them encrypted, so the list is what the agent itself tells (its action List Presets).")
    } else if d.contains("agent_daylight") {
        Some("The programs are asked from the agent itself (op daylight). What it stores is encrypted.")
    } else if d.contains("agent_navigation") {
        Some("The Navigation agent has no settings. Use its commands in Programming.")
    } else if d.contains("agent_identity") {
        Some("Users of the Identity agent are kept on the controller, not in the project. None are stored here.")
    } else if d.contains("agent_remoteaccess") {
        Some("The account of this controller at Control4. It can be read here, not changed.")
    } else if d.contains("agent_emailnotification") || d.contains("agent_notification") {
        Some("Notifications need a customer account with 4Sight. The list below is what the project has stored.")
    } else {
        None
    }
}

/// Property definitions out of a Lua driver's `<devicedata><config><properties>`.
fn property_defs(agent: &AgentItem) -> Vec<&Element> {
    agent
        .devicedata
        .as_ref()
        .map(|dd| dd.find_all("config/properties/property"))
        .unwrap_or_default()
}

/// "255,160,60" as three numbers from 0 to 255.
pub fn red_green_blue(t: &str) -> Option<[u8; 3]> { let v: Vec<u8> = t.split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>().ok()?; v.try_into().ok() }
/// The items a device setting of an agent can hold, by the files its driver names: `roomdevice.c4i` stands for the rooms,
/// anything else for a part or its driver, and what is kept is the part. The same rule as for the settings of drivers.
pub fn choices(items: &c4_ctx::Items, files: &[String]) -> Vec<Value> {
    use c4_ctx::c4_core::item_type as t;
    let named = |f: &Option<String>| f.as_ref().is_some_and(|f| files.iter().any(|x| x.trim().eq_ignore_ascii_case(f)));
    items.all().into_iter().filter(|n| match n.item_type {
        t::ROOM => files.iter().any(|f| f.trim().eq_ignore_ascii_case("roomdevice.c4i")),
        t::PROXY => files.is_empty() || named(&n.driver_file) || items.by_id(n.parent).is_some_and(|p| p.item_type == t::DRIVER && named(&p.driver_file)),
        t::DRIVER => named(&n.driver_file) && !n.children.iter().any(|c| c.item_type == t::PROXY),
        _ => false,
    }).map(|n| { let room = items.path(n.id).into_iter().find(|p| p.item_type == t::ROOM && p.id != n.id).map(|p| p.name.clone()); json!({ "id": n.id, "name": n.name, "room": room.unwrap_or_default() }) }).collect()
}

/// The property grid of a Lua agent: stored values joined with the driver's definitions.
pub fn properties_json(agent: &AgentItem) -> Vec<Value> {
    let defs = property_defs(agent);
    let stored = agent.lua_properties();
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut push = |name: &str, def: Option<&Element>, value: Option<&str>| {
        let dtype = def.and_then(|d| d.child_text("type")).unwrap_or("").trim().to_ascii_uppercase();
        let readonly = def.map(|d| crate::state::truthy(d.child_text("readonly").unwrap_or(""))).unwrap_or(false);
        let password = dtype == "PASSWORD"
            || def.map(|d| crate::state::truthy(d.child_text("password").unwrap_or(""))).unwrap_or(false)
            || is_secret_name(name);
        let label = dtype == "LABEL" || name.starts_with("LABEL_");
        let options: Vec<String> = def
            .map(|d| d.find_all("items/item").into_iter().map(|i| i.text.trim().to_string()).collect())
            .unwrap_or_default();
        let raw = value.or_else(|| def.and_then(|d| d.child_text("default"))).unwrap_or("");
        let shown = if password && !raw.is_empty() { HIDDEN.to_string() } else { raw.to_string() };
        out.push(json!({
            "name": name,
            "value": shown,
            "type": if label { "label".to_string() } else if password { "password".to_string() } else { dtype.to_ascii_lowercase() },
            "readonly": readonly || def.is_none(),
            "options": options,
            "min": def.and_then(|d| d.child_text("minimum")).and_then(|t| t.trim().parse::<f64>().ok()),
            "max": def.and_then(|d| d.child_text("maximum")).and_then(|t| t.trim().parse::<f64>().ok()),
            "defined": def.is_some(),
        }));
    };
    for def in &defs {
        let Some(name) = def.child_text("name").map(str::trim).filter(|n| !n.is_empty()) else { continue };
        let value = stored.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        seen.push(name.to_string());
        push(name, Some(def), value);
    }
    for (name, value) in &stored {
        if !seen.contains(name) {
            push(name, None, Some(value));
        }
    }
    out
}

/// The buttons of a Lua agent's Actions tab (`<config><actions>`).
pub fn actions_json(agent: &AgentItem) -> Vec<Value> {
    agent
        .devicedata
        .as_ref()
        .map(|dd| dd.find_all("config/actions/action"))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| {
            let command = a.child_text("command")?.trim();
            Some(json!({ "name": a.child_text("name").unwrap_or(command).trim(), "command": command, "params": a.find_all("params/param").into_iter().filter_map(action_param).collect::<Vec<_>>() }))
        })
        .collect()
}

/// One value an action asks for, as its driver declares it: `STRING`, `LIST` with its `options`,
/// `RANGED_INTEGER` and `RANGED_FLOAT` with `min` and `max`, `COLOR_SELECTOR` (red,green,blue).
/// `label` is the name in plain words; the driver gets it under `name`.
fn action_param(p: &Element) -> Option<Value> {
    let name = p.child_text("name").map(str::trim).filter(|n| !n.is_empty())?;
    let number = |k: &str| p.child_text(k).and_then(|t| t.trim().parse::<f64>().ok());
    Some(json!({
        "name": name,
        "label": if name.len() <= 3 { name.to_string() } else { humanize(name) },
        "type": p.child_text("type").unwrap_or("STRING").trim().to_ascii_uppercase(),
        "default": p.child_text("default").unwrap_or("").trim(),
        "min": number("minimum"),
        "max": number("maximum"),
        "options": p.find_all("items/item").into_iter().map(|i| i.text.trim().to_string()).collect::<Vec<_>>(),
    }))
}

/// The table the Color agent prints for its action "List Presets", as rows. It is the only place the presets can be
/// read: the agent keeps them encrypted. `cut`: the agent's list shows 11 letters of a name at most, so a name of
/// that length may be longer. `rgb` is there for a color, `kelvin` for a white.
pub fn presets_table(text: &str) -> Vec<Value> {
    let cells = |l: &str| l.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect::<Vec<_>>();
    let mut lines = text.lines().filter(|l| l.trim_start().starts_with('|'));
    let Some(head) = lines.next().map(|h| cells(h).iter().map(|c| c.to_lowercase()).collect::<Vec<_>>()) else { return Vec::new() };
    lines.filter_map(|l| {
        let c = cells(l);
        let at = |name: &str| head.iter().position(|h| h == name).and_then(|i| c.get(i)).map(String::as_str).filter(|v| !v.is_empty() && *v != "-");
        let num = |name: &str| at(name).and_then(|v| v.parse::<f64>().ok());
        let name = at("name").unwrap_or("");
        Some(json!({
            "id": at("id")?.parse::<i64>().ok()?, "position": at("position").and_then(|v| v.parse::<i64>().ok()), "name": name, "cut": name.chars().count() >= 11,
            "category": at("category").unwrap_or(""), "space": at("color space").unwrap_or(""), "hue": num("hue"), "saturation": num("saturation"),
            "x": num("color x"), "y": num("color y"), "rgb": at("rgb"), "kelvin": at("cct").and_then(|v| v.trim_end_matches('K').trim().parse::<i64>().ok()),
        }))
    }).collect()
}

/// `1000` for 1000.0, `0.5` for 0.5.
fn short(n: f64) -> String { if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { n.to_string() } }

/// The values of an action as they are sent, each checked against what the driver says about it. A value that is
/// left out takes the driver's default; one without a default has to be given.
pub fn action_values(action: &Value, given: Option<&Value>) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    // A name the driver does not know would be left out without a word.
    let known: Vec<&str> = action["params"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect();
    if let Some(x) = given.and_then(Value::as_object).into_iter().flatten().map(|(k, _)| k).find(|k| !known.contains(&k.as_str())) {
        return Err(if known.is_empty() { format!("This action takes no values, but \"{x}\" was given. Leave it out.") } else { format!("This action has no value \"{x}\". It takes: {}.", known.join(", ")) });
    }
    for p in action["params"].as_array().into_iter().flatten() {
        let (name, label, kind) = (p["name"].as_str().unwrap_or(""), p["label"].as_str().unwrap_or(""), p["type"].as_str().unwrap_or(""));
        let said = given.and_then(|g| g.get(name)).filter(|v| !v.is_null()).map(|v| v.as_str().map(|s| s.trim().to_string()).unwrap_or_else(|| v.to_string()));
        let v = match said.filter(|s| !s.is_empty()).or_else(|| p["default"].as_str().filter(|d| !d.is_empty()).map(str::to_string)) {
            Some(v) => v,
            None if kind == "LIST" => return Err(format!("Choose one for \"{label}\".")),
            None => return Err(format!("\"{label}\" is empty. Fill it in first.")),
        };
        let options: Vec<&str> = p["options"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !options.is_empty() && !options.contains(&v.as_str()) { return Err(format!("\"{label}\" is one of: {}.", options.join(", "))) }
        if kind.starts_with("RANGED") {
            let (min, max) = (p["min"].as_f64().unwrap_or(f64::MIN), p["max"].as_f64().unwrap_or(f64::MAX));
            let whole = kind == "RANGED_INTEGER";
            match v.parse::<f64>() {
                Ok(n) if (min..=max).contains(&n) && (!whole || n.fract() == 0.0) => {}
                _ => return Err(format!("\"{label}\" needs a {}number from {} to {}.", if whole { "whole " } else { "" }, short(min), short(max))),
            }
        }
        if kind == "COLOR_SELECTOR" && v.split(',').filter(|c| c.trim().parse::<u8>().is_ok()).count() != 3 { return Err(format!("\"{label}\" is a color as red,green,blue, each from 0 to 255.")) }
        out.push((name.to_string(), v));
    }
    Ok(out)
}

/// The number the Color agent ends a refusal with (`<response><status>502</status>`); nothing when it is done (0), or when
/// an agent printed something else.
pub fn refusal(out: &str) -> Option<i64> { out.trim().strip_prefix("<response><status>")?.split('<').next()?.trim().parse::<i64>().ok().filter(|n| *n != 0) }
/// The number of the preset that the Color agent has just made: `<response><status>0</status><id>15</id>..`.
pub fn added(out: &str) -> Option<i64> { out.trim().strip_prefix("<response><status>0</status><id>")?.split('<').next()?.trim().parse().ok() }

/// The whole readable view of one agent.
pub fn view(agent: &AgentItem, names: &Names) -> Value {
    let props = agent.lua_properties();
    let jpd = agent.json_persistent();
    let decoded: Vec<(String, Decoded)> = agent.values.iter().map(|(n, t)| (n.clone(), decode_value(t))).collect();
    let mut sections: Vec<Value> = Vec::new();
    let mut label = agent.name.clone();

    if let Some(note) = agent_note(&agent.driver) {
        sections.push(note_section("About this agent", note));
    }
    if let Some((kind, os4)) = os4_sections(&agent.driver, &props, jpd.as_ref(), &decoded, names) {
        label = kind;
        sections.extend(os4);
    } else if let Some(st) = agent.state.as_ref().filter(|s| s.name != "lua_gen_persisting") {
        sections.extend(xml_sections(st, "Settings", names));
        // Stored values that are XML (the Scheduler's entries) or plain scalars (Update Manager).
        let mut scalars: Vec<(String, String)> = Vec::new();
        for (name, d) in &decoded {
            match d {
                Decoded::Xml(e) => sections.extend(xml_sections(e, &humanize(name), names)),
                Decoded::Text(t) => scalars.push((humanize(name), show(name, t, names))),
                Decoded::Json(v) if !v.is_object() && !v.is_array() => scalars.push((humanize(name), show(name, &js(v), names))),
                _ => {}
            }
        }
        if !scalars.is_empty() {
            sections.push(fields_section("Stored values", scalars));
        }
    } else {
        let mut scalars: Vec<(String, String)> = Vec::new();
        for (name, d) in &decoded {
            match d {
                Decoded::Xml(e) => sections.extend(xml_sections(e, &humanize(name), names)),
                Decoded::Text(t) => scalars.push((humanize(name), show(name, t, names))),
                Decoded::Json(v) if !v.is_object() && !v.is_array() => scalars.push((humanize(name), show(name, &js(v), names))),
                Decoded::Json(v) => {
                    let n = v.as_object().map(|o| o.len()).or_else(|| v.as_array().map(|a| a.len())).unwrap_or(0);
                    scalars.push((humanize(name), format!("{n} entries (see Stored data)")));
                }
                // Nothing a person can use; the tab Raw Data says that it is there.
                Decoded::Encrypted(_) => {}
                Decoded::Empty => {}
            }
        }
        if !scalars.is_empty() {
            sections.push(fields_section("Stored values", scalars));
        }
    }
    sections.retain(|s| match s["kind"].as_str() {
        Some("fields") | Some("table") => s["rows"].as_array().map(|r| !r.is_empty()).unwrap_or(false) || s["kind"] == "table",
        _ => true,
    });

    let raw_state = agent.state.as_ref().map(|s| {
        let mut s = s.clone();
        redact_element(&mut s);
        // JSONPersistentData is JSON inside XML: show it decoded below instead of as one long line.
        for c in s.children.iter_mut() {
            if c.name == "JSONPersistentData" && c.text.len() > 200 {
                c.text = format!("(JSON, {} characters: see Stored data)", c.text.len());
            }
        }
        pretty_xml(&s)
    });
    let mut stored: Vec<Value> = decoded.iter().map(|(n, d)| decoded_json(n, d)).collect();
    if let Some(mut j) = jpd.clone() {
        if j.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            redact_json(&mut j);
            stored.insert(0, json!({ "name": "JSONPersistentData", "kind": "json", "value": j }));
        }
    }
    let version = agent
        .devicedata
        .as_ref()
        .and_then(|d| d.child_text("version"))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    json!({
        "id": agent.id,
        "name": agent.name,
        "label": label,
        "kind": agent.kind(),
        "driver": agent.driver_file,
        "family": if agent.is_lua() { "lua" } else { "native" },
        "version": version,
        "sections": sections,
        "properties": properties_json(agent),
        "actions": actions_json(agent),
        "raw_state": raw_state,
        "stored": stored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names::from_pairs(&[(40, "Pendants", 21, "Kitchen"), (21, "Kitchen", 21, "Kitchen"), (300, "Wall Panel", 21, "Kitchen")])
    }

    /// The shape of an action with values, as a downloaded agent declares it (made-up names).
    #[test]
    fn an_action_tells_the_values_it_asks_for_and_checks_them() {
        let agent = AgentItem::from_element(&Element::parse("<item><id>205</id><name>Moods</name><devicedata><config><actions>\
            <action><name>Add Mood</name><command>ADD_MOOD</command><params><param><name>NAME</name><type>STRING</type></param>\
            <param><name>CATEGORY</name><type>LIST</type><items><item>0 - Customer</item><item>1 - Dealer</item></items></param>\
            <param><name>WARMTH</name><type>RANGED_FLOAT</type><default>1000.0</default><minimum>1000.0</minimum><maximum>20000.0</maximum></param>\
            <param><name>PLACE</name><type>RANGED_INTEGER</type><default>1</default><minimum>1</minimum><maximum>100</maximum></param>\
            <param><name>RGB</name><type>COLOR_SELECTOR</type><default>255,0,0</default></param></params></action>\
            <action><name>List Moods</name><command>LIST_MOODS</command><params/></action></actions></config></devicedata></item>").unwrap());
        let all = actions_json(&agent);
        assert_eq!(all[1], json!({ "name": "List Moods", "command": "LIST_MOODS", "params": [] }));
        let add = &all[0];
        assert_eq!(add["params"][2], json!({ "name": "WARMTH", "label": "Warmth", "type": "RANGED_FLOAT", "default": "1000.0", "min": 1000.0, "max": 20000.0, "options": [] }));
        assert_eq!((add["params"][1]["options"].clone(), add["params"][4]["label"].clone()), (json!(["0 - Customer", "1 - Dealer"]), json!("RGB")));
        let pair = |n: &str, v: &str| (n.to_string(), v.to_string());
        // What is left out takes the driver's default.
        assert_eq!(action_values(add, Some(&json!({ "NAME": " Evening ", "CATEGORY": "1 - Dealer", "WARMTH": 2700 }))), Ok(vec![pair("NAME", "Evening"), pair("CATEGORY", "1 - Dealer"), pair("WARMTH", "2700"), pair("PLACE", "1"), pair("RGB", "255,0,0")]));
        let no = |given: Value| action_values(add, Some(&given)).unwrap_err();
        assert_eq!(action_values(add, None).unwrap_err(), "\"Name\" is empty. Fill it in first.");
        assert_eq!(no(json!({ "NAME": "Evening", "CATEGORY": "1 - Dealer", "KELVIN": 2700 })), "This action has no value \"KELVIN\". It takes: NAME, CATEGORY, WARMTH, PLACE, RGB.");
        assert_eq!(action_values(&all[1], Some(&json!({ "ID": 4 }))).unwrap_err(), "This action takes no values, but \"ID\" was given. Leave it out.");
        assert_eq!((refusal("<response><status>502</status></response>"), refusal("<response><status>0</status></response>"), refusal("Status 502")), (Some(502), None, None));
        assert_eq!((added("<response><status>0</status><id>15</id><position>12</position></response>"), added("<response><status>0</status></response>")), (Some(15), None));
        assert_eq!(no(json!({ "NAME": "Evening" })), "Choose one for \"Category\".");
        assert_eq!(no(json!({ "NAME": "Evening", "CATEGORY": "2" })), "\"Category\" is one of: 0 - Customer, 1 - Dealer.");
        assert_eq!(no(json!({ "NAME": "Evening", "CATEGORY": "0 - Customer", "WARMTH": "hot" })), "\"Warmth\" needs a number from 1000 to 20000.");
        assert_eq!(no(json!({ "NAME": "Evening", "CATEGORY": "0 - Customer", "PLACE": 2.5 })), "\"Place\" needs a whole number from 1 to 100.");
        assert_eq!(no(json!({ "NAME": "Evening", "CATEGORY": "0 - Customer", "RGB": "red" })), "\"RGB\" is a color as red,green,blue, each from 0 to 255.");
        assert_eq!(action_values(&all[1], None), Ok(vec![]));
    }

    /// The layout the Color agent printed on 4.3.0, with made-up presets.
    #[test]
    fn the_color_agents_own_list_is_read_as_rows() {
        let text = "PRESETS TABLE\n\n-----\n| Position  |    ID     |   Name    | Category  | Editable  |Color Space|    Hue    |Saturation |  Color x  |  Color y  |    RGB    |    CCT    |\n-----\n|     1     |     1     |  Morning  |  Default  |0xFFFFFFFF |    CCT    |    344    |     2     | 0.317097  | 0.327069  |     -     |  6280 K   |\n-----\n|     2     |    12     |Warm Dinner|  Dealer   |0xFFFFFFFF |    RGB    |    15     |    92     | 0.665092  | 0.325007  | 255,80,20 |     -     |\n-----\n";
        let rows = presets_table(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], json!({ "id": 1, "position": 1, "name": "Morning", "cut": false, "category": "Default", "space": "CCT", "hue": 344.0, "saturation": 2.0, "x": 0.317097, "y": 0.327069, "rgb": null, "kelvin": 6280 }));
        assert_eq!((rows[1]["id"].clone(), rows[1]["name"].clone(), rows[1]["cut"].clone(), rows[1]["rgb"].clone(), rows[1]["kelvin"].clone()), (json!(12), json!("Warm Dinner"), json!(true), json!("255,80,20"), json!(null)));
        assert!(presets_table("nothing here").is_empty() && presets_table("").is_empty());
    }

    #[test]
    fn humanizes() {
        assert_eq!(humanize("backup_schedule"), "Backup schedule");
        assert_eq!(humanize("colorPresetID"), "Color preset ID");
        assert_eq!(humanize("INCLUDE_DRIVERS"), "Include drivers");
        assert_eq!(humanize("isDoorStation"), "Is door station");
        assert_eq!(humanize("storage_days"), "Storage days");
        assert_eq!((plural("Entry").as_str(), plural("Screen").as_str(), plural("Day").as_str()), ("Entries", "Screens", "Days"));
    }

    #[test]
    fn lays_out_native_xml() {
        let st = Element::parse(
            "<backup_agent><backups_enabled>True</backups_enabled>\
             <backup_schedule><days>thu</days><hour>2</hour><minute>40</minute></backup_schedule>\
             <backup_options><INCLUDE_DRIVERS>True</INCLUDE_DRIVERS><INCLUDE_MEDIA>False</INCLUDE_MEDIA></backup_options></backup_agent>",
        )
        .unwrap();
        let s = xml_sections(&st, "Settings", &names());
        assert_eq!(s.len(), 3);
        assert_eq!(s[0]["rows"][0], json!({ "label": "Backups enabled", "value": "Yes" }));
        assert_eq!(s[1]["title"], "Backup schedule");
        assert_eq!(s[2]["rows"][1], json!({ "label": "Include media", "value": "No" }));
    }

    #[test]
    fn tables_hide_secrets_and_name_devices() {
        let st = Element::parse(
            "<intercom_agent><popup_timeout>40</popup_timeout><devices>\
             <device><deviceId>300</deviceId><key>00AA@192.0.2.10</key><password>s3cret</password><name>Wall Panel</name><isDoorStation>False</isDoorStation></device>\
             <device><deviceId>301</deviceId><key>00BB@192.0.2.11</key><password>other</password><name>Door</name><isDoorStation>True</isDoorStation></device>\
             </devices><groups/></intercom_agent>",
        )
        .unwrap();
        let s = xml_sections(&st, "Settings", &names());
        let text = serde_json::to_string(&s).unwrap();
        assert!(!text.contains("s3cret") && !text.contains("192.0.2.10") && !text.contains("other\""), "{text}");
        let table = s.iter().find(|x| x["title"] == "Devices").unwrap();
        assert_eq!(table["columns"][0], "Device ID");
        assert_eq!(table["rows"][0][0], "Wall Panel (300)");
        assert_eq!(table["rows"][1][0], "301");
        assert_eq!(table["rows"][0][2], HIDDEN);
        assert_eq!(table["rows"][1][4], "Yes");
    }

    #[test]
    fn repeated_children_with_attributes_become_a_table() {
        let st = Element::parse(
            "<screens><screen roomid=\"21\"><id>1</id><name>Porch</name><buttons><button><id>104</id><name>OFF</name></button><button><id>105</id><name>ON</name></button></buttons></screen>\
             <screen roomid=\"0\"><id>2</id><name>Fan</name><buttons/></screen></screens>",
        )
        .unwrap();
        let s = xml_sections(&st, "Settings", &names());
        assert_eq!(s.len(), 1);
        assert_eq!(s[0]["columns"], json!(["Roomid", "ID", "Name", "Buttons"]));
        assert_eq!(s[0]["rows"][0], json!(["Kitchen (21)", "1", "Porch", "OFF, ON"]));
    }

    #[test]
    fn wifi_passphrases_never_come_out() {
        let values = vec![(
            "Networks".to_string(),
            decode_value("{\":index:1\":{\"name\":\"Example Net\",\"passphrase\":\"correct horse\"}}"),
        )];
        let (kind, s) = os4_sections("agent-ovrc-wifi-qr", &[], None, &values, &names()).unwrap();
        assert_eq!(kind, "Wi-Fi QR Code");
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains("Example Net") && !text.contains("correct horse"), "{text}");

        let item = Element::parse(
            "<item><id>58</id><name>OVRC WiFi QRCode</name><type>9</type><itemdata><config_data_file>agent-ovrc-wifi-qr.c4z</config_data_file></itemdata>\
             <state>&lt;lua_gen_persisting&gt;&lt;properties&gt;&lt;property&gt;&lt;name&gt;Stored Network Count&lt;/name&gt;&lt;value&gt;1&lt;/value&gt;&lt;/property&gt;&lt;/properties&gt;&lt;JSONPersistentData&gt;{}&lt;/JSONPersistentData&gt;&lt;/lua_gen_persisting&gt;</state>\
             <state_values><value name=\"Networks\">{\":index:1\":{\"name\":\"Example Net\",\"passphrase\":\"correct horse\"}}</value></state_values></item>",
        )
        .unwrap();
        let v = view(&AgentItem::from_element(&item), &names());
        let text = serde_json::to_string(&v).unwrap();
        assert!(text.contains("Example Net") && !text.contains("correct horse"), "{text}");
        assert_eq!(v["family"], "lua");
        assert_eq!(v["properties"][0]["name"], "Stored Network Count");
    }

    #[test]
    fn home_screen_and_quick_actions() {
        let values = vec![
            ("ComfortList".to_string(), decode_value("{\":index:1\":{\"id\":40,\"visible\":{\":boolean:\":true}}}")),
            ("HomeChipsList".to_string(), decode_value("{\":index:1\":\"listen\",\":index:2\":\"comfort\"}")),
            ("RoomChipsList_21".to_string(), decode_value("{\":index:1\":\"lighting\"}")),
        ];
        let (_, s) = os4_sections("homescreen_agent", &[], None, &values, &names()).unwrap();
        assert_eq!(s[0]["rows"][1]["value"], "listen, comfort");
        let comfort = s.iter().find(|x| x["title"] == "Comfort").unwrap();
        assert_eq!(comfort["rows"][0], json!(["Kitchen > Pendants (40)", "Yes"]));
        let rooms = s.iter().find(|x| x["title"] == "Room chips").unwrap();
        assert_eq!(rooms["rows"][0], json!(["Kitchen (21)", "lighting"]));

        let props = vec![("Enabled Actions".to_string(), "light_v2.c4i, control4_agent_adv_lighting.c4i".to_string())];
        let (kind, s) = os4_sections("agent-quick-actions", &props, None, &[], &names()).unwrap();
        assert_eq!(kind, "Quick Actions");
        assert_eq!(s[0]["rows"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_color_is_three_numbers() {
        assert_eq!((red_green_blue("255, 160,60"), red_green_blue("255,160"), red_green_blue("300,1,1"), red_green_blue("")), (Some([255, 160, 60]), None, None, None));
    }

    #[test]
    fn property_grid_marks_passwords_and_labels() {
        let item = Element::parse(
            "<item><id>14</id><name>Daylight</name><type>9</type>\
             <state>&lt;lua_gen_persisting&gt;&lt;properties&gt;\
             &lt;property&gt;&lt;name&gt;Log Level&lt;/name&gt;&lt;value&gt;3 - Info&lt;/value&gt;&lt;/property&gt;\
             &lt;property&gt;&lt;name&gt;Cloud Password&lt;/name&gt;&lt;value&gt;abc123&lt;/value&gt;&lt;/property&gt;\
             &lt;/properties&gt;&lt;/lua_gen_persisting&gt;</state>\
             <devicedata><control>lua_gen</control><proxies><proxy>control4_agent_daylight</proxy></proxies><version>57</version><config>\
             <actions><action><name>Print Debug Info</name><command>PRINT_DEBUG_INFO</command></action></actions>\
             <properties><property><type>LABEL</type><name>LABEL_Log</name><default>Log Settings</default></property>\
             <property><type>LIST</type><name>Log Level</name><items><item>0 - Fatal</item><item>3 - Info</item></items><default>1</default></property>\
             <property><type>STRING</type><name>Cloud Password</name><password>true</password></property></properties></config></devicedata></item>",
        )
        .unwrap();
        let a = AgentItem::from_element(&item);
        assert_eq!(a.driver, "control4_agent_daylight");
        let v = view(&a, &names());
        let p = v["properties"].as_array().unwrap();
        assert_eq!((p[0]["type"].as_str(), p[0]["value"].as_str()), (Some("label"), Some("Log Settings")));
        assert_eq!((p[1]["type"].as_str(), p[1]["value"].as_str()), (Some("list"), Some("3 - Info")));
        assert_eq!(p[1]["options"], json!(["0 - Fatal", "3 - Info"]));
        assert_eq!((p[2]["type"].as_str(), p[2]["value"].as_str()), (Some("password"), Some(HIDDEN)));
        assert!(!serde_json::to_string(&v).unwrap().contains("abc123"));
        assert_eq!(v["actions"][0]["command"], "PRINT_DEBUG_INFO");
        assert_eq!(v["sections"][0]["kind"], "note");
    }
}
