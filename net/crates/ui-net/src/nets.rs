//! Which networks to scan: every one that there is a sign of, to tick. The typed range is the truth, a tick only
//! writes it.
use crate::list::List;
use area::{Cx, Jobs, Value, json};
use egui::{Align, Layout, RichText, Ui};
use kit::theme::{body_medium, small};
use kit::{Icon, colors, controls, dialog, states};
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Known { pub range: String, pub name: String, pub why: String, pub from: String, pub near: bool, pub virtual_net: bool, pub addresses: usize, pub devices: usize, pub scanned: bool, pub off: String }
impl Known {
    /// Somebody would want to know about it: it is there, and nobody looked.
    fn missed(&self) -> bool { self.off.is_empty() && !self.scanned && !self.virtual_net }
    fn facts(&self) -> String {
        if !self.off.is_empty() { return self.off.clone() }
        let n = match self.devices { 0 if self.scanned => "Scanned, nobody answered".into(), 0 => "Not scanned yet".into(), n => format!("{n} device{}{}", if n == 1 { "" } else { "s" }, if self.scanned { "" } else { ", not scanned yet" }) };
        format!("{}. {n}.", self.why)
    }
}
enum Todo { Read, Add, Find, After, Forget }
#[derive(Default)]
pub struct Nets {
    pub all: Vec<Known>,
    /// Ports that a normal and a deep scan ask.
    pub ports: (u64, u64),
    pub open: bool,
    jobs: Jobs<Todo>,
    asked: bool,
    typed: String,
    wrong: String,
    said: String,
    /// Not now: the line above the list stays away for this job.
    quiet: bool,
    /// The router was asked for its other networks, by itself after a scan or with the button.
    looked: bool,
    /// How far the question to the router is: asked, of so many.
    part: (u64, u64),
}
pub fn parts(range: &str) -> Vec<String> { range.replace(" - ", "-").split([',', ';', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect() }
/// "192.0.2.0/24 and 2 more".
fn few(all: &[&Known]) -> String { match all { [] => String::new(), [a] => a.range.clone(), [a, b] => format!("{} and {}", a.range, b.range), [a, rest @ ..] => format!("{} and {} more", a.range, rest.len()) } }

impl Nets {
    pub fn read(&mut self, cx: &Cx) { self.asked = true; if !self.jobs.running(|t| matches!(t, Todo::Read)) { self.jobs.start(Todo::Read, cx.run("net", "networks", json!({}))) } }
    pub fn other_house(&mut self) { (self.asked, self.quiet, self.looked, self.said, self.wrong) = (false, false, false, String::new(), String::new()) }
    /// A scan has ended. After the first whole one of a job the router is asked once which other networks it has:
    /// nobody presses a button for something he does not know of.
    pub fn scan_over(&mut self, cx: &Cx, whole: bool) {
        self.read(cx);
        if whole && !self.looked && !self.quiet && !self.all.iter().any(|k| k.from == "found") {
            self.looked = true;
            self.part = (0, 0); self.jobs.start(Todo::After, cx.run("net", "networks_find", json!({})));
        }
    }
    /// The router named some of its networks, and is still being asked for the rest.
    pub fn found(&mut self, v: &Value) {
        if v["known"].is_array() { self.take(v) }
        self.part = (v["done"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0));
    }
    /// "Asking your router which other networks it has: 600 of 1300 usual addresses".
    fn asking(&self) -> String { match self.part { (d, t) if t > 0 && d < t => format!("Asking your router which other networks it has ({} of {t} usual addresses)...", d), _ => "Asking your router which other networks it has...".into() } }
    pub fn busy(&self) -> bool { self.jobs.any() }
    /// All that one scan can take.
    pub fn whole(&self) -> String { self.all.iter().filter(|k| k.off.is_empty()).map(|k| k.range.as_str()).collect::<Vec<_>>().join(", ") }
    pub fn own(&self) -> String { self.all.iter().find(|k| k.from == "own").map(|k| k.range.clone()).unwrap_or_default() }
    fn take(&mut self, v: &Value) {
        self.all = serde_json::from_value(v["known"].clone()).unwrap_or_default();
        if let (Some(a), Some(b)) = (v["usual_ports"].as_u64(), v["deep_ports"].as_u64()) { self.ports = (a, b) }
    }
    /// True when the list was read.
    pub fn poll(&mut self, cx: &mut Cx, range: &mut String) -> bool {
        if !self.asked { self.read(cx) }
        let mut read = false;
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::Add, Err(e)) => self.wrong = e.message,
                (Todo::Find, Err(e)) => self.said = e.message,
                // Nobody asked for it, so nobody has to hear that it did not work. The button says why.
                (Todo::After, Err(_)) => {}
                (_, Err(e)) => cx.error(&e),
                (Todo::Add, Ok(v)) => { self.take(&v); let new = std::mem::take(&mut self.typed); for p in parts(&new) { tick(range, &p, true) } }
                (Todo::Find, Ok(v)) => {
                    let before = self.all.len();
                    self.take(&v);
                    let n = v["found"].as_array().map_or(0, Vec::len);
                    self.said = match (n, self.all.len().saturating_sub(before)) { (0, _) => "Your router did not name another network. Either there is none, or the router does not tell this computer. Add it by hand if you know one.".into(), (n, 0) => format!("Your router answers for {n}, and all of them were in this list already."), (_, new) => format!("{new} new. Tick what you want to scan.") };
                }
                (t, Ok(v)) => { read |= matches!(t, Todo::Read); self.take(&v) }
            }
        }
        read
    }

    /// A line above the list: there is more than what was scanned. True: scan these too.
    pub fn hint(&mut self, ui: &mut Ui, list: &List) -> Option<String> {
        let missed: Vec<&Known> = self.all.iter().filter(|k| k.missed()).collect();
        if self.jobs.running(|t| matches!(t, Todo::After)) && !list.status.running && !list.rows.is_empty() && missed.is_empty() {
            // It goes on beside the list; nothing waits for it.
            controls::toolbar(ui, |ui| { states::busy(ui); controls::hint(ui, &self.asking()); });
            return None;
        }
        if missed.is_empty() || self.quiet || list.status.running || list.rows.is_empty() { return None }
        let (mut go, mut quiet, mut open) = (None, false, false);
        controls::toolbar(ui, |ui| {
            Icon::Hub.show_with(ui, 14.0, colors().info);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                quiet = controls::link(ui, "Not now").clicked();
                open = controls::button(ui, Icon::None, "Choose...").clicked();
                if controls::button(ui, Icon::Search, if missed.len() == 1 { "Scan it" } else { "Scan them" }).clicked() { go = Some(missed.iter().map(|k| k.range.as_str()).collect::<Vec<_>>().join(", ")) }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(format!("Not scanned yet: {}", few(&missed))).font(small()).color(colors().text)).truncate()).on_hover_text(missed.iter().map(|k| format!("{}: {}", k.range, k.why)).collect::<Vec<_>>().join("\n")));
            });
        });
        self.quiet |= quiet;
        self.open |= open;
        go
    }

    /// The list to tick. True: start the scan.
    pub fn dialog(&mut self, cx: &mut Cx, range: &mut String, running: bool) -> bool {
        if !self.open { return false }
        let mut go = false;
        let (mut find, mut add, mut forget) = (false, false, None);
        let finding = self.jobs.running(|t| matches!(t, Todo::Find | Todo::After));
        let mut typed = std::mem::take(&mut self.typed);
        let now = std::cell::RefCell::new(range);
        let stay = dialog::show(cx.ctx, "Networks to scan", 640.0, |ui| {
            let mut range = now.borrow_mut();
            let can: Vec<&Known> = self.all.iter().filter(|k| k.off.is_empty()).collect();
            let on = |r: &str, k: &Known| parts(r).contains(&k.range);
            if can.len() > 1 {
                let mut all = can.iter().all(|k| on(&range, k));
                if ui.checkbox(&mut all, RichText::new(format!("All of them ({})", can.len())).font(body_medium()).color(colors().strong)).changed() { for k in &can { tick(&mut range, &k.range, all) } }
                ui.separator();
            }
            for k in &self.all {
                ui.scope(|ui| { ui.spacing_mut().item_spacing.y = 0.0; ui.horizontal(|ui| {
                    let mut yes = on(&range, k);
                    let r = ui.add_enabled(k.off.is_empty(), egui::Checkbox::new(&mut yes, RichText::new(&k.range).font(body_medium()).color(if k.off.is_empty() { colors().strong } else { colors().muted })));
                    if r.changed() { tick(&mut range, &k.range, yes) }
                    controls::hint(ui, &k.name);
                    if matches!(k.from.as_str(), "added" | "found") { ui.with_layout(Layout::right_to_left(Align::Center), |ui| if controls::icon_button(ui, Icon::Close, &format!("Take {} off this list", k.range)).clicked() { forget = Some(k.range.clone()) }); }
                });
                ui.horizontal(|ui| { ui.add_space(24.0); ui.add(egui::Label::new(RichText::new(k.facts()).font(small()).color(colors().muted)).wrap()) }); });
            }
            for p in parts(&range).into_iter().filter(|p| !self.all.iter().any(|k| k.range == *p)) {
                ui.horizontal(|ui| { let mut yes = true; if ui.checkbox(&mut yes, RichText::new(&p).font(body_medium()).color(colors().strong)).changed() { tick(&mut range, &p, false) } controls::hint(ui, "What you typed"); });
            }
            if self.all.is_empty() { states::note(ui, Icon::Warning, "This computer is not on a network. Plug in a cable or join a Wi-Fi network first."); }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let r = controls::field(ui, &mut typed, "Another network, like 192.168.2.0/24", 270.0);
                if r.changed() { self.wrong.clear() }
                add = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Normal, !typed.trim().is_empty(), "Type a network first").clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !typed.trim().is_empty();
                find = controls::button_with(ui, Icon::Search, "Look for more", controls::Tone::Normal, !finding && !running, if running { "A scan is running" } else { "It is looking" }).on_hover_text("Asks your router which other networks it has. The usual ones are asked first and show up at once; all of them take about 10 seconds. Nothing leaves the house").clicked();
                if finding { states::busy(ui) }
            });
            if !self.wrong.is_empty() { ui.label(RichText::new(&self.wrong).font(small()).color(colors().danger)); }
            if finding { controls::hint(ui, &self.asking()); } else if !self.said.is_empty() { controls::hint(ui, &self.said); }
            ui.add_space(4.0);
            if self.all.iter().any(|k| !k.near && k.off.is_empty()) { ui.add(egui::Label::new(RichText::new("Behind a router only ping and open ports work. MAC addresses, makers and most names stay hidden, and a device that answers to neither is not found. To see everything there, plug this computer into that network.").font(small()).color(colors().muted)).wrap()); }
        }, |ui| {
            let range = now.borrow();
            let (nets, n) = (parts(&range).len(), c4_area_net::range(&range));
            let text = match &n { Ok(n) if nets == 1 => format!("Scan {n} addresses"), Ok(n) => format!("Scan {nets} networks, {n} addresses"), Err(_) => "Scan".into() };
            let why = match &n { _ if running => "A scan is running".to_string(), Err(_) if nets == 0 => "Tick a network first".into(), Err(e) => e.clone(), Ok(_) => String::new() };
            go = controls::button_with(ui, Icon::Search, &text, controls::Tone::Primary, why.is_empty(), &why).clicked();
            if let Err(e) = &n && nets > 0 { controls::hint(ui, e); }
        });
        self.typed = typed;
        if add { match c4_area_net::range(&self.typed) { Ok(_) => self.jobs.start(Todo::Add, cx.run("net", "network_add", json!({ "range": self.typed.trim() }))), Err(e) => self.wrong = e } }
        if find { self.looked = true; self.part = (0, 0); self.said.clear(); self.jobs.start(Todo::Find, cx.run("net", "networks_find", json!({}))) }
        if let Some(r) = forget { tick(now.into_inner(), &r, false); self.jobs.start(Todo::Forget, cx.run("net", "network_forget", json!({ "range": r }))) }
        if !stay || go { self.open = false }
        go
    }
}
/// Put a network into the typed range, or take it out.
fn tick(range: &mut String, net: &str, on: bool) {
    let mut all = parts(range);
    all.retain(|p| p != net);
    if on { all.push(net.into()) }
    *range = all.join(", ");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tick_writes_the_range() {
        let mut r = String::from("192.0.2.0/25 ,192.0.2.200 - 210");
        tick(&mut r, "198.51.100.0/24", true);
        assert_eq!(r, "192.0.2.0/25, 192.0.2.200-210, 198.51.100.0/24");
        tick(&mut r, "192.0.2.0/25", false);
        tick(&mut r, "198.51.100.0/24", true);
        assert_eq!(r, "192.0.2.200-210, 198.51.100.0/24");
    }
}
