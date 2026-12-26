//! The Navigator model: what a customer sees, worked out from the project tree and the
//! variables. Nothing here talks to the Director, so all of it is tested offline.
//!
//! Where the facts come from (all seen on the lab, Director 3.4.2):
//!
//! * A room is an item of type 8. Its devices are the proxy items (type 7) below it; a
//!   proxy's kind is the file name of its proxy driver (`light_v2.c4i`, `tv.c4i`, ...), or
//!   for the few items that have no proxy driver, the `<proxy>` name of the item itself.
//! * Live state is in the variables of the proxy item (`LIGHT_STATE`, `Brightness Percent`,
//!   `HVAC_MODE`, ...) and of the room (`CURRENT_SELECTED_DEVICE`, `CURRENT_VOLUME`, ...).
//! * The room's `<state>` holds its Navigator settings: `RoomHidden`, `TempHidden`,
//!   `EqHidden` and one ordered list per menu (`OrderedWatchList`, ...), each entry a
//!   `deviceid`, an `order` and a `hidden` flag.

use crate::home::Able;
use c4_ctx::c4_core::decode::{ItemNode, Variable};
use c4_ctx::c4_core::{item_type, Element};
use c4_ctx::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// What a device is to the Navigator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A light or a switched load.
    Light,
    /// A thermostat.
    Thermostat,
    /// A fan.
    Fan,
    /// Something a room can watch or listen to, or that carries sound or picture.
    Av,
    /// A shade or blind.
    Shade,
    /// A door lock.
    Lock,
    /// A camera.
    Camera,
    /// A security panel or partition.
    Security,
    /// A contact: a door, a window, motion, smoke.
    Sensor,
    /// A relay: a garage door, a gate, a fireplace, a screen.
    Relay,
    /// A handheld remote.
    Remote,
    /// A keypad.
    Keypad,
    /// A touch screen or another on-screen Navigator.
    Screen,
    /// An intercom or door station.
    Intercom,
    /// A button on the Navigator's home screen (an "experience" driver).
    Button,
    /// The controller itself.
    Controller,
    /// Anything else.
    Other,
}

impl Kind {
    /// The name used in the JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Light => "light",
            Kind::Thermostat => "thermostat",
            Kind::Fan => "fan",
            Kind::Av => "av",
            Kind::Shade => "shade",
            Kind::Lock => "lock",
            Kind::Camera => "camera",
            Kind::Security => "security",
            Kind::Sensor => "sensor",
            Kind::Relay => "relay",
            Kind::Remote => "remote",
            Kind::Keypad => "keypad",
            Kind::Screen => "screen",
            Kind::Intercom => "intercom",
            Kind::Button => "button",
            Kind::Controller => "controller",
            Kind::Other => "other",
        }
    }
}

/// The proxy name of an item: the stem of its proxy driver file, else its `<proxy>` name.
/// Lower case. `light_v2.c4i` gives `light_v2`.
pub fn proxy_name(node: &ItemNode) -> String {
    let from_file = node.driver_file.as_deref().and_then(|f| {
        let f = f.trim();
        // Only the stock proxy drivers are `.c4i` files named after the proxy. A `.c4z` is a
        // device driver and says nothing about the kind.
        f.strip_suffix(".c4i").map(|stem| stem.to_ascii_lowercase())
    });
    let from_proxy = node.proxy.as_deref().map(|p| p.trim().to_ascii_lowercase());
    match (from_file, from_proxy) {
        (Some(f), Some(p)) => {
            if classify(&f) != Kind::Other {
                f
            } else {
                p
            }
        }
        (Some(f), None) => f,
        (None, Some(p)) => p,
        (None, None) => String::new(),
    }
}

/// The Navigator kind of a proxy name.
pub fn classify(proxy: &str) -> Kind {
    match proxy {
        "light_v2" | "light" => Kind::Light,
        "thermostatv2" | "thermostat" | "hvac" => Kind::Thermostat,
        "fan" => Kind::Fan,
        "tv" | "receiver" | "media_player" | "media_service" | "dvd" | "avswitch" | "amplifier" | "tuner"
        | "tunerxm" | "satellite" | "cable" | "cd" | "vcr" | "discchanger" | "projector" | "plasma"
        | "control4_digitalaudio" | "audioswitch" | "dvr" | "xm" | "ipod" => Kind::Av,
        "blind" | "blindv2" => Kind::Shade,
        "lock" => Kind::Lock,
        "camera" => Kind::Camera,
        "security" | "securitypanel" | "securitypartition" => Kind::Security,
        "contactsingle" | "contact_sensor" | "motionsensor" => Kind::Sensor,
        "relaysingle" | "relaycontact" | "relay" => Kind::Relay,
        "uibutton" => Kind::Button,
        "uidevice" => Kind::Screen,
        "controller" => Kind::Controller,
        "intercomproxy" | "doorstation" => Kind::Intercom,
        "keypad_proxy" | "room_control_keypad" | "control4_keypad" => Kind::Keypad,
        p if p.starts_with("control4_sr") || p.starts_with("control4_remote") => Kind::Remote,
        // The parts that ship with Control4: `contactsingle_doorcontactsensor_c4`, `relaysingle_relay_c4`, ...
        p if p.starts_with("contactsingle_") => Kind::Sensor,
        p if p.starts_with("relaysingle_") || p.starts_with("relaycontact_") => Kind::Relay,
        _ => Kind::Other,
    }
}

/// True for the text forms the Director uses for "yes": `1`, `True`, `true`, `On`.
pub fn truthy(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes")
}

/// A number out of a variable value, if it is one.
pub fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn whole(s: &str) -> Option<i64> {
    number(s).map(|v| v.round() as i64)
}

/// Variables by device and name, with the id each one has (events name the id).
#[derive(Debug, Default)]
pub struct VarIndex {
    by_name: HashMap<(i64, String), (i64, String)>,
}

impl VarIndex {
    /// Index a decoded `GetVariables` reply.
    pub fn new(vars: &[Variable]) -> VarIndex {
        let mut by_name = HashMap::with_capacity(vars.len());
        for v in vars {
            by_name
                .entry((v.device_id, v.name.clone()))
                .or_insert((v.variable_id, v.value.clone()));
        }
        VarIndex { by_name }
    }

    /// The value of a variable.
    pub fn value(&self, device: i64, name: &str) -> Option<&str> {
        self.by_name.get(&(device, name.to_string())).map(|(_, v)| v.as_str())
    }

    /// The id of a variable.
    pub fn id(&self, device: i64, name: &str) -> Option<i64> {
        self.by_name.get(&(device, name.to_string())).map(|(id, _)| *id)
    }

    /// True when the device has this variable.
    pub fn has(&self, device: i64, name: &str) -> bool {
        self.by_name.contains_key(&(device, name.to_string()))
    }
}

/// How a variable value becomes a JSON value in the model. The UI uses the same names to
/// apply `OnVariableChanged` events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum As {
    /// `true` / `false`.
    Bool,
    /// A whole number, or `null`.
    Int,
    /// A number, or `null`.
    Float,
    /// Text as it is.
    Text,
    /// A comma list, as an array of trimmed non-empty strings.
    List,
}

impl As {
    fn name(self) -> &'static str {
        match self {
            As::Bool => "bool",
            As::Int => "int",
            As::Float => "float",
            As::Text => "text",
            As::List => "list",
        }
    }

    /// Convert a variable value.
    pub fn convert(self, raw: &str) -> Value {
        match self {
            As::Bool => json!(truthy(raw)),
            As::Int => whole(raw).map(|v| json!(v)).unwrap_or(Value::Null),
            As::Float => number(raw).map(|v| json!(v)).unwrap_or(Value::Null),
            As::Text => json!(raw.trim()),
            As::List => json!(raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()),
        }
    }
}

/// Collects, while the model is built, which variable feeds which field, so the UI can
/// apply variable events without asking again.
#[derive(Debug, Default)]
pub struct Watch {
    map: BTreeMap<String, Value>,
}

impl Watch {
    /// Read a variable into `obj[field]` and remember where it came from. Returns the raw
    /// value. A missing variable leaves the field out.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bind(
        &mut self,
        vars: &VarIndex,
        obj: &mut serde_json::Map<String, Value>,
        group: &str,
        owner: i64,
        room: i64,
        device: i64,
        var: &str,
        field: &str,
        conv: As,
    ) -> Option<String> {
        let raw = vars.value(device, var)?.to_string();
        obj.insert(field.to_string(), conv.convert(&raw));
        if let Some(var_id) = vars.id(device, var) {
            self.map.insert(
                format!("{device}:{var_id}"),
                json!({ "group": group, "id": owner, "room": room, "field": field, "as": conv.name(), "var": var }),
            );
        }
        Some(raw)
    }

    /// A variable whose change means "read the model again" (it changes what is shown, not
    /// just a value).
    fn reload_on(&mut self, vars: &VarIndex, device: i64, var: &str) {
        if let Some(var_id) = vars.id(device, var) {
            self.map
                .entry(format!("{device}:{var_id}"))
                .or_insert_with(|| json!({ "group": "reload", "var": var }));
        }
    }

    /// The finished table: `"<device>:<variable id>"` to where the value goes.
    pub fn into_value(self) -> Value {
        Value::Object(self.map.into_iter().collect())
    }
}

/// One entry of a room menu list (`OrderedWatchList`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    /// Device id. Ids above the project's range are the Navigator's own built-in entries.
    pub device: i64,
    /// Sort key; lower comes first.
    pub order: u64,
    /// Hidden in this menu.
    pub hidden: bool,
}

/// The Navigator settings a room keeps in its `<state>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoomSettings {
    /// "Hide Room in Location Menu".
    pub room_hidden: Option<bool>,
    /// "Hide Room's Thermostat".
    pub temp_hidden: Option<bool>,
    /// The inverse of "Show EQ in Navigator".
    pub eq_hidden: Option<bool>,
    /// Announcements are off in this room.
    pub announcements_disabled: Option<bool>,
    /// "Enable Default Volume".
    pub use_default_volumes: Option<bool>,
    /// Default volume for Listen.
    pub default_audio_volume: Option<i64>,
    /// Default volume for Watch.
    pub default_video_volume: Option<i64>,
    /// "Mute When Paused".
    pub mute_when_paused: Option<bool>,
    /// The menus, by list name without `Ordered` and `List` (`Watch`, `Listen`, `Light`, ...).
    pub menus: Vec<(String, Vec<MenuEntry>)>,
}

/// The menus Composer shows under "Experience Menus" and "Submenu Filters", in its order,
/// with the name of the list that holds each one.
pub const MENUS: &[(&str, &str, &str)] = &[
    // (key, list name in the room state, label)
    ("comfort", "Comfort", "Comfort"),
    ("lights", "Light", "Lights"),
    ("listen", "Listen", "Listen"),
    ("security", "Security", "Security"),
    ("shades", "Blind", "Shades"),
    ("watch", "Watch", "Watch"),
    ("cameras", "Camera", "Cameras"),
    ("channels", "TV", "Channels"),
    ("scenes", "LightScene", "Lighting Scenes"),
    ("locks", "ContactRelay", "Locks & Sensors"),
    ("movies", "Movie", "Movies"),
    ("music", "Music", "Music"),
    ("pools", "Pool", "Pools"),
    ("stations", "Radio", "Stations"),
];

/// Decode a room's `<state>` text (`<RoomDeviceData>...`). Unknown or broken text gives
/// empty settings, never an error: the room is still shown.
pub fn room_settings(state_text: &str) -> RoomSettings {
    let mut out = RoomSettings::default();
    let text = state_text.trim();
    if text.is_empty() {
        return out;
    }
    let root = match Element::parse(text) {
        Ok(r) => r,
        Err(_) => return out,
    };
    let flag = |name: &str| root.child_text(name).map(truthy);
    let int = |name: &str| root.child_text(name).and_then(whole);
    out.room_hidden = flag("RoomHidden");
    out.temp_hidden = flag("TempHidden");
    out.eq_hidden = flag("EqHidden");
    out.announcements_disabled = flag("AnnouncementDisabled");
    out.use_default_volumes = flag("UseDefaultVolumes");
    out.default_audio_volume = int("DefaultAudioVolume");
    out.default_video_volume = int("DefaultVideoVolume");
    out.mute_when_paused = flag("MuteWhenPaused");
    for list in &root.children {
        let Some(name) = list.name.strip_prefix("Ordered").and_then(|n| n.strip_suffix("List")) else {
            continue;
        };
        // The Director writes some lists twice (seen: OrderedSecurityList). Keep the first.
        if out.menus.iter().any(|(n, _)| n == name) {
            continue;
        }
        let entries = list
            .children_named("device")
            .filter_map(|d| {
                Some(MenuEntry {
                    device: d.child_text("deviceid")?.trim().parse().ok()?,
                    order: d.child_text("order").and_then(|t| t.trim().parse().ok()).unwrap_or(u64::MAX),
                    hidden: d.child_text("hidden").map(truthy).unwrap_or(false),
                })
            })
            .collect();
        out.menus.push((name.to_string(), entries));
    }
    out
}

impl RoomSettings {
    /// One menu list by its name in the state (`Watch`, `Listen`, ...).
    pub fn menu(&self, list: &str) -> Option<&[MenuEntry]> {
        self.menus.iter().find(|(n, _)| n == list).map(|(_, e)| e.as_slice())
    }
}

/// A flat index of the project tree: every item by id, and the room each one sits in.
pub struct Project<'a> {
    by_id: HashMap<i64, &'a ItemNode>,
    room_of: HashMap<i64, i64>,
    rooms: Vec<&'a ItemNode>,
}

impl<'a> Project<'a> {
    /// Index a decoded item tree.
    pub fn new(tree: &'a [ItemNode]) -> Project<'a> {
        fn walk<'a>(n: &'a ItemNode, room: Option<i64>, p: &mut Project<'a>) {
            p.by_id.insert(n.id, n);
            let room = if n.item_type == item_type::ROOM {
                p.rooms.push(n);
                Some(n.id)
            } else {
                room
            };
            if let (Some(r), true) = (room, n.item_type != item_type::ROOM) {
                p.room_of.insert(n.id, r);
            }
            for c in &n.children {
                walk(c, room, p);
            }
        }
        let mut p = Project {
            by_id: HashMap::new(),
            room_of: HashMap::new(),
            rooms: Vec::new(),
        };
        for n in tree {
            walk(n, None, &mut p);
        }
        p
    }

    /// One item.
    pub fn item(&self, id: i64) -> Option<&'a ItemNode> {
        self.by_id.get(&id).copied()
    }

    /// Every room, in project order.
    pub fn rooms(&self) -> &[&'a ItemNode] {
        &self.rooms
    }

    /// The room an item sits in.
    pub fn room_of(&self, id: i64) -> Option<&'a ItemNode> {
        self.room_of.get(&id).and_then(|r| self.item(*r))
    }

    /// Names of the places above an item, outermost first, without the project itself.
    pub fn place(&self, id: i64) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = self.item(id).map(|n| n.parent).unwrap_or(0);
        let mut guard = 0;
        while cur > 0 && guard < 32 {
            guard += 1;
            match self.item(cur) {
                Some(n) => {
                    if n.item_type != item_type::PROJECT {
                        out.push(n.name.clone());
                    }
                    cur = n.parent;
                }
                None => break,
            }
        }
        out.reverse();
        out
    }

    /// The Navigator kind of an item.
    pub fn kind(&self, id: i64) -> Kind {
        self.item(id).map(|n| classify(&proxy_name(n))).unwrap_or(Kind::Other)
    }

    /// A short description of a device for a list: name, kind, proxy, room.
    pub fn describe(&self, id: i64) -> Option<Value> {
        let n = self.item(id)?;
        let proxy = proxy_name(n);
        let room = self.room_of(id);
        Some(json!({
            "id": n.id,
            "name": n.name,
            "kind": classify(&proxy).as_str(),
            "proxy": proxy,
            "room": room.map(|r| r.id),
            "room_name": room.map(|r| r.name.clone()),
        }))
    }
}

/// The proxy items of a room, each with the name of the driver item above it (the model
/// name, like "Adaptive Phase Dimmer") when there is one.
fn room_devices<'a>(room: &'a ItemNode) -> Vec<(&'a ItemNode, Option<&'a str>)> {
    fn walk<'a>(n: &'a ItemNode, model: Option<&'a str>, out: &mut Vec<(&'a ItemNode, Option<&'a str>)>) {
        for c in &n.children {
            match c.item_type {
                t if t == item_type::PROXY => {
                    out.push((c, model));
                    walk(c, model, out);
                }
                t if t == item_type::DRIVER => walk(c, Some(c.name.as_str()), out),
                t if t == item_type::ROOM => {}
                _ => walk(c, model, out),
            }
        }
    }
    let mut out = Vec::new();
    walk(room, None, &mut out);
    out
}

fn light(vars: &VarIndex, watch: &mut Watch, room: i64, node: &ItemNode, model: Option<&str>) -> Value {
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(node.id));
    o.insert("name".into(), json!(node.name));
    o.insert("model".into(), json!(model));
    let state = watch.bind(vars, &mut o, "light", node.id, room, node.id, "LIGHT_STATE", "on", As::Bool);
    let level = watch.bind(
        vars,
        &mut o,
        "light",
        node.id,
        room,
        node.id,
        "Brightness Percent",
        "level",
        As::Int,
    );
    let dimmable = level.is_some();
    if state.is_none() {
        // No on/off variable: on means a level above zero.
        let on = level.as_deref().and_then(whole).map(|l| l > 0);
        o.insert("on".into(), on.map(|b| json!(b)).unwrap_or(Value::Null));
    }
    if !dimmable {
        o.insert("level".into(), Value::Null);
    }
    o.insert("dimmable".into(), json!(dimmable));
    // When true the light has no on/off variable and "on" follows the level.
    o.insert("on_from_level".into(), json!(state.is_none()));
    o.insert(
        "color".into(),
        json!(vars.has(node.id, "Current Color Chromaticity")),
    );
    // What it shows: "x,y,mode" (mode 1 is a white), and the same white in Kelvin.
    watch.bind(vars, &mut o, "light", node.id, room, node.id, "Current Color Chromaticity", "chroma", As::Text);
    watch.bind(vars, &mut o, "light", node.id, room, node.id, "Current CCT", "kelvin", As::Int);
    o.insert("known".into(), json!(state.is_some() || dimmable));
    Value::Object(o)
}

fn thermostat(vars: &VarIndex, watch: &mut Watch, room: i64, node: &ItemNode, model: Option<&str>) -> Value {
    let id = node.id;
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(id));
    o.insert("name".into(), json!(node.name));
    o.insert("model".into(), json!(model));
    let scale = vars
        .value(id, "SCALE")
        .and_then(|s| s.trim().chars().next())
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| *c == 'C' || *c == 'F')
        .unwrap_or('F');
    o.insert("scale".into(), json!(scale.to_string()));
    watch.reload_on(vars, id, "SCALE");
    let mut bind = |var: &str, field: &str, conv: As| {
        watch.bind(vars, &mut o, "thermostat", id, room, id, var, field, conv);
    };
    let s = scale;
    bind(&format!("TEMPERATURE_{s}"), "temperature", As::Float);
    bind(&format!("HEAT_SETPOINT_{s}"), "heat_setpoint", As::Float);
    bind(&format!("COOL_SETPOINT_{s}"), "cool_setpoint", As::Float);
    bind(&format!("SINGLE_SETPOINT_{s}"), "single_setpoint", As::Float);
    bind(&format!("OUTDOOR_TEMPERATURE_{s}"), "outdoor_temperature", As::Float);
    bind("HUMIDITY", "humidity", As::Float);
    bind("HVAC_MODE", "hvac_mode", As::Text);
    bind("FAN_MODE", "fan_mode", As::Text);
    bind("HOLD_MODE", "hold_mode", As::Text);
    bind("HVAC_STATE", "hvac_state", As::Text);
    bind("FAN_STATE", "fan_state", As::Text);
    bind("PRESET", "preset", As::Text);
    bind("MESSAGE", "message", As::Text);
    bind("IS_CONNECTED", "connected", As::Bool);
    bind("HVAC_MODES_LIST", "hvac_modes", As::List);
    bind("FAN_MODES_LIST", "fan_modes", As::List);
    bind("HOLD_MODES_LIST", "hold_modes", As::List);
    Value::Object(o)
}

fn fan(vars: &VarIndex, watch: &mut Watch, room: i64, node: &ItemNode, model: Option<&str>) -> Value {
    let id = node.id;
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(id));
    o.insert("name".into(), json!(node.name));
    o.insert("model".into(), json!(model));
    watch.bind(vars, &mut o, "fan", id, room, id, "IS_ON", "on", As::Bool);
    watch.bind(vars, &mut o, "fan", id, room, id, "CURRENT_SPEED", "speed", As::Int);
    Value::Object(o)
}

/// The room's own audio and video state.
fn room_av(vars: &VarIndex, watch: &mut Watch, project: &Project, room: i64) -> Value {
    let mut o = serde_json::Map::new();
    let mut bind = |var: &str, field: &str, conv: As| {
        watch.bind(vars, &mut o, "av", room, room, room, var, field, conv);
    };
    bind("CURRENT_SELECTED_DEVICE", "selected", As::Int);
    bind("CURRENT_VIDEO_DEVICE", "video", As::Int);
    bind("CURRENT_AUDIO_DEVICE", "audio", As::Int);
    bind("PLAYING_AUDIO_DEVICE", "playing_audio", As::Int);
    bind("POWER_STATE", "power", As::Bool);
    bind("CURRENT_VOLUME", "volume", As::Int);
    bind("IS_MUTED", "muted", As::Bool);
    bind("HAS_DISCRETE_VOLUME", "discrete_volume", As::Bool);
    bind("HAS_DISCRETE_MUTE", "discrete_mute", As::Bool);
    bind("IN_NAVIGATION", "in_navigation", As::Bool);
    bind("TEMPERATURE_ID", "temperature_device", As::Int);
    bind("TEMPERATURE_CONTROL_ID", "temperature_control_device", As::Int);
    bind("SECURITY_SYSTEM_ID", "security_device", As::Int);
    bind("CURRENT_VOLUME_DEVICE_ID", "volume_device", As::Int);
    let name_of = |field: &str| -> Value {
        o.get(field)
            .and_then(Value::as_i64)
            .filter(|id| *id > 0)
            .and_then(|id| project.item(id))
            .map(|n| json!(n.name))
            .unwrap_or(Value::Null)
    };
    let selected_name = name_of("selected");
    let volume_device_name = name_of("volume_device");
    o.insert("selected_name".into(), selected_name);
    o.insert("volume_device_name".into(), volume_device_name);
    Value::Object(o)
}

/// The entries a menu has of its own, which are no devices: the room numbers them from
/// 4294966295 on. The names are the ones Composer shows for them (there in square brackets).
pub fn own_entry(id: i64) -> Option<&'static str> {
    Some(match id {
        4_294_966_295 => "Channels",
        4_294_966_296 => "Movies",
        4_294_966_297 => "Browse CDs",
        4_294_966_298 => "Sessions",
        4_294_966_299 => "Now Playing",
        4_294_966_300 => "Stations",
        4_294_966_301 => "Cameras",
        4_294_966_302 => "Locks & Sensors",
        4_294_966_303 => "Pools",
        4_294_966_304 => "Wakeup",
        4_294_966_305 => "Extras",
        4_294_966_306 => "Weather",
        4_294_966_307 => "Motorized Screens",
        4_294_966_308 => "MultiDisplay Manager",
        _ => return None,
    })
}

/// The menus of a room with the name and place of every device in them.
///
/// The scenes menu holds lighting scene numbers, not project items: `scenes` names them.
///
/// A menu the settings do not have is `unmade`: the room makes it when it is first asked for.
pub fn all_menus_json(project: &Project, settings: &RoomSettings, scenes: &HashMap<i64, String>) -> Value {
    let Value::Array(made) = menus_json(project, settings, scenes) else { return Value::Null };
    MENUS
        .iter()
        .filter_map(|(key, list, label)| {
            let there = made.iter().find(|m| m["key"] == *key).cloned();
            there.or_else(|| matches!(*list, "TV" | "Movie" | "Music" | "Radio").then(|| json!({ "key": key, "label": label, "visible": 0, "total": 0, "devices": [], "unmade": true })))
        })
        .collect()
}

/// Only the menus the settings have.
pub fn menus_json(project: &Project, settings: &RoomSettings, scenes: &HashMap<i64, String>) -> Value {
    let mut out = Vec::new();
    for (key, list, label) in MENUS {
        let Some(entries) = settings.menu(list) else {
            continue;
        };
        let mut rows: Vec<(u64, bool, Value)> = Vec::new();
        for e in entries {
            // Entries that are not project items are the menu's own built-in ones.
            let found = if *key == "scenes" {
                scenes.get(&e.device).map(|name| json!({ "id": e.device, "name": name, "kind": "scene" }))
            } else {
                project.describe(e.device).or_else(|| own_entry(e.device).map(|name| json!({ "id": e.device, "name": name, "kind": "menu" })))
            };
            let Some(mut d) = found else { continue };
            if let Some(m) = d.as_object_mut() {
                m.insert("order".into(), json!(e.order));
                m.insert("hidden".into(), json!(e.hidden));
            }
            rows.push((e.order, e.hidden, d));
        }
        rows.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        let visible = rows.iter().filter(|r| !r.1).count();
        out.push(json!({
            "key": key,
            "label": label,
            "visible": visible,
            "total": rows.len(),
            "devices": rows.into_iter().map(|r| r.2).collect::<Vec<_>>(),
        }));
    }
    Value::Array(out)
}

/// One room of the model. `state_text` is the room item's `<state>` text.
pub fn room_json<'b>(
    project: &Project,
    vars: &VarIndex,
    watch: &mut Watch,
    room: &ItemNode,
    state_text: &str,
    able: impl Fn(i64) -> Option<&'b Able>,
) -> (Value, RoomSettings) {
    let settings = room_settings(state_text);
    let mut lights = Vec::new();
    let mut climate = Vec::new();
    let mut fans = Vec::new();
    let mut others = Vec::new();
    for (node, model) in room_devices(room) {
        match classify(&proxy_name(node)) {
            Kind::Light => lights.push(light(vars, watch, room.id, node, model)),
            Kind::Thermostat => {
                let mut t = thermostat(vars, watch, room.id, node, model);
                // A thermostat without an outside sensor reports 0 for it: say that it has none.
                if let (Some(has), Some(o)) = (able(node.id).and_then(|a| a.outdoor), t.as_object_mut()) {
                    o.insert("has_outdoor".into(), json!(has));
                }
                climate.push(t)
            }
            Kind::Fan => {
                let mut f = fan(vars, watch, room.id, node, model);
                if let (Some(n), Some(o)) = (able(node.id).and_then(|a| a.speeds), f.as_object_mut()) {
                    o.insert("speeds".into(), json!(n));
                }
                fans.push(f)
            }
            _ => others.push(crate::home::other(vars, watch, room.id, node, model, able(node.id))),
        }
    }
    // Lights in the order the customer sees them (the room's Lights menu), then the rest.
    if let Some(menu) = settings.menu("Light") {
        let rank: HashMap<i64, u64> = menu.iter().map(|e| (e.device, e.order)).collect();
        lights.sort_by_key(|l| {
            let id = l.get("id").and_then(Value::as_i64).unwrap_or(0);
            rank.get(&id).copied().unwrap_or(u64::MAX)
        });
    }
    let hidden_var = vars.value(room.id, "ROOM_HIDDEN").map(truthy);
    let place = project.place(room.id);
    let value = json!({
        "id": room.id,
        "name": room.name,
        "place": place,
        "floor": place.last(),
        "hidden": settings.room_hidden.or(hidden_var).unwrap_or(false),
        "temp_hidden": settings.temp_hidden.unwrap_or(false),
        "eq_hidden": settings.eq_hidden,
        "lights": lights,
        "climate": climate,
        "fans": fans,
        "others": others,
        "av": room_av(vars, watch, project, room.id),
        "counts": {
            "watch": settings.menu("Watch").map(|m| m.iter().filter(|e| !e.hidden && project.item(e.device).is_some()).count()),
            "listen": settings.menu("Listen").map(|m| m.iter().filter(|e| !e.hidden && project.item(e.device).is_some()).count()),
        },
    });
    (value, settings)
}

/// The text of a room item's `<state>`, from the raw `GetItems` element of that room.
pub fn state_text(room_element: Option<&Element>) -> &str {
    room_element.and_then(|e| e.child_text("state")).unwrap_or("")
}

/// The settings text of each wanted room, from a reply that holds `<item>` elements with a
/// `<state>` (`GetMultipleItems`, `GetItems` without a filter). Rooms without one are left out.
pub fn room_states(root: &Element, rooms: &[i64]) -> HashMap<i64, String> {
    let mut out = HashMap::new();
    for e in root.iter("item") {
        let Some(id) = e.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()) else {
            continue;
        };
        if !rooms.contains(&id) {
            continue;
        }
        let text = state_text(Some(e));
        if !text.trim().is_empty() {
            out.entry(id).or_insert_with(|| text.to_string());
        }
    }
    out
}

/// The whole model: every room with its devices and live state, plus the table that says
/// which variable feeds which field.
pub fn build<'a>(
    tree: &[ItemNode],
    vars: &[Variable],
    room_state: impl Fn(i64) -> Option<&'a str>,
    able: impl Fn(i64) -> Option<&'a Able>,
) -> Value {
    let project = Project::new(tree);
    let index = VarIndex::new(vars);
    let mut watch = Watch::default();
    let mut rooms = Vec::new();
    for room in project.rooms() {
        let text = room_state(room.id).unwrap_or("");
        let (value, _) = room_json(&project, &index, &mut watch, room, text, &able);
        rooms.push(value);
    }
    json!({
        "room_count": rooms.len(),
        "rooms": rooms,
        "watch": watch.into_value(),
    })
}

/// The entries of a `<sources>` reply (`GET_VIDEO_DEVICES`, `GET_AUDIO_DEVICES`): the device
/// id and how it reaches the room (`HDMI`, `RF_MINI_APP`, `VIDEO_SELECTION`, ...).
pub fn sources(root: &Element) -> Vec<(i64, String)> {
    root.iter("source")
        .filter_map(|s| {
            let id = s.child_text("id")?.trim().parse().ok()?;
            Some((id, s.child_text("type").unwrap_or("").trim().to_string()))
        })
        .collect()
}

/// A source list for the UI: every device the Director says the room can use, with its
/// name and place, in the order of the room's menu, hidden ones last.
pub fn sources_json(project: &Project, list: &[(i64, String)], menu: Option<&[MenuEntry]>) -> Vec<Value> {
    let rank: HashMap<i64, &MenuEntry> = menu.unwrap_or(&[]).iter().map(|e| (e.device, e)).collect();
    let mut rows: Vec<(bool, u64, String, Value)> = Vec::new();
    for (id, path) in list {
        let Some(mut d) = project.describe(*id) else {
            continue;
        };
        let entry = rank.get(id);
        // A device the menu does not list is not shown to the customer. When the room has
        // no such menu at all (its settings could not be read) nothing is called hidden.
        let hidden = match (menu, entry) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(_), Some(e)) => e.hidden,
        };
        let order = entry.map(|e| e.order).unwrap_or(u64::MAX);
        let endpoint = matches!(path.as_str(), "VIDEO_SELECTION" | "AUDIO_SELECTION");
        let name = d.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(m) = d.as_object_mut() {
            m.insert("path".into(), json!(path));
            m.insert("hidden".into(), json!(hidden));
            m.insert("in_menu".into(), json!(entry.is_some()));
            m.insert("endpoint".into(), json!(endpoint));
        }
        rows.push((hidden, order, name, d));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    rows.into_iter().map(|r| r.3).collect()
}

/// What else a menu shows the homeowner: its own entries (Stations, Now Playing) and devices the room can use without a
/// connection. By name, in the menu's order.
pub fn also_json(project: &Project, list: &[(i64, String)], menu: Option<&[MenuEntry]>) -> Vec<Value> {
    let mut rest: Vec<&MenuEntry> = menu.unwrap_or(&[]).iter().filter(|e| !e.hidden && !list.iter().any(|l| l.0 == e.device)).collect();
    rest.sort_by_key(|e| e.order);
    rest.iter().filter_map(|e| project.item(e.device).map(|n| json!(n.name)).or_else(|| own_entry(e.device).map(|n| json!(n)))).collect()
}

/// The entries of its own that a menu shows (Now Playing, Sessions, Stations), with the number the room gives them, in the
/// menu's order.
pub fn own_json(menu: Option<&[MenuEntry]>) -> Vec<Value> {
    let mut own: Vec<&MenuEntry> = menu.unwrap_or(&[]).iter().filter(|e| !e.hidden).collect();
    own.sort_by_key(|e| e.order);
    own.iter().filter_map(|e| own_entry(e.device).map(|n| json!({ "id": e.device, "name": n }))).collect()
}

/// Devices that a menu has and that no menu shows: hidden from the homeowner, whatever else they are.
pub fn hidden_everywhere(menus: &[&[MenuEntry]]) -> Vec<i64> {
    let mut out: Vec<i64> = menus.iter().flat_map(|m| m.iter()).filter(|e| e.hidden && !menus.iter().any(|m| m.iter().any(|x| x.device == e.device && !x.hidden))).map(|e| e.device).collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use c4_ctx::c4_core::decode;

    #[test]
    fn what_no_menu_shows_is_hidden() {
        let e = |device, hidden| MenuEntry { device, order: 1, hidden };
        assert_eq!(hidden_everywhere(&[&[e(5, true), e(6, false), e(7, true)], &[e(7, false), e(8, true), e(5, true)]]), [5, 8]);
        assert!(hidden_everywhere(&[]).is_empty());
    }

    /// A small project in the shape the Director sends: one floor, two rooms, a dimmer, a
    /// switch, a thermostat, a TV with a player, a remote. Names are placeholders.
    pub(crate) const ITEMS: &str = r#"<c4soap name="GetItems" result="1"><systemitems>
<item><id>1</id><name>Project</name><type>1</type><subitems>
 <item><id>2</id><name>Home</name><type>2</type><subitems>
  <item><id>3</id><name>House</name><type>3</type><subitems>
   <item><id>4</id><name>Main</name><type>4</type><subitems>
    <item><id>10</id><name>Living Room</name><type>8</type>
     <itemdata><config_data_file>roomdevice.c4i</config_data_file></itemdata>
     <state>&lt;RoomDeviceData&gt;&lt;RoomHidden&gt;False&lt;/RoomHidden&gt;&lt;TempHidden&gt;True&lt;/TempHidden&gt;&lt;EqHidden&gt;True&lt;/EqHidden&gt;&lt;OrderedLightList&gt;&lt;device&gt;&lt;deviceid&gt;23&lt;/deviceid&gt;&lt;order&gt;1&lt;/order&gt;&lt;hidden&gt;0&lt;/hidden&gt;&lt;/device&gt;&lt;device&gt;&lt;deviceid&gt;21&lt;/deviceid&gt;&lt;order&gt;2&lt;/order&gt;&lt;hidden&gt;0&lt;/hidden&gt;&lt;/device&gt;&lt;/OrderedLightList&gt;&lt;OrderedWatchList&gt;&lt;device&gt;&lt;deviceid&gt;33&lt;/deviceid&gt;&lt;order&gt;2&lt;/order&gt;&lt;hidden&gt;0&lt;/hidden&gt;&lt;/device&gt;&lt;device&gt;&lt;deviceid&gt;31&lt;/deviceid&gt;&lt;order&gt;4294967295&lt;/order&gt;&lt;hidden&gt;1&lt;/hidden&gt;&lt;/device&gt;&lt;device&gt;&lt;deviceid&gt;4294966295&lt;/deviceid&gt;&lt;order&gt;1&lt;/order&gt;&lt;hidden&gt;0&lt;/hidden&gt;&lt;/device&gt;&lt;/OrderedWatchList&gt;&lt;OrderedSecurityList&gt;&lt;/OrderedSecurityList&gt;&lt;OrderedSecurityList&gt;&lt;/OrderedSecurityList&gt;&lt;/RoomDeviceData&gt;</state>
     <subitems>
      <item><id>20</id><name>Dimmer Model</name><type>6</type><itemdata><config_data_file>some_dimmer.c4i</config_data_file></itemdata><devicedata><proxy>light_v2</proxy></devicedata><subitems>
       <item><id>21</id><name>Ceiling</name><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata></item>
      </subitems></item>
      <item><id>22</id><name>Plug Model</name><type>6</type><itemdata><config_data_file>some_plug.c4z</config_data_file></itemdata><subitems>
       <item><id>23</id><name>Lamp</name><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata></item>
      </subitems></item>
      <item><id>24</id><name>Thermostat Model</name><type>6</type><subitems>
       <item><id>25</id><name>Heating</name><type>7</type><itemdata><config_data_file>thermostatV2.c4i</config_data_file></itemdata></item>
      </subitems></item>
      <item><id>30</id><name>TV Model</name><type>6</type><subitems>
       <item><id>31</id><name>Television</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item>
      </subitems></item>
      <item><id>32</id><name>Player Model</name><type>6</type><subitems>
       <item><id>33</id><name>Player</name><type>7</type><itemdata><config_data_file>media_player.c4i</config_data_file></itemdata></item>
      </subitems></item>
      <item><id>40</id><name>Remote</name><type>7</type><itemdata><config_data_file>control4_sr260.c4i</config_data_file></itemdata><devicedata><proxy>control4_sr260</proxy></devicedata></item>
     </subitems>
    </item>
    <item><id>11</id><name>Kitchen</name><type>8</type><state></state><subitems/></item>
   </subitems></item>
  </subitems></item>
 </subitems></item>
</subitems></item>
</systemitems></c4soap>"#;

    pub(crate) const VARS: &str = r#"<c4soap name="GetVariables" result="1"><variables>
<variable deviceid="21" variableid="1000" name="LIGHT_STATE" type="4" readonly="0" hidden="0" description="">1</variable>
<variable deviceid="21" variableid="1001" name="Brightness Percent" type="2" readonly="0" hidden="0" description="">45</variable>
<variable deviceid="23" variableid="1000" name="LIGHT_STATE" type="4" readonly="0" hidden="0" description="">0</variable>
<variable deviceid="25" variableid="1100" name="SCALE" type="1" readonly="1" hidden="0" description="">F</variable>
<variable deviceid="25" variableid="1130" name="TEMPERATURE_F" type="3" readonly="1" hidden="0" description="">71.5</variable>
<variable deviceid="25" variableid="1131" name="TEMPERATURE_C" type="3" readonly="1" hidden="0" description="">22</variable>
<variable deviceid="25" variableid="1132" name="HEAT_SETPOINT_F" type="3" readonly="0" hidden="0" description="">68</variable>
<variable deviceid="25" variableid="1104" name="HVAC_MODE" type="1" readonly="1" hidden="0" description="">Heat</variable>
<variable deviceid="25" variableid="1120" name="HVAC_MODES_LIST" type="1" readonly="1" hidden="1" description="">Off,Heat, Cool,Auto</variable>
<variable deviceid="10" variableid="1000" name="CURRENT_SELECTED_DEVICE" type="14" readonly="0" hidden="0" description="">33</variable>
<variable deviceid="10" variableid="1010" name="POWER_STATE" type="4" readonly="0" hidden="0" description="">1</variable>
<variable deviceid="10" variableid="1011" name="CURRENT_VOLUME" type="2" readonly="0" hidden="0" description="">-1</variable>
<variable deviceid="10" variableid="1016" name="HAS_DISCRETE_VOLUME" type="4" readonly="1" hidden="0" description="">0</variable>
<variable deviceid="10" variableid="1018" name="IS_MUTED" type="4" readonly="1" hidden="0" description="">False</variable>
</variables></c4soap>"#;

    pub(crate) fn fixture() -> (Element, Vec<ItemNode>, Vec<Variable>) {
        let items = Element::parse(ITEMS).unwrap();
        let tree = decode::item_tree(&items);
        let vars = decode::variables(&Element::parse(VARS).unwrap());
        (items, tree, vars)
    }

    pub(crate) fn model() -> Value {
        let (items, tree, vars) = fixture();
        build(&tree, &vars, |id| {
            let want = id.to_string();
            items
                .iter("item")
                .find(|e| e.child_text("id").map(str::trim) == Some(want.as_str()))
                .and_then(|e| e.child_text("state"))
        }, |_| None)
    }

    #[test]
    fn classifies_by_proxy_driver_file() {
        assert_eq!(classify("light_v2"), Kind::Light);
        assert_eq!(classify("thermostatv2"), Kind::Thermostat);
        assert_eq!(classify("media_player"), Kind::Av);
        assert_eq!(classify("control4_sr260"), Kind::Remote);
        assert_eq!(classify("something_else"), Kind::Other);
        let (_, tree, _) = fixture();
        let p = Project::new(&tree);
        assert_eq!(p.kind(21), Kind::Light);
        assert_eq!(p.kind(25), Kind::Thermostat);
        assert_eq!(p.kind(31), Kind::Av);
        assert_eq!(p.kind(40), Kind::Remote);
        // The driver item above a proxy is not a Navigator device.
        assert_eq!(proxy_name(p.item(22).unwrap()), "");
    }

    #[test]
    fn rooms_with_their_place_and_devices() {
        let m = model();
        assert_eq!(m["room_count"], 2);
        let living = &m["rooms"][0];
        assert_eq!(living["name"], "Living Room");
        assert_eq!(living["floor"], "Main");
        assert_eq!(living["place"], json!(["Home", "House", "Main"]));
        assert_eq!(living["hidden"], false);
        assert_eq!(living["temp_hidden"], true);
        // Lights come in the order of the room's Lights menu: Lamp (1) before Ceiling (2).
        assert_eq!(living["lights"][0]["name"], "Lamp");
        assert_eq!(living["lights"][1]["name"], "Ceiling");
        assert_eq!(living["lights"][1]["model"], "Dimmer Model");
        assert_eq!(living["climate"][0]["name"], "Heating");
        let kinds: Vec<&str> = living["others"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["av", "av", "remote"]);
        assert_eq!(m["rooms"][1]["name"], "Kitchen");
        assert_eq!(m["rooms"][1]["lights"], json!([]));
    }

    #[test]
    fn light_state_comes_from_its_variables() {
        let m = model();
        let lamp = &m["rooms"][0]["lights"][0];
        assert_eq!(lamp["on"], false);
        assert_eq!(lamp["dimmable"], false);
        assert_eq!(lamp["level"], Value::Null);
        let ceiling = &m["rooms"][0]["lights"][1];
        assert_eq!(ceiling["on"], true);
        assert_eq!(ceiling["dimmable"], true);
        assert_eq!(ceiling["level"], 45);
    }

    #[test]
    fn thermostat_reads_the_scale_it_shows() {
        let m = model();
        let t = &m["rooms"][0]["climate"][0];
        assert_eq!(t["scale"], "F");
        assert_eq!(t["temperature"], 71.5);
        assert_eq!(t["heat_setpoint"], 68.0);
        assert_eq!(t["hvac_mode"], "Heat");
        assert_eq!(t["hvac_modes"], json!(["Off", "Heat", "Cool", "Auto"]));
        // A variable the thermostat does not have is left out, not invented.
        assert!(t.get("cool_setpoint").is_none());
    }

    #[test]
    fn room_av_state_and_names() {
        let m = model();
        let av = &m["rooms"][0]["av"];
        assert_eq!(av["selected"], 33);
        assert_eq!(av["selected_name"], "Player");
        assert_eq!(av["power"], true);
        assert_eq!(av["volume"], -1);
        assert_eq!(av["muted"], false);
        assert_eq!(av["discrete_volume"], false);
        assert!(av.get("discrete_mute").is_none());
    }

    #[test]
    fn watch_table_maps_variables_to_fields() {
        let m = model();
        let w = &m["watch"];
        assert_eq!(w["21:1001"]["group"], "light");
        assert_eq!(w["21:1001"]["field"], "level");
        assert_eq!(w["21:1001"]["as"], "int");
        assert_eq!(w["21:1001"]["room"], 10);
        assert_eq!(w["10:1000"]["group"], "av");
        assert_eq!(w["10:1000"]["field"], "selected");
        assert_eq!(w["25:1130"]["field"], "temperature");
        // The Celsius twin is not bound while the thermostat shows Fahrenheit.
        assert!(w.get("25:1131").is_none());
        // A change of scale means the model has to be read again.
        assert_eq!(w["25:1100"]["group"], "reload");
    }

    #[test]
    fn room_settings_and_menus() {
        let (items, tree, _) = fixture();
        let room = items
            .iter("item")
            .find(|e| e.child_text("id") == Some("10"))
            .unwrap();
        let s = room_settings(state_text(Some(room)));
        assert_eq!(s.room_hidden, Some(false));
        assert_eq!(s.temp_hidden, Some(true));
        assert_eq!(s.eq_hidden, Some(true));
        // The doubled list is kept once.
        assert_eq!(s.menus.iter().filter(|(n, _)| n == "Security").count(), 1);
        let watch = s.menu("Watch").unwrap();
        assert_eq!(watch.len(), 3);
        let p = Project::new(&tree);
        let menus = menus_json(&p, &s, &HashMap::new());
        let watch = menus
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["key"] == "watch")
            .unwrap();
        // The menu's own entry (a number that is no project item) is named as Composer names it; visible first.
        assert_eq!(watch["total"], 3);
        assert_eq!(watch["visible"], 2);
        assert_eq!(watch["devices"][0]["name"], "Channels");
        assert_eq!(watch["devices"][0]["kind"], "menu");
        assert_eq!(watch["devices"][1]["name"], "Player");
        assert_eq!(watch["devices"][1]["hidden"], false);
        assert_eq!(watch["devices"][2]["name"], "Television");
        assert_eq!(watch["devices"][2]["hidden"], true);
        assert_eq!(watch["devices"][2]["room_name"], "Living Room");
        // A number nobody knows is still left out.
        assert_eq!(own_entry(4_294_966_400), None);
    }

    #[test]
    fn broken_room_state_still_gives_a_room() {
        assert_eq!(room_settings(""), RoomSettings::default());
        assert_eq!(room_settings("<RoomDeviceData><oops>"), RoomSettings::default());
    }

    #[test]
    fn sources_follow_the_menu_order_and_flag_hidden_ones() {
        let (_, tree, _) = fixture();
        let p = Project::new(&tree);
        let reply = Element::parse(
            "<c4soap name=\"SendToDevice\" result=\"1\"><sources>\
             <source><id>31</id><type>VIDEO_SELECTION</type></source>\
             <source><id>33</id><type>HDMI</type></source>\
             <source><id>999</id><type>HDMI</type></source>\
             </sources></c4soap>",
        )
        .unwrap();
        let list = sources(&reply);
        assert_eq!(list.len(), 3);
        let menu = vec![
            MenuEntry { device: 33, order: 2, hidden: false },
            MenuEntry { device: 31, order: u64::MAX, hidden: true },
        ];
        let rows = sources_json(&p, &list, Some(&menu));
        // 999 is not in the project and is dropped.
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], "Player");
        assert_eq!(rows[0]["hidden"], false);
        assert_eq!(rows[0]["path"], "HDMI");
        assert_eq!(rows[1]["name"], "Television");
        assert_eq!(rows[1]["hidden"], true);
        assert_eq!(rows[1]["endpoint"], true);
        // The menu's own entries and what needs no connection are named beside the tiles; hidden ones are not.
        let menu = [menu, vec![MenuEntry { device: 4_294_966_300, order: 1, hidden: false }, MenuEntry { device: 21, order: 3, hidden: false }, MenuEntry { device: 4_294_966_299, order: 5, hidden: true }]].concat();
        assert_eq!(also_json(&p, &list, Some(&menu)), [json!("Stations"), json!("Ceiling")]);
        assert_eq!(own_json(Some(&menu)), [json!({ "id": 4_294_966_300_i64, "name": "Stations" })], "with its number, so that a page can open it");
        assert!(own_json(None).is_empty());
    }

    #[test]
    fn converts_values_the_way_the_director_writes_them() {
        assert!(truthy("1") && truthy("True") && truthy(" true ") && truthy("On"));
        assert!(!truthy("0") && !truthy("False") && !truthy(""));
        assert_eq!(As::Int.convert("70.4"), json!(70));
        assert_eq!(As::Int.convert(""), Value::Null);
        assert_eq!(As::Float.convert("21.5"), json!(21.5));
        assert_eq!(As::List.convert("Auto, Low,,High"), json!(["Auto", "Low", "High"]));
    }

    /// Optional check against a real saved `GetItems` / `GetVariables` reply. The files stay
    /// outside the repo; give their paths in `NAV_FIXTURE_ITEMS` and `NAV_FIXTURE_VARS`.
    #[test]
    fn real_project_dump_if_given() {
        let (Ok(items_path), Ok(vars_path)) = (std::env::var("NAV_FIXTURE_ITEMS"), std::env::var("NAV_FIXTURE_VARS"))
        else {
            return;
        };
        let items = Element::parse(&std::fs::read_to_string(items_path).unwrap()).unwrap();
        let tree = decode::item_tree(&items);
        let vars = decode::variables(&Element::parse(&std::fs::read_to_string(vars_path).unwrap()).unwrap());
        let states: HashMap<i64, &str> = items
            .iter("item")
            .filter(|e| e.child_text("type").map(str::trim) == Some("8"))
            .filter_map(|e| Some((e.child_text("id")?.trim().parse().ok()?, e.child_text("state")?)))
            .collect();
        let m = build(&tree, &vars, |id| states.get(&id).copied(), |_| None);
        let rooms = m["rooms"].as_array().unwrap();
        assert!(!rooms.is_empty());
        let lights: usize = rooms.iter().map(|r| r["lights"].as_array().unwrap().len()).sum();
        assert!(lights > 0, "a real project has lights");
        assert!(m["watch"].as_object().unwrap().len() > lights);
        if let Ok(out) = std::env::var("NAV_FIXTURE_OUT") {
            std::fs::write(out, serde_json::to_string_pretty(&m).unwrap()).unwrap();
        }
    }
}
