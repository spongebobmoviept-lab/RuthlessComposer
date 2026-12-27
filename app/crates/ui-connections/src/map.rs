//! The wiring map: a box for every device, a line for every connection, one color for every kind
//! of signal. For everybody who would rather pull a line than work with lists.
//!
//! [`build`] makes the picture out of the same [`Line`]s the lists show; `kit::graph` draws it and
//! says what the hands did; everything that changes something goes through [`Page::offer`] and
//! [`Page::cut`] like everywhere else.
use super::*;
use area::Signal;
use data::{FoundReply, NetReply, NetRow};
use egui::{Color32, CornerRadius, Rect, Sense, UiBuilder, pos2, vec2};
use kit::graph::{Card, Dot, Event, Graph, Map, Spot, Wire};
use kit::{colors, menu, sizes};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// What runs over it.
fn signal(l: &Line) -> Signal { Signal::of(&l.class, &l.kind) }
/// Which way it goes for a person: the button is where it starts, though the drivers say that the
/// light offers and the button takes.
fn leaves(l: &Line) -> bool { l.end.output != l.class.contains("BUTTON_LINK") }

/// What the picture is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub(crate) struct Wish { pub signal: Option<Signal>, pub room: i64, pub free: bool }
impl Wish { fn takes(&self, l: &Line) -> bool { !l.internal && self.signal.is_none_or(|s| s == signal(l)) } }

/// A scene of the lighting agent: its name, and which of its three buttons this is. The agent has
/// them all; on the map every scene is a box of its own.
fn scene(l: &Line) -> Option<(&str, &str)> {
    let s = l.name.strip_suffix(" Button Link")?.strip_prefix("Scene ")?;
    let (name, part) = s.rsplit_once(' ')?;
    (l.device_icon == Icon::Agent && matches!(part, "Top" | "Bottom" | "Toggle")).then_some((name, part))
}
/// The box a connection is on. A scene has no number of its own in the project: below zero.
fn card_of(l: &Line) -> i64 { if scene(l).is_some() { -(l.end.node * 10_000 + (l.end.binding - 1) / 3) } else { l.end.node } }
/// The name without what is the same everywhere: every button says "Button Link".
fn short(l: &Line) -> String { if let Some((_, part)) = scene(l) { return part.into() } let n = l.name.strip_suffix(" Button Link").filter(|n| !n.trim().is_empty()).unwrap_or(&l.name); n.strip_suffix(" - Output").unwrap_or(n).to_string() }
/// Connected to another device. A part that is wired to its own driver has no line on the map, and counts nowhere on it.
fn wired(l: &Line) -> bool { l.bound() && !l.own() }
fn dot(l: &Line, color: Color32) -> Dot {
    let state = if l.own() { format!("Connected inside the device: {}", l.to) } else if !l.to.is_empty() { format!("Connected to {}", l.to) } else { "Not Connected".to_string() };
    Dot { key: l.key(), name: short(l), tip: format!("{}, {}\n{}\n{state}", l.device, l.name, l.class), out: leaves(l), color, on: wired(l) }
}

/// "2 of 5 connected": without what is wired inside the device, which is told when there is nothing else.
fn counted(mine: &[Line]) -> String {
    let own = mine.iter().filter(|l| l.own()).count();
    if own == mine.len() { "connected inside the device only, to its own driver".into() } else { format!("{} of {} connected", mine.iter().filter(|l| wired(l)).count(), mine.len() - own) }
}

/// A device shows its dots in steps of this many before the rest waits behind "Show more".
const FREE: usize = 8;
/// How many of a device's dots, counted from the first, are looked at for free ones: a whole number of steps, with some
/// free ones among them. Counted by place and not by what is free, so that a line that is drawn or taken away
/// leaves the box as high as it was: nothing around it has to move.
fn looked_at(free: impl Iterator<Item = bool>) -> usize {
    let mut n = 0;
    for (i, f) in free.enumerate() { n += f as usize; if n >= 3 { return (i + 1).next_multiple_of(FREE) } }
    usize::MAX
}
/// In a house with more devices than this, what is free only shows for one room, or when somebody asks for it.
const BIG: usize = 150;

/// The boxes and lines for a wish. `open`: the devices that show all their dots.
pub(crate) fn build(rows: &[Line], wish: &Wish, open: &BTreeSet<i64>) -> Map {
    let by: HashMap<i64, usize> = rows.iter().enumerate().map(|(i, l)| (l.key(), i)).collect();
    // Every connection once, from the end that takes: it has one partner, the other may have many.
    // It also says what runs there: a room selection of a TV gives picture and sound.
    let mut wires: Vec<(usize, usize, Signal)> = rows.iter().enumerate().filter(|(_, l)| !l.end.output && wish.takes(l))
        .flat_map(|(i, l)| l.end.bound.iter().filter_map(|o| by.get(&key(o.device_id, o.binding_id)).copied()).map(move |o| (o, i, signal(l))))
        .map(|(out, inp, s)| if leaves(&rows[out]) { (out, inp, s) } else { (inp, out, s) })
        // A part wired to its own driver is no cable: a line from a box to itself would end nowhere.
        .filter(|w| card_of(&rows[w.0]) != card_of(&rows[w.1])).collect();
    if wish.room != 0 {
        // What the room has, and for picture and sound the whole way there.
        let here = |i: usize| rows[i].room_id == wish.room;
        let mut take: HashSet<(usize, usize, Signal)> = wires.iter().copied().filter(|w| here(w.0) || here(w.1)).collect();
        loop {
            let feeds: HashSet<i64> = take.iter().filter(|w| w.2.group() == 0).map(|w| rows[w.0].end.node).collect();
            let more: Vec<(usize, usize, Signal)> = wires.iter().copied().filter(|w| !take.contains(w) && w.2.group() == 0 && feeds.contains(&rows[w.1].end.node)).collect();
            if more.is_empty() { break }
            take.extend(more);
        }
        wires.retain(|w| take.contains(w));
    }
    let mut shown: HashMap<usize, Color32> = HashMap::new();
    for w in &wires { for end in [w.0, w.1] { shown.entry(end).or_insert(w.2.color()); } }
    let nodes: HashSet<i64> = shown.keys().map(|i| card_of(&rows[*i])).collect();
    // With nothing connected there has to be something to begin with.
    let free = wish.free || wires.is_empty();
    let mut cards: BTreeMap<(bool, bool, String, String, i64), Vec<usize>> = BTreeMap::new();
    for (i, l) in rows.iter().enumerate().filter(|(i, l)| shown.contains_key(i) || wish.takes(l)) {
        let node = card_of(l);
        if !nodes.contains(&node) && !(free && (wish.room == 0 || l.room_id == wish.room)) { continue }
        // What nothing is connected to comes last, and of that the rooms: a line begins at a device.
        let alone = !nodes.contains(&node);
        cards.entry((alone, alone && l.device_icon == Icon::Room, l.room.clone(), scene(l).map_or(&*l.device, |s| s.0).to_string(), node)).or_default().push(i);
    }
    let slim = !matches!(wish.signal, Some(Signal::Video | Signal::Audio));
    let cards = cards.into_iter().map(|((alone, _, room, device, node), mut dots)| {
        dots.sort_by_key(|i| (rows[*i].end.device, rows[*i].end.binding));
        let first = &rows[dots[0]];
        let all = open.contains(&node);
        // Where a line can still go: all of them, or the first few of many.
        let upto = if wish.free { looked_at(dots.iter().map(|i| !rows[*i].bound())) } else if alone { 4 } else { 0 };
        let show: Vec<usize> = dots.iter().copied().enumerate().filter(|(at, i)| all || shown.contains_key(i) || *at < upto).map(|(_, i)| i).collect();
        let is_room = first.device_icon == Icon::Room;
        Card {
            id: node, title: device, sub: if node < 0 { "Scene".into() } else if is_room { "Room".into() } else { room }, icon: if node < 0 { Icon::Scene } else { first.device_icon },
            more: dots.len() - show.len(), open: all && dots.iter().any(|i| !shown.contains_key(i)),
            dots: show.into_iter().map(|i| dot(&rows[i], shown.get(&i).copied().unwrap_or_else(|| signal(&rows[i]).color()))).collect(), slim, through: !is_room, ..Default::default()
        }
    }).collect();
    Map { cards, wires: wires.into_iter().map(|(a, b, s)| Wire { from: rows[a].key(), to: rows[b].key(), color: s.color(), group: s.group(), ..Default::default() }).collect(), ..Default::default() }
}

// ------------------------------------------------------------ the network
/// The box that the devices of one network hang on, and its only dot.
fn hub(r: &NetRow) -> Option<(i64, &'static str, &'static str, Icon)> { match r.network.as_str() { "ip" => Some((-1, "IP Network", "Everything with an IP address", Icon::Network)), "zigbee" => Some((-2, "Zigbee Network", "The controller's own radio network", Icon::Zigbee)), "zwave" => Some((-3, "Z-Wave Network", "The controller's own radio network", Icon::Wifi)), _ => None } }
fn answers(r: &NetRow) -> Color32 { let c = colors(); match r.online { _ if !r.identified => c.grey, Some(true) => c.ok, Some(false) => c.danger, None => c.teal } }
/// Every device of the project that has a network connection, on its network. Green answers.
fn build_net(rows: &[NetRow], wish: &Wish, address: impl Fn(&NetRow) -> String) -> Map {
    let mut rows: Vec<&NetRow> = rows.iter().filter(|r| hub(r).is_some() && (wish.room == 0 || r.room_id == Some(wish.room))).collect();
    let none = !rows.iter().any(|r| r.identified);
    rows.retain(|r| r.identified || wish.free || none);
    rows.sort_by_key(|r| (hub(r).map(|h| -h.0), !r.identified, r.room.clone(), r.device_name.to_lowercase()));
    let mut map = Map::default();
    for r in rows {
        let Some((id, name, about, icon)) = hub(r) else { continue };
        if !map.cards.iter().any(|c| c.id == id) { map.cards.push(Card { id, title: name.into(), sub: about.into(), icon, slim: true, through: true, dots: vec![Dot { key: id, name: name.into(), tip: "Drag from here to a device to identify it".into(), out: true, color: Signal::Network.color(), on: true }], ..Default::default() }) }
        let room = r.room.clone().unwrap_or_default();
        let place = if r.identified { address(r) } else { "Not Identified".into() };
        let color = answers(r);
        // One device may be on the network twice, with two bindings: then it has two dots.
        let dot = Dot { key: r.key(), name: if r.identified { place.clone() } else { "Not Identified".into() }, tip: if r.identified { format!("{}\n{}\n{}", r.device_name, place, r.state()) } else { format!("{}\n{}", r.device_name, r.state()) }, out: false, color, on: r.identified };
        match map.cards.iter_mut().find(|c| c.id == r.node_id) {
            Some(c) => c.dots.push(dot),
            None => map.cards.push(Card { id: r.node_id, title: r.device_name.clone(), sub: if room.is_empty() { place } else { format!("{place}, {room}") }, icon: data::item_icon(&r.device_kind, r.driver.as_deref()), slim: true, through: true, dots: vec![dot], ..Default::default() }),
        }
        if r.identified { map.wires.push(Wire { from: id, to: r.key(), color, group: Signal::Network.group(), ..Default::default() }) } else { map.near.push((id, r.key())) }
    }
    map
}

/// What the search is about when this map does not show it: its box, its name, and the kind of connection it shows with.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Elsewhere { pub card: i64, pub name: String, pub room: i64, pub signal: Signal, /** It has such a connection. */ pub wired: bool, /** How many more there are. */ pub more: usize }
/// Where the words lead when nothing on the map has them. Boxes are read as the map writes them: the name, the
/// room, and the names of the dots. A name comes before a dot, a short name before a long one.
pub(crate) fn elsewhere(rows: &[Line], net: &[NetRow], words: &str) -> Option<Elsewhere> {
    let words: Vec<String> = words.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() { return None }
    let has = |t: &str| { let t = t.to_lowercase(); words.iter().all(|w| t.contains(w.as_str())) };
    let mut cards: BTreeMap<i64, (String, String, i64, String, Vec<&Line>)> = BTreeMap::new();
    for l in rows.iter().filter(|l| !l.internal) {
        let c = cards.entry(card_of(l)).or_insert_with(|| match scene(l) { Some(s) => (s.0.to_string(), "Scene".to_string(), 0, String::new(), vec![]), None => (l.device.clone(), if l.device_icon == Icon::Room { "Room".to_string() } else { l.room.clone() }, l.room_id, String::new(), vec![]) });
        c.3.push(' '); c.3.push_str(&short(l)); c.4.push(l);
    }
    let said = |name: &str, sub: &str| if sub.is_empty() || sub == "Room" || sub == name { name.to_string() } else if sub == "Scene" { format!("Scene {name}") } else { format!("{name} ({sub})") };
    let mut found: Vec<(bool, usize, Elsewhere)> = cards.iter().filter(|(_, c)| has(&format!("{} {}{}", c.0, c.1, c.3))).map(|(id, c)| {
        // The kind it is wired with, else the first kind it has.
        let l = c.4.iter().find(|l| wired(l)).unwrap_or(&c.4[0]);
        (!has(&format!("{} {}", c.0, c.1)), c.0.len(), Elsewhere { card: *id, name: said(&c.0, &c.1), room: c.2, signal: signal(l), wired: wired(l), more: 0 })
    }).collect();
    // What has no plug but an address is on the network only.
    for r in net.iter().filter(|r| hub(r).is_some() && !cards.contains_key(&r.node_id)) {
        let room = r.room.clone().unwrap_or_default();
        if has(&format!("{} {room}", r.device_name)) && !found.iter().any(|f| f.2.card == r.node_id) { found.push((false, r.device_name.len(), Elsewhere { card: r.node_id, name: said(&r.device_name, &room), room: r.room_id.unwrap_or(0), signal: Signal::Network, wired: r.identified, more: 0 })) }
    }
    found.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
    let more = found.len().saturating_sub(1);
    found.into_iter().next().map(|f| Elsewhere { more, ..f.2 })
}

struct Made { rows: Rc<Vec<Line>>, net: Option<Arc<NetReply>>, wish: Wish, open: BTreeSet<i64>, theme: Color32, map: Rc<Map> }
#[derive(Default)]
pub(crate) struct Wiring {
    pub graph: Graph, wish: Option<Wish>, open: BTreeSet<i64>, made: Option<Made>,
    /// How much of every kind there is.
    count: Kept<AllReply, BTreeMap<Signal, usize>>,
    /// A device that a line from the network was pulled to: how is it found?
    meet: Option<NetRow>,
    /// Show this device as soon as there is a picture.
    pub goto: Option<i64>,
    /// Go to the map of this kind, whole house, and there to this box: where a search led.
    jump: Option<Elsewhere>,
}
impl Wiring {
    pub fn on_net(&self) -> bool { self.wish.is_some_and(|w| w.signal == Some(Signal::Network)) }
    fn picture(w: &Wish) -> u64 { let mut h = std::hash::DefaultHasher::new(); w.hash(&mut h); h.finish() }
}

impl Page {
    /// The two ends of what is selected on the map: from and to.
    fn wire(&self, a: i64, b: i64) -> Option<(Line, Line)> { Some((self.line(a)?, self.line(b)?)) }

    /// The search of the map. True when Enter was pressed in it.
    fn find_on_map(&mut self, ui: &mut Ui) -> bool {
        let r = ui.scope_builder(UiBuilder::new().scope_id(egui::Id::unique("connections.map.find")), |ui| controls::search(ui, &mut self.map.graph.find, "Find a device or room", 0.0)).inner;
        if std::mem::take(&mut self.to_find) { r.request_focus() }
        let enter = (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
        // The cursor stays: Enter again goes on to the next one, and other words can be typed at once.
        if enter { r.request_focus() }
        enter
    }

    pub(super) fn wiring(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(reply) = cx.ops.read::<AllReply>("connections", "all", json!({})).show(ui, cx.ops, "Reading every connection...") else { return };
        let rows = keep(&mut self.all_rows, &reply, |r| all_lines(&r.points));
        let net = cx.ops.read::<NetReply>("connections", "network", json!({})).value;
        // The lines that are drawn: what is wired inside a device, a part to its own driver, is no line.
        let count = keep(&mut self.map.count, &reply, |_| rows.iter().filter(|l| !l.internal && !l.end.output).fold(BTreeMap::new(), |mut m, l| { *m.entry(signal(l)).or_insert(0) += l.end.bound.iter().filter(|o| o.node_id != l.end.node).count(); m }));
        // It opens on the first kind that has connections, never on everything at once.
        // What is free is there from the start: a line needs somewhere to go.
        let mut wish = self.map.wish.unwrap_or_else(|| Wish { signal: Signal::ALL.into_iter().find(|s| count.get(s).is_some_and(|n| *n > 0)), room: 0, free: cx.settings.get("connections.free").and_then(Value::as_bool).unwrap_or_else(|| rows.iter().map(|l| l.end.node).collect::<HashSet<_>>().len() <= BIG) });
        let on_line = net.as_ref().map(|r| r.rows.iter().filter(|r| r.identified && hub(r).is_some()).count());
        if let Some(id) = self.map.goto && !self.map.graph.has(id) {
            let mine: Vec<&Line> = rows.iter().filter(|l| l.end.node == id && !l.internal).collect();
            // Its own kind of connection in its own room: in the whole house one loses the place.
            if let Some(l) = mine.iter().find(|l| wired(l)).or(mine.first()) { wish = Wish { signal: Some(signal(l)), room: l.room_id, free: wish.free || !mine.iter().any(|l| wired(l)) } }
        }
        if let Some(e) = self.map.jump.take() { wish = Wish { signal: Some(e.signal), room: 0, free: wish.free || !e.wired }; self.map.goto = Some(e.card) }
        let (mut enter, mut narrow) = (false, false);
        let all_net = net.clone();
        controls::toolbar(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if chip(ui, "Everything", None, None, wish.signal.is_none()).clicked() { wish.signal = None }
            for s in Signal::ALL {
                let Some(n) = (if s == Signal::Network { on_line } else { count.get(&s).copied() }) else { continue };
                if chip(ui, s.name(), Some(s.color()), Some(n), wish.signal == Some(s)).on_hover_text(s.about()).clicked() { wish.signal = Some(s) }
            }
            ui.spacing_mut().item_spacing.x = 8.0;
            let rooms: BTreeSet<(&str, i64)> = rows.iter().filter(|l| l.room_id != 0).map(|l| (l.room.as_str(), l.room_id)).collect();
            controls::choice(ui, "Room", &mut wish.room, &std::iter::once((0, "Whole house")).chain(rooms.into_iter().map(|(n, i)| (i, n))).collect::<Vec<_>>(), 150.0);
            if controls::switch(ui, &mut wish.free, "Not connected too").changed() { cx.settings.set("connections.free", wish.free) }
            narrow = ui.available_width() < 170.0;
            if !narrow { enter = self.find_on_map(ui) }
        });
        // No room to read what is typed: then it has a line of its own.
        if narrow { controls::toolbar(ui, |ui| enter = self.find_on_map(ui)) }
        self.map.wish = Some(wish);
        let theme = colors().sky;
        let on_net = wish.signal == Some(Signal::Network);
        if on_net && let Some(r) = &net { let found = cx.ops.read::<FoundReply>("connections", "available", json!({})).value; self.net.learn(r, found) }
        let net = net.filter(|_| on_net);
        let same = |m: &Made| match (&m.net, &net) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false };
        let old = self.map.made.as_ref().is_some_and(|m| same(m) && Rc::ptr_eq(&m.rows, &rows) && m.wish == wish && m.open == self.map.open && m.theme == theme);
        if !old { let map = Rc::new(match &net { Some(r) => build_net(&r.rows, &wish, |r| self.net.address(r)), None => build(&rows, &wish, &self.map.open) }); self.map.made = Some(Made { rows: rows.clone(), net, wish, open: self.map.open.clone(), theme, map }) }
        let Some(map) = self.map.made.as_ref().map(|m| m.map.clone()) else { return };

        let all = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(all);
        let (ground, bar) = all.split_top_bottom_at_y(all.bottom() - sizes().bar);
        if map.cards.is_empty() { ui.scope_builder(UiBuilder::new().max_rect(ground), |ui| states::empty(ui, Icon::AreaConnections, "Nothing to show here", "No device in this room has this kind of connection.")); return self.about(ui, cx, bar, ground.height()) }

        let look = look_only(cx);
        let mut asked = None;
        let events = ui.scope_builder(UiBuilder::new().max_rect(ground).id_salt("ground"), |ui| self.map.graph.show(ui, &map, Wiring::picture(&wish), |ui, spot| {
            if on_net && spot != Spot::Ground {
                // The network itself has nothing that can be changed.
                let device = match spot { Spot::Wire(_, k) | Spot::Dot(k) => k > 0, Spot::Card(c) => c > 0, Spot::Ground => false };
                if !device { menu::item_with(ui, Icon::Network, "Drag from here to a device", "", None, "That identifies it"); return }
                if menu::item_with(ui, Icon::Target, "Identify...", "", None, off(look, "")).clicked() { asked = Some((spot, 4)) }
                if risky(ui, look, Icon::Unbind, "Disconnect...", "Del").clicked() { asked = Some((spot, 2)) }
                menu::separator(ui);
                if menu::item(ui, Icon::List, "Show in Network", "").clicked() { asked = Some((spot, 3)) }
                return;
            }
            match spot {
                Spot::Ground => {
                    if menu::item(ui, Icon::Target, "Zoom to Fit", "").clicked() { asked = Some((spot, 0)) }
                    if menu::item(ui, Icon::Compare, "Auto Arrange", "").clicked() { asked = Some((spot, 1)) }
                }
                Spot::Wire(..) => {
                    if risky(ui, look, Icon::Unbind, "Disconnect", "Del").clicked() { asked = Some((spot, 2)) }
                    menu::separator(ui);
                    if menu::item(ui, Icon::List, "Show in Control/AV", "").clicked() { asked = Some((spot, 3)) }
                }
                Spot::Dot(k) => {
                    // How many hang on it: one goes at once, several are asked about.
                    let n = rows.iter().find(|l| l.key() == k).map_or(0, |l| l.end.bound.len());
                    if menu::item_with(ui, Icon::Bind, "Connect to...", "", None, off(look, "")).clicked() { asked = Some((spot, 4)) }
                    if n > 0 { if risky(ui, look, Icon::Unbind, &if n > 1 { format!("Disconnect all {n}...") } else { "Disconnect".into() }, "Del").clicked() { asked = Some((spot, 2)) } } else { menu::item_with(ui, Icon::Unbind, "Disconnect", "Del", None, "Not Connected"); }
                    menu::separator(ui);
                    if menu::item(ui, Icon::List, "Show in Control/AV", "").clicked() { asked = Some((spot, 3)) }
                }
                Spot::Card(_) => {
                    if menu::item(ui, Icon::List, "Show in Control/AV", "").clicked() { asked = Some((spot, 3)) }
                    if menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { asked = Some((spot, 5)) }
                    if menu::item(ui, Icon::AreaProgramming, "Open in Programming", "").clicked() { asked = Some((spot, 6)) }
                }
            }
        })).inner;
        if let Some(id) = self.map.goto.take() && self.map.graph.has(id) { self.map.graph.go_to(id) }
        // Words that nothing on this map has: say so at once, and where they lead. Without it the map is only grey.
        let words = self.map.graph.find.trim().to_string();
        let found = if words.is_empty() { vec![] } else { self.map.graph.found() };
        let lost = if words.is_empty() || !found.is_empty() { None } else { Some(elsewhere(&rows, all_net.as_ref().map_or(&[][..], |r| &r.rows), &words)) };
        let mut go = false;
        if let Some(e) = &lost {
            let c = colors();
            let r = Rect::from_min_size(ground.left_top() + vec2(12.0, 10.0), vec2((ground.width() - 24.0).min(700.0), sizes().control + 14.0));
            ui.scope_builder(UiBuilder::new().max_rect(r).id_salt("lost"), |ui| {
                egui::Frame::new().fill(c.raised).stroke(egui::Stroke::new(1.0, c.line_strong)).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| ui.horizontal(|ui| {
                    Icon::Info.show(ui);
                    match e {
                        Some(e) => {
                            let why = if Some(e.signal) != wish.signal { format!("It is under {}.", e.signal.name()) } else if wish.room != 0 && e.room != wish.room { "It is in another room.".to_string() } else { "It is not connected yet.".to_string() };
                            let more = match e.more { 0 => String::new(), 1 => " One more has these words.".to_string(), n => format!(" {n} more have these words.") };
                            ui.label(format!("{} is not on this map. {why}{more}", e.name));
                            go = controls::button(ui, Icon::Jump, "Show it").on_hover_text(kit::keys::named("Enter does the same")).clicked();
                        }
                        None => { ui.label(format!("No device, room or scene has \"{words}\".")); }
                    }
                }));
            });
        }
        if enter && !words.is_empty() {
            // Enter goes from one that was found to the next, and to where the words lead when none is here.
            let at = match self.map.graph.selected { Some(Spot::Card(c)) => found.iter().position(|x| *x == c).map_or(0, |i| i + 1), _ => 0 };
            match found.get(at % found.len().max(1)) { Some(c) => self.map.graph.go_to(*c), None => go = true }
        }
        if go && let Some(Some(e)) = lost { self.map.jump = Some(e); ui.ctx().request_repaint() }
        self.about(ui, cx, bar, ground.height());

        self.meet_dialog(ui, cx);
        if on_net { return self.on_net(events, asked, ground, cx) }
        let node = |card: i64| if card < 0 { -card / 10_000 } else { card };
        for e in events {
            match e {
                Event::Pull(k) => {
                    let Some(from) = self.line(k) else { continue };
                    let mut all: HashMap<i64, Vec<Dot>> = HashMap::new();
                    // Free ones first: they are what is looked for.
                    let mut v: Vec<&Line> = rows.iter().filter(|l| !l.internal && fits(&from.end, &l.end).is_ok()).collect();
                    v.sort_by_key(|l| (l.used(), l.end.device, l.end.binding));
                    for l in v { all.entry(card_of(l)).or_default().push(dot(l, signal(&from).color())) }
                    self.map.graph.fits(all);
                }
                Event::Join(a, b) => if let Some((a, b)) = self.wire(a, b) { self.offer(&a.end, &b.end, cx) },
                Event::Onto(k, card) => if let Some(from) = self.line(k) {
                    let v: Vec<Line> = rows.iter().filter(|l| card_of(l) == card && !l.internal && fits(&from.end, &l.end).is_ok()).cloned().collect();
                    if v.is_empty() { let node = rows.iter().find(|l| card_of(l) == card).map_or(card, |l| l.end.node); if let Err(why) = options(&rows, node, &from.end) { kit::toast::info(cx.ctx, why) } } else { self.offer_device(&from.end, v, cx) }
                },
                Event::Loose(k) => self.choose(k, &rows, cx),
                Event::Hang(..) => {} // only in a script
                Event::Unfold(id) => if !self.map.open.remove(&id) { self.map.open.insert(id); },
                Event::Open(s) => asked = Some((s, 3)),
                Event::Picked => match self.map.graph.selected {
                    Some(Spot::Wire(a, b)) => { let k = self.wire(a, b).map(|(x, _)| if x.end.output { b } else { a }); self.select(k) }
                    Some(Spot::Dot(k)) => self.select(Some(k)),
                    Some(Spot::Card(id)) => { self.select(None); let id = node(id); self.device = Some(id); cx.shared.items = vec![id] }
                    _ => self.select(None),
                },
            }
        }
        let place = |s: Spot| match s { Spot::Wire(a, _) | Spot::Dot(a) => self.line(a).map(|l| (l.end.node, Some(a))), Spot::Card(c) => Some((node(c), None)), Spot::Ground => None };
        match asked {
            Some((_, 0)) => self.map.graph.fit(ground.size()),
            Some((_, 1)) => self.map.graph.tidy(),
            Some((s, 2)) => self.cut_spot(s, cx),
            Some((s, 3)) => if let Some((id, k)) = place(s) { self.tree.select(id); self.open(id, k, cx) },
            Some((Spot::Dot(k), 4)) => self.choose(k, &rows, cx),
            Some((s, n @ (5 | 6))) => if let Some((id, _)) = place(s) { self.show_in(if n == 5 { "system" } else { "script" }, id, cx) },
            _ => {}
        }
    }

    /// The hands on the network map: a line to a device gives it an address.
    fn on_net(&mut self, events: Vec<Event>, mut asked: Option<(Spot, i32)>, ground: Rect, cx: &mut Cx) {
        let cards: Vec<(i64, Vec<i64>)> = self.map.made.iter().flat_map(|m| m.map.cards.iter()).map(|c| (c.id, c.dots.iter().map(|d| d.key).collect())).collect();
        let first = |card: i64| cards.iter().find(|c| c.0 == card).and_then(|c| c.1.first().copied());
        // The network a dot belongs to.
        let own = |net: &net::Net, k: i64| if k < 0 { Some(k) } else { net.by_key(k).and_then(|r| Some(hub(&r)?.0)) };
        // A line between these two: which device wants to be on the network, or why that cannot be.
        let meet = |net: &mut net::Net, a: i64, b: i64| {
            let k = if a > 0 { a } else { b };
            let r = net.by_key(k).ok_or("Two networks cannot be joined")?;
            if a > 0 && b > 0 { return Err("Drag it to a network, not to another device".to_string()) }
            if own(net, a) != own(net, b) { return Err(format!("{} is not that sort of device: it belongs on the {}", r.device_name, hub(&r).map_or("other network", |h| h.1))) }
            Ok(net.take(k))
        };
        for e in events {
            if matches!(e, Event::Join(..) | Event::Onto(..) | Event::Loose(_)) && locked(cx) { continue }
            match e {
                Event::Pull(k) => {
                    // From a device to its network, from a network to the devices that belong on it.
                    let mut all: HashMap<i64, Vec<Dot>> = HashMap::new();
                    for c in self.map.made.iter().flat_map(|m| m.map.cards.iter()) { for d in &c.dots { if (d.key < 0) != (k < 0) && own(&self.net, d.key) == own(&self.net, k) { all.entry(c.id).or_default().push(d.clone()) } } }
                    self.map.graph.fits(all);
                }
                Event::Join(..) | Event::Onto(..) => {
                    let (a, b) = match e { Event::Join(a, b) => (a, Some(b)), Event::Onto(a, card) => (a, first(card)), _ => continue };
                    match b.map(|b| meet(&mut self.net, a, b)) { Some(Ok(r)) => self.map.meet = r, Some(Err(why)) => kit::toast::info(cx.ctx, why), None => {} }
                }
                Event::Hang(..) => {}
                Event::Loose(k) if k > 0 => self.map.meet = self.net.take(k),
                Event::Loose(_) => kit::toast::info(cx.ctx, "Let go on a device. One without an address shows with \"Not connected too\""),
                Event::Open(s) => asked = Some((s, 3)),
                Event::Unfold(_) => {}
                Event::Picked => match self.map.graph.selected { Some(Spot::Wire(_, k) | Spot::Dot(k)) => { self.net.take(k); } Some(Spot::Card(id)) if id > 0 => { cx.shared.items = vec![id]; if let Some(k) = first(id) { self.net.take(k); } } _ => {} },
            }
        }
        let row = |s: Spot| match s { Spot::Wire(_, k) | Spot::Dot(k) => Some(k), Spot::Card(c) => first(c), Spot::Ground => None }.filter(|k| *k > 0);
        match asked {
            Some((_, 0)) => self.map.graph.fit(ground.size()),
            Some((_, 1)) => self.map.graph.tidy(),
            Some((s, 2)) => if let Some(k) = row(s) { self.net.take(k); self.ask_clear(cx) },
            Some((s, 3)) => { if let Some(k) = row(s) { self.net.take(k); } self.turn_to(View::Network) }
            Some((s, 4)) => self.map.meet = row(s).and_then(|k| self.net.take(k)),
            _ => {}
        }
    }
    /// How a device gets on the network: what was found there, its address, or its button.
    fn meet_dialog(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(r) = self.map.meet.clone() else { return };
        // A radio device has nothing to choose: it is waited for at once, as in Composer.
        if r.network != "ip" && !r.identified { self.map.meet = None; let now = self.net.by_key(r.key()).unwrap_or(r); return self.wait_from(now, cx) }
        let found = if r.network == "ip" { self.net.could_be(&r) } else { vec![] };
        let (mut take, mut typed, mut wait, mut scan) = (None, false, false, false);
        let open = dialog::show(ui.ctx(), &format!("Identify {}", r.device_name), 540.0, |ui| {
            if r.identified { states::note(ui, Icon::Info, &format!("It has the address {} now.", self.net.address(&r))); ui.add_space(4.0) }
            if r.network != "ip" { controls::hint(ui, "Click Identify, then tap the button on the device four times. The controller finds it by itself."); return }
            if found.is_empty() { controls::hint(ui, "No available devices. Click Identify and press the button on the device, type its address, or scan the network."); return }
            controls::hint(ui, "Available Devices. The first ones are what its driver expects.");
            ui.add_space(4.0);
            let id = egui::Id::unique(("connections.meet.all", r.key()));
            let every = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) || found.len() <= 10;
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| for f in found.iter().take(if every { usize::MAX } else { 10 }) {
                ui.horizontal(|ui| {
                    if controls::button(ui, if f.fits(&r) { Icon::Check } else { data::item_icon("device", Some(&f.driver)) }, f.name()).clicked() { take = Some(f.clone()) }
                    controls::hint(ui, &[f.address.clone(), format!("{} {}", f.manufacturer, f.model).trim().to_string(), f.used_by.as_ref().map(|u| format!("used by {}", u.device_name)).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                });
            });
            if !every && controls::link(ui, &format!("Show {} more", found.len() - 10)).clicked() { ui.data_mut(|d| { d.insert_temp(id, true); }) }
        }, |ui| {
            if r.network == "ip" { let on = self.net.knows.scanning(); scan = controls::button_with(ui, Icon::Search, if on { "Scanning..." } else { "Scan the network" }, controls::Tone::Quiet, !on, "The scan is running").clicked() }
            wait = controls::button(ui, Icon::Target, "Identify").clicked();
            typed = controls::button(ui, Icon::Edit, "Set address").clicked();
        });
        if scan { self.tool(crate::known::Do::Scan, cx) }
        if let Some(f) = take { self.map.meet = None; self.assign(&r, &f, cx) }
        else if typed { self.map.meet = None; self.ask_address(cx) }
        else if wait { self.map.meet = None; let now = self.net.by_key(r.key()).unwrap_or(r); self.wait_from(now, cx) }
        else if !open { self.map.meet = None }
    }

    /// Everything that a dot can be joined to, to search and pick from.
    fn choose(&mut self, k: i64, rows: &[Line], cx: &mut Cx) {
        let Some(from) = self.line(k).filter(|_| !locked(cx)) else { return };
        let mut to: Vec<Line> = rows.iter().filter(|l| !l.internal && fits(&from.end, &l.end).is_ok()).cloned().collect();
        if to.is_empty() { return kit::toast::info(cx.ctx, data::nothing_fits(&from.end)) }
        to.sort_by_key(|l| (l.used(), l.room_id != from.room_id, l.room.clone(), l.device.clone(), l.end.binding));
        self.pick = Some(Pick { device: String::new(), from: from.end, to, words: String::new() });
    }
    fn cut_spot(&mut self, s: Spot, cx: &mut Cx) {
        match s {
            Spot::Wire(a, b) => if let Some((x, y)) = self.wire(a, b) {
                let (inp, out) = if x.end.output { (y, x) } else { (x, y) };
                let mut one = inp.clone();
                one.end.bound.retain(|o| (o.device_id, o.binding_id) == (out.end.device, out.end.binding));
                self.cut(&[one], cx);
            },
            Spot::Dot(k) => if let Some(l) = self.line(k) { self.cut(&[l], cx) },
            _ => {}
        }
    }
    pub(super) fn cut_on_map(&mut self, cx: &mut Cx) {
        if self.map.on_net() { return self.ask_clear(cx) }
        if let Some(s) = self.map.graph.selected { self.cut_spot(s, cx) }
    }

    /// One line of words below the map: what this is, and what can be done with it.
    /// `ground`: how high the map above it is.
    fn about(&mut self, ui: &mut Ui, cx: &mut Cx, bar: Rect, ground: f32) {
        let c = colors();
        ui.painter().hline(bar.x_range(), bar.top(), egui::Stroke::new(1.0, c.line));
        let (spot, look) = (self.map.graph.about(), look_only(cx));
        let mut wish = None;
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(sizes().pad, 4.0))).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            // Zoom in, zoom out, all of it: here they cover nothing. From right to left.
            ui.spacing_mut().item_spacing.x = 3.0;
            if controls::icon_button(ui, Icon::Compare, "Auto Arrange").clicked() { self.map.graph.tidy() }
            if controls::icon_button(ui, Icon::Target, "Zoom to Fit").clicked() { self.map.graph.fit(vec2(bar.width(), ground)) }
            if controls::icon_button(ui, Icon::Add, "Zoom In").clicked() { self.map.graph.zoom_by(1.25) }
            if controls::icon_button(ui, Icon::Remove, "Zoom Out").clicked() { self.map.graph.zoom_by(1.0 / 1.25) }
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(4.0);
            // The buttons are for what is selected, the words also for what the pointer is on.
            let on = self.map.graph.selected;
            if self.map.on_net() {
                if let Some(r) = on.and_then(|s| self.net_spot(s)) {
                    if controls::button(ui, Icon::List, "Show in Network").clicked() { self.net.take(r.key()); self.turn_to(View::Network) }
                    if controls::button_with(ui, Icon::Target, "Identify...", controls::Tone::Normal, !look, LOOK_ONLY).clicked() { self.map.meet = self.net.take(r.key()) }
                }
            } else if let Some(s @ (Spot::Wire(..) | Spot::Dot(_))) = on {
                let bound = match s { Spot::Dot(k) => self.line(k).is_some_and(|l| l.bound()), _ => true };
                if controls::button(ui, Icon::List, "Show in Control/AV").clicked() { wish = Some((s, false)) }
                if bound && controls::button_with(ui, Icon::Unbind, "Disconnect", controls::Tone::Danger, !look, LOOK_ONLY).clicked() { wish = Some((s, true)) }
            }
            if self.jobs.any() { states::busy(ui) }
            let (icon, text) = self.words(spot);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if icon != Icon::None { icon.show(ui); }
                ui.add(egui::Label::new(egui::RichText::new(text).color(if spot.is_some() { c.text } else { c.muted })).truncate());
            });
        });
        match wish {
            Some((s, true)) => self.cut_spot(s, cx),
            Some((Spot::Wire(k, _) | Spot::Dot(k), false)) => if let Some(l) = self.line(k) { self.open(l.end.node, Some(k), cx) },
            _ => {}
        }
    }
    /// The device behind a place on the network map.
    fn net_spot(&self, s: Spot) -> Option<NetRow> {
        let k = match s { Spot::Wire(_, k) | Spot::Dot(k) => k, Spot::Card(c) => self.map.made.as_ref()?.map.cards.iter().find(|x| x.id == c)?.dots.first()?.key, Spot::Ground => return None };
        self.net.by_key(k)
    }
    fn words(&self, spot: Option<Spot>) -> (Icon, String) {
        if self.map.on_net() {
            if self.map.graph.pulling().is_some() { return (Icon::Bind, "Let go on what lights up. Esc stops.".into()) }
            return match spot.and_then(|s| self.net_spot(s)) {
                Some(r) => (data::item_icon(&r.device_kind, r.driver.as_deref()), format!("{}{}: {}", r.device_name, r.room.as_ref().map(|x| format!(" ({x})")).unwrap_or_default(), if r.identified { format!("{}, {}", self.net.address(&r), r.state().to_lowercase()) } else { "not identified. Drag from the network to it.".into() })),
                None => (Icon::Info, "Green answers, red does not. Drag from the network to a device to identify it.".into()),
            };
        }
        if let Some(l) = self.map.graph.pulling().and_then(|k| self.line(k)) {
            return (Icon::Bind, format!("{}, {}: let go on a dot that lights up. In the open you get a list of everything it fits. Esc stops.", l.device, l.name));
        }
        let place = |l: &Line| if l.room.is_empty() || l.room == l.device { l.device.clone() } else { format!("{} ({})", l.device, l.room) };
        match spot {
            Some(Spot::Wire(a, b)) => match self.wire(a, b) {
                Some((x, y)) => {
                    let mut t = format!("{}, {}  \u{2192}  {}, {}", place(&x), x.name, place(&y), y.name);
                    if let Some(w) = self.whole_way(Spot::Wire(a, b)) { t = format!("{t}     Whole way: {w}") }
                    (x.icon, t)
                }
                None => (Icon::None, String::new()),
            },
            Some(Spot::Dot(k)) => self.line(k).map_or((Icon::None, String::new()), |l| {
                let state = if l.to.is_empty() { "not connected. Drag from it, or click it and then what it goes to.".to_string() } else { format!("connected to {}", l.to) };
                (l.icon, format!("{}, {}: {state}", place(&l), l.name))
            }),
            Some(Spot::Card(id)) => {
                let mine: Vec<Line> = self.all_rows.iter().flat_map(|r| r.1.iter()).filter(|l| card_of(l) == id && !l.internal).cloned().collect();
                match mine.first() { Some(l) => (if id < 0 { Icon::Scene } else { l.device_icon }, format!("{}: {}", scene(l).map_or_else(|| place(l), |s| format!("Scene {}", s.0)), counted(&mine))), None => (Icon::None, String::new()) }
            }
            _ => (Icon::Info, "Drag from a dot to connect, or click one dot and then the other. Scroll to zoom.".into()),
        }
    }
    /// "Player > Matrix > 4 devices": the boxes the signal goes through, column by column.
    fn whole_way(&self, spot: Spot) -> Option<String> {
        let way = self.map.graph.way(spot);
        if way.len() < 2 { return None }
        let mut left: Vec<Vec<i64>> = vec![];
        let (mut names, mut rank): (HashMap<i64, String>, HashMap<i64, usize>) = (HashMap::new(), HashMap::new());
        for (a, b) in &way {
            let (a, b) = self.wire(*a, *b)?;
            let r = *rank.entry(card_of(&a)).or_insert(0);
            let e = rank.entry(card_of(&b)).or_insert(0);
            *e = (*e).max(r + 1);
            for l in [a, b] { names.insert(card_of(&l), scene(&l).map_or(l.device.clone(), |s| s.0.to_string())); }
        }
        for (n, r) in rank { if left.len() <= r { left.resize(r + 1, vec![]) } left[r].push(n) }
        Some(left.iter().filter(|v| !v.is_empty()).map(|v| if let [one] = v.as_slice() { names[one].clone() } else { format!("{} devices", v.len()) }).collect::<Vec<_>>().join(" > "))
    }
}

/// A kind of signal to look at: its color, its name, how many there are.
fn chip(ui: &mut Ui, name: &str, color: Option<Color32>, count: Option<usize>, on: bool) -> egui::Response {
    let (c, z) = (colors(), sizes());
    let p = ui.painter();
    let ink = if on { c.strong } else { c.text };
    let g = p.layout_no_wrap(name.to_string(), kit::theme::body_medium(), ink);
    let n = count.map(|n| p.layout_no_wrap(n.to_string(), kit::theme::small(), c.muted));
    let w = 20.0 + if color.is_some() { 14.0 } else { 0.0 } + g.size().x + n.as_ref().map_or(0.0, |n| n.size().x + 6.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, z.control), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let p = ui.painter();
    p.rect(r, CornerRadius::same((z.control / 2.0) as u8), if on { c.press } else if resp.hovered() { c.hover } else { c.raised }, egui::Stroke::new(1.0, if on { color.unwrap_or(c.accent) } else { c.line }), egui::StrokeKind::Inside);
    let mut x = r.left() + 10.0;
    if let Some(k) = color { p.circle_filled(pos2(x + 4.0, r.center().y), 4.5, k); x += 14.0 }
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g.clone(), ink);
    if let Some(n) = n { p.galley(pos2(x + g.size().x + 6.0, r.center().y - n.size().y / 2.0), n, c.muted); }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A box keeps its height when a line is drawn to one of its free dots, or taken away: the boxes around it stay.
    #[test]
    fn a_line_does_not_make_its_box_grow() {
        let point = |i: i64, bound: bool| Line { end: End { device: 5, node: 5, binding: i, bound: if bound { vec![data::Other { device_id: 9, node_id: 9, binding_id: i, ..Default::default() }] } else { vec![] }, ..Default::default() }, device: "TV".into(), name: format!("HDMI {i}"), class: "HDMI".into(), ..Default::default() };
        let far = |i: i64| Line { end: End { device: 9, node: 9, binding: i, output: true, ..Default::default() }, device: "Matrix".into(), name: format!("Out {i}"), class: "HDMI".into(), ..Default::default() };
        let high = |used: &[i64]| {
            let rows: Vec<Line> = (0..14).map(|i| point(i, used.contains(&i))).chain((0..14).map(far)).collect();
            build(&rows, &Wish { free: true, ..Default::default() }, &BTreeSet::new()).cards.into_iter().find(|c| c.id == 5).unwrap().dots.len()
        };
        assert_eq!((high(&[]), high(&[2]), high(&[2, 5])), (8, 8, 8));
        // With nearly all of them in use there are still some to go to.
        assert_eq!(high(&[0, 1, 2, 3, 4, 5, 6]), 14);
    }
    /// A part that is wired to its own driver only: an open dot, and no "1 of 1 connected" without a line.
    #[test]
    fn what_is_wired_inside_a_device_does_not_count() {
        let to = |node: i64| vec![data::Other { device_id: node, node_id: node, binding_id: 1, ..Default::default() }];
        let point = |i: i64, bound: Vec<data::Other>| Line { end: End { device: 5, node: 5, binding: i, bound, ..Default::default() }, device: "Fireplace".into(), name: format!("Relay {i}"), class: "RELAY".into(), ..Default::default() };
        assert_eq!(counted(&[point(1, to(5))]), "connected inside the device only, to its own driver");
        assert_eq!(counted(&[point(1, to(5)), point(2, to(9)), point(3, vec![])]), "1 of 2 connected");
        assert!(!dot(&point(1, to(5)), Color32::RED).on && dot(&point(2, to(9)), Color32::RED).on);
    }
}
