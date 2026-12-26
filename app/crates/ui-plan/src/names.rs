//! "Write the names to the device": what the plan says is on each outlet of a WattBox and each port of a switch becomes the
//! name on the gear itself, through OvrC. The engine asks first, once for all of them, and keeps the old names to go back.
use crate::data::{Look, many};
use crate::ports::cells;
use crate::wires::{NETWORK, POWER, hole};
use area::{AreaError, Cx, Jobs, Value, json};
use kit::{Ask, Icon, controls, dialog, states};
use std::collections::BTreeSet;

/// An outlet takes no more, and none of these signs.
const LONGEST: usize = 31;
fn fit(name: &str, power: bool) -> String {
    let t: String = if power { name.chars().map(|c| if matches!(c, '\'' | '"' | ';' | '/' | '\\') { ' ' } else { c }).collect() } else { name.into() };
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect::<String>().trim_end().to_string()
}
/// One name: its place on the gear, and what stands there now.
#[derive(Debug, Clone, PartialEq)]
pub struct Name { pub at: Value, pub number: i64, pub plan: String, pub now: String }
/// A piece of gear that OvrC has, with the names of the plan that are not on it yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Gear { pub id: String, pub name: String, pub power: bool, pub names: Vec<Name>, /** The names from before the last change are kept. */ pub back: bool }

/// The names that the plan has for the outlets or ports of this piece. `there`: place, number and name on the gear.
pub fn of(look: &Look, full: &str, power: bool, there: &[(Value, i64, String)]) -> Vec<Name> {
    let Some(g) = look.ports.gear.iter().find(|g| g.full == full) else { return vec![] };
    let all = cells(g, if power { POWER } else { NETWORK });
    there.iter().filter_map(|(at, number, now)| {
        let n = number.to_string();
        let s = all.iter().find(|s| s.write == n || hole(&s.name).rsplit(' ').next() == Some(&n)).filter(|s| !s.free)?;
        let far = if s.far.full.is_empty() { &s.to.full } else { &s.far.full };
        let plan = fit(&look.device(far)?.said(), power);
        (!plan.is_empty() && !kit::say::same_name(&plan, now)).then(|| Name { at: at.clone(), number: *number, plan, now: now.clone() })
    }).collect()
}

/// A change on its way: the op, and what it was called with.
#[derive(Clone)]
struct Way { op: &'static str, args: Value, gear: String }
enum Step { Ask(Way), Yes(Way) }
#[derive(Default)]
pub struct Names { pub gear: Vec<Gear>, open: Option<String>, /** Those that are not written: gear and number. */ not: BTreeSet<(String, i64)>, jobs: Jobs<Step>, ask: Option<Ask<(Way, String, bool)>> }
impl Names {
    fn some(&self) -> bool { self.gear.iter().any(|g| !g.names.is_empty() || g.back) }
    /// The button above the ports.
    pub fn button(&mut self, ui: &mut egui::Ui) {
        if !self.some() { return }
        if controls::button(ui, Icon::Edit, "Write the names to the device...").on_hover_text("What the plan has on each outlet and port becomes its name on the gear. It asks before it is sent").clicked() { self.open = self.gear.iter().find(|g| !g.names.is_empty()).or(self.gear.first()).map(|g| g.id.clone()) }
    }
    pub fn shown(&self) -> bool { self.some() }
    fn send(&mut self, cx: &Cx, w: Way) { self.jobs.start(Step::Ask(w.clone()), cx.run("ovrc", w.op, w.args)) }
    fn failed(&mut self, cx: &Cx, w: Way, e: AreaError) {
        let t = |k: &str| e.detail.as_ref().and_then(|d| d[k].as_str()).unwrap_or("").to_string();
        match e.code.as_str() {
            "needs_yes" if !t("ask").is_empty() => {
                let more: Vec<String> = e.detail.iter().flat_map(|d| d["warnings"].as_array()).flatten().filter_map(|w| w.as_str().map(str::to_string)).collect();
                let text = [vec![t("says")], more].concat().join("\n\n");
                let (title, yes) = if w.args["names"].is_array() { ("Write these names?", "Write them") } else { ("Put the old names back?", "Put them back") };
                let (name, about) = (t("type"), (w, t("ask"), !t("type").is_empty()));
                self.ask = Some(if name.is_empty() { Ask::new(title, text, yes, about) } else { Ask::typed(title, text, name, yes, about) });
            }
            // The house needs one of the ports: the same, for a person who types the name of the device.
            "person_only" if w.op != "names_network" => self.send(cx, Way { op: "names_network", ..w }),
            _ => cx.error(&e),
        }
    }
    /// The window, and what is on its way. Call it in every frame.
    pub fn ui(&mut self, cx: &mut Cx) {
        for (step, r) in self.jobs.done() { match (step, r) {
            (Step::Ask(w) | Step::Yes(w), Err(e)) => self.failed(cx, w, e),
            (step, Ok(v)) => {
                let gear = match step { Step::Ask(w) | Step::Yes(w) => w.gear };
                let says = v["says"].as_str().filter(|t| !t.is_empty()).map_or_else(|| "It was sent".to_string(), str::to_string);
                if v["done"] == false { kit::toast::warn(cx.ctx, format!("{gear}: {says}")) } else { cx.ok(format!("{gear}: {says}")) }
                for op in ["ovrc/outlets", "ovrc/ports"] { cx.ops.refresh(op) }
                self.open = None;
            }
        } }
        if let Some(((w, ask, named), typed)) = Ask::show(&mut self.ask, cx.ctx) {
            let mut a = json!({ "ask": ask, "yes": true });
            if named { a["typed"] = json!(typed) }
            self.jobs.start(Step::Yes(w), cx.run("ovrc", "answer", a));
        }
        if self.ask.is_some() { return }
        let Some(at) = self.open.clone() else { return };
        let Some(g) = self.gear.iter().find(|g| g.id == at).or(self.gear.first()).cloned() else { self.open = None; return };
        let busy = self.jobs.any();
        let (mut write, mut back, mut close, mut go) = (false, false, false, at);
        let n = g.names.iter().filter(|n| !self.not.contains(&(g.id.clone(), n.number))).count();
        let stay = dialog::show(cx.ctx, "Write the names to the device", 560.0, |ui| {
            controls::hint(ui, "What the plan has on each outlet and port becomes its name on the gear, through OvrC. Nothing is switched off. The old names are kept, so they can be put back.");
            ui.add_space(6.0);
            if self.gear.len() > 1 { let all: Vec<(String, &str)> = self.gear.iter().map(|g| (g.id.clone(), g.name.as_str())).collect(); controls::choice(ui, "Device", &mut go, &all, 260.0); ui.add_space(6.0); }
            if g.names.is_empty() { states::note(ui, Icon::Ok, &format!("{} has the names of the plan already.", g.name)) }
            for n in &g.names {
                let key = (g.id.clone(), n.number);
                let mut on = !self.not.contains(&key);
                let place = format!("{} {}", if g.power { "Outlet" } else { "Port" }, n.number);
                if controls::switch(ui, &mut on, &format!("{place}: {}", n.plan)).changed() { if on { self.not.remove(&key); } else { self.not.insert(key); } }
                controls::hint(ui, &if n.now.is_empty() { "It has no name now".to_string() } else { format!("Now it is called {}", n.now) });
            }
        }, |ui| {
            write = controls::button_with(ui, Icon::Edit, &format!("Write {}...", many(n, "name")), controls::Tone::Primary, n > 0 && !busy, if busy { "One moment..." } else { "Nothing is chosen" }).clicked();
            close = controls::button(ui, Icon::None, "Close").clicked();
            if g.back && controls::button_with(ui, Icon::Undo, "Put the old names back...", controls::Tone::Normal, !busy, "One moment...").clicked() { back = true }
            if busy { states::busy(ui) }
        });
        self.open = (stay && !close).then_some(go);
        if write {
            let names: Vec<Value> = g.names.iter().filter(|n| !self.not.contains(&(g.id.clone(), n.number))).map(|n| json!({ "at": n.at, "name": n.plan })).collect();
            self.send(cx, Way { op: "names_write", args: json!({ "device": g.id, "names": names }), gear: g.name.clone() });
        }
        if back { self.send(cx, Way { op: if g.power { "outlets_back" } else { "ports_back" }, args: json!({ "device": g.id }), gear: g.name }) }
    }
}
