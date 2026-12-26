//! The plan as a wiring map: a box for every device, room and scene, a line for everything that is joined, and a
//! hollow dot wherever a line can still go. Pull one from dot to dot and the plan has it.
//!
//! The hands are those of the map on the page Connections (`kit::graph`). What they change is said in `wires.rs`,
//! which the list of the same lines (`list.rs`) uses too.
use crate::{Act, Tab};
use crate::connections::Did;
use crate::data::{Look, called};
use crate::wires::{self, Class, End, Hand, Model, Place, View, seldom, signal};
use egui::{Color32, Key, Rect, Ui, UiBuilder, vec2};
use kit::graph::{Card, Dot, Event, Graph, Map, Spot, Wire};
use kit::{Icon, colors, controls, menu, sizes};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// How many of its free dots a box shows before the rest waits behind "Show more".
const FREE: usize = 8;
/// The space kept free around the map when all of it is in view.
const AIR: egui::Vec2 = vec2(24.0, 24.0);

struct Made { of: Arc<Look>, wish: Option<Class>, open: BTreeSet<i64>, theme: Color32, map: Rc<Map> }

#[derive(Default)]
pub struct Lines {
    graph: Graph,
    wish: Option<Class>,
    /// The boxes that show all their dots.
    open: BTreeSet<i64>,
    made: Option<Made>,
    /// How many dots the line in the hand fits.
    fitting: usize,
    /// Show this box as soon as there is a picture: where the list was. `true`: somebody asked for it, so say it when the map does not have it.
    goto: Option<(i64, bool)>,
    /// The picture that all of it was brought into view for.
    seen: Option<u64>,
}

impl Lines {
    /// The kind of line the map is about. None: every kind.
    pub fn wish(&self) -> Option<Class> { self.wish }
    /// What is picked on the map.
    pub fn picked(&self) -> Option<Spot> { self.graph.selected }
    /// Bring this box into the middle the next time the map is drawn. `asked`: somebody wants to see it there, so it is said when the map does not have it.
    pub fn go(&mut self, card: i64, asked: bool) { self.goto = Some((card, asked)) }

    /// The kinds of line to choose from, in the bar above the map.
    pub fn bar(&mut self, ui: &mut Ui, model: &Model) {
        // It opens on everything, so no kind looks missing; a single kind is chosen from the bar.
        if self.wish.is_some_and(|s| !model.count.contains_key(&s)) { self.wish = None }
        let names: Vec<(Option<Class>, String)> = std::iter::once((None, "Everything".to_string())).chain(model.count.iter().map(|(s, n)| (Some(*s), if *n > 0 { format!("{} {n}", s.name()) } else { s.name().to_string() }))).collect();
        let names: Vec<(Option<Class>, &str)> = names.iter().map(|(s, n)| (*s, n.as_str())).collect();
        // The search beside it needs its room: in a narrow window the kinds are a list to choose from.
        let wide: f32 = names.iter().map(|(_, n)| ui.painter().layout_no_wrap(n.to_string(), kit::theme::body_medium(), colors().text).size().x + 22.0).sum();
        if wide + 150.0 <= ui.available_width() { controls::segments(ui, &mut self.wish, &names); } else { controls::choice(ui, "Kind of connection", &mut self.wish, &names, 130.0); }
    }

    /// `find`: the words of the search above it. `enter`: Enter was pressed there.
    pub fn show(&mut self, ui: &mut Ui, look: &Arc<Look>, model: &Model, find: &str, enter: bool) -> Did {
        let mut did = Did::default();
        if self.graph.find != find { self.graph.find = find.to_string() }
        let theme = colors().sky;
        let fresh = |me: &Self| me.made.as_ref().is_some_and(|m| Arc::ptr_eq(&m.of, look) && m.wish == me.wish && m.open == me.open && m.theme == theme);
        if !fresh(self) { self.made = Some(Made { of: look.clone(), wish: self.wish, open: self.open.clone(), theme, map: Rc::new(build(look, model, self.wish, &self.open)) }) }
        // Where the list was is shown, whatever kind the map was about: under a kind it has lines of, else one it waits
        // for, and under everything only when nothing else has it.
        if let Some((id, _)) = self.goto && self.wish.is_some() && !self.made.as_ref().is_some_and(|m| m.map.cards.iter().any(|c| c.id == id)) {
            let mine = || model.ends.iter().filter(|e| e.card() == id);
            let lined = mine().flat_map(|e| &e.lines).filter_map(|l| look.joined.get(*l)).map(|j| signal(&j.kind));
            let free = mine().filter(|e| e.open()).flat_map(|e| e.kinds.iter().map(|k| signal(k)));
            let mut tries: Vec<Option<Class>> = vec![];
            for w in lined.chain(free).map(Some).chain([None]) { if w != self.wish && !tries.contains(&w) { tries.push(w) } }
            for w in tries {
                let map = build(look, model, w, &self.open);
                if !map.cards.iter().any(|c| c.id == id) { continue }
                self.wish = w;
                self.made = Some(Made { of: look.clone(), wish: w, open: self.open.clone(), theme, map: Rc::new(map) });
                break;
            }
        }
        let Some(map) = self.made.as_ref().map(|m| m.map.clone()) else { return did };
        let all = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(all);
        let (ground, bar): (Rect, Rect) = all.split_top_bottom_at_y(all.bottom() - sizes().bar);
        let wish = self.wish;
        // Which picture it is: another plan or another kind is arranged from the start.
        let picture = kit::tree::key(&(&look.house, wish)) as u64;
        let (mut act, mut fit, mut hand, mut other, mut over) = (None, 0, None, None, None);
        let device = |id: i64| model.ends.iter().find(|e| e.card() == id && e.place == Place::Device).map(|e| e.at.clone()).filter(|d| look.device(d).is_some());
        // Where a place on the map is in the list: its box, and its end.
        let listed = |s: Spot| match s { Spot::Card(id) => Some((id, None)), Spot::Dot(k) | Spot::Wire(_, k) => model.end(k).map(|e| (e.card(), Some(k))), Spot::Ground => None };
        let events = ui.scope_builder(UiBuilder::new().max_rect(ground).id_salt("ground"), |ui| self.graph.show(ui, &map, picture, |ui, spot| {
            // One line: it goes, or it is another kind of cable when its two plugs take more than one.
            let mut one = |ui: &mut Ui, a: i64, b: i64, key: &str| {
                if menu::danger(ui, Icon::Unbind, "Disconnect", key).clicked() { hand = Some(Hand::Cut(a, b)) }
                let kinds = model.wire(a, b).map_or(vec![], |n| wires::cables(look, &model.ends, n).into_iter().map(|k| (look.joined[n].kind == k, k)).collect());
                if !kinds.is_empty() { menu::sub(ui, "Which cable", |ui| for (i, (is, k)) in kinds.iter().enumerate() { if menu::item_with(ui, Icon::None, &wires::word(k), "", Some(*is), "").clicked() && !is { hand = Some(Hand::Kind(a, b, i)) } }) }
            };
            match spot {
                Spot::Wire(a, b) => one(ui, a, b, "Del"),
                Spot::Dot(k) if model.end(k).is_some_and(|e| e.steps) => if menu::item(ui, Icon::Keypad, "Change it under Keypads", "").clicked() { act = Some(Act::Go(Tab::Keypads)) },
                Spot::Dot(k) => if let Some(e) = model.end(k) {
                    // Only the lines that are in the picture.
                    let on: Vec<(i64, i64, &End)> = e.lines.iter().filter_map(|l| { let (a, b) = *model.line.get(*l)?; let (a, b) = (&model.ends[a], &model.ends[b]); map.wires.iter().any(|w| (w.from, w.to) == (a.key(), b.key())).then_some((a.key(), b.key(), if e.gives { b } else { a })) }).collect();
                    match on.as_slice() {
                        [] => { menu::item_with(ui, Icon::Bind, "Drag from this dot to connect it", "", None, "Hold the mouse on the dot and drag to what it connects to"); }
                        [(a, b, _)] => one(ui, *a, *b, ""),
                        many => for (a, b, other) in many { if menu::danger(ui, Icon::Unbind, &format!("Disconnect from {}", other.label()), "").clicked() { hand = Some(Hand::Cut(*a, *b)) } },
                    }
                }
                _ => {}
            }
            let card = match spot { Spot::Card(id) => Some(id), Spot::Dot(k) => model.end(k).map(End::card), _ => None };
            if spot != Spot::Ground && menu::item(ui, Icon::List, if matches!(spot, Spot::Card(_)) { "Show its connections in the list" } else { "Show it in the list" }, "").clicked() { other = listed(spot) }
            let port = match spot { Spot::Dot(k) => model.port(k), Spot::Wire(a, b) => model.port(a).or(model.port(b)), _ => None };
            if let Some(p) = port && menu::item(ui, Icon::Ethernet, "Show its port", "").clicked() { other = Some((card.unwrap_or(p), Some(p))); over = Some(View::Ports) }
            if let Some(d) = card.and_then(device) { if menu::item(ui, Icon::Eye, "Show this device", "").clicked() { act = Some(Act::Device(d)) } }
            if spot != Spot::Ground { menu::separator(ui) }
            if menu::item(ui, Icon::Target, "Zoom to Fit", "").clicked() { fit = 1 }
            if menu::item(ui, Icon::Refresh, "Auto Arrange", "").clicked() { fit = 2 }
        })).inner;
        // A new picture begins with all of it in view, however big the house is.
        if self.seen.replace(picture) != Some(picture) { self.graph.fit(ground.size() - AIR) }
        if let Some((id, asked)) = self.goto.take() {
            // A box is on the map when it has a line, or when something in the plan could be joined to it.
            if self.graph.has(id) { self.graph.go_to(id) } else if asked { kit::toast::info(ui.ctx(), "It is not on the map: nothing in this plan fits its connections yet") }
        }
        for e in events {
            match e {
                Event::Pull(k) => {
                    let Some(from) = model.end(k) else { self.graph.let_go(); continue };
                    // Everything it fits lights up, also what a box only shows when the line rests on it. Free ones first.
                    let mut v: Vec<&End> = model.ends.iter().filter(|e| wires::join(look, &model.ends, from, e, wish).is_ok()).collect();
                    v.sort_by_key(|e| !e.open());
                    self.fitting = v.len();
                    let ink = from.kinds.iter().map(|k| signal(k)).find(|s| wish.is_none_or(|w| w == *s)).unwrap_or(Class::OTHER).color();
                    let mut all: HashMap<i64, Vec<Dot>> = HashMap::new();
                    for e in v { all.entry(e.card()).or_default().push(dot(e, model, !e.lines.is_empty(), ink)) }
                    self.graph.fits(all);
                }
                Event::Join(a, b) => hand = Some(Hand::Join(a, b)),
                Event::Onto(k, card) => hand = Some(Hand::Onto(k, card)),
                Event::Unfold(id) => if !self.open.remove(&id) { self.open.insert(id); },
                // A double click shows it in the list, as on the page Connections.
                Event::Open(s) => other = listed(s),
                // Let go in the open: nothing happens.
                Event::Loose(_) | Event::Hang(..) | Event::Picked => {}
            }
        }
        // The keys are for the line that is picked, unless somebody types.
        if !ui.ctx().text_edit_focused() && ui.memory(|m| m.top_modal_layer().is_none()) && self.graph.pulling().is_none() {
            let key = |k: Key| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
            if (key(Key::Delete) || key(Key::Backspace)) && let Some(Spot::Wire(a, b)) = self.graph.selected { hand = Some(Hand::Cut(a, b)) }
            if key(Key::Escape) { self.graph.selected = None }
        }
        if enter && !self.graph.find.trim().is_empty() {
            // Enter goes from one that was found to the next.
            let v = self.graph.found();
            let at = match self.graph.selected { Some(Spot::Card(c)) => v.iter().position(|x| *x == c).map_or(0, |i| i + 1), _ => 0 };
            match v.get(at % v.len().max(1)) { Some(c) => self.graph.go_to(*c), None => kit::toast::info(ui.ctx(), "Not on this map. Try Everything") }
        }
        ui.painter().hline(bar.x_range(), bar.top(), egui::Stroke::new(1.0, colors().line));
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(sizes().pad, 4.0))).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            // Closer, farther, all of it: from right to left.
            ui.spacing_mut().item_spacing.x = 3.0;
            if controls::icon_button(ui, Icon::Refresh, "Auto Arrange").clicked() { fit = 2 }
            if controls::icon_button(ui, Icon::Target, "Zoom to Fit").clicked() { fit = 1 }
            if controls::icon_button(ui, Icon::Add, "Zoom In").clicked() { self.graph.zoom_by(1.25) }
            if controls::icon_button(ui, Icon::Remove, "Zoom Out").clicked() { self.graph.zoom_by(1.0 / 1.25) }
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(4.0);
            if let Some(Spot::Wire(a, b)) = self.graph.selected && controls::danger(ui, Icon::Unbind, "Disconnect").clicked() { hand = Some(Hand::Cut(a, b)) }
            let text = self.words(look, model, map.wires.len());
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(egui::RichText::new(text).font(kit::theme::small()).color(colors().muted)).truncate()));
        });
        match fit { 1 => self.graph.fit(ground.size() - AIR), 2 => { self.graph.tidy(); self.seen = None } _ => {} }

        (did.hand, did.act, did.other, did.over) = (hand, act, other, over);
        did
    }

    /// One line about what the pointer is on, and what can be done with it.
    fn words(&self, look: &Look, m: &Model, lines: usize) -> String {
        if let Some(e) = self.graph.pulling().and_then(|k| m.end(k)) {
            return if e.steps { format!("{}. Esc stops.", e.runs_steps()) } else if self.fitting == 0 { format!("{}: nothing in this plan fits it yet. Esc stops.", e.label()) } else { format!("{}: let go on a dot that lights up. Esc stops.", e.label()) };
        }
        let end = |k: i64| m.end(k).map_or(String::new(), End::label);
        match self.graph.about() {
            Some(s @ Spot::Wire(a, b)) => format!("{} goes to {}{}{}", end(a), end(b), m.wire(a, b).and_then(|n| look.joined.get(n)).filter(|j| j.labels.iter().any(|l| !l.is_empty())).map_or(String::new(), |j| format!(". Labels: {}", j.labels.join(" and "))), if self.graph.selected == Some(s) { ". Delete disconnects it, Esc lets go." } else { ". Click it to pick it." }),
            Some(Spot::Dot(k)) => m.end(k).zip(m.place(k)).map_or(String::new(), |(e, i)| if e.steps { format!("{}.", e.runs_steps()) } else { format!("{}: {}", e.label(), m.goes(e).unwrap_or_else(|| if m.mate[i] { "free. Drag from it, or click it and then what it connects to.".into() } else { "nothing in this plan fits it yet.".into() })) }),
            Some(Spot::Card(id)) => match m.ends.iter().find(|e| e.card() == id) {
                Some(e) if e.place == Place::Room => format!("{}: a room. Drag from a TV, a receiver or a thermostat to what it uses.", e.at),
                Some(e) if e.place == Place::Scene => format!("{}: drag from a button of a keypad to it.", e.at),
                Some(e) => look.device(&e.at).map_or_else(|| called(&e.room, &e.title), |d| if d.gone { format!("{}: its driver is missing. Get it under To do.", called(&e.room, &e.title)) } else { format!("{}: {} {} {}", called(&e.room, &e.title), d.what, d.maker, d.model).trim_end().to_string() }),
                None => String::new(),
            },
            _ => match lines {
                0 => "No connections yet. Drag from one dot to another to connect them.".into(),
                n => format!("{}. Drag from one dot to another to connect them. Click a connection and press Delete to disconnect it.", crate::data::many(n, "connection")),
            },
        }
    }
}

fn dot(e: &End, m: &Model, on: bool, color: Color32) -> Dot {
    let state = m.goes(e).map_or_else(|| m.place(e.key()).map_or("Free", |i| m.idle(i)).to_string(), |g| kit_word(&g));
    Dot { key: e.key(), name: if e.steps { format!("{} (own steps)", e.shown()) } else { e.shown() }, tip: format!("{}\n{}\n{state}", e.label(), kit_word(&e.kinds.iter().map(|k| wires::word(k)).collect::<Vec<_>>().join(", "))), out: e.gives, color, on }
}
fn kit_word(s: &str) -> String { crate::house::kit_word(s) }

/// Where the network and the power come from stands left of what they go to, also before a cable is there: then one that
/// is pulled goes straight across, and not round the boxes. Never against the cables of the plan.
fn beside(look: &Look, m: &Model, wish: Option<Class>, map: &mut Map) {
    let power = match wish { Some(Class::NETWORK) => false, Some(Class::Power) => true, _ => return };
    let boxes: Vec<(i64, u8, i64)> = map.cards.iter().filter_map(|c| {
        let at = &m.ends.iter().find(|e| e.card() == c.id)?.at;
        let gives = look.ports.gear.iter().any(|g| g.full == *at && g.outlets > 0);
        Some((c.id, if !power { wires::near(look, at).min(4) } else if gives { 0 } else { 1 }, c.dots.first()?.key))
    }).collect();
    let mut goes: HashMap<i64, Vec<i64>> = HashMap::new();
    for (a, b) in &m.line { if let (true, Some(x), Some(y)) = (wish.is_some_and(|w| m.ends[*a].is(w)), m.ends.get(*a), m.ends.get(*b)) { goes.entry(x.card()).or_default().push(y.card()) } }
    let leads = |goes: &HashMap<i64, Vec<i64>>, from: i64, to: i64| { let (mut seen, mut next) = (HashSet::new(), vec![from]); while let Some(x) = next.pop() { if x == to { return true } if seen.insert(x) { next.extend(goes.get(&x).into_iter().flatten()) } } false };
    let mut steps: Vec<u8> = boxes.iter().map(|b| b.1).collect();
    steps.sort_unstable();
    steps.dedup();
    for two in steps.windows(2) {
        // One of each step is enough to hold the next one in its place.
        let Some(from) = boxes.iter().find(|b| b.1 == two[0]) else { continue };
        for to in boxes.iter().filter(|b| b.1 == two[1] && !m.line.iter().any(|(_, x)| m.ends[*x].card() == b.0 && wish.is_some_and(|w| m.ends[*x].is(w)))) {
            if leads(&goes, to.0, from.0) { continue }
            goes.entry(from.0).or_default().push(to.0);
            map.near.push((from.2, to.2));
        }
    }
}

/// The boxes and lines for a kind of signal. `open`: the boxes that show all their dots.
fn build(look: &Look, m: &Model, wish: Option<Class>, open: &BTreeSet<i64>) -> Map {
    let takes = |s: Class| wish.is_none_or(|w| w == s);
    let shown = |l: &usize| look.joined.get(*l).is_some_and(|j| takes(signal(&j.kind)));
    // What a dot is: it has a line of this kind, or it waits for one.
    let lined: Vec<bool> = m.ends.iter().map(|e| e.lines.iter().any(shown)).collect();
    let waits = |i: usize| { let e = &m.ends[i]; e.steps && takes(Class::BUTTONS) || !lined[i] && e.open() && wish.map_or(e.plugs().is_none(), |w| e.is(w)) && (m.mate[i] || e.place == Place::Device) };
    // The boxes in the order they are met: what is joined first, then what waits for a line, devices before rooms.
    let (mut order, mut cards): (Vec<i64>, HashMap<i64, Vec<usize>>) = (vec![], HashMap::new());
    let mut put = |e: usize| { let id = m.ends[e].card(); let v = cards.entry(id).or_insert_with(|| { order.push(id); vec![] }); if !v.contains(&e) { v.push(e) } };
    for (l, (a, b)) in m.line.iter().enumerate() { if shown(&l) { put(*a); put(*b) } }
    for i in 0..m.ends.len() { if lined[i] || waits(i) { put(i) } }
    let slim = !matches!(wish, Some(Class::VIDEO | Class::AUDIO));
    let mut map = Map::default();
    for id in order {
        let mut mine = cards.remove(&id).unwrap_or_default();
        mine.sort_unstable();
        let all = open.contains(&id);
        // Where a line can still go: the first few of many. What nothing in the plan fits, and what is seldom wanted, waits behind "Show more".
        let mut left = FREE;
        // Also by the word of the plan ("watch"), and by what waits behind "Show more".
        let also = mine.iter().map(|&i| format!("{} {}", m.ends[i].name, m.ends[i].shown())).collect::<Vec<_>>().join(" ");
        let show: Vec<usize> = mine.iter().copied().filter(|&i| lined[i] || all || m.ends[i].steps || m.mate[i] && !seldom(&m.ends[i]) && { let fits = left > 0; left = left.saturating_sub(1); fits }).collect();
        if show.is_empty() { continue }
        let first = &m.ends[mine[0]];
        let (title, sub, icon) = match first.place {
            Place::Room => (first.at.clone(), "Room".to_string(), Icon::Room),
            Place::Scene => (first.title().to_string(), "Scene".to_string(), Icon::Scene),
            Place::Device => (first.title().to_string(), first.room.clone(), look.device(&first.at).map_or(Icon::Device, |d| Icon::named(&d.icon))),
        };
        let color = |i: usize| { let e = &m.ends[i]; if e.steps { return colors().faint } e.lines.iter().filter(|l| shown(l)).find_map(|l| look.joined.get(*l)).map(|j| signal(&j.kind)).or_else(|| e.kinds.iter().map(|k| signal(k)).find(|s| takes(*s))).unwrap_or(Class::OTHER).color() };
        map.cards.push(Card {
            id, title, sub, also, icon, slim, through: first.place != Place::Room, more: mine.len() - show.len(), open: all && mine.iter().any(|&i| !lined[i]),
            dots: show.into_iter().map(|i| dot(&m.ends[i], m, lined[i], color(i))).collect(), ..Default::default()
        });
    }
    beside(look, m, wish, &mut map);
    let there: HashSet<i64> = map.cards.iter().flat_map(|c| c.dots.iter().map(|d| d.key)).collect();
    for (l, (a, b)) in m.line.iter().enumerate().filter(|(l, _)| shown(l)) {
        let (s, from, to) = (signal(&look.joined[l].kind), m.ends[*a].key(), m.ends[*b].key());
        if there.contains(&from) && there.contains(&to) { map.wires.push(Wire { from, to, color: s.color(), group: s.group(), ..Default::default() }) }
    }
    map
}
