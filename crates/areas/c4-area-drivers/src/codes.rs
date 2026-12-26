//! Infrared and serial drivers: one `driver.xml` with the codes of a device, its inputs and
//! outputs, and its macros. No Lua is in it. This reads one as a form and writes the form back.
//!
//! Only what was changed is written. Every other part of the file keeps its own text, also what
//! this program does not know. What a device can do (the "capabilities") follows from the codes
//! and macros that are filled in, so nobody has to tick it.

use crate::{driverfile, library, workshop};
use c4_ctx::c4_core::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

// ---------------------------------------------------------------------------- what there is

/// One kind of device a driver can be made for.
pub struct Type { pub name: &'static str, pub proxy: &'static str, class: &'static str, icon: &'static str, pub likes: Likes }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Likes { /** Shows a picture: rooms choose it by its inputs. */ Screen, /** Plays: it has an output to other devices. */ Video, Sound, /** Switches inputs to outputs. */ Switch }
/// Composer's own names, in its own order.
pub const TYPES: &[Type] = &[
    Type { name: "ASwitch", proxy: "aswitch", class: "AVSWITCH", icon: "receiver", likes: Likes::Switch },
    Type { name: "AVSwitch", proxy: "avswitch", class: "AVSWITCH", icon: "receiver", likes: Likes::Switch },
    Type { name: "Cable Box", proxy: "cable", class: "SATELLITE", icon: "dss", likes: Likes::Video },
    Type { name: "CD Player", proxy: "cd", class: "CD", icon: "cd", likes: Likes::Sound },
    Type { name: "Disc Changer", proxy: "discchanger", class: "DISCCHANGER", icon: "dvd", likes: Likes::Video },
    Type { name: "DVD Player", proxy: "dvd", class: "DVD", icon: "dvd", likes: Likes::Video },
    Type { name: "Plasma", proxy: "plasma", class: "TV", icon: "tv", likes: Likes::Screen },
    Type { name: "Projector", proxy: "projector", class: "TV", icon: "projector_on", likes: Likes::Screen },
    Type { name: "Receiver", proxy: "receiver", class: "RECEIVER", icon: "receiver", likes: Likes::Switch },
    Type { name: "Satellite Receiver", proxy: "satellite", class: "SATELLITE", icon: "dss", likes: Likes::Video },
    Type { name: "Television", proxy: "tv", class: "TV", icon: "tv", likes: Likes::Screen },
    Type { name: "Tuner", proxy: "tuner", class: "TUNER", icon: "receiver", likes: Likes::Sound },
    Type { name: "VCR", proxy: "vcr", class: "VCR", icon: "vcr", likes: Likes::Video },
];
fn type_of(proxy: &str) -> Option<&'static Type> { TYPES.iter().find(|t| t.proxy == proxy) }

/// The combo devices Composer offers, in its own words and order: one driver that is two or three
/// of the types above at once (for example a TV that is also a VCR). The parts are its proxies, in
/// the order Composer writes them.
pub const COMBOS: &[(&str, &[&str])] = &[
    ("DVD-VCR", &["dvd", "vcr"]),
    ("Receiver-Tuner", &["receiver", "tuner"]),
    ("Receiver-Tuner-DVD", &["receiver", "tuner", "dvd"]),
    ("Television-DVD", &["tv", "dvd"]),
    ("Television-VCR", &["tv", "vcr"]),
    ("Television-VCR-DVD", &["tv", "vcr", "dvd"]),
];
/// The types a device type name stands for: one for a plain type, two or three for a combo.
fn resolve_types(kind: &str) -> AreaResult<Vec<&'static Type>> {
    if let Some((_, parts)) = COMBOS.iter().find(|(n, _)| n.eq_ignore_ascii_case(kind)) {
        return Ok(parts.iter().filter_map(|p| type_of(p)).collect());
    }
    TYPES.iter().find(|t| t.name.eq_ignore_ascii_case(kind) || t.proxy == kind).map(|t| vec![t]).ok_or_else(|| {
        let names = TYPES.iter().map(|t| t.name).chain(COMBOS.iter().map(|(n, _)| *n)).collect::<Vec<_>>().join(", ");
        AreaError::bad_request(format!("type is one of {names}."))
    })
}
/// The whole Device Type list for a new infrared or serial driver: the plain types, then the combos.
/// Each row is (name, a proxy that stands for its picture, whether it is a combo).
pub fn device_types() -> Vec<(&'static str, &'static str, bool)> {
    TYPES.iter().map(|t| (t.name, t.proxy, false)).chain(COMBOS.iter().map(|(n, parts)| (*n, parts[0], true))).collect()
}

/// The codes the controller knows by number. Everything else is a code of the device's own, from 1000 up.
const STANDARD: &[(i64, &str)] = &[
    (1, "Play"), (2, "Stop"), (3, "Pause"), (4, "Skip Forward"), (5, "Skip Reverse"), (6, "Scan Forward"), (7, "Scan Reverse"), (8, "Record"),
    (10, "Number 0"), (11, "Number 1"), (12, "Number 2"), (13, "Number 3"), (14, "Number 4"), (15, "Number 5"), (16, "Number 6"), (17, "Number 7"), (18, "Number 8"), (19, "Number 9"),
    (20, "10+"), (21, "100+"), (22, "-"), (23, "*"), (24, "#"), (25, "."), (30, "Toggle Input"),
    (101, "Power On"), (102, "Power Off"), (103, "Power Toggle"), (104, "Channel Up"), (105, "Channel Down"), (106, "Volume Up"), (107, "Volume Down"), (108, "Menu"), (109, "Back"), (110, "Return"), (111, "Enter"), (112, "TV/Video"),
    (113, "Up"), (114, "Down"), (115, "Left"), (116, "Right"), (117, "Open/Close"), (118, "Page Up"), (119, "Page Down"), (120, "Info"), (121, "Cancel"), (122, "Recall"), (123, "DVR"), (124, "Guide"), (125, "Display"), (128, "Pulse Surround Mode"),
    (131, "Tune Up"), (132, "Tune Down"), (133, "Search Up"), (134, "Search Down"), (135, "Preset Up"), (136, "Preset Down"), (137, "Mute On"), (138, "Mute Off"), (139, "Mute Toggle"), (142, "Toggle AM/FM"),
    (143, "Bass Up"), (144, "Bass Down"), (145, "Treble Up"), (146, "Treble Down"), (147, "Balance Up"), (148, "Balance Down"), (149, "Loudness On"), (150, "Loudness Off"), (151, "Loudness Toggle"), (152, "Pulse Aspect Ratio"), (153, "PIP"),
];
fn standard(id: i64) -> Option<&'static str> { STANDARD.iter().find(|s| s.0 == id).map(|s| s.1) }
const OWN: i64 = 1000;

const POWER: &[i64] = &[101, 102, 103];
const DIGITS: &[i64] = &[11, 12, 13, 14, 15, 16, 17, 18, 19, 10, 22, 23, 24];
const ARROWS: &[i64] = &[108, 113, 114, 115, 116, 111, 121, 120, 122];
const VOLUME: &[i64] = &[106, 107, 139, 137, 138];
const PLAYING: &[i64] = &[1, 2, 3, 4, 5, 6, 7];
/// The codes a kind of device usually has, in the order a person looks for them.
fn usual(proxy: &str) -> Vec<i64> {
    let parts: &[&[i64]] = match proxy {
        "tv" | "plasma" | "projector" => &[POWER, VOLUME, &[30, 104, 105], ARROWS, DIGITS, &[112, 152, 153]],
        "receiver" => &[POWER, VOLUME, &[30, 104, 105, 128], ARROWS, DIGITS],
        "cable" | "satellite" => &[POWER, &[104, 105, 124], ARROWS, DIGITS, &[118, 119, 123], PLAYING, &[8, 152]],
        "dvd" | "cd" => &[POWER, PLAYING, &[117], ARROWS, DIGITS],
        "discchanger" => &[POWER, PLAYING, ARROWS, DIGITS],
        "vcr" => &[POWER, PLAYING, &[8, 117, 104, 105, 30], ARROWS, DIGITS],
        "tuner" => &[POWER, &[131, 132, 133, 134, 135, 136, 142, 30], DIGITS],
        _ => &[POWER, VOLUME],
    };
    parts.concat()
}

/// The ways a device is turned on and off, in the words of the file.
pub const POWERS: &[&str] = &["AlwaysOn", "ToggleCode", "DiscreteCodes", "Macro", "VideoSensing", "ContactSensing", "DirectControl"];
const VIDEO: &[&str] = &["HDMI", "COMPONENT", "COMPOSITE", "SVIDEO", "DVI", "VGA", "RF_CABLE", "RF_UHF_VHF"];
const AUDIO: &[&str] = &["STEREO", "DIGITAL_OPTICAL", "DIGITAL_COAX", "SPEAKER", "MULTI_STEREO", "RF_AM", "RF_FM"];
const BAUDS: &[&str] = &["1200", "2400", "4800", "9600", "19200", "38400", "57600", "115200", "230400", "460900", "921600"];

/// The values a macro is called with, by its name.
fn params(key: &str) -> &'static [&'static str] {
    match key {
        "SET_CHANNEL" => &["CHANNEL"], "GO_TO_DISC" => &["DISC"], "GO_TO_TRACK" => &["TRACK"], "GO_TO_DISC_TRACK" => &["DISC", "TRACK"],
        "SET_VOLUME" | "SET_BASS" | "SET_TREBLE" | "SET_BALANCE" => &["LEVEL"],
        k if ["SET_OUTPUT_VOLUME_", "SET_OUTPUT_BASS_", "SET_OUTPUT_TREBLE_", "SET_OUTPUT_BALANCE_"].iter().any(|p| k.starts_with(p)) => &["LEVEL"],
        _ => &[],
    }
}

// ---------------------------------------------------------------------------- the form

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Info { pub name: String, pub manufacturer: String, pub model: String, pub creator: String, pub copyright: String, pub power: String, /** Seconds until it listens after it was turned on. */ pub power_delay: i64, /** Milliseconds between power commands. */ pub power_command_delay: i64, pub ir: String, pub serial: String }
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Code {
    /// Which one it is in the file; nothing for a new one.
    pub at: Option<usize>,
    pub id: i64, pub name: String,
    /// The infrared code, or the serial text.
    pub code: String, pub alt: String, pub repeat: i64, pub delay: i64,
    /// Sent as long as the button is held.
    pub hold: bool,
    pub proxy: Option<i64>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection { pub n: i64, pub output: bool, pub name: String, pub video: Vec<String>, pub audio: Vec<String>, pub proxy: Option<i64>, /** It joins two parts of one device: it stays as it is. */ pub fixed: bool }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step { Code(i64), /** Milliseconds. */ Wait(i64), Digits { value: String, length: i64, delay: i64 } }
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro { pub at: Option<usize>, pub key: String, pub name: String, pub steps: Vec<Step>, pub code: String, pub params: Vec<String>, pub proxy: Option<i64> }
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form { pub control: String, pub types: Vec<String>, pub info: Info, pub codes: Vec<Code>, pub connections: Vec<Connection>, pub macros: Vec<Macro> }

/// Is this a driver made of codes? Then which: `ir` or `serial`.
pub fn control(xml: &str) -> Option<&'static str> {
    let t = Element::parse(xml).ok()?;
    if t.child_text("control").map(str::trim) != Some("av_gen") { return None }
    let has = |class: &str| t.find_all("connections/connection/classes/class/classname").iter().any(|c| c.text.trim() == class);
    match t.child_text("controlmethod").map(str::trim) {
        Some("ir") => Some("ir"), Some("serial") => Some("serial"),
        _ if t.find("config/serialsection").is_some() || has("RS_232") => Some("serial"),
        _ if t.find("config/irsection").is_some() || has("IR_OUT") => Some("ir"),
        _ => None,
    }
}

fn txt(e: &Element, k: &str) -> String { e.child_text(k).unwrap_or("").trim().to_string() }
fn num(e: &Element, k: &str) -> i64 { txt(e, k).parse().unwrap_or(0) }
fn whose(e: &Element) -> Option<i64> { e.attr("proxybindingid").and_then(|v| v.trim().parse().ok()) }
fn proxies(t: &Element) -> Vec<String> {
    let l: Vec<String> = t.find_all("proxies/proxy").iter().map(|p| p.text.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if l.is_empty() { t.child_text("proxy").map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).into_iter().collect() } else { l }
}
fn is_input(id: i64) -> Option<(bool, bool)> { match id { 1000..=1999 => Some((false, true)), 2000..=2999 => Some((true, true)), 3000..=3999 => Some((false, false)), 4000..=4999 => Some((true, false)), _ => None } }

pub fn read(xml: &str) -> AreaResult<Form> {
    let control = control(xml).ok_or_else(|| AreaError::unsupported("This driver is not made of infrared or serial codes. It has a Lua program."))?;
    let t = Element::parse(xml).map_err(|e| AreaError::bad_request(format!("driver.xml has a mistake in it: {e}")))?;
    let cfg = |k: &str| t.find_text(&format!("config/{k}")).unwrap_or("").trim().to_string();
    let info = Info {
        name: txt(&t, "name"), manufacturer: txt(&t, "manufacturer"), model: txt(&t, "model"), creator: txt(&t, "creator"), copyright: txt(&t, "copyright"),
        power: Some(cfg("power_management_method")).filter(|p| !p.is_empty()).unwrap_or_else(|| "AlwaysOn".into()),
        power_delay: cfg("power_delay").parse().unwrap_or(0), power_command_delay: cfg("power_command_delay").parse().unwrap_or(0),
        ir: cfg("irsettings"), serial: Some(cfg("serialsettings")).filter(|s| !s.is_empty() || control != "serial").unwrap_or_else(|| "9600 8 none 1 none".into()),
    };
    let ir = control == "ir";
    let codes = t.find_all(if ir { "config/irsection/ircodes/ircode" } else { "config/serialsection/serialcodes/serialcode" }).iter().enumerate().map(|(i, e)| Code {
        at: Some(i), id: num(e, "id"), name: txt(e, "name"), code: if ir { words(&txt(e, "pattern")) } else { e.child("serialdata").map(serial_text).unwrap_or_default() }, alt: words(&txt(e, "altpattern")),
        repeat: num(e, "repeatcount"), delay: num(e, "delayafter"), hold: txt(e, "transmit") == "SUSTAIN", proxy: whose(e),
    }).collect();
    let macros = t.find_all(if ir { "config/irsection/ircodemacros/ircodemacro" } else { "config/serialsection/serialcodemacros/serialcodemacro" }).iter().enumerate().map(|(i, e)| {
        let key = txt(e, "commandname");
        let steps = e.child("codes").iter().flat_map(|c| &c.children).filter_map(|s| Some(match s.name.as_str() {
            "ircode" => Step::Code(num(s, "id")), "delay" => Step::Wait(s.text.trim().parse().ok()?),
            "digits" => Step::Digits { value: txt(s, "type"), length: num(s, "length"), delay: num(s, "interdelay") }, _ => return None,
        })).collect();
        Macro { at: Some(i), params: params(&key).iter().map(|s| s.to_string()).collect(), name: txt(e, "displayname"), steps, code: e.child("serialdata").map(serial_text).unwrap_or_default(), proxy: whose(e), key }
    }).collect();
    let mut both: BTreeMap<(bool, i64), Connection> = BTreeMap::new();
    for e in t.find_all("connections/connection") {
        let id = num(e, "id");
        let (Some((output, video)), false) = (is_input(id), txt(e, "hidden").eq_ignore_ascii_case("true")) else { continue };
        let c = both.entry((output, id % 1000)).or_insert_with(|| Connection { n: id % 1000, output, name: txt(e, "connectionname"), proxy: whose(e), ..Default::default() });
        let l: Vec<String> = e.find_all("classes/class/classname").iter().map(|c| c.text.trim().to_string()).collect();
        if video { c.video = l } else { c.audio = l }
        c.fixed |= txt(e, "connectionname").contains("[REQUIRED]");
    }
    Ok(Form { control: control.into(), types: proxies(&t), info, codes, connections: both.into_values().collect(), macros })
}

/// What the macro that chooses an input is called: "Set input HDMI 1", and for one that is just "Input 1", "Set input 1".
pub fn set_input(name: &str) -> String {
    let n = name.trim();
    let bare = n.get(..6).filter(|w| w.eq_ignore_ascii_case("input ")).map_or(n, |_| n[6..].trim());
    format!("Set input {}", if bare.is_empty() { n } else { bare })
}
/// The macros a device of this kind can use, with Composer's names, whether they are filled in or not.
fn usual_macros(f: &Form) -> Vec<(String, String)> {
    let is = |p: &[&str]| f.types.iter().any(|t| p.contains(&t.as_str()));
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |k: String, n: String| if !out.iter().any(|x| x.0 == k) { out.push((k, n)) };
    if f.info.power == "Macro" { add("ON".into(), "On".into()); add("OFF".into(), "Off".into()) }
    let switch = is(&["receiver", "avswitch", "aswitch", "amplifier"]);
    let (outs, ins): (Vec<&Connection>, Vec<&Connection>) = f.connections.iter().filter(|c| !c.fixed && !c.video.iter().chain(&c.audio).any(|k| switch && k.starts_with("RF_"))).partition(|c| c.output);
    for i in &ins {
        if switch { for o in &outs { add(format!("SET_OUTPUT_INPUT_{}_{}", o.n, i.n), format!("Switch output {} to input {}", o.name, i.name)) } } else { add(format!("SET_INPUT_{}", i.n), set_input(&i.name)) }
    }
    if is(&["tv", "plasma", "cable", "satellite", "vcr", "tuner", "receiver"]) { add("SET_CHANNEL".into(), "Set channel".into()) }
    if is(&["tv", "plasma", "projector"]) { add("SET_VOLUME".into(), "Set Volume".into()) }
    if switch { for o in &outs {
        add(format!("SET_OUTPUT_VOLUME_{}", o.n), format!("Set {} volume", o.name));
        for (k, w) in [("OUTPUT_VOLUME_UP", "Pulse {} volume up"), ("OUTPUT_VOLUME_DOWN", "Pulse {} volume down"), ("OUTPUT_MUTE_ON", "Mute {}"), ("OUTPUT_MUTE_OFF", "Unmute {}"), ("OUTPUT_MUTE_TOGGLE", "Toggle {} mute")] { add(format!("{k}_{}", o.n), w.replace("{}", &o.name)) }
    } }
    if is(&["discchanger"]) { add("GO_TO_DISC".into(), "Go to disc".into()); add("GO_TO_DISC_TRACK".into(), "Go to disc and track".into()) }
    if is(&["discchanger", "dvd", "cd"]) { add("GO_TO_TRACK".into(), "Go to track".into()) }
    out
}

/// What the device can do, as the controller asks it: worked out from what is filled in.
fn capabilities(f: &Form) -> BTreeMap<&'static str, String> {
    let has = |ids: &[i64]| f.codes.iter().any(|c| ids.contains(&c.id) && !c.code.is_empty());
    let mac = |p: &str| f.macros.iter().any(|m| (m.key == p || p.ends_with('_') && m.key.starts_with(p)) && (!m.steps.is_empty() || !m.code.is_empty()));
    let up_down = has(&[106, 107]) || mac("OUTPUT_VOLUME_UP_") || mac("OUTPUT_VOLUME_DOWN_");
    let level = mac("SET_VOLUME") || mac("SET_OUTPUT_VOLUME_");
    let mut m: BTreeMap<&'static str, String> = [
        ("has_channel_up_down", has(&[104, 105])), ("has_discrete_channel_select", mac("SET_CHANNEL")),
        ("has_toad_input_select", has(&[30])), ("has_discrete_input_select", mac("SET_INPUT_") || mac("SET_OUTPUT_INPUT_")),
        ("has_audio", up_down || level), ("has_up_down_volume_control", up_down), ("has_discrete_volume_control", level),
        ("has_toggle_mute_control", has(&[139]) || mac("OUTPUT_MUTE_TOGGLE_")), ("has_discrete_mute_control", has(&[137]) && has(&[138]) || mac("OUTPUT_MUTE_ON_") && mac("OUTPUT_MUTE_OFF_")),
        ("has_up_down_bass_control", has(&[143, 144])), ("has_up_down_treble_control", has(&[145, 146])), ("has_up_down_balance_control", has(&[147, 148])),
        ("has_toggle_loudness_control", has(&[151])), ("has_discrete_loudness_control", has(&[149]) && has(&[150])),
        ("has_toad_surround_mode_select", has(&[128])), ("has_tune_up_down", has(&[131, 132])), ("has_search_up_down", has(&[133, 134])), ("has_preset_up_down", has(&[135, 136])),
        ("has_direct_disk_access", mac("GO_TO_DISC")), ("has_direct_track_access", mac("GO_TO_TRACK")),
    ].into_iter().map(|(k, b)| (k, if b { "True" } else { "False" }.to_string())).collect();
    let count = |output: bool, of: fn(&Connection) -> &Vec<String>| f.connections.iter().filter(|c| c.output == output && !of(c).is_empty()).count().to_string();
    m.insert("audio_consumer_count", count(false, |c| &c.audio));
    m.insert("audio_provider_count", count(true, |c| &c.audio));
    m.insert("video_consumer_count", count(false, |c| &c.video));
    m.insert("video_provider_count", count(true, |c| &c.video));
    m
}

// ---------------------------------------------------------------------------- infrared codes

fn words(p: &str) -> String { p.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }

/// A code as remotes and code lists give it: groups of four hex digits. Returned tidy, or what is wrong.
pub fn pronto(text: &str) -> Result<String, String> {
    let t = words(text);
    if t.is_empty() { return Ok(t) }
    let mut w = Vec::new();
    for x in t.split(' ') {
        if x.len() > 4 || !x.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(format!("\"{x}\" is not a group of four digits 0-9 and A-F. An infrared code (Pronto hex) looks like 0000 006D 0022 0000 0157 00AC ...")) }
        w.push(u16::from_str_radix(x, 16).unwrap_or(0) as usize);
    }
    if w.len() < 6 { return Err("The code is too short. Copy all of it, from the first 0000 to the end.".into()) }
    // A code with its lengths written out says how long it is: a cut-off copy is found here.
    if w[0] == 0 || w[0] == 0x100 {
        let want = 4 + 2 * (w[2] + w[3]);
        if want == 4 { return Err("The third and fourth group say that the code is empty.".into()) }
        if w.len() != want { return Err(format!("The code has {} groups and says itself that it has {want}. A part of it is missing or was copied twice.", w.len())) }
    }
    // Some code lists leave out leading zeros: "0bf" is 00bf.
    Ok(w.iter().map(|n| format!("{n:04x}")).collect::<Vec<_>>().join(" "))
}

// ---------------------------------------------------------------------------- serial text

fn quoted(s: &str) -> Result<Vec<u8>, String> {
    let (mut out, mut esc) = (Vec::new(), false);
    for c in s.chars() {
        if esc { out.push(match c { 'r' | 'R' => 13, 'n' | 'N' => 10, 't' | 'T' => 9, '"' => 34, '\\' => 92, _ => return Err(format!("\\{c} is not known. Use \\r, \\n, \\t or \\\".")) }); esc = false }
        else if c == '\\' { esc = true }
        else if (c as u32) < 256 { out.push(c as u32 as u8) } else { return Err(format!("\"{c}\" cannot be sent. Write its bytes as $ and two hex digits.")) }
    }
    if esc { Err("A \\ stands alone at the end.".into()) } else { Ok(out) }
}
fn tokens(text: &str) -> Result<Vec<String>, String> {
    let (mut out, mut now, mut inside, mut esc): (Vec<String>, String, bool, bool) = (vec![], String::new(), false, false);
    for c in text.chars() {
        if inside { now.push(c); if esc { esc = false } else if c == '\\' { esc = true } else if c == '"' { inside = false; out.push(std::mem::take(&mut now)) } continue }
        if c.is_whitespace() { if !now.is_empty() { out.push(std::mem::take(&mut now)) } }
        else { if c == '"' { if !now.is_empty() { out.push(std::mem::take(&mut now)) } inside = true } now.push(c) }
    }
    if inside { return Err("A quotation mark \" is missing at the end of the text.".into()) }
    if !now.is_empty() { out.push(now) }
    Ok(out)
}

/// What stands between `<serialdata>`: bytes, waits, values and check sums, the way Composer writes them.
/// `"text"` is text, `$0D` a byte in hex, `13` a byte, `#500` a wait in milliseconds, `%03dCHANNEL` a value with at
/// least three digits filled up with 0, `%1EDLEVEL` a value as one byte, `&101ESTD` a check sum.
pub fn serial_xml(text: &str, names: &[&str]) -> Result<String, String> {
    let text = text.trim();
    let mut out = format!("<original>{}</original>", esc(text));
    let mut bytes: Vec<String> = Vec::new();
    let flush = |bytes: &mut Vec<String>, out: &mut String| if !bytes.is_empty() { *out += &format!("<data>{}</data>", bytes.join(" ")); bytes.clear() };
    for t in tokens(text)? {
        let rest = t.get(1..).unwrap_or("");
        match t.as_bytes()[0] {
            b'"' => bytes.extend(quoted(&rest[..rest.len() - 1])?.iter().map(|b| format!("{b:02x}"))),
            b'$' => bytes.push(format!("{:02x}", u8::from_str_radix(rest, 16).map_err(|_| format!("{t} is not a byte. After $ stand two hex digits, for example $0D."))?)),
            b'#' => { let ms: u32 = rest.parse().map_err(|_| format!("{t} is not a wait. After # stand the milliseconds, for example #500."))?; flush(&mut bytes, &mut out); out += &format!("<delay>{ms}</delay>") }
            b'%' => { let p = value(&t, names)?; flush(&mut bytes, &mut out); out += &p }
            b'&' => { let p = check_sum(&t)?; flush(&mut bytes, &mut out); out += &p }
            _ => bytes.push(format!("{:02x}", t.parse::<u8>().map_err(|_| format!("{t} is not known here. Put text between quotation marks (\"PWR ON\"), or write bytes as $ and two hex digits ($0D)."))?)),
        }
    }
    flush(&mut bytes, &mut out);
    Ok(out)
}
fn value(t: &str, names: &[&str]) -> Result<String, String> {
    let c: Vec<char> = t.chars().skip(1).collect();
    let how = |n: &str| format!("Write a value as %03d{n} (three digits, filled up with 0) or %1ED{n} (as one byte).");
    let Some(first) = names.first() else { return Err(format!("{t}: this one is sent without a value. Only macros such as Set channel have one.")) };
    if c.len() < 4 { return Err(format!("{t} is not complete. {}", how(first))) }
    let name: String = c[3..].iter().collect();
    if !names.contains(&name.as_str()) { return Err(format!("There is no value \"{name}\" here. {}", how(first))) }
    let tail = |min: u32, bytes: u32, pad: &str, binary: &str| format!("<format></format><mindigits>{min}</mindigits><numberbytes>{bytes}</numberbytes><padding>left</padding><paddingchar>{}</paddingchar><binary>{binary}</binary><datatype>decimal</datatype></parameter>", esc(pad));
    match (c[1], c[2]) {
        ('E' | 'e', 'D') if matches!(c[0], '1' | '2' | '4') => Ok(format!("<parameter><name>{name}</name><byteorder>{}</byteorder>{}", if c[1] == 'E' { "big" } else { "little" }, tail(0, c[0].to_digit(10).unwrap_or(1), "", "True"))),
        (d, 'd') if d.is_ascii_digit() => Ok(format!("<parameter><name>{name}</name>{}", tail(d.to_digit(10).unwrap_or(0), 0, &c[0].to_string(), "False"))),
        _ => Err(format!("{t} is not known. {}", how(&name))),
    }
}
fn check_sum(t: &str) -> Result<String, String> {
    let c: Vec<char> = t.chars().skip(1).collect();
    let kind: String = c.iter().skip(4).collect();
    if c.len() < 7 || !matches!(c[0], '1' | '2' | '4') || !c[1].is_ascii_digit() || !matches!(c[2], '0'..='2') || !matches!(c[3], 'E' | 'e') || !matches!(kind.as_str(), "STD" | "CRC") {
        return Err(format!("{t} is not a check sum. Write & then: how many bytes (1, 2 or 4), from which byte (0 to 9), the byte size (0 to 2), E or e, and STD or CRC. For example &100ESTD."));
    }
    Ok(format!("<crc><type>{kind}</type><byteorder>{}</byteorder><startindex>{}</startindex><numberbytes>{}</numberbytes><bytesize>{}</bytesize></crc>", if c[3] == 'E' { "big" } else { "little" }, c[1], c[0], c[2]))
}
/// The text of a serial code: as it was typed, or made from its bytes when that was not kept.
fn serial_text(e: &Element) -> String {
    let o = txt(e, "original");
    if !o.is_empty() { return o }
    e.children.iter().filter_map(|c| Some(match c.name.as_str() {
        "data" => c.text.split_whitespace().map(|b| format!("${}", b.to_uppercase())).collect::<Vec<_>>().join(" "),
        "delay" => format!("#{}", c.text.trim()),
        "parameter" if txt(c, "binary").eq_ignore_ascii_case("true") => format!("%{}{}D{}", num(c, "numberbytes"), if txt(c, "byteorder") == "little" { "e" } else { "E" }, txt(c, "name")),
        "parameter" => format!("%{}{}d{}", c.child_text("paddingchar").filter(|p| !p.is_empty()).unwrap_or("0"), num(c, "mindigits"), txt(c, "name")),
        "crc" => format!("&{}{}{}{}{}", num(c, "numberbytes"), num(c, "startindex"), num(c, "bytesize"), if txt(c, "byteorder") == "little" { "e" } else { "E" }, txt(c, "type")),
        _ => return None,
    })).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------- write

fn doc(xml: &str) -> AreaResult<roxmltree::Document<'_>> { roxmltree::Document::parse_with_options(xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| AreaError::bad_request(format!("driver.xml has a mistake in it, line {}: {e}", e.pos().row))) }
fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> { n.children().find(|c| c.is_element() && c.tag_name().name() == name) }

/// Put `new` (a whole element) in the place of the element at `path`; one that is not there yet comes at the end of its parent.
fn splice(xml: &str, path: &[&str], new: &str) -> AreaResult<String> {
    let d = doc(xml)?;
    let (mut at, mut left) = (d.root_element(), path);
    while let Some((first, rest)) = left.split_first() { match child(at, first) { Some(c) => { at = c; left = rest } None => break } }
    let r = at.range();
    if left.is_empty() { return Ok(format!("{}{new}{}", &xml[..r.start], &xml[r.end..])) }
    let whole = left[..left.len() - 1].iter().rev().fold(new.to_string(), |inner, name| format!("<{name}>{inner}</{name}>"));
    let src = &xml[r.clone()];
    let body = if let Some(open) = src.strip_suffix("/>") { format!("{}>{whole}</{}>", open.trim_end(), at.tag_name().name()) }
        else { let end = src.rfind("</").ok_or_else(|| AreaError::internal("an element without an end"))?; format!("{}  {whole}\n{}", &src[..end], &src[end..]) };
    Ok(format!("{}{body}{}", &xml[..r.start], &xml[r.end..]))
}
/// The source text of each element of a list.
fn sources(xml: &str, path: &[&str]) -> AreaResult<Vec<String>> {
    let d = doc(xml)?;
    let mut at = d.root_element();
    for p in &path[..path.len() - 1] { match child(at, p) { Some(c) => at = c, None => return Ok(vec![]) } }
    Ok(at.children().filter(|c| c.is_element() && c.tag_name().name() == path[path.len() - 1]).map(|c| xml[c.range()].to_string()).collect())
}
fn tag(name: &str, v: &str) -> String { format!("<{name}>{}</{name}>", esc(v)) }
fn list(name: &str, items: &[String]) -> String { if items.is_empty() { format!("<{name}/>") } else { format!("<{name}>\n{}</{name}>", items.iter().map(|i| format!("        {i}\n")).collect::<String>()) } }
/// Set the text of one child; what else the element holds stays.
fn set(e: &mut Element, k: &str, v: &str) { match e.children.iter_mut().find(|c| c.name == k) { Some(c) => { c.text = v.into(); c.children.clear() } None => { let mut c = Element::new(k); c.text = v.into(); e.children.push(c) } } }
fn part(xml: &str) -> AreaResult<Element> { Element::parse(xml).map_err(|e| AreaError::internal(e.to_string())) }

fn code_xml(c: &Code, ir: bool, old: Option<&str>) -> AreaResult<String> {
    let bad = |why: String| AreaError::bad_request(format!("{}: {why}", c.name));
    let mut e = match old { Some(o) => part(o)?, None => { let mut e = Element::new(if ir { "ircode" } else { "serialcode" }); e.attrs.push(("verified".into(), "False".into())); if let Some(p) = c.proxy { e.attrs.push(("proxybindingid".into(), p.to_string())) } if ir { e.attrs.push(("controlrating".into(), "0".into())) } e } };
    set(&mut e, "id", &c.id.to_string());
    set(&mut e, "name", c.name.trim());
    if ir {
        if !(0..=100).contains(&c.repeat) || !(0..=60_000).contains(&c.delay) { return Err(bad("Send it 1 to 100 times, and wait at most 60000 milliseconds.".into())) }
        set(&mut e, "transmit", if c.hold { "SUSTAIN" } else { "PULSE" });
        set(&mut e, "repeatcount", &c.repeat.to_string());
        set(&mut e, "delayafter", &c.delay.to_string());
        set(&mut e, "pattern", &pronto(&c.code).map_err(bad)?);
        set(&mut e, "altpattern", &pronto(&c.alt).map_err(|w| AreaError::bad_request(format!("{}, second code: {w}", c.name)))?);
    } else {
        let d = part(&format!("<serialdata>{}</serialdata>", serial_xml(&c.code, &[]).map_err(bad)?))?;
        e.children.retain(|x| x.name != "serialdata");
        e.children.push(d);
    }
    Ok(e.to_xml())
}
fn macro_xml(m: &Macro, ir: bool, old: Option<&str>, codes: &BTreeSet<i64>) -> AreaResult<String> {
    let bad = |why: String| AreaError::bad_request(format!("{}: {why}", m.name));
    let mut e = match old { Some(o) => part(o)?, None => { let mut e = Element::new(if ir { "ircodemacro" } else { "serialcodemacro" }); e.attrs = vec![("verified".into(), "False".into()), ("id".into(), "0".into())]; if let Some(p) = m.proxy { e.attrs.push(("proxybindingid".into(), p.to_string())) } e } };
    set(&mut e, "commandname", &m.key);
    set(&mut e, "displayname", m.name.trim());
    let names = params(&m.key);
    if !ir {
        let d = part(&format!("<serialdata>{}</serialdata>", serial_xml(&m.code, names).map_err(bad)?))?;
        e.children.retain(|x| x.name != "serialdata");
        if !m.code.trim().is_empty() { e.children.push(d) }
        return Ok(e.to_xml());
    }
    let mut steps = String::new();
    for s in &m.steps { steps += &match s {
        Step::Code(id) => { if !codes.contains(id) { return Err(bad(format!("it sends {}, and that code is empty. Fill it in under Codes, or take it out here.", standard(*id).map_or(format!("code {id}"), |n| format!("\"{n}\""))))) } format!("<ircode><id>{id}</id></ircode>") }
        Step::Wait(ms) => { if !(1..=600_000).contains(ms) { return Err(bad("a wait is 1 to 600000 milliseconds.".into())) } format!("<delay>{ms}</delay>") }
        Step::Digits { value, length, delay } => {
            if !names.contains(&value.as_str()) { return Err(bad("this macro is called without a number, so it has no digits to send.".into())) }
            if !(1..=9).contains(length) || !(0..=10_000).contains(delay) { return Err(bad("digits: 1 to 9 of them, and at most 10000 milliseconds between them.".into())) }
            if let Some(d) = (10..=19).find(|d| !codes.contains(d)) { return Err(bad(format!("it sends digits, and the code \"{}\" is empty.", standard(d).unwrap_or("")))) }
            format!("<digits><length>{length}</length><type>{value}</type><interdelay>{delay}</interdelay><format></format><padding>left</padding></digits>")
        }
    } }
    // Digits that were there keep how they are written.
    e.children.retain(|x| x.name != "codes");
    if !m.steps.is_empty() { e.children.push(part(&format!("<codes>{steps}</codes>"))?) }
    Ok(e.to_xml())
}
fn connection_xml(c: &Connection, id: i64, video: bool, old: Option<&str>) -> AreaResult<String> {
    let classes = if video { &c.video } else { &c.audio };
    let mut e = match old { Some(o) => part(o)?, None => {
        let own = |b: bool| if b { "True" } else { "False" };
        part(&format!("<connection{} verified=\"False\"><id>{id}</id><facing>6</facing><connectionname/><type>{}</type><consumer>{}</consumer><audiosource>{}</audiosource><videosource>{}</videosource><linelevel>{}</linelevel><classes/></connection>",
            c.proxy.map(|p| format!(" proxybindingid=\"{p}\"")).unwrap_or_default(), if video { 5 } else { 6 }, own(!c.output), own(c.output && !video), own(c.output && video), own(!classes.iter().any(|k| k.starts_with("RF_")))))?
    } };
    set(&mut e, "connectionname", c.name.trim());
    let had: Vec<Element> = e.children.iter().find(|x| x.name == "classes").map(|x| x.children.clone()).unwrap_or_default();
    e.children.retain(|x| x.name != "classes");
    let mut l = Element::new("classes");
    for k in classes { l.children.push(match had.iter().find(|h| txt(h, "classname") == *k) { Some(h) => { let mut h = h.clone(); h.tail.clear(); h } None => part(&format!("<class>{}</class>", tag("classname", k)))? }) }
    e.children.push(l);
    Ok(e.to_xml())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Change { pub info: Option<Info>, pub codes: Option<Vec<Code>>, pub connections: Option<Vec<Connection>>, pub macros: Option<Vec<Macro>> }

/// The file with this change in it.
pub fn write(xml: &str, c: &Change) -> AreaResult<String> {
    let was = read(xml)?;
    let ir = was.control == "ir";
    let mut now = was.clone();
    let mut out = xml.to_string();
    if let Some(i) = &c.info {
        for (what, v) in [("name", &i.name), ("manufacturer", &i.manufacturer), ("model", &i.model)] { if v.trim().is_empty() { return Err(AreaError::bad_request(format!("Fill in the {what}."))) } }
        if !POWERS.contains(&i.power.as_str()) { return Err(AreaError::bad_request(format!("power is one of {}.", POWERS.join(", ")))) }
        if !(0..=600).contains(&i.power_delay) || !(0..=60_000).contains(&i.power_command_delay) { return Err(AreaError::bad_request("The device is ready after at most 600 seconds, and the wait after a power command is at most 60000 milliseconds.")) }
        if !["", "direct", "nocarrier", "inverted"].contains(&i.ir.as_str()) { return Err(AreaError::bad_request("ir is empty, direct, nocarrier or inverted.")) }
        if !ir {
            let s: Vec<&str> = i.serial.split(' ').collect();
            if s.len() != 5 || !BAUDS.contains(&s[0]) || !["7", "8"].contains(&s[1]) || !["none", "even", "odd", "mark", "space"].contains(&s[2]) || !["1", "2"].contains(&s[3]) || !["none", "software", "hardware"].contains(&s[4]) { return Err(AreaError::bad_request("The serial settings are baud rate, data bits, parity, stop bits and flow control, for example: 9600 8 none 1 none")) }
        }
        let o = &was.info;
        for (k, a, b) in [("name", &i.name, &o.name), ("manufacturer", &i.manufacturer, &o.manufacturer), ("model", &i.model, &o.model), ("creator", &i.creator, &o.creator), ("copyright", &i.copyright, &o.copyright)] { if a != b { out = splice(&out, &[k], &tag(k, a.trim()))? } }
        for (k, a, b) in [("power_management_method", i.power.clone(), o.power.clone()), ("power_delay", i.power_delay.to_string(), o.power_delay.to_string()), ("power_command_delay", i.power_command_delay.to_string(), o.power_command_delay.to_string()), ("irsettings", i.ir.clone(), o.ir.clone()), ("serialsettings", i.serial.clone(), o.serial.clone())] { if a != b { out = splice(&out, &["config", k], &tag(k, &a))? } }
        now.info = i.clone();
    }
    let section = if ir { "irsection" } else { "serialsection" };
    let first_proxy = if proxy_ids(xml) > 1 { was.codes.iter().find_map(|c| c.proxy) } else { None };
    if let Some(l) = &c.codes {
        let (group, one) = if ir { ("ircodes", "ircode") } else { ("serialcodes", "serialcode") };
        let src = sources(xml, &["config", section, group, one])?;
        let mut seen = BTreeSet::new();
        let (mut items, mut kept) = (Vec::new(), Vec::new());
        // A usual one without a code is a line on screen, not something in the file.
        for c in l.iter().filter(|c| c.at.is_some() || !c.code.trim().is_empty() || c.id >= OWN) {
            let mut c = c.clone();
            if c.name.trim().is_empty() { return Err(AreaError::bad_request("A code has no name.")) }
            if c.at.is_none() && c.proxy.is_none() { c.proxy = first_proxy }
            let old = c.at.and_then(|i| Some((src.get(i)?, was.codes.get(i)?)));
            // Some drivers have two on purpose; only a new one is refused.
            if !seen.insert((c.id, c.proxy)) && old.is_none_or(|(_, o)| (o.id, o.proxy) != (c.id, c.proxy)) { return Err(AreaError::conflict(format!("There are two codes with the number {}: \"{}\" is one of them.", c.id, c.name))) }
            if old.is_some() && c.code.trim().is_empty() && standard(c.id).is_some() && old.is_some_and(|(_, o)| !o.code.is_empty()) { continue }
            items.push(match old { Some((s, o)) if *o == c => s.clone(), _ => code_xml(&c, ir, old.map(|o| o.0.as_str()))? });
            kept.push(c);
        }
        if kept != was.codes { out = splice(&out, &["config", section, group], &list(group, &items))? }
        now.codes = kept;
    }
    if let Some(l) = &c.connections {
        let mut l = l.clone();
        for c in &mut l { if c.name.trim().is_empty() { return Err(AreaError::bad_request("An input or output has no name.")) } if c.video.is_empty() && c.audio.is_empty() { return Err(AreaError::bad_request(format!("{}: tick which plug it has.", c.name))) } if c.proxy.is_none() && !was.connections.iter().any(|o| (o.n, o.output) == (c.n, c.output)) { c.proxy = Some(5001) } }
        if l != was.connections { out = connections(&out, &was, &l)? }
        // What switched to an input that is gone goes with it.
        let gone: Vec<&Connection> = was.connections.iter().filter(|o| !l.iter().any(|c| (c.n, c.output) == (o.n, o.output))).collect();
        now.connections = l;
        if !gone.is_empty() { now.macros.retain(|m| !gone.iter().any(|g| belongs(&m.key, g))) }
    }
    if let Some(l) = &c.macros { now.macros = l.iter().filter(|m| m.at.is_some() || !m.steps.is_empty() || !m.code.trim().is_empty()).cloned().collect() }
    if now.macros != was.macros || c.codes.is_some() {
        let (group, one) = if ir { ("ircodemacros", "ircodemacro") } else { ("serialcodemacros", "serialcodemacro") };
        let src = sources(xml, &["config", section, group, one])?;
        let codes: BTreeSet<i64> = now.codes.iter().filter(|c| !c.code.is_empty()).map(|c| c.id).collect();
        let (mut items, mut keys) = (Vec::new(), BTreeSet::new());
        for m in &now.macros {
            // A code that a macro sends does not go away behind its back.
            if let Some(gone) = was.codes.iter().find(|c| !c.code.is_empty() && !codes.contains(&c.id) && m.steps.iter().any(|s| match s { Step::Code(i) => *i == c.id, Step::Digits { .. } => (10..=19).contains(&c.id), Step::Wait(_) => false })) { return Err(AreaError::conflict(format!("The macro \"{}\" sends \"{}\". Take it out of the macro first.", m.name, gone.name))) }
            if m.key.is_empty() || m.name.trim().is_empty() { return Err(AreaError::bad_request("A macro has no name.")) }
            if !keys.insert((m.key.clone(), m.proxy)) && m.at.is_none() { return Err(AreaError::conflict(format!("The macro \"{}\" is there twice.", m.name))) }
            let old = m.at.and_then(|i| Some((src.get(i)?, was.macros.get(i)?)));
            items.push(match old { Some((s, o)) if o == m => s.clone(), _ => macro_xml(m, ir, old.map(|o| o.0.as_str()), &codes)? });
        }
        if now.macros != was.macros { out = splice(&out, &["config", section, group], &list(group, &items))? }
    }
    // What it can do now that it could not before, and the other way round. The rest stays as it was written.
    let (before, after) = (capabilities(&was), capabilities(&now));
    let t = Element::parse(xml).map_err(|e| AreaError::internal(e.to_string()))?;
    for (k, v) in &after {
        let there = t.find_text(&format!("capabilities/{k}")).map(str::trim);
        if before.get(k) != Some(v) && there != Some(v) { out = splice(&out, &["capabilities", k], &tag(k, v))? }
    }
    if out != xml { out = splice(&out, &["modified"], &tag("modified", &chrono::Local::now().format("%m/%d/%Y %I:%M %p").to_string()))? }
    // Read back what was made: it is what was asked for, or nothing is written.
    let got = read(&out)?;
    if got.info != now.info || got.codes.len() != now.codes.len() || got.connections.len() != now.connections.len() || got.macros.len() != now.macros.len() { return Err(AreaError::internal("The driver did not read back as it was filled in, so nothing was saved.")) }
    Ok(out)
}
fn proxy_ids(xml: &str) -> usize { Element::parse(xml).map(|t| proxies(&t).len()).unwrap_or(1) }
/// Is this macro about this input or output?
fn belongs(key: &str, c: &Connection) -> bool {
    let n = c.n.to_string();
    if !c.output { return key == format!("SET_INPUT_{n}") || key.strip_prefix("SET_OUTPUT_INPUT_").and_then(|k| k.split_once('_')).is_some_and(|(_, i)| i == n) }
    key.starts_with(&format!("SET_OUTPUT_INPUT_{n}_")) || (key.starts_with("OUTPUT_") || key.starts_with("SET_OUTPUT_")) && !key.starts_with("SET_OUTPUT_INPUT_") && key.rsplit('_').next() == Some(&n)
}
fn connections(xml: &str, was: &Form, l: &[Connection]) -> AreaResult<String> {
    let src = sources(xml, &["connections", "connection"])?;
    let screen = was.types.iter().any(|t| type_of(t).is_some_and(|t| t.likes == Likes::Screen));
    let mut items = Vec::new();
    let mut done = BTreeSet::new();
    for s in &src {
        let e = part(s)?;
        let id = num(&e, "id");
        let Some((output, video)) = is_input(id) else {
            // The end point a room selects belongs to an output, except on a screen.
            let gone = (7000..8000).contains(&id) && !screen && was.connections.iter().any(|c| c.output && c.n == id - 7000) && !l.iter().any(|c| c.output && c.n == id - 7000);
            if !gone { items.push(s.clone()) }
            continue
        };
        let Some(c) = l.iter().find(|c| c.output == output && c.n == id % 1000) else {
            if !was.connections.iter().any(|c| c.output == output && c.n == id % 1000) { items.push(s.clone()) }
            continue
        };
        done.insert(id);
        let same = was.connections.iter().any(|o| o == c);
        if (if video { &c.video } else { &c.audio }).is_empty() { continue }
        items.push(if same || c.fixed { s.clone() } else { connection_xml(c, id, video, Some(s))? });
    }
    for c in l {
        if !(0..1000).contains(&c.n) { return Err(AreaError::bad_request("The number of an input or output is 0 to 999.")) }
        for (video, base) in [(true, if c.output { 2000 } else { 1000 }), (false, if c.output { 4000 } else { 3000 })] {
            if !done.contains(&(base + c.n)) && !(if video { &c.video } else { &c.audio }).is_empty() { items.push(connection_xml(c, base + c.n, video, None)?) }
        }
        if c.output && !screen && !was.connections.iter().any(|o| o.output && o.n == c.n) && !src.iter().any(|s| s.contains(&format!("<id>{}</id>", 7000 + c.n))) { items.push(room(7000 + c.n, &format!("Room Selection - {}", c.name.trim()), was.types.first().and_then(|t| type_of(t)), c.proxy.unwrap_or(5001))) }
    }
    let mut out = splice(xml, &["connections"], &list("connections", &items))?;
    let rf = |l: &[Connection]| l.iter().flat_map(|c| c.video.iter().chain(&c.audio)).filter(|k| k.starts_with("RF_")).map(|k| k.to_lowercase()).collect::<BTreeSet<_>>();
    if rf(l) != rf(&was.connections) { out = splice(&out, &["config", "rfs"], &list("rfs", &rf(l).iter().map(|r| tag("rf", r)).collect::<Vec<_>>()))? }
    Ok(out)
}
/// What a room selects. `bid` is the proxy the selection belongs to (5001 for a plain driver).
fn room(id: i64, name: &str, t: Option<&Type>, bid: i64) -> String {
    let likes = t.map_or(Likes::Video, |t| t.likes);
    let (video, volume) = (likes != Likes::Sound && t.is_none_or(|t| t.proxy != "aswitch"), matches!(likes, Likes::Screen | Likes::Switch));
    let classes: Vec<String> = [("AUDIO_SELECTION", true), ("AUDIO_VOLUME", volume), ("VIDEO_SELECTION", video)].iter().filter(|c| c.1).map(|c| format!("<class>{}</class>", tag("classname", c.0))).collect();
    format!("<connection proxybindingid=\"{bid}\" verified=\"True\"><id>{id}</id><facing>6</facing>{}<type>7</type><consumer>False</consumer><audiosource>True</audiosource><videosource>{}</videosource><linelevel>True</linelevel><classes>{}</classes></connection>", tag("connectionname", name), if video { "True" } else { "False" }, classes.concat())
}

/// A new driver: what it is and how it is controlled. Its codes are filled in after that. `kind`
/// is one plain type ("Television") or a combo ("Television-VCR"); a combo brings all its proxies.
pub fn fresh(name: &str, maker: &str, model: &str, creator: &str, kind: &str, serial: bool) -> AreaResult<String> {
    let types = resolve_types(kind)?;
    let primary = types[0];
    let one = types.len() == 1;
    for (what, v) in [("name", name), ("manufacturer", maker)] { if v.trim().is_empty() { return Err(AreaError::bad_request(format!("The driver needs a {what}."))) } }
    let now = chrono::Local::now();
    let stamp = now.format("%m/%d/%Y %I:%M %p").to_string();
    let creator = if creator.trim().is_empty() { maker } else { creator };
    let model = if model.trim().is_empty() { name } else { model };
    let plug = if serial { "<connection proxybindingid=\"5001\" verified=\"True\"><id>1</id><facing>6</facing><connectionname>Serial RS-232</connectionname><type>1</type><consumer>True</consumer><audiosource>False</audiosource><videosource>False</videosource><linelevel>True</linelevel><classes><class><classname>RS_232</classname></class></classes></connection>" }
        else { "<connection proxybindingid=\"5001\" verified=\"True\"><id>1</id><facing>6</facing><connectionname>IR Sensor</connectionname><type>1</type><consumer>True</consumer><audiosource>False</audiosource><videosource>False</videosource><linelevel>True</linelevel><classes><class><classname>IR_OUT</classname></class></classes></connection>" };
    // One proxy connection per part, then the one physical plug they share, then each part's room
    // selection and output. A plain driver (one part) comes out exactly as before.
    let mut l: Vec<String> = types.iter().enumerate().map(|(k, t)| {
        format!("<connection verified=\"True\"><id>{}</id><facing>6</facing>{}<type>2</type><consumer>False</consumer><audiosource>False</audiosource><videosource>False</videosource><linelevel>False</linelevel><classes><class>{}</class></classes></connection>", 5001 + k as i64, tag("connectionname", t.name), tag("classname", t.class))
    }).collect();
    l.push(plug.to_string());
    for (k, t) in types.iter().enumerate() {
        let bid = 5001 + k as i64;
        let room_name = if t.likes == Likes::Screen { "Room Control".to_string() } else if one { "Room Selection - Output".to_string() } else { format!("Room Selection - {}", t.name) };
        l.push(room(7000 + k as i64, &room_name, Some(t), bid));
        if t.likes != Likes::Screen {
            let sound = t.likes == Likes::Sound || t.proxy == "aswitch";
            let o = Connection { n: k as i64, output: true, name: if one { "Output".into() } else { t.name.into() }, video: if sound { vec![] } else { vec!["HDMI".into()] }, audio: vec![if t.proxy == "receiver" { "SPEAKER" } else { "STEREO" }.into()], proxy: Some(bid), fixed: false };
            if !sound { l.push(connection_xml(&o, 2000 + k as i64, true, None)?) }
            l.push(connection_xml(&o, 4000 + k as i64, false, None)?);
        }
    }
    let proxies: String = types.iter().enumerate().map(|(k, t)| format!("<proxy proxybindingid=\"{}\">{}</proxy>", 5001 + k as i64, t.proxy)).collect();
    let (settings, section) = if serial { (tag("serialsettings", "9600 8 none 1 none"), "<serialsection><serialcodes/><serialcodemacros/></serialsection>") } else { ("<irsettings></irsettings>".into(), "<irsection><ircodes/><ircodemacros/></irsection>") };
    let mut xml = format!("<devicedata>\n  {}\n", [
        tag("copyright", &format!("Copyright {} {}", now.format("%Y"), creator.trim())), tag("creator", creator.trim()), tag("manufacturer", maker.trim()), tag("name", name.trim()), tag("model", model.trim()),
        tag("created", &stamp), tag("modified", &stamp), tag("version", "1"), format!("<small>devices_sm\\{}.gif</small>", primary.icon), format!("<large>devices_lg\\{}.gif</large>", primary.icon),
        "<control>av_gen</control>".into(), tag("controlmethod", if serial { "serial" } else { "ir" }), "<driver>100050</driver>".into(), "<search_type>c4:av_gen</search_type>".into(),
        "<composer_categories><category>Audio/Video</category></composer_categories>".into(), format!("<proxies qty=\"{}\">{proxies}</proxies>", types.len()),
    ].join("\n  "));
    xml += &format!("  <config>\n    <power_management_method>AlwaysOn</power_management_method>\n    <power_command_delay>0</power_command_delay>\n    <power_delay>0</power_delay>\n    {settings}\n    <rfs/>\n    {section}\n  </config>\n  <capabilities>");
    let made = format!("{xml}</capabilities>\n  {}\n  <events/>\n</devicedata>\n", list("connections", &l));
    let caps: String = capabilities(&read(&made)?).iter().map(|(k, v)| tag(k, v)).collect();
    Ok(format!("{xml}{caps}</capabilities>\n  {}\n  <events/>\n</devicedata>\n", list("connections", &l)))
}

// ---------------------------------------------------------------------------- mistakes

/// What is wrong with the codes, for the check of the workshop: (it will not work, line, text).
pub fn mistakes(xml: &str) -> Vec<(bool, u32, String)> {
    let Ok(f) = read(xml) else { return vec![] };
    let ir = f.control == "ir";
    let line = |what: String| xml.find(&what).map_or(0, |i| xml[..i].matches('\n').count() as u32 + 1);
    let mut out = Vec::new();
    let filled: BTreeSet<i64> = f.codes.iter().filter(|c| !c.code.is_empty()).map(|c| c.id).collect();
    if filled.is_empty() && !f.macros.iter().any(|m| !m.code.is_empty()) { out.push((true, 0, "No code is filled in yet, so it cannot control anything".into())) }
    for c in f.codes.iter().filter(|c| !c.code.is_empty()) {
        let r = if ir { pronto(&c.code).map(|_| ()) } else { serial_xml(&c.code, &[]).map(|_| ()) };
        if let Err(e) = r { out.push((!ir, line(format!("<id>{}</id>", c.id)), format!("Code \"{}\": {e}", c.name))) }
    }
    for m in &f.macros {
        for s in &m.steps { match s {
            Step::Code(id) if !filled.contains(id) => out.push((true, line(format!("<commandname>{}</commandname>", m.key)), format!("Macro \"{}\" sends code {id}, which is empty or not there", m.name))),
            Step::Digits { .. } if (10..=19).any(|d| !filled.contains(&d)) => out.push((true, line(format!("<commandname>{}</commandname>", m.key)), format!("Macro \"{}\" sends digits, and not every number from 0 to 9 has a code", m.name))),
            _ => {}
        } }
        if !m.code.is_empty() { if let Err(e) = serial_xml(&m.code, params(&m.key)) { out.push((true, line(format!("<commandname>{}</commandname>", m.key)), format!("Macro \"{}\": {e}", m.name))) } }
    }
    let on = |k: &str| f.macros.iter().any(|m| m.key == k && (!m.steps.is_empty() || !m.code.is_empty()));
    let power = line("<power_management_method>".into());
    match f.info.power.as_str() {
        "AlwaysOn" if POWER.iter().any(|p| filled.contains(p)) => out.push((false, power, "It has power codes, but Power is set to \"Always on\", so the controller never turns it on or off".into())),
        "ToggleCode" if !filled.contains(&103) => out.push((true, power, "Power uses one code for on and off, and \"Power Toggle\" is empty".into())),
        "DiscreteCodes" if !filled.contains(&101) || !filled.contains(&102) => out.push((true, power, "Power uses a code for on and one for off, and not both are filled in".into())),
        "Macro" if !on("ON") || !on("OFF") => out.push((true, power, "Power uses the macros On and Off, and not both are filled in".into())),
        _ => {}
    }
    if !filled.contains(&30) { for (k, n) in usual_macros(&f) { if (k.starts_with("SET_INPUT_") || k.starts_with("SET_OUTPUT_INPUT_")) && !on(&k) { out.push((false, 0, format!("Macro \"{n}\" is empty, so the controller cannot choose that input"))) } } }
    out
}

// ---------------------------------------------------------------------------- the ops

/// The form of a driver, with the lines it usually has added at their places.
pub fn read_op(folder: &str) -> AreaResult {
    let p = workshop::at(folder)?;
    let b = std::fs::read(p.join("driver.xml"))?;
    let f = read(&driverfile::decode_text(&b))?;
    let mut v = json!({ "sha": library::short(&library::sha256_hex(&b)), "form": &f });
    // The usual codes first, each once (for a combo that is the union of its parts' codes), then
    // everything else that is in the file.
    let mut wanted: Vec<i64> = Vec::new();
    for t in &f.types { for id in usual(t) { if !wanted.contains(&id) { wanted.push(id) } } }
    let mut codes: Vec<Value> = Vec::new();
    for id in &wanted {
        let mut any = false;
        for c in f.codes.iter().filter(|c| c.id == *id) { any = true; codes.push(json!(c)) }
        if !any { codes.push(json!(Code { id: *id, name: standard(*id).unwrap_or("").into(), repeat: 1, ..Default::default() })) }
    }
    codes.extend(f.codes.iter().filter(|c| !wanted.contains(&c.id)).map(|c| json!(c)));
    v["form"]["codes"] = codes.into();
    let mut macros: Vec<Macro> = f.macros.clone();
    for (key, name) in usual_macros(&f) { if !macros.iter().any(|m| m.key == key) { macros.push(Macro { params: params(&key).iter().map(|s| s.to_string()).collect(), key, name, ..Default::default() }) } }
    v["form"]["macros"] = json!(macros);
    v["standard"] = json!(STANDARD.iter().map(|(i, n)| json!([i, n])).collect::<Vec<_>>());
    v["video"] = json!(VIDEO);
    v["audio"] = json!(AUDIO);
    v["bauds"] = json!(BAUDS);
    for k in ["created", "modified"] { v[k] = json!(Element::parse(&driverfile::decode_text(&b)).map(|t| txt(&t, k)).unwrap_or_default()) }
    v["screen"] = json!(f.types.iter().any(|t| type_of(t).is_some_and(|t| t.likes == Likes::Screen)));
    v["type"] = json!(f.types.iter().map(|t| type_of(t).map_or(t.as_str(), |t| t.name)).collect::<Vec<_>>().join(", "));
    Ok(v)
}
/// `was`: the sha the form was read with. Without it (an undo) the form is matched to the file as it is now: by the
/// number of a code and the name of a macro. `exact`: (sha, text): when the file still has this sha, this text goes back.
pub async fn save_op(folder: &str, was: Option<&str>, mut c: Change, exact: Option<(String, String)>) -> AreaResult {
    let p = workshop::at(folder)?.join("driver.xml");
    let b = std::fs::read(&p)?;
    let sha = library::short(&library::sha256_hex(&b)).to_string();
    if was.is_some_and(|w| !library::same(&library::sha256_hex(&b), w)) { return Err(AreaError::conflict("The driver was changed in the meantime. What you see now is read again; do it once more.")) }
    let before = driverfile::decode_text(&b);
    let after = match exact {
        Some((at, text)) if at == sha && read(&text).is_ok() => text,
        _ => { if was.is_none() { rematch(&mut c, &read(&before)?) } write(&before, &c)? }
    };
    let mut v = workshop::save(folder, "driver.xml", &after, Some(&sha)).await?;
    v["was"] = json!(sha);
    v["before"] = json!(before);
    v["after"] = json!(after);
    Ok(v)
}
/// Say of each code and macro which one of this file it is.
fn rematch(c: &mut Change, now: &Form) {
    let mut used = BTreeSet::new();
    for x in c.codes.iter_mut().flatten() { x.at = now.codes.iter().find(|o| (o.id, o.proxy) == (x.id, x.proxy) && !used.contains(&o.at)).and_then(|o| o.at); used.insert(x.at); }
    let mut used = BTreeSet::new();
    for x in c.macros.iter_mut().flatten() { x.at = now.macros.iter().find(|o| o.key == x.key && !used.contains(&o.at)).and_then(|o| o.at); used.insert(x.at); }
}
/// Is the driver in this folder made of codes?
pub fn of_folder(p: &Path) -> Option<&'static str> { control(&driverfile::decode_text(&std::fs::read(p.join("driver.xml")).ok()?)) }

#[cfg(test)]
mod tests {
    use super::*;
    const ON: &str = "0000 006D 0002 0001 0157 00AC 0016 0040 0016 0600";
    fn code(id: i64, name: &str, code: &str) -> Code { Code { id, name: name.into(), code: code.into(), repeat: 1, ..Default::default() } }

    #[test]
    fn the_word_input_stands_once() { assert_eq!(["Input 1", "HDMI 1", "input", "INPUT  A"].map(set_input), ["Set input 1", "Set input HDMI 1", "Set input input", "Set input A"]) }
    #[test]
    fn infrared_codes_are_checked_before_they_are_kept() {
        assert_eq!(pronto(" 0000 006D 0002 0001\n0157 00AC 0016 0040 0016 0600 ").unwrap(), ON.to_lowercase());
        assert_eq!(pronto("  ").unwrap(), "");
        assert!(pronto("0000 006D 0002 0001 0157 00AC 0016 0040 0016").unwrap_err().contains("says itself that it has 10"));
        assert!(pronto("0000 6DX 0002").unwrap_err().starts_with("\"6dx\" is not a group"));
        assert_eq!(pronto("0 6d 1 0 bf 320").unwrap(), "0000 006d 0001 0000 00bf 0320");
        assert!(pronto("0000 006d 0000 0000 0157 00ac").unwrap_err().contains("empty"));
    }
    #[test]
    fn serial_text_becomes_bytes_waits_and_values() {
        assert_eq!(serial_xml("\"PWR ON\\r\" $0a 13 #500 \"A\"", &[]).unwrap(), "<original>&quot;PWR ON\\r&quot; $0a 13 #500 &quot;A&quot;</original><data>50 57 52 20 4f 4e 0d 0a 0d</data><delay>500</delay><data>41</data>");
        let v = serial_xml("\"C\" %03dCHANNEL $0D", &["CHANNEL"]).unwrap();
        assert!(v.contains("<data>43</data><parameter><name>CHANNEL</name><format></format><mindigits>3</mindigits><numberbytes>0</numberbytes>") && v.contains("<paddingchar>0</paddingchar><binary>False</binary><datatype>decimal</datatype></parameter><data>0d</data>"));
        assert!(serial_xml("$01 &100ESTD", &[]).unwrap().ends_with("<crc><type>STD</type><byteorder>big</byteorder><startindex>0</startindex><numberbytes>1</numberbytes><bytesize>0</bytesize></crc>"));
        for (t, names, says) in [("PWR", &[][..], "between quotation marks"), ("\"PWR", &[], "missing at the end"), ("$1FF", &[], "not a byte"), ("300", &[], "not known here"), ("%03dCHANNEL", &[], "without a value"), ("%03dLEVEL", &["CHANNEL"], "no value \"LEVEL\""), ("&1", &[], "check sum")] { assert!(serial_xml(t, names).unwrap_err().contains(says), "{t}") }
        // Without the typed text it is made from the bytes, and means the same.
        let e = Element::parse("<serialdata><original></original><data>50 0d</data><delay>250</delay><parameter><name>LEVEL</name><byteorder>little</byteorder><mindigits>0</mindigits><numberbytes>2</numberbytes><paddingchar></paddingchar><binary>True</binary></parameter></serialdata>").unwrap();
        assert_eq!(serial_text(&e), "$50 $0D #250 %2eDLEVEL");
    }
    #[test]
    fn a_new_television_gets_its_codes_inputs_and_macros() {
        let x = fresh("Porch TV", "Acme", "PT-1", "Example Integrator", "Television", false).unwrap();
        let f = read(&x).unwrap();
        assert_eq!((f.control.as_str(), f.types.clone(), f.info.power.as_str(), f.codes.len(), f.connections.len()), ("ir", vec!["tv".to_string()], "AlwaysOn", 0, 0));
        assert!(x.contains("<has_audio>False</has_audio>"));
        assert!(mistakes(&x)[0].2.starts_with("No code is filled in yet"));
        let info = Info { power: "DiscreteCodes".into(), power_delay: 8, ..f.info.clone() };
        let digits: Vec<Code> = (0..10).map(|d| code(10 + d, &format!("Number {d}"), ON)).collect();
        let mut codes = vec![code(101, "Power On", ON), code(102, "Power Off", ON), code(106, "Volume Up", ON), code(107, "Volume Down", ON), code(103, "Power Toggle", ""), code(1000, "HDMI 1", ON)];
        codes.extend(digits);
        let hdmi = Connection { n: 1, name: "HDMI 1".into(), video: vec!["HDMI".into()], audio: vec!["STEREO".into()], ..Default::default() };
        let x = write(&x, &Change { info: Some(info), codes: Some(codes), connections: Some(vec![hdmi]), ..Default::default() }).unwrap();
        let f = read(&x).unwrap();
        // The empty usual code is not in the file.
        assert_eq!((f.codes.len(), f.info.power_delay, f.connections[0].name.as_str(), f.connections[0].proxy), (15, 8, "HDMI 1", Some(5001)));
        assert!(x.contains("<has_up_down_volume_control>True</has_up_down_volume_control>") && x.contains("<video_consumer_count>1</video_consumer_count>") && x.contains("<id>1001</id>") && x.contains("<id>3001</id>"));
        assert_eq!(usual_macros(&f).iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["Set input HDMI 1", "Set channel", "Set Volume"]);
        let macros = vec![
            Macro { key: "SET_INPUT_1".into(), name: "Set input HDMI 1".into(), steps: vec![Step::Code(1000), Step::Wait(500)], ..Default::default() },
            Macro { key: "SET_CHANNEL".into(), name: "Set channel".into(), steps: vec![Step::Digits { value: "CHANNEL".into(), length: 2, delay: 250 }], ..Default::default() },
        ];
        let y = write(&x, &Change { macros: Some(macros.clone()), ..Default::default() }).unwrap();
        assert!(y.contains("<ircode><id>1000</id></ircode><delay>500</delay>") && y.contains("<length>2</length><type>CHANNEL</type><interdelay>250</interdelay>") && y.contains("<has_discrete_input_select>True</has_discrete_input_select>"));
        assert!(mistakes(&y).is_empty(), "{:?}", mistakes(&y));
        // A code a macro still sends cannot be emptied by accident, and an input that goes takes its macro along.
        let left: Vec<Code> = read(&y).unwrap().codes.into_iter().filter(|c| c.id != 1000).collect();
        assert_eq!(write(&y, &Change { codes: Some(left), ..Default::default() }).unwrap_err().message, "The macro \"Set input HDMI 1\" sends \"HDMI 1\". Take it out of the macro first.");
        let z = write(&y, &Change { connections: Some(vec![]), ..Default::default() }).unwrap();
        assert!(!z.contains("SET_INPUT_1") && !z.contains("<id>1001</id>") && z.contains("SET_CHANNEL") && z.contains("<has_discrete_input_select>False</has_discrete_input_select>"));
    }
    #[test]
    fn a_new_player_has_an_output_and_a_place_for_the_room() {
        let x = fresh("Player", "Acme", "", "", "dvd", true).unwrap();
        let f = read(&x).unwrap();
        assert_eq!((f.control.as_str(), f.info.serial.as_str(), f.info.model.as_str(), f.connections.len()), ("serial", "9600 8 none 1 none", "Player", 1));
        assert!(x.contains("RS_232") && x.contains("<id>7000</id>") && x.contains("<id>2000</id>"));
        let mut two = f.connections.clone();
        two.push(Connection { n: 1, output: true, name: "Zone 2".into(), audio: vec!["STEREO".into()], ..Default::default() });
        let y = write(&x, &Change { connections: Some(two), ..Default::default() }).unwrap();
        assert!(y.contains("Room Selection - Zone 2") && y.contains("<id>7001</id>") && y.contains("<audio_provider_count>2</audio_provider_count>"));
        let z = write(&y, &Change { connections: Some(f.connections.clone()), ..Default::default() }).unwrap();
        assert!(!z.contains("<id>7001</id>") && z.contains("<id>7000</id>"));
    }
    #[test]
    fn a_combo_driver_brings_each_of_its_parts() {
        // Television-VCR: a screen and a player in one driver.
        let x = fresh("Big TV", "Acme", "", "", "Television-VCR", false).unwrap();
        let f = read(&x).unwrap();
        assert_eq!(f.types, vec!["tv".to_string(), "vcr".to_string()]);
        // Two proxies, each on its own binding id.
        assert!(x.contains("<proxies qty=\"2\">") && x.contains("proxybindingid=\"5001\">tv</proxy>") && x.contains("proxybindingid=\"5002\">vcr</proxy>"));
        // One shared infrared plug; the screen gets Room Control (7000), the VCR an output and its
        // own room selection (7001, 2001).
        assert_eq!(x.matches("IR_OUT").count(), 1);
        assert!(x.contains("<id>7000</id>") && x.contains("<id>7001</id>") && x.contains("<id>2001</id>"));
        // The editor shows the union of both parts' usual codes, each id once, plus the plain names.
        let mut union: Vec<i64> = Vec::new();
        for t in &f.types { for id in usual(t) { if !union.contains(&id) { union.push(id) } } }
        assert!(union.contains(&101) && union.contains(&1) && union.contains(&104));
        // A plain type still works; an unknown combo is refused and names the choices.
        assert!(fresh("x", "Acme", "", "", "tv", false).is_ok());
        assert!(fresh("x", "Acme", "", "", "Television-Blender", false).unwrap_err().message.contains("Television-VCR"));
        // Every combo part is a known plain type.
        for (_, parts) in COMBOS { for p in *parts { assert!(type_of(p).is_some(), "{p}") } }
    }
    #[test]
    fn a_form_from_before_finds_its_codes_in_the_file_of_now() {
        let x = fresh("TV", "Acme", "", "", "tv", false).unwrap();
        let x = write(&x, &Change { codes: Some(vec![code(101, "Power On", ON), code(102, "Power Off", ON), code(106, "Volume Up", ON)]), ..Default::default() }).unwrap();
        let old = read(&x).unwrap();
        let y = write(&x, &Change { codes: Some(old.codes[1..].to_vec()), ..Default::default() }).unwrap();
        // The way back: three codes again, and the two that are there keep their place.
        let mut c = Change { codes: Some(old.codes.clone()), ..Default::default() };
        rematch(&mut c, &read(&y).unwrap());
        assert_eq!(c.codes.as_ref().unwrap().iter().map(|c| c.at).collect::<Vec<_>>(), [None, Some(0), Some(1)]);
        assert_eq!(read(&write(&y, &c).unwrap()).unwrap(), old);
    }
    #[test]
    fn what_was_not_changed_keeps_its_own_text() {
        let x = "<devicedata><!-- by hand --><name>A</name><manufacturer>M</manufacturer><model>B</model><modified>x</modified><version>3</version><control>av_gen</control><controlmethod>ir</controlmethod><proxies><proxy proxybindingid=\"5001\">tv</proxy></proxies><capabilities controlweight=\"0.5\"><has_audio controlrating=\"0\">True</has_audio></capabilities><config><irsection><ircodes><ircode verified=\"True\" controlrating=\"0.3\"><id>106</id><name>VOLUME_UP</name><transmit>PULSE</transmit><repeatcount>4</repeatcount><delayafter>0</delayafter><pattern>0000 006d 0001 0000 0010 0020</pattern><mine>kept</mine></ircode><ircode><id>30</id><name>INPUT</name><pattern>0000 006d 0001 0000 0010 0020</pattern></ircode></ircodes></irsection></config><connections/></devicedata>";
        let f = read(x).unwrap();
        assert_eq!(write(x, &Change { codes: Some(f.codes.clone()), ..Default::default() }).unwrap().matches("<mine>kept</mine>").count(), 1);
        let mut c = f.codes.clone();
        c[0].repeat = 2;
        let y = write(x, &Change { codes: Some(c), ..Default::default() }).unwrap();
        assert!(y.contains("<!-- by hand -->") && y.contains("controlrating=\"0.3\"") && y.contains("<repeatcount>2</repeatcount>") && y.contains("<mine>kept</mine>") && y.contains("<has_audio controlrating=\"0\">True</has_audio>") && y.contains("<id>30</id><name>INPUT</name><pattern>"));
    }
}
