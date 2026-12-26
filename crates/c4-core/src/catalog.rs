//! What is known about the wire, as data: every Director method with how sure its shape
//! is, every Director event, the calls and device commands seen on the wire from
//! Composer, the setup commands Composer's own screens send, the cloud endpoints and the
//! Zigbee topics.
//!
//! The data is a compact copy of the project's coverage files (`data/catalog.json`, made
//! by `tools/gen_catalog.py`). It is for showing and for checking: a list of events to
//! subscribe to, the params a command takes, a warning before an unverified call. The
//! names that were only found inside program files are deliberately not included.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// How sure the request shape of a Director method is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MethodStatus {
    /// Proven on a real Director by returned data or a read-back.
    #[serde(rename = "verified-live")]
    VerifiedLive,
    /// Wrapped by the engine; names from the Director's own handler or a capture, not
    /// proven by a live read-back.
    #[serde(rename = "in-engine-unverified")]
    InEngineUnverified,
    /// A real Director method whose payload is unknown or that is unsafe to try.
    #[serde(rename = "pending-capture")]
    PendingCapture,
    /// Not a method the Director accepts.
    #[serde(rename = "not-a-director-method")]
    NotADirectorMethod,
}

/// One Director method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MethodInfo {
    /// Method name as sent.
    pub name: String,
    /// `read`, `write`, `action` or `none`.
    pub kind: String,
    /// How sure the shape is.
    pub status: MethodStatus,
    /// The Python engine's name for it, when it wraps it.
    pub engine: Option<String>,
    /// `(param name, type token, proven)`.
    pub params: Vec<(String, String, bool)>,
    /// How it was verified, or why not.
    pub note: String,
}

/// What an event tells you has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// The item tree: items added, removed, renamed, moved, their data changed.
    Items,
    /// The whole project: loaded, cleared, restored, locked.
    Project,
    /// Variables: added, removed, renamed, value changed.
    Variables,
    /// Programming: steps and event declarations.
    Programming,
    /// Connections between devices.
    Bindings,
    /// Network addresses of devices.
    Network,
    /// Media: sessions, media database, room AV selection.
    Media,
    /// The Zigbee mesh.
    Zigbee,
    /// A device: found, identified, online or offline, firmware, address.
    Devices,
    /// Project settings: location, locale, time zone, properties.
    Settings,
    /// Data a device or agent sends to user interfaces.
    DeviceData,
    /// The Director itself and its connections: alive, authorised, update, shutdown.
    System,
    /// A scheduled event fired.
    Schedule,
    /// Anything else.
    Other,
}

/// Classify an event by its name. Works for names that are not in the catalog too.
pub fn event_kind(name: &str) -> EventKind {
    let n = name;
    let starts = |p: &str| n.starts_with(p);
    if starts("OnNetworkBinding") {
        EventKind::Network
    } else if starts("OnBinding") || starts("OnVariableBinding") || n == "OnVariableAddedToBinding" || n == "OnVariableRemovedFromBinding"
    {
        EventKind::Bindings
    } else if starts("OnVariable") || n == "OnUserVariableAdded" {
        EventKind::Variables
    } else if starts("OnCodeItem") || matches!(n, "OnEventAdded" | "OnEventModified" | "OnEventRemoved") {
        EventKind::Programming
    } else if n == "OnProjectPropertyChanged" {
        EventKind::Settings
    } else if starts("OnProject") {
        EventKind::Project
    } else if starts("OnItem") || matches!(n, "OnDeviceDataChanged" | "OnDriverAdded" | "OnDriverDisabled") {
        EventKind::Items
    } else if starts("OnMedia") || starts("OnSong") || starts("OnAV") {
        EventKind::Media
    } else if n.to_ascii_lowercase().starts_with("onzigbee") {
        EventKind::Zigbee
    } else if starts("OnDevice") || starts("OnDiscoveredDevice") || starts("OnSDDP") || starts("OnPhysicalDevice") || n == "OnSearchTypeFound"
    {
        EventKind::Devices
    } else if matches!(
        n,
        "OnLatitudeChanged" | "OnLongitudeChanged" | "OnLocaleChanged" | "OnTimezoneChanged" | "OnTimeChanged" | "OnZipcodeChanged"
    ) {
        EventKind::Settings
    } else if matches!(n, "OnDataToUI" | "OnDataFromUI" | "OnSysmanResponse") {
        EventKind::DeviceData
    } else if n == "OnScheduledEvent" {
        EventKind::Schedule
    } else if matches!(
        n,
        "OnAlive"
            | "OnConnectionAuthorized"
            | "OnAuthorizedConnectionDisconnected"
            | "OnJWTAcquired"
            | "OnAccessModeChanged"
            | "OnControllerDisabled"
            | "OnSystemShutDown"
            | "OnDestroy"
            | "OnSystemUpdateStarted"
            | "OnSystemUpdateFinished"
            | "OnDirectorIPAddressChanged"
            | "OnCIDRRulesChanged"
            | "OnAccountInfoUpdated"
            | "OnAccountInfoUpdating"
    ) {
        EventKind::System
    } else {
        EventKind::Other
    }
}

/// One Director event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventInfo {
    /// Event name (`OnItemAdded`).
    pub name: String,
    /// Present in Director 3.4.2.
    pub os3: bool,
    /// Present in Director 4.3.0.
    pub os4: bool,
    /// Seen on the wire.
    pub seen: bool,
    /// How many times it was seen.
    pub received: u64,
    /// For a seen event: `(param name, type tokens seen)`.
    pub fields: Vec<(String, Vec<String>)>,
}

impl EventInfo {
    /// What this event says has changed.
    pub fn kind(&self) -> EventKind {
        event_kind(&self.name)
    }
}

/// One Director call seen on the wire from Composer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallInfo {
    /// Method name.
    pub name: String,
    /// Requests seen.
    pub sent: u64,
    /// Replies seen.
    pub received: u64,
    /// `(param name, type tokens seen)`, request params and reply fields together.
    pub params: Vec<(String, Vec<String>)>,
    /// Element names seen in requests and replies.
    pub elements: Vec<String>,
}

/// One device or agent command (sent with `SendToDevice`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCommandInfo {
    /// Command name.
    pub name: String,
    /// `(param name, type)`; a name in brackets is computed by Composer at run time.
    pub params: Vec<(String, String)>,
    /// Composer setup screens that send it.
    pub screens: Vec<String>,
    /// Seen on the wire from Composer.
    pub seen: bool,
    /// Read out of Composer's own setup screens.
    pub in_composer: bool,
}

/// The whole catalog.
#[derive(Debug, Clone, Deserialize)]
pub struct Catalog {
    /// Every Director method (and the names that turned out not to be methods).
    pub methods: Vec<MethodInfo>,
    /// Every Director event.
    pub events: Vec<EventInfo>,
    /// Director calls seen on the wire.
    pub calls: Vec<CallInfo>,
    /// Device and agent commands.
    pub device_commands: Vec<DeviceCommandInfo>,
    /// `METHOD host/path` of each cloud endpoint Composer was seen to use. For reference
    /// only: this crate contacts none of them unless the `cloud` feature is used.
    pub cloud_endpoints: Vec<String>,
    /// Zigbee health topics.
    pub mqtt_topics: Vec<String>,
}

/// The catalog, parsed once.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../data/catalog.json")).expect("data/catalog.json is valid (tools/gen_catalog.py)")
    })
}

/// Every Director event.
pub fn events() -> &'static [EventInfo] {
    &catalog().events
}

/// One event by name.
pub fn event(name: &str) -> Option<&'static EventInfo> {
    events().iter().find(|e| e.name == name)
}

/// Every Director method.
pub fn methods() -> &'static [MethodInfo] {
    &catalog().methods
}

/// One method by name (case ignored, as the Director does).
pub fn method(name: &str) -> Option<&'static MethodInfo> {
    methods().iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

/// Every device and agent command.
pub fn device_commands() -> &'static [DeviceCommandInfo] {
    &catalog().device_commands
}

/// One device command by name.
pub fn device_command(name: &str) -> Option<&'static DeviceCommandInfo> {
    device_commands().iter().find(|c| c.name == name)
}

/// The device commands one Composer setup screen sends.
pub fn commands_of_screen(screen: &str) -> Vec<&'static DeviceCommandInfo> {
    device_commands()
        .iter()
        .filter(|c| c.screens.iter().any(|s| s == screen))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_loads_and_has_everything() {
        let c = catalog();
        assert_eq!(c.events.len(), 139);
        assert!(c.methods.len() >= 144);
        assert!(c.device_commands.len() >= 896);
        assert!(c.calls.iter().any(|x| x.name == "GetItems"));
        assert_eq!(method("additem").unwrap().status, MethodStatus::VerifiedLive);
        // Proven after the coverage files were written: a look-only connection may read media lists.
        for (name, kind) in [("GetMediaByDevice", "read"), ("GetMediaByType", "read"), ("GetMediaInfo", "read"), ("SendToMediaSessionManager", "action")] {
            let m = method(name).unwrap();
            assert_eq!((m.kind.as_str(), m.status), (kind, MethodStatus::VerifiedLive), "{name}");
        }
        assert_eq!(method("AddAgent").unwrap().status, MethodStatus::NotADirectorMethod);
        let e = event("OnItemAdded").unwrap();
        assert!(e.seen && e.os3 && e.os4);
        assert!(e.fields.iter().any(|(n, _)| n == "iditem"));
        assert!(!event("OnZigbee3MeshCreate").unwrap().os3);
        assert!(device_command("GET_SCENE").unwrap().seen);
        assert!(!commands_of_screen("intercom").is_empty());
    }

    #[test]
    fn every_event_has_a_kind() {
        let other: Vec<&str> = events()
            .iter()
            .filter(|e| e.kind() == EventKind::Other)
            .map(|e| e.name.as_str())
            .collect();
        assert!(other.is_empty(), "unclassified events: {other:?}");
        assert_eq!(event_kind("OnItemNameChanged"), EventKind::Items);
        assert_eq!(event_kind("OnVariableBindingAdded"), EventKind::Bindings);
        assert_eq!(event_kind("OnVariableChanged"), EventKind::Variables);
        assert_eq!(event_kind("OnNetworkBindingStatusChanged"), EventKind::Network);
        assert_eq!(event_kind("OnProjectPropertyChanged"), EventKind::Settings);
        assert_eq!(event_kind("OnZigBeeStickPresent"), EventKind::Zigbee);
        assert_eq!(event_kind("OnSomethingNew"), EventKind::Other);
    }
}
