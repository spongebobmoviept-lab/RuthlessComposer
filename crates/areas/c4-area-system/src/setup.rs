//! The settings Composer keeps on its own property pages: wall dimmers and switches, keypads,
//! panel loads and modules, touch screens, cameras, remotes, intercoms, and how a light comes on.
//!
//! One table says for each setting where the device stores it, which command changes it and what
//! that command carries. The names are the ones in `engine/device_setup.py` and
//! `coverage/device-commands.json`. A setting is offered only when the device really stores it, so
//! every change can be read back.

use std::time::Duration;

use c4_ctx::c4_core::decode::{self, ItemNode};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::item_type as t;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Items, Value};
use serde_json::Map;

use crate::detail::{get_item, not_found};
use crate::engrave::{self, Takes};
use crate::model;
use crate::write::back;
use crate::KEY;

pub mod buttons;
pub mod remote_buttons;

/// Which item stores a setting and takes its command.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum On {
    /// The part the tree row stands for (the proxy).
    Shown,
    /// The driver item under it.
    Driver,
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Bool,
    Int(i64, i64),
    /// A number whose lowest and highest value the device says, under these tags.
    Within(&'static str, &'static str),
    Pick(&'static [(&'static str, &'static str)]),
    /// The choices are in the device's own state, comma separated, under this tag.
    From(&'static str),
    /// One of the light's presets: `Level` or `Color`.
    Preset(&'static str),
    Color,
    Text,
    /// A host name or an IP address.
    Host,
    /// A text that is engraved. See `engrave.rs`.
    Plate,
    /// Yes or no, written as 1 or 0.
    Bit,
    /// Never shown and never read back.
    Secret,
    /// A user name, and behind a colon the password, which is stored under this tag and never shown.
    Login(&'static str),
    /// Names with commas between them under this tag; the value is the place in that list, counted
    /// from this number.
    Numbered(&'static str, i64),
    /// Stored in these words, but told in others: (stored, told, label).
    Said(&'static [(&'static str, &'static str, &'static str)]),
    /// A temperature, stored in tenths of a kelvin and chosen in the degrees of the device.
    Warmth,
    /// So many degrees more or less, stored and chosen the same way: from, to.
    Degrees(i64, i64),
    /// Choices that `full` puts under this tag, each with an `id` and a `name`.
    Listed(&'static str),
    /// Shown only; the words for the values, or the value itself.
    Read(&'static [(&'static str, &'static str)]),
}

pub struct Field {
    /// Where it is in the stored state: a tag, or `PARENT/TAG`.
    pub tag: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub command: &'static str,
    pub param: &'static str,
    pub kind: Kind,
    pub unit: &'static str,
    pub help: &'static str,
    /// Sent along with their stored values: (param, tag). For commands that carry a whole block.
    pub with: &'static [(&'static str, &'static str)],
    /// Sent along as they are.
    pub fixed: &'static [(&'static str, &'static str)],
    /// Only there when the device says `True` under this tag, or does not with a `!` before it, or
    /// says just this (`TAG=value`) or anything else (`TAG!=value`). With spaces between them: all of these.
    pub needs: &'static str,
    /// The device takes nothing when one of the values that go together is empty.
    pub whole: bool,
}
const fn f(tag: &'static str, label: &'static str, group: &'static str, command: &'static str, param: &'static str, kind: Kind) -> Field {
    Field { tag, label, group, command, param, kind, unit: "", help: "", with: &[], fixed: &[], needs: "", whole: false }
}
impl Field {
    const fn unit(mut self, u: &'static str) -> Field {
        self.unit = u;
        self
    }
    const fn help(mut self, h: &'static str) -> Field {
        self.help = h;
        self
    }
    const fn with(mut self, w: &'static [(&'static str, &'static str)]) -> Field {
        self.with = w;
        self
    }
    const fn fixed(mut self, w: &'static [(&'static str, &'static str)]) -> Field {
        self.fixed = w;
        self
    }
    const fn needs(mut self, tag: &'static str) -> Field {
        self.needs = tag;
        self
    }
    const fn whole(mut self) -> Field {
        self.whole = true;
        self
    }
    /// A camera's driver can say that it looks after this itself (`address_readonly`).
    fn kept(&self, state: &Element) -> bool {
        stored(state, &format!("capabilities/{}_readonly", self.tag)).is_some_and(|v| v.eq_ignore_ascii_case("true"))
    }
    fn there(&self, state: &Element) -> bool {
        let says = |tag: &str, what: &str| stored(state, tag).is_some_and(|v| v.eq_ignore_ascii_case(what));
        self.needs.split_whitespace().all(|n| match (n.strip_prefix('!'), n.split_once('=')) {
            (Some(tag), _) => !says(tag, "true"),
            (_, Some((tag, what))) => match tag.strip_suffix('!') {
                Some(tag) => !says(tag, what),
                None => says(tag, what),
            },
            _ => says(n, "true"),
        })
    }
}

pub struct Page {
    pub key: &'static str,
    pub on: On,
    /// The page is there when the stored state has this tag (or one of these: `A|B`), and none of
    /// those behind it with a `!`.
    pub has: &'static str,
    pub fields: &'static [Field],
}

use Kind::{Bit, Bool, Color, Degrees, From, Host, Int, Listed, Login, Numbered, Pick, Plate, Preset, Read, Said, Secret, Text, Warmth, Within};

const HOST_PORT: &[(&str, &str)] = &[("Hostname", "hostname"), ("Port", "port")];
const URL_REFRESH: &[(&str, &str)] = &[("URL", "url"), ("REFRESH", "refresh")];
const DIMS: &str = "capabilities/dimmer";
/// Composer's own names behind the numbers of an engraving (`Finish`, `EngravingAlignment` and
/// `TextSize` of its interface library). The `Lux` sizes are those of the Lux keypads.
pub(crate) const FINISH: &[(&str, &str)] = &[
    ("0", "White"), ("1", "Light Almond"), ("2", "Ivory"), ("3", "Brown"), ("4", "Black"), ("5", "Aluminum"), ("6", "Snow White"), ("7", "Biscuit"),
    ("8", "Midnight Black"), ("9", "Gray"), ("10", "Stone Gray"), ("11", "Light Gray"), ("12", "Taupe"), ("13", "Coffee"),
];
pub(crate) const ALIGNMENT: &[(&str, &str)] = &[("0", "Center"), ("1", "Left"), ("2", "Right")];
pub(crate) const TEXT_SIZE: &[(&str, &str)] =
    &[("0", "Standard"), ("1", "Large"), ("2", "Standard, contemporary"), ("3", "Large, contemporary"), ("4", "Standard, Lux"), ("5", "Large, Lux")];

const AMPS: Kind = Int(1, 20);
const fn circuit(tag: &'static str, label: &'static str, param: &'static str, kind: Kind, with: &'static [(&'static str, &'static str)], index: &'static [(&'static str, &'static str)]) -> Field {
    let field = f(tag, label, "Circuits", "CIRCUIT_INFO", param, kind).with(with).fixed(index);
    if matches!(kind, Int(..)) { field.unit("A") } else { field }
}

/// The detected ones are what the light found out by itself: shown, but not to be chosen.
const PHASE: Kind = Pick(&[
    ("0", "Automatic"),
    ("1", "Forward phase (detected)"),
    ("2", "Reverse phase (detected)"),
    ("3", "Always forward phase"),
    ("4", "Always reverse phase"),
]);
const PANEL_PHASE: Kind = Pick(&[
    ("0", "Automatic"),
    ("1", "Forward phase (detected)"),
    ("2", "Reverse phase (detected)"),
    ("3", "Always forward phase"),
    ("4", "Always reverse phase"),
    ("5", "Switch only"),
    ("6", "Switch only (set by the firmware)"),
    ("7", "SSL7A"),
]);
const ZERO_TEN: Kind = Pick(&[("0", "0-10 V"), ("1", "1-10 V"), ("2", "0-10 V inverted"), ("3", "1-10 V inverted")]);
const LED_ALL: &[(&str, &str)] = &[
    ("MIN_BRIGHTNESS", "STATUS_LED_SETTINGS/MIN_BRIGHTNESS"),
    ("MAX_BRIGHTNESS", "STATUS_LED_SETTINGS/MAX_BRIGHTNESS"),
    ("MIN_LUX", "STATUS_LED_SETTINGS/MIN_LUX"),
    ("MAX_LUX", "STATUS_LED_SETTINGS/MAX_LUX"),
];
const BACK_ALL: &[(&str, &str)] = &[
    ("MIN_BRIGHTNESS", "BACKLIGHT_LED_SETTINGS/MIN_BRIGHTNESS"),
    ("MAX_BRIGHTNESS", "BACKLIGHT_LED_SETTINGS/MAX_BRIGHTNESS"),
    ("MIN_LUX", "BACKLIGHT_LED_SETTINGS/MIN_LUX"),
    ("MAX_LUX", "BACKLIGHT_LED_SETTINGS/MAX_LUX"),
];
const SAVER_ALL: &[(&str, &str)] = &[
    ("SHOW_DATE", "screensaver_show_date"),
    ("SHOW_TIME", "screensaver_show_time"),
    ("SHOW_ACTIVE_MEDIA", "screensaver_show_media"),
    ("SHOW_TEMPERATURE", "screensaver_show_temperature"),
    ("TEMPERATURE_SOURCE", "screensaver_temperature_source"),
    ("SHOW_PHOTOS", "screensaver_show_photos"),
    ("FIT_TO_SCREEN", "screensaver_fit_to_screen"),
];

const TOUCH_ALL: &[(&str, &str)] = &[
    ("PROXIMITY_SENSOR_ENABLED", "proximity_sensor_enabled"),
    ("DND_ALLOW_INTERCOM", "dnd_allow_intercom"),
    ("DND_ALLOW_MOTION_ALERTS", "dnd_allow_motion_alerts"),
    ("DND_WAKE_ON_VOICE", "dnd_wake_on_voice"),
    ("DM_ALLOW_DND", "dm_allow_dnd"),
    ("DM_DISABLE_PROXIMITY", "dm_disable_proximity"),
    ("DM_WAKE_TO_SCREENSAVER", "dm_wake_to_screensaver"),
    ("ENABLE_NIGHT_SCHEDULE", "night_schedule_enabled"),
    ("START_TIME", "night_schedule_start_time"),
    ("STOP_TIME", "night_schedule_stop_time"),
];
/// What a screen says of itself: `SCREEN_OWN` are the T5 ones, whose screen is set up here; the older
/// ones only know a simple screen saver.
const SCREEN_OWN: &str = "has_uiconfiguration_settings";
const OLD_SAVER: &str = "has_screensaver_legacy";
const SAVER_TIME: Kind = Pick(&[
    ("0", "Never"), ("15", "15 seconds"), ("30", "30 seconds"), ("45", "45 seconds"), ("60", "1 minute"), ("120", "2 minutes"), ("180", "3 minutes"), ("300", "5 minutes"),
    ("600", "10 minutes"), ("900", "15 minutes"), ("1200", "20 minutes"), ("1500", "25 minutes"), ("1800", "30 minutes"), ("2700", "45 minutes"), ("3600", "1 hour"),
]);
const HOME_TIME: Kind = Pick(&[
    ("0", "Never"), ("60", "1 minute"), ("120", "2 minutes"), ("180", "3 minutes"), ("300", "5 minutes"), ("600", "10 minutes"), ("900", "15 minutes"), ("1200", "20 minutes"),
    ("1500", "25 minutes"), ("1800", "30 minutes"), ("2700", "45 minutes"), ("3600", "1 hour"),
]);
/// Hours as the controller stores them: midnight is 24.
const HOUR: Kind = Pick(&[
    ("24", "12 AM"), ("1", "1 AM"), ("2", "2 AM"), ("3", "3 AM"), ("4", "4 AM"), ("5", "5 AM"), ("6", "6 AM"), ("7", "7 AM"), ("8", "8 AM"), ("9", "9 AM"), ("10", "10 AM"), ("11", "11 AM"),
    ("12", "12 PM"), ("13", "1 PM"), ("14", "2 PM"), ("15", "3 PM"), ("16", "4 PM"), ("17", "5 PM"), ("18", "6 PM"), ("19", "7 PM"), ("20", "8 PM"), ("21", "9 PM"), ("22", "10 PM"), ("23", "11 PM"),
]);
const USE_ALL: &[(&str, &str)] = &[
    ("USE_NAVIGATION_SOUNDS", "device_use_navigation_sounds"),
    ("RETURN_HOME_AFTER", "device_return_home_after"),
    ("REMEMBER_FILTER_STATE", "device_remember_filter_state"),
];

pub const PAGES: &[Page] = &[
    Page {
        key: "light",
        on: On::Shown,
        has: "light_brightness_on_mode_preset_id",
        fields: &[
            f("light_brightness_on_mode_preset_id", "Brightness On Mode", "Brightness", "SET_BRIGHTNESS_ON_MODE", "PRESET_ID", Preset("Level"))
                .help("What the light goes to when it is switched on: the level of a preset, or the level it had before")
                .needs("can/dimmer can/brightness_on_mode_preset"),
            f("light_color_on_mode_preset_id", "Color On Mode: On Preset", "Color", "SET_COLOR_ON_MODE", "PRESET_ID", Preset("Color"))
                .with(&[
                    ("FADE_PRESET_ID", "light_color_on_mode_fade_preset_id"),
                    ("FADE_PRESET_ORIGIN", "light_color_on_mode_fade_preset_origin"),
                ])
                .fixed(&[("PRESET_ORIGIN", "1")])
                .needs("can/color_on_mode_preset"),
            f("light_color_on_mode_fade_preset_id", "Color On Mode: Dim Preset", "Color", "SET_COLOR_ON_MODE", "FADE_PRESET_ID", Preset("Color"))
                .with(&[
                    ("PRESET_ID", "light_color_on_mode_preset_id"),
                    ("PRESET_ORIGIN", "light_color_on_mode_preset_origin"),
                ])
                .fixed(&[("FADE_PRESET_ORIGIN", "1")])
                .needs("can/color_on_mode_fade"),
        ],
    },
    Page {
        key: "dimmer",
        on: On::Driver,
        // Every wall dimmer, switch, puck, plug-in and wired keypad of the third generation keeps some
        // of these. Loads of a panel (`WATTS`) have a page of their own.
        has: "ROCKER_AS_KEYPAD|BACKLIGHT_CURVE|IGNORE_ONLINE|DIMMING_MODE|AUTO_OFF_TIME !WATTS",
        fields: &[
            f("DIMMING_MODE", "Dimming Mode", "Load", "DIMMING_MODE", "MODE", PHASE),
            f("LOAD_TYPE", "Load Type", "Load", "SET_LOAD_TYPE", "MODE", ZERO_TEN).needs("capabilities/zero_ten_volt"),
            f("AUTO_OFF_TIME", "Auto Off after", "Load", "SET_AUTO_OFF", "TIME", Int(0, 65535)).unit("s, 0 = never"),
            f("PREVIOUS_ON_LEVEL_ENABLED", "Turn on to previous level rather than preset level", "Brightness", "SET_PREVIOUS_ON_LEVEL_ENABLED", "ENABLED", Bool),
            f("ROCKER_AS_KEYPAD", "Use as 2 Button Keypad", "Rocker", "ROCKER_AS_KEYPAD", "MODE", Bool)
                .help("Makes a button connection for each half of the rocker"),
            f("BUTTONS_CONTROL_LOAD", "Buttons Control Load", "Rocker", "BUTTONS_CONTROL_LOAD", "MODE", Bool),
            f("LEDS_FOLLOW_LOAD", "LEDs Follow Load", "Rocker", "LEDS_FOLLOW_LOAD", "MODE", Bool),
            f("BACKLIGHT_COLOR", "Backlight color", "Backlight", "SET_BACKLIGHT_COLOR", "COLOR", Color),
            f("BACKLIGHT_CURVE", "Backlight curve", "Backlight", "BACKLIGHT_CURVE", "LEVEL", Int(0, 255)),
            f("BACKLIGHT_LED_SETTINGS/MIN_BRIGHTNESS", "Backlight: brightness in a dark room", "Backlight", "BACKLIGHT_LED_SETTINGS", "MIN_BRIGHTNESS", Int(0, 255)).with(BACK_ALL),
            f("BACKLIGHT_LED_SETTINGS/MAX_BRIGHTNESS", "Backlight: brightness in a bright room", "Backlight", "BACKLIGHT_LED_SETTINGS", "MAX_BRIGHTNESS", Int(0, 255)).with(BACK_ALL),
            f("BACKLIGHT_LED_SETTINGS/MIN_LUX", "Backlight: room counts as dark below", "Backlight", "BACKLIGHT_LED_SETTINGS", "MIN_LUX", Int(0, 255)).with(BACK_ALL),
            f("BACKLIGHT_LED_SETTINGS/MAX_LUX", "Backlight: room counts as bright above", "Backlight", "BACKLIGHT_LED_SETTINGS", "MAX_LUX", Int(0, 255)).with(BACK_ALL),
            f("STATUS_LED_SETTINGS/MIN_BRIGHTNESS", "Status LED: brightness in a dark room", "Status LED", "STATUS_LED_SETTINGS", "MIN_BRIGHTNESS", Int(0, 255)).with(LED_ALL),
            f("STATUS_LED_SETTINGS/MAX_BRIGHTNESS", "Status LED: brightness in a bright room", "Status LED", "STATUS_LED_SETTINGS", "MAX_BRIGHTNESS", Int(0, 255)).with(LED_ALL),
            f("STATUS_LED_SETTINGS/MIN_LUX", "Status LED: room counts as dark below", "Status LED", "STATUS_LED_SETTINGS", "MIN_LUX", Int(0, 255)).with(LED_ALL),
            f("STATUS_LED_SETTINGS/MAX_LUX", "Status LED: room counts as bright above", "Status LED", "STATUS_LED_SETTINGS", "MAX_LUX", Int(0, 255)).with(LED_ALL),
            f("ENGRAVING", "Engraving", "Engraving", "ENGRAVING", "NAME", Plate),
            f("ENGRAVING_ALIGNMENT", "Engraving Alignment", "Engraving", "ENGRAVING_ALIGNMENT", "ID", Pick(ALIGNMENT)),
            f("TEXT_SIZE", "Engraving Size", "Engraving", "TEXT_SIZE", "ID", Pick(TEXT_SIZE)),
            f("FINISH", "Button Finish", "Engraving", "BUTTON_FINISH", "FINISH", Pick(FINISH)),
            f("HIDE_FROM_NAV", "Hide From Nav", "Navigator", "HIDE_FROM_NAV", "HIDDEN", Bool).help("On: hidden in the Lights menu of every room. Off: shown in its own room and in no other. Single rooms are chosen on the tab \"Room Visibility\""),
            f("IGNORE_ONLINE", "Ignore device when it comes online", "Navigator", "IGNORE_ONLINE", "IGNORE", Bool),
        ],
    },
    // The one switch that works without electronics: only its engraving is kept.
    Page {
        key: "switch",
        on: On::Shown,
        has: "ENGRAVING !ROCKER_AS_KEYPAD !BUTTON_LIST_INFO !KEYPAD_BUTTON_INFO",
        fields: &[
            f("ENGRAVING", "Engraving", "Engraving", "ENGRAVING", "NAME", Plate),
            f("ENGRAVING_ALIGNMENT", "Engraving Alignment", "Engraving", "ENGRAVING_ALIGNMENT", "ID", Pick(ALIGNMENT)),
            f("TEXT_SIZE", "Engraving Size", "Engraving", "TEXT_SIZE", "ID", Pick(TEXT_SIZE)),
            f("FINISH", "Button Finish", "Engraving", "BUTTON_FINISH", "FINISH", Pick(FINISH)),
        ],
    },
    Page {
        key: "keypad",
        on: On::Shown,
        has: "UP_DOWN_BEHAVIOR|KEYPAD_BUTTON_INFO",
        fields: &[
            f("UP_DOWN_BEHAVIOR", "Down / Up Button Behavior", "Keypad", "SET_UP_DOWN_BUTTON", "MODE", Pick(&[
                ("0", "Regular Button"),
                ("1", "Track Last Button"),
                ("2", "Control Load"),
                ("4", "Control Load 2"),
            ])),
            f("UP_DOWN_AUTOBIND", "Auto-Connect Down/Up", "Keypad", "SET_UP_DOWN_BUTTON_AUTOBIND", "AUTOBIND", Bool),
            f("FINISH", "Button Finish", "Engraving", "FINISH", "ID", Pick(FINISH)).needs("capabilities/custom_finishes"),
            f("ENGRAVING_ALIGNMENT", "Engraving Alignment", "Engraving", "ENGRAVING_ALIGNMENT", "ID", Pick(ALIGNMENT)).needs("capabilities/engravable"),
            f("TEXT_SIZE", "Engraving Size", "Engraving", "TEXT_SIZE", "ID", Pick(TEXT_SIZE)).needs("capabilities/engravable"),
        ],
    },
    Page {
        key: "load",
        on: On::Driver,
        has: "WATTS",
        fields: &[
            f("LOAD_NUMBER", "Load number", "Load", "LOAD_NUMBER", "LOAD_NUMBER", Text),
            f("WATTS", "Watts", "Load", "WATTS", "RATE", Int(0, 10000)).unit("W").help("A load of 0 W is refused by its module"),
            f("LOAD_TYPE", "Load Type", "Load", "SET_LOAD_TYPE", "MODE", ZERO_TEN).needs("capabilities/zero_ten_volt"),
            f("DIMMING_MODE", "Dimming Mode", "Load", "DIMMING_MODE", "MODE", PANEL_PHASE),
            f("AUTO_OFF_TIME", "Auto Off after", "Load", "SET_AUTO_OFF", "TIME", Int(0, 65535)).unit("s, 0 = never"),
            f("POWER_BOOST", "Power boost", "Load", "POWER_BOOST", "POWER_BOOST", Bool),
            f("EXTERNAL_RELAY", "External relay", "Load", "EXTERNAL_RELAY", "EXTERNAL_RELAY", Bool),
            f("ARC_FAULT", "Arc-fault breaker", "Load", "ARC_FAULT", "ARC_FAULT", Bool),
        ],
    },
    Page {
        key: "module",
        on: On::Driver,
        has: "NUM_LIGHTS",
        fields: &[
            f("NOMINAL_VOLTAGE", "Nominal Voltage", "Module", "NOMINAL_VOLTAGE", "LEVEL", From("capabilities/nominal_voltages")).unit("V"),
            // One or two on a dimmer module. A relay module always has four; told a fifth, the Director goes down.
            f("NUM_CIRCUITS", "Circuits", "Module", "NUM_CIRCUITS", "LEVEL", Pick(&[("1", "1"), ("2", "2")])).needs(DIMS),
            f("PANEL_TYPE", "In a Control4 panel", "Module", "PANEL_TYPE", "TYPE", Bit).needs("capabilities/dimmer !capabilities/zero_ten_volt"),
            f("AUX_LOCATION", "Aux location", "Module", "AUX_LOCATION", "LOCATION", Text),
            // The controller stores the circuits under these four names, in this order.
            circuit("CIRCUIT_/AMPS", "Breaker 1", "AMPS", AMPS, &[("AMPS", "CIRCUIT_/AMPS"), ("ARC_FAULT", "CIRCUIT_/ARC_FAULT")], &[("INDEX", "0")]),
            circuit("CIRCUIT_/ARC_FAULT", "Breaker 1 is an arc-fault breaker", "ARC_FAULT", Bit, &[("AMPS", "CIRCUIT_/AMPS"), ("ARC_FAULT", "CIRCUIT_/ARC_FAULT")], &[("INDEX", "0")]),
            circuit("IRCUIT_/AMPS", "Breaker 2", "AMPS", AMPS, &[("AMPS", "IRCUIT_/AMPS"), ("ARC_FAULT", "IRCUIT_/ARC_FAULT")], &[("INDEX", "1")]),
            circuit("IRCUIT_/ARC_FAULT", "Breaker 2 is an arc-fault breaker", "ARC_FAULT", Bit, &[("AMPS", "IRCUIT_/AMPS"), ("ARC_FAULT", "IRCUIT_/ARC_FAULT")], &[("INDEX", "1")]),
            circuit("RCUIT_/AMPS", "Breaker 3", "AMPS", AMPS, &[("AMPS", "RCUIT_/AMPS"), ("ARC_FAULT", "RCUIT_/ARC_FAULT")], &[("INDEX", "2")]),
            circuit("RCUIT_/ARC_FAULT", "Breaker 3 is an arc-fault breaker", "ARC_FAULT", Bit, &[("AMPS", "RCUIT_/AMPS"), ("ARC_FAULT", "RCUIT_/ARC_FAULT")], &[("INDEX", "2")]),
            circuit("CUIT_/AMPS", "Breaker 4", "AMPS", AMPS, &[("AMPS", "CUIT_/AMPS"), ("ARC_FAULT", "CUIT_/ARC_FAULT")], &[("INDEX", "3")]),
            circuit("CUIT_/ARC_FAULT", "Breaker 4 is an arc-fault breaker", "ARC_FAULT", Bit, &[("AMPS", "CUIT_/AMPS"), ("ARC_FAULT", "CUIT_/ARC_FAULT")], &[("INDEX", "3")]),
        ],
    },
    Page {
        key: "screen",
        on: On::Shown,
        // What a touch screen, or a controller with a screen output, answers to GET_SETUP.
        has: "display_device_setup",
        fields: &[
            f("adaptive_brightness", "Adaptive Brightness", "Screen", "SET_ADAPTIVE_BRIGHTNESS", "ADAPTIVE_BRIGHTNESS_ENABLED", Bool).needs("has_adaptive_brightness"),
            f("screensaver_mode", "Mode", "Screensaver", "SET_SCREENSAVER_MODE", "MODE", Pick(&[
                ("none", "None"),
                ("blank", "Blank"),
                ("dateandtime", "Date and time"),
                ("media", "Active Media"),
                ("photos", "Photos"),
                ("custom", "Custom"),
            ])).needs(OLD_SAVER),
            f("screensaver_starttime", "Screensaver Timeout", "Screensaver", "SET_SCREENSAVER_START_TIME", "TIME", SAVER_TIME).needs(OLD_SAVER),
            f("screensaver_enabled", "Screensaver", "Screensaver", "SET_SCREENSAVER_ENABLE", "STATE", Bool).needs(SCREEN_OWN),
            f("screensaver_timeout", "Screensaver Timeout", "Screensaver", "SET_SCREENSAVER_TIMEOUT", "TIMEOUT", SAVER_TIME).needs(SCREEN_OWN),
            f("screensaver_show_date", "Show Current Date", "Screensaver", "SET_SCREENSAVER_SETTINGS", "SHOW_DATE", Bool).with(SAVER_ALL).needs(SCREEN_OWN),
            f("screensaver_show_time", "Show Current Time", "Screensaver", "SET_SCREENSAVER_SETTINGS", "SHOW_TIME", Bool).with(SAVER_ALL).needs(SCREEN_OWN),
            f("screensaver_show_media", "Show Active Media", "Screensaver", "SET_SCREENSAVER_SETTINGS", "SHOW_ACTIVE_MEDIA", Bool).with(SAVER_ALL).needs(SCREEN_OWN),
            f("screensaver_show_temperature", "Show Temperature", "Screensaver", "SET_SCREENSAVER_SETTINGS", "SHOW_TEMPERATURE", Bool).with(SAVER_ALL).needs(SCREEN_OWN),
            f("screensaver_temperature_source", "Temperature Source", "Screensaver", "SET_SCREENSAVER_SETTINGS", "TEMPERATURE_SOURCE", Pick(&[("1", "Outside"), ("2", "Inside")])).with(SAVER_ALL).needs(SCREEN_OWN),
            f("screensaver_show_photos", "Show Photos", "Screensaver", "SET_SCREENSAVER_SETTINGS", "SHOW_PHOTOS", Bool).with(SAVER_ALL).needs(SCREEN_OWN),
            f("screensaver_fit_to_screen", "Fit to Screen", "Screensaver", "SET_SCREENSAVER_SETTINGS", "FIT_TO_SCREEN", Bool).with(SAVER_ALL).needs(SCREEN_OWN),
            f("proximity_sensor_enabled", "Proximity Sensor", "Sensors", "SET_TOUCHSCREEN_SETTINGS", "PROXIMITY_SENSOR_ENABLED", Bool).with(TOUCH_ALL).needs(SCREEN_OWN).help("It wakes when someone comes near"),
            f("motion_not_sensed_interval", "Motion Not Sensed Interval", "Sensors", "SET_MOTION_NOT_SENSED_INTERVAL", "INTERVAL", Int(5000, 30000)).unit("ms").needs(SCREEN_OWN).help("So long without anybody near counts as nobody there"),
            f("dnd_allow_intercom", "Allow Intercom", "Do Not Disturb", "SET_TOUCHSCREEN_SETTINGS", "DND_ALLOW_INTERCOM", Bool).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("dnd_allow_motion_alerts", "Allow Motion Alerts", "Do Not Disturb", "SET_TOUCHSCREEN_SETTINGS", "DND_ALLOW_MOTION_ALERTS", Bool).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("dnd_wake_on_voice", "Wake on Voice", "Do Not Disturb", "SET_TOUCHSCREEN_SETTINGS", "DND_WAKE_ON_VOICE", Bool).with(TOUCH_ALL).needs("has_dnd_wake_on_voice"),
            f("night_schedule_enabled", "Night Schedule", "Dark Mode", "SET_TOUCHSCREEN_SETTINGS", "ENABLE_NIGHT_SCHEDULE", Bool).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("night_schedule_start_time", "Starts", "Dark Mode", "SET_TOUCHSCREEN_SETTINGS", "START_TIME", HOUR).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("night_schedule_stop_time", "Stops", "Dark Mode", "SET_TOUCHSCREEN_SETTINGS", "STOP_TIME", HOUR).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("dm_allow_dnd", "Do Not Disturb when in Dark Mode", "Dark Mode", "SET_TOUCHSCREEN_SETTINGS", "DM_ALLOW_DND", Bool).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("dm_disable_proximity", "Disable Proximity", "Dark Mode", "SET_TOUCHSCREEN_SETTINGS", "DM_DISABLE_PROXIMITY", Bool).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("dm_wake_to_screensaver", "Wake to Screensaver", "Dark Mode", "SET_TOUCHSCREEN_SETTINGS", "DM_WAKE_TO_SCREENSAVER", Bool).with(TOUCH_ALL).needs(SCREEN_OWN),
            f("device_use_navigation_sounds", "Use Navigation Sounds", "Device Settings", "SET_DEVICE_SETTINGS", "USE_NAVIGATION_SOUNDS", Bool).with(USE_ALL).needs(SCREEN_OWN),
            f("device_return_home_after", "Return Home After", "Device Settings", "SET_DEVICE_SETTINGS", "RETURN_HOME_AFTER", HOME_TIME).with(USE_ALL).needs(SCREEN_OWN),
            f("device_remember_filter_state", "Remember Filter State", "Device Settings", "SET_DEVICE_SETTINGS", "REMEMBER_FILTER_STATE", Bool).with(USE_ALL).needs(SCREEN_OWN),
        ],
    },
    Page {
        key: "panel",
        on: On::Driver,
        has: "uidevice_glassedge_setup",
        fields: &[f("proximity_sensor_enabled", "Proximity Sensor", "Sensors", "SET_PROXIMITY_SENSOR_ENABLED", "IS_ENABLED", Bool).needs("has_proximity_sensor").help("It wakes when someone comes near")],
    },
    // The first IP cameras (Axis, Panasonic, a picture on the web). Each pair is sent together, and
    // the camera takes neither when one of them is empty.
    Page {
        key: "ipcamera",
        on: On::Shown,
        has: "uses_basic_auth",
        fields: &[
            f("hostname", "Hostname / IP Address", "Camera", "SET_HOST_AND_PORT", "Hostname", Host).with(HOST_PORT).needs("capabilities/is_camera").whole(),
            f("port", "Port", "Camera", "SET_HOST_AND_PORT", "Port", Int(1, 65535)).with(HOST_PORT).needs("capabilities/is_camera").whole(),
            f("url", "Address of the picture", "Camera", "SET_URL", "URL", Text).with(URL_REFRESH).needs("!capabilities/is_camera").whole(),
            f("refresh", "New picture every", "Camera", "SET_URL", "REFRESH", Int(1, 1440)).unit("min").with(URL_REFRESH).needs("!capabilities/is_camera").whole(),
            f("basic_auth_username", "User name:password", "Camera", "SET_BASIC_AUTH", "Username", Login("basic_auth_password"))
                .help("Both together, like viewer:secret. Only the user name is shown. Empty: the camera wants none"),
        ],
    },
    Page {
        key: "camera",
        on: On::Shown,
        has: "snapshot_refresh_rate",
        fields: &[
            f("address", "Hostname / IP Address", "Network", "SET_ADDRESS", "ADDRESS", Host),
            f("http_port", "HTTP port", "Network", "SET_HTTP_PORT", "PORT", Int(0, 65535)),
            f("https_port", "HTTPS port", "Network", "SET_HTTPS_PORT", "PORT", Int(0, 65535)),
            f("rtsp_port", "RTSP port", "Network", "SET_RTSP_PORT", "PORT", Int(0, 65535)),
            f("use_https", "Use HTTPS", "Network", "SET_USE_HTTPS", "USE_HTTPS", Bool),
            f("publicly_accessible", "Publicly Accessible", "Network", "SET_PUBLICLY_ACCESSIBLE", "PUBLICLY_ACCESSIBLE", Bool),
            f("authentication_required", "Authentication Required", "Authentication", "SET_AUTHENTICATION_REQUIRED", "REQUIRED", Bool),
            f("authentication_type", "Authentication Type", "Authentication", "SET_AUTHENTICATION_TYPE", "TYPE", Pick(&[("BASIC", "Basic"), ("DIGEST", "Digest")])),
            f("username", "User name", "Authentication", "SET_USERNAME", "USERNAME", Text),
            f("password", "Password", "Authentication", "SET_PASSWORD", "PASSWORD", Secret),
            f("snapshot_refresh_rate", "Snapshot Refresh Rate", "Picture", "SET_SNAPSHOT_REFRESH_RATE", "RATE", Int(0, 86400)).unit("s"),
            f("aspect_ratio", "Aspect Ratio", "Picture", "SET_ASPECT_RATIO", "RATIO", From("aspect_ratios_list")),
        ],
    },
    Page {
        key: "remote",
        on: On::Shown,
        has: "ShowDiscreteVolumeBar",
        fields: &[
            f("ButtonBehavior", "Watch/Listen Button Behavior", "Remote", "SET_BUTTON_BEHAVIOR", "BEHAVIOR", Pick(&[
                ("ShowDeviceList", "Show Device List"),
                ("SelectMRU", "Select Most Recently Used Device"),
                ("NoAction", "No Action"),
            ])),
            f("ShowDiscreteVolumeBar", "Show Volume Popups", "Remote", "SET_DISPLAY_VOLUME_BAR", "enabled", Bool),
        ],
    },
    Page {
        key: "intercom",
        on: On::Shown,
        has: "microphoneGain",
        // An intercom keeps all of these, also the ones it has no use for: only what it says it has.
        fields: &[
            f("dndSetting", "Do not disturb", "Calls", "SET_DND", "dndSetting", Bool).needs("can/hasDoNotDisturb"),
            f("autoAnswer", "Auto Answer", "Calls", "SET_AUTO_ANSWER", "autoAnswer", Bool).needs("can/hasAutoAnswer"),
            f("monitorMode", "Monitor Mode", "Calls", "SET_MONITOR_MODE", "monitorMode", Bool).needs("can/hasMonitorMode"),
            f("playDoorChime", "Play the door chime", "Calls", "SET_PLAY_DOORCHIME", "playDoorChime", Bool).needs("can/hasPlayDoorChime"),
            f("ringerVol", "Ringer volume", "Sound", "SET_RINGER_VOLUME", "ringerVol", Int(0, 100)).unit("%").needs("can/useRinger"),
            f("speakerVol", "Speaker volume", "Sound", "SET_SPEAKER_VOLUME", "speakerVol", Int(0, 100)).unit("%").needs("can/useSpeaker"),
            f("microphoneGain", "Microphone", "Sound", "SET_MICROPHONE_GAIN", "microphoneGain", Int(0, 100)).unit("%").needs("can/useMicrophone"),
            // Composer's rule: not on newer hardware, door stations and T4 screens (kind 1).
            f("disableEchoCancellation", "Disable Echo Cancellation", "Sound", "SET_DISABLE_ECHOCANCELLATION", "disableEchoCancellation", Bool)
                .needs("hardwareVersion=1 !can/isDoorStation can/driverArchType!=1 can/useSpeaker"),
            f("sendVideo", "Send video", "Video", "SET_SEND_VIDEO", "sendVideo", Bool).needs("can/hasCamera !useAltCamera"),
            f("highDefinition", "High definition", "Video", "SET_HIGH_DEFINITION", "highDefinition", Bool).needs("can/hasHighDefinition"),
            f("altCameraProxyId", "Alternate Camera", "Video", "SET_ALT_CAMERA_PROXYID", "altCameraProxyId", Listed("cameras"))
                .help("Another camera of the house that is shown when this one calls"),
            f("dialPadUI", "Show the dial pad", "Screen", "SET_DIAL_PAD_UI", "dialPadUI", Bool).needs("can/hasDialPadUI"),
            f("excludeFromNav", "Exclude from Navigator", "Screen", "SET_EXCLUDE_FROM_NAVIGATOR", "excludeFromNav", Bool),
            f("custom_button#1/useCustomButton", "First button in a call", "Buttons in a call", "SET_USE_CUSTOM_BUTTON", "useCustomButton", Bool).fixed(&[("buttonId", "1")]).needs("can/hasButtons"),
            f("custom_button#1/customButtonLabel", "It says", "Buttons in a call", "SET_CUSTOM_BUTTON_LABEL", "customButtonLabel", Text).fixed(&[("buttonId", "1")]).needs("can/hasButtons custom_button#1/useCustomButton"),
            f("custom_button#2/useCustomButton", "Second button in a call", "Buttons in a call", "SET_USE_CUSTOM_BUTTON", "useCustomButton", Bool).fixed(&[("buttonId", "2")]).needs("can/hasButtons"),
            f("custom_button#2/customButtonLabel", "It says", "Buttons in a call", "SET_CUSTOM_BUTTON_LABEL", "customButtonLabel", Text).fixed(&[("buttonId", "2")]).needs("can/hasButtons custom_button#2/useCustomButton"),
        ],
    },
    Page {
        key: "rates",
        on: On::Shown,
        has: "light_level_rate",
        fields: &[
            f("light_level_rate", "Default Brightness Rate", "Rates", "SET_BRIGHTNESS_RATE_DEFAULT", "LIGHT_BRIGHTNESS_RATE_DEFAULT", Within("can/brightness_rate_min", "can/brightness_rate_max")).unit("ms")
                .needs("can/dimmer")
                .help("When nothing else says how fast"),
            f("light_color_rate", "Default Color Rate", "Rates", "SET_COLOR_RATE_DEFAULT", "LIGHT_COLOR_RATE_DEFAULT", Within("can/color_rate_min", "can/color_rate_max")).unit("ms")
                .needs("can/color_on_mode_preset capabilities/color_rate_behavior=2"),
        ],
    },
    Page {
        key: "relay",
        on: On::Shown,
        has: "relay_inverted",
        fields: &[
            f("current_state", "State", "Relay", "", "", Read(OPEN)),
            f("relay_inverted", "Invert Relay", "Relay", "SET_RELAY_TYPE", "INVERT_RELAY", Bool).help("Open counts as closed, and closed as open"),
            f("pulse_type", "Type", "Relay", "SET_PULSE_TYPE", "PULSE_TYPE", Pick(&[("False", "Toggle"), ("True", "Pulse")])).help("Toggle: it stays the way it was switched. Pulse: it goes back by itself after the Pulse Length"),
            f("pulse_length", "Pulse Length", "Relay", "SET_PULSE_LENGTH", "PULSE_LENGTH", Int(1, 1000)).unit("ms"),
            f("sensor_debounce", "Enable Debounce Timer", "Sensor", "ENABLE_SENSOR_DEBOUNCE", "DEBOUNCE_SENSOR", Bool),
            f("sensor_debounce_length", "Debounce Time", "Sensor", "SET_SENSOR_DEBOUNCE_TIME", "DEBOUNCE_TIME", Int(100, 10_000)).unit("ms"),
            f("watts", "Watts", "Relay", "WATTS", "RATE", Int(0, 2000)).unit("W"),
        ],
    },
    Page {
        key: "contact",
        on: On::Shown,
        has: "invertsensor",
        fields: &[
            f("current_state", "State", "Sensor", "", "", Read(OPEN)),
            f("invertsensor", "Invert Sensor", "Sensor", "SET_SENSOR_TYPE", "INVERT_SENSOR", Bool).help("Open counts as closed, and closed as open"),
            f("debounce", "Enable Debounce Timer", "Sensor", "SET_DEBOUNCETIME", "SETDEBOUNCE", Bool).with(&[("SETDEBOUNCE", "debounce"), ("TIME", "debouncetime")]),
            f("debouncetime", "Debounce Time", "Sensor", "SET_DEBOUNCETIME", "TIME", Int(1, 10_000)).unit("ms").with(&[("SETDEBOUNCE", "debounce"), ("TIME", "debouncetime")]),
        ],
    },
    Page {
        key: "tv",
        on: On::Shown,
        has: "defaultinput",
        fields: &[f("defaultinput@idbinding", "Default Input", "TV", "SET_DEFAULT_INPUT", "BINDING_ID", Listed("tv_inputs"))],
    },
    Page {
        key: "fan",
        on: On::Shown,
        has: "speed_names",
        fields: &[f("preset_speed", "Speed when switched on", "Fan", "DESIGNATE_PRESET", "PRESET", Numbered("speed_names", 1)).needs("can_set_preset")],
    },
    Page {
        key: "blind",
        on: On::Shown,
        has: "blind_setup",
        fields: &[
            f("blind_setup/type", "Kind", "Blind", "SET_TYPE", "TYPE", Numbered("blind_setup/types", 0)).needs("!blind_setup/type_locked"),
            f("blind_setup/movement", "Moves", "Blind", "SET_MOVEMENT", "MOVEMENT", Numbered("blind_setup/movements", 0)).needs("!blind_setup/movement_locked"),
        ],
    },
    // A blind that is worked by one or two relays.
    Page {
        key: "blind_relay",
        on: On::Driver,
        has: "num_relays",
        fields: &[
            f("num_relays", "Worked by", "Relays", "SET_NUM_RELAYS", "NUM_RELAYS", Pick(&[("1", "One relay for both ways"), ("2", "One relay for up, one for down")])),
            f("pulse_type_dual", "When it moves", "Relays", "SET_PULSE_TYPE_DUAL", "PULSE_TYPE_DUAL", HOLD).needs("num_relays=2"),
            f("pulse_length_dual", "Pulse", "Relays", "SET_PULSE_LENGTH_DUAL", "PULSE_LENGTH_DUAL", Int(1, 60_000)).unit("ms").needs("num_relays=2 pulse_type_dual=1").help(MOTOR),
            f("pulse_type_single", "When it moves", "Relays", "SET_PULSE_TYPE_SINGLE", "PULSE_TYPE_SINGLE", HOLD).needs("num_relays=1"),
            f("pulse_length_single", "Pulse", "Relays", "SET_PULSE_LENGTH_SINGLE", "PULSE_LENGTH_SINGLE", Int(1, 60_000)).unit("ms").needs("num_relays=1 pulse_type_single=1").help(MOTOR),
            f("can_stop", "A pulse can stop it", "Relays", "SET_CAN_STOP", "CAN_STOP", Bool),
            f("stop_pulse", "Pulse to stop it", "Relays", "SET_STOP_PULSE", "STOP_PULSE", Int(1, 60_000)).unit("ms").needs("can_stop").help(MOTOR),
            f("delay_up", "All the way up takes", "Way", "SET_UP_DELAY", "UP_DELAY", Int(1, 600)).unit("s").help(MOTOR),
            f("delay_down", "All the way down takes", "Way", "SET_DOWN_DELAY", "DOWN_DELAY", Int(1, 600)).unit("s").help(MOTOR),
        ],
    },
    Page {
        key: "dvd",
        on: On::Shown,
        has: "dvd_autoplay_state",
        fields: &[f("dvd_autoplay_state", "Autoplay on Selection", "Player", "SET_AUTOPLAY", "AUTOPLAYSTATE", Bit)],
    },
    Page {
        key: "changer",
        on: On::Driver,
        has: "autoscan",
        fields: &[
            f("autoscan", "Read its discs by itself", "Disc changer", "SET_AUTOSCAN", "STATE", Bool),
            f("ignore", "Ignore play, stop and pause it did not expect", "Disc changer", "SET_IGNORE", "ignore", Bool),
        ],
    },
    Page {
        key: "modulator",
        on: On::Shown,
        has: "channelnumber",
        fields: &[f("channelnumber", "Channel", "Modulator", "SET_CHANNEL", "CHANNEL_NUMBER", Int(1, 135))],
    },
    Page {
        key: "tuner",
        on: On::Driver,
        has: "tunerconfig",
        fields: &[f("tunerconfig/mode", "Tune to even and odd frequencies", "Tuner", "SET_MODE", "MODE", Bit).help("For countries outside North America")],
    },
    Page {
        key: "dry_contact",
        on: On::Driver,
        has: "POWER_12v_OUTPUT",
        fields: &[
            f("POWER_12v_OUTPUT", "12 V output on", "Power", "Power12vOutput", "power_12v", Bool),
            f("BUTTON1_BUTTON_SEQUENCES", "Contact 1 can restart or reset the module", "Pressed many times", "BUTTON_SEQUENCES_ENABLED", "ENABLED", Bool).fixed(&[("BUTTON_ID", "1")]).help(MANY),
            f("BUTTON2_BUTTON_SEQUENCES", "Contact 2 can restart or reset the module", "Pressed many times", "BUTTON_SEQUENCES_ENABLED", "ENABLED", Bool).fixed(&[("BUTTON_ID", "2")]).help(MANY),
            f("BUTTON3_BUTTON_SEQUENCES", "Contact 3 can restart or reset the module", "Pressed many times", "BUTTON_SEQUENCES_ENABLED", "ENABLED", Bool).fixed(&[("BUTTON_ID", "3")]).help(MANY),
            f("BUTTON4_BUTTON_SEQUENCES", "Contact 4 can restart or reset the module", "Pressed many times", "BUTTON_SEQUENCES_ENABLED", "ENABLED", Bool).fixed(&[("BUTTON_ID", "4")]).help(MANY),
        ],
    },
    Page {
        key: "pool",
        on: On::Shown,
        has: "haspool",
        fields: &[
            f("haspool", "It has a pool", "Pool", "HASPOOL", "HASPOOL", Bool),
            f("hasspa", "It has a spa", "Pool", "HASSPA", "HASSPA", Bool),
            f("hasair", "It measures the air", "Pool", "HASAIR", "HASAIR", Bool),
        ],
    },
    Page {
        key: "pool_heat",
        on: On::Driver,
        has: "hassolar",
        fields: &[f("hassolar", "It has solar heating", "Pool", "HASSOLAR", "HASSOLAR", Bool)],
    },
    // What only Control4's own thermostats keep.
    Page {
        key: "wall_thermostat",
        on: On::Driver,
        has: "control4_thermostat_properties",
        fields: &[
            f("allowed_hvac_modes", "System Modes", "Thermostat", "SET_SYSTEM_MODES", "MODES", Said(&[
                ("Off,Heat", "HEAT", "Heat Only"),
                ("Off,Cool", "COOL", "Cool Only"),
                ("Off,Heat,Cool", "HEAT_COOL", "Heat or Cool"),
                ("Off,Heat,Cool,Auto", "AUTO", "Auto"),
            ])),
            f("calibration", "Temperature Calibration", "Thermostat", "SET_CALIBRATION", "VALUE", Degrees(-100, 100)).help("When its sensor reads too high or too low"),
            f("heat_cutoff", "Heating Cutoff Point", "Thermostat", "SET_HEAT_CUTOFF", "VALUE", Degrees(0, 100)),
            f("cool_cutoff", "Cooling Cutoff Point", "Thermostat", "SET_COOL_CUTOFF", "VALUE", Degrees(0, 100)),
            f("time_mode", "Time Format", "Display", "SET_TIME_MODE", "MODE", Pick(&[("HOUR_12", "12 hours"), ("HOUR_24", "24 hours")])),
            f("date_mode", "Date Format", "Display", "SET_DATE_MODE", "MODE", Pick(&[("MONTH_DAY_YEAR", "Month, day, year"), ("DAY_MONTH_YEAR", "Day, month, year")])),
            f("backlight", "Backlight Mode", "Display", "SET_BACKLIGHT_MODE", "MODE", Pick(&[("ON_BUTTON_PRESS", "On Button Press"), ("ALWAYS_ON", "Always On")])),
        ],
    },
    Page {
        key: "thermostat",
        on: On::Shown,
        has: "can_change_scale",
        fields: &[
            f("scale", "Scale", "Thermostat", "SET_SCALE", "SCALE", Pick(&[("FAHRENHEIT", "Fahrenheit"), ("CELSIUS", "Celsius")])).needs("can_change_scale"),
            f("buttons_locked", "Buttons Locked", "Thermostat", "SET_BUTTONS_LOCK", "LOCK", Bool).needs("can_lock_buttons"),
            f("lock_screen_mode", "Lock Screen", "Thermostat", "SET_LOCK_SCREEN_MODE", "MODE", From("lock_screen_modes")).needs("can_lock_screen"),
            f("using_remote_sensor", "Use Remote Temperature Sensor", "Thermostat", "SET_REMOTE_SENSOR", "IN_USE", Bool).needs("has_remote_sensor"),
            f("vacation_mode", "Vacation Mode", "Vacation", "SET_VACATION_MODE", "MODE", Pick(&[("Off", "Off"), ("On", "On")])).needs("has_vacation_mode"),
            f("vacation_heat_setpoint", "Vacation Heat Set Point", "Vacation", "SET_VAC_SETPOINT_HEAT", "KELVIN", Warmth).needs("has_vacation_mode"),
            f("vacation_cool_setpoint", "Vacation Cool Set Point", "Vacation", "SET_VAC_SETPOINT_COOL", "KELVIN", Warmth).needs("has_vacation_mode"),
        ],
    },
    Page {
        key: "partition",
        on: On::Shown,
        has: "allow_remote_disarming",
        fields: &[
            f("allow_remote_disarming", "Allow Remote Disarming", "Security", "SET_REMOTE_DISARM_FLAG", "CAN_REMOTELY_DISARM", Bool)
                .help("Off: phones and tablets can disarm only on the same network as the controller"),
            f("default_user_code", "Default User Code", "Security", "SET_DEFAULT_USER_CODE", "Code", Secret),
            f("has_fire", "Fire Emergency Enabled", "Emergency buttons", "SET_HAS_EMERGENCY", "HAS_IT", Bool).fixed(&[("EMERGENCY_NAME", "Fire")]),
            f("has_medical", "Medical Emergency Enabled", "Emergency buttons", "SET_HAS_EMERGENCY", "HAS_IT", Bool).fixed(&[("EMERGENCY_NAME", "Medical")]),
            f("has_police", "Police Emergency Enabled", "Emergency buttons", "SET_HAS_EMERGENCY", "HAS_IT", Bool).fixed(&[("EMERGENCY_NAME", "Police")]),
            f("has_panic", "Panic Emergency Enabled", "Emergency buttons", "SET_HAS_EMERGENCY", "HAS_IT", Bool).fixed(&[("EMERGENCY_NAME", "Panic")]),
        ],
    },
    Page {
        key: "group",
        on: On::Driver,
        has: "KEEP_SYNC",
        fields: &[
            f("KEEP_SYNC", "Keep loads in sync", "Load group", "SET_KEEP_SYNC", "KEEP_SYNC", Bool)
                .help("Hides the single loads in the Navigator."),
            f("ON_WHEN", "Group is on when", "Load group", "SET_ON_WHEN", "ON_WHEN", Pick(&[("0", "Any load is on"), ("1", "All loads are on"), ("2", "Specific load is on")])),
            f("REPORT_AS", "Group level reported as", "Load group", "SET_REPORT_AS", "REPORT_AS", Pick(&[("0", "The lowest load"), ("1", "The highest load"), ("2", "Specific load")])),
            f("SPECIFIC_LOAD", "Specific load", "Load group", "SET_SPECIFIC_LOAD", "ID", Listed("group_lights")),
        ],
    },
    Page {
        key: "av",
        on: On::Driver,
        has: "swap_up",
        fields: &[f("swap_up", "Swap Up/Down commands with Page Up/Page Down Commands", "Remote", "SET_UPDOWN_SWAP", "SWAPFLAG", Bool)],
    },
    // What the colored and the free buttons of a remote do with an IR device. See `remote_buttons`.
    Page { key: "remote_buttons", on: On::Driver, has: "remote_codes", fields: remote_buttons::FIELDS },
    // Control4's own remotes keep these as variables, see `full`.
    Page {
        key: "handheld",
        on: On::Shown,
        has: "variables/AWAKE_TIME",
        fields: &[
            f("variables/BATTERY_LEVEL", "Battery", "Battery", "", "", Read(&[])).unit("%"),
            f("variables/RECHARGE_STATION_ENABLE", "Enable Recharge Station", "Battery", "SET_RECHARGE_STATION_ENABLE", "enabled", Bool).needs("capabilities/can_adjust_recharge_station_enable"),
            f("variables/DISPLAY_BACKLIGHT_LEVEL", "Screen Level", "Backlight", "SET_BACKLIGHT_LEVEL", "LEVEL", Int(0, 100)).unit("%"),
            f("variables/KEY_BACKLIGHT_LEVEL", "Keypad Level", "Backlight", "SET_KEYBACKLIGHT_LEVEL", "LEVEL", Int(0, 100)).unit("%"),
            f("variables/LIGHT_SENSOR_ENABLED", "Light Sensor Enabled", "Backlight", "SET_LIGHT_SENSOR_ENABLED", "enabled", Bool).help("The keys light up only when it is dark"),
            f("variables/AWAKE_TIME", "Awake Duration", "Awake/Check In Settings", "SET_LIST_TIMEOUT", "TIMEOUT", Int(5, 60)).unit("s"),
            f("variables/WAKE_ON_MOTION", "Wake on Motion", "Awake/Check In Settings", "SET_WAKE_ON_MOTION", "level", Pick(&[("0", "Off"), ("3", "Low"), ("2", "Medium"), ("1", "High")]))
                .needs("capabilities/can_adjust_wake_on_motion capabilities/wake_on_motion_quadstate"),
            f("WAKE_ON_MOTION", "Wake on Motion", "Awake/Check In Settings", "SET_WAKE_ON_MOTION", "level", Bit)
                .needs("capabilities/can_adjust_wake_on_motion !capabilities/wake_on_motion_quadstate"),
            // Shown whenever the remote stores this (the `stored` check in `rows` does that). The old
            // `can_set_text_color` gate was copied from a text-colour field and wrongly hid check-in on
            // every remote without a colour screen.
            f("variables/CHECKING_INTERVAL_TIME", "Check In Interval", "Awake/Check In Settings", "SET_CHECK_IN_INTERVAL_TIMEOUT", "TIMEOUT", Int(10, 255)).unit("s")
                .help("How often the sleeping remote asks for news. Shorter empties the battery sooner"),
        ],
    },
    // Control4's amplifiers. The lock is the driver's, what the outputs do stands in the variables of the amplifier.
    Page {
        key: "amplifier",
        on: On::Driver,
        has: "inputs_locked_state",
        fields: &[f("inputs_locked_state", "Inputs Locked", "Amplifier", "SET_INPUT_LOCK_STATE", "STATE", Bool).help("Each input plays on the output with the same number, whatever a room chooses")],
    },
    Page {
        key: "controller",
        on: On::Driver,
        has: "DISABLE_FRONT_LED",
        fields: &[
            f("DISABLE_FRONT_LED", "Disable Front LED", "Controller", "SET_FRONT_LED_DISABLED_STATE", "state", Bool),
            f("DISABLE_HDMI_AUDIO", "Disable HDMI Audio", "Controller", "SET_HDMI_AUDIO_DISABLED_STATE", "state", Bool),
            f("PRIORITIZE_COAX_OVER_HDMI", "Prioritize Coax over HDMI", "Controller", "SET_PRIORITIZE_COAX_OVER_HDMI_STATE", "state", Bool),
        ],
    },
];

/// What the relays of a blind do while it moves.
const HOLD: Kind = Pick(&[("1", "A short pulse starts it"), ("0", "The relay stays closed")]);
const MOTOR: &str = "Too large a value can damage the motor";
const MANY: &str = "9 presses reset it, 13 make it leave the Zigbee network, 15 restart it. Switch it off where a button is pressed often";
const OPEN: &[(&str, &str)] = &[("OPENED", "Open"), ("CLOSED", "Closed"), ("UNKNOWN", "Not known")];

/// Kinds that do not store their settings: what to ask them, by what their driver calls its control. These only read.
const ASK: &[(&str, &[(&str, &[(&str, &str)])])] = &[
    ("control4_relaysingle", &[("QUERY_ALL", &[])]),
    ("control4_contactsingle", &[("QUERY_ALL", &[])]),
    // OS 3 keeps the schedule beside the item, so it is asked for too.
    ("thermostatV2", &[("GET_SETUP", &[]), ("GET_STATE", &[]), ("GET_SCHEDULE", &[])]),
    ("fan", &[("GET_SETUP", &[])]),
    ("blind", &[("GET_SETUP", &[])]),
    ("uidevice", &[("GET_SETUP", &[])]),
    ("uidevice_glassedge", &[("GET_SETUP", &[])]),
    ("light_v2", &[("GET_SETUP", &[])]),
    ("intercom", &[("GET_DEVICE_STATE", &[])]),
    ("tv", &[("GET_DEFAULT_INPUT", &[])]),
    ("security", &[("GET_SETUP", &[("WITH_DEFAULT_USER_CODE", "True")])]),
    ("securitypanel", &[("GET_SETUP", &[])]),
    ("control4_lux_load_group", &[("GET_PROPERTIES", &[])]),
];
/// What a light keeps in its `state_values`, and the tag it gets here.
const VALUES: &[(&str, &str)] = &[("c4type::Light Level::rateIncreaseDefault", "light_level_rate"), ("c4type::Light Color::rateDefault", "light_color_rate")];

/// An item for its pages: beside its stored state stands what it answers when it is asked.
pub(crate) async fn full(ctx: &Ctx, id: i64) -> AreaResult<Element> {
    let item = get_item(ctx, id).await?;
    let file = item.child_text("c4i").filter(|f| !f.trim().is_empty()).or_else(|| item.find_text("itemdata/config_data_file")).unwrap_or("").trim().to_string();
    let mut more: Vec<Element> = Vec::new();
    // Many files share one control: a gate, a doorbell and a door contact are all a `control4_contactsingle`.
    let control = item.find_text("devicedata/control").map(str::trim).filter(|c| !c.is_empty()).unwrap_or(model::stem(&file)).to_string();
    for (what, params) in ASK.iter().filter(|a| a.0.eq_ignore_ascii_case(&control)).flat_map(|a| a.1) {
        // A device that does not answer has no page; the rest of the item is still there.
        if let Ok(r) = crate::director(ctx).await?.agent_request(id, what, params).await.and_then(|r| r.check()) {
            more.extend(r.root.children);
        }
    }
    // Lights and intercoms repeat their settings there; new is only what they can do and between
    // which limits.
    if matches!(control.as_str(), "light_v2" | "intercom") {
        for e in more.iter_mut().filter(|e| matches!(e.name.as_str(), "setup" | "device_props")) {
            e.name = "can".into();
            e.children.retain(|c| c.children.is_empty() && c.attrs.is_empty());
        }
    }
    remote_buttons::beside(&item, &mut more);
    if control == "control4_remote_gen" {
        let r = crate::director(ctx).await?.get_variables_by_device(id).await?.check()?;
        let mut list = Element::new("variables");
        list.children = c4_core::decode::variables(&r.root).into_iter().map(|v| worded(&v.name, &v.value)).collect();
        more.push(list);
    }
    if control == "tv" {
        let r = crate::director(ctx).await?.get_bindings_by_device(id).await?.check()?;
        let mut list = Element::new("tv_inputs");
        let mut none = Element::new("input");
        none.children = vec![worded("id", "0"), worded("name", "None")];
        list.children = std::iter::once(none).chain(inputs(&r.root)).collect();
        more.push(list);
        // One without a default input says nothing, or -1.
        if !more.iter().any(|e| e.name == "defaultinput" && e.attr("idbinding").and_then(|v| v.trim().parse::<i64>().ok()).is_some_and(|v| v > 0)) {
            more.retain(|e| e.name != "defaultinput");
            let mut none = Element::new("defaultinput");
            none.attrs.push(("idbinding".into(), "0".into()));
            more.push(none);
        }
    }
    if control == "intercom" {
        let items = crate::items(ctx).await?;
        let of = |id: String, name: String| {
            let mut e = Element::new("camera");
            e.children = vec![worded("id", &id), worded("name", &name)];
            e
        };
        let mut list = Element::new("cameras");
        list.children = vec![of("0".into(), "Its own, or none".into())];
        list.children.extend(cameras(&items).map(|n| of(n.id.to_string(), crate::detail::with_room(&items, n))));
        more.push(list);
    }
    if control == "blind" {
        let buttons: Vec<Element> = more.iter().flat_map(|e| e.iter("level")).enumerate().map(|(i, l)| {
            let at = |name: &str| l.attr(name).unwrap_or("");
            let mut e = Element::new("BLIND_BUTTON");
            e.children = vec![worded("BUTTON_ID", &i.to_string()), worded("NAME", at("name")), worded("ON_COLOR", at("activeColor")), worded("OFF_COLOR", at("inactiveColor"))];
            e
        }).collect();
        more.extend(buttons);
    }
    if matches!(control.as_str(), "load_group" | "control4_lux_load_group") {
        let items = crate::items(ctx).await?;
        let state = model::state_of(&item).unwrap_or_default();
        let mut list = Element::new("group_lights");
        list.children = crate::lists::members(&state).into_iter().map(|id| {
            let mut e = Element::new("light");
            e.children = vec![worded("id", &id.to_string()), worded("name", &items.by_id(id).map_or_else(|| format!("{id} (gone)"), |n| crate::detail::with_room(&items, n)))];
            e
        }).collect();
        // 0 is what a group keeps that never had one.
        let mut none = Element::new("light");
        none.children = vec![worded("id", "0"), worded("name", "None")];
        list.children.insert(0, none);
        more.push(list);
    }
    if let Some(values) = item.child("state_values") {
        for (name, tag) in VALUES {
            if let Some(v) = values.iter("value").find(|v| v.attr("name") == Some(name)) {
                let mut e = Element::new(*tag);
                e.text = v.text.clone();
                more.push(e);
            }
        }
    }
    Ok(beside(item, more))
}
/// An item with more standing beside its stored state: what it answered, and what its driver file
/// says it can do.
pub(crate) fn beside(mut item: Element, mut more: Vec<Element>) -> Element {
    more.extend(item.find("devicedata/capabilities").cloned());
    if !more.is_empty() {
        let mut root = model::state_of(&item).unwrap_or_else(|| Element::new("all"));
        root.children.extend(more);
        let mut state = Element::new("state");
        state.children.push(root);
        item.children.retain(|c| c.name != "state");
        item.children.push(state);
    }
    item
}

/// The cameras an intercom can show: the camera part of a driver.
fn cameras(items: &Items) -> impl Iterator<Item = &ItemNode> {
    items.all().into_iter().filter(|n| n.item_type == t::PROXY && n.driver_file.as_deref() == Some("camera.c4i") && items.by_id(n.parent).is_some_and(|p| p.item_type == t::DRIVER))
}

fn worded(tag: &str, text: &str) -> Element {
    let mut e = Element::new(tag);
    e.text = text.to_string();
    e
}

/// The video inputs of a device, as choices.
fn inputs(bindings: &Element) -> Vec<Element> {
    let mut all: Vec<_> = c4_core::decode::bindings(bindings).into_iter().filter(|b| b.binding_type == 5 && !b.provider).collect();
    all.sort_by_key(|b| b.binding_id);
    all.into_iter()
        .map(|b| {
            let mut e = Element::new("input");
            e.children = vec![worded("id", &b.binding_id.to_string()), worded("name", &b.name)];
            e
        })
        .collect()
}

/// What stands beside the stored values and is only found by its full name, because some of it is
/// called like a setting: what the driver file says, and what a light says it can do.
pub const ABOUT: &[&str] = &["capabilities", "can"];

/// A tag, or `PARENT/TAG`, anywhere in a stored state.
pub fn locate<'e>(state: &'e Element, tag: &str) -> Option<&'e Element> {
    match tag.split_once('/') {
        // `TAG#2/..`: in the second of them.
        Some((above, below)) => {
            let (above, nth) = above.split_once('#').map_or((above, 1), |(a, n)| (a, n.parse().unwrap_or(1)));
            state.descendants().filter(|e| e.name == above).filter_map(|e| e.child(below)).nth(nth - 1)
        }
        None if state.name == tag => Some(state),
        None => state.children.iter().filter(|c| !ABOUT.contains(&c.name.as_str())).flat_map(|c| c.descendants()).find(|e| e.name == tag),
    }
}
impl Page {
    fn of(&self, state: &Element) -> bool {
        self.has.split(' ').all(|w| match w.strip_prefix('!') {
            Some(t) => locate(state, t).is_none(),
            None => w.split('|').any(|t| locate(state, t).is_some()),
        })
    }
}
/// What the controller says a button of this device can do: `LED_BEHAVIORS` or `BUTTON_BEHAVIORS`.
/// OS 3 leaves the list of a Lux keypad empty and takes the usual numbers.
fn behaviours(state: &Element, list: &str) -> Option<Vec<(i64, String)>> {
    let one = |e: &Element| Some((e.child_text("BUTTON_ID")?.trim().parse().ok()?, e.child_text("NAME").unwrap_or("").trim().to_string()));
    locate(state, list).map(|l| l.children.iter().filter_map(one).collect::<Vec<_>>()).filter(|l| !l.is_empty())
}
/// The text under a tag, or an attribute of it: `TAG@attribute`.
fn stored(state: &Element, tag: &str) -> Option<String> {
    match tag.split_once('@') {
        Some((tag, name)) => locate(state, tag)?.attr(name).map(|v| v.trim().to_string()),
        None if tag == "ENGRAVING" => locate(state, tag).map(engrave::raw),
        None => locate(state, tag).map(|e| e.text.trim().to_string()),
    }
}

/// The presets of a light, `Level` or `Color`, from its item (`state_values`).
pub fn presets(item: &Element, what: &str) -> Vec<Value> {
    let want = format!("c4type::Light {what}::preset::Light {what}presets");
    let Some(text) = item.child("state_values").and_then(|s| s.iter("value").find(|v| v.attr("name") == Some(want.as_str()))) else {
        return Vec::new();
    };
    let map: Map<String, Value> = serde_json::from_str(&text.text).unwrap_or_default();
    let mut out: Vec<Value> = map
        .iter()
        .map(|(name, p)| {
            let mut row = json!({
                "id": p["id"], "name": name,
                "active": p["activeColor"], "inactive": p["inactiveColor"], "binding": p["bindingID"],
                // On, Off and Previous On (On Color, Dim Color for colours) belong to the light.
                "own": p["id"].as_i64().is_some_and(|i| i >= 1000),
            });
            if what == "Level" {
                row["level"] = json!(p["level"].as_f64().unwrap_or(0.0).round() as i64);
            } else {
                row["x"] = p["colorX"].clone();
                row["y"] = p["colorY"].clone();
            }
            row
        })
        .collect();
    out.sort_by_key(|p| p["id"].as_i64().unwrap_or(0));
    out
}

/// "Previous On", in words that say what it is.
fn before(name: &str, what: &str) -> String {
    format!("{name} (the last {})", what.to_lowercase())
}

fn options(field: &Field, item: &Element, state: &Element) -> Option<Vec<(String, String)>> {
    let mut list: Vec<(String, String)> = match field.kind {
        Pick(all) => all.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect(),
        From(tag) => stored(state, tag)?.split(',').map(|s| (s.trim().to_string(), s.trim().to_string())).collect(),
        Numbered(tag, first) => stored(state, tag)?.split(',').enumerate().map(|(i, s)| ((i as i64 + first).to_string(), s.trim().to_string())).collect(),
        Said(all) => all.iter().map(|(v, _, l)| (v.to_string(), l.to_string())).collect(),
        Warmth | Degrees(..) => degrees(field.kind, state, &stored(state, field.tag)?),
        Listed(tag) => locate(state, tag)?.children.iter().map(|e| (e.child_text("id").unwrap_or("").to_string(), e.child_text("name").unwrap_or("").to_string())).collect(),
        Preset(what) => presets(item, what)
            .iter()
            .map(|p| {
                let name = p["name"].as_str().unwrap_or("");
                let label = match p["level"].as_i64() {
                    _ if p["id"] == 10 => before(name, what),
                    Some(l) => format!("{name} ({l}%)"),
                    None => name.to_string(),
                };
                (p["id"].to_string(), label)
            })
            .collect(),
        _ => return None,
    };
    // The up and down button works a load only where there is one.
    if let Some(led) = behaviours(state, "LED_BEHAVIORS").filter(|_| field.tag == "UP_DOWN_BEHAVIOR") {
        // By name: a wired keypad numbers its list differently (1 is "Follow Connection" there).
        let has = |names: &[&str]| led.iter().any(|l| names.iter().any(|n| l.1.eq_ignore_ascii_case(n)));
        list.retain(|(v, _)| match v.as_str() { "2" => has(&["Follow Load", "Follow Load 1"]), "4" => has(&["Follow Load 2"]), _ => true });
    }
    // A light gets its "Previous On" preset only once it has been on, but can be told to use it if
    // its driver knows it.
    let previous = stored(state, "can/brightness_on_mode_previous").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    if previous && matches!(field.kind, Preset("Level")) && !list.iter().any(|(v, _)| v == "10") {
        list.push(("10".into(), before("Previous On", "Level")));
    }
    // What a light found out by itself stands there as long as it is so, but nobody can choose it.
    let now = stored(state, field.tag).unwrap_or_default();
    // A light that comes on at nothing stays dark.
    if matches!(field.kind, Preset("Level")) {
        list.retain(|(v, l)| *v == now || !l.ends_with(" (0%)"));
    }
    // Lux keypads have two sizes of their own, and only those.
    if field.tag == "TEXT_SIZE" {
        let lux = stored(state, "capabilities/gen4_luxury").is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let own: Vec<&str> = TEXT_SIZE[4..].iter().map(|(v, _)| *v).collect();
        list.retain(|(v, _)| *v == now || own.contains(&v.as_str()) == lux);
    }
    list.retain(|(v, l)| *v == now || !(l.ends_with("(detected)") || l.ends_with("(set by the firmware)")));
    // What is stored now is always in the list, also when nobody knows its name.
    if let Some(now) = stored(state, field.tag).filter(|n| !n.is_empty() && !list.iter().any(|(v, _)| v == n)) {
        list.insert(0, (now.clone(), format!("Other ({now})")));
    }
    Some(list)
}

/// The degrees to choose from, on the scale of the device, each with the tenths of a kelvin the
/// controller keeps. The one that is set now keeps exactly the number it has.
fn degrees(kind: Kind, state: &Element, now: &str) -> Vec<(String, String)> {
    let celsius = stored(state, "scale").is_some_and(|s| s.to_ascii_uppercase().starts_with('C'));
    let (unit, tenth) = if celsius { ("°C", 1.0) } else { ("°F", 1.8) };
    // Half degrees on the Celsius scale.
    let step = if celsius { 0.5 } else { 1.0 };
    let zero = if celsius { 2731.5 } else { 2731.5 - 320.0 / 1.8 };
    let (from, to, zero) = match kind {
        Degrees(from, to) => (from as f64 * tenth / 10.0, to as f64 * tenth / 10.0, 0.0),
        // What a thermostat can be set to: 40 to 95 °F.
        _ => if celsius { (4.0, 35.0, zero) } else { (40.0, 95.0, zero) },
    };
    let sign = |d: f64| if zero == 0.0 && d > 0.0 { "+" } else { "" };
    let mut out: Vec<(f64, String)> = Vec::new();
    let mut d = (from / step).round() * step;
    while d <= to + 0.01 {
        out.push(((d * 10.0 / tenth + zero).round(), format!("{}{d} {unit}", sign(d))));
        d += step;
    }
    let near = now.trim().parse::<f64>().ok().and_then(|n| {
        let i = (0..out.len()).min_by(|a, b| (out[*a].0 - n).abs().total_cmp(&(out[*b].0 - n).abs()))?;
        ((out[i].0 - n).abs() * tenth / 10.0 <= step).then_some((i, n))
    });
    if let Some((i, n)) = near {
        out[i].0 = n;
    }
    out.into_iter().map(|(v, l)| (v.to_string(), l)).collect()
}

/// A whole number as the controller writes it: long ones as `8.64e+07`.
pub(crate) fn whole(text: &str) -> Option<i64> {
    text.trim().parse::<f64>().ok().map(|n| n.round() as i64)
}

/// The lowest and the highest value of a number.
fn limits(field: &Field, state: &Element) -> Option<(i64, i64)> {
    let says = |tag: &str| stored(state, tag).as_deref().and_then(whole);
    match field.kind {
        Int(min, max) => Some((min, max)),
        Within(min, max) => Some((says(min).unwrap_or(0), says(max).unwrap_or(crate::detail::LONGEST_RATE))),
        _ => None,
    }
}

fn shown_value(field: &Field, text: &str) -> Value {
    match field.kind {
        Bool | Bit => json!(matches!(text, "True" | "true" | "1")),
        Int(..) | Within(..) => text.parse::<f64>().map(|n| json!(n.round() as i64)).unwrap_or_else(|_| json!(text)),
        Secret => json!(""),
        Plate => json!(engrave::human(text)),
        Color => json!(format!("#{}", text.trim_start_matches('#'))),
        Read(words) => json!(words.iter().find(|w| w.0.eq_ignore_ascii_case(text)).map_or(text, |w| w.1)),
        _ => json!(text),
    }
}

/// Every setting this item stores, as rows for the page. `item` is the element with the state.
pub fn rows(on: On, item: &Element) -> Vec<Value> {
    let Some(state) = model::state_of(item) else { return Vec::new() };
    let mut out = Vec::new();
    let half = state.iter("KEYPAD_BUTTON_INFO").any(|b| b.child_text("SLOTS").is_some_and(|s| s.trim().parse::<f64>().is_ok_and(|s| s < 1.0)));
    for page in PAGES.iter().filter(|p| p.on == on && p.of(&state)) {
        for field in page.fields {
            let Some(text) = stored(&state, field.tag).filter(|_| field.there(&state)) else { continue };
            // What the up and down button does is only asked when there is one.
            if field.tag.starts_with("UP_DOWN") && !half {
                continue;
            }
            // Lights without colour store the colour choices too, but have no colour presets to choose.
            if matches!(field.kind, Preset("Color")) && presets(item, "Color").is_empty() {
                continue;
            }
            let mut row = json!({
                "key": format!("{}.{}", page.key, field.tag),
                "label": field.label, "group": field.group, "unit": field.unit, "help": field.help,
                "value": shown_value(field, &text),
                "kind": match field.kind { Bool | Bit => "bool", Int(..) | Within(..) => "number", Pick(_) | From(_) | Preset(_) | Numbered(..) | Listed(_) | Said(_) | Warmth | Degrees(..) => "choice", Color => "color", Text | Host | Plate | Login(_) => "text", Secret => "password", Read(_) => "read" },
            });
            if field.kept(&state) {
                row["kind"] = json!("read");
                if let Some(on) = row["value"].as_bool() {
                    row["value"] = json!(if on { "Yes" } else { "No" });
                }
                row["help"] = json!("Its driver sets this itself");
                out.push(row);
                continue;
            }
            if let Some((min, max)) = limits(field, &state) {
                row["min"] = json!(min);
                row["max"] = json!(max);
            }
            match field.kind {
                Secret => row["has_value"] = json!(!text.is_empty()),
                _ => {}
            }
            if let Some(o) = options(field, item, &state) {
                row["choices"] = json!(o.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>());
            }
            out.push(row);
        }
    }
    out
}

/// The words of a value as the command wants them.
pub fn wire(field: &Field, value: &Value, options: Option<&[(String, String)]>, limits: Option<(i64, i64)>) -> AreaResult<String> {
    let text = match value {
        Value::String(s) => s.trim().to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => return Err(AreaError::bad_request(format!("\"{}\" needs a value.", field.label))),
    };
    match field.kind {
        Bool | Bit => match text.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(if matches!(field.kind, Bit) { "1" } else { "True" }.into()),
            "false" | "0" => Ok(if matches!(field.kind, Bit) { "0" } else { "False" }.into()),
            _ => Err(AreaError::bad_request(format!("\"{}\" is on or off (true or false).", field.label))),
        },
        Int(..) | Within(..) => match (text.parse::<i64>(), limits.or(if let Int(a, z) = field.kind { Some((a, z)) } else { None }).unwrap_or((0, i64::MAX))) {
            (Ok(n), (min, max)) if (min..=max).contains(&n) => Ok(n.to_string()),
            (_, (min, max)) => Err(AreaError::bad_request(format!("\"{}\" is a whole number from {min} to {max}.", field.label))),
        },
        Color => color(&text),
        Read(_) => Err(AreaError::bad_request(format!("\"{}\" is only shown, it cannot be set.", field.label))),
        Pick(_) | From(_) | Preset(_) | Numbered(..) | Listed(_) | Said(_) | Warmth | Degrees(..) => {
            let all = options.unwrap_or_default();
            // A temperature can also come as the number the controller keeps, or as plain degrees.
            if let (Warmth | Degrees(..), Ok(n)) = (field.kind, text.parse::<f64>()) {
                let kept: Vec<f64> = all.iter().filter_map(|o| o.0.parse().ok()).collect();
                if n.fract() == 0.0 && kept.first().is_some_and(|f| n >= *f) && kept.last().is_some_and(|l| n <= *l) {
                    return Ok(text);
                }
                if let Some(o) = all.iter().find(|o| o.1.split(' ').next().and_then(|d| d.parse::<f64>().ok()) == Some(n)) {
                    return Ok(o.0.clone());
                }
            }
            all.iter().find(|(v, l)| *v == text || l.eq_ignore_ascii_case(word_now(&text))).map(|(v, _)| v.clone()).ok_or_else(|| {
                let names: Vec<&str> = all.iter().map(|(_, l)| l.as_str()).collect();
                AreaError::bad_request(format!("\"{}\" is one of: {}.", field.label, names.join(", ")))
            })
        }
        Plate => engrave::clean(&text, Takes::Lines).map_err(AreaError::bad_request),
        Host if !host(&text) => Err(AreaError::bad_request(format!("\"{text}\" is no address. Type an IP address like 192.0.2.20, or the name of the device on the network."))),
        Text | Host | Secret | Login(_) => Ok(text),
    }
}

/// Whether this can be the address of a device: letters, digits, dots and dashes, and four numbers up to
/// 255 where it is all numbers. Nothing at all takes the address away.
fn host(text: &str) -> bool {
    if text.is_empty() || text.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let words = text.split('.').all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')));
    words && !text.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// `#0000FF` or `0000ff` as the controller writes it.
pub fn color(text: &str) -> AreaResult<String> {
    let v = text.trim().trim_start_matches('#').to_ascii_lowercase();
    if v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(v)
    } else {
        Err(AreaError::bad_request("A color is six hex digits, for example 0000ff."))
    }
}

fn find(key: &str) -> Option<(&'static Page, &'static Field)> {
    let (page, tag) = key.split_once('.')?;
    let page = PAGES.iter().find(|p| p.key == page)?;
    Some((page, page.fields.iter().find(|f| f.tag == tag)?))
}

/// All params of one change: the block it belongs to with this one value replaced.
pub fn params(field: &Field, state: &Element, text: &str) -> Vec<(&'static str, String)> {
    let text = match field.kind {
        Said(all) => all.iter().find(|w| w.0 == text).map_or(text, |w| w.1),
        _ => text,
    };
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for (param, tag) in field.with {
        if *param == field.param {
            out.push((param, text.to_string()));
        } else if let Some(v) = stored(state, tag) {
            out.push((param, v));
        }
    }
    if !out.iter().any(|(p, _)| *p == field.param) {
        out.insert(0, (field.param, text.to_string()));
    }
    out.extend(field.fixed.iter().map(|(p, v)| (*p, v.to_string())));
    out
}

/// The controller keeps some numbers to six digits only.
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if (x - y).abs() <= 1e-6 + x.abs() * 1e-5)
}

/// Read an item until `done` says it shows the change, a few times over about two seconds.
pub(crate) async fn until(ctx: &Ctx, id: i64, mut done: impl FnMut(&Element) -> bool) -> AreaResult<bool> {
    for attempt in 0..6 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(150 + 100 * attempt)).await;
        }
        if done(&full(ctx, id).await?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The item that holds a row's proxy state, and the one that holds its driver state.
pub(crate) async fn sides(ctx: &Ctx, id: i64) -> AreaResult<(i64, i64)> {
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let shown = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    Ok((shown.id, model::resolve(&items, node).device.id))
}

/// The key of a setting for this device when only its name is known: `*.FINISH` is the finish of a
/// keypad, a dimmer or a switch alike, though each keeps it on another page.
async fn own_key(ctx: &Ctx, id: i64, tag: &str) -> AreaResult<String> {
    let (shown, device) = sides(ctx, id).await?;
    for (on, target) in [(On::Shown, shown), (On::Driver, device)] {
        let state = model::state_of(&full(ctx, target).await?);
        let page = state.and_then(|s| PAGES.iter().find(|p| p.on == on && p.of(&s) && p.fields.iter().any(|f| f.tag == tag && f.there(&s) && stored(&s, tag).is_some())));
        if let Some(p) = page {
            return Ok(format!("{}.{tag}", p.key));
        }
    }
    let label = PAGES.iter().flat_map(|p| p.fields).find(|f| f.tag == tag).map_or(tag, |f| f.label);
    Err(AreaError::unsupported(format!("This device has no setting \"{label}\".")))
}

/// `set_setup`: change one setting of a device's own page and read it back.
pub async fn set(ctx: &Ctx, id: i64, key: &str, value: &Value) -> AreaResult {
    let own = match key.strip_prefix("*.") {
        Some(tag) => Some(own_key(ctx, id, tag).await?),
        None => None,
    };
    let key = own.as_deref().unwrap_or(key);
    let (page, field) = find(key).ok_or_else(|| AreaError::bad_request(format!("There is no setting \"{key}\". The item op lists them under setup.")))?;
    let (shown, device) = sides(ctx, id).await?;
    let target = if page.on == On::Shown { shown } else { device };
    let item = full(ctx, target).await?;
    let state = model::state_of(&item).filter(|s| page.of(s) && field.there(s));
    let state = state.ok_or_else(|| AreaError::bad_request(format!("This device has no setting \"{}\".", field.label)))?;
    let before = stored(&state, field.tag).ok_or_else(|| AreaError::unsupported(format!("This device does not store \"{}\", so it cannot be changed here.", field.label)))?;
    if field.kept(&state) {
        return Err(AreaError::unsupported(format!("The driver of this device sets \"{}\" itself.", field.label)));
    }
    if matches!(field.kind, Plate) && !engrave::holds(&before) {
        return Err(AreaError::unsupported(ODD));
    }
    let secret = matches!(field.kind, Secret);
    let text = wire(field, value, options(field, &item, &state).as_deref(), limits(field, &state))?;
    let is = |now: &str| same(now, &text) || (matches!(field.kind, Bool | Bit | Plate) && !now.is_empty() && shown_value(field, now) == shown_value(field, &text));
    if !secret && !matches!(field.kind, Login(_)) && is(&before) {
        return Ok(json!({ "id": id, "key": key, "value": shown_value(field, &text), "unchanged": true }));
    }
    if let Some(button) = key.strip_prefix("remote_buttons.") {
        return Box::pin(remote_buttons::set(ctx, (id, target), key, button, &item, &text)).await;
    }
    if let Login(password) = field.kind {
        return Box::pin(sign_in(ctx, id, key, (target, field), (&before, &stored(&state, password).unwrap_or_default()), &text)).await;
    }
    if key == "intercom.altCameraProxyId" {
        return Box::pin(other_camera(ctx, id, key, target, &before, &text)).await;
    }
    let send = params(field, &state, &text);
    if let Some((_, tag)) = field.with.iter().filter(|_| field.whole).find(|(p, _)| send.iter().any(|(q, v)| q == p && v.is_empty())) {
        let label = page.fields.iter().find(|f| f.tag == *tag).map_or(*tag, |f| f.label);
        return Err(AreaError::bad_request(if *tag == field.tag { format!("\"{label}\" cannot be empty.") } else { format!("Fill in \"{label}\" first. This device takes the two together.") }));
    }
    let send: Vec<(&str, &str)> = send.iter().map(|(p, v)| (*p, v.as_str())).collect();
    // This one decides over the menus of all rooms at once: what was chosen there has to come back.
    let rooms = if field.tag == "HIDE_FROM_NAV" { Box::pin(crate::menus::lit(ctx, device)).await.unwrap_or_default() } else { Vec::new() };
    crate::director(ctx).await?.agent_request(target, field.command, &send).await?.check()?;
    let mut last = before.clone();
    let ok = until(ctx, target, |i| {
        last = model::state_of(i).and_then(|s| stored(&s, field.tag)).unwrap_or_default();
        if secret { last != before } else { is(&last) }
    })
    .await?;
    ctx.invalidate("system:");
    if secret {
        // It reads back scrambled: no change can also mean it was the same password.
        ctx.emit(KEY, "changed", json!({ "what": "setup", "id": id }));
        return Ok(json!({ "id": id, "key": key, "value": "", "confirmed": ok }));
    }
    if !ok && (last.is_empty() || same(&last, &before)) {
        return Err(AreaError::not_confirmed(format!("The controller accepted the change but \"{}\" still reads \"{last}\".", field.label)));
    }
    ctx.emit(KEY, "changed", json!({ "what": "setup", "id": id }));
    // A setting that was never set has nothing that could be written back.
    let had = !before.is_empty() || matches!(field.kind, Text | Host | Plate) && !field.whole;
    // Nor has one that the controller only chooses by itself.
    let had = had && !matches!(field.kind, Said(all) if !all.iter().any(|w| w.0 == before));
    let before = shown_value(field, &before);
    let mut undo = if had && wire(field, &before, options(field, &item, &state).as_deref(), limits(field, &state)).is_ok() {
        back("set_setup", json!({ "id": id, "key": key, "value": before }))
    } else {
        json!([])
    };
    if let Some(steps) = undo.as_array_mut().filter(|s| !s.is_empty()) {
        steps.extend(rooms.iter().flat_map(|r| r.again(before == true)));
    }
    let mut out = json!({ "id": id, "key": key, "value": shown_value(field, if ok { &text } else { &last }), "before": before, "undo": undo });
    if !ok {
        out["note"] = json!(crate::write::another(field.label, &last, &text));
    }
    Ok(out)
}

/// The camera that is shown when an intercom calls: its own (0), or another one of the house. The
/// intercom keeps the name and both numbers of it, as Composer sends them.
async fn other_camera(ctx: &Ctx, id: i64, key: &str, target: i64, before: &str, camera: &str) -> AreaResult {
    let items = crate::items(ctx).await?;
    let found = cameras(&items).find(|n| n.id.to_string() == camera);
    let (name, device) = found.map_or((String::new(), 0), |n| (n.name.clone(), n.parent));
    let d = crate::director(ctx).await?;
    let on = if found.is_some() { "True" } else { "False" };
    for (command, param, value) in [
        ("SET_USE_ALT_CAMERA", "useAltCamera", on),
        ("SET_ALT_CAMERA_NAME", "altCameraName", name.as_str()),
        ("SET_ALT_CAMERA_DEVID", "altCameraDevId", device.to_string().as_str()),
        ("SET_ALT_CAMERA_PROXYID", "altCameraProxyId", camera),
    ] {
        d.agent_request(target, command, &[(param, value)]).await?.check()?;
    }
    let done = |s: &Element| stored(s, "altCameraProxyId").as_deref() == Some(camera) && stored(s, "useAltCamera").is_some_and(|v| v.eq_ignore_ascii_case(on)) && stored(s, "altCameraDevId") == Some(device.to_string());
    if !until(ctx, target, |i| model::state_of(i).is_some_and(|s| done(&s))).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the intercom still names another camera."));
    }
    ctx.invalidate("system:");
    ctx.emit(KEY, "changed", json!({ "what": "setup", "id": id }));
    Ok(json!({ "id": id, "key": key, "value": camera, "before": before, "undo": back("set_setup", json!({ "id": id, "key": key, "value": before })) }))
}

/// A user name and password, `name:password`. A device takes them only together; the name alone
/// keeps the password it has, and nothing at all takes both away.
async fn sign_in(ctx: &Ctx, id: i64, key: &str, (target, field): (i64, &Field), (user, password): (&str, &str), text: &str) -> AreaResult {
    let Login(tag) = field.kind else { return Err(AreaError::internal("not a sign-in")) };
    let (new_user, new_password) = text.split_once(':').unwrap_or((text, if text.is_empty() { "" } else { password }));
    if !text.is_empty() && (new_user.is_empty() || new_password.is_empty()) {
        return Err(AreaError::bad_request("Type the user name and the password together, like viewer:secret. The device takes none without the other."));
    }
    if (new_user, new_password) == (user, password) {
        return Ok(json!({ "id": id, "key": key, "value": user, "unchanged": true }));
    }
    let d = crate::director(ctx).await?;
    let sent = if text.is_empty() { d.agent_request(target, "NO_BASIC_AUTH", &[]).await } else { d.agent_request(target, field.command, &[("Username", new_user), ("Password", new_password)]).await };
    sent?.check()?;
    let is = |s: &Element, tag: &str, want: &str| stored(s, tag).unwrap_or_default() == want;
    if !until(ctx, target, |i| model::state_of(i).is_some_and(|s| is(&s, field.tag, new_user) && is(&s, tag, new_password))).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the sign-in still reads as before."));
    }
    ctx.invalidate("system:");
    ctx.emit(KEY, "changed", json!({ "what": "setup", "id": id }));
    // The old password is not kept anywhere, so only a change of the name can be taken back.
    let undo = if new_password == password && !user.is_empty() { back("set_setup", json!({ "id": id, "key": key, "value": user })) } else { json!([]) };
    Ok(json!({ "id": id, "key": key, "value": new_user, "before": user, "undo": undo }))
}

/// A button or a preset is another one now: every area that shows them asks again.
fn told(ctx: &Ctx, what: &str, id: i64) {
    crate::write::others_look_again(ctx, true);
    ctx.emit(KEY, "changed", json!({ "what": what, "id": id }));
}

// ---------------------------------------------------------------------------- light presets

/// What belongs to one device only: a copy never takes it over.
const OWN: &[&str] = &["camera.address", "camera.username", "camera.password", "ipcamera.hostname", "ipcamera.url", "ipcamera.basic_auth_username", "load.LOAD_NUMBER"];

/// How `carry` goes about it.
#[derive(Clone, Copy)]
pub(crate) struct Take {
    /// Only say what it would set.
    pub look: bool,
    /// The buttons of a keypad too: made where they are missing, with the same numbers.
    pub buttons: bool,
    /// It is the same device made again, not another one: its address and its login (`OWN`) too.
    pub own: bool,
}
/// What `carry` did, in words, and the way back: blocks of calls, the last one is run first.
#[derive(Default)]
pub(crate) struct Taken {
    pub set: Vec<String>,
    pub left: Vec<String>,
    pub undo: Vec<Vec<Value>>,
}
impl Taken {
    pub(crate) fn note(&mut self, what: &str, r: AreaResult) {
        match r {
            Ok(v) => {
                self.set.push(what.to_string());
                self.undo.extend(v["undo"].as_array().filter(|u| !u.is_empty()).cloned());
            }
            Err(e) => self.left.push(format!("\"{what}\" was not taken over ({})", e.message)),
        }
    }
}

/// The same choice for a button of another keypad: they number their choices in their own way ("push
/// and release" is 2 on most and 3 on Lux), so the word counts. An error is the word that is missing there.
fn same_word(from: &Value, to: &Value, field: &str) -> Result<Value, String> {
    let list = |r: &Value| r[format!("{field}_choices")].as_array().cloned().unwrap_or_default();
    let own = list(from).into_iter().find(|c| c["value"] == from[field]).and_then(|c| c["label"].as_str().map(str::to_string));
    let Some(word) = own.filter(|w| !to[field].is_null() && !w.is_empty() && w != "Not set" && !w.starts_with("Other (")) else { return Ok(Value::Null) };
    list(to).into_iter().find(|c| c["label"] == word.as_str()).map(|c| c["value"].clone()).ok_or(word)
}
/// Lux has text sizes of its own, 4 and 5: large stays large.
fn size_there(want: String, have: &str) -> String {
    match (want.parse::<i64>(), have.parse::<i64>()) {
        (Ok(w), Ok(h)) if (w >= 4) != (h >= 4) => (h / 2 * 2 + w % 2).to_string(),
        _ => want,
    }
}
/// Lux keypads have icons, text sizes and LED numbers of their own.
fn luxury(state: &Element) -> bool {
    stored(state, "capabilities/gen4_luxury").is_some_and(|v| v.eq_ignore_ascii_case("true"))
}
/// The arrows of Up and Down on a Lux keypad are engraved; others come with them.
async fn arrows(ctx: &Ctx, target: i64, b: &Buttons) -> AreaResult<()> {
    let state = model::state_of(&full(ctx, target).await?).unwrap_or_default();
    for r in button_rows(b, &state).iter().filter(|r| r["engraving_takes"] == "icon" && r["engraving"] == "") {
        let icon = if r["button"] == 5 { "<icon>109</icon>" } else { "<icon>110</icon>" };
        crate::director(ctx).await?.agent_request(target, "KEYPAD_BUTTON_INFO", &[("BUTTON_ID", &r["button"].to_string()), ("ENGRAVING", icon)]).await?.check()?;
    }
    Ok(())
}

/// Give a new device what is set on the pages of another one: its buttons, its presets and its
/// settings.
pub(crate) async fn carry(ctx: &Ctx, from: i64, to: i64, how: Take, out: &mut Taken) -> AreaResult<()> {
    let from = was(ctx, from).await?;
    Box::pin(carry_from(ctx, &from, to, how, out)).await
}

/// What `carry` reads of the device it takes from: its row with what stands beside it, and the state
/// of its driver item. A removal keeps it, so that what is made again gets it back.
#[derive(Clone)]
pub(crate) struct Was {
    pub shown: Element,
    pub driver: Element,
}
pub(crate) async fn was(ctx: &Ctx, from: i64) -> AreaResult<Was> {
    let (shown, device) = sides(ctx, from).await?;
    Ok(Was { shown: full(ctx, shown).await?, driver: model::state_of(&full(ctx, device).await?).unwrap_or_default() })
}

/// `carry` from what a device was: it need not be there any more.
pub(crate) async fn carry_from(ctx: &Ctx, from: &Was, to: i64, how: Take, out: &mut Taken) -> AreaResult<()> {
    let (b_shown, b_device) = sides(ctx, to).await?;
    let state = |id| async move { Ok::<_, AreaError>(model::state_of(&full(ctx, id).await?)) };
    let old = &from.shown;
    let (a_part, a_driver) = (model::state_of(old).unwrap_or_default(), from.driver.clone());

    // Only looking: the buttons that would be made, as if they were there.
    let mut would = Vec::new();
    // Buttons that have to be made come first: a keypad has some settings only once it has them.
    for b in BUTTONS.iter().filter(|_| how.buttons) {
        let (a, target) = if b.on == On::Shown { (&a_part, b_shown) } else { (&a_driver, b_device) };
        let want = button_rows(b, a);
        if want.is_empty() {
            continue;
        }
        let there = state(target).await?.unwrap_or_default();
        let (have, luxury_there) = (button_rows(b, &there), luxury(&there));
        let missing = |w: &Value| !have.iter().any(|h| h["button"] == w["button"]);
        // Many keypads have fixed keys, and a light has the buttons its driver says.
        let fixed = want.iter().any(missing) && (b.of != "keypad" || keypad(ctx, to).await.is_err());
        for w in want.iter().filter(|w| missing(w)) {
            let n = w["button"].as_i64().unwrap_or(-1);
            if fixed {
                out.left.push(format!("the new one has no button {} (\"{}\")", n + 1, w["name"].as_str().unwrap_or("")));
                continue;
            }
            let Some(e) = b.tags.iter().flat_map(|t| a.iter(t)).find(|e| e.child_text("BUTTON_ID").is_some_and(|t| t.trim() == n.to_string())) else { continue };
            out.set.push(format!("Button {}", w["name"].as_str().unwrap_or("")));
            if how.look {
                let mut e = e.clone();
                e.children.retain(|c| c.name != "ENGRAVING");
                would.push(e);
                continue;
            }
            out.undo.push(vec![json!({ "op": "remove_button", "args": { "id": to, "button": n, "unused": true } })]);
            let text = |tag: &str| e.child_text(tag).map(str::trim).unwrap_or("").to_string();
            let vals: Vec<(&str, String)> = ["BUTTON_ID", "NAME", "ON_COLOR", "OFF_COLOR", "BUTTON_BEHAVIOR", "LED_BEHAVIOR", "SLOTS"].iter().map(|t| (*t, text(t))).collect();
            let send: Vec<(&str, &str)> = vals.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let d = crate::director(ctx).await?;
            d.agent_request(target, "NEW_KEYPAD_BUTTON", &send).await?.check()?;
            // An engraving that this program only shows goes over as it is. All others are written below.
            if let Some(g) = e.child("ENGRAVING").map(engrave::raw).filter(|g| w["engraving_plain"] == false && luxury(a) == luxury_there && !g.is_empty()) {
                d.agent_request(target, "KEYPAD_BUTTON_INFO", &[("BUTTON_ID", &n.to_string()), ("ENGRAVING", &g)]).await?.check()?;
            }
        }
        if b.of == "keypad" && luxury_there && !how.look {
            arrows(ctx, target, b).await?;
        }
        let look = |s: &Element| button_rows(b, s).iter().map(|r| (r["button"].clone(), r["name"].clone(), r["slots"].clone())).collect::<Vec<_>>();
        if b.of == "keypad" && !fixed && !how.look && !until(ctx, target, |i| model::state_of(i).is_some_and(|s| look(&s) == look(a))).await? {
            out.note("Buttons", Err(AreaError::not_confirmed("the new keypad does not show them all")));
        }
    }

    // Presets of the user's own get other numbers on the new light.
    let mut number = std::collections::HashMap::new();
    let (have, want) = (presets(&get_item(ctx, b_shown).await?, "Level"), presets(old, "Level"));
    for p in &want {
        let (name, level) = (p["name"].as_str().unwrap_or(""), p["level"].as_i64().unwrap_or(0));
        match have.iter().find(|h| h["name"] == p["name"]) {
            None if p["own"] == true && how.look => out.set.push(format!("Preset {name}")),
            None if p["own"] == true => {
                let r = add_preset(ctx, to, name, level).await;
                if let Ok(v) = &r {
                    number.insert(p["id"].to_string(), v["preset"]["id"].to_string());
                }
                out.note(name, r);
            }
            Some(h) if h["level"] != p["level"] && p["name"] != "Off" && p["id"] != 10 => match how.look {
                true => out.set.push(format!("Preset {name}")),
                false => out.note(name, set_preset(ctx, to, h["id"].as_i64().unwrap_or(0), level).await),
            },
            _ => {}
        }
    }
    if presets(old, "Color").iter().any(|p| p["own"] == true) {
        out.note("Color presets", Err(AreaError::unsupported("add them again on the new light")));
    }

    for (page, a) in PAGES.iter().map(|p| (p, if p.on == On::Shown { &a_part } else { &a_driver })).filter(|(p, a)| p.of(a)) {
        let item = full(ctx, if page.on == On::Shown { b_shown } else { b_device }).await?;
        let Some(b) = model::state_of(&item).filter(|s| page.of(s)) else { continue };
        for field in page.fields {
            let key = format!("{}.{}", page.key, field.tag);
            let (Some(want), Some(have)) = (stored(a, field.tag), stored(&b, field.tag)) else { continue };
            let want = if field.tag == "TEXT_SIZE" { size_there(want, &have) } else { want };
            // The certain load of a group goes with its lights (`bulk::copy`).
            let login = matches!(field.kind, Login(password) if how.own && stored(a, password) != stored(&b, password));
            if want.is_empty() || same(&want, &have) && !login || matches!(field.kind, Read(_)) || !field.there(&b) || field.kept(&b) || key == "group.SPECIFIC_LOAD" {
                continue;
            }
            if OWN.contains(&key.as_str()) && !how.own {
                out.note(field.label, Err(AreaError::unsupported("it belongs to the original, enter the new one")));
                continue;
            }
            if how.look {
                // A preset of the user's own is only there once it is made.
                let fits = wire(field, &shown_value(field, &want), options(field, &item, &b).as_deref(), limits(field, &b));
                match fits {
                    Err(e) if !matches!(field.kind, Preset(_)) => out.note(field.label, Err(e)),
                    _ => out.set.push(field.label.to_string()),
                }
                continue;
            }
            let want = number.get(&want).filter(|_| matches!(field.kind, Preset("Level"))).cloned().unwrap_or(want);
            // What is never shown is given back as it was kept; its answer does not hold it.
            let value = match field.kind {
                Secret => json!(want),
                Login(password) => json!(format!("{want}:{}", stored(a, password).unwrap_or_default())),
                _ => shown_value(field, &want),
            };
            out.note(field.label, Box::pin(set(ctx, to, &key, &value)).await);
        }
    }
    let rates = |s: &Element| crate::detail::light_values(Some(s));
    let have = rates(&state(b_shown).await?.unwrap_or_default());
    for w in rates(&a_part) {
        if have.iter().any(|h| h["key"] == w["key"] && h["value"] != w["value"]) {
            let (key, label) = (w["key"].as_str().unwrap_or(""), w["label"].as_str().unwrap_or(""));
            match how.look {
                true => out.set.push(label.to_string()),
                false => out.note(label, crate::write::set_light(ctx, b_shown, key, w["value"].as_i64().unwrap_or(0)).await),
            }
        }
    }
    // What differs on a button comes last: some settings change the LEDs of a rocker.
    for b in BUTTONS.iter().filter(|_| how.buttons) {
        let (a, target) = if b.on == On::Shown { (&a_part, b_shown) } else { (&a_driver, b_device) };
        let want = button_rows(b, a);
        if want.is_empty() {
            continue;
        }
        let mut there = state(target).await?.unwrap_or_default();
        if b.of == "keypad" {
            there.children.append(&mut would);
        }
        let (have, other_icons) = (button_rows(b, &there), luxury(a) != luxury(&there));
        for (w, h) in want.iter().filter_map(|w| Some((w, have.iter().find(|h| h["button"] == w["button"])?))) {
            for f in ["led", "press", "on_color", "off_color", "name", "engraving"] {
                // Locked colors come from the connection, which is made again too.
                if f.ends_with("_color") && (w["colors_locked"] == true || h["colors_locked"] == true) {
                    continue;
                }
                let name = w["name"].as_str().unwrap_or("");
                let value = match f {
                    "led" | "press" => match same_word(w, h, f) {
                        Ok(v) => v,
                        Err(word) => {
                            out.left.push(format!("button \"{name}\": the new one has no \"{word}\""));
                            continue;
                        }
                    },
                    // On Lux the numbers of the icons mean other pictures. What Up and Down get there is right already.
                    "engraving" if other_icons && w[f].as_str().is_some_and(|t| t.contains("[icon ")) => {
                        if w["engraving_takes"] != "icon" {
                            out.left.push(format!("button \"{name}\": its icons have other numbers on the new one"));
                        }
                        continue;
                    }
                    _ => w[f].clone(),
                };
                if value.is_null() || value == h[f] || f == "engraving" && (w["engraving_plain"] == false || h[f].is_null() || value == "" && h["engraving_takes"] == "icon") {
                    continue;
                }
                if how.look {
                    out.set.push(format!("Button {name}"));
                    continue;
                }
                let r = Box::pin(set_button(ctx, to, Some(b.of), w["button"].as_i64().unwrap_or(-1), f, &value)).await;
                // A name that belongs to the driver is the same on both.
                if !matches!(&r, Err(e) if e.code == "unsupported") {
                    out.note(name, r);
                }
            }
        }
    }
    Box::pin(crate::lists::carry(ctx, &a_part, b_shown, how.look, out)).await;
    Ok(())
}

const LEVEL: &[(&str, &str)] = &[("C4TYPE_NAME", "Light Level")];

pub(crate) async fn level_presets(ctx: &Ctx, id: i64) -> AreaResult<(i64, Vec<Value>)> {
    let (shown, _) = sides(ctx, id).await?;
    let list = presets(&get_item(ctx, shown).await?, "Level");
    if list.is_empty() {
        return Err(AreaError::bad_request("This item has no brightness presets. Select a light."));
    }
    Ok((shown, list))
}
fn preset_level(level: i64) -> AreaResult<String> {
    if (0..=100).contains(&level) { Ok(level.to_string()) } else { Err(AreaError::bad_request("A level is a whole number from 0 to 100.")) }
}
async fn preset_send(ctx: &Ctx, light: i64, action: &str, rest: &[(&str, &str)]) -> AreaResult<()> {
    let mut all = vec![("ACTION", action)];
    all.extend(LEVEL);
    all.extend(rest);
    crate::director(ctx).await?.agent_request(light, "C4TYPE_COMMAND", &all).await?.check()?;
    Ok(())
}

/// `add_preset`: a new brightness preset for a light.
pub async fn add_preset(ctx: &Ctx, id: i64, name: &str, level: i64) -> AreaResult {
    let (light, before) = level_presets(ctx, id).await?;
    let name = crate::write::clean_name(name)?;
    if before.iter().any(|p| p["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name))) {
        return Err(AreaError::conflict(format!("This light already has a preset called \"{name}\".")));
    }
    let l = preset_level(level)?;
    preset_send(ctx, light, "PRESET_ADD", &[("PRESET_NAME", &name), ("PRESET_TYPE", "LEVEL"), ("PRESET_LEVEL", &l)]).await?;
    let mut made = Value::Null;
    until(ctx, light, |i| {
        made = presets(i, "Level").into_iter().find(|p| p["name"] == name.as_str()).unwrap_or(Value::Null);
        !made.is_null()
    })
    .await?;
    if made.is_null() {
        return Err(AreaError::not_confirmed("The controller accepted the preset but the light does not have it."));
    }
    told(ctx, "preset", id);
    Ok(json!({
        "id": id, "preset": made["id"], "name": name, "level": made["level"],
        "undo": back("remove_preset", json!({ "id": id, "preset": made["id"], "unused": true })),
    }))
}

/// `set_preset`: the level of a brightness preset. Its name stays: the controller accepts a new
/// one without a word and keeps the old (seen on 3.4.2).
pub async fn set_preset(ctx: &Ctx, id: i64, preset: i64, level: i64) -> AreaResult {
    let (light, before) = level_presets(ctx, id).await?;
    let old = before.iter().find(|p| p["id"] == preset).ok_or_else(|| AreaError::not_found("This light has no such preset."))?;
    let (l, p) = (preset_level(level)?, preset.to_string());
    preset_send(ctx, light, "PRESET_MODIFY", &[("PRESET_ID", &p), ("PRESET_LEVEL", &l)]).await?;
    let ok = until(ctx, light, |i| presets(i, "Level").iter().any(|p| p["id"] == preset && p["level"] == level)).await?;
    if !ok {
        return Err(AreaError::not_confirmed("The controller accepted the change but the preset still reads as before."));
    }
    told(ctx, "preset", id);
    Ok(json!({
        "id": id, "preset": preset, "name": old["name"], "level": level, "before": old,
        "undo": back("set_preset", json!({ "id": id, "preset": preset, "level": old["level"] })),
    }))
}

/// `remove_preset`: take away one of the user's brightness presets. With `unused` only when no
/// button is connected to it (that is how adding one is undone).
pub async fn remove_preset(ctx: &Ctx, id: i64, preset: i64, unused: bool) -> AreaResult {
    let (light, before) = level_presets(ctx, id).await?;
    let old = before.iter().find(|p| p["id"] == preset).ok_or_else(|| AreaError::not_found("This light has no such preset."))?;
    if old["own"] != true {
        return Err(AreaError::bad_request("On, Off and Previous On belong to the light and cannot be removed."));
    }
    let ends = decode::bindings(&crate::director(ctx).await?.get_bindings().await?.check()?.root);
    let joined = ends.iter().any(|b| b.device_id == light && Some(b.binding_id) == old["binding"].as_i64() && !b.bound.is_empty());
    if unused {
        if joined {
            return Err(AreaError::conflict(format!("A button was connected to the preset \"{}\" since. Remove it on the light's Presets page if that is what you want.", old["name"].as_str().unwrap_or(""))));
        }
    }
    preset_send(ctx, light, "PRESET_REMOVE", &[("PRESET_ID", &preset.to_string())]).await?;
    if !until(ctx, light, |i| !presets(i, "Level").iter().any(|p| p["id"] == preset)).await? {
        return Err(AreaError::not_confirmed("The controller accepted the removal but the light still has the preset."));
    }
    told(ctx, "preset", id);
    let mut out = json!({ "id": id, "preset": preset, "removed": old });
    // Its connections went with it, and the new one would have none.
    match old["level"].as_f64().map(|l| l.round() as i64).filter(|l| !joined && (0..=100).contains(l)) {
        Some(level) => out["undo"] = back("add_preset", json!({ "id": id, "name": old["name"], "level": level })),
        None => out["no_undo"] = json!("what was connected to the preset went with it"),
    }
    Ok(out)
}

// ---------------------------------------------------------------------------- buttons

/// What a button's LED shows.
const LED: &[(i64, &str)] = &[(0, "Follow Connection"), (1, "Follow Load"), (2, "Push/Release"), (10, "Programmed"), (11, "Follow Load 2")];
/// What pressing a button does.
const PRESS: &[(i64, &str)] = &[
    (0, "Load On"), (1, "Load Off"), (2, "Load Toggle"), (3, "Keypad Button"), (16, "Load 2 On"), (17, "Load 2 Off"), (18, "Load 2 Toggle"),
];

/// How a device keeps its buttons, and what it is told to change one.
struct Buttons {
    /// `keypad`, `rocker`, `light`, `fan` or `blind`: a wall dimmer can have two of them at once.
    of: &'static str,
    on: On,
    /// The tags of the button blocks.
    tags: &'static [&'static str],
    command: &'static str,
    /// Colours go with another command on keypads.
    color: &'static str,
    /// The fields that can be written.
    fields: &'static [&'static str],
}
const BUTTONS: &[Buttons] = &[
    Buttons { of: "keypad", on: On::Shown, tags: &["KEYPAD_BUTTON_INFO"], command: "KEYPAD_BUTTON_INFO", color: "KEYPAD_BUTTON_COLOR", fields: &["NAME", "LED_BEHAVIOR", "BUTTON_BEHAVIOR", "ON_COLOR", "OFF_COLOR", "ENGRAVING"] },
    Buttons { of: "rocker", on: On::Driver, tags: &["TOP_ROCKER", "BOTTOM_ROCKER"], command: "SET_ROCKER_BUTTON", color: "SET_ROCKER_BUTTON", fields: &["LED_BEHAVIOR", "ON_COLOR", "OFF_COLOR"] },
    Buttons { of: "light", on: On::Shown, tags: &["BUTTON_INFO"], command: "SET_BUTTON_COLOR", color: "SET_BUTTON_COLOR", fields: &["ON_COLOR", "OFF_COLOR"] },
    Buttons { of: "fan", on: On::Shown, tags: &["BUTTON_INFO"], command: "VIRTUAL_BUTTON_COLOR", color: "VIRTUAL_BUTTON_COLOR", fields: &["ON_COLOR", "OFF_COLOR"] },
    Buttons { of: "blind", on: On::Shown, tags: &["BLIND_BUTTON"], command: "SET_BUTTON_COLOR", color: "SET_BUTTON_COLOR", fields: &["ON_COLOR", "OFF_COLOR"] },
];

/// Why an engraving is only shown.
const ODD: &str = "This engraving holds something that this program would lose when it writes it. Change it with the tool it was made with.";

/// The words this program had for some choices before it took over those of Composer. An AI may still send them.
pub(crate) fn word_now(said: &str) -> &str {
    let known = [
        ("Follow the connection", "Follow Connection"), ("Follow the load", "Follow Load"), ("Push and release", "Push/Release"), ("Toggle the load", "Load Toggle"), ("Toggle load 2", "Load 2 Toggle"),
        ("Ordinary buttons", "Regular Button"), ("Dim what was pressed last", "Track Last Button"), ("Work load 1", "Control Load"), ("Work load 2", "Control Load 2"),
        ("It stays that way", "Toggle"), ("It goes back by itself (pulse)", "Pulse"), ("One certain load is on", "Specific load is on"), ("One certain load", "Specific load"),
    ];
    known.iter().find(|k| k.0.eq_ignore_ascii_case(said)).map_or(said, |k| k.1)
}

fn button_rows(b: &Buttons, state: &Element) -> Vec<Value> {
    let mut out = Vec::new();
    // What the driver file says its buttons can do. What it does not mention they cannot: Composer's
    // rule. A device keeps the colours of LEDs that it does not have, and never takes others.
    let says = |n: &str| stored(state, &format!("capabilities/{n}")).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let fan = says("proxy_fan_speed_connections");
    if b.of == "light" && (fan || !says("has_leds")) || b.of == "fan" && !fan {
        return out;
    }
    let can = |field: &str| {
        b.of != "keypad"
            || match field {
                "ON_COLOR" | "OFF_COLOR" => says("has_leds") && says("leds_have_color"),
                "LED_BEHAVIOR" => says("has_leds") && says("led_behavior"),
                "BUTTON_BEHAVIOR" => says("button_behavior"),
                "ENGRAVING" => says("engravable"),
                _ => true,
            }
    };
    for tag in b.tags {
        for e in state.iter(tag).filter(|e| e.child("BUTTON_ID").is_some()) {
            let t = |n: &str| e.child_text(n).map(str::trim).unwrap_or("").to_string();
            // A button can have its colours locked.
            let locked = t("LOCK_COLORS").eq_ignore_ascii_case("true");
            let can_at_all = &can;
            let can = |f: &str| can_at_all(f) && !(locked && f.ends_with("_COLOR"));
            let slots = t("SLOTS").parse::<f64>().map_or(1, |s| s as i64);
            let takes = Takes::of(&t("NAME"), slots, says("gen4_luxury")).filter(|_| b.of == "keypad" && can("ENGRAVING"));
            let rocker = b.of == "keypad" && engrave::ROCKER.contains(&t("NAME").as_str());
            let fields: Vec<&str> = b.fields.iter().copied().filter(|f| can(f) && match *f { "ENGRAVING" => takes.is_some(), "NAME" => !rocker, _ => true }).collect();
            let mut row = json!({ "of": b.of, "button": t("BUTTON_ID").parse::<i64>().unwrap_or(-1), "name": t("NAME"), "slots": slots, "can": fields });
            for (key, tag) in [("on_color", "ON_COLOR"), ("off_color", "OFF_COLOR")] {
                // Locked ones are shown too: they come from what is connected to the button.
                if e.child(tag).is_some() && b.fields.contains(&tag) && can_at_all(tag) {
                    row[key] = json!(format!("#{:0>6}", t(tag)));
                    if locked {
                        row["colors_locked"] = json!(true);
                    }
                }
            }
            for (key, tag, all) in [("led", "LED_BEHAVIOR", LED), ("press", "BUTTON_BEHAVIOR", PRESS)] {
                if let Some(n) = t(tag).parse::<i64>().ok().filter(|_| can(tag)) {
                    row[key] = json!(n);
                    // Only what this keypad can do, when it says so: one without a load has no "Load On".
                    let list = match key {
                        "led" => behaviours(state, "LED_BEHAVIORS"),
                        _ => behaviours(state, "BUTTON_BEHAVIORS").or_else(|| locate(state, "LED_BEHAVIORS").map(|_| vec![(n, String::new())])),
                    };
                    let mut list: Vec<Value> = match &list {
                        // The keypad's own word for the number counts: 1 is "Follow Load" on a dimmer, "Follow Connection" on a wired keypad.
                        Some(c) => c.iter().map(|(v, l)| json!({ "value": v, "label": if l.is_empty() { all.iter().find(|a| a.0 == *v).map_or("", |a| a.1) } else { l } })).collect(),
                        None => all.iter().map(|(v, l)| json!({ "value": v, "label": l })).collect(),
                    };
                    if !list.iter().any(|c| c["value"] == n) {
                        // Composer gives Up and Down a 0 that some keypads do not list.
                        list.insert(0, json!({ "value": n, "label": if n == 0 { "Not set".to_string() } else { format!("Other ({n})") } }));
                    }
                    row[format!("{key}_choices")] = json!(list);
                }
            }
            if let Some(takes) = takes {
                let raw = e.child("ENGRAVING").map(engrave::raw).unwrap_or_default();
                row["engraving"] = json!(engrave::human(&raw));
                row["engraving_plain"] = json!(engrave::holds(&raw));
                row["engraving_takes"] = json!(takes.word());
            }
            // A blank rocker can be ordered along with the engraved buttons.
            if let Some(blank) = e.child_text("ORDER_BLANK_BUTTON").filter(|_| takes.is_some() && t("NAME") == engrave::ROCKER[0]) {
                row["order_blank"] = json!(blank.trim().eq_ignore_ascii_case("true"));
            }
            // A fan stores its buttons and tells them when it is asked: what it says counts.
            out.retain(|r: &Value| b.of != "fan" || r["button"] != row["button"]);
            out.push(row);
        }
    }
    out
}

/// The buttons of a device (a keypad, a rocker used as buttons, a light's button colours), with
/// what can be changed on each.
pub fn buttons(shown: &Element, driver: Option<&Element>) -> Vec<Value> {
    let states = [model::state_of(shown), driver.and_then(model::state_of)];
    let mut out = Vec::new();
    for b in BUTTONS {
        let state = if b.on == On::Shown { &states[0] } else if driver.is_some() { &states[1] } else { &states[0] };
        if let Some(s) = state {
            out.extend(button_rows(b, s));
        }
    }
    out
}

async fn button_side(ctx: &Ctx, id: i64, of: Option<&str>) -> AreaResult<(i64, &'static Buttons, Vec<Value>)> {
    let (shown, device) = sides(ctx, id).await?;
    for b in BUTTONS.iter().filter(|b| of.is_none_or(|o| o == b.of)) {
        let target = if b.on == On::Shown { shown } else { device };
        if let Some(s) = model::state_of(&full(ctx, target).await?) {
            let rows = button_rows(b, &s);
            if !rows.is_empty() {
                return Ok((target, b, rows));
            }
        }
    }
    Err(AreaError::bad_request("This device has no buttons. Select a keypad, a dimmer or a light."))
}

/// `set_button`: change one thing about one button: `name`, `engraving`, `led`, `press`,
/// `on_color` or `off_color`.
pub async fn set_button(ctx: &Ctx, id: i64, of: Option<&str>, button: i64, field: &str, value: &Value) -> AreaResult {
    let (target, b, rows) = button_side(ctx, id, of).await?;
    let old = rows.iter().find(|r| r["button"] == button).ok_or_else(|| AreaError::not_found(format!("There is no button {button} on this device.")))?;
    if field == "engraving" && old["engraving_plain"] == false {
        return Err(AreaError::unsupported(ODD));
    }
    if field == "name" && b.of == "keypad" && half_of_rocker(old) {
        return Err(AreaError::unsupported("The two halves of a rocker keep their names: the engraving order knows them by these."));
    }
    if field == "order_blank" {
        return order_blank(ctx, id, target, b, old, value).await;
    }
    let param = match field {
        "name" => "NAME",
        "led" => "LED_BEHAVIOR",
        "press" => "BUTTON_BEHAVIOR",
        "on_color" => "ON_COLOR",
        "off_color" => "OFF_COLOR",
        "engraving" => "ENGRAVING",
        _ => return Err(AreaError::bad_request("A button has: name, engraving, led, press, on_color, off_color, and a rocker order_blank.")),
    };
    if !old["can"].as_array().is_some_and(|c| c.iter().any(|c| c == param)) || old[field].is_null() {
        return Err(AreaError::unsupported("This device does not let that be changed for its buttons."));
    }
    let (text, want) = match field {
        "led" | "press" => {
            let n = value.as_i64().or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()));
            // The number, or the word as it stands on the screen.
            let list = old[format!("{field}_choices")].as_array().cloned().unwrap_or_default();
            let word = word_now(value.as_str().map(str::trim).unwrap_or(""));
            let n = list.iter().find(|c| n.is_some_and(|n| c["value"] == n) || n.is_none() && c["label"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(word)));
            let n = n.and_then(|c| c["value"].as_i64()).ok_or_else(|| {
                let all: Vec<String> = list.iter().map(|c| format!("{} ({})", c["label"].as_str().unwrap_or(""), c["value"])).collect();
                AreaError::bad_request(format!("That is not one of the choices of this button: {}.", all.join(", ")))
            })?;
            (n.to_string(), json!(n))
        }
        "on_color" | "off_color" => {
            let c = color(value.as_str().unwrap_or(""))?;
            let v = json!(format!("#{c}"));
            (c, v)
        }
        "name" => {
            let n = crate::write::clean_name(value.as_str().unwrap_or(""))?;
            let v = json!(n);
            (n, v)
        }
        _ => {
            let takes = if old["engraving_takes"] == "icon" { Takes::Icon } else if old["slots"].as_i64().is_some_and(|s| s > 1) { Takes::Lines } else { Takes::Line };
            let n = engrave::clean(value.as_str().unwrap_or(""), takes).map_err(AreaError::bad_request)?;
            let v = json!(engrave::human(&n));
            (n, v)
        }
    };
    if old[field] == want {
        return Ok(json!({ "id": id, "of": b.of, "button": button, "field": field, "value": want, "unchanged": true }));
    }
    let number = button.to_string();
    let mut send = vec![("BUTTON_ID", number.as_str())];
    let other;
    let command = if param.ends_with("_COLOR") && matches!(b.of, "keypad" | "fan") {
        // A keypad and a fan take both colours together.
        other = old[if field == "on_color" { "off_color" } else { "on_color" }].as_str().unwrap_or("").trim_start_matches('#').to_string();
        let (on, off) = if field == "on_color" { (text.as_str(), other.as_str()) } else { (other.as_str(), text.as_str()) };
        send.push(("ON_COLOR", on));
        send.push(("OFF_COLOR", off));
        b.color
    } else if b.of == "blind" {
        // A blind knows its buttons by their names, and one colour at a time.
        send = vec![("BUTTON_ID", old["name"].as_str().unwrap_or("")), (if field == "on_color" { "ACTIVE_COLOR" } else { "INACTIVE_COLOR" }, text.as_str())];
        b.command
    } else {
        send.push((param, &text));
        b.command
    };
    crate::director(ctx).await?.agent_request(target, command, &send).await?.check()?;
    let ok = until(ctx, target, |i| {
        model::state_of(i).is_some_and(|s| button_rows(b, &s).iter().any(|r| r["button"] == button && r[field] == want))
    })
    .await?;
    if !ok {
        return Err(AreaError::not_confirmed("The controller accepted the change but the button still reads as before."));
    }
    told(ctx, "button", id);
    let before = &old[field];
    // A rocker with an engraving is not ordered blank as well.
    let blank = if field == "engraving" && old["order_blank"] == true && want != "" { Some(Box::pin(order_blank(ctx, id, target, b, old, &json!(false))).await?) } else { None };
    // A number that the keypad does not offer itself is not taken again.
    let listed = !matches!(field, "led" | "press") || old[format!("{field}_choices")].as_array().is_some_and(|l| l.iter().any(|c| c["value"] == *before && c["label"].as_str().is_some_and(|l| l != "Not set" && !l.starts_with("Other ("))));
    // A button without a name cannot be given "no name" again.
    let undo = if before.is_null() || field == "name" && before == "" || !listed {
        json!([])
    } else {
        back("set_button", json!({ "id": id, "of": b.of, "button": button, "field": field, "value": before }))
    };
    let mut out = json!({ "id": id, "of": b.of, "button": button, "field": field, "value": want, "before": before, "undo": undo });
    if let (Some(steps), Some(blank)) = (out["undo"].as_array_mut(), blank) {
        steps.extend(blank["undo"].as_array().into_iter().flatten().cloned());
    }
    if !listed {
        out["note"] = json!("Saved. What was set before is not one of the choices of this keypad, so this cannot be undone.");
    }
    if field == "engraving" {
        let size = model::state_of(&full(ctx, target).await?).and_then(|s| stored(&s, "TEXT_SIZE")).unwrap_or_default();
        if let Some(why) = engrave::engraving_problem(want.as_str().unwrap_or(""), &size, old["engraving_takes"].as_str().unwrap_or("")) {
            out["note"] = json!(why);
        }
    }
    Ok(out)
}
/// Whether a blank rocker is ordered along with the engraved buttons.
async fn order_blank(ctx: &Ctx, id: i64, target: i64, b: &Buttons, old: &Value, value: &Value) -> AreaResult {
    let on = value.as_bool().ok_or_else(|| AreaError::bad_request("order_blank is true or false."))?;
    let (Some(before), Some(button)) = (old["order_blank"].as_bool(), old["button"].as_i64()) else { return Err(AreaError::unsupported("Only a rocker can be ordered blank.")) };
    if on && old["engraving"] != "" {
        return Err(AreaError::conflict("This rocker has an engraving. Take that off first to order it blank."));
    }
    let mut out = json!({ "id": id, "of": b.of, "button": button, "field": "order_blank", "value": on });
    if before == on {
        out["unchanged"] = json!(true);
        return Ok(out);
    }
    crate::director(ctx).await?.agent_request(target, b.command, &[("BUTTON_ID", &button.to_string()), ("ORDER_BLANK_BUTTON", if on { "True" } else { "False" })]).await?.check()?;
    let ok = until(ctx, target, |i| model::state_of(i).is_some_and(|s| button_rows(b, &s).iter().any(|r| r["button"] == button && r["order_blank"] == on))).await?;
    if !ok {
        return Err(AreaError::not_confirmed("The controller accepted the change but the button still reads as before."));
    }
    told(ctx, "button", id);
    out["before"] = json!(before);
    out["undo"] = back("set_button", json!({ "id": id, "of": b.of, "button": button, "field": "order_blank", "value": before }));
    Ok(out)
}

/// A button's connections are the three numbers from 300 + 3 x its position.
pub(crate) fn ends_of(button: i64) -> std::ops::Range<i64> {
    300 + 3 * button..303 + 3 * button
}
/// How many positions a keypad has. A button takes one to three; the half buttons Up and Down share
/// the last one and are numbered 5 and 6.
const POSITIONS: i64 = 6;
/// The positions a button takes. 0 slots is half a button.
fn takes(button: i64, slots: i64) -> std::ops::Range<i64> {
    button..button + slots.max(1)
}
/// Why these buttons do not fit on a keypad together, or nothing. Each is its position and its slots.
fn fits(all: &[(i64, i64)]) -> Result<(), String> {
    for (i, &(b, s)) in all.iter().enumerate() {
        let half = s == 0 && (b == 5 || b == 6);
        if !(0..=3).contains(&s) || b < 0 || (!half && (s == 0 || b + s > POSITIONS)) {
            return Err(format!("Position {} has no room for a button of that size.", b + 1));
        }
        // Up is 5 and Down is 6, both inside the last position.
        let mine = if half { 5..6 } else { takes(b, s) };
        for &(c, t) in &all[..i] {
            let other = if t == 0 { 5..6 } else { takes(c, t) };
            if (half && t == 0 && b != c) || mine.end <= other.start || other.end <= mine.start {
                continue;
            }
            return Err(format!("Position {} is taken already.", b.max(c) + 1));
        }
    }
    Ok(())
}
fn placed(rows: &[Value]) -> Vec<(i64, i64)> {
    rows.iter().map(|r| (r["button"].as_i64().unwrap_or(-1), r["slots"].as_i64().unwrap_or(1))).collect()
}

/// What a driver says about the buttons of its keypad: whether they can be put together freely, and
/// how many loads it switches. Many keypads have fixed keys, and some makers number them from 1.
pub(crate) fn keypad_kind(dd: Option<&Element>) -> (bool, i64) {
    let cap = |n: &str| dd.and_then(|d| d.find("capabilities")).and_then(|c| c.child_text(n)).map(str::trim).unwrap_or("").to_string();
    let yes = |n: &str| cap(n).eq_ignore_ascii_case("true");
    (yes("fully_customizable") && !yes("fixed_button_set"), cap("number_of_loads").parse().unwrap_or(0))
}

/// The keypad behind an item, its buttons (there may be none yet) and how many loads it switches.
async fn keypad(ctx: &Ctx, id: i64) -> AreaResult<(i64, &'static Buttons, Vec<Value>, i64)> {
    let no = || AreaError::unsupported("Buttons can only be added to, moved on or removed from a keypad.");
    let items = crate::items(ctx).await?;
    let node = items.by_id(id).ok_or_else(|| not_found(id))?;
    let shown = if node.item_type == t::DRIVER { model::shown(node) } else { node };
    let defs = model::Defs::new(&items);
    if !model::proxy_kind(&items, &defs, shown).starts_with("keypad") {
        return Err(no());
    }
    let device = model::resolve(&items, node).device;
    let full = get_item(ctx, device.id).await?;
    let live = full.child("devicedata").filter(|d| d.child("config").is_some());
    let (free, loads) = keypad_kind(live.or_else(|| defs.of(device)));
    if !free {
        return Err(AreaError::unsupported("The buttons of this keypad are fixed."));
    }
    let b = BUTTONS.iter().find(|b| b.of == "keypad").ok_or_else(no)?;
    let rows = model::state_of(&self::full(ctx, shown.id).await?).map(|s| button_rows(b, &s)).unwrap_or_default();
    Ok((shown.id, b, rows, loads))
}
/// A button of a keypad: its number, how many positions it takes, and its name.
pub(crate) struct Key {
    pub button: i64,
    pub slots: i64,
    pub name: String,
}
/// The buttons of a keypad, new kinds only, and whether they can be put together freely.
pub(crate) async fn keys(ctx: &Ctx, id: i64) -> AreaResult<(bool, Vec<Key>)> {
    let name = |r: &Value| Key { button: r["button"].as_i64().unwrap_or(-1), slots: r["slots"].as_i64().unwrap_or(1), name: r["name"].as_str().unwrap_or("").to_string() };
    if let Ok((_, _, rows, _)) = keypad(ctx, id).await {
        return Ok((true, rows.iter().map(name).collect()));
    }
    let state = model::state_of(&full(ctx, sides(ctx, id).await?.0).await?).unwrap_or_default();
    Ok((false, BUTTONS.iter().filter(|b| b.of == "keypad").flat_map(|b| button_rows(b, &state)).map(|r| name(&r)).collect()))
}
async fn buttons_are(ctx: &Ctx, keypad: i64, b: &Buttons, done: impl Fn(&[Value]) -> bool) -> AreaResult<bool> {
    until(ctx, keypad, |i| done(&model::state_of(i).map(|s| button_rows(b, &s)).unwrap_or_default())).await
}

/// `add_button`: new buttons on a keypad: one of 1 to 3 positions high, the half buttons Up and Down,
/// or a rocker (two of three). Without a position it goes to the first place where it fits. They
/// start with the colours and the behaviour that Composer gives them.
pub async fn add_button(ctx: &Ctx, id: i64, kind: &str, button: Option<i64>, name: Option<&str>, slots: i64) -> AreaResult {
    let (target, b, rows, loads) = keypad(ctx, id).await?;
    let there = placed(&rows);
    let new: Vec<(i64, i64, String)> = match kind {
        "button" => {
            let fit = |at: i64| {
                let mut all = there.clone();
                all.push((at, slots));
                fits(&all)
            };
            if slots < 1 {
                return Err(AreaError::bad_request("A button is 1, 2 or 3 positions high."));
            }
            let at = match button {
                Some(at) => at,
                None => (0..POSITIONS).find(|p| fit(*p).is_ok()).ok_or_else(|| AreaError::conflict("There is no room left for a button of that size."))?,
            };
            fit(at).map_err(AreaError::conflict)?;
            let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => crate::write::clean_name(n)?,
                None => format!("Button {}", at + 1),
            };
            vec![(at, slots, name)]
        }
        // Every position that is free gets a button of its own: six on an empty keypad.
        "full" => (0..POSITIONS).filter(|at| { let mut all = there.clone(); all.push((*at, 1)); fits(&all).is_ok() }).map(|at| (at, 1, format!("Button {}", at + 1))).collect(),
        "up_down" => vec![(5, 0, "Up".into()), (6, 0, "Down".into())],
        "rocker" => vec![(0, 3, "Rocker Top Button".into()), (3, 3, "Rocker Bottom Button".into())],
        _ => return Err(AreaError::bad_request("What to add is one of: button, full, up_down, rocker.")),
    };
    if new.is_empty() {
        return Err(AreaError::conflict("All six positions are taken."));
    }
    let mut all = there;
    all.extend(new.iter().map(|n| (n.0, n.1)));
    fits(&all).map_err(|e| match kind {
        "up_down" => AreaError::conflict("The last position has to be free for Up and Down."),
        "rocker" => AreaError::conflict("A rocker takes the whole keypad: remove the buttons first."),
        _ => AreaError::conflict(e),
    })?;
    // They start with the colours that the project gives to scene buttons.
    let items = crate::items(ctx).await?;
    let own = |k: &str, else_: &str| crate::engrave::color(&items, k).map_or(else_.to_string(), |c| c.trim_start_matches('#').to_string());
    let (lit, dark) = (own("top_on", "0000ff"), own("top_off", "000000"));
    for (at, slots, name) in &new {
        let (press, led) = match (*slots, loads) {
            (0, _) => ("3", "0"),
            // The two halves of a rocker on a dimmer switch its load on and off.
            (3, 1..) if kind == "rocker" => (if *at == 0 { "0" } else { "1" }, "1"),
            (_, 1..) => ("2", "1"),
            _ => ("3", "2"),
        };
        let (number, slots) = (at.to_string(), slots.to_string());
        let (on, off) = if slots == "0" { ("000000", "000000") } else { (lit.as_str(), dark.as_str()) };
        let send = [
            ("BUTTON_ID", number.as_str()), ("NAME", name), ("ON_COLOR", on), ("OFF_COLOR", off),
            ("BUTTON_BEHAVIOR", press), ("LED_BEHAVIOR", led), ("SLOTS", &slots),
        ];
        crate::director(ctx).await?.agent_request(target, "NEW_KEYPAD_BUTTON", &send).await?.check()?;
    }
    if kind == "up_down" {
        arrows(ctx, target, b).await?;
    }
    if !buttons_are(ctx, target, b, |r| new.iter().all(|n| r.iter().any(|r| r["button"] == n.0 && r["name"] == n.2.as_str() && !(r["engraving_takes"] == "icon" && r["engraving"] == "")))).await? {
        return Err(AreaError::not_confirmed("The controller accepted the button but the keypad does not have it."));
    }
    told(ctx, "button", id);
    let undo: Vec<Value> = new.iter().rev().map(|n| json!({ "op": "remove_button", "args": { "id": id, "button": n.0, "unused": true } })).collect();
    Ok(json!({ "id": id, "button": new[0].0, "name": new[0].2, "added": new.iter().map(|n| json!({ "button": n.0, "slots": n.1, "name": n.2 })).collect::<Vec<_>>(), "undo": undo }))
}

/// `arrange_buttons`: give the buttons of a keypad another position or size. Their settings,
/// connections and programming go along. Buttons not named stay where they are.
pub async fn arrange_buttons(ctx: &Ctx, id: i64, moves: &[Value]) -> AreaResult {
    let (target, b, rows, _) = keypad(ctx, id).await?;
    if rows.iter().any(half_of_rocker) {
        return Err(AreaError::unsupported("A rocker takes the whole keypad. Remove it to place buttons there."));
    }
    let mut plan: Vec<(i64, i64, i64)> = placed(&rows).into_iter().map(|(b, s)| (b, b, s)).collect();
    for m in moves {
        let button = m["button"].as_i64().ok_or_else(|| AreaError::bad_request("Each entry needs a button: { button, to?, slots? }."))?;
        let p = plan.iter_mut().find(|p| p.0 == button).ok_or_else(|| AreaError::not_found(format!("There is no button {button} on this keypad.")))?;
        p.1 = m["to"].as_i64().unwrap_or(p.1);
        p.2 = m["slots"].as_i64().unwrap_or(p.2);
    }
    if plan.iter().zip(placed(&rows)).any(|(p, was)| (was.1 == 0) != (p.2 == 0) || (was.1 == 0 && p.0 != p.1)) {
        return Err(AreaError::unsupported("Up and Down stay in the last position. Remove them to use it for something else."));
    }
    fits(&plan.iter().map(|p| (p.1, p.2)).collect::<Vec<_>>()).map_err(AreaError::conflict)?;
    let name = |b: i64| rows.iter().find(|r| r["button"] == b).and_then(|r| r["name"].as_str()).unwrap_or("").to_string();
    if plan.iter().zip(placed(&rows)).all(|(p, was)| (p.1, p.2) == was) {
        return Ok(json!({ "id": id, "unchanged": true }));
    }
    // Composer names every button that stays, in one call.
    let send: Vec<(String, String)> = plan
        .iter()
        .flat_map(|p| [(format!("NEW_INDEX_{}", p.0), p.1.to_string()), (format!("SLOTS_{}", p.0), if p.2 == 0 { "0.5".into() } else { p.2.to_string() }), (format!("NAME_{}", p.0), name(p.0))])
        .collect();
    let send: Vec<(&str, &str)> = send.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    crate::director(ctx).await?.agent_request(target, "REMAP_BUTTONS", &send).await?.check()?;
    let ok = buttons_are(ctx, target, b, |r| r.len() == plan.len() && plan.iter().all(|p| r.iter().any(|r| r["button"] == p.1 && r["slots"] == p.2 && r["name"] == name(p.0).as_str()))).await?;
    if !ok {
        return Err(AreaError::not_confirmed("The controller accepted the new layout but the buttons are not where they should be. Read the keypad again."));
    }
    ctx.invalidate("system:");
    told(ctx, "button", id);
    let was = placed(&rows);
    let undo: Vec<Value> = plan.iter().zip(&was).filter(|(p, w)| (p.1, p.2) != **w).map(|(p, w)| json!({ "button": p.1, "to": w.0, "slots": w.1 })).collect();
    Ok(json!({ "id": id, "buttons": plan.iter().map(|p| json!({ "button": p.0, "to": p.1, "slots": p.2 })).collect::<Vec<_>>(), "undo": back("arrange_buttons", json!({ "id": id, "buttons": undo })) }))
}

/// `engrave_names`: what is engraved on every button becomes its name. An engraving with icons stays.
pub async fn engrave_names(ctx: &Ctx, id: i64) -> AreaResult {
    let (_, b, rows, _) = keypad(ctx, id).await?;
    let (mut done, mut kept, mut undo) = (Vec::new(), Vec::new(), Vec::new());
    for r in rows.iter().filter(|r| !r["engraving"].is_null() && r["name"].as_str().is_some_and(|n| !n.is_empty()) && r["engraving"] != r["name"]) {
        let name = r["name"].as_str().unwrap_or("");
        let cannot = r["engraving_plain"] == false || r["engraving_takes"] == "icon" || half_of_rocker(r) || engrave::clean(name, Takes::Line).is_err();
        if cannot {
            kept.push(name);
            continue;
        }
        let v = Box::pin(set_button(ctx, id, Some(b.of), r["button"].as_i64().unwrap_or(-1), "engraving", &r["name"])).await?;
        done.push(name);
        undo.extend(v["undo"].as_array().cloned().unwrap_or_default());
    }
    undo.reverse();
    Ok(json!({ "id": id, "engraved": done, "kept": kept, "unchanged": done.is_empty(), "undo": undo }))
}

fn half_of_rocker(row: &Value) -> bool {
    engrave::ROCKER.iter().any(|n| row["name"] == *n)
}

/// Take buttons off a keypad. One that another program made without all its values stays there
/// however often it is removed (3.4.2); it goes once it has been made again with all of them.
async fn take_off(ctx: &Ctx, target: i64, b: &Buttons, go: &[&Value]) -> AreaResult<bool> {
    let going = |r: &Value| go.iter().any(|g| g["button"] == r["button"]);
    let delete = |n: String| async move { crate::director(ctx).await?.agent_request(target, "DELETE_KEYPAD_BUTTON", &[("BUTTON_ID", &n)]).await?.check().map_err(AreaError::from).map(|_| ()) };
    for r in go {
        delete(r["button"].to_string()).await?;
    }
    if buttons_are(ctx, target, b, |r| !r.iter().any(going)).await? {
        return Ok(true);
    }
    let there = model::state_of(&full(ctx, target).await?).map(|s| button_rows(b, &s)).unwrap_or_default();
    // Removing one right after the controller refused to make it takes the Director down (3.4.2),
    // and it refuses one that does not fit.
    if fits(&placed(&there)).is_err() {
        return Ok(false);
    }
    for r in there.iter().filter(|r| going(r)) {
        let num = |k: &str, or: i64| r[k].as_i64().unwrap_or(or).to_string();
        let (n, press, led, slots) = (r["button"].to_string(), num("press", 3), num("led", 0), num("slots", 1));
        let send = [
            ("BUTTON_ID", n.as_str()), ("NAME", r["name"].as_str().filter(|n| !n.is_empty()).unwrap_or("Button")), ("ON_COLOR", "000000"), ("OFF_COLOR", "000000"),
            ("BUTTON_BEHAVIOR", &press), ("LED_BEHAVIOR", &led), ("SLOTS", &slots),
        ];
        crate::director(ctx).await?.agent_request(target, "NEW_KEYPAD_BUTTON", &send).await?.check()?;
        delete(n).await?;
    }
    buttons_are(ctx, target, b, |r| !r.iter().any(going)).await
}

/// `remove_button`: take a button off a keypad, or all of them (`button` left out with `all`). The
/// connections and programming go with it. Up and Down go together. With `unused` only when nothing
/// is connected to it (that is how adding one is undone).
pub async fn remove_button(ctx: &Ctx, id: i64, button: Option<i64>, all: bool, unused: bool) -> AreaResult {
    let (target, b, rows, _) = keypad(ctx, id).await?;
    let Some(button) = button else {
        if !all {
            return Err(AreaError::bad_request("Say which button, or all: true for every button of this keypad."));
        }
        let go: Vec<&Value> = rows.iter().collect();
        if go.is_empty() {
            return Ok(json!({ "id": id, "removed": rows, "unchanged": true }));
        }
        let kept = Box::pin(buttons::keep(ctx, id, target, &go)).await?;
        if !take_off(ctx, target, b, &go).await? {
            return Err(AreaError::not_confirmed("The controller accepted the removal but there are still buttons on the keypad."));
        }
        told(ctx, "button", id);
        return Ok(json!({ "id": id, "removed": rows, "undo": Box::pin(buttons::way_back(ctx, id, kept)).await }));
    };
    let old = rows.iter().find(|r| r["button"] == button);
    let Some(old) = old else {
        return if unused { Ok(json!({ "id": id, "button": button, "unchanged": true })) } else { Err(AreaError::not_found(format!("There is no button {button} on this keypad."))) };
    };
    if unused {
        let ends = decode::bindings(&crate::director(ctx).await?.get_bindings().await?.check()?.root);
        if ends.iter().any(|x| x.device_id == target && ends_of(button).contains(&x.binding_id) && !x.bound.is_empty()) {
            return Err(AreaError::conflict(format!("Something was connected to the button \"{}\" since. Remove it on the keypad's Buttons page if that is what you want.", old["name"].as_str().unwrap_or(""))));
        }
    }
    // Up and Down go together, and so do the halves of a rocker.
    let (half, rocker) = (old["slots"] == 0, half_of_rocker(old));
    let go: Vec<&Value> = rows.iter().filter(|r| r["button"] == button || (half && r["slots"] == 0) || (rocker && half_of_rocker(r))).collect();
    let kept = Box::pin(buttons::keep(ctx, id, target, &go)).await?;
    if !take_off(ctx, target, b, &go).await? {
        return Err(AreaError::not_confirmed("The controller accepted the removal but the button is still there."));
    }
    told(ctx, "button", id);
    Ok(json!({ "id": id, "button": button, "removed": old, "undo": Box::pin(buttons::way_back(ctx, id, kept)).await }))
}
