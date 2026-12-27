//! The connections of a plan as lists, the way Composer has them and the page Connections of this program.
//!
//! At the left the house: rooms, devices and scenes, with a quiet word on those that still have something free. In the
//! middle the connections of the one that is chosen, and below what fits the connection that is picked there, in the
//! whole house. Drag one onto the other, double click what fits, or use the right mouse button. Nothing is changed
//! here: the list says what a hand did ([`Hand`]), just as the map does (`lines.rs`), and `wires.rs` makes the change.
use crate::{Act, Tab};
use crate::connections::Did;
use crate::data::Look;
use crate::house::kit_word;
use area::Signal;
use crate::wires::{self, Class, End, Hand, Model, Place, View, seldom, signal};
use egui::{Key, Ui, UiBuilder};
use kit::table::Column;
use kit::{Held, Icon, Node, Size, Table, Tree, colors, controls, drag, menu, pane, split, states};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// What is carried here: one end of a line, by its number.
const KIND: &str = "plan.connection";
const POINTS: &[Column] = &[Column::new("name", "Name", 160.0).grow(), Column::new("kind", "Type", 78.0), Column::new("class", "Connection", 170.0), Column::new("side", "Input/Output", 100.0), Column::new("to", "Connected To", 230.0).grow()];
const FITS: &[Column] = &[Column::new("device", "Device", 160.0), Column::new("name", "Name", 170.0).grow(), Column::new("room", "Room", 120.0), Column::new("class", "Connection", 130.0), Column::new("state", "State", 200.0).grow()];

/// One row of a list: an end, and what its cells say.
struct Row {
    key: i64,
    cells: Vec<String>,
    icon: Icon,
    /// Nothing is joined to it.
    free: bool,
    /// It holds one line and has it: a new one takes its place.
    full: bool,
    /// It is joined with the connection the list is about.
    here: bool,
}
/// A box of the map as a row of the tree: a device, a room or a scene.
struct Card { name: String, sub: String, /** The device as the plan calls it. */ device: Option<String>, /** Why nobody knows all of its connections yet. */ waits: Option<String>, ends: Vec<usize> }
/// The tree, made once for every time the plan is read.
struct House { of: Arc<Look>, nodes: Vec<Node>, cards: HashMap<i64, Card>, /** Floors and rooms: they start open. */ branches: Vec<i64> }

/// The room an end is in. A scene is in none.
fn room(e: &End) -> &str { &e.room }
/// "TV, HDMI 1", and with its room when that is another one than `near`: a house has more than one TV.
fn told(e: &End, near: &str) -> String { if e.place == Place::Device && room(e) != near { format!("{} ({}), {}", e.title(), room(e), e.shown()) } else { e.label() } }
/// What kind of plug it is.
fn plug(e: &End) -> Icon {
    let has = |w: &str| e.kinds.iter().any(|k| k.contains(w));
    if e.place == Place::Room || has("_SELECTION") { return Icon::Room }
    let Class::Of(s) = e.kinds.first().map_or(Class::OTHER, |k| signal(k)) else { return Icon::Outlet };
    match s {
        Signal::Video => Icon::Hdmi, Signal::Audio => Icon::AudioOut, Signal::Buttons => Icon::Keypad, Signal::Lights => Icon::Light, Signal::Network => Icon::Ethernet,
        Signal::Control => if has("IR_") { Icon::Ir } else if has("RELAY") { Icon::Relay } else if has("CONTACT") { Icon::Contact } else { Icon::Serial },
        Signal::Other => if has("TEMPERATURE") { Icon::Thermostat } else if has("SECURITY") { Icon::Security } else { Icon::Control },
    }
}
/// "Input" or "Output". A button and what it switches are called what they are: Composer and the map do not agree on which of them gives.
fn side(e: &End) -> &'static str { if let Some(k) = e.plugs() { return if !e.port() { "Plug" } else if k == wires::POWER { "Outlet" } else { "Port" } } match (e.is_button(), e.gives) { (true, true) => "Button", (true, false) => if e.place == Place::Scene { "Scene" } else { "Light" }, (_, true) => "Output", _ => "Input" } }
fn many(n: usize) -> String { match n { 0 => "No connections yet".into(), 1 => "1 connection".into(), n => format!("{n} connections") } }
/// "HDMI Input Devices", as Composer and the page Connections call it, and the classes themselves when there are several.
fn wanted(e: &End) -> (String, String) {
    if let Some(k) = e.plugs() { return (match (k == wires::POWER, e.port()) { (true, true) => "Devices to plug in", (true, false) => "Outlets", (false, true) => "Devices to plug in", _ => "Ports" }.into(), String::new()) }
    let side = if e.gives { "Input" } else { "Output" };
    match e.kinds.as_slice() { [one] => (format!("{one} {side} Devices"), String::new()), many => (format!("{side} Devices"), many.join(", ")) }
}
/// The title of a pane in two parts. When the space is short the first is cut, never the "for ...".
fn title_for(ui: &mut Ui, first: &str, tip: &str, second: &str, tools: impl FnOnce(&mut Ui)) {
    controls::pane_title(ui, "", |ui| {
        tools(ui);
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let c = colors();
            let w = if second.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(second.to_string(), kit::theme::body(), c.muted).size().x + 8.0 };
            let bold = egui::RichText::new(first).font(egui::FontId::new(kit::sizes().font + 0.5, kit::theme::semibold())).color(c.strong);
            let left = (ui.available_width() - w).max(60.0);
            let r = ui.scope(|ui| { ui.set_max_width(left); ui.add(egui::Label::new(bold).truncate()) }).inner;
            if !tip.is_empty() { r.on_hover_text(tip); }
            if !second.is_empty() { ui.add_space(4.0); ui.add(egui::Label::new(egui::RichText::new(second).color(c.muted)).truncate()); }
        });
    });
}
/// The rows that have these words, in the device, the name or the room.
fn found<'a>(rows: &'a [Row], words: &str) -> Vec<&'a Row> {
    let words = words.to_lowercase();
    rows.iter().filter(|r| { let t = r.cells.iter().take(3).cloned().collect::<Vec<_>>().join(" ").to_lowercase(); words.split_whitespace().all(|w| t.contains(w)) }).collect()
}
/// Whether what is held may be joined with this end.
fn may(h: &Held, look: &Look, m: &Model, to: Option<i64>) -> Result<(), String> {
    if h.kind != KIND { return Err("This is not a connection of this plan".into()) }
    let from = h.ids.first().and_then(|k| m.end(*k)).ok_or("This connection is gone")?;
    let to = to.and_then(|k| m.end(k)).ok_or("Drop it on a connection")?;
    wires::join(look, &m.ends, from, to, None).map(|_| ())
}
/// The line between an end and one at its other side, as a hand names it: where it begins, then where it stops.
fn between(e: &End, o: &End) -> (i64, i64) { if e.gives { (e.key(), o.key()) } else { (o.key(), e.key()) } }

impl House {
    fn new(look: &Arc<Look>, m: &Model) -> House {
        let mut of: HashMap<i64, Vec<usize>> = HashMap::new();
        for (i, e) in m.ends.iter().enumerate() { of.entry(e.card()).or_default().push(i) }
        let (mut nodes, mut cards, mut branches) = (vec![], HashMap::new(), vec![]);
        // How many of its ends somebody would still join: the hollow dots of the map.
        let free = |ends: &[usize]| match ends.iter().filter(|i| m.waits(**i)).count() { 0 => String::new(), n => format!("{n} free") };
        let mut put = |nodes: &mut Vec<Node>, id: i64, depth: usize, label: &str, icon: Icon, also: String, card: Card| {
            let mut n = Node::new(id, depth, label, icon).detail(free(&card.ends)).also(also).holds();
            n.muted = card.ends.is_empty();
            nodes.push(n);
            cards.insert(id, card);
        };
        for f in &look.floors {
            let id = kit::tree::key(&("floor", &f.name));
            nodes.push(Node::new(id, 0, if f.name.is_empty() { "Not in the house" } else { &f.name }, Icon::Floor));
            branches.push(id);
            for r in &f.rooms {
                let id = wires::card(&r.name, Place::Room);
                branches.push(id);
                put(&mut nodes, id, 1, &r.name, if r.missing { Icon::Warning } else { Icon::Room }, String::new(), Card { name: r.name.clone(), sub: "Room".into(), device: None, waits: None, ends: of.remove(&id).unwrap_or_default() });
                for d in &r.devices {
                    let id = wires::card(&d.full, Place::Device);
                    let card = Card { name: d.name.clone(), sub: r.name.clone(), device: Some(d.full.clone()), waits: if d.gone { Some(format!("The driver of {} is missing on this computer. Its other connections come with the driver: get it under To do.", d.name)) } else if d.driver.is_empty() && !d.plain { Some(format!("{} has no driver yet, and its connections come with the driver. Choose one under To do.", d.name)) } else { None }, ends: of.remove(&id).unwrap_or_default() };
                    put(&mut nodes, id, 2, &d.name, Icon::named(&d.icon), format!("{} {} {} {}", r.name, d.what, d.maker, d.model), card);
                }
            }
        }
        if !look.scenes.is_empty() {
            let id = kit::tree::key(&"scenes");
            nodes.push(Node::new(id, 0, "Scenes", Icon::Scene));
            branches.push(id);
            for s in &look.scenes {
                let id = wires::card(&format!("Scene {}", s.name), Place::Scene);
                put(&mut nodes, id, 1, &s.name, Icon::Scene, "scene".into(), Card { name: s.name.clone(), sub: "Scene".into(), device: None, waits: None, ends: of.remove(&id).unwrap_or_default() });
            }
        }
        House { of: look.clone(), nodes, cards, branches }
    }
}

/// The connections of one box, in the order its driver has them.
fn points(look: &Look, m: &Model, c: &Card) -> Vec<Row> {
    c.ends.iter().map(|&i| {
        let e = &m.ends[i];
        // What is on a port is said through any patch panel: "Kitchen TV, through Patch Panel 12".
        let to: Vec<String> = match e.lines[..] { [l] if e.plugs().is_some() => look.joined.get(l).and_then(|j| j.says.get(!e.gives as usize)).filter(|t| !t.is_empty()).map(|t| vec![t.clone()]), _ => None }.unwrap_or_else(|| m.others(e).map(|o| told(o, room(e))).collect());
        // What runs over it: the line it has says so, else the first thing it can be.
        let kind = e.lines.first().and_then(|l| look.joined.get(*l)).map(|j| j.kind.as_str()).or(e.kinds.first().map(String::as_str)).unwrap_or("");
        let class = kit_word(&e.kinds.iter().map(|k| wires::word(k)).fold(Vec::<String>::new(), |mut v, w| { if !v.contains(&w) { v.push(w) } v }).join(", "));
        Row { key: e.key(), cells: vec![e.shown(), signal(kind).name().into(), class, side(e).into(), if to.is_empty() { m.idle(i).into() } else { to.join(" and ") }], icon: plug(e), free: to.is_empty(), full: !e.open(), here: false }
    }).collect()
}
/// What fits one connection, everywhere in the house: what it is joined with first, then its own room, then the rest
/// in the order of the house. What a button seldom goes to comes last.
fn partners(look: &Look, m: &Model, p: &End, icons: &HashMap<i64, Icon>) -> Vec<Row> {
    let mut v: Vec<(usize, Row)> = m.ends.iter().enumerate().filter_map(|(i, e)| {
        // The line between the two, when there is one.
        let here = e.lines.iter().find(|l| e.gives != p.gives && p.lines.contains(l));
        let kind = match (wires::fits(p, e, None), here) { (Ok(k), _) => k, (Err(_), Some(l)) => look.joined.get(*l)?.kind.clone(), (Err(_), None) => return None };
        let to: Vec<String> = m.others(e).map(|o| told(o, room(e))).collect();
        let state = if here.is_some() { "Connected".into() } else if to.is_empty() { "Free".into() } else { format!("In use: {}", to.join(" and ")) };
        let name = if e.place == Place::Scene { format!("Scene {}", e.title()) } else { e.title().to_string() };
        let icon = if here.is_some() { Icon::Ok } else { icons.get(&e.card()).copied().unwrap_or(Icon::Device) };
        Some((i, Row { key: e.key(), cells: vec![name, e.shown(), if e.place == Place::Device { room(e).to_string() } else { String::new() }, kit_word(&wires::word(&kind)), state], icon, free: to.is_empty(), full: !e.open(), here: here.is_some() }))
    }).collect();
    v.sort_by_key(|(i, r)| (!r.here, p.port() && m.ends[*i].port() && m.ends[*i].gives, seldom(&m.ends[*i]), room(&m.ends[*i]) != room(p), *i));
    v.into_iter().map(|x| x.1).collect()
}

#[derive(Default)]
pub struct List {
    tree: Tree,
    /// The box whose connections are shown: a device, a room or a scene.
    card: Option<i64>,
    /// The connection that everything below is about.
    point: Option<i64>,
    points: Table,
    fits: Table,
    house: Option<Rc<House>>,
    mine: Option<(Arc<Look>, i64, Rc<Vec<Row>>)>,
    could: Option<(Arc<Look>, i64, Rc<Vec<Row>>)>,
    /// The floors and rooms that were opened once already.
    known: HashSet<i64>,
    /// Put the cursor into the search of what fits.
    to_search: bool,
    /// Bring the picked connection into view.
    reveal: bool,
    /// Somebody chose something here since the map was left.
    pub chosen: bool,
    /// The keys are for the list of what fits.
    below: bool,
    /// Somebody types into the search of what fits.
    typing: bool,
    /// The row of the tree that something held rests on, and since when.
    rest: Option<(i64, f64)>,
    /// What is held, over a row where it does not fit: letting go there says why, and what fits.
    unfit: Option<(i64, i64)>,
}

impl List {
    /// The box whose connections are shown.
    pub fn card(&self) -> Option<i64> { self.card }
    /// The connection that is picked.
    pub fn point(&self) -> Option<i64> { self.point }
    /// Show this box, and pick this end of it.
    pub fn choose(&mut self, card: i64, end: Option<i64>) { self.go(card, end); self.chosen = false }
    fn go(&mut self, card: i64, end: Option<i64>) {
        self.chosen = true;
        self.card = Some(card);
        self.tree.select(card);
        self.pick(end);
        self.points.selected = end.into_iter().collect();
        self.points.cursor = end;
        self.reveal = end.is_some();
    }
    fn pick(&mut self, end: Option<i64>) {
        if self.point != end { self.fits.selected.clear(); self.fits.filter.clear() }
        self.point = end;
    }

    /// `find`: the words of the search above it. `enter`: Enter was pressed there.
    pub fn show(&mut self, ui: &mut Ui, look: &Arc<Look>, m: &Model, find: &str, enter: bool) -> Did {
        let mut did = Did::default();
        if !self.house.as_ref().is_some_and(|h| Arc::ptr_eq(&h.of, look)) { self.house = Some(Rc::new(House::new(look, m))) }
        let Some(house) = self.house.clone() else { return did };
        for b in &house.branches { if self.known.insert(*b) { self.tree.open.insert(*b); } }
        // It begins where there is something to see.
        if self.card.is_none() && let Some(n) = house.nodes.iter().find(|n| house.cards.get(&n.id).is_some_and(|c| !c.ends.is_empty())) { self.choose(n.id, None) }
        if self.tree.filter != find { self.tree.filter = find.to_string() }
        // Enter goes to the first one that has the words.
        if enter && !find.trim().is_empty() {
            let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
            let all: Vec<&Node> = self.tree.visible(&house.nodes).into_iter().map(|i| &house.nodes[i]).filter(|n| house.cards.contains_key(&n.id)).collect();
            let has = |n: &Node, w: &String| format!("{} {}", n.label, n.also).to_lowercase().contains(w);
            // "den tv" is the TV, not the room it stands in.
            let hit = all.iter().find(|n| words.iter().all(|w| has(n, w))).or_else(|| all.iter().find(|n| words.iter().any(|w| has(n, w)))).copied();
            match hit { Some(n) => self.go(n.id, None), None => kit::toast::info(ui.ctx(), "Nothing in this plan has these words") }
        }
        let [left, right] = split::columns(ui, "plan.wires", [Size::Fixed(270.0, 190.0), Size::Rest(420.0)]);
        pane(ui, left, |ui| self.rooms(ui, look, m, &house, &mut did));
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("right"), |ui| {
            let [top, below] = split::rows(ui, "plan.wires.points", [Size::Rest(160.0), Size::Fixed(300.0, 150.0)]);
            pane(ui, top, |ui| self.connections(ui, look, m, &house, &mut did));
            pane(ui, below, |ui| self.partners(ui, look, m, &house, &mut did));
        });
        did
    }

    // ------------------------------------------------------------ the house
    fn rooms(&mut self, ui: &mut Ui, look: &Look, m: &Model, house: &House, did: &mut Did) {
        controls::pane_title(ui, "House", |ui| { controls::hint(ui, &many(look.joined.len())); });
        let held = drag::held(ui.ctx());
        let from = held.as_ref().filter(|h| h.kind == KIND).and_then(|h| h.ids.first()).and_then(|k| m.end(*k));
        let (over, unfit) = (Cell::new(None), Cell::new(None));
        let area = ui.available_rect_before_wrap();
        let out = self.tree.view(&house.nodes).single().accept(|_, to| {
            let from = from.ok_or("This is not a connection of this plan")?;
            // A device is one place to drop on, whatever part of its row the pointer is on.
            let kit::Place::Into(id) = to else { return Err(String::new()) };
            let c = house.cards.get(&id).ok_or("Drop it on a device, a room or a scene")?;
            over.set(Some(id));
            unfit.set(Some((from.key(), id)));
            if c.ends.is_empty() { return Err(format!("{} has no connections", c.name)) }
            wires::onto(look, &m.ends, from, id, None, View::List).map(|_| unfit.set(None))
        }).empty("No rooms in this plan yet").show(ui);
        let (pressed, up) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_released()));
        if from.is_some() && pressed { self.unfit = unfit.get().filter(|_| ui.rect_contains_pointer(area)) } else if let Some((k, card)) = self.unfit.take().filter(|_| up) { did.hand = Some(Hand::Onto(k, card)) }
        // Resting on a device shows its connections, with the drag still going: then it can be dropped on the very one.
        if let Some(id) = over.get().filter(|_| ui.rect_contains_pointer(area)) {
            let now = ui.input(|i| i.time);
            match self.rest {
                Some((was, since)) if was == id => if now - since > 0.8 && self.card != Some(id) { self.card = Some(id); self.chosen = true; self.tree.select(id) },
                _ => self.rest = Some((id, now)),
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else { self.rest = None }
        if out.changed && held.is_none() && drag::held(ui.ctx()).is_none() && let Some(id) = self.tree.one() { self.card = Some(id); self.chosen = true; self.pick(None); self.points.selected.clear() }
        out.menu(|ui, id| {
            let Some(c) = house.cards.get(&id) else { return };
            if menu::item(ui, Icon::Compare, "Show on the map", "").clicked() { did.other = Some((id, None)) }
            if let Some(d) = &c.device && menu::item(ui, Icon::Eye, "Show this device", "").clicked() { did.act = Some(Act::Device(d.clone())) }
        });
        if let Some(d) = out.dropped && let kit::Place::Into(id) = d.to && let Some(k) = d.held.ids.first().filter(|_| d.held.kind == KIND) { did.hand = Some(Hand::Onto(*k, id)) }
    }

    // ------------------------------------------------------------ the connections of one
    fn connections(&mut self, ui: &mut Ui, look: &Arc<Look>, m: &Model, house: &House, did: &mut Did) {
        let card = self.card.and_then(|c| Some((c, house.cards.get(&c)?)));
        controls::pane_title(ui, card.map_or("Connections", |c| &c.1.name), |ui| if let Some((_, c)) = card { controls::hint(ui, &c.sub); });
        let Some((id, c)) = card else {
            return if self.card.is_some() { states::empty(ui, Icon::AreaConnections, "Nothing to connect here", "Rooms, devices and scenes have connections. Select one of them at the left.") } else { states::empty(ui, Icon::AreaConnections, "Nothing selected", "Select a room or a device to see its connections.") };
        };
        if !self.mine.as_ref().is_some_and(|x| Arc::ptr_eq(&x.0, look) && x.1 == id) { self.mine = Some((look.clone(), id, Rc::new(points(look, m, c)))) }
        let Some(rows) = self.mine.as_ref().map(|x| x.2.clone()) else { return };
        if std::mem::take(&mut self.reveal) && let Some(at) = self.point.and_then(|k| rows.iter().position(|r| r.key == k)) { self.points.rows.reveal(at) }
        if let Some(why) = c.waits.as_ref().filter(|_| !rows.is_empty()) { states::note(ui, Icon::Warning, why) }
        let empty = c.waits.clone().unwrap_or("This has no connections".into());
        let held = drag::held(ui.ctx());
        let k = colors();
        // Let go on one it does not fit: the reason is said, like in the list below and on the map.
        let no: Cell<Option<(i64, i64)>> = Cell::new(None);
        let mut t = std::mem::take(&mut self.points);
        let out = t.view(POINTS, rows.len(), |r| rows[r].key)
            .text(|r, i| rows[r].cells[i].as_str().into())
            .icon(|r| (rows[r].icon, rows[r].free.then_some(k.faint)))
            .tone(|r| if let Some(h) = &held { may(h, look, m, Some(rows[r].key)).is_err().then_some(k.faint) } else if rows[r].free { Some(k.muted) } else { None })
            .single().drag(KIND)
            .accept(|h, to| { let r = may(h, look, m, to); no.set(if r.is_err() { h.ids.first().copied().zip(to).filter(|(a, b)| h.kind == KIND && a != b) } else { None }); r })
            .empty(&empty).show(ui);
        if out.changed { self.pick(t.one()) }
        if out.activated.is_some() { self.to_search = true }
        let mut go = None;
        out.menu(|ui, key| {
            let Some(e) = m.end(key) else { return };
            if e.steps {
                if menu::item(ui, Icon::Keypad, "Change it under Keypads", "").clicked() { did.act = Some(Act::Go(Tab::Keypads)) }
                if menu::item(ui, Icon::Compare, "Show on the map", "").clicked() { did.other = Some((id, Some(key))) }
                return;
            }
            let others: Vec<&End> = m.others(e).collect();
            if menu::item(ui, Icon::Bind, "Find a device to connect", "Enter").clicked() { self.to_search = true }
            match others.as_slice() {
                [] => { menu::item_with(ui, Icon::Unbind, "Disconnect", "Del", None, "Not connected"); }
                [o] => {
                    let (a, b) = between(e, o);
                    if menu::danger(ui, Icon::Unbind, "Disconnect", "Del").clicked() { did.hand = Some(Hand::Cut(a, b)) }
                    // Two plugs that take more than one kind of cable: which one is pulled there.
                    let kinds = m.wire(a, b).map_or(vec![], |n| wires::cables(look, &m.ends, n).into_iter().map(|k| (look.joined[n].kind == k, k)).collect());
                    if !kinds.is_empty() { menu::sub(ui, "Which cable", |ui| for (i, (is, k)) in kinds.iter().enumerate() { if menu::item_with(ui, Icon::None, &wires::word(k), "", Some(*is), "").clicked() && !is { did.hand = Some(Hand::Kind(a, b, i)) } }) }
                }
                all => {
                    for o in all { let (a, b) = between(e, o); if menu::danger(ui, Icon::Unbind, &format!("Disconnect {}", told(o, room(e))), "").clicked() { did.hand = Some(Hand::Cut(a, b)) } }
                    if menu::danger(ui, Icon::Unbind, &format!("Disconnect all {}", all.len()), "Del").clicked() { did.hand = Some(Hand::Clear(key)) }
                }
            }
            menu::separator(ui);
            if let Some(p) = m.port(key) && menu::item(ui, Icon::Ethernet, "Show its port", "").clicked() { did.other = Some((id, Some(p))); did.over = Some(View::Ports) }
            for o in &others { if menu::item(ui, Icon::Jump, &format!("Go to {}", told(o, room(e))), "").clicked() { go = Some((o.card(), Some(o.key()))) } }
            if menu::item(ui, Icon::Compare, "Show on the map", "").clicked() { did.other = Some((id, Some(key))) }
        });
        if let Some((h, Some(to))) = out.dropped() && let Some(from) = h.ids.first() { did.hand = Some(Hand::Join(*from, to)) }
        if ui.input(|i| i.pointer.any_released()) && let Some((a, b)) = no.get() { did.hand = Some(Hand::Join(a, b)) }
        // Delete takes away what the picked connection is joined with.
        // Also when nothing here was clicked yet: whoever comes from the map finds it picked, and looks at it.
        if (out.focused || !self.below) && self.pressed_delete(ui) && let Some(k) = t.one() { did.hand = Some(Hand::Clear(k)) }
        self.points = t;
        if let Some((card, end)) = go { self.go(card, end) }
    }
    /// Delete or Backspace, while nobody types and nothing is in the hand.
    fn pressed_delete(&self, ui: &Ui) -> bool {
        !ui.ctx().text_edit_focused() && ui.memory(|x| x.top_modal_layer().is_none()) && drag::held(ui.ctx()).is_none() && ui.input(|i| (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) && i.modifiers.is_none())
    }

    // ------------------------------------------------------------ what fits it
    /// What Enter connects while somebody types: the one that is picked, or the first that nothing has to leave for.
    fn next<'a>(&self, rows: &'a [Row]) -> Option<&'a Row> {
        let v = found(rows, &self.fits.filter);
        let picked = self.fits.one().and_then(|k| v.iter().find(|r| r.key == k)).copied();
        if picked.is_some() || self.fits.filter.trim().is_empty() { return picked }
        let open = |r: &&&Row| !r.here && !r.full;
        v.iter().filter(open).find(|r| r.free).or_else(|| v.iter().find(open)).copied()
    }
    fn partners(&mut self, ui: &mut Ui, look: &Arc<Look>, m: &Model, house: &House, did: &mut Did) {
        let point = self.point.and_then(|k| m.end(k));
        let rows = point.and_then(|p| {
            if !self.could.as_ref().is_some_and(|x| Arc::ptr_eq(&x.0, look) && x.1 == p.key()) {
                let icons: HashMap<i64, Icon> = house.nodes.iter().map(|n| (n.id, n.icon)).collect();
                self.could = Some((look.clone(), p.key(), Rc::new(partners(look, m, p, &icons))));
            }
            self.could.as_ref().map(|x| x.2.clone())
        });
        let picked = self.fits.one().and_then(|k| rows.as_ref()?.iter().find(|r| r.key == k)).map(|r| (r.key, r.here));
        let mut go = false;
        let (first, tip) = point.map_or(("Input and Output Devices".to_string(), String::new()), wanted);
        title_for(ui, &first, &tip, &point.map_or(String::new(), |p| format!("for {} -> {}", p.title(), p.shown())), |ui| if point.is_some() {
            let (ok, why) = match picked { None => (false, "Pick one in the list below first"), Some((_, true)) => (false, "These two are already connected"), _ => (true, "") };
            go = controls::button_with(ui, Icon::Bind, "Connect", controls::Tone::Normal, ok, why).clicked();
            // What Enter does, while somebody types.
            let next = self.next(rows.as_ref().map_or(&[], |r| r.as_slice())).filter(|r| self.typing && !r.here).and_then(|r| m.end(r.key));
            if let Some(e) = next { ui.add_space(6.0); controls::hint(ui, &format!("{} connects {}", kit::keys::named("Enter"), e.label())); }
        });
        let (Some(p), Some(rows)) = (point, rows) else {
            self.below = false;
            return states::empty(ui, Icon::Bind, "Select a connection above to see what can be connected to it.", "Then type a name, double-click a row, or drag one onto the other. A connection can also be dropped on a device at the left.");
        };
        let mut enter = false;
        controls::toolbar(ui, |ui| {
            let r = controls::search(ui, &mut self.fits.filter, &kit::keys::named("Type a device or room, Enter connects the first free one"), 0.0);
            if std::mem::take(&mut self.to_search) { r.request_focus() }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            self.typing = self.to_search || ui.memory(|x| x.has_focus(r.id));
            // Up and down pick a row without leaving the field.
            let step = if r.has_focus() { ui.input(|i| i.key_pressed(Key::ArrowDown) as i64 - i.key_pressed(Key::ArrowUp) as i64) } else { 0 };
            if step != 0 {
                let v = found(&rows, &self.fits.filter);
                if !v.is_empty() { let at = self.fits.one().and_then(|k| v.iter().position(|r| r.key == k)); let n = at.map_or(0, |a| (a as i64 + step).clamp(0, v.len() as i64 - 1) as usize); self.fits.select(v[n].key); self.fits.rows.reveal(n) }
            }
        });
        // Only taken ones have the words: said here, and nothing is done until one of them is picked.
        if self.typing && !self.fits.filter.trim().is_empty() && self.next(&rows).is_none() {
            let v = found(&rows, &self.fits.filter);
            let text = match v[..] {
                [] => "Nothing here has these words.".to_string(),
                [r] if r.here => format!("{}, {} is connected here already.", r.cells[0], r.cells[1]),
                [r] => format!("{}, {} is in use by {}. Pick the row to replace that connection.", r.cells[0], r.cells[1], r.cells[4].trim_start_matches("In use: ")),
                _ => format!("All {} that match are in use. Pick one to replace its connection.", v.len()),
            };
            controls::toolbar(ui, |ui| { Icon::Info.show_with(ui, kit::sizes().icon, colors().info); ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text); });
        }
        let empty = if p.steps { p.runs_steps() } else if p.plugs().is_some() { "Nothing else in this plan fits here.".into() } else { if p.is_button() { "Nothing else in this plan has a button link that fits here.".into() } else { format!("No device in this plan has an {} of the type {}.", if p.gives { "input" } else { "output" }, p.kinds.join(" or ")) } };
        let held = drag::held(ui.ctx());
        let k = colors();
        // Let go on one it does not fit: the reason is said, like on the map.
        let no: Cell<Option<(i64, i64)>> = Cell::new(None);
        let mut t = std::mem::take(&mut self.fits);
        let out = t.view(FITS, rows.len(), |r| rows[r].key)
            .text(|r, i| rows[r].cells[i].as_str().into())
            .icon(|r| (rows[r].icon, None))
            .tone(|r| if rows[r].here { Some(k.ok) } else if held.as_ref().is_some_and(|h| may(h, look, m, Some(rows[r].key)).is_err()) || rows[r].full { Some(k.muted) } else { None })
            .single().drag(KIND)
            .accept(|h, to| { let r = may(h, look, m, to); no.set(if r.is_err() { h.ids.first().copied().zip(to) } else { None }); r })
            .empty(&empty).show(ui);
        let mut join = out.activated;
        let mut show = None;
        out.menu(|ui, key| {
            let (Some(e), Some(r)) = (m.end(key), rows.iter().find(|r| r.key == key)) else { return };
            let (a, b) = between(p, e);
            if r.here { if menu::danger(ui, Icon::Unbind, "Disconnect", "Del").clicked() { did.hand = Some(Hand::Cut(a, b)) } }
            // An end that holds one line gives up the one it has.
            else if menu::item(ui, Icon::Bind, if p.open() && e.open() { "Connect" } else { "Replace its connection" }, "").clicked() { join = Some(key) }
            menu::separator(ui);
            if menu::item(ui, Icon::Jump, &format!("Show {}", r.cells[0]), "").clicked() { show = Some((e.card(), Some(key))) }
        });
        if let Some((h, Some(to))) = out.dropped() && let Some(from) = h.ids.first() { did.hand = Some(Hand::Join(*from, to)) }
        if ui.input(|i| i.pointer.any_released()) && let Some((a, b)) = no.get() { did.hand = Some(Hand::Join(a, b)) }
        self.below = out.focused;
        if out.focused && self.pressed_delete(ui) && let Some(e) = t.one().and_then(|k| m.end(k)) && rows.iter().any(|r| r.key == e.key() && r.here) { let (a, b) = between(p, e); did.hand = Some(Hand::Cut(a, b)) }
        self.fits = t;
        if enter {
            // Nothing free has the words: the line under them says so, and the cursor stays.
            join = self.next(&rows).filter(|r| !r.here).map(|r| r.key);
            if join.is_none() { self.to_search = true }
        }
        if go { join = picked.map(|x| x.0) }
        if let Some(to) = join { did.hand = Some(Hand::Join(p.key(), to)) }
        if let Some((card, end)) = show { self.go(card, end) }
    }
}
