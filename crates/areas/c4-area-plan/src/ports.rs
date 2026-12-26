//! Ports and outlets: which cable goes into which port of a switch, a router or an access point, and what hangs on which
//! outlet of a WattBox. An extra for the people who build the rack, like [`crate::racks`]: nothing of it goes into the
//! project, and no mistake in it keeps a project from being made.
//!
//! What is plugged in is a cable of the plan, in `cables`, with the kind `network` or `power`. There is no second list.
//! How many ports a thing has comes from the plan, else from a maker's sheet that was read ([`KNOWN`]), else from what
//! its name says: that is a guess, and is shown as one until somebody says that it is right.
//!
//! A port of a patch panel joins two cables: it is two holes beside each other, `in` and then `out`, with the same word in
//! the plan. [`Board::far`] is the only place that walks along cables.
//!
//! [`Board`] lays the cables and finds what is wrong; [`Ports`] is what the page, the papers and an AI get of it.

use crate::look::brief;
use crate::racks::{self, words};
use crate::writer::{list, pairs, say, st, Plug};
use c4_ctx::{json, Value};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// More ports than this has nothing in a house.
const MOST: usize = 128;
/// A label is not longer than this, unless somebody typed it.
const LONG: usize = 20;
/// What the program writes on the cord of something that feeds the network.
pub const CAREFUL: &str = "Feeds the network: restart only, never switch off";

/// The role of a patch panel.
const PANEL: &str = "patch panel";
/// What hands the network on.
fn hands(role: &str) -> bool { matches!(role, "modem" | "router" | "switch") }

/// `network` or `power`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind { Network, Power }
impl Kind {
    /// As a cable of a plan says it.
    pub fn of(s: &str) -> Option<Kind> { match s.trim().to_lowercase().as_str() { "network" => Some(Kind::Network), "power" => Some(Kind::Power), _ => None } }
    /// The same in the words people have for it: `ethernet`, `Cat 6`, `LAN cable`; `AC`, `outlet`, `power cord`.
    pub fn said(s: &str) -> Option<Kind> {
        if let Some(k) = Kind::of(s) { return Some(k) }
        const FILL: [&str; 11] = ["cable", "cables", "cord", "cords", "wire", "wires", "wiring", "over", "to", "the", "a"];
        const NET: [&str; 22] = ["network", "networking", "ethernet", "lan", "wan", "internet", "uplink", "rj45", "utp", "stp", "patch", "data", "poe", "fiber", "fibre", "sfp", "cat", "port", "gigabit", "netzwerk", "rj", "dac"];
        const POWER: [&str; 11] = ["power", "outlet", "outlets", "ac", "mains", "electric", "electrical", "electricity", "plug", "iec", "strom"];
        let volts = |w: &str| w.strip_suffix("vac").or(w.strip_suffix('v')).is_some_and(|n| matches!(n, "110" | "115" | "120" | "220" | "230" | "240"));
        let cat = |w: &str| w.strip_prefix("cat").is_some_and(|r| r.starts_with(|c: char| ('5'..='8').contains(&c)) && r.len() <= 2);
        let low = s.to_lowercase();
        let mut all: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        // "Cat 6a", "RJ-45": the number belongs to the word before it.
        for i in (1..all.len()).rev() { if all[i - 1] == "cat" && cat(&format!("cat{}", all[i])) || all[i - 1] == "rj" && all[i] == "45" { all.remove(i); } }
        let cord = all.iter().any(|w| w.starts_with("cord"));
        all.retain(|w| !FILL.contains(w));
        let (net, power) = (|w: &str| NET.contains(&w) || cat(w), |w: &str| POWER.contains(&w) || volts(w));
        if all.is_empty() { return cord.then_some(Kind::Power) }
        if !all.iter().all(|w| net(w) || power(w)) { return None }
        // "Power over Ethernet" is a network cable.
        Some(if all.iter().any(|w| net(w)) { Kind::Network } else { Kind::Power })
    }
    /// In a plan.
    pub fn word(self) -> &'static str { match self { Kind::Network => "network", Kind::Power => "power" } }
    /// As `look` tells it.
    pub fn code(self) -> &'static str { match self { Kind::Network => "NETWORK", Kind::Power => "POWER" } }
    fn hole(self) -> &'static str { match self { Kind::Network => "port", Kind::Power => "outlet" } }
}

// ------------------------------------------------------------------ what everybody gets

macro_rules! types { ($($(#[$m:meta])* $name:ident { $($(#[$n:meta])* $f:ident: $t:ty),* $(,)? })*) => { $($(#[$m])* #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)] #[serde(default)] pub struct $name { $($(#[$n])* pub $f: $t),* })* } }
types! {
    /// All of it, as `look` answers it under `ports`.
    Ports { gear: Vec<Gear>, waiting: Vec<Waiting>, problems: Vec<Problem>, /** `NETWORK`, `POWER`: the plan has a cable of this kind, or says ports, outlets or labels itself. So the papers have pages for it. */ papers: Vec<String> }
    /// Something with ports or outlets. `role`: modem, router, switch, patch panel, access point, power, or nothing. A port of a patch panel is two sockets, in and then out, and one of its `ports`. `gives_poe`: yes, no, or nothing (nobody knows).
    Gear { full: String, name: String, room: String, number: String, icon: String, role: String, model: String, ports: usize, outlets: usize, free_ports: usize, free_outlets: usize, guess_ports: bool, guess_outlets: bool, gives_poe: String, guess_poe: bool, sockets: Vec<Socket> }
    /// One port or outlet.
    Socket {
        name: String, /** What goes behind the colon in the plan. Empty: the device alone. */ write: String, /** The number or the name alone. */ short: String, kind: String, /** `in`: it only takes. `out`: it only gives. */ way: String, poe: bool, sfp: bool, free: bool,
        /** Which of the plan's cables is in it. */ cable: Option<usize>, /** Its number on the papers. */ wire: String, /** The cable begins here. */ from: bool, to: Other,
        /** The label the program makes. On a free port, what the plan says under `labels`. */ text: String, /** The one that counts. */ label: String, typed: bool, label_there: String, typed_there: bool, note: String, problem: String, soft: bool,
        /** What is at the very end of the cable, through any patch panel. */ far: Other, /** The patch panels in between, with their ports. */ via: Vec<String>, /** What is on it, for people: the one text for the screen, the papers and an AI. */ says: String,
        /** On an outlet: everything that goes off and on with it, by whole names, the device itself first. */ restarts: Vec<String>,
    }
    /// The other end of a cable.
    Other { full: String, name: String, room: String, number: String, icon: String, end: String }
    /// A device without a cable of this kind. `poe`: needs, can, or nothing. `rest`: nobody would miss it there.
    Waiting { full: String, name: String, room: String, number: String, icon: String, kind: String, poe: String, rest: bool, /** The plan's cable that it has already, and that goes to a port or an outlet that is not there. */ cable: Option<usize>, /** Which one that is: "port 9 of Switch". */ was: String, /** It is on this port of a patch panel already, which nothing feeds: "Rack/Patch Panel:14". */ panel: String, /** "Patch Panel 14". */ panel_says: String }
    /// What is wrong, or (`soft`) only worth a look.
    Problem { text: String, full: String, socket: String, kind: String, cable: Option<usize>, soft: bool }
    /// What [`fill`] did.
    Filled { plugged: Vec<Plugged>, left: Vec<Left>, notes: Vec<String> }
    /// One cable. `says` is empty for a patch cord: what it is for is told by the cable behind the panel.
    Plugged { from: String, to: String, kind: String, says: String, /** On the port or outlet, and at the other end. */ labels: Vec<String> }
    Left { device: String, kind: String, why: String }
}

// ------------------------------------------------------------------ what is known, and what is guessed

/// How a device gets its power, by its sheet.
#[derive(Clone, Copy, PartialEq)]
enum Feed { Cord, /** A cord, or the network cable. */ Either }
/// What a sheet says about the ports.
enum Has { Count(usize), Names(&'static [&'static str]) }
struct Known { model: &'static [&'static str], has: Has, feed: Feed, /** Where it was read. */ #[allow(dead_code)] sheet: &'static str }
/// Read in the makers' data sheets in December 2026. Only what they say in numbers; everything else is a guess. There
/// was no sheet of a WattBox, a switch, a router or an access point.
static KNOWN: [Known; 11] = [
    Known { model: &["core1", "core 1"], has: Has::Names(&["In", "Out"]), feed: Feed::Either, sheet: "core1.pdf: 1 Ethernet/POE+ in port, 1 Ethernet out port" },
    Known { model: &["core3", "core 3"], has: Has::Names(&["In", "Out"]), feed: Feed::Either, sheet: "core3.pdf: 1 Ethernet/POE+ in port, 1 Ethernet out port" },
    Known { model: &["core5", "core 5"], has: Has::Count(1), feed: Feed::Cord, sheet: "core5.pdf: 1 Ethernet in, 100-240VAC" },
    Known { model: &["corelite", "core lite"], has: Has::Count(1), feed: Feed::Cord, sheet: "corelite.pdf: 1 Ethernet in port" },
    Known { model: &["ca1", "ca 1"], has: Has::Count(1), feed: Feed::Either, sheet: "ca1.pdf: PoE 802.3af" },
    Known { model: &["ca10", "ca 10"], has: Has::Names(&["Network 1", "Network 2"]), feed: Feed::Cord, sheet: "ca10.pdf: 2 x Ethernet (redundant connections)" },
    Known { model: &["ea3", "ea 3"], has: Has::Names(&["In", "Out"]), feed: Feed::Either, sheet: "ea3.pdf: 1 Ethernet/PoE in + 1 Ethernet switch port" },
    Known { model: &["ea5", "ea 5"], has: Has::Names(&["In", "1", "2", "3", "4"]), feed: Feed::Cord, sheet: "ea5.pdf: 1 Ethernet in + 4 gigabit Ethernet switch ports" },
    Known { model: &["ams8", "ams 8", "ams 8x8", "ams24", "ams 24", "ams 24x24"], has: Has::Count(1), feed: Feed::Cord, sheet: "ams8.pdf: 1 x RJ-45 (the first version)" },
    Known { model: &["ea rsp 2d", "ea rsp 8d", "ea rsp 12d", "ea rsp 16d"], has: Has::Count(1), feed: Feed::Cord, sheet: "response.pdf: NETWORK: Standard RJ45 connector" },
    Known { model: &["din 8esw", "din rail 8 port ethernet switch"], has: Has::Count(8), feed: Feed::Cord, sheet: "no sheet: Control4's own driver din_rail_8_port_ethernet_switch.c4i calls itself 8-Port Ethernet Switch" },
];
fn has(text: &str, all: &[&str]) -> bool { all.iter().any(|w| text.contains(&format!(" {w} "))) }
/// By the words of the model. A second version is another thing.
fn known(model: &str) -> Option<&'static Known> { if has(model, &["v2"]) { None } else { KNOWN.iter().find(|k| has(model, k.model)) } }

/// Where the cables of the house end. By the kind, else by the name: but a light above it is a light.
pub(crate) fn panel(d: &Value) -> bool {
    let is = |k: &[&str]| has(&words(&k.iter().map(|k| st(d, k)).collect::<Vec<_>>().join(" ")), &["patch panel", "patch bay", "patchbay", "keystone panel"]);
    is(&["kind"]) || is(&["name", "model"]) && !matches!(d["icon"].as_str(), Some("light" | "dimmer" | "switch" | "relay" | "outlet" | "keypad" | "fan" | "camera" | "motion" | "sensor" | "contact"))
}
/// What it is in the network, by the icon and the words of a device as `look` tells it.
pub fn role(d: &Value) -> &'static str {
    let kind = st(d, "kind");
    if kind.trim().eq_ignore_ascii_case("rack") { return "" }
    if panel(d) { return PANEL }
    let icon = d["icon"].as_str().unwrap_or("");
    let text = |k: &[&str]| words(&k.iter().map(|k| st(d, k)).collect::<Vec<_>>().join(" "));
    let (only, all) = (text(&["kind"]), text(&["name", "kind", "maker", "model", "driver"]));
    // What hangs on a wall or stands in a room is no gear, whatever its name says: a battery shade, a power recliner.
    const NEVER: [&str; 29] = ["light", "dimmer", "switch", "table", "keypad", "grid", "touchscreen", "remote", "tv", "projector", "speaker", "blinds", "thermostat", "fan", "fireplace", "pool", "water", "sprinkler", "lock", "unlock", "motion", "sensor", "doorstation", "garage", "agent", "music", "voice", "camera", "security"];
    // The kind is what somebody said it is. Only when that says nothing do the other words count.
    for t in [&only, &all] {
        if has(t, &["wattbox", "pdu"]) { return "power" }
        if NEVER.contains(&icon) || matches!(icon, "amplifier" | "receiver" | "media-player") { return "" }
        if has(t, &["router", "firewall", "dream machine", "udm"]) || has(t, &["gateway"]) && !has(t, &["bridge", "hub", "zigbee", "lighting", "lutron", "hue", "knx"]) { return "router" }
        if has(t, &["modem", "ont"]) { return "modem" }
        if has(t, &["power strip", "power conditioner", "power center", "ups", "battery", "battery backup", "surge protector"]) || *t == only && only == " power " { return "power" }
        if icon == "network" && has(t, &["switch", "sw"]) {
            let plain = has(t, &["network switch", "ethernet switch", "poe switch"]);
            if plain || !has(&all, &["hdmi", "video", "audio", "av", "matrix", "bridge", "hub", "light", "lights", "lighting", "dimmer", "wall", "fan", "keypad", "nintendo", "game", "console"]) { return "switch" }
        }
    }
    if icon == "wifi" { "access point" } else { "" }
}

/// `24`, `["WAN", "LAN 1"]`, `[24, "SFP 1"]` as names.
fn spec(v: &Value, word: &str) -> Result<Vec<String>, String> {
    let wrong = || format!("\"{word}\" is a number up to {MOST}, or a list of names");
    let mut out: Vec<String> = vec![];
    let mut last = 0;
    let one = std::slice::from_ref(v);
    for x in v.as_array().map_or(one, Vec::as_slice) {
        match x {
            Value::Number(n) => { let n = n.as_u64().filter(|n| *n <= MOST as u64).ok_or_else(wrong)? as usize; out.extend((last + 1..=last + n).map(|n| n.to_string())); last += n }
            Value::String(s) if v.is_array() && !s.trim().is_empty() => out.push(s.trim().into()),
            _ => return Err(wrong()),
        }
        if out.len() > MOST { return Err(wrong()) }
    }
    let mut seen = HashSet::new();
    match out.iter().find(|n| !seen.insert(plain(n))) { Some(n) => Err(format!("\"{word}\" has \"{n}\" twice")), None => Ok(out) }
}

/// Letters and digits alone: "LAN 1" and "lan1" are one port. Two numbers stay two: "1.5" is not 15, and "-1" is not 1.
fn plain(s: &str) -> String {
    let v: Vec<char> = s.trim().chars().collect();
    let digit = |i: usize| v.get(i).is_some_and(char::is_ascii_digit);
    let (mut out, mut zeros) = (String::new(), false);
    for (i, c) in v.iter().enumerate().filter(|(_, c)| c.is_alphanumeric()) {
        if digit(i) && (i == 0 || !digit(i - 1)) {
            if out.ends_with(|c: char| c.is_ascii_digit()) { out.push(' ') }
            if i > 0 && matches!(v[i - 1], '-' | '\u{2212}' | '.') && (i == 1 || v[i - 2].is_whitespace()) { out.push('-') }
            zeros = true;
        }
        // "03" is 3.
        if zeros && *c == '0' && digit(i + 1) { continue }
        zeros = false;
        out.extend(c.to_lowercase());
    }
    out
}
/// The port that a cable speaks of, for a sentence: `9`, `1.5`, `"LAN 9"`. And whether that is a number of some sort.
fn asked(said: &str) -> (String, bool) {
    let low = said.trim().to_lowercase();
    let rest = ["port", "outlet"].iter().find_map(|p| low.strip_prefix(p)).unwrap_or(&low).trim();
    if !rest.is_empty() && !rest.contains(char::is_alphabetic) { (rest.into(), true) } else { (format!("\"{}\"", said.trim()), false) }
}
/// "port5" is "5".
fn bare(plain: &str) -> &str { ["port", "outlet"].iter().find_map(|p| plain.strip_prefix(p)).filter(|r| !r.is_empty()).unwrap_or(plain) }
fn number(s: &str) -> bool { !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) }

/// The ports or outlets of something that nobody counted.
fn guess(role: &str, model: &str, kind: Kind) -> Vec<String> {
    let of = |n: usize| (1..=n).map(|n| n.to_string()).collect::<Vec<_>>();
    let last = |fits: &dyn Fn(usize) -> bool| model.split_whitespace().rev().filter(|w| number(w)).filter_map(|w| w.parse().ok()).find(|n| fits(*n));
    match (role, kind) {
        ("switch", Kind::Network) => of(last(&|n| [5, 8, 10, 12, 16, 18, 20, 24, 26, 28, 48, 52].contains(&n)).unwrap_or(8)),
        ("router", Kind::Network) => {
            // "4L2W": four for the house, two for the internet.
            let says = model.split_whitespace().find_map(|w| { let (l, w) = w.strip_suffix('w')?.split_once('l')?; Some((l.parse::<usize>().ok()?, w.parse::<usize>().ok()?)) }).filter(|(l, w)| (1..=48).contains(l) && (1..=8).contains(w));
            let (lan, wan) = says.unwrap_or((4, 1));
            let mut v: Vec<String> = if wan == 1 { vec!["WAN".into()] } else { (1..=wan).map(|n| format!("WAN {n}")).collect() };
            v.extend((1..=lan).map(|n| format!("LAN {n}")));
            v
        }
        ("modem", Kind::Network) => vec!["LAN".into()],
        (PANEL, Kind::Network) => of(last(&|n| [8, 12, 16, 24, 48].contains(&n)).unwrap_or(24)),
        ("power", Kind::Power) => of(last(&|n| (2..=24).contains(&n)).unwrap_or(8)),
        (_, Kind::Network) => of(1),
        _ => vec![],
    }
}

// ------------------------------------------------------------------ the board

/// One port or outlet of a device.
#[derive(Debug, Clone, Default)]
struct Hole { write: String, name: String, /** The same without `in` and `out`: what people call it. */ whole: String, way: &'static str, /** Whether it gives power over the cable. None: nobody knows. */ poe: Option<bool>, sfp: bool, /** What the plan writes on it while it is free. */ label: String, /** The wire that is in it. */ wire: Option<usize> }

#[derive(Debug, Clone, Default)]
struct Dev {
    full: String, name: String, room: String, icon: String, role: &'static str, model: String, ports: Vec<Hole>, outlets: Vec<Hole>, guess_ports: bool, guess_outlets: bool, gives: &'static str, guess_poe: bool,
    /** It gets its power over the network cable. */ needs: bool, /** It can. */ can: bool, /** Things of its sort mostly do: a camera, a touch screen. */ mostly: bool,
    /** Its place among all: the racks from the top, then the house. */ order: (usize, usize, usize), rack: Option<usize>, /** It could stand in a rack. */ fits: bool, /** Without a network cable something is missing. */ missed: bool, /** It can be plugged in: anything but a rack. */ real: bool, /** The plan itself says ports, outlets or labels. */ says: [bool; 2], /** What hangs on it keeps running. */ battery: bool,
}
impl Dev {
    fn holes(&self, k: Kind) -> &[Hole] { match k { Kind::Network => &self.ports, Kind::Power => &self.outlets } }
    fn holes_mut(&mut self, k: Kind) -> &mut Vec<Hole> { match k { Kind::Network => &mut self.ports, Kind::Power => &mut self.outlets } }
    fn panel(&self) -> bool { self.role == PANEL }
    /// How many somebody would count.
    fn count(&self, k: Kind) -> usize { self.holes(k).len() / if self.panel() { 2 } else { 1 } }
    /// It is drawn with its ports.
    fn gear(&self) -> bool { !self.role.is_empty() || self.ports.len() > 1 || !self.outlets.is_empty() }
    /// The port that these words mean.
    fn hole(&self, k: Kind, h: &str) -> Option<usize> {
        let all = self.holes(k);
        let n = plain(h);
        if n.is_empty() { return None }
        let bare = bare(&n);
        if let Some(i) = all.iter().position(|x| plain(&x.name) == n || !x.write.is_empty() && plain(&x.write) == bare) { return Some(i) }
        if let Some(i) = all.iter().position(|x| self.panel() && plain(&x.write) + x.way == bare) { return Some(i) }
        // The only one it has needs no name.
        if let [one] = all { if one.write.is_empty() && (!number(bare) || bare == "1") { return Some(0) } }
        // "2" on a router that has a LAN 2 and no WAN 2.
        if !number(bare) || all.iter().any(|x| number(&x.write)) { return None }
        let v: Vec<usize> = all.iter().enumerate().filter(|(_, x)| !x.sfp && (x.way != "out" || !self.panel()) && x.write.rsplit(|c: char| !c.is_ascii_digit()).next() == Some(bare)).map(|x| x.0).collect();
        match v[..] { [one] => Some(one), _ => None }
    }
    fn can_give(&self, h: Option<usize>) -> bool { match h { Some(i) => self.ports[i].way != "in", None => self.ports.iter().any(|p| p.way != "in") } }
    fn can_take(&self, h: Option<usize>) -> bool { match h { Some(i) => self.ports[i].way != "out", None => self.ports.iter().any(|p| p.way != "out") } }
    /// Whether a cable that goes to a patch panel begins here.
    fn feeds(&self, h: Option<usize>) -> bool { let way = h.map_or("", |i| self.ports[i].way); way == "out" || hands(self.role) && way != "in" }
    /// "Port 12 in": which side of the panel somebody means.
    fn forced(&self, h: Option<usize>, said: &str) -> Option<&'static str> { let h = &self.ports.get(h.filter(|_| self.panel())?)?; (bare(&plain(said)) != plain(&h.write)).then_some(h.way) }
    /// How far it is from the internet: a network cable begins at the nearer one.
    fn rank(&self) -> usize { match self.role { "modem" => 0, "router" => 1, "switch" => 2, "access point" => 3, _ if self.can_give(None) => 4, _ => 5 } }
    /// "24", or "WAN, LAN 1, LAN 2", or "1 to 24, SFP 1".
    fn list(&self, k: Kind) -> String {
        let all: Vec<&Hole> = self.holes(k).iter().filter(|h| h.way != "out" || !self.panel()).collect();
        let n = all.iter().filter(|h| number(&h.write) || h.write.is_empty()).count();
        let names: Vec<String> = all.iter().filter(|h| !number(&h.write) && !h.write.is_empty()).map(|h| h.write.clone()).collect();
        match (n, names.is_empty()) { (0, true) => "none".into(), (n, true) => n.to_string(), (0, false) => names.join(", "), (1, false) => format!("1, {}", names.join(", ")), (n, false) => format!("1 to {n}, {}", names.join(", ")) }
    }
}

/// One end of a wire. `hole`: which port or outlet; a power cord goes into none. `held`: it is the one that has it.
#[derive(Debug, Clone, Default)]
struct Tip { dev: usize, hole: Option<usize>, held: bool, name: String }
#[derive(Debug, Clone)]
struct Wire { cable: usize, kind: Kind, /** Where it begins, and where it stops. */ tips: [Tip; 2], /** What somebody typed for the two. */ typed: [String; 2], note: String, named: Option<Value> }

/// A cable of the plan that is one of ours: which one, and its two devices by their whole names, each with the port behind the colon.
pub struct Cable { pub at: usize, pub kind: Kind, pub from: (String, String), pub to: (String, String) }
/// A cable as it was laid, for `joined`.
pub struct Laid { pub cable: usize, pub kind: Kind, pub from: String, pub out: String, pub to: String, pub into: String, pub named: Option<Value> }

/// All devices with their ports, and the cables in them.
#[derive(Debug, Clone, Default)]
pub struct Board { devs: Vec<Dev>, by: HashMap<String, usize>, wires: Vec<Wire>, wrong: Vec<Problem>, /** The plan has something of it at all. */ awake: bool }

/// A cable as it is written, before it is laid. `at`: which of the plan's cables. `turned`: it begins at its second end.
struct Raw { at: usize, kind: Kind, devs: [usize; 2], hints: [Option<usize>; 2], said: [String; 2], turned: bool }
/// Where somebody comes out who follows a cable through the patch panels.
struct Far { tip: Tip, /** The wire that ends there. */ wire: usize, /** The panels in between, with their ports. */ via: Vec<String>, /** The way ends at this port of a panel. */ open: Option<String>, /** It goes round and round. */ ring: bool, /** All that were walked along. */ wires: Vec<usize> }
/// A device and kind without a cable. `panel`: it is on this port of a panel, which nothing feeds. `lost`: the wire it has, which goes to a port that is not there.
struct Wait { dev: usize, kind: Kind, rest: bool, panel: Option<(usize, usize)>, lost: Option<usize> }
/// What can only be said once every cable has its place: that a wire goes to a port that is not there, or that two are in one.
enum Late { Gone { wire: usize, side: usize, said: String }, Two { wires: [usize; 2], side: usize, hole: usize } }

fn way(role: &str, single: bool, name: &str) -> &'static str {
    let first = words(name);
    let is = |w: &str| first.trim_start().starts_with(w) && !first.trim_start()[w.len()..].starts_with(|c: char| c.is_alphabetic());
    if ["wan", "in", "input", "internet", "uplink"].iter().any(|w| is(w)) { return "in" }
    if is("out") || is("output") { return "out" }
    match role { "modem" => "out", "router" if is("lan") => "out", "switch" | "router" => "", _ if single => "in", _ => "" }
}

impl Board {
    /// The devices of a plan. `told`: each of them with the words of `look` (name, kind, maker, model, what, driver, icon), in the same order.
    pub fn new(plan: &Value, told: &[Value]) -> Board {
        let mut me = Board::default();
        let rooms: Vec<String> = list(&plan["floors"]).iter().flat_map(|f| list(&f["rooms"])).map(|r| say(r).to_lowercase()).collect();
        for (i, (d, t)) in list(&plan["devices"]).iter().zip(told).enumerate() {
            let (name, room) = (st(d, "name"), st(d, "room"));
            let full = format!("{room}/{name}");
            let mut dev = Dev { role: role(t), icon: st(t, "icon"), real: !st(d, "kind").trim().eq_ignore_ascii_case("rack"), fits: racks::fit(t).is_some(), order: (1, rooms.iter().position(|r| *r == room.to_lowercase()).unwrap_or(rooms.len()), i), ..Dev::default() };
            let (maker, model) = (st(t, "maker"), st(t, "model"));
            dev.model = if model.to_lowercase().starts_with(&maker.to_lowercase()) { model.clone() } else { format!("{maker} {model}").trim().to_string() };
            let mut no = |text: String| me.wrong.push(Problem { text: format!("{full}: {text}"), full: full.clone(), ..Problem::default() });
            let mut read = |k: &str| if d[k].is_null() { None } else { spec(&d[k], k).map_err(&mut no).ok() };
            let (ports, outlets) = (read("ports"), read("outlets"));
            let (panel, outlets) = (dev.panel(), if dev.panel() && outlets.as_ref().is_some_and(|o| !o.is_empty()) { no("a patch panel has no \"outlets\"".into()); None } else { outlets });
            if outlets.as_ref().is_some_and(|o| !o.is_empty()) { dev.role = "power" }
            dev.says = [ports.is_some(), outlets.is_some()];
            // The sheets speak of models; a driver of Control4 has the model in the name of its file.
            let model = words(&format!("{model} {}", st(t, "driver")));
            let sheet = if panel { None } else { known(&model) };
            let stated = ports.is_some();
            let of = |k: &Known| match k.has { Has::Count(n) => (1..=n).map(|n| n.to_string()).collect(), Has::Names(n) => n.iter().map(|n| n.to_string()).collect::<Vec<_>>() };
            let names = ports.or_else(|| sheet.map(of));
            (dev.guess_ports, dev.guess_outlets) = (names.is_none() && !dev.role.is_empty(), outlets.is_none() && dev.role == "power");
            let names = names.unwrap_or_else(|| guess(dev.role, &model, Kind::Network));
            let single = names.len() == 1;
            let alone = single && !panel && number(&names[0]);
            // The network ports of the one that takes twice, and of the one that hands on.
            let double = names.len() == 2 && names[0] == "Network 1";
            let called = |n: &str| if number(n) { format!("Port {n}") } else { n.to_string() };
            dev.ports = if panel { names.into_iter().flat_map(|n| ["in", "out"].map(|way| Hole { way, name: format!("{} {way}", called(&n)), whole: called(&n), write: n.clone(), ..Hole::default() })).collect() } else { names.into_iter().map(|n| Hole {
                way: if double { "in" } else if number(&n) && sheet.is_some() && !stated && dev.role.is_empty() && !single { "out" } else { way(dev.role, single, &n) }, sfp: plain(&n).starts_with("sfp"),
                name: if alone { "Network port".into() } else { called(&n) }, whole: if alone { "Network port".into() } else { called(&n) }, write: if alone { String::new() } else { n }, ..Hole::default()
            }).collect() };
            dev.outlets = outlets.unwrap_or_else(|| guess(dev.role, &model, Kind::Power)).into_iter().map(|n| { let name = if number(&n) { format!("Outlet {n}") } else { n.clone() }; Hole { way: "out", whole: name.clone(), name, write: n, ..Hole::default() } }).collect();

            // Power over the network cable: given, or taken.
            let giver = matches!(dev.role, "modem" | "router" | "switch") || dev.role.is_empty() && stated && dev.ports.len() > 1 && sheet.is_none();
            let mut gives = if giver { None } else { Some(0) };
            if giver && dev.role == "switch" && has(&model, &["poe"]) { (gives, dev.guess_poe) = (Some(MOST), true) }
            (dev.needs, dev.can) = (dev.role == "access point", sheet.is_some_and(|k| k.feed == Feed::Either));
            match (&d["poe"], giver) {
                (Value::Null, _) => {}
                // It gives no power, and needs none.
                _ if panel => {}
                (Value::Bool(b), true) => (gives, dev.guess_poe) = (Some(if *b { MOST } else { 0 }), false),
                (Value::Number(n), true) if n.as_u64().is_some_and(|n| n <= MOST as u64) => (gives, dev.guess_poe) = (n.as_u64().map(|n| n as usize), false),
                (Value::Bool(b), false) => { dev.needs = *b; dev.can &= *b }
                (_, true) => no("\"poe\" is true, false, or how many of its ports give power".into()),
                (_, false) => no("\"poe\" is true when it gets its power over the network cable, else false".into()),
            }
            dev.gives = match gives { None => "", Some(0) => "no", Some(_) => "yes" };
            for (i, p) in dev.ports.iter_mut().enumerate() { p.poe = gives.map(|n| i < n && !p.sfp && p.way != "in") }

            // What stands on ports and outlets with no device of the plan on them.
            if !d["labels"].is_null() && !d["labels"].is_object() { no("\"labels\" is a text for each port, like { \"23\": \"Spare\" }".into()) }
            for (k, v) in pairs(&d["labels"]) {
                let low = k.trim().to_lowercase();
                let (net, power) = (dev.hole(Kind::Network, k), dev.hole(Kind::Power, k));
                let hit = if low.starts_with("outlet") { power.map(|i| (Kind::Power, i)) } else if low.starts_with("port") { net.map(|i| (Kind::Network, i)) }
                    else if dev.ports.len() < 2 && !dev.outlets.is_empty() { power.map(|i| (Kind::Power, i)).or(net.map(|i| (Kind::Network, i))) } else { net.map(|i| (Kind::Network, i)).or(power.map(|i| (Kind::Power, i))) };
                let what = if low.starts_with("outlet") || !low.starts_with("port") && dev.ports.len() < 2 && !dev.outlets.is_empty() { Kind::Power } else { Kind::Network };
                match (hit, v.as_str()) {
                    (None, _) => { let n = low.trim_start_matches("outlet").trim_start_matches("port").trim().to_string(); no(format!("\"labels\" has {} {what} {}, and it has {}", if what == Kind::Power { "an" } else { "a" }, if number(&n) { n } else { format!("\"{}\"", k.trim()) }, dev.list(what), what = what.hole())) }
                    (Some(_), None) => no(format!("\"labels\": what stands on {} is a text", k.trim())),
                    (Some((kind, i)), Some(t)) => { dev.says[(kind == Kind::Power) as usize] = true; dev.holes_mut(kind)[i].label = t.trim().into(); if panel { dev.ports[i ^ 1].label = t.trim().into() } }
                }
            }

            let text = words(&["name", "kind", "model", "driver"].map(|k| st(t, k)).join(" "));
            let records = has(&text, &["nvr", "dvr", "recorder"]);
            dev.mostly = matches!(dev.icon.as_str(), "touchscreen" | "doorstation" | "camera") && !records;
            // A plain strip or battery is on no network, as far as anybody knows.
            let dull = dev.role == "power" && has(&text, &["strip", "battery", "ups", "surge protector"]) && !has(&words(&format!("{text} {maker}")), &["wattbox", "pdu"]);
            dev.battery = dev.role == "power" && has(&text, &["ups", "battery"]);
            dev.missed = !st(d, "address").is_empty() || sheet.is_some() || !dev.role.is_empty() && !dull || records || has(&text, &["bridge", "hub"]) || matches!(dev.icon.as_str(), "controller" | "touchscreen" | "tv" | "receiver" | "media-player" | "camera" | "doorstation" | "hub");
            (dev.full, dev.name, dev.room) = (full.clone(), name, room);
            me.by.entry(full).or_insert(i);
            me.devs.push(dev);
        }
        me.racks(plan);
        me.awake = me.devs.iter().any(|d| !d.role.is_empty() || d.says != [false; 2]);
        me
    }
    /// What stands in a rack comes first, from the top.
    fn racks(&mut self, plan: &Value) {
        let n = crate::look::Names::new(plan);
        for (r, rack) in list(&plan["racks"]).iter().enumerate() {
            let mut all: Vec<&Value> = list(&rack["gear"]).iter().collect();
            all.sort_by_key(|g| (-g["at"].as_i64().unwrap_or(0), g["back"] == true));
            for (i, d) in all.iter().flat_map(|g| g["device"].as_str().map(str::to_string).into_iter().chain(list(&g["holds"]).iter().map(say)).collect::<Vec<_>>()).enumerate() {
                let Some(at) = n.full(&d, "").and_then(|f| self.by.get(f)) else { continue };
                if self.devs[*at].rack.is_none() { (self.devs[*at].rack, self.devs[*at].order) = (Some(r), (0, r, i)) }
            }
        }
    }

    pub fn role(&self, full: &str) -> Option<&'static str> { self.by.get(full).map(|i| self.devs[*i].role) }
    /// What a cable without a kind is, when no driver knows better: by the role of where it begins, else of where it stops.
    pub fn kind(&self, from: Option<&str>, to: Option<&str>) -> Option<Kind> {
        [from, to].into_iter().flatten().filter_map(|f| self.role(f)).find(|r| !r.is_empty()).map(|r| if r == "power" { Kind::Power } else { Kind::Network })
    }
    /// A cable that goes to something the plan does not have.
    pub fn lost(&mut self, cable: usize, kind: Kind, text: String) { self.awake = true; self.wrong.push(Problem { text, kind: kind.code().into(), cable: Some(cable), ..Problem::default() }) }
    /// A cable to a switch or a WattBox, of a kind that nobody knows. `at`: its two devices.
    pub fn strange(&mut self, cable: usize, at: [Option<&str>; 2], text: String) -> bool {
        let Some(full) = at.into_iter().flatten().find(|f| self.role(f).is_some_and(|r| !r.is_empty())).map(str::to_string) else { return false };
        self.wrong.push(Problem { text, full, cable: Some(cable), ..Problem::default() });
        true
    }

    /// By its own name when no other device is called so.
    fn gear_name(&self, d: usize) -> String { let d = &self.devs[d]; if self.devs.iter().filter(|x| x.name.eq_ignore_ascii_case(&d.name)).count() == 1 { d.name.clone() } else { brief(&d.room, &d.name, "") } }
    /// For a sentence about something in this room.
    fn said(&self, d: usize, near: &str) -> String { let d = &self.devs[d]; brief(&d.room, &d.name, near) }

    /// Lays the cables: those that name their port first, whatever their place in the list, then the others.
    pub fn lay(&mut self, plan: &Value, all: Vec<Cable>) -> Vec<Laid> {
        if !all.is_empty() { self.awake = true }
        let mut raws: Vec<Raw> = vec![];
        for c in all {
            let (Some(&x), Some(&y)) = (self.by.get(&c.from.0), self.by.get(&c.to.0)) else { continue };
            let (a, b) = (&self.devs[x], &self.devs[y]);
            let (ha, hb) = (a.hole(c.kind, &c.from.1), b.hole(c.kind, &c.to.1));
            let turned = match c.kind {
                Kind::Power => b.outlets.len().min(1) > a.outlets.len().min(1) || !b.outlets.is_empty() && hb.is_some() && c.from.1.is_empty(),
                Kind::Network if a.panel() || b.panel() => match (a.forced(ha, &c.from.1), b.forced(hb, &c.to.1)) {
                    (Some(way), _) => way == "in",
                    (_, Some(way)) => way == "out",
                    _ if a.panel() && b.panel() => false,
                    _ if a.panel() => b.feeds(hb),
                    _ => !a.feeds(ha),
                },
                Kind::Network => {
                    let turned = a.rank() > b.rank();
                    let ((g, hg), (t, ht)) = if turned { ((b, hb), (a, ha)) } else { ((a, ha), (b, hb)) };
                    // The port that somebody named says more than what the thing is.
                    let other = t.can_give(ht) && g.can_take(hg) && (!g.can_give(hg) || !t.can_take(ht));
                    turned != other
                }
            };
            raws.push(Raw { at: c.at, kind: c.kind, devs: [x, y], hints: [ha, hb], said: [c.from.1, c.to.1], turned });
        }
        self.straighten(&mut raws);
        let (mut hints, mut said, mut turns): (Vec<[Option<usize>; 2]>, Vec<[String; 2]>, Vec<bool>) = Default::default();
        for c in raws {
            let cable = &plan["cables"][c.at];
            let typed = match &cable["label"] {
                Value::Null => [String::new(), String::new()],
                Value::String(s) => [s.trim().to_string(), String::new()],
                Value::Array(v) if v.len() <= 2 && v.iter().all(|x| x.is_string() || x.is_null()) => [0, 1].map(|i| v.get(i).map_or(String::new(), |x| say(x).trim().to_string())),
                _ => { self.wrong.push(Problem { text: format!("The cable {} and {}: \"label\" is a text, or two", st(cable, "from"), st(cable, "to")), kind: c.kind.code().into(), cable: Some(c.at), ..Problem::default() }); [String::new(), String::new()] }
            };
            let tip = |dev| Tip { dev, ..Tip::default() };
            let ([x, y], [ha, hb], [sa, sb]) = (c.devs, c.hints, c.said);
            let (tips, h, s) = if c.turned { ([tip(y), tip(x)], [hb, ha], [sb, sa]) } else { ([tip(x), tip(y)], [ha, hb], [sa, sb]) };
            self.wires.push(Wire { cable: c.at, kind: c.kind, tips, typed, note: st(cable, "note").trim().into(), named: None });
            hints.push(h);
            said.push(s);
            turns.push(c.turned);
        }
        let mut found: Vec<(Problem, Option<Late>)> = vec![];
        for named in [true, false] { for i in 0..self.wires.len() { for side in 0..2 { self.tip(i, side, hints[i][side], &said[i][side], named, &mut found) } } }
        let found: Vec<Problem> = found.into_iter().map(|(p, late)| match late { Some(l) => Problem { text: self.late(l), ..p }, None => p }).collect();
        self.wrong.extend(found);
        self.look_through();
        // How each of them stays where it is when another one goes.
        for i in 0..self.wires.len() {
            let w = &self.wires[i];
            let cable = &plan["cables"][w.cable];
            let mut to = [st(cable, "from"), st(cable, "to")];
            let mut open = false;
            for side in 0..2 {
                let t = &w.tips[side];
                let Some(h) = t.hole.filter(|_| said[i][side].is_empty() && t.held) else { continue };
                let word = &self.devs[t.dev].holes(w.kind)[h].write;
                if word.is_empty() { continue }
                let at = if turns[i] { 1 - side } else { side };
                to[at] = format!("{}:{word}", to[at].trim().trim_end_matches(':'));
                open = true;
            }
            if open { let [from, to] = to; self.wires[i].named = Some(json!({ "from": from, "to": to })) }
        }
        self.wires.iter().map(|w| Laid { cable: w.cable, kind: w.kind, from: self.devs[w.tips[0].dev].full.clone(), out: w.tips[0].name.clone(), to: self.devs[w.tips[1].dev].full.clone(), into: w.tips[1].name.clone(), named: w.named.clone() }).collect()
    }

    /// Which way the cables run that meet in patch panels: away from what feeds them, however they are written.
    fn straighten(&self, raws: &mut [Raw]) {
        /// Where a row of cables ends: at a device, at a port of a panel with nothing behind it, or where three meet.
        enum End { Device(usize, usize), Open, Knot }
        let node = |c: &Raw, side: usize| c.hints[side].filter(|_| self.devs[c.devs[side]].panel()).map(|h| (c.devs[side], h / 2));
        let mut meet: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
        for (i, c) in raws.iter().enumerate().filter(|(_, c)| c.kind == Kind::Network) { for side in 0..2 { if let Some(n) = node(c, side) { meet.entry(n).or_default().push((i, side)) } } }
        let mut seen = HashSet::new();
        for i in 0..raws.len() {
            if raws[i].kind != Kind::Network || !raws[i].devs.iter().any(|d| self.devs[*d].panel()) || !seen.insert(i) { continue }
            // From this one to the left, then to the right. Each with the side that looks to the left.
            let (mut row, mut ends, mut ring) = (vec![(i, 0)], vec![], false);
            for out in 0..2 {
                let (mut at, mut side) = (i, out);
                ends.push(loop {
                    let c = &raws[at];
                    let Some(n) = node(c, side) else { break if self.devs[c.devs[side]].panel() { End::Open } else { End::Device(at, side) } };
                    match &meet[&n][..] {
                        [_] => break End::Open,
                        [a, b] => {
                            let next = if *a == (at, side) { *b } else { *a };
                            if !seen.insert(next.0) { ring = true; break End::Knot }
                            row.push((next.0, if out == 0 { 1 - next.1 } else { next.1 }));
                            (at, side) = (next.0, 1 - next.1);
                        }
                        _ => break End::Knot,
                    }
                });
            }
            // What somebody said with "in" and "out" stands.
            if ring || row.iter().any(|(c, _)| { let c = &raws[*c]; (0..2).any(|s| self.devs[c.devs[s]].forced(c.hints[s], &c.said[s]).is_some()) }) { continue }
            let dev = |(c, s): (usize, usize)| (&self.devs[raws[c].devs[s]], raws[c].hints[s]);
            let left = match (&ends[0], &ends[1]) {
                (End::Device(a, s), End::Device(b, t)) => {
                    let ((x, hx), (y, hy)) = (dev((*a, *s)), dev((*b, *t)));
                    match (x.feeds(hx) && y.can_take(hy), y.feeds(hy) && x.can_take(hx)) {
                        (true, false) => true,
                        (false, true) => false,
                        (false, false) => continue,
                        // Two that both could: the one that is written behind the panel, else the one farther from the internet, else the later one.
                        _ => match (*s == 1, *t == 1) { (true, false) => false, (false, true) => true, _ => (x.rank(), raws[*a].at) < (y.rank(), raws[*b].at) },
                    }
                }
                (End::Device(a, s), End::Open) => { let (d, h) = dev((*a, *s)); d.feeds(h) }
                (End::Open, End::Device(b, t)) => { let (d, h) = dev((*b, *t)); !d.feeds(h) }
                _ => continue,
            };
            for (c, side) in row { raws[c].turned = (side == 1) == left }
        }
    }

    /// Puts one end of a wire where it belongs. `named`: the first round, for those that say their port.
    fn tip(&mut self, i: usize, side: usize, hint: Option<usize>, said: &str, named: bool, found: &mut Vec<(Problem, Option<Late>)>) {
        let (kind, cable) = (self.wires[i].kind, self.wires[i].cable);
        let [a, b] = [self.wires[i].tips[0].dev, self.wires[i].tips[1].dev];
        // A cord goes into the device, not into one of its ports.
        if kind == Kind::Power && side == 1 { self.wires[i].tips[1].name = "Power cord".into(); return }
        let gives = match kind { Kind::Power => !self.devs[a].outlets.is_empty(), Kind::Network => self.devs[a].can_give(None) };
        if !gives {
            if named { self.wires[i].tips[side].name = if kind == Kind::Power { "Power cord" } else { "Network port" }.into() }
            return;
        }
        if said.is_empty() == named { return }
        let me = if side == 0 { a } else { b };
        let d = &self.devs[me];
        let mut problem = |text: String, socket: &str, late: Option<Late>| found.push((Problem { text, full: d.full.clone(), socket: socket.into(), kind: kind.code().into(), cable: Some(cable), soft: false }, late));
        let holes = d.holes(kind);
        let hint = if d.panel() { hint.map(|h| h / 2 * 2 + 1 - side) } else { hint };
        let hole = if named {
            if hint.is_none() {
                problem(String::new(), "", Some(Late::Gone { wire: i, side, said: said.into() }));
                let (n, numbered) = asked(said);
                self.wires[i].tips[side].name = if numbered { format!("{} {n}", if kind == Kind::Power { "Outlet" } else { "Port" }) } else { said.trim().into() };
                return;
            }
            hint
        } else {
            let free = |h: &Hole| h.wire.is_none();
            if d.panel() {
                (0..holes.len() / 2).filter(|n| free(&holes[n * 2]) && free(&holes[n * 2 + 1])).min_by_key(|n| (!holes[n * 2].label.is_empty(), *n)).map(|n| n * 2 + 1 - side)
            } else if side == 0 {
                let wants = kind == Kind::Network && (self.devs[b].needs || self.devs[b].mostly);
                holes.iter().enumerate().filter(|(_, h)| free(h) && h.way != "in").min_by_key(|(n, h)| (!h.label.is_empty(), wants && h.poe != Some(true), h.sfp, *n)).map(|x| x.0)
            } else if holes.len() == 1 { Some(0) } else {
                // Where the internet comes in, else the last one: that is where the uplink of a switch goes.
                let last = holes.iter().enumerate().filter(|(_, h)| free(h) && h.way == "").max_by_key(|(n, h)| (h.label.is_empty(), number(&h.write), !h.sfp, *n)).map(|x| x.0);
                holes.iter().position(|h| free(h) && h.way == "in").or(last)
            }
        };
        let Some(h) = hole else { let other = if side == 0 { b } else { a }; problem(format!("{} has no free {} for {}", self.gear_name(me), kind.hole(), self.said(other, &d.room)), "", None); return };
        let name = holes[h].name.clone();
        let first = holes[h].wire;
        if let Some(f) = first.filter(|f| *f != i) {
            problem(String::new(), &name, Some(Late::Two { wires: [f, i], side, hole: h }));
        } else { self.devs[me].holes_mut(kind)[h].wire = Some(i) }
        self.wires[i].tips[side] = Tip { dev: me, hole: Some(h), held: first.is_none(), name };
    }

    /// The sentences that name what is at the other end of a cable.
    fn late(&self, l: Late) -> String {
        match l {
            Late::Gone { wire, side, said } => {
                let w = &self.wires[wire];
                let (me, d) = (w.tips[side].dev, &self.devs[w.tips[side].dev]);
                let far = self.far(wire, side);
                let who = self.place(&far.tip, self.wires[far.wire].kind, &d.room);
                let ((n, _), all, gear, hole) = (asked(&said), d.list(w.kind), self.gear_name(me), w.kind.hole());
                // More than there are: mostly it has fewer now, and what was on them wants another place.
                match (n.parse::<usize>(), all.parse::<usize>()) { (Ok(x), Ok(most)) if x > most => format!("{who} is on {hole} {x} of {gear}, and it has only {most}"), _ => { let who = if far.tip.hole.is_some() && who.starts_with("Port ") { format!("p{}", &who[1..]) } else { who }; format!("{gear} has no {hole} {n} for {who}. It has {all}") } }
            }
            Late::Two { wires, side, hole } => {
                let me = self.wires[wires[1]].tips[side].dev;
                let d = &self.devs[me];
                let who = wires.map(|w| { let t = &self.wires[w].tips; let o = if w == wires[1] { 1 - side } else if t[0].dev == me && !(t[1].dev == me && t[1].hole == Some(hole)) { 1 } else { 0 }; self.place(&t[o], self.wires[w].kind, &d.room) });
                format!("{} of {} has two cables{}: {} and {}. Move one of them", d.holes(self.wires[wires[1]].kind)[hole].whole, self.gear_name(me), if !d.panel() { "" } else if side == 0 { " that go out" } else { " that come in" }, who[0], who[1])
            }
        }
    }
    /// It goes to a port or an outlet that is not there, or found none that was free: what is at its other end has nothing.
    fn adrift(&self, w: &Wire) -> bool { let g = &self.devs[w.tips[0].dev]; w.tips[0].hole.is_none() && match w.kind { Kind::Power => !g.outlets.is_empty(), Kind::Network => g.can_give(None) } }

    /// Everything that is wrong with cables that have their places.
    fn look_through(&mut self) {
        let mut out = vec![];
        let feeds = |d: usize| self.wires.iter().any(|w| w.kind == Kind::Power && w.tips[0].dev == d && w.tips[1].dev != d && hands(self.devs[w.tips[1].dev].role));
        let cord = |d: usize| self.wires.iter().any(|w| w.kind == Kind::Power && w.tips[1].dev == d);
        let mut edges: Vec<(usize, usize)> = vec![];
        let mut rings = HashSet::new();
        for (i, w) in self.wires.iter().enumerate() {
            let [from, to] = &w.tips;
            let (a, b) = (from.dev, to.dev);
            let (g, t) = (&self.devs[a], &self.devs[b]);
            let mut problem = |text: String, soft: bool| out.push(Problem { text, full: g.full.clone(), socket: if from.hole.is_some() { from.name.clone() } else { String::new() }, kind: w.kind.code().into(), cable: Some(w.cable), soft });
            // From one port of a panel to another one is odd, but no harm.
            if a == b && !(g.panel() && from.hole.map(|h| h / 2) != to.hole.map(|h| h / 2)) { problem(match w.kind { Kind::Power => format!("{} is plugged into itself. It gets no power that way", self.gear_name(a)), Kind::Network => format!("Both ends of this cable are on {}. That is a loop, and it can stop the whole network", self.gear_name(a)) }, false); continue }
            match w.kind {
                Kind::Power if g.outlets.is_empty() => problem(format!("{} and {}: neither of them has an outlet to give. A power cable begins at a WattBox, a power strip or a battery", self.said(a, ""), self.said(b, "")), false),
                Kind::Network if !g.can_give(None) => problem(format!("{} and {}: neither of them has a port to give. A network cable begins at a switch, a router or a modem", self.said(a, ""), self.said(b, "")), false),
                Kind::Power => {
                    if !t.outlets.is_empty() {
                        // From where it goes in, along the cables, back to where it comes from.
                        if let Some(ring) = path(&edges, b, a) {
                            let names: Vec<String> = ring.iter().map(|d| self.gear_name(*d)).collect();
                            let (last, first) = names.split_last().expect("two at least");
                            problem(format!("{} and {last} feed each other. One of them has to go into the wall", first.join(", ")), false);
                        }
                        edges.push((a, b));
                    }
                    let network = hands(t.role) || t.role == "power" && feeds(b);
                    if network && w.note.is_empty() && from.hole.is_some() { problem(format!("{} feeds {}. Switched off from far away, nobody could switch it on again. Write a note on it", from.name, self.said(b, &g.room)), true) }
                }
                Kind::Network => {
                    let f = self.far(i, 0);
                    if !g.panel() && !f.via.is_empty() && f.tip.dev == a {
                        let name = |t: &Tip| t.hole.map_or_else(|| t.name.clone(), |h| low(&g.ports[h]));
                        let mut first = name(from);
                        if first.starts_with("port ") { first.replace_range(..1, "P") }
                        problem(format!("{first} and {} of {} are joined through {}. That is a loop, and it can stop the whole network", name(&f.tip), self.gear_name(a), and(&f.via)), false);
                    }
                    if f.ring && g.panel() && rings.insert(f.wires.iter().copied().min()) { problem(format!("The cables of {} go round in a ring, and nothing feeds them", and(&f.via)), false) }
                    if !t.needs || cord(b) { continue }
                    // The port where the cable begins has to give it, also through a panel.
                    let start = self.far(i, 1);
                    let (g, w) = (&self.devs[start.tip.dev], &self.wires[start.wire]);
                    let Some(h) = start.tip.hole.filter(|_| !g.panel()) else { continue };
                    let port = low(&g.ports[h]);
                    let mut problem = |text: String, soft: bool| out.push(Problem { text, full: g.full.clone(), socket: start.tip.name.clone(), kind: w.kind.code().into(), cable: Some(w.cable), soft });
                    match g.ports[h].poe {
                        Some(true) => {}
                        Some(false) => problem(format!("{} gets no power: {port} of {} does not give any. Use a port with PoE, or an outlet", self.said(b, &g.room), self.gear_name(start.tip.dev)), false),
                        None => problem(format!("Nobody knows yet whether {port} of {} gives power. {} needs it", self.gear_name(start.tip.dev), self.said(b, &g.room)), true),
                    }
                }
            }
        }
        self.twice(&mut out);
        self.wrong.extend(out);
        self.wrong.sort_by_key(|p| p.soft);
    }

    /// Two switches with more than one cable between them, also through a patch panel. Some are set up for that, so it is only worth a look.
    fn twice(&self, out: &mut Vec<Problem>) {
        // The two devices, and each cable between them with its port on the first one.
        let mut pairs: Vec<([usize; 2], Vec<(usize, usize)>)> = vec![];
        let joins = |t: &Tip| t.hole.filter(|h| matches!(self.devs[t.dev].role, "switch" | "router") && self.devs[t.dev].ports[*h].way != "in");
        for (i, w) in self.wires.iter().enumerate().filter(|(_, w)| w.kind == Kind::Network) {
            let (a, b) = (&w.tips[0], self.far(i, 0).tip);
            let (Some(x), Some(y)) = (joins(a), joins(&b)) else { continue };
            if a.dev == b.dev { continue }
            match pairs.iter_mut().find(|p| p.0 == [a.dev, b.dev] || p.0 == [b.dev, a.dev]) { Some(p) => { let h = if p.0[0] == a.dev { x } else { y }; p.1.push((w.cable, h)) } None => pairs.push(([a.dev, b.dev], vec![(w.cable, x)])) }
        }
        for ([a, b], all) in pairs.into_iter().filter(|p| p.1.len() > 1) {
            let (g, last) = (&self.devs[a], all[all.len() - 1]);
            let (one, two, ports) = (self.gear_name(a), self.gear_name(b), and(&all.iter().map(|(_, h)| low(&g.ports[*h])).collect::<Vec<_>>()));
            out.push(Problem { text: format!("{one} and {two} have {} cables between them, on {ports} of {one}. That is a loop, unless they are set up as one link", if all.len() == 2 { "two".into() } else { all.len().to_string() }), full: g.full.clone(), socket: g.ports[last.1].name.clone(), kind: Kind::Network.code().into(), cable: Some(last.0), soft: true });
        }
    }

    /// Follows a wire from one of its sides to the other, and on through every patch panel, until something is none or
    /// there is nothing behind it.
    fn far(&self, wire: usize, side: usize) -> Far {
        let (mut w, mut side) = (wire, side);
        let mut f = Far { tip: Tip::default(), wire, via: vec![], open: None, ring: false, wires: vec![wire] };
        loop {
            let t = &self.wires[w].tips[1 - side];
            let d = &self.devs[t.dev];
            (f.tip, f.wire) = (t.clone(), w);
            let Some(h) = t.hole.filter(|_| self.wires[w].kind == Kind::Network && d.panel()) else { return f };
            let me = format!("{} {}", self.gear_name(t.dev), d.ports[h].write);
            let Some(next) = d.ports[h ^ 1].wire else { f.open = Some(me); return f };
            f.via.push(me);
            if f.wires.contains(&next) { f.ring = true; return f }
            f.wires.push(next);
            // It goes on at the other side of the panel: out, when it came in.
            (w, side) = (next, (h ^ 1) % 2 ^ 1);
        }
    }
    /// What is on this side of a wire, for people: what is at the very end of it, and the way there.
    fn on(&self, wire: usize, side: usize) -> String {
        let f = self.far(wire, side);
        let near = &self.devs[self.wires[wire].tips[side].dev].room;
        let through = if f.via.is_empty() { String::new() } else { format!(", through {}", and(&f.via)) };
        if let Some(p) = f.open { return format!("{p}{through}, {}", if side == 0 { "with nothing behind it yet" } else { "which nothing feeds yet" }) }
        format!("{}{through}", self.place(&f.tip, self.wires[f.wire].kind, near))
    }
    /// "LAN 2 of Router", "Outlet 3 of WattBox", or the device alone when it has only one place for this.
    fn place(&self, t: &Tip, kind: Kind, near: &str) -> String {
        let d = &self.devs[t.dev];
        let name = if !d.role.is_empty() && d.role != "access point" && !d.room.eq_ignore_ascii_case(near) { self.gear_name(t.dev) } else { self.said(t.dev, near) };
        let only = |h: &Hole| h.write.is_empty() || d.role.is_empty() && h.way == "in" && d.holes(kind).iter().filter(|x| x.way == "in").count() == 1;
        match t.hole {
            Some(h) if only(&d.holes(kind)[h]) => name,
            Some(h) => format!("{} of {name}", d.holes(kind)[h].whole),
            None if ["", "Power cord", "Network port"].contains(&t.name.as_str()) => name,
            None => format!("{} of {name}", t.name),
        }
    }
    /// Where a device has its network and its power from: "Port 8 of Switch, through Patch Panel 12", "Outlet 3 of WattBox".
    pub fn plugged(&self, full: &str) -> [String; 2] {
        let Some(&i) = self.by.get(full).filter(|i| !self.devs[**i].panel()) else { return Default::default() };
        let at = |k: Kind, side: usize| self.wires.iter().enumerate().filter(|(_, w)| w.kind == k && w.tips[side].dev == i).map(|(n, _)| self.on(n, side)).collect::<Vec<_>>();
        let mut net = at(Kind::Network, 1);
        if net.is_empty() && self.devs[i].ports.len() < 2 && self.devs[i].role != "modem" { net = at(Kind::Network, 0) }
        [and(&net), and(&at(Kind::Power, 1))]
    }
    /// What goes off and on with a device: itself, what hangs on its outlets, and what has its power from its ports.
    fn restarts(&self, start: usize) -> Vec<usize> {
        let open: HashSet<usize> = self.waiting().into_iter().filter(|w| w.kind == Kind::Power && !w.rest).map(|w| w.dev).collect();
        let (mut out, mut next) = (vec![], vec![start]);
        while let Some(d) = next.pop() {
            if out.contains(&d) { continue }
            out.push(d);
            let me = &self.devs[d];
            if me.battery { continue }
            let mut more: Vec<usize> = me.outlets.iter().filter_map(|h| h.wire).map(|w| self.wires[w].tips[1].dev).collect();
            for (h, w) in me.ports.iter().filter_map(|h| Some((h, h.wire?))).filter(|(_, w)| self.wires[*w].tips[0].dev == d) {
                let t = self.far(w, 0).tip.dev;
                let x = &self.devs[t];
                // Without a cord of its own, and nobody misses one.
                let bare = !open.contains(&t) && !self.wires.iter().any(|w| w.kind == Kind::Power && w.tips[1].dev == t);
                if !x.panel() && bare && (x.needs && h.poe != Some(false) || (x.can || x.mostly) && h.poe == Some(true)) { more.push(t) }
            }
            next.extend(more.into_iter().rev());
        }
        out
    }

    /// Every device and kind that has no cable: which, whether it would be missed.
    fn waiting(&self) -> Vec<Wait> {
        let gives: Vec<&Dev> = self.devs.iter().filter(|d| !d.outlets.is_empty()).collect();
        let mut v = vec![];
        for (i, d) in self.devs.iter().enumerate().filter(|(_, d)| d.real && !d.panel()) {
            let ours = |k: Kind| self.wires.iter().enumerate().filter(move |(_, w)| w.kind == k);
            let lost = |k: Kind| ours(k).find(|(_, w)| w.tips[1].dev == i && self.adrift(w)).map(|x| x.0);
            let comes: Vec<usize> = ours(Kind::Network).filter(|(_, w)| !(w.tips[1].dev == i && self.adrift(w))).filter(|(_, w)| w.tips[1].dev == i || d.ports.len() < 2 && w.tips[0].dev == i).map(|x| x.0).collect();
            if d.role != "modem" {
                // On a panel already: only the patch cord is missing.
                let open = |w: &usize| {
                    if self.wires[*w].tips[1].dev != i { return None }
                    let f = self.far(*w, 1);
                    // Its patch cord is there, and goes to a port that is not.
                    let cord = Some(f.wire).filter(|x| x != w && self.adrift(&self.wires[*x]));
                    let t = if cord.is_some() { &self.wires[f.wire].tips[1] } else { f.open.as_ref()?; &f.tip };
                    Some(((t.dev, t.hole?), cord))
                };
                if comes.is_empty() { let lost = lost(Kind::Network); v.push(Wait { dev: i, kind: Kind::Network, rest: !(self.awake && d.missed) && lost.is_none(), panel: None, lost }) }
                else if comes.iter().all(|w| open(w).is_some()) { let (panel, lost) = open(&comes[0]).unzip(); v.push(Wait { dev: i, kind: Kind::Network, rest: false, panel, lost: lost.flatten() }) }
            }
            if d.role != "power" && !d.needs && !ours(Kind::Power).any(|(_, w)| w.tips.iter().any(|t| t.dev == i) && !self.adrift(w)) {
                let near = gives.iter().any(|g| g.rack.is_some() && g.rack == d.rack || g.room.eq_ignore_ascii_case(&d.room));
                let lost = lost(Kind::Power);
                v.push(Wait { dev: i, kind: Kind::Power, rest: !(self.awake && near && (d.fits || !d.role.is_empty())) && lost.is_none(), panel: None, lost });
            }
        }
        v.sort_by_key(|x| self.devs[x.dev].order);
        v
    }

    /// Where a network or power cable can begin or stop on a device.
    pub fn ends(&self) -> Vec<(String, Vec<Plug>)> {
        if !self.awake { return vec![] }
        let waits: HashSet<(usize, Kind)> = self.waiting().into_iter().filter(|w| !w.rest && w.panel.is_none()).map(|w| (w.dev, w.kind)).collect();
        self.devs.iter().enumerate().filter_map(|(i, d)| {
            let plug = |name: &str, write: &str, gives: bool, kind: Kind, free: bool| Plug { name: name.into(), gives, kinds: vec![kind.code().into()], free, one: true, button: None, steps: false, write: write.into() };
            let ours = |k: Kind, sides: &[usize]| self.wires.iter().any(|w| w.kind == k && sides.iter().any(|s| w.tips[*s].dev == i));
            let mut v = vec![];
            let lone = d.ports.len() == 1 && d.role != "modem";
            for h in &d.ports {
                if lone && !waits.contains(&(i, Kind::Network)) && !ours(Kind::Network, &[0, 1]) { continue }
                let gives = match h.wire { _ if d.panel() => h.way == "out", Some(w) => self.wires[w].tips[0].dev == i && self.devs[i].can_give(None), None => h.way != "in" };
                v.push(plug(&h.name, &h.write, gives, Kind::Network, h.wire.is_none()));
            }
            for h in &d.outlets { v.push(plug(&h.name, &h.write, true, Kind::Power, h.wire.is_none())) }
            // A switch takes its uplink on any port: until there is one, this stands for it.
            if d.ports.len() > 1 && !d.ports.iter().any(|h| h.way == "in") && d.role != "modem" && !ours(Kind::Network, &[1]) { v.push(plug("Uplink", "", false, Kind::Network, true)) }
            let cord = ours(Kind::Power, &[1]);
            if cord || waits.contains(&(i, Kind::Power)) { v.push(plug("Power cord", "", false, Kind::Power, !cord)) }
            (!v.is_empty()).then(|| (d.full.clone(), v))
        }).collect()
    }

    /// The label that the program makes for the end of a wire. Going out it says what is at the very end, through any
    /// patch panel; coming back it says the next place.
    fn made(&self, wire: usize, side: usize, no: &dyn Fn(&str) -> String) -> String {
        let w = &self.wires[wire];
        let t = if side == 0 { self.far(wire, 0).tip } else { w.tips[0].clone() };
        let d = &self.devs[t.dev];
        let place = (hands(d.role) || d.panel()) && w.kind == Kind::Network || side == 1 && !t.name.is_empty() && !d.holes(w.kind).is_empty();
        if place { spot(&no(&d.full), &match t.hole { Some(h) => d.holes(w.kind)[h].write.clone(), None => t.name.trim_start_matches("Port ").trim_start_matches("Outlet ").into() }) } else { tag(&no(&d.full), &d.name, &d.room, &self.devs[w.tips[side].dev].room) }
    }
    /// What is written at the two ends of a cable: at `from`, at `to`.
    pub fn labels(&self, cable: usize, no: &dyn Fn(&str) -> String) -> Option<(Vec<String>, String)> {
        let i = self.wires.iter().position(|w| w.cable == cable)?;
        let w = &self.wires[i];
        Some(([0, 1].map(|s| if w.typed[s].is_empty() { self.made(i, s, no) } else { w.typed[s].clone() }).into(), w.note.clone()))
    }

    /// What is on the two ends of a cable, in words: at `from`, at `to`.
    pub fn both(&self, cable: usize) -> Vec<String> { self.wires.iter().position(|w| w.cable == cable).map_or(vec![], |i| vec![self.on(i, 0), self.on(i, 1)]) }

    fn other(&self, t: &Tip, kind: Kind, no: &dyn Fn(&str) -> String) -> Other {
        let o = &self.devs[t.dev];
        Other { full: o.full.clone(), name: o.name.clone(), room: o.room.clone(), number: no(&o.full), icon: o.icon.clone(), end: match t.hole { Some(h) if o.panel() => o.holes(kind)[h].whole.clone(), _ => t.name.clone() } }
    }
    /// All of it. `no`: the number of a device on the papers. `wire`: the number of one of the plan's cables.
    pub fn told(&self, no: &dyn Fn(&str) -> String, wire: &dyn Fn(usize) -> String) -> Ports {
        let waiting = self.waiting().into_iter().map(|w| {
            let (d, k) = (&self.devs[w.dev], w.kind);
            let on = |sep: &str, name: &dyn Fn(usize) -> String| w.panel.map_or(String::new(), |(p, h)| format!("{}{sep}{}", name(p), self.devs[p].ports[h].write));
            Waiting { full: d.full.clone(), name: d.name.clone(), room: d.room.clone(), number: no(&d.full), icon: d.icon.clone(), kind: k.code().into(), poe: match k { Kind::Network if d.needs => "needs", Kind::Network if d.can => "can", _ => "" }.into(), rest: w.rest, cable: w.lost.map(|l| self.wires[l].cable), was: w.lost.map_or(String::new(), |l| { let t = &self.wires[l].tips[0]; let n = t.name.as_str(); if n.is_empty() { self.gear_name(t.dev) } else { format!("{} of {}", if n.starts_with("Port ") || n.starts_with("Outlet ") { n.to_lowercase() } else { n.into() }, self.gear_name(t.dev)) } }), panel: on(":", &|p| self.devs[p].full.clone()), panel_says: on(" ", &|p| self.gear_name(p)) }
        }).collect();
        if !self.awake { return Ports { waiting, ..Ports::default() } }
        let mut gear: Vec<(usize, &Dev)> = self.devs.iter().enumerate().filter(|(_, d)| d.real && d.gear()).collect();
        gear.sort_by_key(|(_, d)| (["modem", "router", "switch", PANEL, "power", "", "access point"].iter().position(|r| *r == d.role), d.order));
        let gear = gear.into_iter().map(|(i, d)| {
            let sockets: Vec<Socket> = [Kind::Network, Kind::Power].into_iter().flat_map(|k| d.holes(k).iter().enumerate().map(move |(n, h)| (k, n, h))).map(|(kind, n, h)| {
                let mut s = Socket { name: h.name.clone(), write: h.write.clone(), short: h.write.clone(), kind: kind.code().into(), way: h.way.into(), poe: h.poe == Some(true), sfp: h.sfp, free: h.wire.is_none(), text: h.label.clone(), label: h.label.clone(), typed: !h.label.is_empty(), ..Socket::default() };
                let Some(at) = h.wire else { return s };
                let w = &self.wires[at];
                let side = (w.tips[0].dev != i || w.tips[0].hole != Some(n)) as usize;
                (s.cable, s.wire, s.from, s.note) = (Some(w.cable), wire(w.cable), side == 0, w.note.clone());
                let far = self.far(at, side);
                (s.to, s.far, s.via, s.says) = (self.other(&w.tips[1 - side], kind, no), self.other(&far.tip, kind, no), far.via, self.on(at, side));
                if kind == Kind::Power && side == 0 { s.restarts = self.restarts(w.tips[1].dev).into_iter().map(|d| self.devs[d].full.clone()).collect() }
                s.text = self.made(at, side, no);
                (s.typed, s.typed_there) = (!w.typed[side].is_empty(), !w.typed[1 - side].is_empty());
                s.label = if s.typed { w.typed[side].clone() } else { s.text.clone() };
                s.label_there = if s.typed_there { w.typed[1 - side].clone() } else { self.made(at, 1 - side, no) };
                // What is wrong before what is only worth a look: they stand in that order.
                if let Some(p) = self.wrong.iter().find(|p| p.full == d.full && p.socket == h.name && p.kind == s.kind || p.cable == s.cable && p.kind == s.kind) { (s.problem, s.soft) = (p.text.clone(), p.soft) }
                s
            }).collect();
            // A port of a panel is free when nothing is on either side of it.
            let free = |k: Kind| if d.panel() { d.ports.chunks(2).filter(|p| k == Kind::Network && p.iter().all(|h| h.wire.is_none())).count() } else { sockets.iter().filter(|s| s.free && s.kind == k.code()).count() };
            Gear { full: d.full.clone(), name: d.name.clone(), room: d.room.clone(), number: no(&d.full), icon: d.icon.clone(), role: d.role.into(), model: d.model.clone(), ports: d.count(Kind::Network), outlets: d.count(Kind::Power), free_ports: free(Kind::Network), free_outlets: free(Kind::Power), guess_ports: d.guess_ports, guess_outlets: d.guess_outlets, gives_poe: d.gives.into(), guess_poe: d.guess_poe, sockets }
        }).collect();
        // Pages for it, when the plan has a cable of the kind or says something of it itself.
        let papers = [Kind::Network, Kind::Power].into_iter().filter(|k| self.wires.iter().any(|w| w.kind == *k) || self.devs.iter().any(|d| d.says[(*k == Kind::Power) as usize])).map(|k| k.code().to_string()).collect();
        Ports { gear, waiting, problems: self.wrong.clone(), papers }
    }
    /// What is wrong in sentences, then what is only worth a look.
    pub fn sentences(&self) -> Vec<String> { self.wrong.iter().map(|p| p.text.clone()).collect() }
}

/// "port 5" inside a sentence; a name stays as it is.
fn low(h: &Hole) -> String { if h.write.is_empty() || number(&h.write) { h.name.to_lowercase() } else { h.name.clone() } }
/// The way from one to another along these cables, both ends with it.
fn path(edges: &[(usize, usize)], from: usize, to: usize) -> Option<Vec<usize>> {
    let (mut ways, mut seen) = (vec![vec![from]], HashSet::from([from]));
    while let Some(w) = ways.pop() {
        let at = *w.last()?;
        if at == to { return Some(w) }
        for (_, b) in edges.iter().filter(|e| e.0 == at) { if seen.insert(*b) { ways.push(w.iter().copied().chain([*b]).collect()) } }
    }
    None
}

// ------------------------------------------------------------------ labels

/// "SW1-5".
fn spot(no: &str, port: &str) -> String { let p: String = port.split_whitespace().collect(); if p.is_empty() { no.into() } else { format!("{no}-{p}") } }
/// The words that a number says already.
const SAYS: [(&str, &[&str]); 21] = [
    ("L", &["light", "lights", "lamp"]), ("K", &["keypad"]), ("TS", &["touch screen", "touchscreen"]), ("RC", &["remote"]), ("TV", &["tv", "television"]), ("PJ", &["projector"]), ("SP", &["speakers", "speaker"]), ("SH", &["shades", "shade", "blinds", "blind"]),
    ("T", &["thermostat"]), ("F", &["fan"]), ("FP", &["fireplace"]), ("CAM", &["camera"]), ("DS", &["doorbell", "door station", "doorstation"]), ("DL", &["door lock", "lock"]), ("GD", &["garage door"]), ("SN", &["sensor"]), ("AP", &["access point"]),
    ("SW", &["network", "switch"]), ("RT", &["router"]), ("PW", &["wattbox", "power", "strip"]), ("PP", &["patch", "panel"]),
];
/// "AP1 Office", "N1 Controller", "TV1 Living Room 2": the number, and the name without what the number says already.
/// When nothing is left of the name the room says more, but not in that same room: "RT1 Router".
fn tag(no: &str, name: &str, room: &str, near: &str) -> String {
    let letters: String = no.chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_uppercase();
    let mut left: Vec<&str> = name.split_whitespace().collect();
    for phrase in SAYS.iter().find(|s| s.0 == letters).map_or(&[][..], |s| s.1) {
        let p: Vec<&str> = phrase.split(' ').collect();
        while let Some(i) = left.windows(p.len()).position(|w| w.iter().zip(&p).all(|(a, b)| a.eq_ignore_ascii_case(b))) { left.drain(i..i + p.len()); }
    }
    let mut all: Vec<&str> = if left.iter().all(|w| plain(w).is_empty() || number(w)) { if room.eq_ignore_ascii_case(near) { name.split_whitespace().collect() } else { room.split_whitespace().chain(left).collect() } } else { left };
    if !no.is_empty() { all.insert(0, no) }
    let mut out = String::new();
    for w in all {
        let more = if out.is_empty() { w.to_string() } else { format!("{out} {w}") };
        if more.chars().count() > LONG { if out.is_empty() || out == no { out = more.chars().take(LONG).collect::<String>().trim_end().into() } break }
        out = more;
    }
    out
}

// ------------------------------------------------------------------ filling them

/// Everything that stands in a rack, by its whole name: which rack, and the room of that.
fn standing(plan: &Value) -> HashMap<String, (usize, String)> {
    let n = crate::look::Names::new(plan);
    let mut all = HashMap::new();
    for (i, r) in list(&plan["racks"]).iter().enumerate() { for g in list(&r["gear"]) { for d in g["device"].as_str().map(str::to_string).into_iter().chain(list(&g["holds"]).iter().map(say)) { if let Some(f) = n.full(&d, "") { all.entry(f.to_string()).or_insert_with(|| (i, st(r, "room"))); } } } }
    all
}
/// Something with free ports, while it is being filled.
struct Bank<'a> { gear: &'a Gear, free: Vec<bool> }
impl Bank<'_> {
    fn find(&self, k: Kind, fits: impl Fn(&Socket) -> bool) -> Vec<usize> { self.gear.sockets.iter().enumerate().filter(|(i, s)| self.free[*i] && s.kind == k.code() && fits(s)).map(|x| x.0).collect() }
    /// The lowest one that gives. What is no socket for a plug stays for the uplinks.
    fn gives(&self, k: Kind, sfp: bool) -> Vec<usize> { self.find(k, |s| s.way != "in" && (sfp || !s.sfp)) }
    /// Where its own network comes in.
    fn takes(&self) -> Option<usize> { self.find(Kind::Network, |s| s.way == "in").first().copied().or_else(|| self.find(Kind::Network, |s| s.way.is_empty()).into_iter().max_by_key(|i| (number(&self.gear.sockets[*i].write), !self.gear.sockets[*i].sfp, *i))) }
}
struct Filling<'a> { banks: Vec<Bank<'a>>, new: Vec<Value>, /** Cables that are there and get another place: which of the plan's, and their ends. */ again: Vec<(usize, Value)>, out: Filled, /** Panels without a free port: which, what goes past them, to what. */ past: Vec<(String, String, String)>, /** What stands in a rack: which rack, and its room. */ racks: HashMap<String, (usize, String)> }
impl Filling<'_> {
    fn bank(&self, full: &str) -> Option<usize> { self.banks.iter().position(|b| b.gear.full == full) }
    /// Where something stands: a receiver that is heard in the theater may be in the rack.
    fn stands(&self, full: &str, room: &str) -> String { self.racks.get(full).map(|r| r.1.clone()).filter(|r| !r.is_empty()).unwrap_or_else(|| room.into()).to_lowercase() }
    /// The patch panels beside this one, when the device stands somewhere else.
    fn panels(&self, giver: usize, w: &Waiting) -> Vec<usize> {
        let g = self.banks[giver].gear;
        let (here, rack) = (self.stands(&g.full, &g.room), |full: &str| self.racks.get(full).map(|r| r.0));
        if !matches!(g.role.as_str(), "router" | "switch") || here == self.stands(&w.full, &w.room) || rack(&g.full).is_some() && rack(&g.full) == rack(&w.full) { return vec![] }
        self.banks.iter().enumerate().filter(|(_, b)| b.gear.role == PANEL && self.stands(&b.gear.full, &b.gear.room) == here).map(|x| x.0).collect()
    }
    /// The other side of a panel port that one of these comes in at, while nothing is behind it.
    fn behind(&self, gear: &[usize]) -> Option<(usize, usize)> {
        gear.iter().flat_map(|m| &self.banks[*m].gear.sockets).filter(|s| s.from && s.kind == Kind::Network.code()).find_map(|s| {
            let p = self.bank(&s.far.full).filter(|p| self.banks[*p].gear.role == PANEL)?;
            Some((p, self.banks[p].gear.sockets.iter().position(|x| x.name == format!("{} out", s.far.end)).filter(|i| self.banks[p].free[*i])?))
        })
    }
    fn plug(&mut self, kind: Kind, giver: usize, at: usize, w: &Waiting) {
        let (g, s) = (self.banks[giver].gear, &self.banks[giver].gear.sockets[at]);
        let bank = self.bank(&w.full);
        let role = bank.map_or("", |b| self.banks[b].gear.role.as_str());
        let with = |full: &str, port: &str| if port.is_empty() { full.to_string() } else { format!("{full}:{port}") };
        let end = |g: &Gear, s: &Socket| if g.role == PANEL { if number(&s.write) { format!("port {}", s.write) } else { s.write.clone() } } else if s.write.is_empty() || number(&s.write) { s.name.to_lowercase() } else { s.name.clone() };
        let (from, back) = (with(&g.full, &s.write), spot(&g.number, &s.write));
        let says = format!("{} on {} of {}", brief(&w.room, &w.name, &g.room), end(g, s), g.name);
        let mine = |port: &str, near: &str| if kind == Kind::Network && hands(role) { spot(&w.number, port) } else { tag(&w.number, &w.name, &w.room, near) };
        let net = kind.word().to_string();
        self.banks[giver].free[at] = false;
        // It has a cable, whose port is gone: that one is plugged in again, with its number, its label and its note.
        if let Some(i) = w.cable {
            let port = bank.and_then(|b| self.banks[b].gear.sockets.iter().find(|s| s.cable == Some(i) && !s.from)).map_or(String::new(), |s| s.write.clone());
            let to = if w.panel.is_empty() { with(&w.full, &port) } else { w.panel.clone() };
            self.again.push((i, json!({ "from": from, "to": to, "kind": net })));
            self.out.plugged.push(Plugged { from, to, kind: net, says, labels: vec![mine(&port, &g.room), back] });
            return;
        }
        // It is on a panel already: only the patch cord is missing.
        if kind == Kind::Network && !w.panel.is_empty() {
            let port = bank.and_then(|b| self.banks[b].gear.sockets.iter().find(|s| s.cable.is_some() && !s.from && s.kind == kind.code() && w.panel.starts_with(&format!("{}:", s.far.full)))).map_or(String::new(), |s| s.write.clone());
            self.new.push(json!({ "from": from, "to": w.panel, "kind": net }));
            self.out.plugged.push(Plugged { from, to: w.panel.clone(), kind: net, says: format!("{says}, through {}", w.panel_says), labels: vec![mine(&port, &g.room), back] });
            return;
        }
        // A port at the other end too, when it has some.
        let there = if kind == Kind::Network { bank.and_then(|b| Some((b, self.banks[b].takes()?))) } else { None };
        let port = there.map_or(String::new(), |(b, i)| self.banks[b].gear.sockets[i].write.clone());
        if let Some((b, i)) = there { self.banks[b].free[i] = false }
        let to = with(&w.full, &port);
        let panels = if kind == Kind::Network { self.panels(giver, w) } else { vec![] };
        // The lowest port with nothing on either side.
        let hit = panels.iter().find_map(|p| Some((*p, (0..self.banks[*p].free.len()).step_by(2).find(|i| self.banks[*p].free[*i] && self.banks[*p].free[*i + 1])?)));
        if let Some((p, i)) = hit {
            (self.banks[p].free[i], self.banks[p].free[i + 1]) = (false, false);
            let panel = self.banks[p].gear;
            let hole = &panel.sockets[i].write;
            let middle = with(&panel.full, hole);
            self.new.push(json!({ "from": from, "to": middle, "kind": net }));
            self.new.push(json!({ "from": middle, "to": to, "kind": net }));
            self.out.plugged.push(Plugged { from, to: middle.clone(), kind: net.clone(), says: String::new(), labels: vec![mine(&port, &g.room), back] });
            self.out.plugged.push(Plugged { from: middle, to, kind: net, says: format!("{says}, through {} {hole}", panel.name), labels: vec![mine(&port, &panel.room), spot(&panel.number, hole)] });
            return;
        }
        if !panels.is_empty() { self.past.push((and(&panels.iter().map(|p| self.banks[*p].gear.name.clone()).collect::<Vec<_>>()), brief(&w.room, &w.name, &g.room), g.name.clone())) }
        let mut cable = json!({ "from": from, "to": to, "kind": net });
        if kind == Kind::Power && hands(role) { cable["note"] = json!(CAREFUL) }
        self.new.push(cable);
        self.out.plugged.push(Plugged { from, to, kind: net, says, labels: vec![mine(&port, &g.room), back] });
    }
    fn left(&mut self, w: &Waiting, kind: Kind, why: String) { self.out.left.push(Left { device: w.full.clone(), kind: kind.word().into(), why }) }
    fn note(&mut self, text: String) { if !self.out.notes.contains(&text) { self.out.notes.push(text) } }
}
/// "A, B and C".
fn and(v: &[String]) -> String { match v { [] => String::new(), [one] => one.clone(), [first @ .., last] => format!("{} and {last}", first.join(", ")) } }

/// Plugs in what waits: the modem into the router, the router into the main switch, the other switches there too, what
/// is on a patch panel and lacks its patch cord, what needs its power over the cable on ports that give it, then the rest
/// from the top of the rack; and the gear of the rack
/// onto the outlets: modem, router and switches first, for they are what one wants to restart from far away, then from the top down. What stands in another room than the switch goes through the patch panel there. Nothing that is plugged in is moved, and a port with a label stays free.
/// `now`: what `look` answers under `ports` for this plan.
pub fn fill(plan: &mut Value, now: &Ports, what: Option<Kind>) -> Filled {
    let mut f = Filling { banks: now.gear.iter().map(|gear| Bank { gear, free: gear.sockets.iter().map(|s| s.free && !s.typed).collect() }).collect(), new: vec![], again: vec![], out: Filled::default(), past: vec![], racks: standing(plan) };
    let wait = |k: Kind| now.waiting.iter().filter(move |w| !w.rest && w.kind == k.code() && what.is_none_or(|x| x == k)).collect::<Vec<_>>();
    let net = wait(Kind::Network);
    if !net.is_empty() { fill_network(&mut f, plan, net) }
    let power = wait(Kind::Power);
    if !power.is_empty() { fill_power(&mut f, power) }
    for (i, ends) in std::mem::take(&mut f.again) { if let Some(c) = plan["cables"].get_mut(i).and_then(Value::as_object_mut) { for (k, v) in pairs(&ends) { c.insert(k.clone(), v.clone()); } } }
    if !f.new.is_empty() {
        if !plan["cables"].is_array() { plan["cables"] = json!([]) }
        if let Some(all) = plan["cables"].as_array_mut() { all.append(&mut f.new) }
    }
    f.out
}

fn fill_network(f: &mut Filling, plan: &Value, mut wait: Vec<&Waiting>) {
    let of = |f: &Filling, role: &str| f.banks.iter().enumerate().filter(|(_, b)| b.gear.role == role).map(|x| x.0).collect::<Vec<_>>();
    let (modems, routers, switches) = (of(f, "modem"), of(f, "router"), of(f, "switch"));
    let mut take = |full: &str| wait.iter().position(|w| w.full == full).map(|i| wait.remove(i));
    // What feeds a switch: the one at the beginning of them all is the main one.
    let above = |f: &Filling, s: usize| f.banks[s].gear.sockets.iter().find(|x| x.cable.is_some() && !x.from && x.kind == Kind::Network.code()).and_then(|x| f.bank(&x.far.full)).filter(|b| f.banks[*b].gear.role == "switch");
    let main = switches.iter().copied().find(|s| routers.first().is_some_and(|r| f.banks[*r].gear.room.eq_ignore_ascii_case(&f.banks[*s].gear.room))).or(switches.first().copied()).map(|mut s| { for _ in 0..switches.len() { match above(f, s) { Some(up) => s = up, None => break } } s });
    for r in &routers {
        let g = f.banks[*r].gear;
        let Some(w) = take(&g.full) else { continue };
        match modems.iter().find_map(|m| Some((*m, *f.banks[*m].gives(Kind::Network, false).first()?))) {
            Some((m, at)) => f.plug(Kind::Network, m, at, w),
            // The modem stands somewhere else and is on a patch panel: from there.
            None if f.behind(&modems).is_some() => { let (p, at) = f.behind(&modems).expect("asked above"); f.plug(Kind::Network, p, at, w) }
            None if modems.is_empty() => {
                let port = f.banks[*r].takes().map_or("the port for the internet".into(), |i| { let s = &g.sockets[i]; if s.way == "in" { format!("the {} port", s.name) } else { s.name.to_lowercase() } });
                f.note(format!("There is no modem in this plan, so {port} of {} stays free", g.name));
            }
            None => f.left(w, Kind::Network, format!("{} has no free port", f.banks[modems[0]].gear.name)),
        }
    }
    let router = routers.first().copied();
    let lan = |f: &Filling| routers.iter().find_map(|r| Some((*r, *f.banks[*r].gives(Kind::Network, true).first()?)));
    for s in main.into_iter().chain(switches.iter().copied().filter(|s| Some(*s) != main)) {
        let Some(w) = take(&f.banks[s].gear.full) else { continue };
        if w.panel.is_empty() && w.cable.is_none() && f.banks[s].takes().is_none() { f.left(w, Kind::Network, format!("{} has no free port for its uplink", w.name)); continue }
        if Some(s) == main {
            match (lan(f), router) {
                (Some((r, at)), _) => f.plug(Kind::Network, r, at, w),
                (None, Some(r)) => f.left(w, Kind::Network, format!("{} has no free port", f.banks[r].gear.name)),
                _ => f.note(format!("There is no router in this plan, so the network begins at {}", w.name)),
            }
            continue;
        }
        let m = main.expect("one of them is it");
        match f.banks[m].gives(Kind::Network, true).first().copied() { Some(at) => f.plug(Kind::Network, m, at, w), None => f.left(w, Kind::Network, format!("{} has no free port", f.banks[m].gear.name)) }
    }

    // In which order somebody would try them: the one in the same room, the main one, the others.
    let near = |f: &Filling, room: &str| -> Vec<usize> {
        let mut v = if switches.is_empty() { routers.clone() } else { switches.clone() };
        v.sort_by_key(|s| (!f.banks[*s].gear.room.eq_ignore_ascii_case(room), Some(*s) != main));
        v
    };
    let nowhere = |f: &Filling| match main.or(router) { Some(b) => format!("{} has no free port", f.banks[b].gear.name), None => "There is no switch and no router in this plan".into() };
    let device = |full: &str| list(&plan["devices"]).iter().find(|d| format!("{}/{}", st(d, "room"), st(d, "name")) == full);
    let records = |w: &Waiting| device(&w.full).is_some_and(|d| has(&words(&["name", "kind", "model"].map(|k| st(d, k)).join(" ")), &["nvr", "dvr", "recorder"]));
    let rank = |w: &Waiting| if w.poe == "needs" { 0 } else if matches!(w.icon.as_str(), "touchscreen" | "doorstation" | "camera") && !records(w) { 1 } else { 2 };
    let mut order: Vec<&Waiting> = wait;
    // First what is on a patch panel already, in the order of its ports.
    let place = |f: &Filling, w: &Waiting| f.banks.iter().enumerate().find_map(|(b, x)| { let port = w.panel.strip_prefix(&x.gear.full)?.strip_prefix(':')?; Some((b, x.gear.sockets.iter().position(|s| s.write == port)?)) });
    order.sort_by_key(|w| place(f, w).map_or((1, rank(w), 0), |(b, i)| (0, b, i)));
    let (mut none, mut unknown): (Vec<String>, HashMap<String, Vec<String>>) = Default::default();
    for w in order {
        let all = near(f, place(f, w).map_or(w.room.as_str(), |(b, _)| f.banks[b].gear.room.as_str()));
        let pick = |f: &Filling, fits: &dyn Fn(&Gear, &Socket) -> bool| all.iter().find_map(|b| Some((*b, f.banks[*b].gives(Kind::Network, false).into_iter().find(|i| fits(f.banks[*b].gear, &f.banks[*b].gear.sockets[*i]))?)));
        let hit = if rank(w) < 2 { pick(f, &|_, s| s.poe).or_else(|| pick(f, &|g, _| g.gives_poe.is_empty())).or_else(|| pick(f, &|_, _| true)) }
            else { all.iter().find_map(|b| { let v = f.banks[*b].gives(Kind::Network, false); Some((*b, v.iter().copied().find(|i| !f.banks[*b].gear.sockets[*i].poe).or(v.first().copied())?)) }) };
        let Some((b, at)) = hit else { let why = nowhere(f); f.left(w, Kind::Network, why); continue };
        let g = f.banks[b].gear;
        if rank(w) < 2 && !g.sockets[at].poe {
            let name = brief(&w.room, &w.name, "");
            if g.gives_poe.is_empty() { unknown.entry(g.name.clone()).or_default().push(name) } else { none.push(name) }
        }
        f.plug(Kind::Network, b, at, w);
    }
    let many = |n: usize, one: &'static str, more: &'static str| if n == 1 { one } else { more };
    if !none.is_empty() { f.note(format!("No port that gives power was free for {}: {} on a normal port and {} power another way", and(&none), many(none.len(), "it is", "each of them is"), many(none.len(), "needs", "needs its"))) }
    let mut past: Vec<(String, String, Vec<String>)> = vec![];
    for (p, d, s) in std::mem::take(&mut f.past) { match past.iter_mut().find(|x| x.0 == p && x.1 == s) { Some(x) => x.2.push(d), None => past.push((p, s, vec![d])) } }
    for (p, s, v) in past { f.note(format!("{p} {} no free port: {} {} straight to {s}", if p.contains(" and ") { "have" } else { "has" }, and(&v), many(v.len(), "goes", "go"))) }
    let mut unknown: Vec<_> = unknown.into_iter().collect();
    unknown.sort();
    for (s, v) in unknown { f.note(format!("Nobody knows yet whether {s} gives power over the network cable. {} mostly {} it that way", and(&v), many(v.len(), "gets", "get"))) }
}

fn fill_power(f: &mut Filling, mut wait: Vec<&Waiting>) {
    let racks: HashMap<String, usize> = f.racks.iter().map(|(d, r)| (d.clone(), r.0)).collect();
    let mut giving: Vec<usize> = f.banks.iter().enumerate().filter(|(_, b)| b.gear.outlets > 0).map(|x| x.0).collect();
    giving.sort_by_key(|b| !racks.contains_key(&f.banks[*b].gear.full));
    let before = f.new.len();
    let mut full: HashMap<String, String> = HashMap::new();
    let roles: HashMap<&str, &str> = f.banks.iter().map(|b| (b.gear.full.as_str(), b.gear.role.as_str())).collect();
    let first = |d: &str| ["modem", "router", "switch"].iter().position(|r| roles.get(d) == Some(r));
    for b in &giving {
        let g = f.banks[*b].gear;
        let mine = racks.get(&g.full);
        // First modem, router and switches, also one that only stands in the same room. Then the others in the order of
        // the rack, and what is in none after that.
        for pass in 0..3 {
            let fits = |w: &Waiting| {
                let r = racks.get(&w.full);
                let (own, loose) = (mine.is_some() && r == mine, r.is_none() && w.room.eq_ignore_ascii_case(&g.room));
                match pass { 0 => first(&w.full).is_some() && (own || loose), 1 => own, _ => loose }
            };
            let (mut here, rest): (Vec<&Waiting>, Vec<&Waiting>) = wait.into_iter().partition(|w| fits(w));
            wait = rest;
            here.sort_by_key(|w| first(&w.full));
            for w in here {
                match f.banks[*b].gives(Kind::Power, true).first().copied() { Some(at) => f.plug(Kind::Power, *b, at, w), None => { full.entry(w.full.clone()).or_insert_with(|| g.name.clone()); wait.push(w) } }
            }
        }
    }
    for w in wait { let why = full.get(&w.full).map_or("Nothing with outlets stands near it".into(), |g| format!("{g} has no free outlet")); f.left(w, Kind::Power, why) }
    // Which of them feeds which is for a person to say.
    let fed = |g: &Gear| f.banks.iter().any(|b| b.gear.sockets.iter().any(|s| s.kind == Kind::Power.code() && s.from && s.to.full == g.full));
    let alone: Vec<String> = giving.iter().map(|b| f.banks[*b].gear).filter(|g| !fed(g)).map(|g| g.name.clone()).collect();
    if alone.len() > 1 && f.new.len() > before { f.note(format!("{} go into the wall, or one into the other: that is yours to say", and(&alone))) }
}
