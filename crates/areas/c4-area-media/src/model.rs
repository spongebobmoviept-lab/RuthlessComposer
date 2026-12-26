//! What counts as a media device, and how the project tree is read for the Media view.
//!
//! Everything here works on the cached project tree (`ctx.items()`), so it costs the
//! Director nothing.

use c4_ctx::c4_core::decode::ItemNode;
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::Element;
use c4_ctx::{json, Items, Value};
use std::collections::HashMap;

/// The group a media device is listed under in the left tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Holds media: file storage, disc changers, the controller's own digital audio.
    Stored,
    /// Tunes channels or stations: tuners, cable and satellite boxes.
    Broadcast,
    /// Streaming services and the station and channel lists (`media_service`).
    Service,
    /// Plays media: media players, disc players, docks.
    Player,
    /// Shows video: televisions and projectors.
    Display,
    /// Carries sound and picture to a room: receivers, amplifiers, switches.
    Audio,
}

impl Group {
    /// Key used in the API and in the address.
    pub fn key(self) -> &'static str {
        match self {
            Group::Stored => "stored",
            Group::Broadcast => "broadcast",
            Group::Service => "services",
            Group::Player => "players",
            Group::Display => "displays",
            Group::Audio => "audio",
        }
    }

    /// Name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Group::Stored => "Stored",
            Group::Broadcast => "Broadcast",
            Group::Service => "Services",
            Group::Player => "Players",
            Group::Display => "Televisions and Projectors",
            Group::Audio => "Audio and switching",
        }
    }

    /// Every group, in tree order.
    pub const ALL: [Group; 6] = [
        Group::Stored,
        Group::Broadcast,
        Group::Service,
        Group::Player,
        Group::Display,
        Group::Audio,
    ];
}

/// `"tuner.c4i"` -> `"tuner"`.
pub fn proxy_stem(file: &str) -> &str {
    let f = file.trim();
    f.strip_suffix(".c4i").or_else(|| f.strip_suffix(".c4z")).unwrap_or(f)
}

/// The media role of a proxy, from its proxy file. `None`: not a media device.
///
/// The list covers every audio and video proxy type Control4 ships. A proxy that is not in
/// it can still show up in a room's source list (the room op takes the Director's word).
pub fn classify(proxy_file: &str) -> Option<(Group, &'static str)> {
    let stem = proxy_stem(proxy_file).to_ascii_lowercase();
    let hit = match stem.as_str() {
        "control4_digitalaudio" => (Group::Stored, "Digital audio (controller music)"),
        "control4_network_mediastorage" => (Group::Stored, "Network file storage"),
        "discchanger" => (Group::Stored, "Disc changer"),
        "tuner" => (Group::Broadcast, "AM/FM tuner"),
        "tunerxm" => (Group::Broadcast, "Satellite radio tuner"),
        "satellite" => (Group::Broadcast, "Satellite receiver"),
        "cable" => (Group::Broadcast, "Cable box"),
        "media_service" => (Group::Service, "Media service"),
        "media_player" => (Group::Player, "Media player"),
        "dvd" => (Group::Player, "Disc player"),
        "cd" => (Group::Player, "CD player"),
        "vcr" => (Group::Player, "VCR"),
        "ipod" => (Group::Player, "Dock"),
        "tv" => (Group::Display, "Television"),
        "plasma" => (Group::Display, "Television"),
        "projector" => (Group::Display, "Projector"),
        "receiver" => (Group::Audio, "Receiver"),
        "amplifier" => (Group::Audio, "Amplifier"),
        "avswitch" => (Group::Audio, "AV switch"),
        "aswitch" => (Group::Audio, "Audio switch"),
        other if other.contains("mediastorage") => (Group::Stored, "File storage"),
        _ => return None,
    };
    Some(hit)
}

/// Index of the driver data the composer filter of `GetItems` sends once per driver file
/// (`systemitems/config_data_files/config_data_file[@device_data_ref]`).
pub struct DeviceData<'a> {
    by_ref: HashMap<&'a str, &'a Element>,
}

impl<'a> DeviceData<'a> {
    /// Read the index out of the cached tree.
    pub fn new(items: &'a Items) -> DeviceData<'a> {
        let mut by_ref = HashMap::new();
        for f in items.response.root.iter("config_data_file") {
            if let (Some(r), Some(dd)) = (f.attr("device_data_ref"), f.child("devicedata")) {
                by_ref.insert(r, dd);
            }
        }
        DeviceData { by_ref }
    }

    /// The `<devicedata>` of one item: sent inline for a few items, by reference for the rest.
    pub fn of(&self, items: &'a Items, node: &ItemNode) -> Option<&'a Element> {
        if let Some(inline) = items.element(node.id).and_then(|e| e.child("devicedata")) {
            return Some(inline);
        }
        node.driver_ref.as_deref().and_then(|r| self.by_ref.get(r).copied())
    }
}

/// The room an item sits in.
pub fn room_of(items: &Items, id: i64) -> Option<&ItemNode> {
    items.path(id).into_iter().rev().find(|p| p.item_type == item_type::ROOM)
}

/// "Site / Building / Floor" above a room.
pub fn location_of(items: &Items, id: i64) -> String {
    items
        .path(id)
        .into_iter()
        .filter(|p| p.id != id && p.item_type != item_type::PROJECT)
        .map(|p| p.name.clone())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// The driver a proxy belongs to: its parent, when that parent is a driver item.
pub fn driver_of<'a>(items: &'a Items, node: &ItemNode) -> Option<&'a ItemNode> {
    items.by_id(node.parent).filter(|p| p.item_type == item_type::DRIVER)
}

/// One media device as the API returns it.
pub fn device_row(items: &Items, node: &ItemNode) -> Value {
    let class = node.driver_file.as_deref().and_then(classify);
    let room = room_of(items, node.id);
    let driver = driver_of(items, node);
    json!({
        "id": node.id,
        "name": node.name,
        "group": class.map(|c| c.0.key()),
        "kind": class.map(|c| c.1),
        "proxy": node.driver_file.as_deref().map(proxy_stem),
        "room_id": room.map(|r| r.id),
        "room": room.map(|r| r.name.clone()),
        "driver_id": driver.map(|d| d.id),
        "driver": driver.map(|d| d.name.clone()),
        "driver_file": driver.and_then(|d| d.driver_file.clone()),
    })
}

/// How this device hangs together with the others of its driver, for the tree of the Media page: `part_of` is the first
/// part of the same driver (System Design makes one row of the driver and that part, and hangs the others under it), and
/// `bands` are the radio bands the driver names an input for.
pub fn hangs(items: &Items, data: &DeviceData, node: &ItemNode) -> (Option<i64>, Vec<&'static str>) {
    let first = driver_of(items, node).and_then(|d| d.children.iter().find(|c| c.item_type == item_type::PROXY)).map(|p| p.id).filter(|id| *id != node.id);
    let classes = |e: &Element| e.iter("classname").map(|c| c.text_trim().to_string()).collect::<Vec<_>>();
    let inputs: Vec<String> = data
        .of(items, node)
        .and_then(|d| d.child("connections"))
        .map(|l| l.children_named("connection").filter(|c| c.child_text("consumer").is_some_and(|t| t.trim().eq_ignore_ascii_case("true"))).flat_map(classes).collect())
        .unwrap_or_default();
    (first, [("FM", "RF_FM"), ("AM", "RF_AM")].into_iter().filter(|b| inputs.iter().any(|c| c == b.1)).map(|b| b.0).collect())
}

/// A short row for any item id the Director names (a source, an endpoint, a variable value).
pub fn item_ref(items: &Items, id: i64) -> Value {
    match items.by_id(id) {
        Some(n) => {
            let class = n.driver_file.as_deref().and_then(classify);
            let room = room_of(items, id);
            json!({
                "id": id,
                "name": n.name,
                "known": true,
                "group": class.map(|c| c.0.key()),
                "kind": class.map(|c| c.1),
                "proxy": n.driver_file.as_deref().map(proxy_stem),
                "room_id": room.map(|r| r.id),
                "room": room.map(|r| r.name.clone()),
            })
        }
        None => json!({ "id": id, "name": format!("Item {id}"), "known": false }),
    }
}

/// Every proxy of the project that is a media device, in project order.
pub fn media_devices(items: &Items) -> Vec<&ItemNode> {
    items
        .of_type(item_type::PROXY)
        .into_iter()
        .filter(|n| n.driver_file.as_deref().and_then(classify).is_some())
        .collect()
}

/// An agent by its driver file (`control4_agent_media_sessions.c4i`).
pub fn agent_by_file<'a>(items: &'a Items, file: &str) -> Option<&'a ItemNode> {
    items
        .of_type(item_type::AGENT)
        .into_iter()
        .find(|a| a.driver_file.as_deref().map(|f| f.eq_ignore_ascii_case(file)).unwrap_or(false))
}

/// An agent by the proxy name its driver declares (`recentlyplayed-agent`), else by name.
pub fn agent_by_proxy<'a>(items: &'a Items, proxy: &str, name: &str) -> Option<&'a ItemNode> {
    let agents = items.of_type(item_type::AGENT);
    let dd = DeviceData::new(items);
    agents
        .iter()
        .copied()
        .find(|a| {
            dd.of(items, a)
                .map(|d| d.iter("proxy").any(|p| p.text_trim().eq_ignore_ascii_case(proxy)))
                .unwrap_or(false)
        })
        .or_else(|| agents.iter().copied().find(|a| a.name.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxies_are_sorted_into_groups() {
        assert_eq!(classify("tuner.c4i").map(|c| c.0), Some(Group::Broadcast));
        assert_eq!(classify("tunerXM.c4i").map(|c| c.0), Some(Group::Broadcast));
        assert_eq!(classify("media_service.c4i").map(|c| c.0), Some(Group::Service));
        assert_eq!(classify("media_player.c4i").map(|c| c.0), Some(Group::Player));
        assert_eq!(classify("control4_digitalaudio.c4i").map(|c| c.0), Some(Group::Stored));
        assert_eq!(classify("control4_usb_mediastorage.c4i").map(|c| c.0), Some(Group::Stored));
        assert_eq!(classify("tv.c4i").map(|c| c.0), Some(Group::Display));
        assert_eq!(classify("receiver.c4i").map(|c| c.0), Some(Group::Audio));
        assert_eq!(classify("light_v2.c4i"), None);
        assert_eq!(classify("uibutton.c4i"), None);
    }

    #[test]
    fn stems_drop_the_extension() {
        assert_eq!(proxy_stem("tuner.c4i"), "tuner");
        assert_eq!(proxy_stem("room_control_keypad.c4z"), "room_control_keypad");
        assert_eq!(proxy_stem("plain"), "plain");
    }
}
