//! The gear of a plan with its numbered ports and outlets: which cable goes into which hole, and what is written on it.
//!
//! A click on a free port takes it in the hand: then click what goes there, or type its name ([`finds`]). At the left is
//! what is plugged in nowhere yet: drag it onto a port, or click it and then a port; a double click takes the next free one.
//! A port of a patch panel is one cell here and two ends in the plan: [`comes`] is where it is fed. Nothing here has a list of its own: what is plugged in is a cable of the plan, and every change goes
//! through `wires.rs` as a [`Hand`], so the list and the map of the same tab show it too. It is for the installers and
//! their printouts, and nothing of it goes into the project.
use crate::{Act, Field};
use crate::connections::Did;
use crate::add::New;
use crate::data::{Find, Look, called, many, net::{Gear, Other, Ports as All, Socket, Waiting}};
use crate::shelf::{Added, NONE};
use c4_area_plan::names::Do;
use crate::grid::cut;
use crate::rack::{ROW, head};
use crate::wires::{self, Hand, Model, NETWORK, POWER, View, counted, signal, hole, small as low, socket};
use area::{Value, json};
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Painter, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use kit::drag::{self, Held};
use kit::theme::{colors, medium, semibold, sizes, small};
use kit::{Icon, Size, controls, menu, pane, split, states};
use std::collections::BTreeSet;

/// What is carried here.
const KIND: &str = "plan.port";
const GAP: f32 = 6.0;
const PAD: f32 = 10.0;
/// The least a cell needs, and the most it takes.
const CELL: egui::Vec2 = vec2(80.0, 48.0);
const WIDEST: f32 = 150.0;
const TOP: f32 = 38.0;
/// The line above the gear that says what to do next.
const STRIP: f32 = 27.0;
/// In a tab that is narrower than this the ports have two panes and not three.
pub const SMALL: f32 = 640.0;
/// So long it is said what was done, in seconds: long enough to read it and to take it back.
const SAID: f64 = 12.0;
/// So many things that fit are offered at once.
const SOME: usize = 8;
/// What "Add" has: the word, the kind in the plan, the name it gets, its picture.
const NEW: [(&str, &str, &str, Icon); 8] = [
    ("Network switch", "network switch", "Switch", Icon::Network), ("Router", "router", "Router", Icon::Network), ("Modem", "modem", "Modem", Icon::Network), ("Patch panel", "patch panel", "Patch Panel", Icon::Ethernet),
    ("Access point", "access point", "Access Point", Icon::Wifi), ("WattBox", "wattbox", "WattBox", Icon::Outlet), ("Power strip", "power strip", "Power Strip", Icon::Outlet), ("Battery backup", "battery backup", "Battery Backup", Icon::Power),
];
/// The most ports or outlets a device can have.
const MOST: usize = 128;

/// What the hand has.
#[derive(Debug, Clone, PartialEq)]
enum Grab {
    /// Something that waits: the device, and whether for the network or for power.
    Wait(String, String),
    /// A port or an outlet, with its cable when it has one.
    Cell(i64),
}
#[derive(Debug, Clone, PartialEq)]
enum Pick { Cell(i64), Gear(String) }

#[derive(Default)]
pub struct Ports {
    /// Which gear is drawn: "NETWORK", "POWER", or both.
    only: Option<&'static str>,
    picked: Option<Pick>,
    /// The next click on a port puts it there.
    armed: Option<Grab>,
    /// Also what one would not miss, under each of the two heads.
    more: BTreeSet<&'static str>,
    /// The label of this port is typed right on it.
    typing: Option<i64>,
    /// The cursor goes into the field.
    begin: bool,
    /// The names of these ports are typed instead of their number.
    naming: Option<(String, &'static str)>,
    /// Bring what is picked into view.
    reveal: bool,
    /// What is typed to find what goes into the port that is picked, and which row the arrow keys chose.
    typed: String,
    row: Option<usize>,
    /// The ports of this piece are open under the field.
    opened: Option<String>,
    /// The port something was just connected from: it stays the one that is picked. `true`: on to the next free one.
    after: Option<(i64, bool)>,
    /// Something new is on its way, or another name: what there was before. What is not in it is picked as soon as it is here.
    fresh: Option<BTreeSet<String>>,
    /// The gear stays the one that is picked after this change: there is more to do on it.
    stay: bool,
    /// The port in the hand came there by itself, after the one before it: a click on another one means that one.
    itself: bool,
    /// What was done last, since when, and whether "Undo" was clicked.
    said: Option<(String, f64)>,
    back: bool,
    /// Where the head of the gear is that stays in sight: the ports behind it take nothing.
    cover: Option<Rect>,
    /// How many a piece really has, when the network or OvrC said it.
    pub counts: std::collections::HashMap<(String, &'static str), usize>,
}

/// One thing that can go into a port or an outlet: what a click on it does, and what its row says.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit { pub does: Does, pub name: String, /** Its room, when that is another one. */ pub room: String, /** "4 free", "now on Outlet 7 of WattBox". */ pub side: String, pub icon: Icon }
#[derive(Debug, Clone, PartialEq)]
pub enum Does { Put(Hand), /** Show the ports of this piece. */ Open(String) }

fn ink(kind: &str) -> Color32 { signal(kind).color() }
/// "AP1 Office Access Point".
fn numbered(number: &str, name: &str) -> String { if number.is_empty() { name.into() } else { format!("{number} {name}") } }
fn icon(name: &str) -> Icon { if name.is_empty() { Icon::Device } else { Icon::named(name) } }
fn has(text: &str, words: &[String]) -> bool { let t = text.to_lowercase(); words.iter().all(|w| t.contains(w)) }
fn found(s: &Socket, words: &[String]) -> bool { !words.is_empty() && has(&format!("{} {} {} {} {} {} {} {}", s.to.room, s.to.name, s.to.number, s.says, s.far.number, s.text, s.label, s.wire), words) }
fn key(g: &Gear, s: &Socket) -> i64 { socket(&g.full, &s.kind, &s.name) }
/// A free place that is only for a cable that comes in, like the WAN of a router.
fn only_in(s: &Socket) -> bool { s.way == "in" }
fn is_panel(g: &Gear) -> bool { g.role == "patch panel" }
/// The other half of a port of a patch panel: where its cable comes in. The cell itself stands for the one that goes out.
fn comes<'a>(g: &'a Gear, s: &Socket) -> Option<&'a Socket> { if is_panel(g) { g.sockets.iter().find(|x| x.way == "in" && x.write == s.write && x.kind == s.kind) } else { None } }
/// Nothing is in it, at neither side.
fn empty(g: &Gear, s: &Socket) -> bool { s.free && comes(g, s).is_none_or(|c| c.free) }
/// Something can still go in.
fn open(g: &Gear, s: &Socket) -> bool { s.free || comes(g, s).is_some_and(|c| c.free) }
/// The ports or outlets of a piece as people count them.
pub(crate) fn cells<'a>(g: &'a Gear, kind: &str) -> Vec<&'a Socket> { g.sockets.iter().filter(|s| s.kind == kind && !(is_panel(g) && s.way == "in")).collect() }
/// The cell this end is drawn as.
fn cell_of(all: &All, k: i64) -> Option<i64> { let (g, s) = all.find(k)?; Some(if is_panel(g) { g.sockets.iter().find(|x| x.way != "in" && x.write == s.write).map_or(k, |x| key(g, x)) } else { k }) }
/// The cell with this name on this device.
fn cell_at(all: &All, full: &str, kind: &str, name: &str) -> Option<i64> { let g = all.gear.iter().find(|g| g.full == full)?; cells(g, kind).into_iter().find(|s| hole(&s.name) == hole(name)).map(|s| key(g, s)) }
/// What is at the very end of a cable, and at the next place where nothing is known of that.
fn far(s: &Socket) -> &Other { if s.far.full.is_empty() { &s.to } else { &s.far } }
/// "LAN 2 of Router", "Kitchen TV": what is at the other end, seen from this room.
fn thing(o: &Other, room: &str) -> String { let name = if o.room == room { o.name.clone() } else { called(&o.room, &o.name) }; if matches!(o.end.as_str(), "" | "Network port" | "Power cord" | "Uplink") { name } else { format!("{} of {name}", hole(&o.end)) } }
fn role_feeds(role: &str) -> bool { matches!(role, "modem" | "router" | "switch") }
/// Every cell the cable in this one goes through, up to its two ends.
fn way(all: &All, k: i64) -> BTreeSet<i64> {
    let (mut seen, mut next) = (BTreeSet::new(), vec![k]);
    while let Some(k) = next.pop() {
        if !seen.insert(k) { continue }
        let Some((g, s)) = all.find(k) else { continue };
        for s in [Some(s), comes(g, s)].into_iter().flatten().filter(|s| s.cable.is_some()) { next.extend(cell_at(all, &s.to.full, &s.kind, &s.to.end)) }
    }
    seen
}

/// The words somebody typed.
fn split(t: &str) -> Vec<String> { t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect() }
fn digits(w: &str) -> bool { w.chars().all(|c| c.is_ascii_digit()) }
/// Which of the words are in what something is called. `ported`: a number means one of its ports, and not a part of its model: "switch 31" is no AN-310.
fn heard(words: &[String], name: &str, model: &str, ported: bool) -> Vec<bool> {
    let (name, model) = (split(name), split(model));
    words.iter().map(|w| name.iter().any(|h| h.starts_with(w.as_str())) || !(ported && digits(w)) && model.iter().any(|h| h.starts_with(w.as_str()))).collect()
}
/// Why nothing that has these words can go into this port or outlet.
pub fn why_not(look: &Look, g: &Gear, s: &Socket, typed: &str) -> String {
    let (words, power, all) = (split(typed), s.kind == POWER, &look.ports);
    let nobody = || format!("Nothing in this plan is called \"{}\"", typed.trim());
    if words.is_empty() { return nobody() }
    let parts = |x: &Gear| heard(&words, &format!("{} {} {}", x.room, x.name, x.number), &x.model, true);
    if parts(g).iter().all(|h| *h) { return if power { format!("{} cannot feed itself", g.name) } else { format!("Both are on {}. That would be a loop", g.name) } }
    // The gear that most of the words mean, by its own name or its number. The rest of them is its port.
    let own = |x: &Gear| heard(&words, &format!("{} {}", x.name, x.number), "", true).iter().any(|h| *h);
    let port = |w: &str| digits(w) || ["port", "outlet", "lan", "wan", "sfp"].iter().any(|p| w.strip_prefix(p).is_some_and(|r| r.is_empty() || digits(r)));
    let best = all.gear.iter().filter(|x| own(x)).map(|x| (x, parts(x))).filter(|(_, p)| words.iter().zip(p).all(|(w, h)| *h || port(w))).min_by_key(|(x, p)| (p.iter().filter(|h| !**h).count(), x.full == g.full));
    if let Some((x, p)) = best {
        let rest: Vec<&String> = words.iter().zip(&p).filter(|(_, h)| !**h).map(|(w, _)| w).collect();
        if rest.is_empty() { return if !power { format!("{} has no free port for this", x.name) } else if is_panel(x) { format!("{} needs no power", x.name) } else { nobody() } }
        if power { return if x.full == g.full { format!("{} cannot feed itself", g.name) } else { format!("An outlet controls a whole device, not a port of it. Type only {}", x.name) } }
        if x.full == g.full { return format!("Both are on {}. That would be a loop", g.name) }
        let mine = cells(x, NETWORK);
        if let Some(t) = mine.iter().find(|t| { let have = split(&t.name); rest.iter().all(|w| have.iter().any(|h| h == *w)) }) { return format!("{} of {} only takes a cable, and so does this one", hole(&t.name), x.name) }
        let said: Vec<String> = rest.iter().map(|w| if w.starts_with("port") || w.starts_with("outlet") { w.to_string() } else { w.to_uppercase() }).collect();
        let said = if rest.iter().all(|w| digits(w)) { format!("port {}", said.join(" ")) } else { said.join(" ") };
        let have = match counted(x, NETWORK) { Value::Array(a) => a.iter().map(|v| v.as_str().map_or_else(|| format!("1 to {v}"), str::to_string)).collect::<Vec<_>>().join(", "), n => n.to_string() };
        return format!("{} has no {said}. It has {have}", x.name);
    }
    match look.devices().find(|d| heard(&words, &format!("{} {}", d.room, d.name), &format!("{} {}", d.maker, d.model), false).iter().all(|h| *h)) {
        Some(d) if only_in(s) => format!("{} gives no cable. This one comes from a modem, a router or a switch", called(&d.room, &d.name)),
        _ => nobody(),
    }
}

/// What can go into this port or outlet by the words somebody typed. Without a word: what waits for one. All words have to be there, each at the beginning of one of its own: "router 2" finds LAN 2 of the router, "sw1-5" port 5 of the switch.
pub fn finds(look: &Look, g: &Gear, s: &Socket, typed: &str) -> Vec<Hit> {
    let words = split(typed);
    let (all, k, power) = (&look.ports, key(g, s), s.kind == POWER);
    // It only takes a cable: what gives one comes into question. A port of a patch panel that is fed already goes on to the room.
    let (takes, fed) = (only_in(s), comes(g, s).is_some_and(|c| !c.free));
    let near = |room: &str| if room == g.room { String::new() } else { room.to_string() };
    let waits = |full: &str| all.waiting.iter().find(|w| w.full == full && w.kind == s.kind);
    // A router does not wait for a port of the switch that it feeds.
    let above = |full: &str| !power && !fed && wires::near(look, full) < wires::near(look, &g.full);
    if words.is_empty() {
        if takes { return vec![] }
        let mut v: Vec<&Waiting> = all.waiting.iter().filter(|w| w.kind == s.kind && !w.rest && w.full != g.full && !above(&w.full) && !(is_panel(g) && !w.panel.is_empty())).collect();
        v.sort_by_key(|w| s.poe && w.poe != "needs");
        return v.into_iter().take(SOME).map(|w| Hit { does: Does::Put(Hand::Plug(k, w.full.clone(), w.kind.clone())), name: w.name.clone(), room: near(&w.room), side: beside_it(w), icon: icon(&w.icon) }).collect();
    }
    let hit = |name: &str, model: &str, ported: bool| heard(&words, name, model, ported).iter().all(|h| *h);
    let exact = |text: &str| { let have = split(text); words.iter().filter(|w| have.contains(w)).count() };
    // The number of a device is known where it waits, where it has ports, and where it is plugged in.
    let number = |full: &str| all.gear.iter().find(|x| x.full == full).map(|x| &x.number).or_else(|| all.waiting.iter().find(|w| w.full == full).map(|w| &w.number)).or_else(|| all.gear.iter().flat_map(|x| &x.sockets).flat_map(|x| [&x.to, &x.far]).find(|o| o.full == full).map(|o| &o.number)).map_or("", String::as_str);
    let mut out: Vec<((bool, bool, std::cmp::Reverse<usize>, bool), Hit)> = vec![];
    for d in look.devices().filter(|d| d.full != g.full) {
        let piece = all.gear.iter().find(|x| x.full == d.full);
        if power && piece.is_some_and(is_panel) || takes && piece.is_none() { continue }
        if !hit(&format!("{} {} {}", d.room, d.name, number(&d.full)), &format!("{} {}", d.maker, d.model), !power && piece.is_some_and(|x| x.ports > 1)) { continue }
        let put = |side: String| Hit { does: Does::Put(Hand::Plug(k, d.full.clone(), s.kind.clone())), name: d.name.clone(), room: near(&d.room), side, icon: icon(&d.icon) };
        let gives = piece.filter(|x| !power && (x.ports > 1 || is_panel(x) || x.role == "modem"));
        let free = gives.and_then(|x| wires::next_free(look, &x.full, &s.kind, &g.full));
        let onto = || free.map(|f| Hit { does: Does::Put(Hand::Onto(k, wires::card(&d.full, wires::Place::Device))), side: format!("{} is free", hole(&f.name)), ..put(String::new()) });
        // What feeds a patch panel is asked for its port. A switch behind one is what the panel feeds.
        let feeds = takes || is_panel(g) && !fed && gives.is_some_and(|x| role_feeds(&x.role));
        let now = all.gear.iter().flat_map(|x| x.sockets.iter().map(move |t| (x, t))).find(|(_, t)| t.kind == s.kind && t.to.full == d.full && (t.from || piece.is_none()));
        let (busy, h) = if feeds { let Some(h) = onto() else { continue }; (false, h) }
            else if let Some(w) = waits(&d.full).filter(|_| !above(&d.full) || gives.is_none()) { (false, put(beside_it(w))) }
            else if gives.is_some() { let Some(h) = onto() else { continue }; (false, h) }
            else { (now.is_some(), put(now.map_or(String::new(), |(x, t)| format!("now on {} of {}", hole(&t.name), x.name)))) };
        out.push(((busy, false, std::cmp::Reverse(exact(&d.name)), waits(&d.full).is_none_or(|w| w.rest)), h));
    }
    if !power {
        for x in all.gear.iter().filter(|x| x.full != g.full) {
            for t in ports_of(look, g, s, x) {
                let name = hole(&t.name);
                if hit(&format!("{} {} {} {name} {}", x.room, x.name, x.number, t.label), &x.model, true) { out.push(((!free_here(g, s, x, t), true, std::cmp::Reverse(exact(&format!("{} {name}", x.name))), false), port_hit(g, s, x, t))) }
            }
        }
    }
    out.sort_by_key(|x| x.0);
    let mut v: Vec<Hit> = out.into_iter().map(|x| x.1).collect();
    if v.is_empty() && !s.write.is_empty() { v.push(Hit { does: Does::Put(Hand::Label(k, true, typed.trim().into())), name: format!("Write \"{}\" on it", typed.trim()), room: String::new(), side: String::new(), icon: Icon::Rename }) }
    v
}
fn beside_it(w: &Waiting) -> String { if w.cable.is_some() { gone(w) } else if !w.panel_says.is_empty() { w.panel_says.clone() } else if w.poe == "needs" && w.kind == NETWORK { "PoE".into() } else { String::new() } }
/// "was on port 9": it has a cable, and that port is not there any more.
fn gone(w: &Waiting) -> String { match w.was.split_once(" of ") { Some((p, _)) => format!("was on {p}"), None => String::new() } }
/// The ports of another piece that a cable from this one could go to, free or not.
fn ports_of<'a>(look: &Look, g: &Gear, s: &Socket, x: &'a Gear) -> Vec<&'a Socket> {
    let takes = only_in(s) && !is_panel(g);
    let _ = look;
    if x.full == g.full || s.kind == POWER || x.ports < 2 && !is_panel(x) && x.role != "modem" { return vec![] }
    cells(x, NETWORK).into_iter().filter(|t| !t.write.is_empty() && !(takes && only_in(t))).collect()
}
/// Whether nothing has to leave that port for this cable.
fn free_here(g: &Gear, s: &Socket, x: &Gear, t: &Socket) -> bool { if is_panel(x) && role_feeds(&g.role) && !only_in(s) { open(x, t) } else { t.free } }
fn port_hit(g: &Gear, s: &Socket, x: &Gear, t: &Socket) -> Hit {
    let side = if free_here(g, s, x, t) { if t.typed && t.free { t.label.clone() } else { String::new() } } else if t.free { "has a cable".into() } else { format!("has {}", says(x, t)) };
    Hit { does: Does::Put(Hand::Join(key(g, s), key(x, t))), name: format!("{} of {}", hole(&t.name), x.name), room: if x.room == g.room { String::new() } else { x.room.clone() }, side, icon: Icon::Ethernet }
}
/// The other pieces with free ports: "Router, 4 free".
pub fn pieces(look: &Look, g: &Gear, s: &Socket) -> Vec<Hit> {
    look.ports.gear.iter().filter_map(|x| {
        let n = ports_of(look, g, s, x).into_iter().filter(|t| free_here(g, s, x, t)).count();
        (n > 0).then(|| Hit { does: Does::Open(x.full.clone()), name: x.name.clone(), room: if x.room == g.room { String::new() } else { x.room.clone() }, side: format!("{n} free"), icon: icon(&x.icon) })
    }).collect()
}
/// What is on a port or an outlet, in the words of the engine.
fn says(g: &Gear, s: &Socket) -> String { if !s.says.is_empty() { s.says.clone() } else if s.cable.is_some() { thing(far(s), &g.room) } else { String::new() } }
/// What to do with the port in the hand.
fn asks(g: &Gear, s: &Socket) -> String {
    let what = format!("{} of {}", hole(&s.name), g.name);
    let to = if s.kind == POWER { "the device it controls" } else if only_in(s) || is_panel(g) && !s.free { "the port it comes from" } else { "the port or the device it goes to" };
    format!("{what}: click {to}, or type its name. Esc stops")
}
fn question(g: &Gear, s: &Socket) -> &'static str { if s.kind == POWER { "Which device does it control?" } else if is_panel(g) && only_in(s) { "Which port feeds it?" } else if only_in(s) { "Where does it come from?" } else { "Where does it go?" } }

impl Ports {
    /// Which port or outlet, or which piece of gear, is picked: for the two other views.
    pub fn place(&self, model: &Model) -> Option<(i64, Option<i64>)> { match self.picked.as_ref()? { Pick::Cell(k) => model.end(*k).map(|e| (e.card(), Some(*k))), Pick::Gear(g) => Some((wires::card(g, wires::Place::Device), None)) } }
    /// Show this port. `card`: the device, when it is not about one port.
    pub fn choose(&mut self, look: &Look, model: &Model, card: i64, end: Option<i64>) {
        let cell = end.and_then(|k| model.port(k).or(Some(k))).and_then(|k| cell_of(&look.ports, k));
        let gear = || look.ports.gear.iter().find(|g| wires::card(&g.full, wires::Place::Device) == card).map(|g| Pick::Gear(g.full.clone()));
        // A TV has no card here: the port it is plugged into is where it is.
        let plugged = || model.ends.iter().filter(|e| e.card() == card).find_map(|e| model.port(e.key()));
        let Some(p) = cell.map(Pick::Cell).or_else(gear).or_else(|| plugged().and_then(|k| cell_of(&look.ports, k)).map(Pick::Cell)) else { return };
        if self.picked.as_ref() == Some(&p) { return }
        if let (Pick::Cell(k), Some(only)) = (&p, self.only) && look.ports.find(*k).is_some_and(|(_, s)| s.kind != only) { self.only = None }
        self.pick(Some(p));
        self.reveal = true;
    }
    /// The same by the names of the device and its port.
    pub fn choose_named(&mut self, look: &Look, model: &Model, full: &str, name: &str) {
        let k = [NETWORK, POWER].into_iter().find_map(|kind| cell_at(&look.ports, full, kind, name)).filter(|_| !name.is_empty());
        self.choose(look, model, wires::card(full, wires::Place::Device), k)
    }
    /// This is what the right side is about from now on. Nothing is in the hand.
    fn pick(&mut self, p: Option<Pick>) {
        (self.picked, self.armed, self.typing, self.row, self.opened) = (p, None, None, None, None);
        self.itself = false;
        self.typed.clear();
    }
    /// This cell. A free one comes into the hand: what is clicked or typed next goes there.
    fn take(&mut self, all: &All, k: i64) { self.pick(Some(Pick::Cell(k))); if all.find(k).is_some_and(|(g, s)| open(g, s)) { self.armed = Some(Grab::Cell(k)) } }
    /// The kinds of gear to choose from, in the bar above.
    pub fn bar(&mut self, ui: &mut Ui, model: &Model) {
        let n = |k: &str| model.count.get(&signal(k)).copied().unwrap_or(0);
        let name = |w: &str, n: usize| if n > 0 { format!("{w} {n}") } else { w.to_string() };
        let (a, b) = (name("Network", n(NETWORK)), name("Power", n(POWER)));
        let all = [(None, "Everything"), (Some(NETWORK), a.as_str()), (Some(POWER), b.as_str())];
        // The search and "Add" need their room too: in a narrow window it is a list to choose from.
        let wide: f32 = all.iter().map(|(_, n)| ui.painter().layout_no_wrap(n.to_string(), kit::theme::body_medium(), colors().text).size().x + 22.0).sum();
        if wide + 230.0 <= ui.available_width() { controls::segments(ui, &mut self.only, &all); } else { controls::choice(ui, "Network or power", &mut self.only, &all, 105.0); }
    }
    /// The button at the right end of the bar.
    pub fn adds(&mut self, ui: &mut Ui, look: &Look) -> Option<Act> {
        let mut act = None;
        menu::button(ui, Icon::Add, "Add", |ui| for (i, (word, .., icon)) in NEW.iter().enumerate() { if menu::item(ui, *icon, word, "").clicked() { act = Some(self.new(look, i)) } });
        act
    }
    fn waits_for_new(&mut self, look: &Look) { self.fresh = Some(look.ports.gear.iter().map(|g| g.full.clone()).collect()) }
    /// Something new with ports or outlets, in the room of the rack.
    fn new(&mut self, look: &Look, i: usize) -> Act {
        let (_, kind, name, _) = NEW[i];
        self.waits_for_new(look);
        // One that is only drawn in a rack gets its ports: it is the same one.
        if kind == "patch panel" && let Some((r, g)) = look.racks.iter().enumerate().find_map(|(r, x)| Some((r, x.gear.iter().find(|g| g.part == kind)?))) { return Act::Ports(r, crate::rack::At::of(g)) }
        let rooms = || look.floors.iter().flat_map(|f| &f.rooms).map(|r| &r.name);
        let room = look.racks.iter().map(|r| &r.room).find(|r| rooms().any(|x| x == *r)).or_else(|| look.ports.gear.first().map(|g| &g.room)).or_else(|| rooms().find(|r| c4_area_plan::racks::away(r))).or_else(|| rooms().next()).cloned().unwrap_or_else(|| "Rack".into());
        let there = |n: &str| look.devices().any(|d| d.name.eq_ignore_ascii_case(n));
        let name = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} {n}"))).find(|n| !there(n)).unwrap_or_default();
        Act::New(vec![New::Device(Added { name, room, is: kind.into(), driver: NONE.into(), ..Default::default() })])
    }
    pub fn tell(&mut self, text: &str, now: f64) { self.said = Some((text.into(), now)) }
    pub fn hush(&mut self) { self.said = None }
    pub fn back(&mut self) -> bool { std::mem::take(&mut self.back) }
    /// A change was made at this port: it is the one to look at.
    pub fn done(&mut self, look: &Look, model: &Model, at: Option<(i64, i64)>) {
        if std::mem::take(&mut self.stay) { return }
        if let Some((k, on)) = self.after.take() {
            // What the hand began with stays picked and shows what is on it now. Whoever types goes on to the next one.
            let next = look.ports.find(k).filter(|_| on).and_then(|(g, s)| { let v = cells(g, &s.kind); let i = v.iter().position(|x| x.name == s.name)?; v[i + 1..].iter().find(|x| empty(g, x) && !only_in(x) && !x.typed).map(|x| key(g, x)) });
            match next { Some(n) => { self.take(&look.ports, n); self.itself = true } None => self.pick(Some(Pick::Cell(k))) }
            self.reveal = true;
            return;
        }
        if let Some(k) = at.and_then(|(_, k)| cell_of(&look.ports, model.port(k).unwrap_or(k))) { self.pick(Some(Pick::Cell(k))) }
    }
    /// It was refused: what is in the hand stays there.
    pub fn refused(&mut self) { self.stay = false; if let Some((k, _)) = self.after.take() && self.picked == Some(Pick::Cell(k)) { self.armed = Some(Grab::Cell(k)) } }

    /// `find`: the words of the search above it. `enter`: Enter was pressed there.
    pub fn show(&mut self, ui: &mut Ui, look: &Look, model: &Model, find: &str, enter: bool) -> Did {
        let mut did = Did::default();
        let all = &look.ports;
        if all.gear.is_empty() {
            let ways = [0, 1, 5, 3];
            if let Some(i) = states::offer(ui, Icon::Ethernet, "No network or power gear yet", "Add a switch, a router or a WattBox, and its ports show up here. It is for the printouts only. The controller does not need it.", &ways.map(|i| (NEW[i].3, NEW[i].0))) { did.act = Some(self.new(look, ways[i])) }
            return did;
        }
        if let Some(g) = self.fresh.as_ref().and_then(|was| all.gear.iter().find(|g| !was.contains(&g.full))).map(|g| g.full.clone()) { self.fresh = None; self.only = None; self.pick(Some(Pick::Gear(g))); self.reveal = true }
        // What was picked may be gone.
        match &self.picked { Some(Pick::Cell(k)) if all.find(*k).is_none() => self.picked = None, Some(Pick::Gear(g)) if !all.gear.iter().any(|x| x.full == *g) => self.picked = None, _ => {} }
        if let Some(Grab::Cell(k)) = &self.armed && !all.find(*k).is_some_and(|(g, s)| open(g, s)) { self.armed = None }
        if let Some(Grab::Wait(d, k)) = &self.armed && !all.waiting.iter().any(|w| w.full == *d && w.kind == *k) { self.armed = None }
        let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
        if enter && !words.is_empty() { self.next(all, &words, ui) }
        if ui.available_width() < SMALL {
            // The ports need the room: what waits stands where the details are, as long as nothing is picked. A cable that is held can be put back there.
            let [paper, side] = split::columns(ui, "plan.ports.small", [Size::Rest(240.0), Size::Fixed(200.0, 180.0)]);
            pane(ui, paper, |ui| self.paper(ui, look, model, &words, &mut did));
            let held = drag::held(ui.ctx()).is_some_and(|h| h.kind == KIND);
            pane(ui, side, |ui| if held || !self.about(ui, look, model, &mut did) { self.list(ui, look, model, &words, true, &mut did) });
            if did.hand.is_none() { self.keys(ui, look, &mut did) }
            return did;
        }
        let [list, paper, side] = split::columns(ui, "plan.ports", [Size::Fixed(230.0, 170.0), Size::Rest(240.0), Size::Fixed(270.0, 205.0)]);
        pane(ui, list, |ui| self.list(ui, look, model, &words, false, &mut did));
        pane(ui, paper, |ui| self.paper(ui, look, model, &words, &mut did));
        pane(ui, side, |ui| if !self.about(ui, look, model, &mut did) {
            controls::pane_title(ui, "Ports and outlets", |_| {});
            kit::scroll(ui, "plan.ports.all", |ui| self.nothing(ui, look, model, &mut did));
        });
        if did.hand.is_none() { self.keys(ui, look, &mut did) }
        did
    }
    /// The details of what is picked. False: nothing is.
    fn about(&mut self, ui: &mut Ui, look: &Look, model: &Model, did: &mut Did) -> bool {
        match self.picked.clone() {
            Some(Pick::Cell(k)) if let Some((g, s)) = look.ports.find(k) => ui.push_id(k, |ui| self.cell_about(ui, look, g, s, k, did)).inner,
            Some(Pick::Gear(full)) if let Some(g) = look.ports.gear.iter().find(|g| g.full == full) => ui.push_id(&full, |ui| self.gear_about(ui, look, model, g, did)).inner,
            _ => return false,
        }
        true
    }
    /// Enter in the search goes from one that was found to the next.
    fn next(&mut self, all: &All, words: &[String], ui: &Ui) {
        let v: Vec<i64> = all.gear.iter().flat_map(|g| [NETWORK, POWER].into_iter().flat_map(|k| cells(g, k)).filter(|s| self.only.is_none_or(|k| k == s.kind) && (found(s, words) || comes(g, s).is_some_and(|c| found(c, words)) || has(&format!("{} {}", g.room, g.name), words))).map(|s| key(g, s))).collect();
        let at = match self.picked { Some(Pick::Cell(k)) => v.iter().position(|x| *x == k).map_or(0, |i| i + 1), _ => 0 };
        match v.get(at % v.len().max(1)) { Some(k) => { self.pick(Some(Pick::Cell(*k))); self.reveal = true } None if !all.waiting.iter().any(|w| has(&format!("{} {}", w.room, w.name), words)) => kit::toast::info(ui.ctx(), "Nothing in this plan has these words"), None => {} }
    }

    // ------------------------------------------------------------ what is plugged in nowhere yet
    /// `whole`: with all that stands at the right in a wide window.
    fn list(&mut self, ui: &mut Ui, look: &Look, model: &Model, words: &[String], whole: bool, did: &mut Did) {
        let all = &look.ports;
        let hits = |w: &&Waiting| words.is_empty() || has(&format!("{} {} {} {}", w.room, w.name, w.number, look.device(&w.full).map_or("", |d| &d.what)), words);
        let missed = all.waiting.iter().any(|w| !w.rest);
        if whole { controls::pane_title(ui, "Unplugged", |ui| if let Some(a) = self.adds(ui, look) { did.act = Some(a) }) }
        else { controls::pane_title(ui, "Not plugged in yet", |ui| if missed && controls::icon_button(ui, Icon::Controller, "Fill it for me: plugs everything in where it goes best").clicked() { did.hand = Some(Hand::Fill(None)) }) }
        // Something from a port comes back here.
        let area = ui.available_rect_before_wrap();
        if let Some(o) = drag::target(ui, area, |h| match h.data::<Grab>() { Some(Grab::Cell(k)) if all.find(*k).is_some_and(|(g, s)| !empty(g, s)) => Ok(()), _ => Err(String::new()) }) && o.dropped && let Some(Grab::Cell(k)) = o.held.data::<Grab>() { did.hand = all.find(*k).map(|(g, s)| Hand::Clear(pulls(g, s))) }
        kit::scroll(ui, "plan.ports.list", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(4.0);
            let mut none = true;
            for (kind, title) in [(NETWORK, "Network"), (POWER, "Power")] {
                if self.only.is_some_and(|k| k != kind) { continue }
                let mine: Vec<&Waiting> = all.waiting.iter().filter(|w| w.kind == kind).filter(hits).collect();
                let (rest, first): (Vec<&Waiting>, Vec<&Waiting>) = mine.into_iter().partition(|w| w.rest);
                if first.is_empty() && rest.is_empty() { continue }
                if !first.is_empty() || !words.is_empty() { none = false }
                head(ui, &if first.is_empty() { title.to_string() } else { format!("{title} ({})", first.len()) });
                for w in &first { self.waits(ui, look, model, w, did) }
                let more = self.more.contains(kind);
                if more || !words.is_empty() { for w in &rest { self.waits(ui, look, model, w, did) } }
                if words.is_empty() && !rest.is_empty() {
                    let t = if more { "Show less".into() } else { format!("{} more in the house", rest.len()) };
                    ui.push_id(kind, |ui| ui.horizontal(|ui| { ui.add_space(12.0); if controls::link(ui, &t).clicked() && !self.more.remove(kind) { self.more.insert(kind); } }));
                }
                ui.add_space(6.0);
            }
            if none { controls::padded(ui, |ui| controls::hint(ui, if words.is_empty() { "Everything is plugged in." } else { "Nothing that waits has these words." })); }
            if whole && words.is_empty() { ui.add_space(2.0); ui.separator(); self.nothing(ui, look, model, did) }
        });
    }
    fn waits(&mut self, ui: &mut Ui, look: &Look, model: &Model, w: &Waiting, did: &mut Did) {
        let me = Grab::Wait(w.full.clone(), w.kind.clone());
        let on = self.armed.as_ref() == Some(&me);
        let i = icon(&w.icon);
        let name = called(&w.room, &w.name);
        let r = row(ui, ("wait", &w.kind, &w.full), &name, (&w.name, if w.name.to_lowercase().starts_with(&w.room.to_lowercase()) { "" } else { &w.room }, &beside_it(w)), on, i);
        if r.drag_started() { self.armed = None; drag::lift(ui.ctx(), Held::new(KIND, vec![0], &name, i).with(me.clone())) }
        // A port waits for it, or an outlet.
        let into = match &self.armed { Some(Grab::Cell(k)) if look.ports.find(*k).is_some_and(|(g, s)| s.kind == w.kind && g.full != w.full) => Some(*k), _ => None };
        let best = || Some(Hand::Fill(Some((w.full.clone(), w.kind.clone()))));
        // In the hand is something that this does not go into: that is said, and it stays in the hand.
        let wrong = match &self.armed { Some(Grab::Cell(k)) if r.clicked() && into.is_none() => { let h = Hand::Plug(*k, w.full.clone(), w.kind.clone()); Self::never(look, model, &h).then_some((h, *k)) } _ => None };
        if let Some((h, k)) = wrong { self.put(h, k, false, did) }
        else if r.clicked() && let Some(k) = into { self.put(Hand::Plug(k, w.full.clone(), w.kind.clone()), k, false, did) }
        else if controls::twice(&r) { self.pick(None); did.hand = best() } else if r.clicked() { self.pick(None); self.armed = (!on).then_some(me) }
        let what = if w.kind == POWER { "an outlet" } else { "a port" };
        let poe = if w.poe == "needs" && w.kind == NETWORK { "\nPoE: it gets its power over the network cable" } else { "" };
        let was = if w.cable.is_some() && !w.was.is_empty() { format!("\nIts cable goes to {}, which is not there", w.was) } else { String::new() };
        r.on_hover_text(format!("Drag it onto {what}, or click it and then {what}. A double click takes the next free one{poe}{was}")).on_hover_cursor(CursorIcon::Grab).context_menu(|ui| {
            ui.set_min_width(200.0);
            if menu::item(ui, Icon::Controller, "Plug it in where it goes best", "").clicked() { did.hand = best() }
            if look.device(&w.full).is_some() && menu::item(ui, Icon::Eye, "Show this device", "").clicked() { did.act = Some(Act::Device(w.full.clone())) }
        });
    }

    // ------------------------------------------------------------ the gear
    fn sockets<'a>(&self, g: &'a Gear, kind: &str) -> Vec<&'a Socket> { if self.only.is_some_and(|k| k != kind) { return vec![] } cells(g, kind) }
    /// A change from the port in the hand. It stays picked, or (`on`) the next free one is.
    fn put(&mut self, h: Hand, k: i64, on: bool, did: &mut Did) { (self.armed, self.after, did.hand) = (None, Some((k, on)), Some(h)); self.typed.clear(); (self.row, self.opened) = (None, None) }
    fn paper(&mut self, ui: &mut Ui, look: &Look, model: &Model, words: &[String], did: &mut Did) {
        let left = self.told(ui);
        ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("gear"), |ui| self.pieces(ui, look, model, words, did));
    }
    fn pieces(&mut self, ui: &mut Ui, look: &Look, model: &Model, words: &[String], did: &mut Did) {
        let (strip, view) = ui.available_rect_before_wrap().split_top_bottom_at_y(ui.available_rect_before_wrap().top() + STRIP);
        self.strip(ui, look, strip);
        ui.advance_cursor_after_rect(strip);
        let through = match &self.picked { Some(Pick::Cell(k)) => way(&look.ports, *k), _ => BTreeSet::new() };
        let mut hit = false;
        kit::scroll(ui, "plan.ports.gear", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (ground, back) = (ui.available_rect_before_wrap(), ui.scope_id().with("ground"));
            let empty = ui.interact(ground.intersect(view), back, Sense::click());
            ui.add_space(PAD);
            let wide = ui.available_width() - 2.0 * PAD;
            let (points, gear): (Vec<&Gear>, Vec<&Gear>) = look.ports.gear.iter().partition(|g| g.role == "access point" && g.sockets.len() < 2);
            for g in gear {
                let parts: Vec<(&str, Vec<&Socket>)> = [(POWER, "Outlets"), (NETWORK, "Network")].into_iter().map(|(k, t)| (t, self.sockets(g, k))).filter(|p| !p.1.is_empty()).collect();
                // Under "Network" a WattBox is only something to plug in, and under "Power" a switch is.
                if parts.is_empty() || self.only == Some(NETWORK) && g.role == "power" && g.ports < 2 { continue }
                let n = across(wide - 2.0 * PAD);
                let cell = vec2((((wide - 2.0 * PAD) + GAP) / n as f32 - GAP).min(WIDEST), CELL.y);
                let titled = parts.len() > 1;
                let tall = TOP + PAD + parts.iter().map(|p| p.1.len().div_ceil(n) as f32 * (cell.y + GAP) + if titled { 20.0 } else { 0.0 }).sum::<f32>() + PAD - GAP;
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
                let r = Rect::from_min_size(pos2(r.left() + PAD, r.top()), vec2(wide, tall));
                hit |= self.card(ui, look, model, g, r, did);
                // Once its head has gone out at the top, it stays there as long as its ports are in sight.
                let up = view.top().min(r.bottom() - TOP);
                let head = (r.top() < view.top() && r.bottom() > view.top() + TOP / 2.0).then(|| Rect::from_min_size(pos2(r.left(), up), vec2(r.width(), TOP)));
                self.cover = head;
                let mut y = r.top() + TOP + PAD;
                for (title, v) in parts {
                    if titled { ui.painter().text(pos2(r.left() + PAD, y + 6.0), Align2::LEFT_CENTER, title, small(), colors().muted); y += 20.0 }
                    for (i, s) in v.iter().enumerate() {
                        let at = Rect::from_min_size(pos2(r.left() + PAD + (i % n) as f32 * (cell.x + GAP), y + (i / n) as f32 * (cell.y + GAP)), cell);
                        hit |= self.cell(ui, look, model, g, s, at, words, &through, did);
                    }
                    y += v.len().div_ceil(n) as f32 * (cell.y + GAP);
                }
                self.cover = None;
                if let Some(head) = head { hit |= self.head(ui, look, model, g, head, true, did) }
                ui.add_space(12.0);
            }
            if self.only != Some(POWER) && !points.is_empty() {
                // Small ones side by side: each has one plug, and the cell says where it comes from.
                let n = ((wide + 10.0) / 190.0).floor().max(1.0) as usize;
                let w = ((wide + 10.0) / n as f32 - 10.0).min(260.0);
                let tall = TOP + 6.0 + CELL.y + 8.0;
                for row in points.chunks(n) {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall + 10.0), Sense::hover());
                    for (i, g) in row.iter().enumerate() {
                        let r = Rect::from_min_size(pos2(r.left() + PAD + i as f32 * (w + 10.0), r.top()), vec2(w, tall));
                        hit |= self.card(ui, look, model, g, r, did);
                        if let Some(s) = g.sockets.first() { hit |= self.cell(ui, look, model, g, s, Rect::from_min_size(pos2(r.left() + 8.0, r.top() + TOP + 6.0), vec2(w - 16.0, CELL.y)), words, &through, did) }
                    }
                }
            }
            if empty.clicked() && !hit { self.pick(None) }
        });
        if self.armed.is_some() && ui.rect_contains_pointer(view) { ui.ctx().set_cursor_icon(CursorIcon::Crosshair) }
    }
    /// What was done last, under the gear and not over it: the next outlet stays in sight. Answers with the room that is left.
    fn told(&mut self, ui: &mut Ui) -> Rect {
        let all = ui.available_rect_before_wrap();
        let now = ui.input(|i| i.time);
        if self.said.as_ref().is_some_and(|s| now - s.1 > SAID) { self.said = None }
        let Some((text, since)) = &self.said else { return all };
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((SAID - (now - since)).max(0.02)));
        let c = colors();
        let g = ui.painter().layout(text.clone(), small(), c.text, (all.width() - 2.0 * PAD - 84.0).max(80.0));
        let band = all.split_top_bottom_at_y(all.bottom() - (g.size().y + 12.0).max(STRIP).min(all.height() / 3.0)).1;
        ui.painter().rect_filled(band, CornerRadius::ZERO, c.raised);
        ui.painter().hline(band.x_range(), band.top(), Stroke::new(1.0, c.line));
        Icon::Ok.paint(ui.painter(), pos2(band.left() + PAD + 6.0, band.center().y), 13.0, Icon::Ok.hue());
        let at = Rect::from_min_size(pos2(band.left() + PAD + 20.0, band.center().y - g.size().y / 2.0), g.size());
        ui.interact(at, ui.scope_id().with("told"), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
        ui.painter().with_clip_rect(band).galley(at.min, g, c.text);
        let right = Rect::from_min_max(pos2(band.right() - 60.0, band.top()), band.max - vec2(PAD, 0.0));
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("undo").layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| if controls::link(ui, "Undo").clicked() { self.back = true });
        if self.back { self.said = None }
        Rect::from_min_max(all.min, pos2(all.right(), band.top()))
    }
    /// What comes next, in one line above the gear.
    fn strip(&self, ui: &Ui, look: &Look, r: Rect) {
        let c = colors();
        let (text, on) = match &self.armed {
            Some(Grab::Cell(k)) => (look.ports.find(*k).map_or(String::new(), |(g, s)| asks(g, s)), true),
            Some(h) => (format!("Click where {} goes. Esc stops", self.called(h, look)), true),
            None => ("Click a free port or outlet, then the port or device it goes to".into(), false),
        };
        if on { ui.painter().rect_filled(r, CornerRadius::ZERO, c.accent_soft); }
        // In a small window the words that matter most, and all of them for whoever cannot see it.
        let short = match &self.armed { _ if r.width() > 420.0 => text.clone(), Some(Grab::Cell(k)) => look.ports.find(*k).map_or(String::new(), |(_, s)| format!("{}: to where? Esc stops", hole(&s.name))), Some(_) => text.clone(), None => "Click a free port or outlet".into() };
        let g = cut(ui, &short, if on { FontId::new(sizes().small + 0.5, medium()) } else { small() }, if on { c.strong } else { c.muted }, r.width() - 2.0 * PAD);
        ui.interact(r, ui.scope_id().with("strip"), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
        ui.painter().galley(pos2(r.left() + PAD, r.center().y - g.size().y / 2.0), g, c.text);
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, c.line));
    }
    fn called(&self, h: &Grab, look: &Look) -> String { match h { Grab::Wait(d, _) => look.said(d), Grab::Cell(k) => look.ports.find(*k).map_or(String::new(), |(g, s)| if s.cable.is_some() && !is_panel(g) { called(&s.to.room, &s.to.name) } else { format!("{} of {}", low(&s.name), g.name) }) } }
    /// What letting go here would do.
    fn puts(h: &Grab, onto: Result<i64, &Gear>) -> Option<Hand> {
        Some(match (h, onto) {
            (Grab::Wait(d, k), Ok(at)) => Hand::Plug(at, d.clone(), k.clone()),
            (Grab::Wait(d, k), Err(g)) => Hand::PlugOnto(g.full.clone(), d.clone(), k.clone()),
            (Grab::Cell(a), Ok(b)) => { if *a == b { return None } Hand::Join(*a, b) }
            (Grab::Cell(a), Err(g)) => Hand::Onto(*a, wires::card(&g.full, wires::Place::Device)),
        })
    }
    /// Something held rests here, or waits for a click here: what comes of it. The second is whether it fits.
    fn over(&mut self, ui: &Ui, look: &Look, model: &Model, r: Rect, resp: &Response, onto: Result<i64, &Gear>, did: &mut Did) -> Option<(Grab, bool)> {
        let try_it = |h: &Grab| match Self::puts(h, onto) { None => Err(String::new()), Some(h) => model.step(look, h, None, View::Ports).unwrap_or(Err("This is gone".into())).map(|_| ()) };
        if let Some(h) = self.armed.clone().filter(|_| drag::held(ui.ctx()).is_none()) {
            if !resp.hovered() { return None }
            if let Grab::Cell(a) = h { return self.meets(look, model, a, onto).then_some((h, true)) }
            let ok = try_it(&h).is_ok();
            if resp.clicked() { did.hand = Self::puts(&h, onto); if ok { self.armed = None } }
            return Some((h, ok));
        }
        let o = drag::over(ui, r, |h| h.data::<Grab>().filter(|_| h.kind == KIND).ok_or("This does not go into a port".to_string()).and_then(try_it))?;
        let h = o.held.data::<Grab>()?.clone();
        // Let go where it does not fit: the reason stays on screen, as in the two other views.
        if o.dropped || !o.ok && ui.input(|i| i.pointer.any_released()) { did.hand = Self::puts(&h, onto) }
        Some((h, o.ok))
    }
    /// Whether a click here connects the port in the hand: only what is free, and never the piece it is on. So looking around breaks nothing.
    fn meets(&self, look: &Look, model: &Model, a: i64, onto: Result<i64, &Gear>) -> bool {
        let Some((g, s)) = look.ports.find(a) else { return false };
        match onto {
            Ok(b) => look.ports.find(b).is_some_and(|(x, t)| x.full != g.full && t.kind == s.kind && open(x, t)) && match (model.end(a), model.end(b)) { (Some(x), Some(y)) => wires::free_for(look, &model.ends, x, y), _ => true },
            // A device with one plug has to have it free; a switch says itself when it is full.
            Err(x) => x.full != g.full && if s.kind == POWER { !is_panel(x) && !model.ends.iter().any(|e| e.at == x.full && e.plugs() == Some(POWER) && !e.gives && !e.lines.is_empty()) } else { x.ports > 1 || x.sockets.iter().any(|t| t.kind == NETWORK && t.free) },
        }
    }
    /// Whether this can never be, whatever is plugged in now: then a click says why.
    fn never(look: &Look, model: &Model, h: &Hand) -> bool { matches!(model.step(look, h.clone(), None, View::Ports), Some(Err(_))) }
    /// The box of one piece, with its head. Answers whether the pointer is on it.
    fn card(&mut self, ui: &mut Ui, look: &Look, model: &Model, g: &Gear, r: Rect, did: &mut Did) -> bool {
        let c = colors();
        let on = self.picked == Some(Pick::Gear(g.full.clone()));
        if on && std::mem::take(&mut self.reveal) { ui.scroll_to_rect(r, None) }
        ui.painter().rect(r, CornerRadius::same(8), c.raised, if on { Stroke::new(1.5, c.accent) } else { Stroke::new(1.0, c.line) }, StrokeKind::Inside);
        self.head(ui, look, model, g, Rect::from_min_size(r.min, vec2(r.width(), TOP)), false, did)
    }
    /// The head of a piece. `again`: a second time, over its ports, because the first one is out of sight.
    #[allow(clippy::too_many_arguments)]
    fn head(&mut self, ui: &mut Ui, look: &Look, model: &Model, g: &Gear, top: Rect, again: bool, did: &mut Did) -> bool {
        let c = colors();
        let r = top;
        let resp = ui.interact(top, ui.scope_id().with(("gear", &g.full, again)), Sense::click());
        let on = self.picked == Some(Pick::Gear(g.full.clone()));
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, if again { format!("{}, whose ports are below", numbered(&g.number, &g.name)) } else { numbered(&g.number, &g.name) }));
        let armed = self.armed.clone();
        let over = self.over(ui, look, model, top, &resp, Err(g), did);
        let onto = |a: i64| Hand::Onto(a, wires::card(&g.full, wires::Place::Device));
        if resp.clicked() { match armed { Some(Grab::Cell(a)) if self.meets(look, model, a, Err(g)) || !self.itself && Self::never(look, model, &onto(a)) => self.put(onto(a), a, false, did), Some(Grab::Wait(..)) => {} _ => self.pick(Some(Pick::Gear(g.full.clone()))) } }
        let p = ui.painter();
        if again { p.rect(r, CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, c.raised, Stroke::new(1.0, if on { c.accent } else { c.line_strong }), StrokeKind::Inside); }
        if let Some((_, ok)) = &over { p.rect_stroke(r, CornerRadius::same(8), if *ok { Stroke::new(2.0, c.accent) } else { Stroke::new(1.5, c.danger) }, StrokeKind::Inside); }
        if matches!(over, Some((_, true))) { p.rect_filled(top.shrink(2.0), CornerRadius::same(7), c.accent_soft); } else if resp.hovered() && !on { p.rect_filled(top.shrink(1.0), CornerRadius::same(7), c.row_hover); }
        p.hline(r.x_range().shrink(1.0), top.bottom(), Stroke::new(1.0, c.line));
        let y = top.center().y;
        let i = if g.role == "power" { Icon::Outlet } else { icon(&g.icon) };
        i.paint(p, pos2(r.left() + 18.0, y), sizes().icon, i.hue());
        // One plug only: its cell says whether it is free.
        let free = if g.sockets.len() < 2 { String::new() } else { let (f, n, guess) = if self.only == Some(NETWORK) || self.only.is_none() && g.role != "power" { (g.free_ports, g.ports, g.guess_ports) } else { (g.free_outlets, g.outlets, g.guess_outlets) }; format!("{f} of {n}{} free", if guess { "?" } else { "" }) };
        let s = cut(ui, &free, small(), c.muted, r.width() * 0.5);
        let end = r.right() - 12.0 - s.size().x;
        p.galley(pos2(end, y - s.size().y / 2.0), s, c.muted);
        let mut x = r.left() + 34.0;
        for (text, font, ink) in [(g.number.clone(), FontId::new(sizes().small, medium()), c.muted), (g.name.clone(), FontId::new(sizes().font, semibold()), c.strong), ([g.room.as_str(), g.model.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "), small(), c.muted)] {
            let left = end - 10.0 - x;
            if text.is_empty() || left < 24.0 { continue }
            let t = cut(ui, &text, font, ink, left);
            p.galley(pos2(x, y - t.size().y / 2.0), t.clone(), ink);
            x += t.size().x + 8.0;
        }
        let hovered = resp.hovered();
        if over.is_none() { resp.clone().on_hover_text(format!("{}\n{}\nClick it to say how many it has. Drop something here for the next free one", called(&g.room, &g.name), if g.model.is_empty() { "Nobody said which model it is" } else { &g.model }).replace("\n\n", "\n")); }
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            if menu::item(ui, Icon::List, "Show it in the list", "").clicked() { (did.other, did.over) = (Some((wires::card(&g.full, wires::Place::Device), None)), Some(View::List)) }
            if menu::item(ui, Icon::Compare, "Show it on the map", "").clicked() { (did.other, did.over) = (Some((wires::card(&g.full, wires::Place::Device), None)), Some(View::Map)) }
            if menu::item(ui, Icon::Eye, "Show this device", "").clicked() { did.act = Some(Act::Device(g.full.clone())) }
        });
        hovered
    }
    /// One port or outlet.
    #[allow(clippy::too_many_arguments)]
    fn cell(&mut self, ui: &mut Ui, look: &Look, model: &Model, g: &Gear, s: &Socket, r: Rect, words: &[String], through: &BTreeSet<i64>, did: &mut Did) -> bool {
        let c = colors();
        let k = key(g, s);
        let fed = comes(g, s);
        let resp = ui.interact(r, ui.scope_id().with(("socket", k)), Sense::click_and_drag());
        let on = self.picked == Some(Pick::Cell(k));
        let taken = !empty(g, s);
        let from = fed.filter(|f| f.cable.is_some()).map_or(String::new(), |f| format!("from {}", f.label));
        let says = if s.cable.is_none() && !from.is_empty() { from.as_str() } else if !s.text.is_empty() { s.text.as_str() } else if taken { s.to.name.as_str() } else if s.write.is_empty() { "Not plugged in" } else { "free" };
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{}, {}: {says}", g.name, hole(&s.name))));
        let armed = self.armed.clone();
        // What is behind the head that stays in sight is not meant.
        let behind = self.cover.is_some_and(|c| ui.rect_contains_pointer(c));
        let over = if behind { None } else { self.over(ui, look, model, r, &resp, Ok(k), did) };
        if resp.drag_started() {
            self.pick(Some(Pick::Cell(k)));
            let what = Grab::Cell(k);
            drag::lift(ui.ctx(), Held::new(KIND, vec![k], &self.called(&what, look), if taken { icon(&s.to.icon) } else if s.kind == POWER { Icon::Outlet } else { Icon::Ethernet }).with(what));
        }
        if !matches!(armed, Some(Grab::Wait(..))) {
            let twice = controls::twice(&resp);
            // On a free one where it can never go, it is said why. A taken one shows what it has.
            let join = |a: i64| if model.end(k).is_some() { Hand::Join(a, k) } else { Hand::Plug(a, g.full.clone(), s.kind.clone()) };
            if resp.clicked() && let Some(Grab::Cell(a)) = armed && a != k && (self.meets(look, model, a, Ok(k)) || !self.itself && open(g, s) && Self::never(look, model, &join(a))) { self.put(join(a), a, false, did) }
            else if resp.clicked() && self.typing != Some(k) { if self.picked != Some(Pick::Cell(k)) || self.armed.is_none() { self.take(&look.ports, k) } }
            if twice { if taken { (self.typing, self.begin) = (Some(k), true) } else { self.begin = true } }
        }
        if on && std::mem::take(&mut self.reveal) { ui.scroll_to_rect(Rect::from_min_max(r.min - vec2(0.0, TOP + 8.0), r.max + vec2(0.0, 30.0)), None) }
        let gone = drag::held(ui.ctx()).is_some_and(|h| h.data::<Grab>() == Some(&Grab::Cell(k)));
        let hit = found(s, words) || fed.is_some_and(|f| found(f, words));
        let (problem, soft) = fed.filter(|f| !f.problem.is_empty() && (s.problem.is_empty() || !f.soft)).map_or((&s.problem, s.soft), |f| (&f.problem, f.soft));
        let mut p = ui.painter().clone();
        if gone || !words.is_empty() && !hit { p.set_opacity(0.35) }
        let fill = if on { c.accent_soft } else if taken { c.pane } else { Color32::TRANSPARENT };
        let edge = match &over {
            Some((_, true)) => Stroke::new(2.0, c.accent),
            Some((h, false)) if *h != Grab::Cell(k) => Stroke::new(1.5, c.danger),
            _ if on => Stroke::new(2.0, c.accent),
            _ if !problem.is_empty() => Stroke::new(1.5, if soft { c.warn } else { c.danger }),
            _ if through.contains(&k) => Stroke::new(1.0, c.accent),
            _ if hit || resp.has_focus() => Stroke::new(1.5, c.focus),
            _ if resp.hovered() => Stroke::new(1.0, c.muted),
            _ => Stroke::new(1.0, if taken { c.line_strong } else { c.line }),
        };
        // One side of a patch panel's port is still open.
        let half = taken && is_panel(g) && open(g, s);
        p.rect(r, CornerRadius::same(if s.kind == POWER { 9 } else { 3 }), fill, if half { Stroke::NONE } else { edge }, StrokeKind::Inside);
        if half { let b = r.shrink(0.5); p.extend(egui::Shape::dashed_line(&[b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()], edge, 4.0, 3.0)); }
        let y = r.top() + 14.0;
        let hue = if taken { ink(&s.kind) } else { c.faint };
        if s.kind == POWER { outlet(&p, pos2(r.left() + 16.0, y), hue, taken, c.pane) } else { jack(&p, pos2(r.left() + 16.0, y), hue, taken, c.pane) }
        let mut right = r.right() - 7.0;
        if s.poe { Icon::Relay.paint(&p, pos2(right - 5.0, y), 11.0, c.amber); right -= 14.0 }
        let wide = |t: &str| ui.painter().layout_no_wrap(t.to_string(), FontId::new(sizes().small + 0.5, medium()), c.text).size().x;
        // The name goes before the arrow where there is no room for both.
        if only_in(s) && !s.write.is_empty() && r.left() + 30.0 + wide(&s.short) < right - 12.0 { Icon::Down.paint(&p, pos2(right - 5.0, y), 11.0, c.muted); right -= 14.0 }
        let name = if s.short.is_empty() { "Network" } else { &s.short };
        let x = put_with(ui, &p, pos2(r.left() + 28.0, y), name, FontId::new(sizes().small + 0.5, medium()), if taken { c.strong } else { c.muted }, right - r.left() - 28.0);
        // Somebody wrote a label of his own: which device it is stays in sight.
        if is_panel(g) { put_with(ui, &p, pos2(x + 6.0, y), fed.filter(|f| f.cable.is_some()).map_or("", |f| &f.label), small(), c.muted, right - x - 6.0); }
        else if s.typed && taken { put_with(ui, &p, pos2(x + 6.0, y), &far(s).number, small(), c.muted, right - x - 6.0); }
        let below = Rect::from_min_max(pos2(r.left() + 3.0, r.top() + 24.0), r.max - vec2(3.0, 3.0));
        if self.typing == Some(k) {
            let first = std::mem::take(&mut self.begin);
            // Of a patch panel's port with only a patch cord in it, that is what has a label.
            let (s, k) = match fed { Some(f) if s.cable.is_none() && f.cable.is_some() => (f, key(g, f)), _ => (s, k) };
            let made = if s.typed { "" } else { s.text.as_str() };
            let (new, left) = ui.scope_builder(UiBuilder::new().max_rect(below).id_salt(("typing", k)), |ui| typed(ui, &format!("Label on {} of {}", low(&s.name), g.name), if s.typed { &s.label } else { "" }, made, below.width(), first)).inner;
            if let Some(t) = new { did.hand = Some(Hand::Label(k, true, t)) }
            if left && !first { self.typing = None }
            return true;
        }
        let ghost = over.as_ref().filter(|(h, ok)| *ok && *h != Grab::Cell(k)).map(|(h, _)| self.short(h, look));
        let (text, tint) = match &ghost { Some(t) => (t.as_str(), c.accent), None if s.typed && !s.label.is_empty() => (s.label.as_str(), if taken { c.strong } else { c.muted }), None if s.cable.is_some() => (says, ink(&s.kind)), None if s.write.is_empty() => (if says == "Not plugged in" { "Unplugged" } else { says }, c.faint), _ => ("", c.faint) };
        if ghost.is_some() { p.set_opacity(0.8) }
        put_with(ui, &p, pos2(r.left() + 9.0, r.bottom() - 13.0), text, small(), tint, r.width() - 16.0);
        let hovered = resp.hovered();
        if over.is_none() && drag::held(ui.ctx()).is_none() { resp.clone().on_hover_text(tip(look, g, s)); }
        menu::context(&resp, |ui| self.cell_menu(ui, look, g, s, k, did));
        hovered
    }
    /// What a cell will say with this in it.
    fn short(&self, h: &Grab, look: &Look) -> String {
        match h {
            Grab::Wait(d, k) => look.ports.waiting.iter().find(|w| w.full == *d && w.kind == *k).map_or_else(|| look.said(d), |w| numbered(&w.number, &w.name)),
            Grab::Cell(k) => look.ports.find(*k).map_or(String::new(), |(g, s)| if s.cable.is_some() && !s.write.is_empty() { s.text.clone() } else if !s.write.is_empty() { format!("{}-{}", g.number, s.write.replace(' ', "")) } else { numbered(&g.number, &g.name) }),
        }
    }
    fn cell_menu(&mut self, ui: &mut Ui, look: &Look, g: &Gear, s: &Socket, k: i64, did: &mut Did) {
        let card = wires::card(&g.full, wires::Place::Device);
        if !empty(g, s) {
            match comes(g, s).filter(|f| f.cable.is_some()) {
                // Two cables in one port: each goes by itself.
                Some(f) => {
                    if menu::danger(ui, Icon::Unbind, &format!("Unplug {}", f.to.name), "Del").clicked() { did.hand = Some(Hand::Clear(key(g, f))) }
                    if s.cable.is_some() && menu::danger(ui, Icon::Unbind, &format!("Unplug {}", thing(&s.to, &g.room)), "").clicked() { did.hand = Some(Hand::Clear(k)) }
                }
                None => if menu::danger(ui, Icon::Unbind, "Unplug", "Del").clicked() { did.hand = Some(Hand::Clear(k)) },
            }
            if !s.write.is_empty() {
                let to = beside(g, s, 1).or_else(|| beside(g, s, -1));
                if menu::item_with(ui, Icon::Right, "Move to the next free one", "Right", None, if to.is_none() { "None is free" } else { "" }).clicked() && let Some(t) = to { did.hand = Some(Hand::Join(k, key(g, t))) }
            }
            if menu::item(ui, Icon::Rename, "Label it...", "Enter").clicked() { self.pick(Some(Pick::Cell(k))); (self.typing, self.begin) = (Some(k), true) }
            menu::separator(ui);
            if menu::item(ui, Icon::Compare, "Show it on the map", "").clicked() { (did.other, did.over) = (Some((card, Some(k))), Some(View::Map)) }
            if menu::item(ui, Icon::List, "Show it in the list", "").clicked() { (did.other, did.over) = (Some((card, Some(k))), Some(View::List)) }
            let device = if s.cable.is_some() { far(s) } else { comes(g, s).map_or(&s.to, far) };
            if menu::item(ui, Icon::Eye, "Show this device", "").clicked() { did.act = Some(Act::Device(device.full.clone())) }
            return;
        }
        // An access point is plugged in at the other end: into any port that is free.
        if s.write.is_empty() {
            if menu::item(ui, Icon::Controller, "Plug it in where it goes best", "").clicked() { did.hand = Some(Hand::Fill(Some((g.full.clone(), s.kind.clone())))) }
            if menu::item(ui, Icon::Eye, "Show this device", "").clicked() { did.act = Some(Act::Device(g.full.clone())) }
            return;
        }
        let v = finds(look, g, s, "");
        if v.is_empty() { menu::item_with(ui, Icon::Bind, "Nothing waits for this", "", None, "Click it and type what goes in"); }
        for h in v { if menu::item(ui, h.icon, &called(&h.room, &h.name), "").clicked() && let Does::Put(x) = h.does { self.picked = Some(Pick::Cell(k)); self.put(x, k, false, did) } }
        menu::separator(ui);
        if menu::item(ui, Icon::Rename, "Label it...", "").clicked() { self.pick(Some(Pick::Cell(k))); (self.typing, self.begin) = (Some(k), true) }
    }
    fn keys(&mut self, ui: &Ui, look: &Look, did: &mut Did) {
        if ui.ctx().text_edit_focused() || self.typing.is_some() || ui.memory(|m| m.top_modal_layer().is_some()) || drag::held(ui.ctx()).is_some() || egui::Popup::is_any_open(ui.ctx()) { return }
        let press = |k: Key| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if press(Key::Escape) { if self.armed.is_some() { self.armed = None; self.typed.clear() } else { self.pick(None) } return }
        let Some(Pick::Cell(k)) = self.picked else { return };
        let Some((g, s)) = look.ports.find(k) else { return };
        let taken = !empty(g, s);
        // Letters go into the field that finds what goes here, wherever the cursor is.
        if self.armed == Some(Grab::Cell(k)) {
            let text: String = ui.input_mut(|i| { let mut t = String::new(); i.events.retain(|e| if let egui::Event::Text(x) = e { t.push_str(x); false } else { true }); t });
            if !text.trim().is_empty() { self.typed.push_str(text.trim_start()); (self.begin, self.row) = (true, None); ui.ctx().request_repaint(); return }
        }
        if (press(Key::Delete) || press(Key::Backspace)) && taken { did.hand = Some(Hand::Clear(pulls(g, s))); return }
        if press(Key::Enter) { if taken { self.typing = Some(k) } else { self.armed = Some(Grab::Cell(k)) } self.begin = true; ui.ctx().request_repaint(); return }
        if s.write.is_empty() { return }
        let by = if press(Key::ArrowRight) || press(Key::ArrowDown) { 1 } else if press(Key::ArrowLeft) || press(Key::ArrowUp) { -1 } else { return };
        if taken {
            if let Some(t) = beside(g, s, by) { did.hand = Some(Hand::Join(k, key(g, t))) }
        } else {
            let v = cells(g, &s.kind);
            if let Some(n) = v.iter().position(|x| x.name == s.name).and_then(|i| v.get(i.checked_add_signed(by as isize)?)) { self.take(&look.ports, key(g, n)); self.reveal = true }
        }
    }

    // ------------------------------------------------------------ at the right: what is picked
    fn cell_about(&mut self, ui: &mut Ui, look: &Look, g: &Gear, s: &Socket, k: i64, did: &mut Did) {
        let own = !s.write.is_empty();
        let title = if own { format!("{} of {}", hole(&s.name), g.name) } else { called(&g.room, &g.name) };
        controls::pane_title(ui, &title, |ui| if controls::icon_button(ui, Icon::Close, "Close this").clicked() { self.pick(None) });
        kit::scroll(ui, "plan.ports.cell", |ui| controls::padded(ui, |ui| {
            let mut told: Vec<&str> = vec![];
            for h in [Some(s), comes(g, s)].into_iter().flatten() {
                let all = look.ports.problems.iter().filter(|x| x.full == g.full && hole(&x.socket) == hole(&h.name) && x.kind == h.kind).map(|x| (x.text.as_str(), x.soft));
                for (text, soft) in all.chain((!h.problem.is_empty()).then_some((h.problem.as_str(), h.soft))) { if !told.contains(&text) { told.push(text); note(ui, text, soft) } }
            }
            if let Some(f) = comes(g, s) {
                if empty(g, s) { self.finder(ui, look, g, s, k, did); self.spare(ui, s, k, did); return }
                for (h, what) in [(f, "Comes from"), (s, "Goes to")] {
                    ui.push_id(&h.name, |ui| if h.cable.is_none() { self.finder(ui, look, g, h, k, did) } else { self.on_it(ui, look, g, h, what, did) });
                    if h.way == "in" { ui.add_space(6.0); ui.separator(); ui.add_space(4.0); }
                }
                return;
            }
            if s.cable.is_some() { self.on_it(ui, look, g, s, if s.kind == POWER { "Controls" } else if s.from { "Goes to" } else { "Comes from" }, did); return }
            self.finder(ui, look, g, s, k, did);
            if own { self.spare(ui, s, k, did) } else {
                ui.add_space(4.0);
                if controls::button(ui, Icon::Controller, "Plug it in where it goes best").clicked() { did.hand = Some(Hand::Fill(Some((g.full.clone(), s.kind.clone())))) }
            }
        }));
    }
    fn spare(&mut self, ui: &mut Ui, s: &Socket, k: i64, did: &mut Did) {
        ui.add_space(8.0);
        controls::hint(ui, "Label");
        let name = if s.kind == POWER { "Label on the outlet" } else { "Label on the port" };
        if let Some(t) = controls::typed(ui, name, &s.label, "Spare, or something else", 0.0) { did.hand = Some(Hand::Label(k, true, t)) }
    }
    /// Shows the place where the other end of a cable is: its port, its card, or the device.
    fn go(&mut self, look: &Look, o: &Other, kind: &str, did: &mut Did) {
        let p = cell_at(&look.ports, &o.full, kind, &o.end).filter(|k| look.ports.find(*k).is_some_and(|(_, s)| !s.write.is_empty())).map(Pick::Cell).or_else(|| look.ports.gear.iter().find(|g| g.full == o.full).map(|g| Pick::Gear(g.full.clone())));
        match p { Some(p) => { if self.only.is_some_and(|k| k != kind) { self.only = None } self.pick(Some(p)); self.reveal = true } None => did.act = Some(Act::Device(o.full.clone())) }
    }
    /// What is in a port or an outlet, and all that can be said of its cable.
    fn on_it(&mut self, ui: &mut Ui, look: &Look, g: &Gear, s: &Socket, what: &str, did: &mut Did) {
        let k = key(g, s);
        let o = far(s).clone();
        let power = s.kind == POWER;
        controls::hint(ui, what);
        let lost = look.ports.gear.iter().any(|x| x.full == o.full && is_panel(x));
        ui.horizontal(|ui| {
            icon(&o.icon).show(ui);
            let t = egui::Button::new(egui::RichText::new(thing(&o, &g.room)).font(FontId::new(sizes().font + 1.5, semibold())).color(colors().accent_hover)).frame(false).wrap();
            if ui.add(t).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Show it").clicked() { self.go(look, &o, &s.kind, did) }
        });
        if lost { controls::hint(ui, "Nothing is behind it yet."); }
        for v in &s.via {
            // "Patch Panel 12": the panel by its name, and its port.
            let at = v.rsplit_once(' ').and_then(|(name, port)| way(&look.ports, k).into_iter().find(|x| look.ports.find(*x).is_some_and(|(p, t)| is_panel(p) && t.write == port && (v.ends_with(&format!("{} {port}", p.name)) || p.name == name))));
            ui.horizontal(|ui| { controls::hint(ui, "through"); if controls::link(ui, v).clicked() && let Some(x) = at { self.pick(Some(Pick::Cell(x))); self.reveal = true } });
        }
        if s.restarts.len() > 1 {
            ui.add_space(5.0);
            controls::hint(ui, "Restarts with it");
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.spacing_mut().interact_size.y = 18.0;
                for d in s.restarts.iter().skip(1).take(6) {
                    let (room, name) = look.parts(d);
                    if controls::link(ui, &if room == g.room { name.to_string() } else { look.said(d) }).clicked() { let o = Other { full: d.clone(), ..Default::default() }; self.go(look, &o, &s.kind, did) }
                }
                if s.restarts.len() > 7 { controls::hint(ui, &format!("and {} more", s.restarts.len() - 7)); }
            });
        }
        ui.add_space(6.0);
        let panel = is_panel(g);
        let (here, there) = match (s.write.is_empty(), power) { (false, true) => ("Label on the outlet", "Label at the other end"), (false, false) if panel && s.way == "in" => ("Label on the patch cord", ""), (false, false) => ("Label on the port", if panel { "" } else { "Label at the other end" }), _ => ("Label on its own end", "Label on the port") };
        controls::hint(ui, here);
        if let Some(t) = controls::typed(ui, here, if s.typed { &s.label } else { "" }, if s.typed { &s.text } else { &s.label }, 0.0) { did.hand = Some(Hand::Label(k, true, t)) }
        ui.add_space(3.0);
        if !there.is_empty() {
            controls::hint(ui, there);
            if let Some(t) = controls::typed(ui, there, if s.typed_there { &s.label_there } else { "" }, if s.typed_there { "" } else { &s.label_there }, 0.0) { did.hand = Some(Hand::Label(k, false, t)) }
            ui.add_space(3.0);
        }
        controls::hint(ui, "Cable");
        controls::value(ui, &format!("{}, {}", if s.wire.is_empty() { "New" } else { &s.wire }, signal(&s.kind).name()));
        ui.add_space(3.0);
        if !panel || !s.note.is_empty() {
            controls::hint(ui, "Note");
            if let Some(t) = controls::typed(ui, "Note", &s.note, "For the installers", 0.0) { did.hand = Some(Hand::Note(k, t)) }
        }
        ui.add_space(6.0);
        if controls::button(ui, Icon::Unbind, "Unplug").clicked() { did.hand = Some(Hand::Clear(k)) }
    }
    /// The field that finds what goes in here, and what it found. `k`: the cell.
    fn finder(&mut self, ui: &mut Ui, look: &Look, g: &Gear, s: &Socket, k: i64, did: &mut Did) {
        let ask = question(g, s);
        controls::hint(ui, ask);
        let me = ui.scope_id().with(("finder", k));
        let had = ui.memory(|m| m.has_focus(me));
        // The arrows are for the rows while somebody types.
        let by = if had { ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowDown) as i64 - i.count_and_consume_key(egui::Modifiers::NONE, Key::ArrowUp) as i64) } else { 0 };
        let was = self.typed.clone();
        let edit = egui::TextEdit::singleline(&mut self.typed).id(me).hint_text(egui::RichText::new("Type a name").color(colors().faint)).margin(egui::Margin::symmetric(8, 3)).align(Align2::LEFT_CENTER).desired_width(ui.available_width() - 16.0);
        let r = controls::named(ui.add_sized(vec2(ui.available_width(), sizes().control), edit), ask);
        if self.typed != was { self.row = None }
        if std::mem::take(&mut self.begin) {
            r.request_focus();
            // What was typed somewhere in the view stands there already: go on behind it.
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), me).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(self.typed.chars().count()))));
            st.store(ui.ctx(), me);
        }
        if r.has_focus() && self.armed.is_none() { self.armed = Some(Grab::Cell(k)) }
        if r.lost_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            // First the words go, then what is in the hand.
            if self.typed.trim().is_empty() { self.armed = None } else { r.request_focus() }
            self.typed.clear();
            self.row = None;
        }
        let words = !self.typed.trim().is_empty();
        let hits = finds(look, g, s, &self.typed);
        let more = if words || s.kind == POWER { vec![] } else { pieces(look, g, s) };
        // The rows in the order they stand, with the ports of the piece that is open.
        let mut rows: Vec<(Hit, bool)> = hits.into_iter().map(|h| (h, false)).collect();
        let first = rows.len();
        for h in more {
            let ports = match &h.does { Does::Open(f) if self.opened.as_ref() == Some(f) => look.ports.gear.iter().find(|x| x.full == *f).map(|x| ports_of(look, g, s, x).into_iter().filter(|t| free_here(g, s, x, t)).map(|t| port_hit(g, s, x, t)).collect::<Vec<_>>()), _ => None };
            rows.push((h, false));
            rows.extend(ports.into_iter().flatten().map(|h| (h, true)));
        }
        let most = if words { 14 } else { rows.len() };
        let over = rows.len().saturating_sub(most);
        rows.truncate(most);
        let nobody = words && rows.iter().all(|(h, _)| matches!(h.does, Does::Put(Hand::Label(..))));
        if by != 0 && !rows.is_empty() { self.row = Some((self.row.map_or(if words && !nobody { 0 } else { -1 }, |r| r as i64) + by).clamp(0, rows.len() as i64 - 1) as usize) }
        // With words the first one is chosen already. But not to write on it what nobody found: that is for a person to choose.
        let on = self.row.or((words && !nobody).then_some(0));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(3.0);
        if nobody { ui.add_space(3.0); note(ui, &format!("{}.", why_not(look, g, s, &self.typed)), true) }
        let mut done = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (h, inner)) in rows.iter().enumerate() {
                if i == first && !words { ui.add_space(9.0); controls::hint(ui, "Ports"); ui.add_space(3.0); }
                let r = row(ui, ("hit", i), &called(&h.room, &h.name), (&h.name, &h.room, &h.side), on == Some(i), if *inner { Icon::None } else { h.icon });
                if on == Some(i) && by != 0 { r.scroll_to_me(None) }
                if r.clicked() { done = Some((h.does.clone(), false)) }
            }
            if over > 0 { controls::hint(ui, &format!("and {over} more. Type another word")); }
            if rows.is_empty() && !words { controls::hint(ui, if s.kind == POWER { "Nothing waits for an outlet. Type the name of a device." } else if only_in(s) { "Nothing in this plan gives a cable yet. Add a modem, a router or a switch." } else { "Nothing waits for a port. Type the name of a device." }); }
        });
        if enter { match on.and_then(|i| rows.get(i)) { Some((h, _)) => done = Some((h.does.clone(), true)), None if words => { self.begin = true; ui.ctx().request_repaint() } None => {} } }
        match done {
            Some((Does::Put(h), next)) => self.put(h, k, next, did),
            Some((Does::Open(f), _)) => { self.opened = (self.opened.as_ref() != Some(&f)).then_some(f); self.row = None }
            None => {}
        }
    }
    fn gear_about(&mut self, ui: &mut Ui, look: &Look, model: &Model, g: &Gear, did: &mut Did) {
        controls::pane_title(ui, &g.name, |ui| if controls::icon_button(ui, Icon::Close, "Close this").clicked() { self.pick(None) });
        kit::scroll(ui, "plan.ports.about", |ui| controls::padded(ui, |ui| {
            for (i, x) in look.ports.problems.iter().filter(|x| x.full == g.full && x.socket.is_empty()).enumerate() {
                note(ui, &x.text, x.soft);
                let Some((gone, far)) = x.cable.and_then(|c| model.adrift(look, c)) else { continue };
                let (a, b) = if gone.gives { (gone.key(), far.key()) } else { (far.key(), gone.key()) };
                ui.push_id(("gone", i), |ui| ui.horizontal(|ui| {
                    ui.add_space(sizes().icon + 8.0);
                    let free = gone.plugs().and_then(|k| wires::next_free(look, &gone.at, k, &far.at));
                    if let Some(f) = free && controls::link(ui, &format!("Move to {}", low(&f.name))).clicked() { (did.hand, self.stay) = (Some(Hand::Next(a, b)), true) }
                    if controls::link(ui, "Unplug").clicked() { (did.hand, self.stay) = (Some(Hand::Cut(a, b)), true) }
                }));
                ui.add_space(5.0);
            }
            for (kind, title, part, n, guess) in [(NETWORK, "Ports", "ports", g.ports, g.guess_ports), (POWER, "Outlets", "outlets", g.outlets, g.guess_outlets)] {
                if n > 0 || guess || kind == POWER && g.role == "power" { ui.push_id(part, |ui| self.count(ui, look, g, kind, title, part, n, guess, did)); }
            }
            if g.role == "switch" || g.role == "router" {
                controls::hint(ui, "Gives power (PoE)");
                let mut now = g.gives_poe.clone();
                if controls::segments(ui, &mut now, &[("yes".to_string(), "Yes"), ("no".into(), "No"), (String::new(), "Not known")]) { did.hand = Some(Hand::Poe(g.full.clone(), match now.as_str() { "yes" => json!(true), "no" => json!(false), _ => Value::Null })) }
                if g.guess_poe && !g.gives_poe.is_empty() { controls::hint(ui, "A guess from the name of the model."); }
                let with: Vec<&Socket> = g.sockets.iter().filter(|s| s.poe).collect();
                let giving = g.sockets.iter().filter(|s| s.kind == NETWORK && !s.sfp && s.way != "in").count();
                if let (Some(a), Some(b)) = (with.first(), with.last()) && with.len() < giving { controls::hint(ui, &format!("{} to {} give power.", a.name, b.short)); }
                ui.add_space(5.0);
            }
            if g.role == "access point" {
                // It waits for no outlet when its power comes over the cable.
                let mut on = !look.ports.waiting.iter().any(|w| w.full == g.full && w.kind == POWER) && !model.ends.iter().any(|e| e.at == g.full && e.plugs() == Some(POWER));
                if controls::switch(ui, &mut on, "Gets its power over the network cable").changed() { did.hand = Some(Hand::Poe(g.full.clone(), json!(on))) }
                ui.add_space(5.0);
            }
            let d = look.device(&g.full);
            if let Some(d) = d {
                controls::hint(ui, "Name");
                if let Some(v) = controls::typed(ui, "Name", &d.name, "", 0.0) && !v.trim().is_empty() {
                    if v.contains(['/', ':']) { kit::toast::info(ui.ctx(), "No / or : in a name") } else { self.waits_for_new(look); did.act = Some(Act::Names(Do::RenameDevice(d.full.clone(), v.trim().into()))) }
                }
                controls::hint(ui, "Room");
                let rooms: Vec<(String, &str)> = look.floors.iter().flat_map(|f| &f.rooms).map(|r| (r.name.clone(), r.name.as_str())).collect();
                let mut room = d.room.clone();
                if controls::choice(ui, "Room", &mut room, &rooms, 0.0) { self.waits_for_new(look); did.act = Some(Act::Names(Do::MoveDevice(d.full.clone(), room))) }
                controls::hint(ui, "Model");
                if d.driver.is_empty() || d.plain { if let Some(v) = controls::typed(ui, "Model", &d.model, "As it stands on its label", 0.0) { did.act = Some(Act::Set(d.full.clone(), Field::Model, v)) } } else { controls::value(ui, &d.model); }
                ui.add_space(5.0);
            }
            if let Some(d) = look.device(&g.full) {
                if controls::link(ui, "Show this device").clicked() { did.act = Some(Act::Device(d.full.clone())) }
                if look.racks.iter().any(|r| r.gear.iter().any(|x| x.full == g.full || x.holds.iter().any(|h| h.full == g.full))) && controls::link(ui, "Show it in the rack").clicked() { did.act = Some(Act::Rack(d.full.clone())) }
            }
        }));
    }
    /// How many it has, or how they are called.
    #[allow(clippy::too_many_arguments)]
    fn count(&mut self, ui: &mut Ui, look: &Look, g: &Gear, kind: &'static str, title: &str, part: &'static str, n: usize, guess: bool, did: &mut Did) {
        let now = counted(g, kind);
        let me = (g.full.clone(), kind);
        controls::hint(ui, title);
        if now.is_number() && self.naming.as_ref() != Some(&me) {
            // Not fewer than the highest one that is in use.
            let mine = cells(g, kind);
            let last = mine.iter().rposition(|s| !empty(g, s) || s.typed).map_or(1, |i| i + 1);
            let why = mine.get(last - 1).filter(|s| !empty(g, s) || s.typed).map_or("One is the least".into(), |s| format!("{} is in use", hole(&s.name)));
            ui.horizontal_wrapped(|ui| {
                if controls::button_with(ui, Icon::Remove, "", controls::Tone::Normal, n > last, &why).on_hover_text("One less").clicked() { did.hand = Some(Hand::Count(g.full.clone(), part, json!(n - 1))) }
                if let Some(v) = controls::typed(ui, &format!("Number of {}", title.to_lowercase()), &n.to_string(), "", 46.0) {
                    match v.trim().parse::<usize>() {
                        Ok(v) if v < last => kit::toast::info(ui.ctx(), format!("{why}. Unplug it first")),
                        Ok(v) if v <= MOST => did.hand = Some(Hand::Count(g.full.clone(), part, json!(v))),
                        _ => kit::toast::info(ui.ctx(), format!("A number up to {MOST}")),
                    }
                }
                if controls::button_with(ui, Icon::Add, "", controls::Tone::Normal, n < MOST, "That is the most").on_hover_text("One more").clicked() { did.hand = Some(Hand::Count(g.full.clone(), part, json!(n + 1))) }
                if controls::link(ui, "Name them...").clicked() { (self.naming, self.begin) = (Some(me.clone()), true) }
            });
        } else {
            let text = match &now { Value::Array(a) => a.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).collect::<Vec<_>>().join(", "), v => v.to_string() };
            let first = self.naming.as_ref() == Some(&me) && std::mem::take(&mut self.begin);
            let (new, left) = typed(ui, &format!("Names of the {}", title.to_lowercase()), &text, "WAN, LAN 1, LAN 2", ui.available_width(), first);
            if let Some(t) = new { match names(&t) { Ok(v) => did.hand = Some(Hand::Count(g.full.clone(), part, v)), Err(why) => kit::toast::info(ui.ctx(), why) } }
            if left && !first { self.naming = None }
            controls::hint(ui, "With commas between them. A number stands for so many numbered ones.");
        }
        // The device itself was asked: that is no guess.
        let real = self.counts.get(&me).copied();
        if let Some(r) = real.filter(|r| *r != n) {
            let last = cells(g, kind).iter().rposition(|s| !empty(g, s) || s.typed).map_or(0, |i| i + 1);
            if controls::button_with(ui, Icon::Download, &format!("It has {r}: take that"), controls::Tone::Primary, r >= last && r <= MOST, "More of them are in use in the plan. Unplug those first").on_hover_text("The device or OvrC says so").clicked() { did.hand = Some(Hand::Count(g.full.clone(), part, json!(r))) }
        }
        if guess {
            ui.horizontal(|ui| {
                if real == Some(n) { controls::badge(ui, "The device says the same", colors().ok); } else { controls::badge(ui, "A guess", colors().warn).on_hover_text("We do not know this model. Look at the device or its data sheet"); }
                if controls::link(ui, "It is right").clicked() { did.hand = Some(Hand::Sure(Some((g.full.clone(), kind.into())))) }
                if let Some(d) = look.device(&g.full) && !(d.model.is_empty() && d.driver.is_empty()) && controls::link(ui, "Guides").on_hover_text("The maker's data sheet for this model says how many there are").clicked() { did.act = Some(Act::Guides(d.clone())) }
            });
        }
        ui.add_space(6.0);
    }
    fn nothing(&mut self, ui: &mut Ui, look: &Look, model: &Model, did: &mut Did) {
        let all = &look.ports;
        controls::padded(ui, |ui| {
            let n = |k: &str| model.count.get(&signal(k)).copied().unwrap_or(0);
            controls::value(ui, &format!("{}, {}.", many(n(NETWORK), "network cable"), many(n(POWER), "power cord")));
            ui.add_space(6.0);
            if all.waiting.iter().any(|w| !w.rest) && controls::button(ui, Icon::Controller, "Fill it for me").on_hover_text("Plugs in everything that waits: the router on the modem, the switch on the router, what needs PoE on ports that give it, the rack on its outlets. Nothing that is plugged in is moved").clicked() { did.hand = Some(Hand::Fill(None)) }
            ui.spacing_mut().interact_size.y = 20.0;
            ui.spacing_mut().item_spacing.y = 3.0;
            if !all.problems.is_empty() { controls::heading(ui, "Look at this") }
            for (i, x) in all.problems.iter().enumerate() {
                ui.push_id(i, |ui| ui.horizontal_top(|ui| {
                    Icon::Warning.show_with(ui, sizes().icon - 2.0, if x.soft { colors().warn } else { colors().danger });
                    let t = egui::Button::new(egui::RichText::new(&x.text).color(colors().accent_hover)).frame(false).wrap();
                    if ui.add(t).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.pick(cell_at(all, &x.full, &x.kind, &x.socket).map(Pick::Cell).or_else(|| all.gear.iter().find(|g| g.full == x.full).map(|g| Pick::Gear(g.full.clone()))));
                        (self.reveal, self.only) = (true, None);
                        // It has no card: the list shows what it is about.
                        if self.picked.is_none() && !x.full.is_empty() { (did.other, did.over) = (Some((wires::card(&x.full, wires::Place::Device), None)), Some(View::List)) }
                    }
                }));
            }
            let guess: Vec<&Gear> = all.gear.iter().filter(|g| g.guess_ports || g.guess_outlets).collect();
            if !guess.is_empty() {
                controls::heading(ui, "Numbers that are a guess");
                for g in &guess {
                    let mut v = vec![];
                    if g.guess_outlets { v.push(many(g.outlets, "outlet")) }
                    if g.guess_ports { v.push(many(g.ports, "port")) }
                    if controls::link(ui, &format!("{}: {}", g.name, v.join(", "))).clicked() { self.pick(Some(Pick::Gear(g.full.clone()))); (self.reveal, self.only) = (true, None) }
                }
                ui.add_space(3.0);
                if controls::button(ui, Icon::Check, "Confirm All").on_hover_text("Somebody looked at the gear, and these numbers are right").clicked() { did.hand = Some(Hand::Sure(None)) }
            }
            ui.add_space(10.0);
            controls::hint(ui, "For the printouts only. The controller does not need it.");
        });
    }
}

/// The next free one of the same gear, further up or down.
fn beside<'a>(g: &'a Gear, s: &Socket, by: i64) -> Option<&'a Socket> {
    let v = cells(g, &s.kind);
    let i = v.iter().position(|x| x.name == s.name)?;
    let ok = |x: &&&Socket| empty(g, x) && (!s.from || !only_in(x));
    if by > 0 { v[i + 1..].iter().find(ok).copied() } else { v[..i].iter().rev().find(ok).copied() }
}
/// "24, SFP 1, SFP 2" as a plan has it. Somebody may also count them all: "1, 2, 3".
fn names(text: &str) -> Result<Value, String> {
    let all: Vec<&str> = text.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
    let run = all.iter().enumerate().take_while(|(i, t)| **t == (i + 1).to_string()).count();
    let mut v: Vec<Value> = if run > 1 { vec![json!(run)] } else { vec![] };
    v.extend(all[if run > 1 { run } else { 0 }..].iter().map(|t| t.parse::<usize>().map_or_else(|_| json!(t), |n| json!(n))));
    let count: usize = v.iter().map(|x| x.as_u64().unwrap_or(1) as usize).sum();
    if count == 0 || count > MOST { return Err(format!("Between 1 and {MOST} of them")) }
    let mut seen = BTreeSet::new();
    if let Some(twice) = v.iter().filter_map(Value::as_str).find(|t| !seen.insert(t.to_lowercase())) { return Err(format!("\"{twice}\" is there twice")) }
    Ok(if v.len() == 1 && v[0].is_number() { v.remove(0) } else { Value::Array(v) })
}
/// How many cells stand side by side.
fn across(wide: f32) -> usize { [12, 8, 6, 4, 3, 2].into_iter().find(|n| (wide + GAP) / *n as f32 - GAP >= CELL.x).unwrap_or(1) }
/// The cable that "Unplug" takes first: at a patch panel the patch cord, then the one behind it.
fn pulls(g: &Gear, s: &Socket) -> i64 { comes(g, s).filter(|f| f.cable.is_some()).map_or(key(g, s), |f| key(g, f)) }
fn tip(look: &Look, g: &Gear, s: &Socket) -> String {
    let mut v = vec![];
    let name = hole(&s.name);
    let fed = comes(g, s).filter(|f| f.cable.is_some());
    for h in [Some(s), comes(g, s)].into_iter().flatten() { if !h.problem.is_empty() && !v.contains(&h.problem) { v.push(h.problem.clone()) } }
    if let Some(f) = fed { v.push(format!("{name} comes from {}{}", says(g, f), if f.wire.is_empty() { String::new() } else { format!(", {}", f.wire) })) }
    if s.cable.is_some() {
        v.push(format!("{name}{} {}{}", if fed.is_some() { " goes to" } else { ":" }, says(g, s), if s.wire.is_empty() { String::new() } else { format!(", {}", s.wire) }));
        v.push(format!("Label here: {}", s.label));
        v.push(format!("At the other end: {}", s.label_there));
        if s.restarts.len() > 1 { let all: Vec<String> = s.restarts.iter().skip(1).take(6).map(|d| look.said(d)).collect(); v.push(format!("Restarts with it: {}{}", all.join(", "), if s.restarts.len() > 7 { format!(" and {} more", s.restarts.len() - 7) } else { String::new() })) }
        if !s.note.is_empty() { v.push(s.note.clone()) }
    } else if fed.is_some() { v.push("Nothing is behind it yet".into()) }
    else if s.write.is_empty() { v.push(format!("{} is not plugged in. Click it, then the port it comes from", g.name)) }
    else { v.push(format!("{name}: free{}", if s.label.is_empty() { String::new() } else { format!(". Label: {}", s.label) })) }
    if s.poe { v.push("Gives power over the cable (PoE)".into()) }
    if only_in(s) && !s.write.is_empty() { v.push("Only takes a cable: the internet comes in here".into()) }
    v.join("\n")
}
/// One row: a picture, the name, its room in quiet, and a quiet word at the right. `full`: all of the name, for whoever cannot see it.
fn row(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, full: &str, (name, room, side): (&str, &str, &str), on: bool, i: Icon) -> Response {
    let c = colors();
    let small_one = ui.available_width() < 200.0;
    let (quiet, left, mid) = (if on { c.select_text } else { c.faint }, if small_one { 27.0 } else { 36.0 }, if small_one { 14.0 } else { 18.0 });
    let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let row = all.shrink2(vec2(4.0, 0.0));
    let r = ui.interact(row, ui.scope_id().with(id), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, full));
    if !side.is_empty() { ui.ctx().accesskit_node_builder(r.id, |b| b.set_description(side)); }
    if on || r.hovered() { ui.painter().rect_filled(row, CornerRadius::same(5), if on { c.select } else { c.row_hover }); }
    if r.has_focus() { ui.painter().rect_stroke(row, CornerRadius::same(5), Stroke::new(1.5, c.focus), StrokeKind::Inside); }
    i.paint(ui.painter(), pos2(row.left() + mid, row.center().y), sizes().icon - 1.0, i.hue());
    let y = row.center().y;
    let s = cut(ui, side, small(), quiet, row.width() * 0.5);
    let end = row.right() - 8.0 - s.size().x;
    ui.painter().galley(pos2(end, y - s.size().y / 2.0), s, quiet);
    let x = put_with(ui, ui.painter(), pos2(row.left() + left, y), name, kit::theme::body(), if on { c.select_text } else { c.text }, end - row.left() - left - 6.0);
    if end - x > 34.0 { put_with(ui, ui.painter(), pos2(x + 6.0, y), room, small(), quiet, end - x - 12.0); }
    r
}
fn note(ui: &mut Ui, text: &str, soft: bool) {
    let c = colors();
    ui.horizontal_top(|ui| { Icon::Warning.show_with(ui, sizes().icon, if soft { c.warn } else { c.danger }); ui.add(egui::Label::new(text).wrap()); });
    ui.add_space(4.0);
}
/// A field that takes the cursor by itself. What was typed, once it is finished, and whether the cursor has left.
fn typed(ui: &mut Ui, name: &str, now: &str, hint: &str, width: f32, begin: bool) -> (Option<String>, bool) {
    let me = ui.scope_id().with(("typed", name));
    let mut t: String = ui.data(|d| d.get_temp(me)).unwrap_or_else(|| now.to_string());
    let r = controls::named(controls::field(ui, &mut t, hint, width), name);
    if begin { r.request_focus() }
    if r.has_focus() || begin { ui.data_mut(|d| d.insert_temp(me, t)); return (None, false) }
    if !r.lost_focus() { return (None, true) }
    ui.data_mut(|d| d.remove::<String>(me));
    ((t != now && !ui.input(|k| k.key_pressed(Key::Escape))).then_some(t), true)
}
/// One line of text from `at`, in the middle of its height, cut where there is no more room. Answers where it ends.
fn put_with(ui: &Ui, p: &Painter, at: Pos2, text: &str, font: FontId, ink: Color32, width: f32) -> f32 {
    if text.is_empty() || width < 8.0 { return at.x }
    let g = cut(ui, text, font, ink, width);
    let end = at.x + g.size().x;
    p.galley(pos2(at.x, at.y - g.size().y / 2.0), g, ink);
    end
}
/// A network jack: a square hole with a place for the clip, and its contacts.
fn jack(p: &Painter, at: Pos2, ink: Color32, full: bool, ground: Color32) {
    let b = Rect::from_center_size(at + vec2(0.0, 1.0), vec2(15.0, 10.0));
    let clip = Rect::from_center_size(pos2(at.x, b.top() - 1.0), vec2(6.0, 4.0));
    if full { p.rect_filled(b, CornerRadius::same(1), ink); p.rect_filled(clip, CornerRadius::ZERO, ink); }
    else { for r in [clip, b] { p.rect(r, CornerRadius::same(1), Color32::TRANSPARENT, Stroke::new(1.0, ink), StrokeKind::Inside); } }
    for i in 0..4 { let x = b.left() + 3.75 + i as f32 * 2.5; p.vline(x, b.bottom() - 4.5..=b.bottom() - 1.5, Stroke::new(1.0, if full { ground } else { ink })); }
}
/// An outlet: round, with two slots and the hole for the ground.
fn outlet(p: &Painter, at: Pos2, ink: Color32, full: bool, ground: Color32) {
    let inner = if full { ground } else { ink };
    if full { p.circle_filled(at, 8.0, ink); } else { p.circle_stroke(at, 7.5, Stroke::new(1.0, ink)); }
    for x in [-2.8, 2.8] { p.vline(at.x + x, at.y - 4.0..=at.y - 0.3, Stroke::new(1.5, inner)); }
    p.circle_filled(at + vec2(0.0, 3.4), 1.4, inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_as_somebody_types_them() {
        assert_eq!(names("24").unwrap(), json!(24));
        assert_eq!(names("24, SFP 1 ,SFP 2,").unwrap(), json!([24, "SFP 1", "SFP 2"]));
        assert_eq!(names("WAN, LAN 1").unwrap(), json!(["WAN", "LAN 1"]));
        assert_eq!(names("1, 2, 3, SFP").unwrap(), json!([3, "SFP"]), "somebody counts them all");
        assert_eq!(names("LAN, lan").unwrap_err(), "\"lan\" is there twice");
        assert!(names(" , ").is_err() && names("500").is_err());
    }
    #[test]
    fn as_many_side_by_side_as_fit() { assert_eq!([1200.0, 760.0, 560.0, 360.0, 270.0, 60.0].map(across), [12, 8, 6, 4, 3, 1]); }
}

#[cfg(test)]
mod finding {
    use super::*;
    use serde_json::json;

    fn look() -> Look {
        let p = json!({ "devices": [
            { "name": "Router", "room": "Rack", "driver": "none", "kind": "router", "ports": ["WAN 1", "WAN 2", "LAN 1", "LAN 2"] },
            { "name": "Switch", "room": "Rack", "driver": "none", "kind": "network switch", "model": "AN-310-SW-24-POE", "ports": 24 },
            { "name": "WattBox", "room": "Rack", "driver": "none", "kind": "wattbox" },
            { "name": "TV", "room": "Kitchen", "driver": "none", "kind": "tv" },
            { "name": "Access Point", "room": "Office", "driver": "none", "kind": "access point" },
        ], "cables": [{ "from": "Rack/Switch:7", "to": "Kitchen/TV", "kind": "network" }] });
        serde_json::from_value(c4_area_plan::shown(&p, &c4_area_plan::example::Here::of_folder(std::path::Path::new("/nowhere")), std::path::Path::new("/"))).unwrap()
    }
    fn at(l: &Look, gear: &str, port: &str, typed: &str) -> Vec<(String, String)> {
        let g = l.ports.gear.iter().find(|g| g.name == gear).unwrap();
        let s = g.sockets.iter().find(|s| s.name == port).unwrap();
        finds(l, g, s, typed).into_iter().map(|h| (h.name, h.side)).collect()
    }
    #[test]
    fn words_find_ports_and_devices() {
        let l = look();
        let names = |v: Vec<(String, String)>| v.into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(names(at(&l, "Switch", "Port 1", "router 2")), ["LAN 2 of Router", "WAN 2 of Router"].map(String::from).into_iter().rev().collect::<Vec<_>>());
        for t in ["sw1-5", "sw1 5", "SW1-5"] { assert!(names(at(&l, "Router", "LAN 1", t)).contains(&"Port 5 of Switch".into()), "{t}"); }
        // A free one stands before one that is taken, and that one says what it has.
        let v = at(&l, "Router", "LAN 1", "switch 7");
        assert!(v.iter().any(|(n, s)| n == "Port 7 of Switch" && s == "has Kitchen TV"), "{v:?}");
        assert_eq!(at(&l, "Switch", "Port 1", "kitch")[0], ("TV".into(), "now on Port 7 of Switch".into()));
        assert_eq!(at(&l, "Switch", "Port 1", "fan"), [("Write \"fan\" on it".into(), String::new())]);
        // Nothing typed: what waits, and never the router that feeds the switch.
        let v = names(at(&l, "Switch", "Port 1", ""));
        assert_eq!(v[0], "Access Point");
        assert!(!v.contains(&"Router".into()), "{v:?}");
    }
}
