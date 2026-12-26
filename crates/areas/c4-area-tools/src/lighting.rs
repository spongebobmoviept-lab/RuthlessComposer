//! Composer's three reports for lighting panels: Panel Report, Module Report and Load Schedule.
//!
//! All of it stands in the connections: a panel has its slots (number 100 and up: the whole height, 200 and up: the upper
//! half, 300 and up: the lower half), a module sits on one of them and has its channels, and a light hangs on a channel
//! (5555; 5556 is the on/off half of a 0-10 V light). `binding_info` of a channel has the breaker behind it, the one of
//! a light its load number and watts. Only reads.

use crate::util::Names;
use c4_ctx::c4_core::{unescape, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::BTreeMap;

/// Driver file, what it is, and the terminal block it needs.
const MODULES: &[(&str, &str, &str)] = &[
    ("din_rail_8_channel_dimmer_module.c4i", "8-Channel Dimmer", "C4-DIN-TB-8DIM"), ("din_rail_8_channel_relay_module.c4i", "8-Channel Relay", "C4-DIN-TB-8REL"),
    ("din_rail_8_channel_fpd_module.c4i", "8-Channel Forward Phase Dimmer", "C4-DIN-TB-8FPD"), ("din_rail_8_channel_0-10V_module.c4i", "0-10V Dimmer", "C4-DIN-TB-PO"),
    ("din_rail_8_port_ethernet_switch.c4i", "8-Port Ethernet Switch", "C4-DIN-TB-PO"), ("control4_485_gateway.c4i", "Bus Ethernet Gateway", "none"), ("bus_power_supply.c4i", "Bus Power Supply", "C4-DIN-TB-PO"),
];
const PANELS: &[&str] = &["din_rail_2_panel.c4i", "din_rail_5_panel.c4i"];
const LIGHTS: &[&str] = &["panel_dimmable_light.c4i", "panel_nondimmable_light.c4i", "panel_0-10V_light.c4i"];

struct Point { name: String, info: Option<Element>, ends: Vec<(i64, i64)> }
impl Point {
    fn get(&self, k: &str) -> &str { self.info.as_ref().and_then(|i| i.child_text(k)).map(str::trim).unwrap_or("") }
    fn yes(&self, k: &str) -> bool { matches!(self.get(k).to_lowercase().as_str(), "true" | "1") }
}
/// One device: its name, its driver file and its place ("Home > Main > Garage").
pub struct Device { pub id: i64, pub name: String, pub file: String, pub place: String }
pub struct Lighting { devices: Vec<Device>, points: BTreeMap<(i64, i64), Point> }

fn info(b: &Element) -> Option<Element> {
    let i = b.child("binding_info")?;
    // It is sent as text; a project file has it as it is.
    if let Some(e) = i.children.first() { return Some(e.clone()) }
    let t = i.text.trim();
    if t.is_empty() { None } else { Element::parse(t).or_else(|_| Element::parse(&unescape(t))).ok() }
}
fn slot(binding: i64) -> Option<String> {
    let (first, half) = match binding { 100..=199 => (100, "whole height"), 200..=299 => (200, "upper half (A)"), 300..=399 => (300, "lower half (B)"), _ => return None };
    Some(format!("Slot {}, {half}", binding - first + 1))
}

impl Lighting {
    pub fn new(devices: Vec<Device>, bindings: &Element) -> Lighting {
        let n = |e: &Element, k: &str| e.child_text(k).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        let points = bindings.iter("binding").map(|b| {
            let ends = b.iter("bound").map(|x| (n(x, "deviceid"), n(x, "bindingid"))).collect();
            ((n(b, "deviceid"), n(b, "bindingid")), Point { name: b.child_text("name").unwrap_or("").trim().into(), info: info(b), ends })
        }).collect();
        Lighting { devices, points }
    }
    fn of<'a>(&'a self, files: &'a [&str]) -> impl Iterator<Item = &'a Device> { self.devices.iter().filter(move |d| files.iter().any(|f| f.eq_ignore_ascii_case(&d.file))) }
    fn device(&self, id: i64) -> Option<&Device> { self.devices.iter().find(|d| d.id == id) }
    fn points(&self, id: i64) -> impl Iterator<Item = (i64, &Point)> { self.points.range((id, i64::MIN)..=(id, i64::MAX)).map(|(k, p)| (k.1, p)) }
    fn module(&self, id: i64) -> Option<(&Device, &'static str, &'static str)> {
        let d = self.device(id)?;
        MODULES.iter().find(|m| m.0.eq_ignore_ascii_case(&d.file)).map(|m| (d, m.1, m.2))
    }
    /// Where a module sits: "Lighting Panel, Slot 1, whole height".
    fn seat(&self, module: i64) -> Option<String> {
        self.points.get(&(module, 1))?.ends.iter().find_map(|(p, b)| Some(format!("{} > {}, {}", self.device(*p)?.place, self.device(*p)?.name, slot(*b)?)))
    }
    /// "Pantry Cans, load number 12, 100 W, arc-fault breaker"
    fn load(&self, light: &Device) -> String {
        let mut t = light.name.clone();
        if let Some(p) = self.points.get(&(light.id, 5555)) {
            let number = p.get("load_number");
            t += &if number.is_empty() { ", no load number".to_string() } else { format!(", load number {number}") };
            if !p.get("watts").is_empty() { t += &format!(", {} W", p.get("watts")) }
            for (k, w) in [("arc_fault", "arc-fault breaker"), ("power_boost", "power boost"), ("external_relay", "external relay")] { if p.yes(k) { t += &format!(", {w}") } }
        }
        t
    }
    fn on(&self, light: i64, binding: i64) -> Option<String> {
        let (m, b) = *self.points.get(&(light, binding))?.ends.first()?;
        let channel = self.points.get(&(m, b)).map(|p| p.name.clone()).unwrap_or_default();
        Some(format!("{} > {channel}{}", self.device(m)?.name, self.seat(m).map(|s| format!(", in {s}")).unwrap_or_else(|| ", which is in no panel".into())))
    }

    pub fn panels(&self) -> String {
        let mut t = String::new();
        for d in self.of(PANELS) {
            t += &format!("\n## {}\n\n{}\n\n", d.name, d.place);
            let mut any = false;
            for (b, p) in self.points(d.id) {
                let Some(s) = slot(b) else { continue };
                for (m, what, block) in p.ends.iter().filter_map(|e| self.module(e.0)) { any = true; t += &format!("- {s}: {}, {what}, terminal block {block}\n", m.name) }
            }
            if !any { t += "Nothing is connected to this panel.\n" }
        }
        t
    }
    pub fn modules(&self) -> String {
        let mut t = String::new();
        let files: Vec<&str> = MODULES.iter().map(|m| m.0).collect();
        for d in self.of(&files) {
            let Some((_, what, block)) = self.module(d.id) else { continue };
            t += &format!("\n## {}\n\n{what}, {}\n\n- {}\n- Terminal block: {block}\n", d.name, d.place, self.seat(d.id).map(|s| format!("In {s}")).unwrap_or_else(|| "In no panel yet".into()));
            let mut lines: BTreeMap<i64, String> = BTreeMap::new();
            let mut loads = String::new();
            for (_, p) in self.points(d.id) {
                let amps = p.get("amps");
                if let (Ok(c), false) = (p.get("circuit").parse::<i64>(), amps.is_empty() || amps == "0") { lines.insert(c, format!("{amps} Amp{}", if p.yes("arc_fault") { ", arc-fault breaker" } else { "" })); }
                if p.get("num_circuits") == "1" { lines.insert(2, "jumpered from Line In 1".into()); }
                if !p.get("aux_override_location").is_empty() && !loads.contains("Override") { loads.insert_str(0, &format!("- Override: {}\n", p.get("aux_override_location"))) }
                for l in p.ends.iter().filter_map(|e| self.whole(e.0)) { loads += &format!("- {}: {}\n  - {}\n", p.name, self.load(l), l.place) }
            }
            for (n, l) in lines { t += &format!("- Line In {n}: {l}\n") }
            t += &loads;
        }
        t
    }
    /// The light a channel feeds, one of the panel lights.
    fn whole(&self, id: i64) -> Option<&Device> { self.of(LIGHTS).find(|d| d.id == id) }
    pub fn schedule(&self) -> String {
        let mut all: Vec<&Device> = self.of(LIGHTS).collect();
        // By load number, as an electrician reads it; those without one at the end.
        let number = |d: &Device| self.points.get(&(d.id, 5555)).map(|p| p.get("load_number").to_string()).unwrap_or_default();
        all.sort_by_key(|d| { let n = number(d); (n.is_empty(), n.parse::<i64>().unwrap_or(i64::MAX), n, d.place.clone(), d.name.clone()) });
        let mut t = String::new();
        for d in all {
            if t.is_empty() { t += "\n## Loads\n\n" }
            t += &format!("- {}\n  - {}\n", self.load(d), d.place);
            let none = "Not connected to a module".to_string();
            if self.points.contains_key(&(d.id, 5556)) {
                t += &format!("  - 0-10V: {}\n", self.on(d.id, 5555).unwrap_or(none));
                let relay = self.points.get(&(d.id, 5555)).is_some_and(|p| p.yes("external_relay"));
                t += &format!("  - On/Off: {}\n", self.on(d.id, 5556).unwrap_or_else(|| if relay { "external relay".into() } else { "Not connected to a module".into() }));
            } else { t += &format!("  - {}\n", self.on(d.id, 5555).unwrap_or(none)) }
        }
        t
    }
}

/// `lighting_report`
pub async fn report(ctx: &Ctx, a: &Args) -> AreaResult {
    let kind = a.str("kind")?;
    let (title, none) = match kind { "panels" => ("Panel Report", "This project has no lighting panel."), "modules" => ("Module Report", "This project has no module of a lighting panel."), "loads" => ("Load Schedule", "This project has no light on a lighting panel."), _ => return Err(AreaError::bad_request("kind is panels, modules or loads.")) };
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let bindings = ctx.director().await?.get_bindings().await?.check()?;
    let place = |mut id: i64| {
        let mut up = vec![];
        while let Some(n) = items.by_id(id).filter(|_| up.len() < 3) { if matches!(n.item_type, 2..=4 | c4_ctx::c4_core::item_type::ROOM) { up.push(n.name.clone()) } if n.parent == id { break } id = n.parent }
        up.reverse();
        up.join(" > ")
    };
    // A panel and a module are one item, a light is two: only its driver has the file of a panel light.
    let devices = items.all().into_iter().filter(|n| matches!(n.item_type, 6 | 7))
        .map(|n| Device { id: n.id, name: names.name(n.id), file: n.driver_file.as_deref().map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f)).unwrap_or("").to_string(), place: place(n.parent) }).collect();
    let l = Lighting::new(devices, &bindings.root);
    let body = match kind { "panels" => l.panels(), "modules" => l.modules(), _ => l.schedule() };
    let house = items.all().iter().find(|n| n.item_type == 1).map(|n| n.name.clone()).unwrap_or_default();
    let text = format!("# {house}\n\n{title}, {}\n{}", chrono::Local::now().format("%Y-%m-%d %H:%M"), if body.is_empty() { format!("\n{none}\n") } else { body.clone() });
    Ok(json!({ "title": house, "report": title, "empty": body.is_empty(), "text": text, "none": Value::from(none) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn house() -> Lighting {
        let d = |id, name: &str, file: &str, place: &str| Device { id, name: name.into(), file: file.into(), place: place.into() };
        let b = |dev: i64, id: i64, name: &str, info: &str, ends: &[(i64, i64)]| format!("<binding><name>{name}</name><deviceid>{dev}</deviceid><bindingid>{id}</bindingid><binding_info>{}</binding_info><boundconsumers>{}</boundconsumers></binding>", c4_ctx::c4_core::esc(info), ends.iter().map(|(d, b)| format!("<bound><deviceid>{d}</deviceid><bindingid>{b}</bindingid></bound>")).collect::<String>());
        let xml = format!("<bindings>{}</bindings>", [
            b(1, 100, "Slot 1", "", &[(2, 1)]), b(2, 1, "DIN Rail Panel", "", &[(1, 100)]),
            b(2, 100, "Channel 1", "<driver_info><circuit>1</circuit><amps>20</amps><arc_fault>True</arc_fault><num_circuits>2</num_circuits></driver_info>", &[(3, 5555)]), b(2, 101, "Channel 2", "<driver_info><circuit>2</circuit><amps>15</amps><num_circuits>2</num_circuits></driver_info>", &[]),
            b(3, 5555, "Panel Module", "<driver_info><watts>100</watts><load_number>12</load_number></driver_info>", &[(2, 100)]),
            b(4, 5555, "0-10V", "<driver_info><watts>60</watts><load_number></load_number><external_relay>True</external_relay></driver_info>", &[]), b(4, 5556, "On/Off", "", &[]),
        ].concat());
        Lighting::new(vec![d(1, "Panel", "din_rail_2_panel.c4i", "Home > Main > Garage"), d(2, "Dimmer", "din_rail_8_channel_dimmer_module.c4i", "Home > Main > Garage"), d(3, "Pantry Cans", "panel_dimmable_light.c4i", "Home > Main > Pantry"), d(4, "Cove", "panel_0-10V_light.c4i", "Home > Main > Den")], &Element::parse(&xml).unwrap())
    }
    #[test]
    fn the_three_lighting_reports() {
        let h = house();
        assert_eq!(h.panels(), "\n## Panel\n\nHome > Main > Garage\n\n- Slot 1, whole height: Dimmer, 8-Channel Dimmer, terminal block C4-DIN-TB-8DIM\n");
        assert_eq!(h.modules(), "\n## Dimmer\n\n8-Channel Dimmer, Home > Main > Garage\n\n- In Home > Main > Garage > Panel, Slot 1, whole height\n- Terminal block: C4-DIN-TB-8DIM\n- Line In 1: 20 Amp, arc-fault breaker\n- Line In 2: 15 Amp\n- Channel 1: Pantry Cans, load number 12, 100 W\n  - Home > Main > Pantry\n");
        assert_eq!(h.schedule(), "\n## Loads\n\n- Pantry Cans, load number 12, 100 W\n  - Home > Main > Pantry\n  - Dimmer > Channel 1, in Home > Main > Garage > Panel, Slot 1, whole height\n- Cove, no load number, 60 W, external relay\n  - Home > Main > Den\n  - 0-10V: Not connected to a module\n  - On/Off: external relay\n");
        assert!(Lighting::new(vec![], &Element::parse("<bindings/>").unwrap()).schedule().is_empty());
    }
}
