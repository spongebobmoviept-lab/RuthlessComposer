//! What kind of device something is, with its icon and its colour: the one table for the whole program.
//!
//! ```ignore
//! let k = Kind::of(&Facts { proxy: "din_rail_8_channel_0-10V_module", ..Default::default() });
//! table.icon(|r| rows[r].kind.look()).mark(|r| status(r))     // the state stands beside it, not instead of it
//! ```
//! The colour belongs to the family (lighting amber, sound purple, picture blue ...), the icon to the kind, so that no two
//! kinds look the same. [`Icon::hue`] gives the same colour, so trees that only know an icon agree with this.
use crate::Icon;
use egui::Color32;

/// What is known about a driver or a device. Leave out what is not known.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts<'a> {
    /// The types of the driver, with a comma or a space between them: `"light_v2,keypad_proxy"`. The first one counts most.
    pub proxy: &'a str,
    /// Composer's category: `"Lighting"`.
    pub category: &'a str,
    /// The name or the model of the driver, not what the device is called in the house ("TV Lights" is no TV).
    pub name: &'a str,
    pub file: &'a str,
    pub agent: bool,
}

/// One kind. There is one of each, get it with [`Kind::of`] or [`Kind::named`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind { pub key: &'static str, pub name: &'static str, pub icon: Icon }
const fn k(key: &'static str, name: &'static str, icon: Icon) -> Kind { Kind { key, name, icon } }

/// All kinds, family by family.
pub const KINDS: &[Kind] = &[
    // lighting
    k("light", "Light", Icon::Light), k("dimmer", "Dimmer", Icon::Dimmer), k("switch", "Switch", Icon::Switch), k("outlet", "Power outlet", Icon::Outlet),
    k("dimmer-module", "DIN rail dimmer module", Icon::DimmerModule), k("module-0-10v", "0-10V dimmer module", Icon::Module010v), k("relay-module", "DIN rail relay module", Icon::RelayModule), k("slot-panel", "Slot panel for DIN rail modules", Icon::SlotPanel), k("power-supply", "Power supply", Icon::PowerSupply),
    // what people press
    k("keypad", "Keypad", Icon::Keypad), k("button", "Button on the screen", Icon::Grid), k("touchscreen", "Touch screen", Icon::Touchscreen), k("remote", "Remote", Icon::Remote),
    // picture
    k("tv", "TV", Icon::Tv), k("projector", "Projector", Icon::Projector), k("screen", "Projection screen or lift", Icon::Screen), k("video-switch", "A/V switch", Icon::VideoSwitch), k("disc", "Disc player", Icon::Disc), k("cable-box", "Cable or satellite box", Icon::Satellite), k("media-player", "Media player", Icon::MediaPlayer),
    // sound
    k("receiver", "Receiver", Icon::Receiver), k("amplifier", "Amplifier", Icon::Amplifier), k("audio-switch", "Audio switch", Icon::AudioSwitch), k("speaker", "Speaker", Icon::Speaker), k("tuner", "Radio tuner", Icon::Tuner), k("music", "Music or video service", Icon::Music), k("voice", "Voice control", Icon::Voice),
    // climate
    k("thermostat", "Thermostat", Icon::Thermostat), k("fan", "Fan", Icon::Fan), k("fireplace", "Fireplace", Icon::Fireplace), k("heater", "Heater", Icon::Heater),
    // shades
    k("shade", "Shade", Icon::Blinds),
    // water
    k("pool", "Pool", Icon::Pool), k("water", "Fountain or pump", Icon::Water), k("sprinkler", "Sprinklers", Icon::Sprinkler),
    // doors and safety
    k("lock", "Lock", Icon::Lock), k("camera", "Camera", Icon::Camera), k("recorder", "Camera recorder", Icon::Recorder), k("doorstation", "Door station", Icon::Doorstation), k("intercom", "Intercom", Icon::Intercom), k("security", "Security system", Icon::Security), k("sensor", "Sensor", Icon::Sensor), k("motion", "Motion sensor", Icon::Motion), k("contact", "Contact", Icon::Contact), k("garage", "Garage door", Icon::Garage), k("gate", "Gate", Icon::Gate), k("relay", "Relay", Icon::Relay),
    // network
    k("network", "Network device", Icon::Network), k("network-switch", "Network switch", Icon::NetworkSwitch), k("router", "Router or gateway", Icon::Hub), k("access-point", "Access point", Icon::Wifi), k("zigbee", "Zigbee device", Icon::Zigbee), k("infrared", "Infrared sender", Icon::Ir),
    k("computer", "Computer", Icon::Computer), k("storage", "Storage", Icon::Storage), k("printer", "Printer", Icon::Printer), k("phone", "Phone or tablet", Icon::Phone),
    // Control4 itself
    k("controller", "Controller", Icon::Controller), k("agent", "Agent", Icon::Agent), k("driver", "Driver", Icon::Driver), k("device", "Device", Icon::Device),
];

/// A word in the type of a driver, and the kind it means. The particular stands before the general.
const TYPES: &[(&str, &str)] = &[
    // DIN rail: what the module does, not that it is one.
    ("_panel", "slot-panel"), ("0-10v_module", "module-0-10v"), ("0-10v", "dimmer"), ("ethernet", "network-switch"), ("relay_module", "relay-module"), ("dimmer_module", "dimmer-module"), ("fpd_module", "dimmer-module"),
    ("outlet", "outlet"), ("whpc", "outlet"), ("power_supply", "power-supply"),
    ("agent", "agent"), ("mechanical_switch", "keypad"), ("keypad", "keypad"), ("uibutton", "button"), ("wirelessbutton", "keypad"), ("uidevice", "touchscreen"), ("touchscreen", "touchscreen"),
    ("remote_hub", "remote"), ("sr150", "remote"), ("sr250", "remote"), ("sr260", "remote"), ("srh", "remote"), ("imr10", "remote"),
    ("audiomatrixswitch", "audio-switch"), ("aswitch", "audio-switch"), ("audioswitch", "audio-switch"), ("avswitch", "video-switch"), ("wirelesspir", "motion"), ("z2ir", "infrared"),
    ("gasfireplace", "fireplace"), ("fireplace", "fireplace"), ("pool", "pool"), ("radiantfloor", "heater"), ("heater", "heater"), ("motorizedscreen", "screen"), ("motorizedlift", "screen"),
    ("projector", "projector"), ("callerid", "phone"), ("cable", "cable-box"), ("satellite", "cable-box"), ("directv", "cable-box"), ("dish", "cable-box"), ("rf_sky", "cable-box"), ("rf_star", "cable-box"), ("rf_voom", "cable-box"), ("usdtv", "cable-box"), ("uhf_vhf", "cable-box"), ("modulator", "cable-box"), ("dvr", "cable-box"),
    ("tuner", "tuner"), ("rf_am", "tuner"), ("rf_fm", "tuner"), ("rf_xm", "tuner"), ("rf_sirius", "tuner"), ("rf_internet", "tuner"),
    ("mediastorage", "storage"), ("media_service", "music"), ("digitalaudio", "music"), ("media_player", "media-player"), ("media_server", "media-player"), ("uimediainfo", "media-player"), ("ipod", "media-player"), ("vcr", "disc"), ("dvd", "disc"), ("disc", "disc"), ("bluray", "disc"),
    ("receiver", "receiver"), ("amplifier", "amplifier"), ("speaker", "speaker"), ("plasma", "tv"), ("television", "tv"),
    ("thermostat", "thermostat"), ("hvac", "thermostat"), ("blind", "shade"), ("shade", "shade"), ("drape", "shade"), ("curtain", "shade"),
    ("sprinkler", "sprinkler"), ("fountain", "water"), ("pump", "water"),
    ("doorstation", "doorstation"), ("vestibule", "doorstation"), ("doorbell", "doorstation"), ("intercom", "intercom"), ("nvr", "recorder"), ("camera", "camera"),
    ("garagedoorsensor", "sensor"), ("garagedoor", "garage"), ("electronicgate", "gate"), ("_gate_", "gate"), ("motionsensor", "motion"), ("contactrelayextender", "relay"), ("iox", "relay"), ("z2io", "relay"), ("wirelessrelay", "relay"),
    ("sensor", "sensor"), ("detector", "sensor"), ("irbeam", "sensor"), ("sps10", "sensor"), ("doorlock", "lock"), ("lock", "lock"), ("security", "security"), ("alarm", "security"),
    ("extender", "zigbee"), ("zigbee", "zigbee"), ("gateway", "router"), ("bridge", "router"), ("hub", "router"), ("contact", "contact"), ("relay", "relay"),
    ("voiceinput", "voice"), ("dimmer", "dimmer"), ("load_controller", "dimmer"), ("light", "light"), ("fan", "fan"), ("screen", "screen"), ("controller", "controller"), ("network", "network"),
];
/// The same for a name, for drivers whose type says nothing. Whole words only: a name is what somebody thought of.
const NAMES: &[(&str, &str)] = &[
    ("slot panel", "slot-panel"), ("0-10v", "dimmer"), ("dimmer", "dimmer"), ("keypad", "keypad"), ("network switch", "network-switch"), ("ethernet switch", "network-switch"), ("access point", "access-point"), ("router", "router"), ("gateway", "router"),
    ("camera", "camera"), ("cameras", "camera"), ("nvr", "recorder"), ("doorbell", "doorstation"), ("door station", "doorstation"), ("intercom", "intercom"), ("thermostat", "thermostat"), ("shade", "shade"), ("shades", "shade"), ("blinds", "shade"), ("lock", "lock"),
    ("projector", "projector"), ("receiver", "receiver"), ("amplifier", "amplifier"), ("amp", "amplifier"), ("subwoofer", "speaker"), ("speaker", "speaker"), ("soundbar", "speaker"), ("radio", "tuner"), ("tuner", "tuner"), ("matrix", "video-switch"), ("tv", "tv"), ("television", "tv"),
    ("fireplace", "fireplace"), ("fan", "fan"), ("pool", "pool"), ("spa", "pool"), ("sprinkler", "sprinkler"), ("irrigation", "sprinkler"), ("security", "security"), ("alarm", "security"), ("motion", "motion"), ("sensor", "sensor"), ("garage", "garage"), ("gate", "gate"), ("relay", "relay"), ("contact", "contact"),
    ("outlet", "outlet"), ("outlets", "outlet"), ("light", "light"), ("lights", "light"), ("lighting", "light"), ("bridge", "router"), ("controller", "controller"),
];
const CATEGORIES: &[(&str, &str)] = &[
    ("lights", "light"), ("lighting", "light"), ("audio/video", "media-player"), ("cameras", "camera"), ("camera", "camera"), ("comfort", "thermostat"), ("hvac", "thermostat"), ("controllers", "controller"), ("user interface", "touchscreen"), ("security", "security"), ("sensors", "sensor"), ("motorization", "shade"), ("pool", "pool"), ("pool and spa", "pool"), ("network", "network"),
];

fn find(table: &[(&str, &'static str)], fits: impl Fn(&str) -> bool) -> Option<&'static Kind> { table.iter().find(|(w, _)| fits(w)).and_then(|(_, k)| Kind::named(k)) }
fn by_type(p: &str) -> Option<&'static Kind> {
    let p = p.strip_suffix(".c4i").or(p.strip_suffix(".c4z")).unwrap_or(p);
    if p == "tv" || p.starts_with("tv_") { return Kind::named("tv") }
    find(TYPES, |w| p.contains(w))
}
/// `words` in `name`, not in the middle of a word.
fn says(name: &str, words: &str) -> bool { name.match_indices(words).any(|(i, w)| !name[..i].ends_with(char::is_alphanumeric) && !name[i + w.len()..].starts_with(char::is_alphanumeric)) }

impl Kind {
    pub fn named(key: &str) -> Option<&'static Kind> { KINDS.iter().find(|k| k.key == key) }
    /// The best that can be said. Something nobody knows is a "Driver" when it has a file, else a "Device".
    pub fn of(f: &Facts) -> &'static Kind {
        let known = |k: &str| Kind::named(k).expect("a kind of the table");
        if f.agent { return known("agent") }
        let (proxy, name, file) = (f.proxy.to_lowercase(), f.name.to_lowercase(), f.file.to_lowercase());
        let types = || proxy.split([',', ' ']).filter(|p| !p.is_empty());
        let mut kind = types().find_map(by_type);
        // A light can be anything that feeds one: its driver says which.
        if kind.is_some_and(|k| k.key == "light") {
            if says(&name, "outlet") { kind = Kind::named("outlet") }
            else if says(&name, "dimmer") || says(&name, "0-10v") || file.contains("dimmer") { kind = Kind::named("dimmer") }
            else if says(&name, "switch") { kind = Kind::named("switch") }
        }
        kind.or_else(|| find(NAMES, |w| says(&name, w)))
            // The name of a file is often the type and the maker in one: "camera_ip_axis.c4i".
            .or_else(|| by_type(&file).filter(|_| !file.is_empty()))
            .or_else(|| find(CATEGORIES, |w| f.category.trim().eq_ignore_ascii_case(w)))
            .unwrap_or_else(|| known(if file.is_empty() { "device" } else { "driver" }))
    }
    pub fn color(&self) -> Color32 { self.icon.hue() }
    /// For [`crate::table::View::icon`]: the icon in its own colour.
    pub fn look(&self) -> (Icon, Option<Color32>) { (self.icon, None) }
    /// Icon and kind, told when the pointer rests on it.
    pub fn show(&self, ui: &mut egui::Ui) -> egui::Response { self.icon.show(ui).on_hover_text(self.name) }
}

/// The icon of something, in one call: an agent gets the picture of its own work, everything else the one of its kind.
pub fn icon_of(f: &Facts) -> Icon { if f.agent { Icon::agent(f.file, f.name) } else { Kind::of(f).icon } }

#[cfg(test)]
mod tests {
    use super::*;
    fn kind(proxy: &str, name: &str) -> &'static str { Kind::of(&Facts { proxy, name, file: "some.c4i", ..Default::default() }).key }
    #[test]
    fn no_two_kinds_look_the_same() {
        let (mut icons, mut keys) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        for k in KINDS { assert!(icons.insert(k.icon.glyph()), "{} looks like another one", k.key); assert!(keys.insert(k.key), "{} twice", k.key); assert_ne!(k.icon.glyph(), "") }
        for (_, k) in TYPES.iter().chain(NAMES).chain(CATEGORIES) { assert!(Kind::named(k).is_some(), "{k}") }
    }
    /// What the owner saw: a 0-10V dimmer, a slot panel and an AM radio were one blue box.
    #[test]
    fn the_three_that_looked_alike_do_not() {
        let k = ["din_rail_8_channel_0-10V_module", "din_rail_5_panel", "rf_am"].map(|p| Kind::of(&Facts { proxy: p, ..Default::default() }));
        assert_eq!(k.map(|k| k.key), ["module-0-10v", "slot-panel", "tuner"]);
        assert_ne!(k[0].color(), k[2].color());
    }
    /// Types and names of drivers as Control4's own library has them (coverage/driver-catalog.json).
    #[test]
    fn real_drivers_get_their_kind() {
        for (proxy, name, want) in [
            ("light_v2", "0-10v Dimmer", "dimmer"), ("light_v2", "Wireless Switch", "switch"), ("light", "Lutron Stanza Dimmer", "dimmer"), ("light_v2", "Hue Light", "light"), ("light_v2,keypad_proxy", "Plug-In Outlet Dimmer", "outlet"), ("light_v2,keypad_proxy", "Essential Forward Phase Dimmer", "dimmer"),
            ("keypad_proxy", "Keypad Dual Load Dimmer", "keypad"), ("control4_keypad_kpz-61-w", "6-Button Keypad", "keypad"), ("lutron_hw_keypad", "Keypad", "keypad"), ("wow_switch_keypad_ip", "WoW Switch Keypad", "keypad"), ("control4_mechanical_switch", "Auxiliary Keypad", "keypad"),
            ("din_rail_8_channel_dimmer_module", "8-Channel Adaptive Dimmer", "dimmer-module"), ("din_rail_8_channel_fpd_module", "8-Channel Forward Phase Dimmer", "dimmer-module"), ("din_rail_8_channel_relay_module", "8-Channel Relay", "relay-module"), ("din_rail_8_port_ethernet_switch", "8-Port Ethernet Switch", "network-switch"), ("din_rail_2_panel", "2-Slot Panel", "slot-panel"), ("bus_power_supply", "Bus Power Supply", "power-supply"),
            ("outlet_wireless_dimmer", "Wireless Outlet Dimmer", "outlet"), ("controller,uidevice", "Control4 CORE 1", "controller"), ("controller", "Control4 EA-1", "controller"), ("uidevice,intercomproxy,voiceinput", "T4 10\" In-Wall Touch Screen", "touchscreen"), ("control4_sr260", "System Remote Control SR260", "remote"),
            ("tv", "Samsung TX-P1430", "tv"), ("tv,dvd,cable,cable,dvd,avswitch,cable,cable,cable", "Enseo - TV", "tv"), ("projector", "Sanyo PLC-WXE45", "projector"), ("relaysingle_motorizedscreen_c4", "Motorized Screen", "screen"), ("avswitch", "Leaf Matrix Driver LT2020E", "video-switch"), ("aswitch", "Audio Matrix Switch-16", "audio-switch"), ("amplifier", "Multi Channel Amplifier - 16", "amplifier"), ("receiver,tuner,dvd", "Bose 321 SERIES III IR", "receiver"),
            ("tuner,tuner,tunerXM", "Multi Tuner w/XM", "tuner"), ("rf_am_fm", "AM/FM Radio", "tuner"), ("rf_cable", "Cable TV", "cable-box"), ("rf_directv", "DirecTV", "cable-box"), ("media_service", "My Music", "music"), ("media_player", "Media Player V2[DriverWorks]", "media-player"), ("discchanger", "Sony DVP-CX777ES", "disc"),
            ("thermostatV2", "Residential Thermostat V2", "thermostat"), ("control4_thermostat_proxy", "Control4 Thermostat (Multi Fan)", "thermostat"), ("fan,keypad_proxy", "Fan Speed Controller", "fan"), ("relaysingle_gasfireplaceswitch_c4", "Wireless Fireplace Switch", "fireplace"), ("relaysingle_radiantfloor_c4", "Radiant Floor", "heater"), ("blind", "Two-wire Shade", "shade"), ("relaysingle_drapes_c4", "Drapes", "shade"), ("mechoshade_zigbeedualshade", "Dual Shade Control", "shade"),
            ("lock.c4i", "Lock", "lock"), ("DriverWorks_BlackDecker_Lock", "Black and Decker Zigbee Lock", "lock"), ("relaysingle_doorlock_c4", "Door Lock", "lock"), ("camera_ip_http_axis_207W", "Axis 207W", "camera"), ("doorstation,camera,intercomproxy", "Control4 DS2 Door Station", "doorstation"), ("security", "DSC Power 832 IT-100", "security"),
            ("contactsingle_motionsensor", "Control4 Wireless Motion Sensor", "motion"), ("contactsingle_smokedetector_c4", "Smoke Detector", "sensor"), ("contactsingle_gate_c4", "Gate", "gate"), ("relaycontact_garagedoor_c4", "Garage Door (Sensor)", "garage"), ("control4_contactsingle", "Single Contact", "contact"), ("relaysingle_relay_c4", "Relay", "relay"), ("relaysingle_sprinklers_c4", "Sprinkler System", "sprinkler"), ("pool", "Pentair IntelliCenter Control System", "pool"),
            ("control4_485_gateway", "Bus Ethernet Gateway", "router"), ("control4_zigbee_extender_3", "Control4 ZigBee Extender 3", "zigbee"), ("control4_network_mediastorage", "Network File Storage", "storage"), ("uibutton", "Announcements On/Off", "button"),
            // The type says nothing: the name does, and a name that says nothing is a driver.
            ("lua_gen", "Araknis Network Switch", "network-switch"), ("", "Stampede Bridge", "router"), ("lua_gen", "Weather", "driver"),
        ] { assert_eq!(kind(proxy, name), want, "{proxy} / {name}") }
    }
    #[test]
    fn little_is_known() {
        let k = |f: Facts| Kind::of(&f).key;
        assert_eq!(k(Facts::default()), "device");
        assert_eq!(k(Facts { category: "Lighting", ..Default::default() }), "light");
        assert_eq!(k(Facts { file: "camera_ip_axis.c4i", ..Default::default() }), "camera");
        assert_eq!(k(Facts { agent: true, proxy: "light", ..Default::default() }), "agent");
        assert_eq!((icon_of(&Facts { agent: true, name: "Scheduler", ..Default::default() }), icon_of(&Facts { proxy: "blind", ..Default::default() })), (Icon::Scheduler, Icon::Blinds));
    }
}
