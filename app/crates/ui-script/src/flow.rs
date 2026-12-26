//! The script as boxes and lines: at the left what starts it, lines to everything it does, from
//! top to bottom in the order it runs. An If has a Yes and a No, a While a Repeat, and a cut line
//! is a line that is switched off. It is the same script as the list, and every hand here ends in
//! the same changes.
use crate::data::{Doc, Project, Step};
use crate::Page;
use area::{Action, Area, Command, Cx, ScriptPos, StepKind, json};
use egui::{Color32, CornerRadius, Frame, Key, Margin, Rect, Stroke, Ui, UiBuilder, vec2};
use kit::graph::{Card, Dot, Event, Graph, Map, Spot, Wire};
use kit::{Icon, colors, controls, drag, menu, toast};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

/// The box of the event, and the one that is typed into.
const EVENT: i64 = 0;
const NEW: i64 = -1;
/// The dots of a box: where a line comes in, what comes next or when it is true, when it is not.
const IN: i64 = 0;
const YES: i64 = 1;
const NO: i64 = 2;
/// How wide the field for typing is.
const FIELD: f32 = 316.0;
fn key(step: i64, dot: i64) -> i64 { step * 4 + dot }
fn of(key: i64) -> (i64, i64) { (key.div_euclid(4), key.rem_euclid(4)) }

#[derive(Default)]
pub struct Flow {
    pub graph: Graph,
    map: Rc<Map>,
    /// What the map was made from.
    pub made: u64,
    /// Lines whose contents are put away.
    shut: HashSet<i64>,
    /// The box for typing is there, and where when it is not simply after the selected line.
    pub open: bool, pub at: Option<ScriptPos>,
    /// It is new or went somewhere else: the map has to show it.
    pub fresh: bool,
    /// Where the field is on the screen.
    field: Option<Rect>,
    /// The selected line, as both sides know it.
    line: Option<i64>,
    pub pics: (Option<Arc<Project>>, HashMap<i64, Icon>),
}
impl Flow {
    pub fn close(&mut self) { (self.open, self.at) = (false, None) }
    /// The line a cut or whole line of the map leads to, when one is selected.
    fn wire(&self) -> Option<i64> { if let Some(Spot::Wire(_, to)) = self.graph.selected { Some(of(to).0).filter(|s| *s > 0) } else { None } }
    fn up(&self, card: i64) -> Option<i64> { self.map.wires.iter().find(|w| w.to == key(card, IN)).map(|w| of(w.from).0) }
    /// The box hangs somewhere on the other one, or is it.
    fn on(&self, card: i64, other: i64) -> bool { let mut c = Some(card); while let Some(x) = c { if x == other { return true } c = self.up(x) } false }
    /// The dots a line from this one can go to.
    fn fits(&self, from: i64) -> HashMap<i64, Vec<Dot>> {
        let (me, dot) = of(from);
        self.map.cards.iter().filter(|c| c.id != NEW).filter_map(|c| {
            let ok = if dot == IN { !self.on(c.id, me) } else { !self.on(me, c.id) && !self.map.wires.iter().any(|w| w.from == from && w.to == key(c.id, IN) && !w.off) };
            let dots: Vec<Dot> = c.dots.iter().filter(|d| ok && d.out == (dot == IN)).cloned().collect();
            (!dots.is_empty()).then_some((c.id, dots))
        }).collect()
    }
    /// The place after `n` boxes on a dot. `without`: a box that is about to leave.
    fn place(&self, doc: &Doc, dot: i64, n: usize, without: Option<i64>) -> ScriptPos {
        let (s, side) = of(dot);
        let parent = if s == EVENT { 0 } else if side == NO { doc.els(s).map_or(-s, |e| e.id) } else { s };
        let before = self.map.wires.iter().filter(|w| w.from == dot).map(|w| of(w.to).0).filter(|k| Some(*k) != without).skip(n).find(|k| *k > 0).unwrap_or(0);
        ScriptPos { parent, before }
    }
}

/// Makes the map of a script.
struct Draw<'a> { doc: &'a Doc, pics: &'a HashMap<i64, Icon>, shut: &'a HashSet<i64>, new: Option<ScriptPos>, map: Map }
impl Draw<'_> {
    fn hole(&mut self, from: i64, color: Color32) {
        self.map.cards.push(Card { id: NEW, title: "New line".into(), hole: true, dots: vec![Dot { key: key(NEW, IN), color, on: true, ..Default::default() }], ..Default::default() });
        self.map.wires.push(Wire { from, to: key(NEW, IN), color, ..Default::default() });
    }
    /// `cut`: the Else they are in is switched off. `dead`: something before them is.
    fn lines(&mut self, steps: &[Step], from: i64, parent: i64, color: Color32, cut: bool, dead: bool) {
        let c = colors();
        // Boxes on one line run one after the other, not at once: they say which comes when.
        let runs = |s: &Step| !matches!(s.kind, 4 | 5);
        let (many, mut nth) = (steps.iter().filter(|s| runs(s)).count() > 1, 0);
        for (i, s) in steps.iter().enumerate() {
            if s.kind == 4 && i > 0 { continue } // drawn with its If
            if self.new == Some(ScriptPos { parent, before: s.id }) { self.hole(from, color) }
            let els = steps.get(i + 1).filter(|e| s.kind == 2 && e.kind == 4);
            let inside = count(&s.steps) + els.map_or(0, |e| count(&e.steps));
            let shut = inside > 0 && self.shut.contains(&s.id);
            let off = dead || cut || !s.enabled;
            let ink = if dead { c.faint } else { color };
            let out = |dot, name: &str, tip: &str, color, on| Dot { key: key(s.id, dot), name: name.into(), tip: tip.into(), out: true, color, on };
            let mut dots = vec![Dot { key: key(s.id, IN), color: ink, on: true, ..Default::default() }];
            let live = |k: Color32| if off { c.faint } else { k };
            match s.kind {
                2 => {
                    dots.push(out(YES, "Yes", "What happens when it is true. Pull a line from here, or click", live(c.green), !s.steps.is_empty()));
                    dots.push(out(NO, "No", "What happens when it is not true (Else). Pull a line from here, or click", live(c.orange), els.is_some_and(|e| !e.steps.is_empty())));
                }
                3 => dots.push(out(YES, "Repeat", "What it does over and over, as long as it is true. Pull a line from here, or click", live(c.sky), !s.steps.is_empty())),
                _ => {}
            }
            let (mut title, mut text, sub) = says(s);
            if runs(s) { nth += 1; if many { title = format!("{nth}. {title}") } }
            let row = self.doc.spots.get(&s.id).and_then(|p| self.doc.rows.get(p.row));
            let warn = row.is_some_and(|r| r.bad || r.icon == Icon::Warning);
            if let Some(r) = row.filter(|_| warn) { text.push(r.detail.clone()) }
            let own = s.icon();
            let icon = if warn { Icon::Warning } else if own == Icon::Command { self.pics.get(&s.device).copied().unwrap_or(own) } else { own };
            self.map.cards.push(Card { id: s.id, title, sub, text, icon, dots, more: if shut { inside } else { 0 }, open: inside > 0 && !shut, through: true, off, quiet: s.kind == 5, ..Default::default() });
            self.map.wires.push(Wire { from, to: key(s.id, IN), color: ink, off: !dead && (cut || !s.enabled), group: 0 });
            if shut { continue }
            if s.is_test() { self.lines(&s.steps, key(s.id, YES), s.id, if s.kind == 3 { c.sky } else { c.green }, false, off) }
            if let Some(e) = els { self.lines(&e.steps, key(s.id, NO), e.id, c.orange, !e.enabled && !off, off) }
            else if self.new.is_some_and(|n| n.parent == -s.id) { self.hole(key(s.id, NO), c.orange) }
        }
        if self.new == Some(ScriptPos { parent, before: 0 }) { self.hole(from, color) }
    }
}
fn count(l: &[Step]) -> usize { l.iter().map(|s| usize::from(s.kind != 4) + count(&s.steps)).sum() }
/// The sentence of a line for its box, more conditions, and the room of what it is about.
fn says(s: &Step) -> (String, Vec<String>, String) {
    if s.joined() {
        let mut rows = vec![];
        leaves(s.test.as_ref().unwrap(), "", &mut rows);
        let first = if rows.is_empty() { String::new() } else { rows.remove(0) };
        return (format!("{} {first}", if s.kind == 3 { "While" } else { "If" }), rows, String::new());
    }
    match s.device_name.split_once("->") {
        Some((room, name)) if s.text.contains(&s.device_name) => (short(&s.text.replacen(&s.device_name, name, 1)), vec![], room.into()),
        _ => (short(&s.text), vec![], String::new()),
    }
}
/// A sentence for a small box: "Set Cans 2->LEVEL to the value of Variables->Night %" is "Cans 2 › LEVEL = Night %".
fn short(text: &str) -> String {
    let t = text.replace("Variables->", "");
    let t = t.strip_prefix("Set ").and_then(|r| r.split_once(" to the value of ")).map_or(t.clone(), |(a, b)| format!("{a} = {b}"));
    t.replace("->", " \u{203a} ")
}
/// Joined conditions, one a row: "Away is on", "and the door is locked". What belongs closer together stands in brackets.
fn leaves(v: &area::Value, lead: &str, out: &mut Vec<String>) {
    let Some((list, word)) = [("all", "and"), ("any", "or")].iter().find_map(|(k, w)| Some((v[*k].as_array()?, *w))) else {
        return out.push(format!("{lead}{}", short(v["text"].as_str().unwrap_or(""))));
    };
    for (i, x) in list.iter().enumerate() {
        let lead = if i == 0 { lead.to_string() } else { format!("{word} ") };
        let group = x["all"].is_array() || x["any"].is_array();
        let at = out.len();
        leaves(x, &if group { format!("{lead}(") } else { lead }, out);
        if group && out.len() > at && let Some(l) = out.last_mut() { l.push(')') }
    }
}

impl Page {
    /// The map of the script as it is now, made again only when something changed.
    fn draw(&mut self, cx: &Cx) {
        self.pictures(cx);
        let new = (self.flow.open && self.join.is_none()).then(|| self.place());
        let (Some(doc), c) = (&self.doc, colors()) else { return };
        let mut h = DefaultHasher::new();
        let mut shut: Vec<i64> = self.flow.shut.iter().copied().collect();
        shut.sort_unstable();
        (self.edition, shut, new.map(|p| (p.parent, p.before)), c.accent, c.green, c.faint).hash(&mut h);
        let now = h.finish().max(1);
        if self.flow.made == now { return }
        self.flow.made = now;
        let mut d = Draw { doc, pics: &self.flow.pics.1, shut: &self.flow.shut, new, map: Map { tree: true, ..Default::default() } };
        let (what, room) = doc.script.device_name.split_once("->").map_or((doc.script.device_name.clone(), String::new()), |(r, n)| (n.to_string(), r.to_string()));
        d.map.cards.push(Card {
            id: EVENT, title: doc.script.title.replacen(&doc.script.device_name, &what, 1).replace("Variables->", ""), sub: room, icon: Icon::Event, through: true,
            dots: vec![Dot { key: key(EVENT, YES), tip: "Everything that happens then. Pull a line from here, or click".into(), out: true, color: c.accent, on: true, ..Default::default() }], ..Default::default()
        });
        d.lines(&doc.script.steps, key(EVENT, YES), 0, c.accent, false, false);
        self.flow.map = Rc::new(d.map);
    }

    pub fn boxes(&mut self, ui: &mut Ui, cx: &mut Cx, run: &mut Option<&'static str>) {
        let me = ui.scope_id().with("map");
        let area = ui.available_rect_before_wrap();
        if self.refocus && !ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click()) { self.refocus = false; ui.memory_mut(|m| m.request_focus(me)) }
        let focused = ui.memory(|m| m.has_focus(me));
        self.has = focused;
        let calm = !egui::Popup::is_any_open(ui.ctx()) && self.ask.is_none() && self.cond.is_none();
        if focused && calm { self.keys(ui, cx, run); self.walk(ui, run) }
        // A command, a letter or an armed And / Or asks for the field.
        if self.typed.focus && !self.flow.open { self.flow.open = true; self.flow.fresh = true }
        if self.join.is_some() { self.flow.open = true }
        // The other side may have selected something: a new line, a line to look at.
        let line = self.line();
        if line != self.flow.line {
            self.flow.line = line;
            if let (Some(l), Some(d)) = (line, &self.doc) {
                let mut p = d.parent(l);
                while p != 0 { let i = if d.step(p).is_some_and(|s| s.kind == 4) { d.before(p).map_or(p, |b| b.id) } else { p }; self.flow.shut.remove(&i); p = d.parent(p) }
                // An Else has no box of its own.
                self.flow.graph.selected = Some(Spot::Card(if d.step(l).is_some_and(|s| s.kind == 4) { d.before(l).map_or(l, |b| b.id) } else { l }));
            } else { self.flow.graph.selected = None }
        }
        self.draw(cx);
        let go = std::mem::take(&mut self.flow.fresh);
        if line.is_some() && ui.data(|d| d.get_temp::<Option<i64>>(me)) != Some(line) { ui.data_mut(|d| d.insert_temp(me, line)); self.flow.fresh = true }

        // An action from the pane at the right.
        let over = drag::over(ui, area, |h| if h.kind == "action" { Ok(()) } else { Err("Pick what it should do at the right, and drag that here".into()) });
        let drop = over.as_ref().filter(|o| o.dropped).and_then(|o| Some((o.held.data::<Action>()?.clone(), self.flow.graph.target())));
        if over.as_ref().is_some_and(|o| o.ok && !o.dropped) { self.flow.graph.offer = ui.input(|i| i.pointer.latest_pos()) }

        let picture = { let mut h = DefaultHasher::new(); self.at().hash(&mut h); h.finish() };
        let (map, cmds) = (self.flow.map.clone(), self.commands(cx));
        let cut = |to: i64| map.wires.iter().any(|w| w.to == to && w.off);
        let mut wish = None;
        let events = self.flow.graph.show(ui, &map, picture, |ui, spot| match spot {
            Spot::Wire(_, to) => {
                let off = cut(to);
                if menu::item(ui, Icon::Hidden, if off { "Enable Item" } else { "Disable Item" }, "Del").clicked() { wish = Some("script.enable") }
                if menu::item(ui, Icon::Add, "Put a new line in here", "").clicked() { wish = Some("new") }
            }
            Spot::Card(EVENT) | Spot::Ground => { if menu::item(ui, Icon::Target, "Zoom to Fit", "").clicked() { wish = Some("fit") } menu::separator(ui); line_menu(ui, &cmds, run) }
            _ => line_menu(ui, &cmds, run),
        });
        // egui takes the keyboard away when the button goes down and again when it was a click.
        let on = |r: Rect| ui.rect_contains_pointer(r);
        if ui.input(|i| i.pointer.any_pressed() || i.pointer.any_click()) && on(area) && !self.flow.field.is_some_and(on) { ui.memory_mut(|m| m.request_focus(me)) }
        if focused { ui.memory_mut(|m| m.set_focus_lock_filter(me, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, ..Default::default() })) }
        for e in events { self.hand(e, cx, run) }
        match wish { Some("fit") => self.flow.graph.fit(area.size()), Some("new") => if let Some(l) = self.flow.wire() { self.type_before(l) }, Some(id) => *run = Some(id), None => {} }
        if let Some((a, target)) = drop {
            // And, Or and Else belong to an If: the one it was let go on, or on whose line.
            if matches!(a.kind, StepKind::And | StepKind::Or | StepKind::Else) && let Some(s) = match self.flow.graph.about() { Some(Spot::Card(c)) if c > 0 => Some(c), _ => target.map(|t| of(t.0).0).filter(|s| *s > 0) } { self.tree.select(s) }
            else if let (Some((dot, n)), Some(d)) = (target, &self.doc) { cx.shared.position = self.flow.place(d, dot, n, None) }
            self.insert(&a, cx);
        }
        // A cut line is not a deleted one.
        if *run == Some("script.delete") && let Some(l) = self.flow.wire() {
            *run = if self.doc.as_ref().and_then(|d| d.step(l)).is_some_and(|s| s.enabled) { Some("script.enable") } else { toast::info(cx.ctx, "It is cut already. Pull the line again to connect it"); None };
        }
        // The map has it since this frame.
        if go {
            if self.flow.open && self.join.is_none() { self.flow.graph.reveal(NEW, vec2(FIELD - self.flow.graph.spot_of(NEW).map_or(0.0, |r| r.width()), 230.0)) } else if let Some(l) = self.line() { self.flow.graph.reveal(l, vec2(0.0, 0.0)) }
        }
        self.typing_box(ui, area, cx);
        self.corner(ui, area);
    }
    /// The arrow keys, Enter and Escape.
    fn walk(&mut self, ui: &Ui, run: &mut Option<&'static str>) {
        let press = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let at = self.line().unwrap_or(EVENT);
        for k in [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight] {
            if press(k) && let Some(to) = self.flow.graph.next_to(at, k) { self.pick(Some(Spot::Card(to))); self.flow.graph.selected = Some(Spot::Card(to)); self.flow.fresh = true }
        }
        if press(Key::Enter) { self.flow.open = true; self.flow.at = None; self.flow.fresh = true; self.typed.focus = true }
        if press(Key::F2) && self.line().and_then(|l| self.doc.as_ref()?.step(l)).is_some_and(|s| s.is_test()) { *run = Some("script.condition") }
        if press(Key::Escape) && self.flow.graph.pulling().is_none() { self.flow.close() }
    }
    /// Something else is selected on the map.
    fn pick(&mut self, s: Option<Spot>) {
        let id = match s { Some(Spot::Card(c)) => c, Some(Spot::Dot(k) | Spot::Wire(_, k)) => of(k).0, _ => EVENT };
        if id > 0 { self.tree.select(id) } else { self.tree.selected.clear(); self.tree.cursor = None }
        (self.flow.line, self.after) = (self.line(), false);
        if self.join.is_none() { self.flow.close() }
    }
    fn type_at(&mut self, p: ScriptPos) { (self.flow.open, self.flow.at, self.flow.fresh, self.typed.focus, self.join) = (true, Some(p), true, true, None) }
    fn type_before(&mut self, line: i64) { if let Some(d) = &self.doc { let p = ScriptPos { parent: d.parent(line), before: line }; self.type_at(p) } }
    /// What the hands did.
    fn hand(&mut self, e: Event, cx: &mut Cx, run: &mut Option<&'static str>) {
        let Some(d) = &self.doc else { return };
        match e {
            Event::Pull(from) => { let f = self.flow.fits(from); self.flow.close(); self.flow.graph.fits(f) }
            Event::Join(a, b) => {
                let (out, into) = if of(a).1 == IN { (b, a) } else { (a, b) };
                let id = of(into).0;
                let off = d.step(id).is_some_and(|s| !s.enabled);
                if self.flow.map.wires.iter().any(|w| (w.from, w.to) == (out, into)) { if !off { return } } else {
                    let p = self.flow.place(d, out, usize::MAX, Some(id));
                    self.move_to(vec![id], p);
                }
                if off { self.change("enable_step", json!({ "steps": [id], "enabled": true })) }
            }
            Event::Onto(_, c) => if self.flow.map.cards.iter().any(|x| x.id == c && x.dots.iter().filter(|d| d.out).count() > 1) { toast::info(cx.ctx, "Let go on its Yes or its No") },
            Event::Hang(None, dot, n) => { let p = self.flow.place(d, dot, n, None); self.type_at(p) }
            Event::Hang(Some(id), dot, n) => {
                let p = self.flow.place(d, dot, n, Some(id));
                if drag::copying(cx.ctx) && let Some(at) = self.at() {
                    self.flow.graph.put_back();
                    self.change_follow("copy_steps", p.put(json!({ "from_device": at.0, "from_event": at.1, "steps": [id] })));
                } else { self.move_to(vec![id], p) }
            }
            Event::Unfold(id) => if !self.flow.shut.remove(&id) { self.flow.shut.insert(id); },
            Event::Open(Spot::Card(id)) if d.step(id).is_some_and(|s| s.is_test()) => *run = Some("script.condition"),
            Event::Open(Spot::Wire(_, to)) if of(to).0 > 0 => self.type_before(of(to).0),
            Event::Picked => self.pick(self.flow.graph.selected),
            Event::Open(_) | Event::Loose(_) => {}
        }
    }
    /// The field, in the box where its line will be.
    fn typing_box(&mut self, ui: &mut Ui, area: Rect, cx: &mut Cx) {
        self.flow.field = None;
        if !self.flow.open { return }
        let c = colors();
        let joins = self.join.and_then(|_| self.doc.as_ref()?.test_at(self.line()?)).map(|s| s.id);
        let Some(at) = (match joins { Some(id) => self.flow.graph.spot_of(id).map(|r| r.left_bottom() + vec2(0.0, 6.0)), None => self.flow.graph.spot_of(NEW).map(|r| r.min) }) else { return };
        let wide = FIELD.min(area.width() - 16.0);
        let r = Rect::from_min_size(egui::pos2(at.x.min(area.right() - wide - 8.0), at.y), vec2(wide, 400.0));
        let mut b = ui.new_child(UiBuilder::new().max_rect(r));
        b.set_clip_rect(area);
        let hint = match self.join { Some("and") => "And ... type a conditional", Some(_) => "Or ... type a conditional", None => "What happens: turn on kitchen lights, if night" };
        let mut line = None;
        let frame = Frame::new().fill(c.raised).stroke(Stroke::new(1.5, c.accent)).corner_radius(CornerRadius::same(7)).inner_margin(Margin::same(6)).show(&mut b, |ui| {
            ui.set_width(wide - 15.0);
            line = self.typed.show(ui, cx, "Type a line", hint, joins.is_some(), self.at(), self.busy());
        });
        if std::mem::take(&mut self.typed.leave) { self.flow.close(); self.join = None; self.typed.clear(); self.typed.focus = false; self.refocus = true }
        self.typed.go_back(cx);
        self.flow.field = Some(frame.response.rect);
        // A press on it is not one on the map behind it.
        ui.interact(frame.response.rect, ui.scope_id().with("box"), egui::Sense::hover());
        if let Some(l) = line {
            let p = self.place();
            let join = self.join.is_some();
            self.take(l, p, cx);
            if join { self.flow.close(); self.typed.focus = false }
        }
    }
    /// Closer, farther, everything; and what to do here, while there is not much to see.
    fn corner(&mut self, ui: &mut Ui, area: Rect) {
        let c = colors();
        let r = Rect::from_min_size(area.right_bottom() - vec2(98.0, 38.0), vec2(90.0, 30.0));
        ui.painter().rect(r, CornerRadius::same(7), c.raised, Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
        let mut b = ui.new_child(UiBuilder::new().max_rect(r.shrink(1.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        b.spacing_mut().item_spacing.x = 0.0;
        if controls::icon_button(&mut b, Icon::Add, "Zoom In").clicked() { self.flow.graph.zoom_by(1.25) }
        if controls::icon_button(&mut b, Icon::Remove, "Zoom Out").clicked() { self.flow.graph.zoom_by(1.0 / 1.25) }
        if controls::icon_button(&mut b, Icon::Target, "Zoom to Fit").clicked() { self.flow.graph.fit(area.size()) }
        if self.doc.as_ref().is_some_and(|d| d.rows.len() < 4) {
            let t = "Pull a line from a dot, or click the dot, to say what happens. Move a box and the others make room.";
            let mut b = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(area.left_bottom() + vec2(12.0, -34.0), egui::pos2(r.left() - 12.0, area.bottom() - 6.0))));
            controls::hint(&mut b, t);
        }
    }
}
/// The menu of the script, in groups: Composer's own first and in its order, then ours. The Edit menu has the same.
pub const MENU: [&[&str]; 8] = [
    &["script.up", "script.down"],
    &["script.event", "script.enable", "script.comment", "script.condition", "script.describe"],
    &["script.copy_all", "script.copy", "script.cut", "script.paste"],
    &["script.replace"],
    &["script.delete", "script.clear"],
    &["script.owner"],
    &["script.nest", "script.unnest", "script.run", "script.run_lines", "script.run_from", "script.type"],
    &["script.copy_text", "script.xml", "script.versions", "script.rules"],
];
/// One command in a menu.
fn entry(ui: &mut Ui, cmds: &[Command], id: &str, run: &mut Option<&'static str>) {
    let Some(c) = cmds.iter().find(|c| c.id == id) else { return };
    let why = c.off.as_deref().unwrap_or("");
    if id == "script.condition" && !why.is_empty() { return }
    // The keys the script handles itself while it has the keyboard.
    let with = |k: Key| ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k));
    let keys = match id { "script.copy" => with(Key::C), "script.cut" => with(Key::X), "script.paste" => with(Key::V), "script.up" => with(Key::U), "script.down" => with(Key::D), "script.enable" => with(Key::E), "script.replace" => with(Key::R), "script.delete" => "Del".into(), "script.nest" => "Tab".into(), "script.unnest" => "Shift+Tab".into(), _ => c.shortcut.map(|s| menu::keys(ui.ctx(), &s)).unwrap_or_default() };
    let mut r = if matches!(id, "script.delete" | "script.clear") && why.is_empty() { menu::danger(ui, c.icon, &c.title, &keys) } else { menu::item_with(ui, c.icon, &c.title, &keys, None, why) };
    if why.is_empty() && !c.about.is_empty() { r = r.on_hover_text(c.about) }
    if r.clicked() { *run = Some(c.id) }
}
/// The menu of a line, of the empty part, in the list and in the chart.
pub fn line_menu(ui: &mut Ui, cmds: &[Command], run: &mut Option<&'static str>) {
    for (i, g) in MENU.iter().enumerate() { if i > 0 { menu::separator(ui) } for id in *g { entry(ui, cmds, id, run) } }
}
