//! The tools for things on site: power outlets, address reservations, the telephone test.
use crate::Go;
use crate::control4::steps;
use crate::list::{Device, List, ago, kind_icon};
use crate::room::{self, Chip, chips, scaled};
use crate::rows::{Rows, renew};
use area::{AreaError, Call, Cx, Jobs, Value, json};
use egui::{Align, Color32, CornerRadius, FontId, Key, Layout, RichText, Sense, Stroke, Ui, vec2};
use kit::theme::{body, body_medium, mono, semibold, small};
use kit::{Ask, Column, Icon, Table, colors, controls, menu, scroll, sizes, states};
use std::time::{Duration, Instant};

fn enter(ui: &Ui, r: &egui::Response) -> bool { r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) }
pub(crate) fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
/// The other devices of this sort, one click away, and the address of the one that was clicked.
/// `keep`: room for the line at the right.
fn others<'d>(ui: &mut Ui, icon: Icon, all: impl Iterator<Item = &'d Device>, keep: f32) -> Option<String> {
    let all: Vec<Chip> = all.map(|d| Chip { icon, text: d.label(), count: 0, on: false, ink: colors().accent, hint: d.ip.clone() }).collect();
    chips(ui, &all, usize::MAX, keep).map(|i| all[i].hint.clone())
}

/// User name and password for one device. Nothing is filled in or guessed.
#[derive(Default)]
struct SignIn { user: String, password: String, keep: bool, error: Option<String> }
impl SignIn {
    /// True when it should be tried.
    fn ui(&mut self, ui: &mut Ui, what: &str, busy: bool) -> bool {
        let mut go = false;
        ui.set_max_width(ui.available_width().min(420.0));
        controls::card(ui, &format!("Sign in to {what}"), |ui| {
            if let Some(e) = &self.error { states::note(ui, Icon::Error, e); ui.add_space(4.0); }
            let a = controls::row(ui, "User name", |ui| controls::named(controls::field(ui, &mut self.user, "", 0.0), "User name"));
            let b = controls::row(ui, "Password", |ui| controls::named(controls::password(ui, &mut self.password, "", 0.0), "Password"));
            controls::switch(ui, &mut self.keep, "Remember it on this computer");
            ui.add_space(4.0);
            let ok = !busy && !self.user.trim().is_empty() && !self.password.is_empty();
            ui.horizontal(|ui| { go = controls::button_with(ui, Icon::Unlock, "Sign in", controls::Tone::Primary, ok, "Type the user name and the password").clicked() || ok && (enter(ui, &a) || enter(ui, &b)); if busy { states::busy(ui) } });
        });
        if go { self.error = None }
        go
    }
    /// The device wants a sign-in, or the kept one is of no use now: then with the reason.
    fn wanted(&mut self, e: &AreaError) -> bool {
        if e.code == "sign_in_again" { self.error = Some(e.message.clone()) }
        matches!(e.code.as_str(), "sign_in_needed" | "sign_in_again")
    }
    fn args(&self, ip: &str) -> Value { json!({ "address": ip, "user": self.user, "password": self.password, "remember": self.keep }) }
}

// ---------------------------------------------------------------- power outlets

/// The WattBox itself, or who else tells of outlets.
#[derive(Clone, Copy, PartialEq)]
enum From { WattBox, Unifi, Ovrc }
enum Power { Read, SignIn, Set(i64, &'static str, String) }
#[derive(Default)]
pub struct Outlets {
    pub ip: String,
    now: Option<Value>,
    error: Option<String>,
    wants: bool,
    sign: SignIn,
    jobs: Jobs<Power>,
    ask: Option<Ask<(i64, &'static str, String)>>,
    /// Read again at these times, to see an outlet come back.
    again: Vec<Instant>,
    /// Outlets that were told to restart: off now, and soon on again.
    restarts: Vec<(i64, Instant)>,
    asked: String,
    /// Whose outlets are shown. Nothing: nobody chose.
    from: Option<From>,
    through: crate::through::Through,
}
impl Outlets {
    pub fn empty(&self) -> bool { self.now.is_none() && self.error.is_none() && !self.wants && matches!(self.from, None | Some(From::WattBox)) }
    pub fn to(&mut self, ip: &str) { if self.ip != ip { *self = Outlets { ip: ip.into(), ..Default::default() } } }
    fn read(&mut self, cx: &mut Cx) { self.asked = self.ip.clone(); self.jobs.start(Power::Read, cx.run("net", "outlets", json!({ "address": self.ip.trim() }))) }
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        for (t, r) in self.jobs.done() { match (t, r) {
            (Power::Read, Ok(v)) => {
                // Back when it is on again. One that stays off for a minute is just off.
                let some = !self.restarts.is_empty();
                self.restarts.retain(|(n, t)| t.elapsed() < Duration::from_secs(60) && !(t.elapsed() > Duration::from_secs(2) && v["outlets"].as_array().is_some_and(|o| o.iter().any(|o| o["outlet"] == *n && o["on"] == true))));
                if some && self.restarts.is_empty() { self.again.clear() }
                (self.now, self.error, self.wants) = (Some(v), None, false);
            }
            (Power::Read, Err(e)) if self.sign.wanted(&e) => (self.wants, self.error, self.now) = (true, None, None),
            (Power::Read, Err(e)) => self.error = Some(e.message),
            (Power::SignIn, Ok(v)) => { self.sign.password.clear(); crate::signed_in(cx, &v, self.sign.keep); self.read(cx) }
            (Power::SignIn, Err(e)) => self.sign.error = Some(e.message),
            (Power::Set(n, what, said), Ok(_)) => {
                cx.ok(said);
                let t = Instant::now();
                self.restarts.retain(|r| r.0 != n);
                if what == "restart" { self.restarts.push((n, t)) }
                self.again = [1, 4, 8, 15, 30, 61].into_iter().take(if what == "restart" { 6 } else { 1 }).map(|s| t + Duration::from_secs(s)).collect();
            }
            (Power::Set(..), Err(e)) => cx.error(&e),
        } }
        if let Some(((n, what, name), _)) = Ask::show(&mut self.ask, cx.ctx) {
            let said = match what { "restart" => format!("{name} is restarting"), "on" => format!("{name} is on"), _ => format!("{name} is off") };
            self.jobs.start(Power::Set(n, what, said), cx.run("net", "outlet_set", json!({ "address": self.ip.trim(), "outlet": n, "do": what, "confirm": true })));
        }
        let known: Vec<&Device> = list.here().filter(|d| d.kind == "outlet").collect();
        self.through.poll(cx);
        let (unifi, ovrc) = (list.unifi.gear.iter().any(|g| g.outlets > 0), ["WATTBOX", "SWITCH"].iter().any(|k| list.known.gear(k).next().is_some()));
        if unifi || ovrc {
            // Without a choice: a WattBox of this network, or else who knows outlets.
            let mut from = self.from.filter(|f| match f { From::WattBox => true, From::Unifi => unifi, From::Ovrc => ovrc }).unwrap_or(if known.is_empty() && self.ip.is_empty() { if unifi { From::Unifi } else { From::Ovrc } } else { From::WattBox });
            let all: Vec<(From, &str)> = [(From::WattBox, "WattBox"), (From::Unifi, "UniFi"), (From::Ovrc, "OvrC")].into_iter().filter(|f| match f.0 { From::WattBox => true, From::Unifi => unifi, From::Ovrc => ovrc }).collect();
            controls::toolbar(ui, |ui| { controls::segments(ui, &mut from, &all); });
            self.from = Some(from);
            match from { From::Unifi => return crate::unifi::outlets(ui, cx, &list.unifi), From::Ovrc => return self.through.sockets(ui, cx, list), From::WattBox => {} }
        } else { self.from = None }
        if self.ip.is_empty() && let Some(d) = known.first() { self.ip = d.ip.clone() }
        let busy = self.jobs.running(|t| matches!(t, Power::Read));
        // One that is on the network is read without a click. Nothing changes by that.
        if self.asked.is_empty() && known.iter().any(|d| d.ip == self.ip) { self.read(cx) }
        if let Some(t) = self.again.first() { if *t <= Instant::now() { self.again.remove(0); if !busy { self.read(cx) } } else { ui.ctx().request_repaint_after(Duration::from_millis(400)) } }
        let (mut read, mut below) = (false, None);
        controls::toolbar(ui, |ui| {
            let r = room::first(controls::field(ui, &mut self.ip, "Address of the WattBox", 180.0), &self.ip);
            if r.changed() { (self.now, self.error, self.wants) = (None, None, false) }
            let ok = !busy && !self.ip.trim().is_empty();
            read = controls::button_with(ui, Icon::Refresh, if self.now.is_some() { "Read again" } else { "Read" }, if self.now.is_some() || self.wants { controls::Tone::Normal } else { controls::Tone::Primary }, ok, "Type its address first").clicked() || enter(ui, &r) && ok;
            let now = self.ip.clone();
            // WattBoxes that only OvrC knows are read there: this computer may not reach them.
            if let Some(ip) = others(ui, Icon::Outlet, known.iter().copied().filter(|d| d.ip != now), if self.now.is_some() { 130.0 } else { 30.0 }) { self.ip = ip; (self.now, self.error, self.wants) = (None, None, false); read = true }
            if busy { states::busy(ui) }
            if let Some(v) = &self.now { let t = format!("Read {}", ago(v["at"].as_i64().unwrap_or(0))); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if !room::help(ui, &t) { below = Some(t) }); }
        });
        if let Some(t) = below { room::line(ui, None, &t) }
        if read { self.read(cx) }
        if let Some(e) = &self.error { let e = e.clone(); controls::padded(ui, |ui| { states::note(ui, Icon::Error, &e); ui.add_space(4.0); ways(ui, cx, list, &self.ip, go) }); }
        let away: Vec<&crate::known::There> = list.known.gear("WATTBOX").filter(|t| !known.iter().any(|d| crate::known::same_mac(&d.mac, &t.mac))).collect();
        if !away.is_empty() { controls::toolbar(ui, |ui| {
            Icon::Cloud.show_with(ui, 14.0, colors().info);
            controls::hint(ui, &format!("Only in OvrC: {}", away.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")));
            if controls::button(ui, Icon::Outlet, "Show its outlets").clicked() { self.from = Some(From::Ovrc) }
        }) }
        if self.wants { let busy = self.jobs.running(|t| matches!(t, Power::SignIn)); if controls::padded(ui, |ui| self.sign.ui(ui, "the WattBox", busy)) { self.jobs.start(Power::SignIn, cx.run("net", "outlet_sign_in", self.sign.args(self.ip.trim()))) } return }
        let Some(v) = &self.now else { if self.error.is_none() && !busy { let none = known.is_empty(); match crate::words::OUTLETS.fill(ui, if none { &[(Icon::Search, "Scan the network")] } else { &[] }) { Some(_) => *go = Some(Go::Scan), None => {} } } return };
        let mut want = None;
        scroll(ui, "outlets", |ui| controls::padded(ui, |ui| {
            let c = colors();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(if s(v, "name").is_empty() { "WattBox" } else { s(v, "name") }).font(FontId::new(sizes().font + 1.0, semibold())).color(c.strong));
                let n = |v: &Value, d: usize, u: &str| v.as_f64().map(|x| format!("{x:.d$} {u}"));
                for t in [Some(s(v, "model").to_string()), n(&v["power"]["watts"], 0, "W"), n(&v["power"]["amps"], 1, "A"), n(&v["power"]["volts"], 0, "V"), v["ups"]["charge"].as_i64().map(|x| format!("battery {x} %{}", v["ups"]["minutes"].as_i64().map_or(String::new(), |m| format!(", lasts {m} min"))))].into_iter().flatten().filter(|t| !t.is_empty()) { controls::hint(ui, &t); }
            });
            if v["ups"]["power_lost"] == true { states::note(ui, Icon::Warning, "The mains power is gone. Everything runs on the battery."); }
            if v["power"]["safe"] == false { states::note(ui, Icon::Warning, "The voltage is outside of the safe range."); }
            ui.add_space(4.0);
            for o in v["outlets"].as_array().into_iter().flatten() {
                let n = o["outlet"].as_i64().unwrap_or(0);
                let name = o["name"].as_str().map_or(format!("Outlet {n}"), str::to_string);
                let on = o["on"] == true;
                let restarts = self.restarts.iter().any(|r| r.0 == n);
                let free = || (true, String::new());
                if let Some(what) = socket(ui, ("outlet", n as usize), &n.to_string(), &name, Some(on), restarts, o["watts"].as_f64(), free(), free()) { want = Some((n, what, name)) }
            }
        }));
        if let Some((n, what, name)) = want {
            self.ask = Some(match what {
                "restart" => Ask::danger(format!("Restart {name}?"), format!("Outlet {n} loses power for a moment and then starts again by itself. Whatever is plugged in there stops meanwhile."), "Restart", (n, what, name)),
                "off" => Ask::danger(format!("Turn {name} off?"), format!("Outlet {n} loses power and stays off until somebody turns it on. If the network itself runs over this outlet, that is not possible from here any more."), "Turn off", (n, what, name)),
                _ => Ask::new(format!("Turn {name} on?"), format!("Outlet {n} gets power."), "Turn on", (n, what, name)),
            });
        }
    }
}

/// One line of something that gives power: what it is, how it is now, and its buttons. The answer is what somebody wants.
/// `switch` and `restart`: may it, and why not.
#[allow(clippy::too_many_arguments)]
pub(crate) fn socket(ui: &mut Ui, id: (&str, usize), number: &str, name: &str, on: Option<bool>, restarts: bool, watts: Option<f64>, switch: (bool, String), restart: (bool, String)) -> Option<&'static str> {
    let (c, mut want) = (colors(), None);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(760.0), sizes().control + 14.0), Sense::hover());
    ui.painter().rect(r, CornerRadius::same(6), c.raised, Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r.shrink2(vec2(12.0, 6.0))).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut u;
    let ink = if restarts { c.warn } else if on == Some(true) { c.ok } else { c.muted };
    Icon::Outlet.show_with(ui, 18.0, if on == Some(false) && !restarts { c.faint } else { ink });
    let cell = |ui: &mut Ui, w: f32, t: RichText| { ui.allocate_ui_with_layout(vec2(w, 26.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(w); ui.add(egui::Label::new(t).truncate()) }); };
    cell(ui, 22.0, RichText::new(number).font(small()).color(c.muted));
    let state = RichText::new(if restarts { "Restarting" } else { match on { Some(true) => "On", Some(false) => "Off", None => "Not known" } }).color(ink);
    let watts = RichText::new(watts.map_or("Not known".into(), kit::say::watts)).font(body()).color(c.muted);
    let room = r.width() - scaled(446.0);
    if room > 110.0 { cell(ui, room, RichText::new(name).font(body_medium()).color(c.strong)); cell(ui, scaled(70.0), state); cell(ui, scaled(72.0), watts); }
    else {
        // Little room: the state stands under the name.
        let w = r.width() - scaled(240.0);
        ui.allocate_ui_with_layout(vec2(w, 30.0), Layout::top_down(Align::LEFT), |ui| {
            (ui.spacing_mut().item_spacing, ui.spacing_mut().interact_size.y) = (vec2(8.0, 0.0), 14.0);
            ui.set_min_width(w);
            ui.add(egui::Label::new(RichText::new(name).font(body_medium()).color(c.strong)).truncate());
            ui.horizontal(|ui| { ui.label(state.font(small())); ui.label(watts.font(small())); });
        });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let off = on == Some(false);
        ui.push_id(id, |ui| menu::button(ui, Icon::More, "", |ui| {
            let mut item = |t: &str, to: &'static str| { let i = ui.add_enabled_ui(switch.0, |ui| menu::item(ui, Icon::Power, t, "")).inner; if !switch.1.is_empty() { i.clone().on_disabled_hover_text(&switch.1); } if i.clicked() { want = Some(to) } };
            if !off { item("Turn off...", "off") }
            if on != Some(true) { item("Turn on...", "on") }
        }));
        if restarts { states::busy(ui) }
        else if !off { if controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Normal, restart.0, &restart.1).on_hover_text(format!("Restart {name}")).clicked() { want = Some("restart") } }
        else if controls::button_with(ui, Icon::Power, "Turn on...", controls::Tone::Normal, switch.0, &switch.1).clicked() { want = Some("on") }
    });
    ui.ctx().accesskit_node_builder(ui.unique_id(), |b| b.set_label(format!("Outlet {number} {name}")));
    want
}

/// This device cannot be read here. What else there is for it.
fn ways(ui: &mut Ui, cx: &Cx, list: &List, ip: &str, go: &mut Option<Go>) {
    let Some(d) = list.at(ip.trim()) else { return };
    ui.horizontal(|ui| {
        if list.known.of(&d.mac).is_some() && controls::button(ui, Icon::Cloud, "Show it with OvrC").on_hover_text("OvrC has this one. Its outlets stand beside it, without a sign-in to the device").clicked() { *go = Some(Go::Device(d.id)) }
        if let Some(url) = crate::scan::page(d) && controls::button(ui, Icon::Jump, "Open its web page").on_hover_text(url).clicked() { cx.ctx.open_url(egui::OpenUrl::new_tab(url)) }
    });
}

// ---------------------------------------------------------------- fixed addresses

/// The device that should always get its address.
#[derive(Clone)]
pub struct Want { pub ip: String, pub mac: String, pub name: String }
enum Lease { Read, SignIn, Fix(Want, Option<String>), Free(String) }
enum Question { Plain(bool), Free(Call, String) }
#[derive(Default)]
pub struct Leases {
    router: String,
    now: Option<Value>,
    error: Option<String>,
    wants: bool,
    /// The user allowed a router without encryption.
    plain: bool,
    sign: SignIn,
    jobs: Jobs<Lease>,
    ask: Option<Ask<Question>>,
    table: Table,
    cols: Vec<&'static str>,
    want: Option<Want>,
    through: crate::through::Through,
    asked: String,
    /// The UniFi console that is asked in place of the router. Empty: the router.
    unifi: String,
}
const LEASES: &[&[Column]] = {
    const NAME: Column = Column::new("name", "Device", 180.0).grow();
    const IP: Column = Column::new("ip", "Address", 116.0);
    const FIXED: Column = Column::new("fixed", "Always this address", 150.0);
    const NOW: Column = Column::new("state", "Now", 140.0).grow();
    &[&[NAME, IP, Column::new("mac", "MAC address", 150.0), FIXED, NOW], &[NAME, IP, FIXED, NOW], &[NAME, IP, FIXED]]
};

impl Leases {
    pub fn empty(&self) -> bool { self.now.is_none() && self.error.is_none() && !self.wants }
    pub fn want(&mut self, w: Want) { self.want = Some(w); self.table.selected.clear() }
    fn read(&mut self, cx: &mut Cx) {
        if !self.unifi.is_empty() { self.asked = self.unifi.clone(); return self.jobs.start(Lease::Read, cx.run("net", "unifi_addresses", json!({ "console": self.unifi, "again": true }))) }
        self.asked = self.router.clone(); self.jobs.start(Lease::Read, cx.run("net", "leases", json!({ "router": self.router.trim(), "plain": self.plain })))
    }
    /// The ways to give an address and to take one away. `id`: the line of the router; UniFi goes by the MAC address.
    fn fixing(&self, w: &Want, ip: &str) -> Call {
        if !self.unifi.is_empty() { return Call::new("net", "unifi_address_fix", json!({ "console": self.unifi, "mac": w.mac, "address": ip, "confirm": true })) }
        Call::new("net", "lease_fix", json!({ "router": self.router.trim(), "mac": w.mac, "address": ip, "name": w.name, "plain": self.plain }))
    }
    fn freeing(&self, id: &str, mac: &str) -> Call {
        if !self.unifi.is_empty() { return Call::new("net", "unifi_address_free", json!({ "console": self.unifi, "mac": mac, "confirm": true })) }
        Call::new("net", "lease_free", json!({ "router": self.router.trim(), "id": id, "confirm": true, "plain": self.plain }))
    }
    fn refused(&mut self, e: AreaError, sign: bool) {
        if e.detail.as_ref().is_some_and(|d| d["confirm"] == "plain") { self.ask = Some(Ask::danger("Send the password readable?", format!("{} Use it anyway?", e.message), "Use it", Question::Plain(sign))) }
        else if sign { self.sign.error = Some(e.message) } else { self.error = Some(e.message) }
    }
    fn sign_in(&mut self, cx: &mut Cx) { let mut a = self.sign.args(self.router.trim()); a["plain"] = json!(self.plain); self.jobs.start(Lease::SignIn, cx.run("net", "router_sign_in", a)) }
    fn fix(&mut self, cx: &mut Cx, w: Want) {
        // What it had before, to take it back.
        let was = self.lines().iter().find(|l| l["fixed"] == true && s(l, "mac") == w.mac).map(|l| s(l, "ip").to_string());
        let c = self.fixing(&w, &w.ip);
        let j = cx.run("net", &c.op, c.args);
        self.jobs.start(Lease::Fix(w, was), j);
    }
    fn lines(&self) -> &[Value] { self.now.as_ref().and_then(|v| v["leases"].as_array()).map_or(&[], Vec::as_slice) }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        self.through.poll(cx);
        for (t, r) in self.jobs.done() { match (t, r) {
            (Lease::Read, Ok(v)) => (self.now, self.error, self.wants) = (Some(v), None, false),
            (Lease::Read, Err(e)) if self.sign.wanted(&e) => (self.wants, self.error, self.now) = (true, None, None),
            (Lease::Read, Err(e)) => { self.now = None; self.refused(e, false) }
            (Lease::SignIn, Ok(v)) => { self.sign.password.clear(); crate::signed_in(cx, &v, self.sign.keep); self.read(cx) }
            (Lease::SignIn, Err(e)) => self.refused(e, true),
            (Lease::Fix(w, was), Ok(v)) => {
                if v["already"] == true { cx.ok(format!("{} already had this reservation", w.name)) } else {
                    cx.ok(format!("{} always gets {} from now on", w.name, w.ip));
                    let back = match was { Some(ip) => self.fixing(&w, &ip), None => self.freeing(s(&v["lease"], "id"), &w.mac) };
                    cx.did(format!("reservation for {}", w.name), back, self.fixing(&w, &w.ip));
                }
                self.want = None;
                self.read(cx);
            }
            (Lease::Free(name), Ok(_)) => { cx.ok(format!("The reservation for {name} is gone")); self.read(cx) }
            (_, Err(e)) => cx.error(&e),
        } }
        match Ask::show(&mut self.ask, cx.ctx) {
            Some((Question::Plain(sign), _)) => { self.plain = true; if sign { self.sign_in(cx) } else { self.read(cx) } }
            Some((Question::Free(c, name), _)) => self.jobs.start(Lease::Free(name), cx.run("net", &c.op, c.args)),
            None => {}
        }
        let routers: Vec<&Device> = list.here().filter(|d| d.kind == "router").collect();
        let gate = |d: &&&Device| d.facts.get("role").is_some_and(|r| r.values().any(|v| v.contains("gateway")));
        if self.router.is_empty() && let Some(d) = routers.iter().find(gate).or(routers.first()) { self.router = d.ip.clone() }
        let busy = self.jobs.any();
        let uni = &list.unifi;
        let mut unifi = !self.unifi.is_empty();
        if uni.ready() {
            // Without a choice: UniFi, when it is the router of the house.
            if self.asked.is_empty() && list.at(&self.router).and_then(|d| uni.of(&d.mac)).is_some_and(|g| g.kind == "router") { unifi = true }
            controls::toolbar(ui, |ui| { ui.add_enabled_ui(!busy, |ui| controls::segments(ui, &mut unifi, &[(false, "Router"), (true, "UniFi")])); });
        } else { unifi = false }
        let console = if unifi { uni.console.clone() } else { String::new() };
        if console != self.unifi {
            (self.unifi, self.now, self.error, self.wants) = (console, None, None, false);
            self.table.selected.clear();
            if unifi || !self.router.is_empty() && !self.asked.is_empty() { self.read(cx) }
        }
        if self.asked.is_empty() && routers.iter().any(|d| d.ip == self.router) { self.read(cx) }
        let (mut read, mut below) = (false, None);
        if unifi { controls::toolbar(ui, |ui| {
            read = controls::button_with(ui, Icon::Refresh, "Read again", controls::Tone::Normal, !busy, "Reading...").clicked();
            if busy { states::busy(ui) }
            if let Some(v) = &self.now { let t = format!("{}, read {}", s(v, "model"), ago(v["at"].as_i64().unwrap_or(0))); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if !room::help(ui, &t) { below = Some(t) }); }
        }) } else { controls::toolbar(ui, |ui| {
            let r = room::first(controls::field(ui, &mut self.router, "Address of the router", 180.0), &self.router);
            if r.changed() { (self.now, self.error, self.wants, self.plain) = (None, None, false, false) }
            let ok = !busy && !self.router.trim().is_empty();
            read = controls::button_with(ui, Icon::Refresh, if self.now.is_some() { "Read again" } else { "Read" }, if self.now.is_some() || self.wants { controls::Tone::Normal } else { controls::Tone::Primary }, ok, "Type its address first").clicked() || enter(ui, &r) && ok;
            let now = self.router.clone();
            if let Some(ip) = others(ui, Icon::Hub, routers.iter().copied().filter(|d| d.ip != now), if self.now.as_ref().is_some_and(|v| v["kind"] == "mikrotik") { 260.0 } else { 30.0 }) { self.router = ip; (self.now, self.error, self.wants, self.plain) = (None, None, false, false); read = true }
            if busy { states::busy(ui) }
            if let Some(v) = self.now.as_ref().filter(|v| v["kind"] == "mikrotik") { let t = format!("{} {}, read {}", s(v, "model"), s(v, "version"), ago(v["at"].as_i64().unwrap_or(0))); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if !room::help(ui, &t) { below = Some(t) }); }
        }) }
        if let Some(t) = below { room::line(ui, None, &t) }
        if read { self.read(cx) }
        if let Some(e) = &self.error { let e = e.clone(); controls::padded(ui, |ui| states::note(ui, Icon::Error, &e)); }
        if self.wants { let busy = self.jobs.running(|t| matches!(t, Lease::SignIn)); if controls::padded(ui, |ui| self.sign.ui(ui, "the router", busy)) { self.sign_in(cx) } return }
        let mut fix = None;
        // One that OvrC has, and this program cannot sign in to, is asked and changed there.
        let theirs = self.now.as_ref().filter(|v| v["kind"] != "mikrotik" && v["kind"] != "unifi").and_then(|_| list.at(self.router.trim())).and_then(|d| list.known.of(&d.mac)).map(|t| t.id.clone());
        // The device it was opened for.
        if let Some(w) = self.want.clone().filter(|_| theirs.is_none()) {
            let can = self.now.as_ref().is_some_and(|v| v["kind"] == "mikrotik" || v["kind"] == "unifi");
            controls::padded(ui, |ui| controls::card(ui, "", |ui| ui.horizontal(|ui| {
                kind_icon(list.rows.iter().find(|d| d.mac == w.mac).map_or("", |d| d.kind.as_str())).show(ui);
                ui.label(RichText::new(&w.name).font(body_medium()).color(colors().strong));
                ui.label(RichText::new(format!("{}   {}", w.ip, w.mac)).font(mono()).color(colors().muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if controls::icon_button(ui, Icon::Close, "Not this one").clicked() { self.want = None }
                    if controls::icon_button(ui, Icon::Copy, "Copy the MAC address").clicked() { ui.ctx().copy_text(w.mac.clone()); kit::toast::ok(ui.ctx(), format!("Copied {}", w.mac)) }
                    if can && controls::button_with(ui, Icon::Lock, &format!("Always give it {}", w.ip), controls::Tone::Primary, !busy, "Working...").clicked() { fix = Some(w.clone()) }
                });
            })));
        }
        let Some(v) = &self.now else { if self.error.is_none() && !busy { let none = routers.is_empty(); if crate::words::LEASES.fill(ui, if none { &[(Icon::Search, "Scan the network")] } else { &[] }).is_some() { *go = Some(Go::Scan) } } if let Some(w) = fix { self.fix(cx, w) } return };
        if !s(v, "says").is_empty() { controls::padded(ui, |ui| states::note(ui, Icon::Info, s(v, "says"))) }
        if v["kind"] != "mikrotik" && v["kind"] != "unifi" {
            if let Some(id) = theirs && self.through.reservations(ui, cx, list, &id, &mut self.want) { return }
            controls::padded(ui, |ui| {
                let d = list.at(self.router.trim());
                let who = d.map(|d| crate::list::maker_model(&d.maker, &d.model)).filter(|m| m != "Maker not known").map_or("this router".to_string(), |m| format!("this router ({m})"));
                states::note(ui, Icon::Info, &format!("This program can read and write reservations only on a MikroTik router or with a UniFi sign-in, not on {who}. They are on its own web page, mostly under \"DHCP\" or \"LAN\"."));
                ui.add_space(6.0);
                if let Some(w) = &self.want {
                    controls::card(ui, "Type these two there", |ui| for (k, t) in [("MAC address", &w.mac), ("Address", &w.ip)] { controls::row(ui, k, |ui| { ui.horizontal(|ui| { controls::code(ui, t); if controls::button(ui, Icon::Copy, &format!("Copy {k}")).clicked() { ui.ctx().copy_text(t.clone()); kit::toast::ok(ui.ctx(), format!("Copied {t}")) } }); }) });
                    ui.add_space(6.0);
                } else { controls::hint(ui, "Right-click a device in the list and choose \"Always give it this address\": then its two numbers stand here to copy."); }
                ui.horizontal(|ui| {
                    if controls::primary(ui, Icon::Jump, "Open its web page").clicked() { cx.ctx.open_url(egui::OpenUrl::new_tab(s(v, "web"))) }
                    if d.is_some_and(|d| d.maker.contains("Ubiquiti")) && !list.unifi.signed_in && controls::button(ui, Icon::Login, "Sign in to UniFi").on_hover_text("Then the addresses of a UniFi console stand here").clicked() { *go = Some(Go::Tool("net.unifi")) }
                    if d.is_some_and(|d| list.known.of(&d.mac).is_some()) && controls::button(ui, Icon::Cloud, "Show it in OvrC").on_hover_text("From there its page opens from anywhere").clicked() { *go = Some(Go::OvrcHouse) }
                });
            });
            return;
        }
        let all = v["leases"].as_array().cloned().unwrap_or_default();
        let name = |l: &Value| [s(l, "note").to_string(), list.rows.iter().find(|d| !d.mac.is_empty() && d.mac == s(l, "mac")).map(Device::label).unwrap_or_default(), s(l, "name").to_string()].into_iter().find(|n| !n.is_empty()).unwrap_or("No name".into());
        let r = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(r);
        let pick = self.table.one().and_then(|i| all.get(i as usize)).cloned();
        let foot = egui::Rect::from_min_max(egui::pos2(r.left(), r.bottom() - sizes().control - 16.0), r.max);
        let mut top = ui.new_child(egui::UiBuilder::new().id_salt("leases").max_rect(egui::Rect::from_min_max(r.min, egui::pos2(r.right(), foot.top()))));
        let c = colors();
        let cols = Rows::fit(r.width(), LEASES);
        renew(&mut self.table, &mut self.cols, &cols);
        self.table.view(&cols, all.len(), |i| i as i64).icon(|i| if all[i]["fixed"] == true { (Icon::Lock, Some(c.ok)) } else { (Icon::Unlock, Some(c.muted)) })
            .text(|i, k| { let l = &all[i]; match cols[k].key { "name" => name(l).into(), "ip" => s(l, "ip").to_string().into(), "mac" => s(l, "mac").to_string().into(), "fixed" => if l["fixed"] == true { "Yes" } else { "No, it can change" }.into(), _ => if l["active"] == true { l["left"].as_u64().map_or("In use".into(), |t| format!("In use, {} left", lasts(t)).into()) } else { "Not in use".into() } } })
            .single().empty("The router has given out no address").show(&mut top);
        ui.painter().rect_filled(foot, 0, c.raised);
        ui.painter().hline(foot.x_range(), foot.top() + 0.5, Stroke::new(1.0, c.line));
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt("lease").max_rect(foot.shrink2(vec2(12.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
        match &pick {
            None => { controls::hint(&mut u, "Select a device to give it always the same address."); }
            Some(l) => {
                let n = name(l);
                u.label(RichText::new(&n).font(body_medium()).color(c.strong));
                if l["fixed"] == true { if controls::button_with(&mut u, Icon::Unlock, "Take the reservation away...", controls::Tone::Normal, !busy, "Working...").clicked() { self.ask = Some(Ask::danger("Take the reservation away?", format!("{n} may get another address than {} after this. The project would not find it there any more.", s(l, "ip")), "Take it away", Question::Free(self.freeing(s(l, "id"), s(l, "mac")), n))) } }
                else if controls::button_with(&mut u, Icon::Lock, &format!("Always give it {}", s(l, "ip")), controls::Tone::Primary, !busy, "Working...").clicked() { fix = Some(Want { ip: s(l, "ip").into(), mac: s(l, "mac").into(), name: n }) }
            }
        }
        if let Some(w) = fix { self.fix(cx, w) }
    }
}

// ---------------------------------------------------------------- telephone

#[derive(Default)]
pub struct Sip { server: String, user: String, password: String, tcp: bool, result: Option<Result<Value, String>>, jobs: Jobs<bool> }
impl Sip {
    fn start(&mut self, cx: &mut Cx, call: bool) {
        // "server:5080" is an address with its port.
        let (host, port) = match self.server.trim().rsplit_once(':') { Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.parse::<u16>().ok()), _ => (self.server.trim().to_string(), None) };
        let mut a = json!({ "server": host, "transport": if self.tcp { "tcp" } else { "udp" }, "user": self.user.trim(), "password": self.password });
        if let Some(p) = port { a["port"] = json!(p) }
        if !call { self.result = None }
        self.jobs.start(call, cx.run("net", if call { "sip_call_test" } else { "sip_test" }, a));
    }
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        for (_, r) in self.jobs.done() { self.result = Some(r.map_err(|e| e.message)) }
        let busy = self.jobs.any();
        let mut call = false;
        scroll(ui, "sip", |ui| controls::padded(ui, |ui| {
            ui.set_max_width(ui.available_width().min(640.0));
            let a = controls::row(ui, "Server", |ui| ui.horizontal(|ui| { let w = (ui.available_width() - scaled(110.0)).min(280.0); let r = room::first(controls::named(room::field(ui, &mut self.server, "sip.example.com or 192.168.1.5:5060", "Address", w), "Server"), &self.server); controls::segments(ui, &mut self.tcp, &[(false, "UDP"), (true, "TCP")]); r }).inner);
            let b = controls::row(ui, "User name", |ui| controls::named(controls::field(ui, &mut self.user, "Often the extension, like 201", ui.available_width().min(280.0)), "User name"));
            let p = controls::row(ui, "Password", |ui| controls::named(controls::password(ui, &mut self.password, "", ui.available_width().min(280.0)), "Password"));
            ui.add_space(4.0);
            let ok = !busy && !self.server.trim().is_empty();
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Phone, "Test the sign-in", controls::Tone::Primary, ok, "Type the server first").clicked() || ok && [&a, &b, &p].iter().any(|r| enter(ui, r)) { self.start(cx, false) }
                if busy { states::busy(ui); controls::hint(ui, "Asking the server..."); }
            });
            ui.add_space(8.0);
            match &self.result {
                None => {}
                Some(Err(e)) => states::note(ui, Icon::Error, e),
                Some(Ok(v)) => {
                    steps(ui, v);
                    let free = v["signed_in"].as_array().is_some_and(Vec::is_empty);
                    let made = v["steps"].as_array().into_iter().flatten().any(|s| s["what"] == "Test call");
                    if free && !made {
                        ui.add_space(8.0);
                        call = controls::button_with(ui, Icon::Phone, "Test a call, too", controls::Tone::Normal, !busy, "Working...").clicked();
                        controls::hint(ui, "This computer signs in for a minute, calls itself and hangs up. No phone rings.");
                    }
                }
            }
        }));
        if call { self.start(cx, true) }
    }
}

/// "9 min", "2 days".
fn lasts(s: u64) -> String {
    match s { 0..90 => format!("{s} s"), 90..5400 => format!("{} min", (s + 30) / 60), 5400..172_800 => format!("{} hours", (s + 1800) / 3600), _ => format!("{} days", (s + 43_200) / 86_400) }
}

/// A row of a list at the left: icon, name, a count.
pub fn nav_row(ui: &mut Ui, name: &str, icon: Icon, on: bool, count: usize) -> bool {
    let (c, z) = (colors(), sizes());
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), z.control + 6.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
    let b = r.shrink2(vec2(6.0, 1.0));
    if on { ui.painter().rect_filled(b, CornerRadius::same(5), c.accent_soft); ui.painter().rect_filled(egui::Rect::from_min_size(b.min + vec2(0.0, 7.0), vec2(3.0, b.height() - 14.0)), CornerRadius::same(2), c.accent); }
    else if resp.hovered() { ui.painter().rect_filled(b, CornerRadius::same(5), c.row_hover); }
    icon.paint(ui.painter(), egui::pos2(b.left() + 20.0, b.center().y), z.icon, if on { c.accent_hover } else { c.muted });
    let font = if on { FontId::new(z.font, kit::theme::medium()) } else { body() };
    let room = b.width() - 46.0 - if count > 0 { 26.0 } else { 0.0 };
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), font, if on { c.strong } else { c.text });
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(b.left() + 38.0, b.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    if count > 0 { ui.painter().text(egui::pos2(b.right() - 10.0, b.center().y), egui::Align2::RIGHT_CENTER, count.to_string(), small(), if on { c.text } else { c.muted }); }
    ui.add_space(-ui.spacing().item_spacing.y + 1.0);
    resp.clicked()
}
