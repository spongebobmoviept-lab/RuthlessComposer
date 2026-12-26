//! Agents (project items of type 9) as a readable model: a port of
//! `engine/program_model.py` (`decode_agents`, the OS 3 classics) and
//! `engine/agents_os4.py` (the agents OS 4 added or reshaped).
//!
//! Where an agent keeps its configuration (the same on OS 3 and OS 4):
//!
//! - `<state>`: XML-escaped sub-XML. A native agent has a plain root (`<timers>`,
//!   `<screensaver>`, ...). A Lua (.c4z) agent has `<lua_gen_persisting>` with
//!   `<properties>` (name/value pairs), `<JSONPersistentData>` (one JSON document) and a
//!   licence id.
//! - `<state_values>`: a flat list of `<value name="..">`. Each is usually a JSON document
//!   in Control4's Lua flavour; a few are encrypted blobs, reported as opaque.
//!
//! Control4's "Lua JSON": `{":index:1": a, ":index:2": b}` is the list `[a, b]`, and
//! `{":boolean:": true}` / `{":number:": 1}` / `{":string:": "x"}` are plain scalars.
//!
//! Everything here only reads what `GetItems` already returned. Values whose name looks
//! like a secret (password, passphrase, pin, token, ...) are replaced by `"[redacted]"` in
//! the output of [`decode`].

use crate::xml::{unescape, Element};
use serde_json::{json, Map, Value};

/// Turn a decoded Lua-JSON value into ordinary JSON: `:index:N` objects become arrays
/// (ordered by N, gaps skipped) and the scalar wrappers collapse to their value.
pub fn lua_json_normalize(v: Value) -> Value {
    match v {
        Value::Object(map) => {
            if map.len() == 1 {
                let k = map.keys().next().unwrap().as_str();
                if matches!(k, ":boolean:" | ":number:" | ":string:") {
                    return map.into_iter().next().unwrap().1;
                }
            }
            let index_of = |k: &str| -> Option<u64> {
                let n = k.strip_prefix(":index:")?;
                if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                n.parse().ok()
            };
            if !map.is_empty() && map.keys().all(|k| index_of(k).is_some()) {
                let mut rows: Vec<(u64, Value)> = map.into_iter().map(|(k, v)| (index_of(&k).unwrap(), v)).collect();
                rows.sort_by_key(|(i, _)| *i);
                return Value::Array(rows.into_iter().map(|(_, v)| lua_json_normalize(v)).collect());
            }
            Value::Object(map.into_iter().map(|(k, v)| (k, lua_json_normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(lua_json_normalize).collect()),
        other => other,
    }
}

/// True for text that is an encrypted base64 blob and not a plain setting: base64
/// alphabet only, at least 16 characters, and either padding or mixed upper, lower and
/// digits.
pub fn looks_encrypted(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() < 16 || t.starts_with(['{', '[', '"']) {
        return false;
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=') || c.is_whitespace())
    {
        return false;
    }
    t.contains('=')
        || (t.chars().any(|c| c.is_uppercase())
            && t.chars().any(|c| c.is_lowercase())
            && t.chars().any(|c| c.is_ascii_digit()))
}

/// Decode one stored value: JSON becomes normalized JSON, an encrypted blob becomes
/// `{"_opaque": true, "_bytes": n}`, anything else stays the text it is.
pub fn decode_value(text: Option<&str>) -> Value {
    let Some(text) = text else { return Value::Null };
    let t = unescape(text);
    let s = t.trim();
    if s.is_empty() {
        return json!("");
    }
    match serde_json::from_str::<Value>(s) {
        Ok(v) => lua_json_normalize(v),
        Err(_) if looks_encrypted(s) => json!({ "_opaque": true, "_bytes": s.chars().count() }),
        Err(_) => Value::String(t),
    }
}

/// Parse text that holds XML (once more escaped or not). `None` when it is empty or not
/// well-formed; never an error.
pub fn unescape_state(text: Option<&str>) -> Option<Element> {
    let t = text?;
    if t.trim().is_empty() {
        return None;
    }
    Element::parse(&unescape(t)).ok().or_else(|| Element::parse(t).ok())
}

/// An item's `<state>` as an element: its escaped-XML text parsed, or (when the Director
/// sent it as real child elements) its first child.
pub fn state_element(item: &Element) -> Option<Element> {
    let st = item.child("state")?;
    if let Some(first) = st.children.first() {
        return Some(first.clone());
    }
    unescape_state(Some(&st.text))
}

/// `name -> value` of a Lua agent's `<properties>` block (empty for other agents).
pub fn lua_properties(state: Option<&Element>) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(st) = state.filter(|s| s.name == "lua_gen_persisting") else { return out };
    for p in st.find_all("properties/property") {
        if let Some(name) = p.child_text("name").filter(|n| !n.is_empty()) {
            out.insert(name.to_string(), json!(p.child_text("value").unwrap_or("")));
        }
    }
    out
}

/// The decoded `<JSONPersistentData>` of a Lua agent's state.
pub fn json_persistent(state: Option<&Element>) -> Value {
    match state.and_then(|s| s.child("JSONPersistentData")) {
        Some(j) => decode_value(Some(&j.text)),
        None => Value::Null,
    }
}

/// `name -> decoded value` for every `<state_values><value>` of an item.
pub fn state_values(item: &Element) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(sv) = item.child("state_values") {
        for v in sv.children_named("value") {
            if let Some(name) = v.attr("name") {
                let text = if v.text.is_empty() && v.children.is_empty() { None } else { Some(v.text.as_str()) };
                out.insert(name.to_string(), decode_value(text));
            }
        }
    }
    out
}

/// The agent's driver file name without folder and extension, lower case
/// (`control4_agent_adv_lighting`).
pub fn config_base(item: &Element) -> String {
    let cfg = item
        .find_text(".//config_data_file")
        .unwrap_or("")
        .to_lowercase();
    let base = cfg.rsplit('/').next().unwrap_or("");
    base.strip_suffix(".c4i")
        .or_else(|| base.strip_suffix(".c4z"))
        .unwrap_or(base)
        .to_string()
}

fn is_secret_key(key: &str) -> bool {
    let k = key.to_lowercase();
    ["pass", "pin", "secret", "token", "psk"].iter().any(|s| k.contains(s))
}

/// Replace the value of every key that looks like a secret, at any depth.
pub fn redact(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .map(|(k, v)| {
                    if is_secret_key(&k) && !v.is_null() {
                        (k, json!("[redacted]"))
                    } else {
                        (k, redact(v))
                    }
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(redact).collect()),
        other => other,
    }
}

fn csv(v: Option<&Value>) -> Value {
    let s = v.and_then(Value::as_str).unwrap_or("");
    Value::Array(s.split(',').filter(|x| !x.is_empty()).map(|x| json!(x)).collect())
}

fn len_of(v: Option<&Value>) -> usize {
    match v {
        Some(Value::Object(m)) => m.len(),
        Some(Value::Array(a)) => a.len(),
        _ => 0,
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(m)) => !m.is_empty(),
    }
}

type Props = Map<String, Value>;

fn dec_routines(props: &Props, jpd: &Value, _sv: &Props) -> Value {
    let mut list = Vec::new();
    if let Some(r) = jpd.get("ROUTINES").and_then(Value::as_object) {
        for (id, def) in r {
            list.push(json!({ "id": id, "name": def.get("name") }));
        }
    }
    let room = if jpd.is_object() {
        jpd.get("RoutinesRoomId").cloned().unwrap_or(Value::Null)
    } else {
        props.get("Add Routines To Room").cloned().unwrap_or(Value::Null)
    };
    json!({
        "routines_room_id": room,
        "routine_count": list.len(),
        "routines": list,
        "connect_required": props.get("Connect Required for Routines"),
        "connect_subscription": props.get("Connect Subscription"),
    })
}

fn dec_quick_actions(props: &Props, _jpd: &Value, _sv: &Props) -> Value {
    json!({
        "enabled_actions": csv(props.get("Enabled Actions")),
        "disabled_actions": csv(props.get("Disabled Actions")),
        "enabled_macros": csv(props.get("Enabled Macros")),
        "disabled_macros": csv(props.get("Disabled Macros")),
    })
}

const HOME_SCREEN_LISTS: [&str; 6] = [
    "ListenList",
    "ComfortList",
    "SecurityList",
    "CameraList",
    "LocksSensorsList",
    "PoolsList",
];

fn dec_home_screen(props: &Props, _jpd: &Value, sv: &Props) -> Value {
    let mut cats = Map::new();
    for name in HOME_SCREEN_LISTS {
        let items: Vec<Value> = sv
            .get(name)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter(|e| e.is_object())
                    .map(|e| json!({ "id": e.get("id"), "visible": e.get("visible") }))
                    .collect()
            })
            .unwrap_or_default();
        cats.insert(name.to_string(), Value::Array(items));
    }
    let mut room_chips = Map::new();
    for (k, v) in sv {
        if let Some(room) = k.strip_prefix("RoomChipsList_") {
            if v.is_array() {
                room_chips.insert(room.to_string(), v.clone());
            }
        }
    }
    let widgets: Vec<&String> = sv
        .get("WidgetDefinitions")
        .and_then(Value::as_object)
        .map(|m| m.keys().collect())
        .unwrap_or_default();
    json!({
        "categories": cats,
        "home_chips": sv.get("HomeChipsList").filter(|v| v.is_array()).cloned().unwrap_or_else(|| json!([])),
        "room_chips": room_chips,
        "widgets": widgets,
        "temperature_scale": props.get("Home Screen Temperature Scale"),
    })
}

fn dec_timeline(props: &Props, jpd: &Value, _sv: &Props) -> Value {
    json!({
        "max_age_days": props.get("Maximum Age Of Events"),
        "max_events": props.get("Maximum Number Of Events"),
        "future_count": len_of(jpd.get("FUTURE")),
        "past_count": len_of(jpd.get("PAST")),
    })
}

fn dec_concierge(_props: &Props, _jpd: &Value, sv: &Props) -> Value {
    let mut devices = Vec::new();
    for d in sv.get("DiscoveryData").and_then(Value::as_array).into_iter().flatten() {
        if !d.is_object() {
            continue;
        }
        let caps: Vec<&String> = d
            .get("capabilities")
            .and_then(Value::as_object)
            .map(|m| m.keys().collect())
            .unwrap_or_default();
        devices.push(json!({
            "internal_id": d.get("internalId"),
            "name": d.get("name"),
            "room": d.get("room"),
            "type": d.get("type"),
            "proxy": d.get("proxy"),
            "capabilities": caps,
        }));
    }
    json!({
        "discovered_device_count": devices.len(),
        "discovered_devices": devices,
        "voice_scene_count": len_of(sv.get("VoiceSceneData")),
    })
}

fn key_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn dec_comm_v2(_props: &Props, _jpd: &Value, sv: &Props) -> Value {
    let proxies = sv.get("TouchPanelProxyIds");
    let names = sv.get("TouchPanelNames");
    let panels: Vec<Value> = sv
        .get("TouchPanelDeviceIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|did| {
            let k = key_of(did);
            json!({
                "device_id": did,
                "proxy_id": proxies.and_then(|p| p.get(&k)),
                "name": names.and_then(|n| n.get(&k)),
            })
        })
        .collect();
    json!({
        "touch_panels": panels,
        "livekit_enabled": sv.get("LiveKitEnabledFeatureFlag"),
        "registered_device_count": len_of(sv.get("RegisteredDevices")),
    })
}

fn dec_voice_coordinator(props: &Props, jpd: &Value, _sv: &Props) -> Value {
    let mut items = Vec::new();
    for (k, v) in jpd.get("VC_Items").and_then(Value::as_object).into_iter().flatten() {
        if v.is_object() {
            items.push(json!({
                "id": k,
                "discovery_name": v.get("_DiscoveryName"),
                "voice_enabled": v.get("_IsVoiceEnabled"),
                "in_discovery": v.get("_IncludeInDiscovery"),
            }));
        }
    }
    let services: Props = props
        .iter()
        .filter(|(k, _)| k.ends_with("Service"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    json!({ "services": services, "voice_item_count": items.len(), "voice_items": items })
}

fn dec_data_analytics(props: &Props, _jpd: &Value, _sv: &Props) -> Value {
    let cats: Props = props
        .iter()
        .filter(|(k, v)| matches!(v.as_str(), Some("Enabled" | "Disabled")) && k.as_str() != "Debug Mode")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    json!({ "collection": props.get("Data Collection"), "categories": cats })
}

fn dec_ovrc_wifi(_props: &Props, _jpd: &Value, sv: &Props) -> Value {
    let names: Vec<Value> = sv
        .get("Networks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|n| n.is_object())
        .map(|n| n.get("name").cloned().unwrap_or(Value::Null))
        .collect();
    json!({ "network_count": names.len(), "network_names": names })
}

type LuaDecoder = fn(&Props, &Value, &Props) -> Value;

/// The Lua agents OS 4 added: driver file base name, shown kind, field decoder.
const LUA_AGENTS: [(&str, &str, Option<LuaDecoder>); 13] = [
    ("agent-routines", "Routines", Some(dec_routines)),
    ("agent-quick-actions", "Quick Actions", Some(dec_quick_actions)),
    ("homescreen_agent", "Home Screen", Some(dec_home_screen)),
    ("agent-timeline", "Timeline", Some(dec_timeline)),
    ("concierge_agent", "Concierge", Some(dec_concierge)),
    ("control4_communication_agent_v2", "Communications V2", Some(dec_comm_v2)),
    ("control4_agent_voicecoordinator", "Voice Coordinator", Some(dec_voice_coordinator)),
    ("data_analytics_agent", "Data Analytics", Some(dec_data_analytics)),
    ("agent-ovrc-wifi-qr", "OVRC WiFi QRCode", Some(dec_ovrc_wifi)),
    ("control4_agent_color", "Color", None),
    ("control4_agent_daylight", "Daylight", None),
    ("recentlyplayed-agent", "Recently Played", None),
    ("drivers-ovrc-sync-agent", "OvrC Sync", None),
];

const NATIVE_AGENTS: [(&str, &str); 3] = [
    ("control4_agent_screensaver", "Screen Saver"),
    ("control4_agent_updatemanager", "Update Manager"),
    ("control4_agent_driverupdate", "Driver Update"),
];

const CLASSIC_AGENTS: [(&str, &str); 5] = [
    ("control4_agent_adv_lighting", "Advanced Lighting"),
    ("control4_agent_scheduler", "Scheduler"),
    ("control4_agent_timer", "Timer"),
    ("videointercom", "Communication/Intercom"),
    ("control4_communication_agent", "Communication/Intercom"),
];

fn opt(v: Option<&str>) -> Value {
    v.map(|s| json!(s)).unwrap_or(Value::Null)
}

/// The classic agents: Advanced Lighting scenes, Scheduler entries, timers, intercom
/// stations. Returns the kind and the fields to merge, or `None` when it is none of them.
fn classic(state: Option<&Element>, item: &Element) -> Option<(&'static str, Value)> {
    if let Some(st) = state {
        let scenes: Vec<&Element> = st.iter("AdvScene").collect();
        if !scenes.is_empty() {
            let list: Vec<Value> = scenes
                .iter()
                .map(|s| {
                    let members: Vec<Value> = s
                        .iter("AdvSceneMember")
                        .map(|m| {
                            let el = m.iter("element").next();
                            let elements: Vec<Value> = m
                                .find_all("all_elements/element")
                                .into_iter()
                                .map(|e| e.to_json())
                                .collect();
                            json!({
                                "device": opt(m.attr("device_id").or(m.child_text("device_id")).or(m.child_text("deviceid"))),
                                "level": opt(el.and_then(|e| e.child_text("level"))),
                                "rate": opt(el.and_then(|e| e.child_text("levelRate"))),
                                "elements": elements,
                            })
                        })
                        .collect();
                    json!({ "name": opt(s.child_text("name")), "scene_id": opt(s.child_text("scene_id")), "members": members })
                })
                .collect();
            return Some(("Advanced Lighting", json!({ "scenes": list })));
        }
    }
    // Scheduler: the entries are the XML text of the state value "entry_data".
    let sched = item
        .child("state_values")
        .into_iter()
        .flat_map(|sv| sv.children_named("value"))
        .find(|v| v.attr("name") == Some("entry_data"))
        .and_then(|v| {
            if let Some(first) = v.children.first() {
                Some(first.clone())
            } else {
                unescape_state(Some(&v.text))
            }
        });
    if let Some(sched) = sched {
        let entries: Vec<Value> = sched
            .iter("entry")
            .map(|e| {
                let (start, rep) = (e.child("start"), e.child("repeat"));
                json!({
                    "eventid": opt(e.child_text("eventid")),
                    "desc": opt(e.child_text("description")),
                    "enabled": opt(e.child_text("enabled")),
                    "offset_type": opt(start.and_then(|s| s.child_text("offset"))),
                    "offset_minutes": opt(start.and_then(|s| s.child_text("offset_minutes"))),
                    "freq": opt(rep.and_then(|r| r.child_text("frequency"))),
                    "daymask": opt(rep.and_then(|r| r.child_text("daymask"))),
                    "rate": opt(rep.and_then(|r| r.child_text("rate"))),
                    "creatorid": opt(e.child_text("creatorid")),
                })
            })
            .collect();
        if !entries.is_empty() {
            return Some(("Scheduler", json!({ "entries": entries })));
        }
    }
    let st = state?;
    let timers: Vec<&Element> = st.iter("timer").collect();
    if !timers.is_empty() {
        let list: Vec<Value> = timers
            .iter()
            .map(|t| {
                json!({
                    "name": opt(t.attr("name").or(t.child_text("name"))),
                    "id": opt(t.attr("id")),
                    "ms": opt(t.attr("timeval").or(t.child_text("timeval"))),
                    "repeating": opt(t.attr("repeating")),
                })
            })
            .collect();
        return Some(("Timer", json!({ "timers": list })));
    }
    let ia = if st.name == "intercom_agent" { Some(st) } else { st.iter("intercom_agent").next() };
    if let Some(ia) = ia {
        let stations: Vec<Value> = ia
            .iter("device")
            .map(|d| opt(d.child_text("room").filter(|r| !r.is_empty()).or(d.child_text("deviceId"))))
            .collect();
        return Some(("Communication/Intercom", json!({ "stations": stations })));
    }
    None
}

fn merge(entry: &mut Map<String, Value>, extra: Value) {
    if let Value::Object(m) = extra {
        for (k, v) in m {
            entry.insert(k, v);
        }
    }
}

/// Decode one agent item (an `<item>` with `<type>9</type>`).
pub fn decode_agent(item: &Element) -> Value {
    let base = config_base(item);
    let mut entry = Map::new();
    entry.insert("id".into(), opt(item.child_text("id")));
    entry.insert("name".into(), json!(item.child_text("name").unwrap_or("").trim()));
    entry.insert("config".into(), json!(base));
    entry.insert("kind".into(), json!("Agent"));
    let state = state_element(item);
    let props = lua_properties(state.as_ref());
    let jpd = json_persistent(state.as_ref());
    let sv = state_values(item);
    let mut store = Vec::new();
    if !props.is_empty() {
        store.push("state/properties".to_string());
        if truthy(props.get("Agent Version")) {
            entry.insert("agent_version".into(), props["Agent Version"].clone());
        }
    }
    if let Some(st) = state.as_ref().filter(|s| s.name != "lua_gen_persisting") {
        store.push(format!("state/<{}>", st.name));
    }
    if !sv.is_empty() {
        store.push("state_values".to_string());
    }
    entry.insert("store".into(), json!(store));

    if let Some((_, kind, dec)) = LUA_AGENTS.iter().find(|(b, _, _)| *b == base) {
        entry.insert("kind".into(), json!(kind));
        match dec {
            Some(f) => merge(&mut entry, f(&props, &jpd, &sv)),
            None => {
                let opaque: Vec<&String> = sv
                    .iter()
                    .filter(|(_, v)| v.get("_opaque").and_then(Value::as_bool) == Some(true))
                    .map(|(k, _)| k)
                    .collect();
                if !opaque.is_empty() {
                    entry.insert("opaque_values".into(), json!(opaque));
                }
                if truthy(props.get("Agent Enabled")) {
                    entry.insert("enabled".into(), props["Agent Enabled"].clone());
                }
            }
        }
    } else if let Some((_, kind)) = NATIVE_AGENTS.iter().find(|(b, _)| *b == base) {
        entry.insert("kind".into(), json!(kind));
        let st = state.as_ref();
        match base.as_str() {
            "control4_agent_screensaver" => {
                if let Some(s) = st.filter(|s| s.name == "screensaver") {
                    entry.insert("device_id".into(), opt(s.child_text("deviceid")));
                    entry.insert("picture_path".into(), opt(s.child_text("picturepath")));
                    entry.insert("timeout_seconds".into(), opt(s.child_text("phototimeoutintervalinseconds")));
                }
            }
            "control4_agent_updatemanager" => {
                entry.insert("auto_update_daily".into(), sv.get("auto_update_daily_mode").cloned().unwrap_or(Value::Null));
                entry.insert("update_in_progress".into(), sv.get("update_in_progress").cloned().unwrap_or(Value::Null));
                entry.insert("manager_version".into(), sv.get("update_manager_version").cloned().unwrap_or(Value::Null));
            }
            _ => {
                if let Some(s) = st {
                    entry.insert("auto_update_enabled".into(), opt(s.child_text("auto_update_enabled")));
                    entry.insert("set_by_dealer".into(), opt(s.child_text("auto_update_set_by_dealer")));
                }
            }
        }
    } else if let Some((kind, extra)) = classic(state.as_ref(), item) {
        entry.insert("kind".into(), json!(kind));
        merge(&mut entry, extra);
    } else if let Some((_, kind)) = CLASSIC_AGENTS.iter().find(|(b, _)| *b == base) {
        entry.insert("kind".into(), json!(kind));
    } else {
        if let Some(st) = &state {
            entry.insert("state_root".into(), json!(st.name));
        }
        if !sv.is_empty() {
            entry.insert("state_value_names".into(), json!(sv.keys().collect::<Vec<_>>()));
        }
    }
    if !props.is_empty() {
        entry.insert("properties".into(), Value::Object(props));
    }
    redact(Value::Object(entry))
}

/// Every agent of a project (`GetItems` reply or exported project), decoded. One bad
/// agent never spoils the others.
pub fn decode(items_root: &Element) -> Vec<Value> {
    items_root
        .iter("item")
        .filter(|it| it.child_text("type").map(str::trim) == Some("9"))
        .map(decode_agent)
        .collect()
}

fn s(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => "None".to_string(),
        Some(other) => other.to_string(),
    }
}

/// The classic agents in plain words (scenes with their lights, schedules, timers,
/// intercom stations), as the Python `render_agents` prints them. `names` maps an item id
/// to its name.
pub fn render(agents: &[Value], names: &std::collections::HashMap<String, String>) -> String {
    let mut out = Vec::new();
    for a in agents {
        out.push(format!(
            "\n\u{2501} {}: {} (item {})",
            s(a.get("kind")),
            s(a.get("name")),
            s(a.get("id"))
        ));
        for sc in a.get("scenes").and_then(Value::as_array).into_iter().flatten() {
            let members = sc.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
            out.push(format!(
                "   Scene \"{}\" (id {}): {} lights",
                s(sc.get("name")),
                s(sc.get("scene_id")),
                members.len()
            ));
            for m in members.iter().take(12) {
                let dev = s(m.get("device"));
                let dn = names.get(&dev).cloned().unwrap_or_else(|| format!("device {dev}"));
                let rate = match m.get("rate").and_then(Value::as_str) {
                    Some(r) if !r.is_empty() => format!(", {r}ms fade"),
                    _ => String::new(),
                };
                out.push(format!("       - {dn} -> {}%{rate}", s(m.get("level"))));
            }
        }
        for e in a.get("entries").and_then(Value::as_array).into_iter().flatten() {
            let ot = match e.get("offset_type").and_then(Value::as_str) {
                Some("0") => "clock time".to_string(),
                Some("1") => "sunrise".to_string(),
                Some("2") => "sunset".to_string(),
                _ => s(e.get("offset_type")),
            };
            let off = match e.get("offset_minutes").and_then(Value::as_str) {
                Some(o) if !o.is_empty() && o != "0" => format!(" {o}min offset"),
                _ => String::new(),
            };
            let fr = match e.get("freq").and_then(Value::as_str) {
                Some("0") => "once".to_string(),
                Some("1") => "daily".to_string(),
                Some("2") => "weekly".to_string(),
                Some("3") => "monthly".to_string(),
                Some("4") => "yearly".to_string(),
                _ => s(e.get("freq")),
            };
            let en = if e.get("enabled").and_then(Value::as_str) == Some("True") { "" } else { " [disabled]" };
            out.push(format!(
                "   Schedule {}: {} \u{2014} at {ot}{off}, {fr}{en}",
                s(e.get("eventid")),
                s(e.get("desc"))
            ));
        }
        for t in a.get("timers").and_then(Value::as_array).into_iter().flatten() {
            let rep = if t.get("repeating").and_then(Value::as_str) == Some("True") { " repeating" } else { "" };
            out.push(format!("   Timer \"{}\": {}ms{rep}", s(t.get("name")), s(t.get("ms"))));
        }
        let stations: Vec<String> = a
            .get("stations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|x| truthy(Some(x)))
            .map(|x| s(Some(x)))
            .collect();
        if !stations.is_empty() {
            out.push(format!("   Intercom stations: {}", stations.join(", ")));
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lua_json() {
        let v = lua_json_normalize(json!({":index:2": "b", ":index:1": {":boolean:": true}, ":index:10": {":number:": 3}}));
        assert_eq!(v, json!([true, "b", 3]));
        assert_eq!(lua_json_normalize(json!({":index:1": 1, "x": 2})), json!({":index:1": 1, "x": 2}));
        assert_eq!(lua_json_normalize(json!({})), json!({}));
    }

    #[test]
    fn values() {
        assert_eq!(decode_value(None), Value::Null);
        assert_eq!(decode_value(Some("  ")), json!(""));
        assert_eq!(decode_value(Some("{&quot;a&quot;:{&quot;:index:1&quot;:5}}")), json!({"a": [5]}));
        assert_eq!(decode_value(Some("True")), json!("True"));
        assert_eq!(decode_value(Some("2.0.0.0")), json!("2.0.0.0"));
        assert_eq!(decode_value(Some("QUJDREVGR0hJSktMTU5PUA==")), json!({"_opaque": true, "_bytes": 24}));
    }

    #[test]
    fn secrets_are_redacted_at_any_depth() {
        let v = redact(json!({"Networks": [{"name": "Guest", "passphrase": "x"}], "pin_code": 1234, "ok": 1}));
        assert_eq!(v, json!({"Networks": [{"name": "Guest", "passphrase": "[redacted]"}], "pin_code": "[redacted]", "ok": 1}));
    }

    fn items(xml: &str) -> Element {
        Element::parse(xml).unwrap()
    }

    #[test]
    fn advanced_lighting_scheduler_timer() {
        let root = items(
            "<items>\
             <item><id>3</id><name>Advanced Lighting</name><type>9</type>\
               <itemdata><config_data_file>control4_agent_adv_lighting.c4i</config_data_file></itemdata>\
               <state>&lt;adv_scenes&gt;&lt;AdvScene&gt;&lt;name&gt;Evening&lt;/name&gt;&lt;scene_id&gt;4&lt;/scene_id&gt;\
                 &lt;all_members&gt;&lt;AdvSceneMember&gt;&lt;device_id&gt;40&lt;/device_id&gt;&lt;all_elements&gt;&lt;element&gt;\
                 &lt;level&gt;60&lt;/level&gt;&lt;levelRate&gt;500&lt;/levelRate&gt;&lt;/element&gt;&lt;/all_elements&gt;\
                 &lt;/AdvSceneMember&gt;&lt;/all_members&gt;&lt;/AdvScene&gt;&lt;/adv_scenes&gt;</state></item>\
             <item><id>100100</id><name>Scheduler</name><type>9</type>\
               <state_values><value name=\"entry_data\">&lt;entries&gt;&lt;entry&gt;&lt;eventid&gt;7&lt;/eventid&gt;\
                 &lt;description&gt;Morning&lt;/description&gt;&lt;enabled&gt;True&lt;/enabled&gt;&lt;start&gt;&lt;offset&gt;1&lt;/offset&gt;\
                 &lt;offset_minutes&gt;-30&lt;/offset_minutes&gt;&lt;/start&gt;&lt;repeat&gt;&lt;frequency&gt;2&lt;/frequency&gt;\
                 &lt;daymask&gt;42&lt;/daymask&gt;&lt;/repeat&gt;&lt;/entry&gt;&lt;/entries&gt;</value></state_values></item>\
             <item><id>9</id><name>Timer</name><type>9</type>\
               <state>&lt;timers&gt;&lt;timer id=\"1\" name=\"Porch\" timeval=\"60000\" repeating=\"True\"/&gt;&lt;/timers&gt;</state></item>\
             <item><id>40</id><name>Lamp</name><type>7</type></item>\
             </items>",
        );
        let a = decode(&root);
        assert_eq!(a.len(), 3);
        assert_eq!(a[0]["kind"], "Advanced Lighting");
        assert_eq!(a[0]["scenes"][0]["members"][0]["level"], "60");
        assert_eq!(a[1]["kind"], "Scheduler");
        assert_eq!(a[1]["entries"][0]["offset_minutes"], "-30");
        assert_eq!(a[2]["kind"], "Timer");
        let names = [("40".to_string(), "Lamp".to_string())].into_iter().collect();
        let text = render(&a, &names);
        assert!(text.contains("Scene \"Evening\" (id 4): 1 lights"), "{text}");
        assert!(text.contains("- Lamp -> 60%, 500ms fade"), "{text}");
        assert!(text.contains("Schedule 7: Morning \u{2014} at sunrise -30min offset, weekly"), "{text}");
        assert!(text.contains("Timer \"Porch\": 60000ms repeating"), "{text}");
    }

    #[test]
    fn lua_agent_with_properties_and_values() {
        let root = items(
            "<items><item><id>50</id><name>Quick Actions</name><type>9</type>\
             <itemdata><config_data_file>agent-quick-actions.c4z</config_data_file></itemdata>\
             <state>&lt;lua_gen_persisting&gt;&lt;properties&gt;&lt;property&gt;&lt;name&gt;Enabled Actions&lt;/name&gt;\
               &lt;value&gt;a,b&lt;/value&gt;&lt;/property&gt;&lt;property&gt;&lt;name&gt;Agent Version&lt;/name&gt;&lt;value&gt;12&lt;/value&gt;\
               &lt;/property&gt;&lt;/properties&gt;&lt;/lua_gen_persisting&gt;</state></item></items>",
        );
        let a = decode(&root);
        assert_eq!(a[0]["kind"], "Quick Actions");
        assert_eq!(a[0]["enabled_actions"], json!(["a", "b"]));
        assert_eq!(a[0]["agent_version"], "12");
        assert_eq!(a[0]["store"], json!(["state/properties"]));
    }
}
