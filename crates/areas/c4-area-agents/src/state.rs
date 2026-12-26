//! Reading an agent out of the project: where its settings are stored, how to decode them,
//! and what must never be shown.
//!
//! Every agent is a project item of type 9. Its settings live in two optional children of
//! the item (see `coverage/AGENTS-MODEL.md` and `coverage/OS4-AGENTS.md`):
//!
//! * `<state>`: XML stored as text. Native agents keep a plain element there
//!   (`<backup_agent>`, `<timers>`, ...); Lua agents keep `<lua_gen_persisting>` with
//!   `<properties>` and `<JSONPersistentData>`.
//! * `<state_values>`: a flat list of `<value name="..">..</value>`; each value is XML,
//!   Control4's flavour of JSON, an encrypted blob, or plain text.

use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::collections::HashMap;
use std::time::Duration;

/// Shown in place of anything secret.
pub const HIDDEN: &str = "[hidden]";

/// One agent as stored in the project, parsed but not interpreted.
#[derive(Debug, Clone, Default)]
pub struct AgentItem {
    /// Project item id; also the device id agent requests are sent to.
    pub id: i64,
    /// Name shown in Composer.
    pub name: String,
    /// The agent's driver file without folder or extension, lower case
    /// (`control4_agent_scheduler`). Empty when the item names none.
    pub driver: String,
    /// The driver file as written in the project (`control4_agent_scheduler.c4i`).
    pub driver_file: String,
    /// Parsed `<state>`.
    pub state: Option<Element>,
    /// `<state_values>` as `(name, text)`.
    pub values: Vec<(String, String)>,
    /// The item's `<devicedata>` (driver description: properties, actions, commands).
    pub devicedata: Option<Element>,
}

/// True when a field with this name holds something that must not be shown: a password, a
/// passphrase, a PIN, a key or a token.
pub fn is_secret_name(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    const PARTS: &[&str] = &[
        "password", "passphrase", "passwd", "secret", "token", "psk", "pincode", "pin_code", "pin code", "pincodes",
        "apikey", "api_key", "api key", "privatekey", "private_key", "credential",
    ];
    // The Access agent keeps the lock code of the touch screens as plain `<code>`.
    if PARTS.iter().any(|p| n.contains(p)) || matches!(n.as_str(), "code" | "access_code" | "usercode" | "user_code") {
        return true;
    }
    let words: Vec<&str> = n
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words.iter().any(|w| matches!(*w, "pin" | "pins" | "key" | "keys" | "pass" | "pwd" | "auth"))
}

/// Replace the text of every secret element and attribute in a tree.
pub fn redact_element(e: &mut Element) {
    for (k, v) in e.attrs.iter_mut() {
        if is_secret_name(k) && !v.is_empty() {
            *v = HIDDEN.to_string();
        }
    }
    if is_secret_name(&e.name) {
        if !e.text.trim().is_empty() || !e.children.is_empty() {
            e.text = HIDDEN.to_string();
            e.children.clear();
        }
        return;
    }
    // Lua properties: <property><name>Password</name><value>..</value></property>
    if e.name == "property" {
        let secret = e.child_text("name").map(is_secret_name).unwrap_or(false);
        if secret {
            for c in e.children.iter_mut() {
                if c.name == "value" && !c.text.is_empty() {
                    c.text = HIDDEN.to_string();
                    c.children.clear();
                }
            }
        }
    }
    for c in e.children.iter_mut() {
        redact_element(c);
    }
}

/// Replace every secret value in a JSON tree.
pub fn redact_json(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                if is_secret_name(k) {
                    let empty = match val {
                        Value::Null => true,
                        Value::String(s) => s.is_empty(),
                        _ => false,
                    };
                    if !empty {
                        *val = Value::String(HIDDEN.to_string());
                    }
                } else {
                    redact_json(val);
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(redact_json),
        _ => {}
    }
}

/// Control4 writes Lua tables as JSON with marker keys: `{":index:1": a, ":index:2": b}`
/// is the list `[a, b]`, `{":boolean:": true}` is `true`, `{":number:": 5}` is `5`.
/// This turns such a value into plain JSON (port of `agents_os4.lua_json_normalize`).
pub fn lua_json_normalize(v: Value) -> Value {
    match v {
        Value::Object(map) => {
            if map.len() == 1 {
                let k = map.keys().next().map(String::as_str).unwrap_or("");
                if matches!(k, ":boolean:" | ":number:" | ":string:") {
                    return map.into_iter().next().map(|(_, v)| v).unwrap_or(Value::Null);
                }
            }
            let mut indexed: Vec<(u64, &Value)> = Vec::new();
            let mut all_index = !map.is_empty();
            for (k, val) in &map {
                match k.strip_prefix(":index:").and_then(|n| n.parse::<u64>().ok()) {
                    Some(i) => indexed.push((i, val)),
                    None => {
                        all_index = false;
                        break;
                    }
                }
            }
            if all_index {
                indexed.sort_by_key(|(i, _)| *i);
                return Value::Array(indexed.into_iter().map(|(_, v)| lua_json_normalize(v.clone())).collect());
            }
            Value::Object(map.into_iter().map(|(k, v)| (k, lua_json_normalize(v))).collect())
        }
        Value::Array(list) => Value::Array(list.into_iter().map(lua_json_normalize).collect()),
        other => other,
    }
}

/// True when a stored value looks like one of the encrypted blobs some Lua agents keep
/// (Color presets, Daylight programs): base64 letters only, no JSON, no XML.
pub fn looks_encrypted(text: &str) -> bool {
    let t = text.trim();
    if t.len() < 16 || t.starts_with(['{', '[', '"', '<']) {
        return false;
    }
    if !t
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=') || b.is_ascii_whitespace())
    {
        return false;
    }
    let upper = t.bytes().any(|b| b.is_ascii_uppercase());
    let lower = t.bytes().any(|b| b.is_ascii_lowercase());
    let digit = t.bytes().any(|b| b.is_ascii_digit());
    t.contains('=') || (upper && lower && digit)
}

/// What one stored value turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    /// Nothing stored.
    Empty,
    /// JSON (Lua markers already removed).
    Json(Value),
    /// XML.
    Xml(Element),
    /// An encrypted blob of this many characters.
    Encrypted(usize),
    /// Plain text.
    Text(String),
}

/// Decode one stored value.
pub fn decode_value(text: &str) -> Decoded {
    let s = text.trim();
    if s.is_empty() {
        return Decoded::Empty;
    }
    if s.starts_with('<') {
        if let Ok(e) = Element::parse(s) {
            return Decoded::Xml(e);
        }
    }
    if s.starts_with(['{', '[', '"']) || s == "true" || s == "false" || s.parse::<f64>().is_ok() {
        if let Ok(v) = serde_json::from_str::<Value>(s) {
            return Decoded::Json(lua_json_normalize(v));
        }
    }
    if looks_encrypted(s) {
        return Decoded::Encrypted(s.len());
    }
    Decoded::Text(text.to_string())
}

/// `control4_agent_scheduler` out of `drivers/control4_agent_scheduler.c4i`.
pub fn driver_base(file: &str) -> String {
    let lower = file.trim().to_ascii_lowercase();
    let base = lower.rsplit(['/', '\\']).next().unwrap_or("");
    let base = base
        .strip_suffix(".c4i")
        .or_else(|| base.strip_suffix(".c4z"))
        .unwrap_or(base);
    base.to_string()
}

impl AgentItem {
    /// Read an agent out of its raw `<item>` element.
    pub fn from_element(e: &Element) -> AgentItem {
        let id = e.find_i64("id").unwrap_or(0);
        let name = e.child_text("name").unwrap_or("").trim().to_string();
        let devicedata = e.child("devicedata").cloned();
        let mut driver_file = e
            .find_text("itemdata/config_data_file")
            .unwrap_or("")
            .trim()
            .to_string();
        if driver_file.is_empty() {
            // Lua agents on OS 3 name no file; the driver description carries its name.
            if let Some(dd) = &devicedata {
                let control = dd.child_text("control").unwrap_or("").trim();
                let proxy = dd.find_text("proxies/proxy").unwrap_or("").trim();
                if control.starts_with("control4_agent") {
                    driver_file = control.to_string();
                } else if !proxy.is_empty() {
                    driver_file = proxy.to_string();
                }
            }
        }
        let state = e
            .child_text("state")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .and_then(|t| Element::parse(t).ok())
            .or_else(|| {
                // Some replies carry the state as real child elements instead of text.
                e.child("state").and_then(|s| s.children.first().cloned())
            });
        let values = e
            .child("state_values")
            .map(|sv| {
                sv.children_named("value")
                    .filter_map(|v| v.attr("name").map(|n| (n.to_string(), v.text.clone())))
                    .collect()
            })
            .unwrap_or_default();
        AgentItem {
            id,
            name,
            driver: driver_base(&driver_file),
            driver_file,
            state,
            values,
            devicedata,
        }
    }

    /// One stored value by name.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// True for a Lua agent (its state is `<lua_gen_persisting>`).
    pub fn is_lua(&self) -> bool {
        self.state.as_ref().map(|s| s.name == "lua_gen_persisting").unwrap_or(false)
            || self.driver_file.to_ascii_lowercase().ends_with(".c4z")
    }

    /// `(name, value)` of every property a Lua agent has stored.
    pub fn lua_properties(&self) -> Vec<(String, String)> {
        let Some(st) = self.state.as_ref().filter(|s| s.name == "lua_gen_persisting") else {
            return Vec::new();
        };
        st.find_all("properties/property")
            .into_iter()
            .filter_map(|p| {
                let name = p.child_text("name")?.trim();
                if name.is_empty() {
                    return None;
                }
                Some((name.to_string(), p.child_text("value").unwrap_or("").to_string()))
            })
            .collect()
    }

    /// The Lua agent's `JSONPersistentData`, with Lua markers removed.
    pub fn json_persistent(&self) -> Option<Value> {
        let st = self.state.as_ref()?;
        let text = st.child_text("JSONPersistentData")?;
        match decode_value(text) {
            Decoded::Json(v) => Some(v),
            _ => None,
        }
    }

    /// What kind of editor this agent gets.
    pub fn kind(&self) -> &'static str {
        kind_of(&self.driver, &self.name)
    }
}

/// The editor kind for an agent: `lighting`, `scheduler`, `timer` or `generic`.
pub fn kind_of(driver: &str, name: &str) -> &'static str {
    let d = driver.to_ascii_lowercase();
    let n = name.trim().to_ascii_lowercase();
    if d.contains("agent_adv_lighting") || (d.is_empty() && n == "advanced lighting") {
        "lighting"
    } else if d.contains("agent_scheduler") || (d.is_empty() && n == "scheduler") {
        "scheduler"
    } else if d.contains("agent_timer") || (d.is_empty() && n == "timer") {
        "timer"
    } else {
        "generic"
    }
}

/// Agents that real Composer keeps out of its Agents list (they have no editor there).
/// Update Manager and the two of Z-Wave cannot be added again once they are gone (tried on 4.3.0).
pub fn is_system_agent(driver: &str) -> bool {
    const SYSTEM: &[&str] = &[
        "agent_updatemanager",
        "update manager",
        "z-wave",
        "agent_remoteaccess",
        "agent_diagnostics",
        "agent_zwave",
        "agent_driverupdate",
        "ovrc-sync-agent",
        "concierge_agent",
    ];
    let d = driver.to_ascii_lowercase();
    SYSTEM.iter().any(|s| d.contains(s))
}

/// The raw `<item>` of one agent with its stored settings.
///
/// The shared item tree is read with Composer's filter, which may leave the stored
/// settings out, so this asks for the one item (`GetItem`) and only falls back to the
/// shared tree or to an unfiltered read when that reply has no settings in it.
pub async fn agent_item(ctx: &Ctx, id: i64) -> AreaResult<std::sync::Arc<AgentItem>> {
    let key = format!("agents:item:{id}");
    ctx.cached(&key, Duration::from_secs(8), || async move {
        let items = ctx.items().await?;
        let node = items
            .by_id(id)
            .ok_or_else(|| AreaError::not_found(format!("There is no agent with id {id} in this project.")))?;
        if node.item_type != item_type::AGENT {
            return Err(AreaError::bad_request(format!("Item {id} ({}) is not an agent.", node.name)));
        }
        let has_state = |e: &Element| e.child("state").is_some() || e.child("state_values").is_some();
        if let Some(e) = items.element(id).filter(|e| has_state(e)) {
            return Ok(AgentItem::from_element(e));
        }
        let d = ctx.director().await?;
        let want = id.to_string();
        let one = d.get_item(id).await?.check()?;
        if let Some(e) = one
            .root
            .iter("item")
            .find(|e| e.child_text("id").map(str::trim) == Some(want.as_str()) && has_state(e))
        {
            return Ok(AgentItem::from_element(e));
        }
        let all = d.get_items(None).await?.check()?;
        if let Some(e) = all
            .root
            .iter("item")
            .find(|e| e.child_text("id").map(str::trim) == Some(want.as_str()))
        {
            return Ok(AgentItem::from_element(e));
        }
        match items.element(id) {
            Some(e) => Ok(AgentItem::from_element(e)),
            None => Err(AreaError::not_found(format!("The Director did not return agent {id}."))),
        }
    })
    .await
}

/// The id of the first agent of a kind (`lighting`, `scheduler`, `timer`).
pub async fn find_agent(ctx: &Ctx, kind: &str) -> AreaResult<i64> {
    let items = ctx.items().await?;
    for n in items.of_type(item_type::AGENT) {
        let file = n.driver_file.clone().unwrap_or_default();
        if kind_of(&driver_base(&file), &n.name) == kind {
            return Ok(n.id);
        }
    }
    let label = match kind {
        "lighting" => "Advanced Lighting",
        "scheduler" => "Scheduler",
        "timer" => "Timer",
        other => other,
    };
    Err(AreaError::not_found(format!("This project has no {label} agent.")))
}

/// Item id to name and room for everything in the project.
#[derive(Debug, Default)]
pub struct Names {
    map: HashMap<i64, (String, i64, String)>,
}

impl Names {
    /// Build from the shared item tree.
    pub async fn load(ctx: &Ctx) -> AreaResult<Names> {
        let items = ctx.items().await?;
        let mut map = HashMap::new();
        for n in items.all() {
            let mut room_id = 0;
            let mut room = String::new();
            for p in items.path(n.id) {
                if p.item_type == item_type::ROOM {
                    room_id = p.id;
                    room = p.name.clone();
                }
            }
            map.insert(n.id, (n.name.clone(), room_id, room));
        }
        Ok(Names { map })
    }

    /// For tests.
    pub fn from_pairs(pairs: &[(i64, &str, i64, &str)]) -> Names {
        Names {
            map: pairs
                .iter()
                .map(|(id, n, rid, r)| (*id, (n.to_string(), *rid, r.to_string())))
                .collect(),
        }
    }

    /// The item's name.
    pub fn name(&self, id: i64) -> Option<&str> {
        self.map.get(&id).map(|t| t.0.as_str())
    }

    /// The id of the room the item is in (0 when it is in none).
    pub fn room_id(&self, id: i64) -> i64 {
        self.map.get(&id).map(|t| t.1).unwrap_or(0)
    }

    /// The name of the room the item is in.
    pub fn room(&self, id: i64) -> &str {
        self.map.get(&id).map(|t| t.2.as_str()).unwrap_or("")
    }

    /// `Kitchen > Pendants`, or `Item 31` for an id that is not in the project.
    pub fn label(&self, id: i64) -> String {
        match self.map.get(&id) {
            Some((name, _, room)) if !room.is_empty() && room != name => format!("{room} > {name}"),
            Some((name, _, _)) => name.clone(),
            None => format!("Item {id}"),
        }
    }
}

/// `"True"`, `"true"`, `"1"` are true.
pub fn truthy(text: &str) -> bool {
    matches!(text.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on")
}

/// A whole number out of a child element.
pub fn child_i64(e: &Element, name: &str) -> Option<i64> {
    e.child_text(name).and_then(|t| t.trim().parse().ok())
}

/// A decimal number out of a child element.
pub fn child_f64(e: &Element, name: &str) -> Option<f64> {
    e.child_text(name).and_then(|t| t.trim().parse().ok())
}

/// Pretty-print an element tree with two-space indents.
pub fn pretty_xml(e: &Element) -> String {
    fn esc_text(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }
    fn walk(e: &Element, depth: usize, out: &mut String) {
        let pad = "  ".repeat(depth);
        out.push_str(&pad);
        out.push('<');
        out.push_str(&e.name);
        for (k, v) in &e.attrs {
            out.push_str(&format!(" {k}=\"{}\"", esc_text(v).replace('"', "&quot;")));
        }
        let text = e.text.trim();
        if e.children.is_empty() {
            if text.is_empty() {
                out.push_str("/>\n");
            } else {
                out.push_str(&format!(">{}</{}>\n", esc_text(text), e.name));
            }
            return;
        }
        out.push_str(">\n");
        if !text.is_empty() {
            out.push_str(&format!("{pad}  {}\n", esc_text(text)));
        }
        for c in &e.children {
            walk(c, depth + 1, out);
        }
        out.push_str(&format!("{pad}</{}>\n", e.name));
    }
    let mut out = String::new();
    walk(e, 0, &mut out);
    out
}

/// A fault an agent wrote into its reply body instead of a Director fault:
/// `<failure>Name in use</failure>`, `<reason>..</reason>`, `<error>..</error>`.
pub fn agent_failure(root: &Element) -> Option<String> {
    for tag in ["failure", "fail", "reason", "error", "error_message"] {
        // The lighting agent names the lights it did not take in there. That is told by reading the scene.
        if let Some(e) = root.iter(tag).next().filter(|e| e.child("MEMBER_ID").is_none()) {
            let t = e.text_content();
            let t = t.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// JSON for a decoded stored value, with secrets removed.
pub fn decoded_json(name: &str, d: &Decoded) -> Value {
    if is_secret_name(name) && !matches!(d, Decoded::Empty) {
        return json!({ "name": name, "kind": "hidden", "text": HIDDEN });
    }
    match d {
        Decoded::Empty => json!({ "name": name, "kind": "empty", "text": "" }),
        Decoded::Json(v) => {
            let mut v = v.clone();
            redact_json(&mut v);
            json!({ "name": name, "kind": "json", "value": v })
        }
        Decoded::Xml(e) => {
            let mut e = e.clone();
            redact_element(&mut e);
            json!({ "name": name, "kind": "xml", "text": pretty_xml(&e) })
        }
        Decoded::Encrypted(n) => {
            json!({ "name": name, "kind": "encrypted", "text": format!("Encrypted by the agent ({n} characters). It cannot be read here.") })
        }
        Decoded::Text(t) => json!({ "name": name, "kind": "text", "text": t }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_recognised() {
        for n in ["password", "Passphrase", "wifi_psk", "PIN", "ValidPinCodes", "key", "api_key", "authToken", "Admin Password"] {
            assert!(is_secret_name(n), "{n}");
        }
        for n in ["name", "KeyByRoom", "pinned", "mapping", "monkey", "passive", "description", "Opening", "keypad"] {
            assert!(!is_secret_name(n), "{n}");
        }
    }

    #[test]
    fn redacts_xml_and_json() {
        let mut e = Element::parse(
            "<a><device><name>Panel</name><password>abc</password><key>k</key></device>\
             <property><name>Wi-Fi Password</name><value>hunter2</value></property><t pin=\"1234\"/></a>",
        )
        .unwrap();
        redact_element(&mut e);
        let xml = e.to_xml();
        assert!(!xml.contains("abc") && !xml.contains("hunter2") && !xml.contains("1234"), "{xml}");
        assert!(xml.contains("Panel"));

        let mut v = json!({ "Networks": [{ "name": "Example", "passphrase": "p4ss" }], "n": 1 });
        redact_json(&mut v);
        assert_eq!(v["Networks"][0]["passphrase"], HIDDEN);
        assert_eq!(v["Networks"][0]["name"], "Example");
    }

    #[test]
    fn lua_json() {
        let v = json!({ ":index:2": "b", ":index:1": { ":boolean:": true }, });
        assert_eq!(lua_json_normalize(v), json!([true, "b"]));
        let v = json!({ "a": { ":number:": 5 }, "b": { "x": 1 } });
        assert_eq!(lua_json_normalize(v), json!({ "a": 5, "b": { "x": 1 } }));
    }

    #[test]
    fn decodes_values() {
        assert_eq!(decode_value(""), Decoded::Empty);
        assert!(matches!(decode_value("<entries><entry/></entries>"), Decoded::Xml(_)));
        assert_eq!(decode_value("{\":boolean:\":true}"), Decoded::Json(json!(true)));
        assert!(matches!(decode_value("T3dqQTZTS2lUNHBGYjVrVXE3SkYwNlhtT1Y1b2xo"), Decoded::Encrypted(_)));
        assert_eq!(decode_value("2.0.0.0"), Decoded::Text("2.0.0.0".into()));
        assert_eq!(decode_value("15"), Decoded::Json(json!(15)));
    }

    #[test]
    fn reads_an_agent_item() {
        let e = Element::parse(
            "<item><id>100120</id><name>Timer</name><type>9</type>\
             <itemdata><config_data_file>control4_agent_timer.c4i</config_data_file></itemdata>\
             <state>&lt;timers&gt;&lt;timer name=\"Test\" id=\"1\" timeval=\"60000\" repeating=\"0\"/&gt;&lt;/timers&gt;</state>\
             <state_values><value name=\"current_id\">15</value></state_values></item>",
        )
        .unwrap();
        let a = AgentItem::from_element(&e);
        assert_eq!((a.id, a.name.as_str(), a.driver.as_str(), a.kind()), (100120, "Timer", "control4_agent_timer", "timer"));
        assert_eq!(a.state.as_ref().unwrap().name, "timers");
        assert_eq!(a.value("current_id"), Some("15"));
        assert!(!a.is_lua());
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_of("control4_agent_adv_lighting", "Advanced Lighting"), "lighting");
        assert_eq!(kind_of("control4_agent_scheduler", "Scheduler"), "scheduler");
        assert_eq!(kind_of("", "Timer"), "timer");
        assert_eq!(kind_of("control4_agent_zwave_scenes", "Z-Wave Scenes"), "generic");
        assert!(is_system_agent("control4_agent_updatemanager") && is_system_agent("Update Manager.c4i") && is_system_agent("Z-Wave.c4i"));
        assert!(!is_system_agent("control4_agent_backup"));
    }
}
