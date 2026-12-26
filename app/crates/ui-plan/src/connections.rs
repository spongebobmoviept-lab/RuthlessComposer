//! The tab Connections of a plan: one bar, and under it the list or the map of the same lines.
//!
//! The list (`list.rs`) is the way of Composer: choose a device, pick one of its connections, and drag what fits onto
//! it. The map (`lines.rs`) is the same plan as boxes and lines. Each says what a hand did as a [`Hand`], and here that
//! becomes one change of the plan (`wires.rs`): whichever way it is done, it is the very same change.
use crate::{Act, Tab};
use crate::data::Look;
use crate::lines::Lines;
use crate::list::List;
use crate::ports::{Ports, SMALL};
use crate::wires::{Class, Hand, Model, View, Want, way_out};
use area::{Settings, Value};
use egui::{Key, Ui};
use kit::graph::Spot;
use kit::{Icon, colors, controls, states};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

/// Where the view that was open last is kept.
const VIEW: &str = "plan.wires.view";
/// The views by their names. The first two have the same words, in the same order, as on the page Connections; the third only a plan has.
pub const VIEWS: [(View, &str); 3] = [(View::List, "Control/AV"), (View::Map, "Map"), (View::Ports, "Ports and Outlets")];

/// What a view answers for one frame.
#[derive(Default)]
pub struct Did {
    pub hand: Option<Hand>,
    pub act: Option<Act>,
    /// Show this box, and this end of it, in the other view.
    pub other: Option<(i64, Option<i64>)>,
    /// Which view that is. None: the list for the map, and the map for the list.
    pub over: Option<View>,
}

#[derive(Default)]
pub struct Connections {
    /// None: not asked of the settings yet.
    view: Option<View>,
    list: List,
    lines: Lines,
    ports: Ports,
    /// Show this port or outlet: the device, and its name.
    socket: Option<(String, String)>,
    /// What was picked at the ports when the list was told about it last.
    port: Option<(i64, Option<i64>)>,
    model: Option<(Arc<Look>, Rc<Model>)>,
    /// The words of the search: the same in both views.
    find: String,
    /// Put the cursor into the search.
    seek: bool,
    /// Show the connections of this device in the list.
    wanted: Option<String>,
    /// What was picked on the map when the list was told about it last.
    seen: Option<Spot>,
    /// The box the list sent the map to: going there is no pick of its own.
    sent: Option<i64>,
    /// What a hand did while the plan was still being read again: done as soon as it is here.
    later: Option<(Hand, View, Option<Class>, f64)>,
    /// A connection that was refused: why, and the way out. It stays until the next click, drag or Esc.
    no: Option<(String, crate::wires::Way)>,
}

impl Connections {
    /// Another plan. The view stays the one that was chosen.
    pub fn forget(&mut self) { *self = Connections { view: self.view, ..Default::default() } }
    /// The cursor goes into the search of this tab.
    pub fn seek(&mut self) { self.seek = true }
    /// The list, with this device chosen.
    pub fn of(&mut self, full: &str) { self.find.clear(); self.wanted = Some(full.into()) }

    /// The view of the ports, with this one picked.
    pub fn port(&mut self, full: &str, name: &str) { self.find.clear(); self.socket = Some((full.into(), name.into())) }

    /// What was just done, said under the ports and not in a message over them. False: another view is open.
    pub fn tell(&mut self, text: &str, now: f64) -> bool { let here = self.view == Some(View::Ports); if here { self.ports.tell(text, now) } here }
    /// Which view is open.
    pub fn view(&self) -> View { self.view.unwrap_or_default() }
    /// What is really in the house, for the numbers of ports and outlets.
    pub fn real(&mut self, counts: std::collections::HashMap<(String, &'static str), usize>) { self.ports.counts = counts }
    /// Do this as if a hand had done it at the ports.
    pub fn take(&mut self, h: Hand, now: f64) { self.later = Some((h, View::Ports, None, now)) }
    pub fn waits(&self) -> bool { self.later.is_some() }
    /// It is no longer the last step.
    pub fn hush(&mut self) { self.ports.hush() }
    /// "Undo" was clicked there.
    pub fn back(&mut self) -> bool { self.ports.back() }

    /// `stale`: a change is on its way, and what is shown is the plan before it.
    pub fn show(&mut self, ui: &mut Ui, look: &Arc<Look>, stale: bool, settings: &mut Settings) -> Option<Want> {
        if !self.model.as_ref().is_some_and(|m| Arc::ptr_eq(&m.0, look)) { self.model = Some((look.clone(), Rc::new(Model::new(look)))) }
        let model = self.model.as_ref()?.1.clone();
        // Ports and outlets are there as soon as there is a device; everything else comes with the drivers.
        let bare = model.count.iter().all(|(c, n)| c.plugged() && *n == 0);
        let some = look.devices().next().is_some();
        if model.count.is_empty() && !some {
            if look.problems.iter().any(|p| p.choose) { return states::offer(ui, Icon::AreaConnections, "The connections come with the drivers", "What fits together is written in the drivers. Get the missing ones under To do.", &[(Icon::Warning, "To do")]).map(|_| Want::Act(Act::Go(Tab::Points))) }
            else { states::empty(ui, Icon::AreaConnections, "Nothing to connect yet", "Players, TVs, lights, keypads and rooms show up here once the plan has them. Then drag from one to another to connect them.") }
            return None;
        }
        let was = *self.view.get_or_insert_with(|| match settings.get(VIEW).and_then(Value::as_str) { Some("list") => View::List, Some("ports") => View::Ports, Some(_) => View::Map, None => if bare && !look.ports.gear.is_empty() { View::Ports } else { View::Map } });
        let (mut view, mut enter) = (was, false);
        let socket = self.socket.take();
        if let Some((full, name)) = &socket { self.ports.choose_named(look, &model, full, name); view = View::Ports }
        let mut add = None;
        let small = ui.available_width() < SMALL;
        if let Some(e) = self.wanted.take().and_then(|w| model.ends.iter().find(|e| e.place == crate::wires::Place::Device && e.at == w)) { self.list.choose(e.card(), None); view = View::List }
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut view, &VIEWS);
            match view { View::Map => self.lines.bar(ui, &model), View::Ports => self.ports.bar(ui, &model), View::List => {} }
            // "Add" stands at the right end. In a small window it is above what is not plugged in yet, and the search has the room.
            let adds = view == View::Ports && (!small || look.ports.gear.is_empty());
            let wide = if adds { (ui.available_width() - 82.0).max(60.0) } else { 0.0 };
            let r = controls::search(ui, &mut self.find, "Find a device or room", wide);
            if adds { add = self.ports.adds(ui, look) }
            if std::mem::take(&mut self.seek) { r.request_focus() }
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        if view != was { self.turn(view, look, &model, settings) }
        if let Some((full, name)) = &socket { self.ports.choose_named(look, &model, full, name) }
        if let Some(a) = add { return Some(Want::Act(a)) }
        // What the plan has and this tab cannot show, or not all of it: never without a word.
        let mut points = false;
        if let Some(text) = lacks(look) { controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            points = controls::button(ui, Icon::Right, "To do").clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| { Icon::Warning.show_with(ui, kit::sizes().icon, colors().warn); ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text) });
        }); }) }
        if points { return Some(Want::Act(Act::Go(Tab::Points))) }
        let whole = ui.available_rect_before_wrap();
        // Without a driver there is nothing to connect but ports.
        if view != View::Ports && model.count.is_empty() || view == View::Map && bare && self.lines.wish().is_none() {
            let waits = look.problems.iter().any(|p| p.choose);
            let text = if waits { "What fits together is written in the drivers. Get the missing ones under To do." } else { "Players, TVs, lights, keypads and rooms show up here once the plan has their drivers. What goes into which network port or outlet is under Ports and Outlets." };
            let mut ways = vec![];
            if waits { ways.push((Icon::Warning, "To do")) }
            if !look.ports.gear.is_empty() { ways.push((Icon::Ethernet, "Show the ports")) }
            return match states::offer(ui, Icon::AreaConnections, if waits { "The connections come with the drivers" } else { "Nothing to connect yet" }, text, &ways) {
                Some(0) if waits => Some(Want::Act(Act::Go(Tab::Points))),
                Some(_) => { self.turn(View::Ports, look, &model, settings); ui.ctx().request_repaint(); None }
                None => None,
            };
        }
        let mut did = match view { View::Ports => self.ports.show(ui, look, &model, &self.find, enter), View::List => self.list.show(ui, look, &model, &self.find, enter), View::Map => self.lines.show(ui, look, &model, &self.find, enter) };
        if view == View::Map { self.follow(&model) }
        if view == View::Ports { let now = self.ports.place(&model); if now != self.port { self.port = now; if let Some((card, end)) = now { self.list.choose(card, end); self.list.chosen = true } } }
        if let Some(h) = self.refused(ui, whole, view) { did.hand = Some(h) }
        // "Show it in the list", "Show on the map": the other view, and there the same thing.
        if let Some((card, end)) = did.other {
            // The search must not hide where it goes.
            self.find.clear();
            match did.over.unwrap_or(if view == View::Map { View::List } else { View::Map }) {
                View::List => { self.list.choose(card, end); self.turn(View::List, look, &model, settings) }
                View::Ports => { self.turn(View::Ports, look, &model, settings); self.ports.choose(look, &model, card, end) }
                View::Map => { self.list.choose(card, end); self.turn(View::Map, look, &model, settings); self.lines.go(card, true); self.sent = Some(card) }
            }
            ui.ctx().request_repaint();
        }
        // What a hand did is done on the plan as it is now, not on one that is still being read again.
        let now = ui.input(|i| i.time);
        if let Some(h) = did.hand.take() { self.later = Some((h, view, if view == View::Map { self.lines.wish() } else { None }, now)) }
        if self.later.as_ref().is_some_and(|l| now - l.3 > 4.0) { self.later = None }
        if stale { if self.later.is_some() { ui.ctx().request_repaint() } return did.act.map(Want::Act) }
        let Some((h, view, only, _)) = self.later.take() else { return did.act.map(Want::Act) };
        match model.step(look, h.clone(), only, view) {
            Some(Ok(mut s)) => {
                if view == View::Ports { s.said = [std::mem::take(&mut s.told), std::mem::take(&mut s.said)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ") }
                // The list opens where something was just done on the map.
                if let (View::Map, Some((card, end))) = (view, s.at) { self.list.choose(card, Some(end)) }
                if view == View::Ports { self.ports.done(look, &model, s.at) }
                Some(s.into())
            }
            Some(Err(why)) => {
                let way = match h {
                    Hand::Join(a, b) => model.end(a).zip(model.end(b)).map(|(a, b)| way_out(&model.ends, a, Some(b), b.card())),
                    Hand::Onto(a, card) => model.end(a).map(|a| way_out(&model.ends, a, None, card)),
                    _ => None,
                };
                let why = if way.is_some() || matches!(h, Hand::Plug(..) | Hand::PlugOnto(..)) { format!("Not connected. {why}") } else { why };
                self.ports.refused();
                self.no = Some((format!("{}.", why.trim_end_matches('.')), way.unwrap_or_default()));
                ui.ctx().request_repaint();
                did.act.map(Want::Act)
            }
            None => did.act.map(Want::Act),
        }
    }

    /// The band that says why something was not connected, right above the bottom line. Answers what its button does.
    fn refused(&mut self, ui: &mut Ui, whole: egui::Rect, view: View) -> Option<Hand> {
        let (why, way) = self.no.clone()?;
        let c = colors();
        let text = if way.text.is_empty() { why } else { format!("{why} {}", way.text) };
        let button = if way.hand.is_some() { 190.0 } else { 0.0 };
        let g = ui.painter().layout(text.clone(), kit::theme::body(), c.text, (whole.width() - 60.0 - button).max(160.0));
        let bottom = whole.bottom() - if view == View::Map { kit::sizes().bar } else { 0.0 };
        let band = egui::Rect::from_min_max(egui::pos2(whole.left(), bottom - g.size().y.max(26.0) - 14.0), egui::pos2(whole.right(), bottom));
        let mut hand = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(band).id_salt("refused").sense(egui::Sense::click()), |ui| {
            let p = ui.painter();
            p.rect_filled(band, 0.0, c.raised);
            p.hline(band.x_range(), band.top(), egui::Stroke::new(1.0, c.warn));
            Icon::Warning.paint(p, egui::pos2(band.left() + 22.0, band.center().y), kit::sizes().icon, c.warn);
            let at = egui::Rect::from_min_size(egui::pos2(band.left() + 42.0, band.center().y - g.size().y / 2.0), g.size());
            ui.interact(at, ui.scope_id().with("why"), egui::Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
            ui.painter().galley(at.min, g, c.text);
            if let Some((name, h)) = &way.hand {
                let r = egui::Rect::from_min_max(egui::pos2(band.right() - button - 4.0, band.top()), egui::pos2(band.right() - 10.0, band.bottom()));
                ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| if controls::button(ui, Icon::Bind, name).clicked() { hand = Some(h.clone()) });
            }
        });
        // The next thing a hand does puts it away; a click on the band itself does not.
        let gone = ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.any_pressed() && !i.pointer.interact_pos().is_some_and(|p| band.contains(p)));
        if hand.is_some() || gone { self.no = None; ui.ctx().request_repaint() }
        hand
    }

    /// The other view is shown from now on. The map goes to the device that is chosen in the list.
    fn turn(&mut self, to: View, look: &Look, model: &Model, settings: &mut Settings) {
        self.view = Some(to);
        settings.set(VIEW, match to { View::List => "list", View::Map => "map", View::Ports => "ports" });
        // What was picked in the list or on the map, at the port it goes to.
        if to == View::Ports { if let Some(card) = self.list.card() { self.ports.choose(look, model, card, self.list.point()) } }
        if to != View::Map { return }
        // Only when something was chosen in the list: else the map stays as somebody left it.
        let Some(card) = self.list.card().filter(|_| self.list.chosen) else { return };
        // Not when the map is there already: what is picked on it stays picked.
        if place(self.lines.picked(), model).is_some_and(|p| p.0 == card) { return }
        self.lines.go(card, false);
        self.sent = Some(card);
    }
    /// What is picked on the map is what the list shows when somebody switches.
    fn follow(&mut self, model: &Model) {
        let now = self.lines.picked();
        if now == self.seen { return }
        self.seen = now;
        if now.is_some() && now == self.sent.take().map(Spot::Card) { return }
        if let Some((card, end)) = place(now, model) { self.list.choose(card, end) }
    }
}

/// What this tab cannot show of the plan, in a sentence. None: it shows all of it.
pub fn lacks(look: &Look) -> Option<String> {
    let gone: Vec<&str> = look.devices().filter(|d| d.gone).map(|d| d.name.as_str()).collect();
    let shown = look.joined.iter().filter_map(|j| j.cable).collect::<HashSet<_>>().len();
    let mut v = vec![];
    match gone.as_slice() {
        [] => if look.problems.iter().any(|p| !p.parts.is_empty()) { v.push("Control4's own driver files are missing. More fits once they are here.".to_string()) },
        [one] => v.push(format!("The driver of {one} is missing. Its connections stay, and more fits once the driver is here.")),
        all => v.push(format!("The drivers of {} devices are missing. Their connections stay, and more fits once the drivers are here.", all.len())),
    }
    match look.count("cables").saturating_sub(shown) { 0 => {} 1 => v.push("1 connection of the plan is not shown: something is wrong with it.".into()), n => v.push(format!("{n} connections of the plan are not shown: something is wrong with them.")) }
    (!v.is_empty()).then(|| v.join(" "))
}

/// A place on the map as the list has it: the box, and the end. Of a line that is the end where it stops, which holds this line alone.
fn place(s: Option<Spot>, model: &Model) -> Option<(i64, Option<i64>)> {
    match s? { Spot::Card(id) => Some((id, None)), Spot::Dot(k) | Spot::Wire(_, k) => model.end(k).map(|e| (e.card(), Some(k))), Spot::Ground => None }
}
