//! The answers of the `connections` ops, and what the page makes of them: one [`Line`] per
//! connection point. Only what the page uses is named.
use kit::{Icon, Node};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct TreeReply { pub tree: Vec<Branch>, pub rooms: Vec<Named>, pub totals: Totals }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Named { pub id: i64, pub name: String }
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(default)]
pub struct Totals { pub points: usize, pub bound: usize, pub internal: usize }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Branch { pub id: i64, pub ids: Vec<i64>, pub name: String, pub model: Option<String>, pub kind: String, pub driver: Option<String>, pub points: usize, pub bound: usize, pub children: Vec<Branch> }

/// The project tree as rows, and which row stands for an item id (a device is its driver
/// item and its first proxy together).
#[derive(Default)]
pub struct Project {
    pub rows: Vec<Node>, pub alias: HashMap<i64, i64>, pub open: Vec<i64>, pub first_room: Option<i64>,
    /// The id the other pages know a row by, where it is another one: a device goes by its driver item here and by
    /// its proxy in System Design and Programming.
    pub outside: HashMap<i64, i64>,
    /// Which driver file an item has, by its row.
    pub drivers: HashMap<i64, String>,
    /// A device without connections of its own whose parts have some: these parts.
    pub parts: HashMap<i64, Vec<(i64, String)>>,
}
impl Project {
    /// The id of this item on the other pages.
    pub fn id_outside(&self, id: i64) -> i64 { let id = self.alias.get(&id).copied().unwrap_or(id); self.outside.get(&id).copied().unwrap_or(id) }
    pub fn node(&self, id: i64) -> Option<&Node> { self.rows.iter().find(|n| n.id == id) }
    /// The project, a site, a building or a floor: it has no connections, what stands in it has.
    pub fn is_place(&self, id: i64) -> bool { self.node(id).is_some_and(|n| matches!(n.icon, Icon::Project | Icon::Site | Icon::Building | Icon::Floor)) }
    /// This row and everything under it.
    pub fn under(&self, id: i64) -> std::collections::HashSet<i64> {
        let Some(at) = self.rows.iter().position(|n| n.id == id) else { return Default::default() };
        std::iter::once(id).chain(self.rows[at + 1..].iter().take_while(|n| n.depth > self.rows[at].depth).map(|n| n.id)).collect()
    }
}
impl TreeReply {
    pub fn project(&self) -> Project {
        fn walk(b: &Branch, depth: usize, room: &str, p: &mut Project) {
            let mut n = Node::new(b.id, depth, b.name.clone(), item_icon(&b.kind, b.driver.as_deref())).also(format!("{}{IN}{room}", b.model.as_deref().unwrap_or("")));
            let room = if b.kind == "room" { &b.name } else { room };
            fn below(b: &Branch) -> usize { b.children.iter().map(|c| c.points + below(c)).sum() }
            if b.points > 0 { n.detail = format!("{} of {}", b.bound, b.points) }
            else if matches!(b.kind.as_str(), "device" | "proxy") {
                if below(b) == 0 { n.detail = "none".into(); n.tip = "This driver has no connections".into() } else { p.parts.insert(b.id, b.children.iter().filter(|c| c.points > 0).map(|c| (c.id, c.name.clone())).collect()); }
            }
            if let Some(d) = &b.driver { p.drivers.insert(b.id, d.clone()); }
            n.muted = b.points == 0 && b.children.is_empty();
            n.holds = b.points > 0;
            p.rows.push(n);
            for &i in &b.ids { p.alias.insert(i, b.id); }
            if let Some(&proxy) = b.ids.iter().find(|i| **i != b.id) { p.outside.insert(b.id, proxy); }
            if matches!(b.kind.as_str(), "project" | "site" | "building" | "floor" | "room") { p.open.push(b.id) }
            if b.kind == "room" && b.points > 0 && p.first_room.is_none() { p.first_room = Some(b.id) }
            for c in &b.children { walk(c, depth + 1, room, p) }
        }
        let mut p = Project::default();
        for b in &self.tree { walk(b, 0, "", &mut p) }
        p
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct BindingsReply { pub points: Vec<Point>, pub totals: Totals }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AllReply { pub points: Vec<Point>, pub classes: Vec<ClassCount>, pub totals: Totals }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ClassCount { pub class: String, pub count: usize }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FitsReply { pub point: Point, pub candidates: Vec<Point>, pub rooms: Vec<Named> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RoomsReply { pub columns: Vec<String>, pub rooms: Vec<RoomRow> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RoomRow { pub id: i64, pub name: String, pub path: Vec<String>, pub points: Vec<Point> }

/// A class is a word in a candidate and an object in a point.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Class { Word(String), Full { class: String } }
impl Class { fn name(&self) -> &str { match self { Class::Word(s) | Class::Full { class: s } => s } } }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Point {
    pub device_id: i64, pub node_id: i64, pub device_name: String, pub device_kind: String, pub driver: Option<String>, pub room_id: Option<i64>, pub room: Option<String>,
    pub binding_id: i64, pub name: String, #[serde(rename = "type")] pub kind: i64, pub type_label: String, pub provider: bool,
    pub classes: Vec<Class>, pub offers: Vec<String>, pub bound: Vec<Other>, pub in_use_by: Vec<String>, pub in_use_to: Vec<String>, pub internal: bool, pub connected_here: bool,
    pub load: Option<Load>, pub refused: Option<String>,
}
/// Of a point of a lighting panel: what the light takes, or what the channel of a module has left.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Load { pub watts: i64, /** Only a channel has a circuit. */ pub circuit: Option<i64>, pub available: Option<i64>, pub available_dimming: Option<i64>, pub dimming_module: Option<bool>, pub arc_fault: bool }
/// The other end of a connection.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Other { pub device_id: i64, pub node_id: i64, pub binding_id: i64, pub label: String, pub device_name: String, pub room: Option<String>, /** The device, and its jack when it has several: for a narrow cell. */ pub short: String }
impl Other {
    /// The label with the room in it, as [`End::with_room`].
    pub fn with_room(&self) -> String { End { label: self.label.clone(), name: self.device_name.clone(), room: self.room.clone().unwrap_or_default(), ..Default::default() }.with_room() }
    /// "Keypad->Button 3", and in which room when that is another one than `room`.
    pub fn told(&self, room: &str) -> String { match self.room.as_deref() { Some(r) if !r.is_empty() && r != room && r != self.device_name => format!("{} ({r})", self.label), _ => self.label.clone() } }
}

/// One end of a connection that is, or could be, made.
#[derive(Debug, Default, Clone)]
pub struct End { pub device: i64, pub binding: i64, pub node: i64, pub label: String, /** Its device, and the room that is in. */ pub name: String, pub room: String, /** Picture or sound: a cable with two ends. */ pub cable: bool, pub output: bool, pub offers: Vec<String>, pub bound: Vec<Other>, pub in_use_by: Vec<String>, /** What is connected on the other points of its port. */ pub in_use_to: Vec<String>, /** An output that carries one connection only: a channel of a panel module. */ pub one: bool }
impl End {
    pub fn key(&self) -> i64 { key(self.device, self.binding) }
    /// The label with the room in it, "TV (Living Room)->HDMI 3": for a house with two of that name.
    pub fn with_room(&self) -> String { if self.room.is_empty() || self.room == self.name || !self.label.starts_with(&self.name) { self.label.clone() } else { format!("{} ({}){}", self.name, self.room, &self.label[self.name.len()..]) } }
    /// The input of a pair and what it is connected to now, and what is on a channel that carries one light: that has
    /// to go first. Each with the end that loses it.
    pub fn replaces<'a>(&'a self, other: &'a End) -> Vec<(&'a End, &'a Other)> {
        let (output, input) = if self.output { (self, other) } else { (other, self) };
        input.bound.iter().map(|o| (input, o)).chain(output.bound.iter().filter(|_| output.one).map(|o| (output, o))).collect()
    }
    /// The output of a pair, when it is a picture or sound output that already goes somewhere: it has one socket, so
    /// a second connection is asked about. (Composer refuses some of them; which ones the controller does not tell.)
    pub fn doubles<'a>(&'a self, other: &'a End) -> &'a [Other] { let output = if self.output { self } else { other }; if output.cable { &output.bound } else { &[] } }
}

/// One row of a list of connection points.
#[derive(Debug, Default, Clone)]
pub struct Line {
    pub end: End, pub device: String, pub device_icon: Icon, pub room: String, pub room_id: i64, pub name: String, pub icon: Icon,
    pub kind: String, pub class: String, pub to: String, pub internal: bool, pub here: bool,
    /// What a narrow cell says instead of `to`.
    pub short: String,
    /// Connected here, and where else.
    pub also: String,
    pub load: Option<Load>,
    /// Why the selected point cannot be connected to this one, though the plug fits.
    pub refused: String,
}
impl Line {
    pub fn new(p: &Point) -> Line {
        let classes: Vec<String> = p.classes.iter().map(|c| c.name().to_string()).collect();
        let class = classes.join(", ");
        // A part that is wired to its own driver is no cable in the house: say so.
        let to = if !p.bound.is_empty() { p.bound.iter().map(|b| if b.node_id == p.node_id && b.node_id != 0 { format!("{} (its own driver)", b.label) } else { b.told(p.room.as_deref().unwrap_or("")) }).collect::<Vec<_>>().join(", ") } else if !p.in_use_by.is_empty() { format!("In use by {}", p.in_use_by.join(", ")) } else { String::new() };
        let short = p.bound.iter().map(|b| if b.short.is_empty() { &*b.label } else { &*b.short }).collect::<Vec<_>>().join(", ");
        Line {
            short, also: String::new(), load: p.load.clone(), refused: p.refused.clone().unwrap_or_default(),
            end: End { device: p.device_id, binding: p.binding_id, node: p.node_id, label: format!("{}->{}", p.device_name, p.name), name: p.device_name.clone(), room: p.room.clone().unwrap_or_default(), cable: matches!(p.kind, 5 | 6), output: p.provider, offers: if p.offers.is_empty() { classes } else { p.offers.clone() }, bound: p.bound.clone(), in_use_by: p.in_use_by.clone(), in_use_to: p.in_use_to.clone(), one: p.load.as_ref().is_some_and(|l| l.circuit.is_some()) },
            device: p.device_name.clone(), device_icon: item_icon(&p.device_kind, p.driver.as_deref()), room: p.room.clone().unwrap_or_default(), room_id: p.room_id.unwrap_or(0), name: p.name.clone(), icon: plug_icon(p.kind, &class),
            kind: if p.kind == 7 { "Room".into() } else { p.type_label.clone() }, class, to, internal: p.internal, here: p.connected_here,
        }
    }
    pub fn key(&self) -> i64 { self.end.key() }
    pub fn bound(&self) -> bool { !self.end.bound.is_empty() }
    /// Connected only inside its own device, a part to its driver.
    pub fn own(&self) -> bool { self.bound() && self.end.bound.iter().all(|o| o.node_id == self.end.node) }
    /// "Input" or "Output".
    pub fn side(&self) -> &'static str { if self.end.output { "Output" } else { "Input" } }
    /// Composer's column "Connections": the ends it is connected to. In front of them whether it is this very
    /// connection, or in use so that something would have to go. "Free" is only what has none at all.
    pub fn state(&self) -> String {
        if self.here { return if self.also.is_empty() { "Connected".into() } else { format!("Connected, and to {}", self.also) } }
        if !self.end.in_use_by.is_empty() { return format!("Port in use: {}", self.end.in_use_by.join(", ")) }
        // It has none, and it cannot get this one: "Free" would say the opposite.
        if !self.bound() { if self.refused.is_empty() { "Free".into() } else { "Not possible".into() } } else if self.used() { format!("In use: {}", self.to) } else { self.to.clone() }
    }
    /// Connecting it would cost something: an input that has its output already, a shared port that is in use, or
    /// a picture or sound output that already goes somewhere. Everything else connects without a question. An
    /// output that serves many (a room output, a button link) is never used up.
    pub fn used(&self) -> bool { !self.here && (!self.end.in_use_by.is_empty() || self.bound() && (!self.end.output || self.end.cable || self.end.one)) }
}
pub fn lines(p: &[Point]) -> Vec<Line> { p.iter().map(Line::new).collect() }
/// Every point of the project: room by room, and there device by device.
pub fn all_lines(p: &[Point]) -> Vec<Line> {
    let mut v = lines(p);
    v.sort_by_cached_key(|l| (l.room.is_empty(), l.room.to_lowercase(), l.device.to_lowercase(), l.end.node, l.end.device, l.end.binding));
    v
}
/// What fits, the likely ones first: connected here, then what can be used at once (the same room before the others),
/// then what is in use. A device's own points stay in the order its driver gives them (IR OUT 1, 2, 3 ...): the
/// controller answers them mixed up.
pub fn partners(r: &FitsReply) -> Vec<Line> {
    let mut v = lines(&r.candidates);
    for l in v.iter_mut().filter(|l| l.here) {
        l.also = l.end.bound.iter().filter(|o| (o.device_id, o.binding_id) != (r.point.device_id, r.point.binding_id)).map(|o| o.told(&l.room)).collect::<Vec<_>>().join(", ");
    }
    let room = r.point.room_id.unwrap_or(-1);
    let button = r.point.classes.iter().any(|c| c.name() == "BUTTON_LINK");
    v.sort_by_cached_key(|l| (if l.here { 0 } else { 1 + 2 * (l.used() || !l.refused.is_empty()) as u8 + (l.room_id != room) as u8 }, l.room.to_lowercase(), l.device.to_lowercase(), l.end.node, if button { link_rank(&r.point.name, &l.name) } else { 0 }, l.end.device, l.end.binding));
    v
}
/// Which of a light's three links a button most likely wants: a button that says top, up or on the one that switches on, one
/// that says bottom, down or off the one that switches off, and any other button the one that toggles.
fn link_rank(button: &str, link: &str) -> u8 {
    let has = |s: &str, words: &[&str]| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w));
    let (up, down) = (&["top", "up", "on"][..], &["bottom", "down", "off"][..]);
    let toggle = &["toggle"][..];
    let want = if has(button, up) { up } else if has(button, down) { down } else { toggle };
    !has(link, want) as u8
}
/// The selected device's own jacks: a cable from a receiver into itself is almost never meant.
pub fn own_jack(l: &Line, point: &End) -> bool { l.end.node == point.node && l.end.cable && !l.here }

/// A row id for a connection point, and back.
pub fn key(device: i64, binding: i64) -> i64 { (device << 32) | (binding & 0xffff_ffff) }
pub fn unkey(k: i64) -> (i64, i64) { (k >> 32, (k & 0xffff_ffff) as u32 as i32 as i64) }

/// The ways two points can be joined, or why they cannot.
pub fn fits(a: &End, b: &End) -> Result<Vec<String>, String> {
    if a.key() == b.key() { return Err("This is where it came from".into()) }
    if a.output == b.output { return Err(if a.output { "Both are outputs. An output goes to an input" } else { "Both are inputs. An input needs an output" }.into()) }
    if a.bound.iter().any(|o| (o.device_id, o.binding_id) == (b.device, b.binding)) { return Err("These two are already connected".into()) }
    let both: Vec<String> = a.offers.iter().filter(|c| b.offers.contains(c)).cloned().collect();
    if both.is_empty() { return Err(format!("{} does not fit {}", a.offers.join(" or "), b.offers.join(" or "))) }
    Ok(both)
}
/// The points of one project item that take this one.
pub fn options(all: &[Line], node: i64, from: &End) -> Result<Vec<Line>, String> {
    // Another screen may name a device by one of its parts.
    let node = all.iter().find(|l| l.end.node == node || l.end.device == node).map_or(node, |l| l.end.node);
    let v: Vec<Line> = all.iter().filter(|l| l.end.node == node && !l.internal && fits(from, &l.end).is_ok()).cloned().collect();
    if !v.is_empty() { return Ok(v) }
    let already = all.iter().any(|l| l.end.node == node && from.bound.iter().any(|o| (o.device_id, o.binding_id) == (l.end.device, l.end.binding)));
    Err(if already { "Already connected here".into() } else { format!("No {} here", wanted(from)) })
}
/// The same for a drop on a device in the tree. One free place takes it at once. Otherwise all places are offered, the free
/// ones first: one that is in use only gives way after a question.
pub fn drop_options(all: &[Line], node: i64, from: &End) -> Result<Vec<Line>, String> {
    let mut v = options(all, node, from)?;
    v.sort_by_key(|l| l.used());
    if v.iter().filter(|l| !l.used()).count() == 1 { v.truncate(1) }
    Ok(v)
}
/// What goes on the other end: "HDMI input", "STEREO or DIGITAL_COAX output".
pub fn wanted(from: &End) -> String { format!("{} {}", from.offers.join(" or "), if from.output { "input" } else { "output" }) }
/// Why there is nothing to connect it to.
pub fn nothing_fits(from: &End) -> String {
    // The drivers turn give and take round for button links: a direction would be the wrong one.
    if from.offers.iter().all(|c| c == "BUTTON_LINK") { return "Nothing else in this project has a button link that fits here.".into() }
    format!("No device in this project has an {} of the type {}.", if from.output { "input" } else { "output" }, from.offers.join(" or "))
}

/// What the picture and sound jacks of the other devices take instead: "TV and Receiver take HDMI. This gives COMPONENT."
/// Empty when there is nothing to say. `all`: every point of the project.
pub fn other_cables(from: &End, kind: &str, all: &[Line]) -> String {
    if !from.cable { return String::new() }
    let mut by: Vec<(String, Vec<String>)> = Vec::new();
    for l in all.iter().filter(|l| l.end.cable && l.kind == kind && l.end.output != from.output && l.end.node != from.node) {
        let class = l.end.offers.join(" or ");
        let at = by.iter().position(|b| b.0 == class).unwrap_or_else(|| { by.push((class, Vec::new())); by.len() - 1 });
        if !by[at].1.contains(&l.device) { by[at].1.push(l.device.clone()) }
    }
    if by.is_empty() { return String::new() }
    let verb = |many: bool| match (from.output, many) { (true, true) => "take", (true, false) => "takes", (false, true) => "give", (false, false) => "gives" };
    let said: Vec<String> = by.iter().take(3).map(|(class, who)| {
        let names = match who.as_slice() { [a] => a.clone(), [a, b] => format!("{a} and {b}"), [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()), [] => String::new() };
        format!("{names} {} {class}.", verb(who.len() > 1))
    }).collect();
    format!("{} This one {} {}.", said.join(" "), if from.output { "gives" } else { "takes" }, from.offers.join(" or "))
}
/// Behind it stands the room of a row: a room that is found shows its devices, and only the room itself counts as a hit.
const IN: char = '\u{1f}';

/// The rows of the project that have all of these words in their own name, or some there and the others above them. Not the
/// places that are only shown because something in them was found. Only when no name has them, the model of a device counts
/// too. The numbers of the items are not on screen and are never looked at.
pub fn found(rows: &[Node], words: &str) -> Vec<i64> {
    let want = words.trim().to_lowercase();
    let words: Vec<&str> = want.split_whitespace().collect();
    if words.is_empty() { return Vec::new() }
    let look = |all: bool| {
        let mut above: Vec<&Node> = Vec::new();
        let mut out = Vec::new();
        for n in rows {
            above.retain(|a| a.depth < n.depth);
            let text = if all { format!("{} {}", n.label, n.also.split(IN).next().unwrap_or("")) } else { n.label.clone() }.to_lowercase();
            let own = words.iter().filter(|w| text.contains(**w)).count();
            if own > 0 && words.iter().all(|w| text.contains(w) || above.iter().any(|a| a.label.to_lowercase().contains(w))) { out.push(n.id) }
            above.push(n);
        }
        out
    };
    let mut named = look(false);
    if named.is_empty() { named = look(true) }
    // The very name first, then what has all the words itself. Of what has some of them from the room or device it is in, the
    // names without any other word: "living tv" is the TV and not the TV Glow.
    let names: HashMap<i64, String> = rows.iter().map(|n| (n.id, n.label.to_lowercase())).collect();
    named.sort_by_cached_key(|id| { let n = &names[id]; if *n == want { 0 } else if words.iter().all(|w| n.contains(w)) { 1 } else { 2 + !n.split_whitespace().all(|p| words.contains(&p)) as u8 } });
    named
}

/// What a device is, by its kind and then by its proxy file (`light_v2.c4i`, `tv.c4i`).
pub fn item_icon(kind: &str, driver: Option<&str>) -> Icon {
    match kind { "project" => return Icon::Project, "site" => return Icon::Site, "building" => return Icon::Building, "floor" => return Icon::Floor, "room" => return Icon::Room, "agent" => return Icon::Agent, _ => {} }
    let d = driver.unwrap_or("").to_lowercase();
    const KINDS: &[(&[&str], Icon)] = &[
        (&["uidevice", "touchscreen", "glassedge", "navigator"], Icon::Touchscreen), (&["sr260", "sr250", "sr150", "halo", "remote"], Icon::Remote), (&["keypad"], Icon::Keypad),
        (&["light", "dimmer", "outlet", "load"], Icon::Light), (&["tv.c4", "television", "plasma"], Icon::Tv), (&["projector"], Icon::Projector), (&["receiver", "avswitch", "av_switch"], Icon::Receiver),
        (&["amplifier", "aswitch", "audio_switch", "audioswitch"], Icon::Amplifier), (&["thermostat", "hvac"], Icon::Thermostat), (&["blind", "shade", "drape"], Icon::Blinds), (&["camera", "nvr"], Icon::Camera),
        (&["doorstation", "door_station", "intercom"], Icon::Doorstation), (&["lock"], Icon::Lock), (&["security"], Icon::Security), (&["contact", "sensor", "motion"], Icon::Sensor), (&["relay"], Icon::Relay), (&["tuner", "radio"], Icon::Tuner),
        (&["media_service", "digitalaudio", "music"], Icon::Music), (&["media_player", "dvd", "disc", "bluray", "satellite", "cable", "streamer"], Icon::MediaPlayer), (&["control4_ea", "control4_hc", "control4_core", "control4_ca", "controller"], Icon::Controller), (&["fan"], Icon::Fan),
    ];
    KINDS.iter().find(|(words, _)| words.iter().any(|w| d.contains(w))).map_or(if kind == "proxy" { Icon::Proxy } else { Icon::Device }, |(_, i)| *i)
}
/// The plug of one sort of cable, by its name alone.
pub fn cable_icon(class: &str) -> Icon { plug_icon(6, class) }
/// What kind of plug a point is. The class names come from the drivers, so this only looks for
/// known words in them and falls back to the type.
pub fn plug_icon(kind: i64, class: &str) -> Icon {
    if kind == 7 { return Icon::Room }
    const PLUGS: &[(&[&str], Icon)] = &[
        (&["HDMI", "COMPONENT", "COMPOSITE", "SVIDEO", "VGA", "DVI", "VIDEO"], Icon::Hdmi), (&["STEREO", "DIGITAL_COAX", "DIGITAL_OPTICAL", "SPEAKER", "AUDIO", "XLR"], Icon::AudioOut),
        (&["RS_232", "RS_485", "SERIAL"], Icon::Serial), (&["IR_"], Icon::Ir), (&["BUTTON", "KEYPAD"], Icon::Keypad), (&["RELAY"], Icon::Relay), (&["CONTACT", "SENSOR"], Icon::Contact),
        (&["ZIGBEE"], Icon::Zigbee), (&["TEMPERATURE", "HUMIDITY"], Icon::Thermostat), (&["SECURITY"], Icon::Security), (&["LIGHT", "DIMMER"], Icon::Light), (&["POWER"], Icon::Power), (&["TCP", "UDP", "ETHERNET", "NETWORK"], Icon::Ethernet),
    ];
    PLUGS.iter().find(|(words, _)| words.iter().any(|w| class.contains(w))).map_or(match kind { 5 => Icon::Hdmi, 6 => Icon::AudioOut, 2 => Icon::Proxy, _ => Icon::Control }, |(_, i)| *i)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NetReply { pub rows: Vec<NetRow> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct NetRow {
    pub device_id: i64, pub node_id: i64, pub device_name: String, pub device_kind: String, pub driver: Option<String>, pub model: Option<String>, pub room: Option<String>, pub room_id: Option<i64>, pub binding_id: i64, pub network: String,
    pub address_type: i64, /** What the driver looks for: Composer's "Type". */ pub search_type: String, /** Where it stands in the project tree. */ pub place: Option<i64>, pub address_type_label: String, pub address: String, pub addr: String, pub uuid: String, pub ip: String, pub ssdp_type: String, pub status: String, pub online: Option<bool>, pub identified: bool,
    pub port: Option<i64>, pub firmware: String, pub gateway: String, pub link_up: Option<bool>,
}
impl NetRow {
    pub fn key(&self) -> i64 { key(self.device_id, self.binding_id) }
    /// What sort of device it is on the network: what the device said, else what its driver looks for.
    pub fn sort(&self) -> &str { if self.ssdp_type.is_empty() { &self.search_type } else { &self.ssdp_type } }
    pub fn state(&self) -> &str { if !self.identified { "Not Identified" } else { match self.online { Some(true) => "Online", Some(false) => "Offline", None if self.status.is_empty() => "Not reported", None => &self.status } } }
    /// The IP address when it is known, else what the device is known by.
    pub fn shown(&self) -> &str { if self.ip.is_empty() { &self.address } else { &self.ip } }
}
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FoundReply { pub devices: Vec<Found>, pub other: HashMap<String, usize> }
/// A device that announces itself on the network.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Found { pub uuid: String, pub host: String, pub address: String, #[serde(rename = "type")] pub kind: String, pub manufacturer: String, pub model: String, pub driver: String, pub used_by: Option<UsedBy>,
    /** Who found it besides Control4. A device that only they found has no unique id here: it is used by its address. */ #[serde(skip)] pub from: String, #[serde(skip)] pub web: String, #[serde(skip)] pub mac: String }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct UsedBy { pub device_id: i64, pub device_name: String }
impl Found {
    pub fn key(&self) -> i64 { kit::tree::key(&(&self.uuid, &self.host)) }
    pub fn name(&self) -> &str { if self.host.is_empty() { &self.uuid } else { &self.host } }
    /// The project device looks for exactly this sort of device.
    pub fn fits(&self, r: &NetRow) -> bool { !self.kind.is_empty() && self.kind.eq_ignore_ascii_case(r.sort()) }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn end(device: i64, output: bool, offers: &[&str]) -> End { End { device, binding: 1, node: device, output, offers: offers.iter().map(|s| s.to_string()).collect(), ..Default::default() } }
    #[test]
    fn keys_go_both_ways() { for k in [(1, 0), (1234, 7000), (99_999, 300), (5, -1)] { assert_eq!(unkey(key(k.0, k.1)), k) } }
    #[test]
    fn what_fits_and_why_not() {
        let (out, inp) = (end(1, true, &["HDMI", "STEREO"]), end(2, false, &["COMPONENT", "HDMI"]));
        assert_eq!(fits(&out, &inp).unwrap(), ["HDMI"]);
        assert_eq!(fits(&inp, &out).unwrap(), ["HDMI"], "in either direction");
        assert!(fits(&out, &end(3, true, &["HDMI"])).unwrap_err().contains("outputs"));
        assert_eq!(fits(&out, &end(3, false, &["RS_232"])).unwrap_err(), "HDMI or STEREO does not fit RS_232");
        let mut used = inp.clone(); used.bound = vec![Other { device_id: 1, binding_id: 1, ..Default::default() }];
        assert!(fits(&used, &out).unwrap_err().contains("already"));
    }
    #[test]
    fn what_fits_comes_in_the_drivers_order() {
        let p = |device: i64, name: &str, room: (i64, &str), binding: i64, point: &str, here: bool| Point { device_id: device, node_id: device, device_name: name.into(), room_id: Some(room.0), room: Some(room.1.into()), binding_id: binding, name: point.into(), provider: true, connected_here: here, ..Default::default() };
        let (rack, den) = ((20, "Rack"), (17, "Den"));
        // As a controller answers: neither by number nor by name.
        let candidates = vec![p(9, "Controller", rack, 6, "IR OUT 6", false), p(9, "Controller", rack, 4, "IR OUT 4", false), p(9, "Controller", rack, 1, "IR OUT 1", false), p(30, "Blaster", den, 2, "IR 2", false), p(9, "Controller", rack, 10, "IR OUT 10", false), p(9, "Controller", rack, 2, "IR OUT 2", false), p(30, "Blaster", den, 1, "IR 1", false), p(40, "Amp", rack, 1, "IR Out", true)];
        let r = FitsReply { point: Point { room_id: Some(17), ..Default::default() }, candidates, rooms: vec![] };
        let got: Vec<String> = partners(&r).iter().map(|l| l.name.clone()).collect();
        assert_eq!(got, ["IR Out", "IR 1", "IR 2", "IR OUT 1", "IR OUT 2", "IR OUT 4", "IR OUT 6", "IR OUT 10"], "connected here, then its own room, then the rest, each device in its own order");
        // What is in use comes after everything that is free, also after the free ones of other rooms.
        let used = |mut p: Point| { p.bound = vec![Other { device_id: 77, binding_id: 1, label: "Lamp->IR".into(), ..Default::default() }]; p };
        let mut r = r;
        r.candidates = vec![used(p(30, "Blaster", den, 1, "IR 1", false)), p(30, "Blaster", den, 2, "IR 2", false), used(p(9, "Controller", rack, 1, "IR OUT 1", false)), p(9, "Controller", rack, 2, "IR OUT 2", false)];
        for c in &mut r.candidates { c.provider = false }
        let v = partners(&r);
        assert_eq!(v.iter().map(|l| l.name.clone()).collect::<Vec<_>>(), ["IR 2", "IR OUT 2", "IR 1", "IR OUT 1"]);
        assert_eq!(v[2].state(), "In use: Lamp->IR");
        // An output that serves many is not used up by one: it stays with the free ones, and says plainly what is on it.
        for c in &mut r.candidates { c.provider = true }
        assert_eq!(partners(&r).iter().map(|l| l.name.clone()).collect::<Vec<_>>(), ["IR 1", "IR 2", "IR OUT 1", "IR OUT 2"]);
    }
    #[test]
    fn a_second_input_on_a_picture_output_is_asked_about_and_a_button_link_is_not() {
        let other = Other { device_id: 9, binding_id: 1, label: "Receiver->HDMI 1".into(), ..Default::default() };
        let out = |cable| End { device: 1, binding: 2000, output: true, cable, bound: vec![other.clone()], ..Default::default() };
        let inp = End { device: 2, binding: 1000, ..Default::default() };
        assert_eq!(out(true).doubles(&inp), [other.clone()]);
        assert_eq!(inp.doubles(&out(true)), [other.clone()], "in either order");
        assert!(out(false).doubles(&inp).is_empty(), "one light, many buttons: nothing to ask");
        assert!(End { output: true, cable: true, ..Default::default() }.doubles(&inp).is_empty(), "a free output just connects");
    }
    #[test]
    fn a_part_wired_to_its_own_driver_says_so() {
        let p = Point { device_id: 99, node_id: 98, device_name: "Fireplace".into(), binding_id: 1, name: "Relay".into(), bound: vec![Other { device_id: 98, node_id: 98, binding_id: 1, label: "Fireplace->Relay".into(), ..Default::default() }], ..Default::default() };
        let l = Line::new(&p);
        assert_eq!(l.to, "Fireplace->Relay (its own driver)");
        assert!(l.own());
        let far = Point { bound: vec![Other { device_id: 10, node_id: 10, label: "Controller->Relay 1".into(), ..Default::default() }], ..p };
        assert!(!Line::new(&far).own() && Line::new(&far).to == "Controller->Relay 1");
    }
    #[test]
    fn two_of_one_name_are_told_apart_by_their_room() {
        let e = End { label: "TV->HDMI 3".into(), name: "TV".into(), room: "Main Bedroom".into(), ..Default::default() };
        assert_eq!(e.with_room(), "TV (Main Bedroom)->HDMI 3");
        // A room's own point has nothing to add.
        assert_eq!(End { label: "Den->Video End-Point".into(), name: "Den".into(), room: "Den".into(), ..Default::default() }.with_room(), "Den->Video End-Point");
    }
    #[test]
    fn nothing_fits_is_said_in_the_right_direction() {
        assert_eq!(nothing_fits(&end(1, false, &["TEMPERATURE_CONTROL"])), "No device in this project has an output of the type TEMPERATURE_CONTROL.");
        assert_eq!(nothing_fits(&end(1, true, &["STEREO", "DIGITAL_COAX"])), "No device in this project has an input of the type STEREO or DIGITAL_COAX.");
        assert!(nothing_fits(&end(1, true, &["BUTTON_LINK"])).starts_with("Nothing else in this project has a button link"));
    }
    #[test]
    fn letting_go_on_a_device_takes_the_one_free_place_or_offers_them_all() {
        let line = |b: i64, used: bool| Line { end: End { binding: b, bound: if used { vec![Other { device_id: 9, binding_id: b, ..Default::default() }] } else { vec![] }, ..end(2, false, &["HDMI"]) }, ..Default::default() };
        let from = end(1, true, &["HDMI"]);
        let got = |v: &[Line]| drop_options(v, 2, &from).unwrap().iter().map(|l| l.end.binding).collect::<Vec<_>>();
        assert_eq!(got(&[line(1, true), line(2, false)]), [2], "one free place: no question");
        assert_eq!(got(&[line(1, true), line(2, false), line(3, false)]), [2, 3, 1], "the one in use can be chosen too, below the free ones");
        assert_eq!(got(&[line(1, true)]), [1], "and it is offered when nothing is free: replacing asks first");
        assert!(!from.replaces(&line(1, true).end).is_empty());
    }
    #[test]
    fn a_channel_of_a_panel_carries_one_light() {
        let on = |b: i64| vec![Other { device_id: 9, binding_id: b, ..Default::default() }];
        let channel = End { one: true, bound: on(1), ..end(1, true, &["PANEL_DIM_LIGHT"]) };
        assert_eq!(end(2, false, &["PANEL_DIM_LIGHT"]).replaces(&channel).len(), 1, "the light that is on it has to go");
        assert_eq!(End { bound: on(2), ..end(2, false, &["PANEL_DIM_LIGHT"]) }.replaces(&channel).len(), 2);
        assert!(Line { end: channel, ..Default::default() }.used());
    }
    #[test]
    fn a_button_finds_the_link_it_most_likely_wants() {
        let p = |b: i64, name: &str| Point { device_id: 5, node_id: 5, device_name: "Lamp".into(), binding_id: b, name: name.into(), ..Default::default() };
        let first = |button: &str| partners(&FitsReply { point: Point { name: button.into(), classes: vec![Class::Word("BUTTON_LINK".into())], provider: true, ..Default::default() }, candidates: vec![p(300, "Top Button Link"), p(301, "Bottom Button Link"), p(302, "Toggle Button Link")], rooms: vec![] })[0].name.clone();
        assert_eq!(first("Button 1"), "Toggle Button Link");
        assert_eq!(first("Top Button"), "Top Button Link");
        assert_eq!(first("Down"), "Bottom Button Link");
    }
    #[test]
    fn what_the_others_take_is_said_when_nothing_fits() {
        let jack = |node: i64, name: &str, class: &str| Line { device: name.into(), kind: "Video".into(), end: End { cable: true, node, ..end(node, false, &[class]) }, ..Default::default() };
        let from = End { cable: true, ..end(1, true, &["COMPONENT"]) };
        assert_eq!(other_cables(&from, "Video", &[jack(2, "TV", "HDMI"), jack(2, "TV", "HDMI"), jack(3, "Receiver", "HDMI")]), "TV and Receiver take HDMI. This one gives COMPONENT.");
        assert_eq!(other_cables(&from, "Audio", &[jack(2, "TV", "HDMI")]), "");
    }
    #[test]
    fn a_found_room_shows_its_devices_and_is_the_one_hit() {
        let b = |id, name: &str, kind: &str, children| Branch { id, name: name.into(), kind: kind.into(), children, ..Default::default() };
        let r = TreeReply { tree: vec![b(1, "Guest Room", "room", vec![b(2, "Cans", "device", vec![])]), b(3, "Hall", "room", vec![b(4, "Cans", "device", vec![])])], ..Default::default() }.project();
        let mut t = kit::Tree::default();
        t.filter = "guest".into();
        assert_eq!(t.visible(&r.rows).into_iter().map(|i| r.rows[i].id).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(found(&r.rows, "guest"), [1]);
        assert_eq!(found(&r.rows, "guest cans"), [2]);
    }
    #[test]
    fn a_search_finds_devices_and_not_the_places_above_them() {
        let n = |id, depth, name: &str| Node::new(id, depth, name, Icon::Device);
        let rows = [n(1, 0, "Home"), n(2, 1, "Kitchen"), n(3, 2, "Keypad"), n(4, 1, "Hall"), n(5, 2, "Keypad")];
        assert_eq!(found(&rows, "keypad"), [3, 5]);
        assert_eq!(found(&rows, "kitchen keypad"), [3]);
        assert_eq!(found(&rows, "kitchen"), [2]);
        assert!(found(&rows, " ").is_empty());
        let rows = [n(20, 0, "Lamp").also("20 KD120"), n(21, 0, "Lamp 2").also("21 KD120")];
        assert_eq!(found(&rows, "lamp 2"), [21], "the number of a device is no part of its name");
        assert_eq!(found(&rows, "kd120"), [20, 21]);
        // The very name before a part that only has the words together with the device it belongs to.
        let rows = [n(1, 0, "Test Dimmer"), n(2, 1, "Keypad 2"), n(3, 0, "Test Keypad 7"), n(4, 0, "Test Keypad")];
        assert_eq!(found(&rows, "test keypad"), [4, 3, 2]);
        let rows = [n(1, 0, "Living Room"), n(2, 1, "TV Glow"), n(3, 1, "TV")];
        assert_eq!(found(&rows, "living tv"), [3, 2]);
    }
    #[test]
    fn a_class_nobody_knows_still_gets_a_plug() { assert_eq!(plug_icon(1, "MAKER_OWN_THING"), Icon::Control); assert_eq!(plug_icon(5, "MAKER_OWN_THING"), Icon::Hdmi); }
}
