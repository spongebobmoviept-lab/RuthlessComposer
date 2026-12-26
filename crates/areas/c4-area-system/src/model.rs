//! What the project looks like to System Design: which items are locations, which are
//! devices, which driver definition belongs to an item, and how an item's stored state
//! is read. Everything here only decodes replies; nothing is sent.

use std::collections::HashMap;

use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, Items, Value};

/// The driver definitions `GetItems` sends once per driver, by `device_data_ref`.
pub struct Defs<'a> {
    map: HashMap<&'a str, &'a Element>,
}

impl<'a> Defs<'a> {
    /// Index the `<config_data_files>` block of the item tree.
    pub fn new(items: &'a Items) -> Defs<'a> {
        let mut map = HashMap::new();
        let root = &items.response.root;
        let block = root
            .find("systemitems/config_data_files")
            .or_else(|| root.iter("config_data_files").next());
        if let Some(block) = block {
            for c in block.children_named("config_data_file") {
                if let (Some(r), Some(dd)) = (c.attr("device_data_ref"), c.child("devicedata")) {
                    map.insert(r, dd);
                }
            }
        }
        Defs { map }
    }

    /// The `<devicedata>` of one reference.
    pub fn get(&self, reference: Option<&str>) -> Option<&'a Element> {
        reference.and_then(|r| self.map.get(r).copied())
    }

    /// The definition of an item (through its `device_data_ref`).
    pub fn of(&self, n: &ItemNode) -> Option<&'a Element> {
        self.get(n.driver_ref.as_deref())
    }
}

/// `light_v2.c4i` -> `light_v2`.
pub fn stem(file: &str) -> &str {
    let lower = file.to_ascii_lowercase();
    if lower.ends_with(".c4i") || lower.ends_with(".c4z") {
        &file[..file.len() - 4]
    } else {
        file
    }
}

fn txt<'e>(e: Option<&'e Element>, name: &str) -> &'e str {
    e.and_then(|e| e.child_text(name)).map(str::trim).unwrap_or("")
}

/// How System Design sees one selected item: the item, the driver item that owns it and
/// the proxies of that driver.
pub struct Resolved<'a> {
    /// The driver item (type 6) the item belongs to, or the item itself.
    pub device: &'a ItemNode,
    /// The proxies (type 7) of that driver, in project order.
    pub proxies: Vec<&'a ItemNode>,
}

/// Work out the driver item and proxies around an item.
pub fn resolve<'a>(items: &'a Items, node: &'a ItemNode) -> Resolved<'a> {
    let device = if node.item_type == t::PROXY {
        match items.by_id(node.parent) {
            Some(p) if p.item_type == t::DRIVER => p,
            _ => node,
        }
    } else {
        node
    };
    let proxies = if device.item_type == t::DRIVER {
        device.children.iter().filter(|c| c.item_type == t::PROXY).collect()
    } else {
        Vec::new()
    };
    Resolved { device, proxies }
}

/// The item a tree row stands for when a driver item is asked for: its first proxy.
pub fn shown<'a>(device: &'a ItemNode) -> &'a ItemNode {
    if device.item_type == t::DRIVER {
        device.children.iter().find(|c| c.item_type == t::PROXY).unwrap_or(device)
    } else {
        device
    }
}

/// The proxy kind of an item (`light_v2`, `tv`, `uibutton`...), or empty.
pub fn proxy_kind(items: &Items, defs: &Defs, n: &ItemNode) -> String {
    match n.item_type {
        t::PROXY => {
            let under_driver = items.by_id(n.parent).is_some_and(|p| p.item_type == t::DRIVER);
            let file = n.driver_file.as_deref().unwrap_or("");
            if under_driver && !file.is_empty() {
                stem(file).to_string()
            } else {
                let dd = defs.of(n);
                let p = txt(dd, "proxy");
                if !p.is_empty() {
                    p.to_string()
                } else {
                    txt(dd, "control").to_string()
                }
            }
        }
        t::DRIVER => {
            let first = shown(n);
            if first.id != n.id {
                proxy_kind(items, defs, first)
            } else {
                let dd = defs.of(n);
                let p = txt(dd, "proxy");
                if p.is_empty() { txt(dd, "control").to_string() } else { p.to_string() }
            }
        }
        _ => String::new(),
    }
}

/// The driver file an item was added from (`x.c4z`, `x.c4i`).
pub fn driver_file(items: &Items, n: &ItemNode) -> Option<String> {
    match n.item_type {
        t::DRIVER => n.driver_file.clone().or_else(|| n.driver_ref.clone()),
        t::PROXY => match items.by_id(n.parent) {
            Some(p) if p.item_type == t::DRIVER => p.driver_file.clone().or_else(|| p.driver_ref.clone()),
            _ => n.driver_file.clone(),
        },
        _ => n.driver_file.clone(),
    }
}

/// Composer's category of an item (`Lights`, `Audio/Video`...), from the driver definition.
pub fn category(defs: &Defs, device: &ItemNode, proxy: &ItemNode) -> String {
    for n in [proxy, device] {
        if let Some(dd) = defs.of(n) {
            if let Some(c) = dd.find_text("composer_categories/category") {
                let c = c.trim();
                if !c.is_empty() {
                    return c.to_string();
                }
            }
        }
    }
    String::new()
}

/// The plain kind of an item for the UI.
pub fn kind(n: &ItemNode) -> &'static str {
    match n.item_type {
        t::PROJECT => "project",
        t::SITE => "site",
        t::BUILDING => "building",
        t::FLOOR => "floor",
        t::ROOM => "room",
        t::DRIVER => "device",
        t::PROXY => "device",
        t::AGENT => "agent",
        _ => "other",
    }
}

/// The icon name the UI asks the icon set for.
pub fn icon(kind: &str, proxy: &str, category: &str) -> &'static str {
    match kind {
        "project" => return "project",
        "site" => return "site",
        "building" => return "building",
        "floor" => return "floor",
        "room" => return "room",
        "agent" => return "agent",
        _ => {}
    }
    /// The first word that is in the name of the part decides: the particular stands before the general.
    const NAMES: &[(&str, &[&str])] = &[
        ("network", &["ethernet"]),
        // What stands in a lighting panel feeds lights, and is none.
        ("module-0-10v", &["0-10v_module"]),
        ("dimmer-module", &["dimmer_module", "fpd_module"]),
        ("relay-module", &["relay_module", "switch_module"]),
        ("slot-panel", &["din_rail_2_panel", "din_rail_5_panel"]),
        ("pool", &["pool"]),
        ("fireplace", &["fireplace"]),
        ("voice", &["voiceinput", "voice_input"]),
        ("light", &["light", "dimmer", "switch_gen"]),
        ("controller", &["controller", "control4_ea", "control4_core", "control4_ca", "control4_hc"]),
        ("touchscreen", &["uidevice", "touchscreen"]),
        ("remote", &["sr150", "sr250", "sr260", "srh", "remote"]),
        ("projector", &["projector"]),
        ("tv", &["television", "plasma"]),
        ("tuner", &["tuner"]),
        ("receiver", &["receiver"]),
        // A switch only passes on what comes in.
        ("video-switch", &["avswitch"]),
        ("audio-switch", &["aswitch", "audioswitch"]),
        ("amplifier", &["amp"]),
        ("music", &["media_service", "digitalaudio"]),
        ("disc", &["dvd", "disc", "bluray"]),
        ("satellite", &["satellite", "cable"]),
        ("media-player", &["media_player", "vcr"]),
        ("thermostat", &["thermostat", "hvac"]),
        ("fan", &["fan"]),
        ("blinds", &["blind", "shade", "drape"]),
        ("camera", &["camera", "nvr"]),
        ("doorstation", &["doorstation", "intercom"]),
        ("lock", &["lock"]),
        ("security", &["security", "alarm"]),
        ("keypad", &["keypad"]),
        ("garage", &["garage"]),
        ("motion", &["motion"]),
        ("relay", &["relay"]),
        ("sensor", &["sensor", "contact"]),
        ("grid", &["uibutton"]),
        ("zigbee", &["zigbee"]),
        ("network", &["network", "bridge", "hub"]),
    ];
    let p = proxy.to_ascii_lowercase();
    if p == "tv" {
        return "tv";
    }
    if let Some((icon, _)) = NAMES.iter().find(|(_, words)| words.iter().any(|w| p.contains(w))) {
        return icon;
    }
    match category {
        "Lights" | "Lighting" => "light",
        "Audio/Video" => "media-player",
        "Cameras" | "Camera" => "camera",
        "Comfort" | "HVAC" => "thermostat",
        "Controllers" => "controller",
        "User Interface" => "touchscreen",
        "Security" => "security",
        "Sensors" => "sensor",
        "Motorization" => "blinds",
        "Pool" | "Pool and Spa" => "pool",
        _ => "device",
    }
}

/// The stored state of an item as an element. The Director sends it either as XML text
/// inside `<state>` or as child elements.
pub fn state_of(item: &Element) -> Option<Element> {
    let st = item.child("state")?;
    if let Some(first) = st.children.first() {
        return Some(first.clone());
    }
    let text = st.text.trim();
    if text.is_empty() {
        return None;
    }
    Element::parse(text).ok()
}

/// The current values of a driver's properties, by name, from its stored state.
pub fn property_values(state: Option<&Element>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(st) = state {
        for p in st.iter("property") {
            if let Some(name) = p.child_text("name") {
                out.insert(name.to_string(), p.child_text("value").unwrap_or("").to_string());
            }
        }
    }
    out
}

/// True for a name whose value must never be shown (passwords, keys, tokens).
pub fn is_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["password", "passwd", "secret", "user_code", "usercode", "pin_code", "pincode", "access_code", "door_code", "token", "netkey", "network_key", "networkkey", "security_key", "linkkey", "link_key", "api_key", "apikey", "privatekey", "private_key"]
        .iter()
        .any(|s| n.contains(s))
        || n == "pin"
        || n == "key"
        || n.ends_with("_key")
        || n.ends_with(" key")
        || n.ends_with("_pin")
}

/// The leaf values of a stored state as `path -> value` rows for display. Driver
/// properties and saved driver data are left out (they have their own grid), secrets are
/// blanked.
pub fn state_rows(state: &Element, limit: usize) -> Vec<Value> {
    fn walk(e: &Element, path: &str, out: &mut Vec<Value>, limit: usize) {
        if out.len() >= limit {
            return;
        }
        for c in &e.children {
            if matches!(c.name.as_str(), "properties" | "JSONPersistentData" | "PersistentData") {
                continue;
            }
            let p = if path.is_empty() { c.name.clone() } else { format!("{path} / {}", c.name) };
            if c.children.is_empty() {
                let secret = is_secret_name(&c.name);
                let mut value = if secret { String::new() } else { c.text.trim().to_string() };
                if value.len() > 400 {
                    value.truncate(400);
                    value.push_str("...");
                }
                let mut row = json!({ "name": p, "value": value, "secret": secret });
                if !c.attrs.is_empty() {
                    let attrs: serde_json::Map<String, Value> = c
                        .attrs
                        .iter()
                        .map(|(k, v)| (k.clone(), Value::String(if is_secret_name(k) { String::new() } else { v.clone() })))
                        .collect();
                    row["attrs"] = Value::Object(attrs);
                }
                out.push(row);
                if out.len() >= limit {
                    return;
                }
            } else {
                walk(c, &p, out, limit);
            }
        }
    }
    let mut out = Vec::new();
    if state.children.is_empty() {
        let v = state.text.trim();
        if !v.is_empty() {
            out.push(json!({ "name": state.name, "value": v, "secret": is_secret_name(&state.name) }));
        }
    } else {
        walk(state, "", &mut out, limit);
    }
    out
}

/// A copy of an element with every secret value blanked: tags and attributes with a secret
/// name, and the `<value>` of properties named in `secret_props`.
pub fn masked(e: &Element, secret_props: &dyn Fn(&str) -> bool) -> Element {
    let mut out = e.clone();
    fn go(e: &mut Element, secret_props: &dyn Fn(&str) -> bool) {
        if is_secret_name(&e.name) {
            e.text = String::new();
            e.children.clear();
            return;
        }
        for (k, v) in e.attrs.iter_mut() {
            if is_secret_name(k) {
                v.clear();
            }
        }
        if e.name == "property" {
            let name = e.child_text("name").unwrap_or("").to_string();
            if is_secret_name(&name) || secret_props(&name) {
                for c in e.children.iter_mut() {
                    if c.name == "value" || c.name == "default" {
                        c.text = String::new();
                    }
                }
            }
        }
        if e.name == "state" && e.children.is_empty() && e.text.trim_start().starts_with('<') {
            if let Ok(mut inner) = Element::parse(e.text.trim()) {
                go(&mut inner, secret_props);
                e.text = inner.to_xml();
            }
        }
        for c in e.children.iter_mut() {
            go(c, secret_props);
        }
    }
    go(&mut out, secret_props);
    out
}

/// The `<item>` with this id inside a reply (`GetItem` wraps it differently from `GetItems`).
pub fn item_in<'e>(root: &'e Element, id: i64) -> Option<&'e Element> {
    let want = id.to_string();
    root.iter("item")
        .find(|e| e.child_text("id").map(str::trim) == Some(want.as_str()))
}
