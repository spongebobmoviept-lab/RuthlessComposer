//! What is really in the house: the devices the scan of this computer and OvrC found, for the address of a device of the plan,
//! and which cable is really in which port and outlet, held against the plan. It only tells; what a person takes over goes
//! into the plan the same way as one that was plugged in by hand (`wires.rs`).
use crate::data::{Device, Look};
use crate::ports::cells;
use crate::wires::{self, Hand, NETWORK, POWER, hole};
use area::{Cx, Value, json};
use egui::Ui;
use kit::pickers::{Item, pick};
use kit::{Icon, controls, dialog};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Scan { devices: Vec<Row> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Row { ip: String, mac: String, name: String, given: String, maker: String, model: String, mark: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct House { signed_in: bool, found: Option<Home>, devices: Vec<Theirs>, seen: Vec<Theirs> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Home { location: String }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Theirs { id: String, name: String, brand: String, model: String, address: String, mac: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Cables { links: Vec<Cable> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Cable { device: String, name: String, on: String, on_name: String, cable: String, socket: Option<i64> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Holes { known: Option<bool>, /** The names from before the last change are kept. */ can_go_back: bool, ports: Vec<Hole>, outlets: Vec<Hole> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Hole { outlet: Option<i64>, /** `lan-6`: its key. */ port: Value, number: Option<i64>, name: Option<String>, wan: bool }

/// A device that answers in the house.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen { pub ip: String, pub mac: String, pub name: String, pub maker: String, pub model: String, pub from: &'static str }
impl Seen {
    /// How well it fits a device of the plan: the same model, the same maker, a word of its name.
    pub fn fits(&self, d: &Device) -> u8 {
        let has = |a: &str, b: &str| { let (a, b) = (a.trim().to_lowercase(), b.trim().to_lowercase()); a.len() > 1 && b.len() > 1 && (a.contains(&b) || b.contains(&a)) };
        if has(&self.model, &d.model) { 3 } else if has(&self.name, &d.name) || kit::say::same_name(&self.name, &d.said()) { 2 } else if has(&self.maker, &d.maker) { 1 } else { 0 }
    }
    fn detail(&self) -> String { [self.ip.as_str(), self.maker.as_str(), self.model.as_str(), self.mac.as_str(), self.from].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ") }
}
/// Everything that answers in the house, each once: what the scan found, and what only OvrC knows.
pub fn seen(cx: &Cx) -> Vec<Seen> {
    let mut out: Vec<Seen> = vec![];
    if cx.ops.has("net") && let Some(s) = cx.ops.read::<Scan>("net", "devices", json!({})).value {
        out.extend(s.devices.iter().filter(|d| !d.ip.is_empty() && !matches!(d.mark.as_str(), "gone" | "unchecked")).map(|d| Seen { ip: d.ip.clone(), mac: d.mac.clone(), name: [&d.given, &d.name, &d.model, &d.maker].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_else(|| "Device".into()), maker: d.maker.clone(), model: d.model.clone(), from: "on the network" }));
    }
    if let Some(h) = house(cx) {
        for t in h.devices.iter().chain(&h.seen).filter(|t| !t.address.is_empty()) {
            match out.iter_mut().find(|s| s.ip == t.address) { Some(s) => { if s.model.is_empty() { s.model = t.model.clone() } if s.maker.is_empty() { s.maker = t.brand.clone() } } None => out.push(Seen { ip: t.address.clone(), mac: t.mac.clone(), name: if t.name.is_empty() { "Device".into() } else { t.name.clone() }, maker: t.brand.clone(), model: t.model.clone(), from: "in OvrC" }) }
        }
    }
    out
}
fn house(cx: &Cx) -> Option<std::sync::Arc<House>> { if cx.ops.is_connected() && cx.ops.has("ovrc") { cx.ops.read::<House>("ovrc", "house", json!({})).value } else { None } }

/// Under the address of a device: what answers in the house and could be it. Answers the address that was taken.
pub fn addresses(ui: &mut Ui, d: &Device, all: &[Seen]) -> Option<String> {
    if all.is_empty() || d.plain { return None }
    let mut v: Vec<&Seen> = all.iter().collect();
    v.sort_by_key(|s| (std::cmp::Reverse(s.fits(d)), s.name.to_lowercase()));
    let mut out = None;
    for s in v.iter().filter(|s| s.fits(d) > 1 && s.ip != d.address).take(3) {
        if controls::named(controls::button(ui, Icon::Network, &format!("{}: {}", s.ip, s.name)), &format!("Use {}", s.ip)).on_hover_text(format!("It answers {}: {}", s.from, s.detail())).clicked() { out = Some(s.ip.clone()) }
    }
    let items: Vec<Item> = v.iter().enumerate().map(|(i, s)| Item::new(i as i64, &s.name, s.detail(), Icon::Network)).collect();
    let mut on = None;
    if pick(ui, "What answers in the house", &mut on, &items, "Choose what answers in the house", 0.0) { out = on.and_then(|i| v.get(i as usize)).map(|s| s.ip.clone()) }
    out
}

/// What the plan says about a port that has a cable in the house.
#[derive(Debug, Clone, PartialEq)]
pub enum State { Same, /** The port is free in the plan. */ Free, /** The plan has something else there. */ Other(String), /** The gear of the plan has no such port. */ None, /** The plan does not have the gear. */ NoGear, /** Nobody knows which device of the plan it is. */ NoDevice }
/// One cable of the house: what hangs on which port or outlet, and what the plan says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Line { pub id: String, pub name: String, pub on: String, pub power: bool, pub socket: i64, pub device: Option<String>, pub gear: Option<String>, pub cell: Option<i64>, pub state: State, /** Who says so. */ pub from: &'static str }
impl Line {
    fn place(&self) -> String { format!("{} {} of {}", if self.power { "Outlet" } else { "Port" }, self.socket, self.on) }
    /// Its port is free, and both ends are known: it can go into the plan without taking anything out.
    fn ready(&self) -> bool { self.state == State::Free && self.device.is_some() && self.cell.is_some() }
    fn hand(&self) -> Option<Hand> { Some(Hand::Plug(self.cell?, self.device.clone()?, if self.power { POWER } else { NETWORK }.into())) }
}

#[derive(Default)]
pub struct Real {
    pub lines: Vec<Line>,
    /// How many ports or outlets a piece of the plan really has.
    pub counts: HashMap<(String, &'static str), usize>,
    /// The map of OvrC cannot be read: nobody signed in.
    pub out: bool,
    /// The names of the plan for the gear itself.
    pub names: crate::names::Names,
    show: bool,
    /// Which device of the plan somebody said it is.
    chosen: BTreeMap<String, String>,
    /// Those that go into the plan one after the other.
    next: Vec<Hand>,
}
impl Real {
    /// Reads who knows something about the ports, and holds it against the plan.
    pub fn read(&mut self, cx: &Cx, look: &Look) {
        (self.lines, self.out) = (vec![], false);
        self.counts.clear();
        self.names.gear.clear();
        if look.ports.gear.is_empty() || !cx.ops.is_connected() { return }
        let h = house(cx);
        self.out = cx.ops.has("ovrc") && h.as_ref().is_some_and(|h| !h.signed_in);
        let home = h.as_ref().and_then(|h| h.found.as_ref()).map(|f| f.location.clone()).filter(|l| !l.is_empty());
        let cables = home.and_then(|l| cx.ops.read::<Cables>("ovrc", "links", json!({ "location": l })).value);
        let theirs: Vec<&Theirs> = h.iter().flat_map(|h| h.devices.iter().chain(&h.seen)).collect();
        let who = |id: &str, name: &str| {
            let t = theirs.iter().find(|t| !id.is_empty() && t.id == id);
            t.filter(|t| !t.address.is_empty()).and_then(|t| look.devices().find(|d| d.address == t.address)).or_else(|| named(look, name)).map(|d| d.full.clone())
        };
        for c in cables.iter().flat_map(|c| &c.links) {
            let Some(n) = c.socket else { continue };
            let id = format!("{}:{}:{n}", c.device, c.on);
            self.lines.push(line(look, id.clone(), &c.name, self.chosen.get(&id).cloned().or_else(|| who(&c.device, &c.name)), &c.on_name, who(&c.on, &c.on_name), c.cable == "power", n, "OvrC"));
        }
        for g in &look.ports.gear {
            let Some(d) = look.device(&g.full) else { continue };
            let id = theirs.iter().find(|t| !t.id.is_empty() && (!d.address.is_empty() && t.address == d.address || kit::say::same_name(&t.name, &d.name) || kit::say::same_name(&t.name, &d.said()))).map(|t| t.id.clone());
            let read = |area: &'static str, op: &'static str, args: Value| cx.ops.read::<Holes>(area, op, args).value.filter(|v| v.known != Some(false));
            if g.role == "switch" && let Some(id) = &id && let Some(v) = read("ovrc", "ports", json!({ "device": id })) { let n = v.ports.iter().filter(|p| !p.wan).count(); if n > 0 { self.counts.insert((g.full.clone(), NETWORK), n); }
                let there: Vec<_> = v.ports.iter().filter(|p| !p.wan && p.port.is_string()).filter_map(|p| Some((p.port.clone(), p.number?, p.name.clone().unwrap_or_default()))).collect();
                self.names(look, g, id, false, &there, v.can_go_back);
            }
            if g.role != "power" { continue }
            let own = !d.address.is_empty() && cx.ops.has("net");
            let (v, from) = match id.as_ref().and_then(|id| read("ovrc", "outlets", json!({ "device": id }))) { Some(v) => (v, "OvrC"), None if own => match read("net", "outlets", json!({ "address": d.address })) { Some(v) => (v, "the WattBox itself"), None => continue }, None => continue };
            if v.outlets.is_empty() { continue }
            self.counts.insert((g.full.clone(), POWER), v.outlets.len());
            if from == "OvrC" && let Some(id) = &id {
                let there: Vec<_> = v.outlets.iter().filter_map(|o| Some((json!(o.outlet?), o.outlet?, o.name.clone().unwrap_or_default()))).collect();
                self.names(look, g, id, true, &there, v.can_go_back);
            }
            // The name of an outlet says what is on it, where OvrC has no cable for it.
            for o in &v.outlets {
                let (Some(n), Some(name)) = (o.outlet, o.name.as_deref().map(str::trim).filter(|n| !n.is_empty())) else { continue };
                if self.lines.iter().any(|l| l.power && l.socket == n && l.gear.as_ref() == Some(&g.full)) || kit::say::same_name(name, &format!("Outlet {n}")) { continue }
                let id = format!("{}:{n}", g.full);
                self.lines.push(line(look, id.clone(), name, self.chosen.get(&id).cloned().or_else(|| named(look, name).map(|d| d.full.clone())), &g.name, Some(g.full.clone()), true, n, from));
            }
        }
        self.lines.sort_by(|a, b| (a.state == State::Same, !a.power, &a.on, a.socket).cmp(&(b.state == State::Same, !b.power, &b.on, b.socket)));
    }
    fn names(&mut self, look: &Look, g: &crate::data::net::Gear, id: &str, power: bool, there: &[(Value, i64, String)], back: bool) {
        let names = crate::names::of(look, &g.full, power, there);
        if !names.is_empty() || back { self.names.gear.push(crate::names::Gear { id: id.into(), name: g.name.clone(), power, names, back }) }
    }
    /// The next one that goes into the plan, once the one before it is in.
    pub fn next(&mut self) -> Option<Hand> { (!self.next.is_empty()).then(|| self.next.remove(0)) }

    /// One line above the ports: how much of the house is not in the plan.
    pub fn strip(&mut self, ui: &mut Ui) -> bool {
        let mut sign = false;
        if self.lines.is_empty() {
            if self.out { controls::toolbar(ui, |ui| { Icon::Cloud.show(ui); controls::hint(ui, "OvrC knows what is really plugged in where."); sign = controls::link(ui, "Sign in to OvrC").clicked() }) }
            else if self.names.shown() { controls::toolbar(ui, |ui| self.names.button(ui)) }
            return sign;
        }
        let differ = self.lines.iter().filter(|l| l.state != State::Same).count();
        controls::toolbar(ui, |ui| {
            if differ == 0 { Icon::Ok } else { Icon::Compare }.show(ui);
            ui.label(if differ == 0 { format!("All {} that are known in the house are in the plan like that.", crate::data::many(self.lines.len(), "cable")) } else { format!("{} known in the house, {differ} not like that in the plan.", crate::data::many(self.lines.len(), "cable")) });
            if controls::button(ui, Icon::Ethernet, "What is really plugged in...").clicked() { self.show = true }
            self.names.button(ui);
        });
        false
    }
    /// The table of the house beside the plan. Answers what goes into the plan now.
    pub fn dialog(&mut self, ui: &mut Ui, look: &Look, busy: bool) {
        if !self.show { return }
        let busy = busy || !self.next.is_empty();
        let (mut close, mut take, mut every, mut said) = (false, vec![], false, None);
        let items: Vec<(String, Item)> = look.devices().enumerate().map(|(i, d)| (d.full.clone(), Item::new(i as i64, d.said(), &d.what, Icon::named(&d.icon)))).collect();
        let list: Vec<Item> = items.iter().map(|i| i.1.clone()).collect();
        let ready: Vec<&Line> = self.lines.iter().filter(|l| l.ready()).collect();
        let open = dialog::show(ui.ctx(), "What is really plugged in", 680.0, |ui| {
            controls::hint(ui, "What OvrC and the WattBox know about the house, beside the plan. Taking one over changes the plan and the printouts, never the house.");
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("real").max_height(420.0).show(ui, |ui| for l in &self.lines { ui.push_id(&l.id, |ui| {
                ui.horizontal(|ui| {
                    match l.state { State::Same => Icon::Ok, State::Free => Icon::Add, _ => Icon::Warning }.show(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if l.device.is_some() && l.cell.is_some() && l.state != State::Same && controls::named(controls::button_with(ui, Icon::Download, "Into the plan", controls::Tone::Normal, !busy, "One moment"), &format!("{} into the plan", l.place())).clicked() { take = l.hand().into_iter().collect() }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(format!("{}: {}", l.place(), l.name)).truncate()).on_hover_text(format!("As {} has it", l.from)));
                    });
                });
                let says = match &l.state { State::Same => "The plan says the same".to_string(), State::Free => "The plan has nothing there yet".into(), State::Other(o) => format!("In the plan {o} is there. It makes room when you take this one"), State::None => format!("{} of the plan does not have this one. Give it more under Ports and Outlets", l.on), State::NoGear => format!("The plan has no {}. Add it under Ports and Outlets, with this name or its address", l.on), State::NoDevice => "Which device of the plan is it?".into() };
                ui.horizontal(|ui| { ui.add_space(kit::sizes().icon + 6.0); controls::hint(ui, &says);
                    if l.state == State::NoDevice { let mut on = None; if pick(ui, "Device of the plan", &mut on, &list, "Choose the device", 230.0) { said = on.and_then(|i| items.get(i as usize)).map(|i| (l.id.clone(), i.0.clone())) } }
                });
                ui.add_space(4.0);
            }); });
        }, |ui| {
            if controls::button_with(ui, Icon::Download, &format!("Take all {} that are free in the plan", ready.len()), controls::Tone::Primary, !busy && !ready.is_empty(), if busy { "One moment" } else { "Nothing is missing in the plan" }).clicked() { every = true }
            close = controls::button(ui, Icon::None, "Close").clicked();
        });
        if every { take = ready.iter().filter_map(|l| l.hand()).collect() }
        if let Some((id, full)) = said { self.chosen.insert(id, full); }
        if !take.is_empty() { self.next = take }
        if close || !open { self.show = false }
    }
}
/// The one device of the plan with this name: "Living Room TV", or "TV" when only one is called that.
fn named<'a>(look: &'a Look, name: &str) -> Option<&'a Device> {
    let is = |t: &str| kit::say::same_name(name, t);
    look.devices().find(|d| is(&d.said()) || is(&d.full)).or_else(|| { let mut v = look.devices().filter(|d| is(&d.name)); v.next().filter(|_| v.next().is_none()) })
}
#[allow(clippy::too_many_arguments)]
fn line(look: &Look, id: String, name: &str, device: Option<String>, on: &str, gear: Option<String>, power: bool, socket: i64, from: &'static str) -> Line {
    let kind = if power { POWER } else { NETWORK };
    let g = gear.as_ref().and_then(|g| look.ports.gear.iter().find(|x| x.full == *g));
    let cell = g.and_then(|g| { let all = cells(g, kind); let n = socket.to_string(); all.iter().find(|s| s.write == n || hole(&s.name).rsplit(' ').next() == Some(&n)).copied() });
    let state = match (g, cell, &device) {
        (None, ..) => State::NoGear, (_, None, _) => State::None, (_, _, None) => State::NoDevice,
        (_, Some(s), Some(d)) => if [&s.to.full, &s.far.full].contains(&d) { State::Same } else if s.free { State::Free } else { State::Other(if s.to.name.is_empty() { s.says.clone() } else { crate::data::called(&s.to.room, &s.to.name) }) },
    };
    Line { id, name: name.into(), on: g.map_or_else(|| on.to_string(), |g| g.name.clone()), power, socket, cell: g.zip(cell).map(|(g, s)| wires::socket(&g.full, &s.kind, &s.name)), device, gear, state, from }
}
