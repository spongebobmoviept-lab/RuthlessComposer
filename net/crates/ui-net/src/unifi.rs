//! UniFi: the sign-in, and what a console says about the house. The other pages take their part from here: what is plugged
//! in where, the ports of a switch, the fixed addresses, the outlets. The MAC address says which device is which. Signed
//! out, or while nobody said which console is this house, nothing is known, and then nothing is said.
use crate::Go;
use crate::known::same_mac;
use crate::list::{List, ago, kind_icon};
use crate::room;
use crate::site::s;
use area::{Cx, Jobs, Value, json};
use egui::{Align, Key, Layout, RichText, Ui};
use kit::theme::{body_medium, small};
use kit::{Ask, Icon, colors, controls, scroll, states};
use std::sync::Arc;

/// Where Ubiquiti makes the keys (developer.ui.com, "Getting Started").
const KEYS: &str = "https://unifi.ui.com/settings/api-keys";
/// The settings remember that somebody does not want to stay signed in, and which console is the house of which job.
const FORGET: &str = "net.unifi_do_not_keep";
const HOUSES: &str = "net.unifi_console";

/// One UniFi device.
#[derive(Clone, Default, Debug)]
pub struct Gear { pub mac: String, pub name: String, pub model: String, pub address: String, pub kind: String, pub online: bool, pub ports: u64, pub outlets: u64 }
#[derive(Default)]
pub struct Unifi {
    pub signed_in: bool,
    /// Why nobody is signed in any more.
    why: String,
    /// Id and name.
    consoles: Vec<(String, String)>,
    /// The one that is this house. Nothing: not known.
    pub console: String,
    pub gear: Vec<Gear>,
    links: Vec<Value>,
    at: i64,
    error: Option<String>,
    busy: bool,
    from: [Option<Arc<Value>>; 3],
    scanned: i64,
}
impl Unifi {
    /// Call it in every frame. `scanned`: when the last scan ended; what is plugged in is asked again then.
    pub fn poll(&mut self, cx: &Cx, job: &str, scanned: i64) {
        if !cx.ops.has("net") { return }
        if std::mem::replace(&mut self.scanned, scanned) != scanned { again(cx) }
        let r = cx.ops.read::<Value>("net", "unifi_consoles", json!({}));
        (self.busy, self.error) = (r.busy, r.error.map(|e| e.message));
        if let Some(v) = r.value && !self.from[0].as_ref().is_some_and(|f| Arc::ptr_eq(f, &v)) {
            (self.signed_in, self.why) = (v["signed_in"] == true, s(&v, "why").into());
            self.consoles = v["consoles"].as_array().into_iter().flatten().map(|c| (s(c, "id").into(), s(c, "name").into())).collect();
            self.from = [Some(v), None, None];
        }
        // With one there is nothing to choose.
        let chosen = cx.settings.get(HOUSES).and_then(|h| h[job].as_str()).filter(|c| self.consoles.iter().any(|x| x.0 == *c));
        let console = match (&self.consoles[..], chosen) { ([one], _) => one.0.clone(), (_, Some(c)) => c.into(), _ => String::new() };
        if console != self.console || !self.signed_in { (self.console, self.gear, self.links, self.from[1], self.from[2]) = (console, vec![], vec![], None, None) }
        if !self.signed_in || self.console.is_empty() { return }
        let r = cx.ops.read::<Value>("net", "unifi_devices", json!({ "console": self.console }));
        self.busy |= r.busy;
        if let Some(e) = r.error { self.error = Some(e.message) }
        if let Some(v) = r.value && !self.from[1].as_ref().is_some_and(|f| Arc::ptr_eq(f, &v)) {
            let n = |d: &Value, k: &str| d[k].as_u64().unwrap_or(0);
            self.gear = v["devices"].as_array().into_iter().flatten().map(|d| Gear { mac: s(d, "mac").into(), name: s(d, "name").into(), model: s(d, "model").into(), address: s(d, "address").into(), kind: s(d, "kind").into(), online: d["online"] == true, ports: n(d, "ports"), outlets: n(d, "outlets") }).collect();
            self.at = v["at"].as_i64().unwrap_or(0);
            self.from[1] = Some(v);
        }
        if let Some(v) = cx.ops.read::<Value>("net", "unifi_links", json!({ "console": self.console })).value && !self.from[2].as_ref().is_some_and(|f| Arc::ptr_eq(f, &v)) {
            self.links = v["links"].as_array().cloned().unwrap_or_default();
            self.from[2] = Some(v);
        }
    }
    /// The console of this house is known.
    pub fn ready(&self) -> bool { self.signed_in && !self.console.is_empty() }
    pub fn of(&self, mac: &str) -> Option<&Gear> { self.gear.iter().find(|g| same_mac(&g.mac, mac)) }
    pub fn switches(&self) -> impl Iterator<Item = &Gear> { self.gear.iter().filter(|g| g.ports > 0 && g.kind != "access-point") }
    /// "Rack Pro 8, port 1", or nothing.
    pub fn plugged(&self, mac: &str) -> String { self.links.iter().find(|l| same_mac(s(l, "device"), mac)).map_or(String::new(), |l| format!("{}, port {}", s(l, "on_name"), l["socket"])) }
    /// The UniFi switch at this address. Where the list knows the device there, its MAC address decides.
    pub fn switch_at(&self, address: &str, list: &List) -> Option<&Gear> {
        if address.is_empty() { return None }
        match list.at(address).filter(|d| !d.mac.is_empty()) { Some(d) => self.switches().find(|g| same_mac(&g.mac, &d.mac)), None => self.switches().find(|g| g.address == address) }
    }
}
fn again(cx: &Cx) { cx.ops.refresh("net/unifi_") }

// ---------------------------------------------------------------- restarting

/// A device, or the power of one of its ports.
#[derive(Clone)]
struct What { console: String, mac: String, name: String, port: Option<u64> }
/// The engine says first what loses power or connection, and what a person has to type for it.
#[derive(Default)]
pub struct Restart { jobs: Jobs<What>, ask: Option<Ask<What>>, reads: Jobs<()> }
impl Restart {
    pub fn begin(&mut self, cx: &Cx, console: &str, g: &Gear, port: Option<u64>) { self.send(cx, What { console: console.into(), mac: g.mac.clone(), name: g.name.clone(), port }, false) }
    fn send(&mut self, cx: &Cx, w: What, yes: bool) {
        let mut a = json!({ "console": w.console, "device": w.mac, "confirm": yes });
        if let Some(p) = w.port { a["port"] = json!(p) }
        self.jobs.start(w, cx.run("net", "unifi_network_restart", a));
    }
    pub fn busy(&self) -> bool { self.jobs.any() }
    /// Call it in every frame.
    pub fn poll(&mut self, cx: &Cx) {
        for (_, r) in self.reads.done() { if let Err(e) = r { cx.error(&e) } again(cx) }
        for (w, r) in self.jobs.done() { match r {
            Ok(v) => cx.ok(s(&v, "says")),
            Err(e) => match e.detail.as_ref().filter(|d| d["confirm"] == "confirm") {
                Some(d) => {
                    let title = w.port.map_or(format!("Restart {}?", w.name), |p| format!("Restart what is on port {p}?"));
                    self.ask = Some(if d["type_name"] == true { Ask::typed(title, &e.message, s(d, "name"), "Restart", w) } else { Ask::danger(title, &e.message, "Restart", w) });
                }
                None => cx.error(&e),
            },
        } }
        if let Some((w, _)) = Ask::show(&mut self.ask, cx.ctx) { self.send(cx, w, true) }
    }
}

// ---------------------------------------------------------------- the page

enum Todo { SignIn(bool), SignOut, Read }
#[derive(Default)]
pub struct Page { key: String, error: Option<String>, jobs: Jobs<Todo>, restart: Restart }
impl Page {
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::SignIn(keep), Ok(v)) => { crate::signed_in(cx, &v, keep); self.error = None }
                (Todo::SignIn(_), Err(e)) => self.error = Some(e.message),
                (_, Err(e)) => cx.error(&e),
                _ => {}
            }
            again(cx);
        }
        self.restart.poll(cx);
        let u = &list.unifi;
        if u.signed_in { self.house(ui, cx, list, go) }
        else if u.from[0].is_none() && u.busy { states::loading(ui, "One moment...") }
        else { self.sign(ui, cx, u) }
    }
    /// In the look of the other sign-ins (`ovrc/sign.rs`, `kit::signin`), with one field.
    fn sign(&mut self, ui: &mut Ui, cx: &mut Cx, u: &Unifi) {
        let busy = self.jobs.any();
        let mut keep = !cx.settings.flag(FORGET);
        scroll(ui, "unifi sign in", |ui| {
            let all = ui.available_width();
            let wide = (all - 24.0).min(room::scaled(500.0));
            ui.add_space(18.0);
            ui.horizontal_top(|ui| {
                ui.add_space(((all - wide) / 2.0 - ui.spacing().item_spacing.x).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    kit::signin::heading(ui, Icon::Cloud, "Sign in to UniFi");
                    kit::signin::intro(ui, "See what is plugged into which port, restart a port or a device, and give devices a fixed address.");
                    if let Some(e) = self.error.as_ref().or(u.error.as_ref()) { ui.add_space(4.0); states::note(ui, Icon::Error, e) }
                    else if !u.why.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Warning, &u.why) }
                    ui.add_space(6.0);
                    controls::card(ui, "", |ui| {
                        let r = controls::row(ui, "Key", |ui| controls::named(room::first(controls::password(ui, &mut self.key, "Paste it here", 0.0), &self.key), "UniFi key"));
                        ui.add_space(2.0);
                        if controls::switch(ui, &mut keep, kit::signin::KEEP).changed() { cx.settings.set(FORGET, !keep) }
                        ui.add(egui::Label::new(RichText::new(if keep { "The key is kept in the password store of this computer." } else { "You paste the key again when the program was closed." }).font(small()).color(colors().muted)).wrap());
                        let ok = !busy && !self.key.trim().is_empty();
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if (controls::button_with(ui, Icon::Login, "Sign in", controls::Tone::Primary, ok, "Paste the key first").clicked() || enter) && ok {
                                // Out of the field, and out of what the field remembers for Ctrl+Z.
                                if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), r.id) { st.clear_undoer(); st.store(ui.ctx(), r.id) }
                                let key = std::mem::take(&mut self.key);
                                self.error = None;
                                self.jobs.start(Todo::SignIn(keep), cx.run("net", "unifi_sign_in", json!({ "key_secret": key.trim(), "remember": keep })));
                            }
                            if busy { states::busy(ui) }
                        });
                    });
                    ui.add_space(6.0);
                    if controls::link(ui, "Make a key on the UniFi page").on_hover_text(KEYS).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(KEYS)) }
                    ui.add(egui::Label::new(RichText::new("There: Settings, API Keys, Create New API Key. With \"Read Only\" you can look at everything; \"Read & Write\" also lets you restart and change things. UniFi shows the key only once.").font(small()).color(colors().muted)).wrap());
                });
            });
        });
    }
    fn house(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        let u = &list.unifi;
        let busy = self.jobs.any() || u.busy;
        let mut chosen = u.console.clone();
        controls::toolbar(ui, |ui| {
            if u.consoles.len() > 1 {
                let mut all: Vec<(String, &str)> = u.consoles.iter().map(|c| (c.0.clone(), c.1.as_str())).collect();
                if chosen.is_empty() { all.insert(0, (String::new(), "Choose the house")) }
                controls::choice(ui, "House", &mut chosen, &all, room::scaled(200.0));
            } else if let Some(c) = u.consoles.first() { ui.label(RichText::new(&c.1).font(body_medium()).color(colors().strong)); }
            if u.ready() && controls::button_with(ui, Icon::Refresh, "Read again", controls::Tone::Normal, !busy, "Reading...").clicked() { self.jobs.start(Todo::Read, cx.run("net", "unifi_devices", json!({ "console": u.console, "again": true }))) }
            if busy { states::busy(ui) }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if controls::button(ui, Icon::Logout, "Sign out").on_hover_text("Forgets the key on this computer").clicked() { self.jobs.start(Todo::SignOut, cx.run("net", "unifi_sign_out", json!({}))) }
                if u.at > 0 && u.ready() { room::help(ui, &format!("Read {}", ago(u.at))); }
            });
        });
        if chosen != u.console {
            let mut all = cx.settings.get(HOUSES).filter(|h| h.is_object()).cloned().unwrap_or(json!({}));
            all[list.job.as_str()] = json!(chosen);
            cx.settings.set(HOUSES, all);
        }
        if let Some(e) = &u.error { controls::padded(ui, |ui| states::note(ui, Icon::Error, e)) }
        if u.consoles.is_empty() { return controls::padded(ui, |ui| states::note(ui, Icon::Info, "This key has no UniFi console. Make the key with the account that owns the console.")) }
        if !u.ready() { return controls::padded(ui, |ui| states::note(ui, Icon::Info, "This key has several houses. Choose above which one you work on: only then the other pages show what UniFi knows.")) }
        if u.from[1].is_none() { if u.error.is_none() { states::loading(ui, "Asking UniFi...") } return }
        if u.gear.is_empty() { return controls::padded(ui, |ui| { controls::hint(ui, "This console has no devices."); }) }
        scroll(ui, "unifi", |ui| controls::padded(ui, |ui| for g in &u.gear {
            controls::card(ui, "", |ui| ui.horizontal(|ui| {
                kind_icon(&g.kind).show_with(ui, 18.0, if g.online { colors().ok } else { colors().faint });
                // The buttons first, so that a long name gives way.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Normal, g.online && !self.restart.busy(), if g.online { "Working..." } else { "UniFi does not reach it" });
                    if controls::named(r, &format!("Restart {}", g.name)).clicked() { self.restart.begin(cx, &u.console, g, None) }
                    if g.outlets > 0 && controls::named(controls::button(ui, Icon::Outlet, "Outlets"), &format!("Outlets of {}", g.name)).clicked() { *go = Some(Go::Tool("net.outlets")) }
                    if g.ports > 0 && g.kind != "access-point" && controls::named(controls::button(ui, Icon::Network, "Ports"), &format!("Ports of {}", g.name)).clicked() { *go = Some(Go::Switch(g.address.clone())) }
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 34.0), Layout::top_down(Align::LEFT), |ui| {
                        (ui.spacing_mut().item_spacing.y, ui.spacing_mut().interact_size.y) = (0.0, 16.0);
                        ui.add(egui::Label::new(RichText::new(&g.name).font(body_medium()).color(colors().strong)).truncate());
                        let more = [g.model.as_str(), g.address.as_str(), if g.online { "" } else { "Offline" }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   ");
                        ui.add(egui::Label::new(RichText::new(more).font(small()).color(colors().muted)).truncate());
                    });
                });
            }));
        }));
    }
}

/// The ports of one UniFi switch in the page "Switch ports". A click on one restarts what hangs on it.
pub fn ports(ui: &mut Ui, cx: &Cx, u: &Unifi, g: &Gear, restart: &mut Restart) {
    let r = cx.read("net", "unifi_ports", json!({ "console": u.console, "device": g.mac }));
    ui.horizontal(|ui| { 
        controls::heading(ui, "From UniFi");
        if r.busy || restart.busy() || restart.reads.any() { states::busy(ui) }
        else if controls::icon_button(ui, Icon::Refresh, "Read the ports again").clicked() { restart.reads.start((), cx.run("net", "unifi_devices", json!({ "console": u.console, "again": true }))) }
    });
    let Some(v) = r.value else { return match r.error { Some(e) if !r.busy => states::note(ui, Icon::Warning, &e.message), _ => { controls::hint(ui, "Asking UniFi..."); } } };
    if v["known"] == false { controls::hint(ui, s(&v, "says")); return }
    let all: Vec<&Value> = v["ports"].as_array().into_iter().flatten().collect();
    for p in all.iter().filter(|p| p["slow"] == true) { states::note(ui, Icon::Warning, &format!("{} only runs at {} Mb. Often a bad cable or plug; some devices have no faster port.", s(p, "label"), p["speed"])) }
    if all.iter().any(|p| p["can_restart"] == true) { controls::hint(ui, "Click a port to take its power away for a moment: what is plugged in there starts again. It asks first."); }
    ui.add_space(4.0);
    let tiles: Vec<crate::tools::Tile> = all.iter().map(|p| {
        let on: Vec<&str> = p["on"].as_array().into_iter().flatten().map(|o| s(o, "name")).collect();
        let what = if !on.is_empty() { on.join(", ") } else if p["up"] == false { p["last"].as_str().map_or("Nothing is plugged in".into(), |l| format!("No link. Seen there last: {l}")) } else { "What is plugged in is not known".into() };
        let watts = p["watts"].as_f64().map(|w| format!("\nTakes {} from the switch", kit::say::watts(w))).unwrap_or_default();
        let can = p["can_restart"] == true;
        crate::tools::Tile { name: s(p, "label").into(), up: p["up"].as_bool(), speed: p["speed"].as_u64(), slow: p["slow"] == true, more: format!("{what}{watts}{}", if can { "\nClick to restart its power" } else { "" }), can: can && !restart.busy() }
    }).collect();
    if let Some(n) = crate::tools::tiles_of(ui, &tiles).and_then(|i| all[i]["port"].as_u64()) { restart.begin(cx, &u.console, g, Some(n)) }
}

/// The outlets that UniFi has, for the page "Power outlets". They can only be looked at.
pub fn outlets(ui: &mut Ui, cx: &Cx, u: &Unifi) {
    let r = cx.read("net", "unifi_outlets", json!({ "console": u.console }));
    let Some(v) = r.value else { return match r.error { Some(e) if !r.busy => controls::padded(ui, |ui| states::note(ui, Icon::Error, &e.message)), _ => states::loading(ui, "Asking UniFi...") } };
    scroll(ui, "unifi outlets", |ui| controls::padded(ui, |ui| {
        controls::hint(ui, "This program can only look at these outlets. To switch one, use the UniFi page of the house.");
        for d in v["devices"].as_array().into_iter().flatten() {
            controls::heading(ui, s(d, "name"));
            for o in d["outlets"].as_array().into_iter().flatten() {
                let name = o["name"].as_str().map_or(format!("Outlet {}", o["outlet"]), str::to_string);
                let (says, ink) = match o["on"].as_bool() { Some(true) => ("On", colors().ok), Some(false) => ("Off", colors().muted), None => ("Not known", colors().muted) };
                ui.horizontal(|ui| {
                    Icon::Outlet.show_with(ui, 16.0, ink);
                    ui.label(RichText::new(o["outlet"].to_string()).font(small()).color(colors().muted));
                    ui.label(RichText::new(name).font(body_medium()).color(colors().strong));
                    ui.label(RichText::new(says).color(ink));
                    if let Some(w) = o["watts"].as_f64() { controls::hint(ui, &kit::say::watts(w)); }
                });
            }
        }
    }));
}
