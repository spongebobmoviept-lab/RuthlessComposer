//! The page Network of a location: which device always gets the same address, what the router hands out and lets through, and what the hub looks
//! at. And the own address of one device. What stands here is read; each change is a window with what is filled in (`gear::Edit`), then a question
//! of the engine, which sends the whole piece back with one thing changed and keeps the old one.
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::shapes::{Kept, Row, trouble};
use crate::list::ago;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::net::Ipv4Addr;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Fixed { pub router: Option<Router>, pub known: bool, pub reservations: Vec<One>, pub can_go_back: bool, pub says: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Router { pub id: String, pub name: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct One { pub name: String, pub address: String, pub mac: String, pub on: Option<bool>, /** The name OvrC has for the device. */ pub device_name: String, /** The address it has right now. */ pub has_now: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Rules { pub networks: Option<Vec<Net>>, pub vlans: Option<Vec<Vlan>>, pub firewall: Option<Vec<Switch>>, pub open_to_one: String, pub forwards: Option<Vec<Forward>>, pub protocols: Vec<String>, pub internet: Option<Vec<Line>>, pub auto_restart: Option<Clock>, pub can_go_back: Vec<String> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Net { pub network: String, pub name: String, pub router: String, pub mask: String, pub hands_out: bool, pub from: String, pub to: String, pub own_dns: bool, pub dns: Vec<String> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Vlan { pub vlan: i64, pub name: String, pub routing: Option<bool> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Switch { pub what: String, pub name: String, pub on: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Forward { pub name: String, pub on: Option<bool>, pub address: String, pub port: i64, pub port_to: Option<i64>, pub inside: Option<i64>, pub protocol: String, /** A device asked the router for it. */ pub by_itself: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Line { pub how: String, pub address: String, pub mask: String, pub gateway: String, pub dns: Vec<String>, pub can_change: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Clock { pub on: bool, pub time: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Hub { pub load: Option<f64>, pub memory: Option<f64>, pub searched: i64, pub ports: Option<Vec<Port>>, pub vlans: Option<Vec<Seen>>, pub filter: Option<Filter>, pub clocks: Option<Vec<Often>>, pub auto_claim: Option<bool>, pub can_go_back: Vec<String>, pub hub: Router }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Port { pub name: String, pub port: i64, pub protocol: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Seen { pub vlan: i64, pub address: String, pub mask: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Filter { pub on: bool, pub level: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Often { pub what: String, pub name: String, pub every: i64, pub every_says: String, pub by_name: String, pub may: Vec<i64> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Own { pub known: bool, pub networks: Vec<Card>, pub clock: Option<Zone>, pub can_go_back: bool, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Card { pub dhcp: Option<bool>, pub address: String, pub mask: String, pub gateway: String, pub dns: Vec<String> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Zone { pub zone: String, pub time: String }

// ------------------------------------------------------------------- what is filled in

/// An address with what belongs to it, or the one the network gives.
#[derive(Clone, Default, PartialEq)]
pub struct Address { pub dhcp: bool, pub address: String, pub mask: String, pub gateway: String, pub dns1: String, pub dns2: String }
impl Address {
    fn of(dhcp: bool, address: &str, mask: &str, gateway: &str, dns: &[String]) -> Address { let d = |i: usize| dns.get(i).cloned().unwrap_or_default(); Address { dhcp, address: address.into(), mask: mask.into(), gateway: gateway.into(), dns1: d(0), dns2: d(1) } }
    fn why_not(&self) -> Option<String> {
        if !self.dhcp { for (t, n) in [(&self.address, "The address"), (&self.mask, "The mask"), (&self.gateway, "The gateway")] { if let Some(w) = no_ip(t, n) { return Some(w) } } }
        [&self.dns1, &self.dns2].into_iter().filter(|d| !d.trim().is_empty()).find_map(|d| no_ip(d, "The DNS server"))
    }
    fn call(&self, a: &mut Value) {
        a["dhcp"] = json!(self.dhcp);
        if !self.dhcp { (a["address"], a["mask"], a["gateway"]) = (json!(self.address.trim()), json!(self.mask.trim()), json!(self.gateway.trim())) }
        for (k, d) in [("dns1", &self.dns1), ("dns2", &self.dns2)] { if !d.trim().is_empty() { a[k] = json!(d.trim()) } }
    }
    fn ui(&mut self, ui: &mut Ui, by: &str) {
        controls::switch(ui, &mut self.dhcp, by);
        if !self.dhcp { for (n, t) in [("Address", &mut self.address), ("Mask", &mut self.mask), ("Gateway", &mut self.gateway)] { line(ui, n, t, "192.168.1.20") } }
        for (n, t) in [("DNS server", &mut self.dns1), ("Second DNS server", &mut self.dns2)] { line(ui, n, t, if self.dhcp { "Empty: it is told" } else { "" }) }
    }
}
/// `key`: where the answer stands, a device or the location.
#[derive(Clone, PartialEq)]
pub struct Form { pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    Reserve { location: String, mac: String, name: String, address: String, /** It is this device, and no other. */ set: bool, /** What stood there. */ was: (String, String) },
    Range { router: String, network: String, label: String, from: String, to: String },
    Dns { router: String, network: String, label: String, own: bool, dns1: String, dns2: String },
    Vlan { router: String, vlan: i64, was: (String, bool), name: String, routing: bool },
    Forward { router: String, name: String, address: String, port: String, port_to: String, inside: String, protocol: String, protocols: Vec<String> },
    Internet { router: String, line: usize, to: Address },
    Own { device: String, name: String, to: Address },
    /// The router's own page from the internet.
    Remote { router: String, port: String },
    WatchPort { location: String, name: String, port: String, protocol: String },
    WatchVlan { location: String, vlan: String, address: String, mask: String },
    Often { location: String, what: String, name: String, was: i64, every: i64, may: Vec<i64> },
    Filter { location: String, was: (bool, String), on: bool, level: String },
}
fn no_ip(t: &str, what: &str) -> Option<String> { t.trim().parse::<Ipv4Addr>().is_err().then(|| format!("{what} has to look like 192.168.1.20")) }
fn no_port(t: &str) -> Option<String> { (!t.trim().parse::<u16>().is_ok_and(|p| p > 0)).then(|| "A port is a number from 1 to 65535".into()) }
fn no_name(t: &str) -> Option<String> { if t.trim().is_empty() { Some("It needs a name".into()) } else { (t.trim().chars().count() > 64).then(|| "A name has at most 64 characters".into()) } }
const SAME: &str = "Nothing is different yet";

impl Form {
    pub fn title(&self) -> &'static str {
        match &self.what { What::Reserve { .. } => "Always the same address", What::Range { .. } => "Which addresses the router hands out", What::Dns { .. } => "Who answers the questions for names", What::Vlan { .. } => "Change the VLAN", What::Forward { .. } => "Open a port from the internet", What::Internet { .. } => "The line to the internet", What::Own { .. } => "The address of the device itself", What::Remote { .. } => "The router's page from the internet", What::WatchPort { .. } => "One more port to look at", What::WatchVlan { .. } => "One more network to look into", What::Often { .. } => "How often", What::Filter { .. } => "Content filter" }
    }
    pub fn why_not(&self) -> Option<String> {
        match &self.what {
            What::Reserve { mac, name, address, was, .. } => {
                if mac.chars().filter(char::is_ascii_hexdigit).count() != 12 { return Some("A MAC address has 12 letters and digits".into()) }
                no_name(name).or_else(|| no_ip(address, "The address")).or_else(|| (was.0 == name.trim() && was.1 == address.trim()).then(|| SAME.into()))
            }
            What::Range { from, to, .. } => no_ip(from, "The first address").or_else(|| no_ip(to, "The last address")),
            What::Dns { own, dns1, dns2, .. } => if *own { None } else { no_ip(dns1, "The DNS server").or_else(|| if dns2.trim().is_empty() { None } else { no_ip(dns2, "The second DNS server") }) },
            What::Vlan { was, name, routing, .. } => no_name(name).or_else(|| (was.0 == name.trim() && was.1 == *routing).then(|| SAME.into())),
            What::Forward { name, address, port, port_to, inside, .. } => no_name(name).or_else(|| no_ip(address, "The address")).or_else(|| no_port(port)).or_else(|| [port_to, inside].into_iter().filter(|p| !p.trim().is_empty()).find_map(|p| no_port(p))),
            What::Internet { to, .. } => to.why_not().or_else(|| (!to.dhcp && to.dns1.trim().is_empty()).then(|| "With a fixed address the router needs a DNS server".into())),
            What::Own { to, .. } => to.why_not(),
            What::Remote { port, .. } => no_port(port),
            What::WatchPort { name, port, .. } => no_name(name).or_else(|| no_port(port)),
            What::WatchVlan { vlan, address, mask, .. } => if !vlan.trim().parse::<i64>().is_ok_and(|v| (2..=4094).contains(&v)) { Some("The number of a VLAN is 2 to 4094".into()) } else { no_ip(address, "The address").or_else(|| no_ip(mask, "The mask")) },
            What::Often { was, every, .. } => (was == every).then(|| SAME.into()),
            What::Filter { was, on, level, .. } => (was.0 == *on && (!*on || was.1 == *level)).then(|| SAME.into()),
        }
    }
    pub fn call(&self) -> (&'static str, Value) {
        let n = |t: &str| t.trim().parse::<i64>().unwrap_or(0);
        match &self.what {
            What::Reserve { location, mac, name, address, .. } => ("reserve", json!({ "location": location, "mac": mac.trim(), "address": address.trim(), "name": name.trim() })),
            What::Range { router, network, from, to, .. } => ("range_change", json!({ "device": router, "network": network, "from": from.trim(), "to": to.trim() })),
            What::Dns { router, network, own, dns1, dns2, .. } => { let mut a = json!({ "device": router, "network": network }); if !own { for (k, d) in [("dns1", dns1), ("dns2", dns2)] { if !d.trim().is_empty() { a[k] = json!(d.trim()) } } } ("range_change", a) }
            What::Vlan { router, vlan, was, name, routing } => { let mut a = json!({ "device": router, "vlan": vlan }); if was.0 != name.trim() { a["name"] = json!(name.trim()) } if was.1 != *routing { a["routing"] = json!(routing) } ("vlan_change", a) }
            What::Forward { router, name, address, port, port_to, inside, protocol, .. } => { let mut a = json!({ "device": router, "do": "add", "name": name.trim(), "address": address.trim(), "port": n(port), "protocol": protocol }); for (k, t) in [("port_to", port_to), ("inside", inside)] { if !t.trim().is_empty() { a[k] = json!(n(t)) } } ("forward_change", a) }
            What::Internet { router, line, to } => { let mut a = json!({ "device": router, "line": line + 1 }); to.call(&mut a); ("internet_change", a) }
            What::Own { device, to, .. } => { let mut a = json!({ "device": device }); to.call(&mut a); ("address_change", a) }
            What::Remote { router, port } => ("firewall_change", json!({ "device": router, "what": "remoteManagement", "on": true, "port": n(port) })),
            What::WatchPort { location, name, port, protocol } => ("hub_watch", json!({ "location": location, "name": name.trim(), "port": n(port), "protocol": protocol })),
            What::WatchVlan { location, vlan, address, mask } => ("hub_watch", json!({ "location": location, "vlan": n(vlan), "address": address.trim(), "mask": mask.trim() })),
            What::Often { location, what, every, .. } => ("hub_clock", json!({ "location": location, "what": what, "every": every })),
            What::Filter { location, on, level, .. } => ("filter_change", if *on { json!({ "location": location, "on": true, "level": level }) } else { json!({ "location": location, "on": false }) }),
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        let help = |ui: &mut Ui, t: &str| { ui.add(egui::Label::new(t).wrap()); };
        match &mut self.what {
            What::Reserve { mac, name, address, set, was, .. } => {
                help(ui, "The router then always gives this device the same address. On the device itself nothing is changed, and it can be taken back.");
                line(ui, "Name", name, "Printer in the office");
                if *set { controls::hint(ui, &format!("MAC address {mac}")); } else { line(ui, "MAC address", mac, "00:0F:FF:12:34:56") }
                line(ui, "Address", address, "192.168.1.20");
                if !was.1.is_empty() && was.1 != address.trim() { controls::hint(ui, "It takes another address the next time it asks: restart it afterwards."); }
            }
            What::Range { label, from, to, .. } => { controls::hint(ui, label); help(ui, "New devices get one of these. Leave room beside them for the fixed addresses."); line(ui, "First address", from, ""); line(ui, "Last address", to, "") }
            What::Dns { label, own, dns1, dns2, .. } => { controls::hint(ui, label); controls::switch(ui, own, "The router answers itself"); if !*own { line(ui, "DNS server", dns1, "1.1.1.1"); line(ui, "Second DNS server", dns2, "") } }
            What::Vlan { vlan, name, routing, .. } => { controls::hint(ui, &format!("VLAN {vlan}")); line(ui, "Name", name, ""); controls::switch(ui, routing, "Its devices reach the other networks"); controls::hint(ui, "Off keeps guests away from the house. A controller has to reach its devices, so between those it stays on."); }
            What::Forward { name, address, port, port_to, inside, protocol, protocols, .. } => {
                states::note(ui, Icon::Warning, "Everybody on the internet reaches the device there. OvrC and Control4 need no open port.");
                line(ui, "Name", name, "Recorder"); line(ui, "Send it to", address, "192.168.1.20"); line(ui, "Port", port, "8000"); line(ui, "Last port, for several", port_to, ""); line(ui, "Port on the device, when it is another", inside, "");
                let all: Vec<(String, &str)> = protocols.iter().map(|p| (p.clone(), p.as_str())).collect();
                controls::row(ui, "Protocol", |ui| controls::choice(ui, "Protocol", protocol, &all, 160.0));
            }
            What::Internet { to, .. } => { states::note(ui, Icon::Warning, "A wrong value cuts the house off, and nobody can put it back from afar. Take the values from the provider's own paper."); to.ui(ui, "The provider gives the address") }
            What::Own { name, to, .. } => { controls::hint(ui, name); states::note(ui, Icon::Warning, "A wrong value loses the device until somebody goes there. A fixed address in the router is safer, and does the same."); to.ui(ui, "The router gives the address") }
            What::Remote { port, .. } => { states::note(ui, Icon::Warning, "Everybody on the internet then sees the sign-in of the router. Through OvrC you reach that page without this."); line(ui, "Port", port, "7000") }
            What::WatchPort { name, port, protocol, .. } => { help(ui, "The hub looks on every device whether something answers there, so that its page can be opened from afar."); line(ui, "Name", name, "Recorder"); line(ui, "Port", port, "8443"); let all = ["HTTP", "HTTPS", "SSH", "TELNET", "RAW"].map(|p| (p.to_string(), p)); controls::row(ui, "Protocol", |ui| controls::choice(ui, "Protocol", protocol, &all, 160.0)); }
            What::WatchVlan { vlan, address, mask, .. } => { help(ui, "The hub gets an address in that network and then sees the devices there. It restarts for this."); line(ui, "Number of the VLAN", vlan, "20"); line(ui, "Address of the hub there", address, "192.168.20.5"); line(ui, "Mask", mask, "255.255.255.0") }
            What::Often { name, every, may, .. } => { controls::hint(ui, name); let all: Vec<(i64, String)> = may.iter().map(|m| (*m, often(*m))).collect(); let all: Vec<(i64, &str)> = all.iter().map(|(m, t)| (*m, t.as_str())).collect(); controls::row(ui, "How often", |ui| controls::choice(ui, "How often", every, &all, 200.0)); }
            What::Filter { on, level, .. } => { help(ui, "For everything in the house. It only works with a router of OvrC that can do it."); controls::switch(ui, on, "Filter what is opened"); if *on { let all = [("BASIC", "Basic"), ("LIGHT", "Light"), ("MEDIUM", "Medium"), ("STRICT", "Strict")].map(|(k, t)| (k.to_string(), t)); controls::row(ui, "Level", |ui| controls::choice(ui, "Level", level, &all, 160.0)); } }
        }
    }
}
fn often(s: i64) -> String { match s / 3600 { 1 => "Every hour".into(), 24 => "Once a day".into(), n => format!("Every {n} hours") } }
fn line(ui: &mut Ui, label: &str, t: &mut String, hint: &str) { ui.label(label); controls::named(controls::field(ui, t, hint, 0.0), label); }
/// "Always give it this address...", from anywhere a device is known.
pub fn reserve(key: &str, location: &str, d: &Row) -> Act { Act::Edit(Edit::Net(Form { key: key.into(), what: What::Reserve { location: location.into(), mac: d.mac.clone(), name: d.label().chars().take(64).collect(), address: d.address.clone(), set: true, was: Default::default() } })) }

// ------------------------------------------------------------------- what is read

enum Todo { Fixed(String), Rules(String), Hub(String), Own(String) }
#[derive(Default)]
pub struct Network { jobs: Jobs<Todo>, location: String, fixed: Kept<Fixed>, rules: Kept<Rules>, hub: Kept<Hub>, device: String, own: Kept<Own>, own_open: bool }
impl Network {
    pub fn again(&mut self) { (self.fixed.again(), self.rules.again(), self.hub.again(), self.own.again()); }
    pub fn work(&mut self) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            match todo {
                Todo::Fixed(l) => if self.location == l { self.fixed.take(r) },
                Todo::Rules(l) => if self.location == l { self.rules.take(r) },
                Todo::Hub(l) => if self.location == l { self.hub.take(r) },
                Todo::Own(d) => if self.device == d { self.own.take(r) },
            }
        }
        None
    }
    fn want(&mut self, cx: &Cx, l: &str) {
        if self.location != l { (self.location, self.fixed, self.rules, self.hub) = (l.into(), Kept::default(), Kept::default(), Kept::default()) }
        let of = |a| super::args(json!({ "location": l }), a);
        if let Some(a) = self.fixed.due(OLD) { self.jobs.start(Todo::Fixed(l.into()), cx.run("ovrc", "reservations", of(a))) }
        if let Some(r) = self.fixed.now.as_ref().and_then(|f| f.router.as_ref()).map(|r| r.id.clone()) && let Some(a) = self.rules.due(OLD) { self.jobs.start(Todo::Rules(l.into()), cx.run("ovrc", "router", super::args(json!({ "device": r }), a))) }
        if let Some(a) = self.hub.due(OLD) { self.jobs.start(Todo::Hub(l.into()), cx.run("ovrc", "hub_care", of(a))) }
    }
    /// The own settings of the device at the right: read when somebody opens them.
    pub fn want_device(&mut self, cx: &Cx, d: &str) {
        if self.device != d { (self.device, self.own, self.own_open) = (d.into(), Kept::default(), false) }
        if self.own_open && let Some(a) = self.own.due(OLD) { self.jobs.start(Todo::Own(d.into()), cx.run("ovrc", "device_net", super::args(json!({ "device": d }), a))) }
    }
    pub fn toggle_own(&mut self) { self.own_open ^= true }
    pub fn own_part(&self, ui: &mut Ui, d: &Row, on: bool, wait: &str) -> Option<Act> {
        let mut act = None;
        ui.add_space(6.0);
        if controls::link(ui, if self.own_open { "Hide its own network settings" } else { "Its own network settings" }).clicked() { act = Some(Act::Own) }
        if !self.own_open { return act }
        let Some(o) = &self.own.now else { if waiting(ui, &self.own, "Asking the device...") { act = Some(Act::OwnAgain) } return act };
        if !o.known { states::note(ui, Icon::Info, &o.says); return act }
        if let Some(n) = o.networks.first() {
            controls::row(ui, "Address", |ui| controls::value(ui, &format!("{}{}", n.address, match n.dhcp { Some(true) => ", given by the router", Some(false) => ", set on the device", None => "" })));
            for (t, v) in [("Mask", n.mask.clone()), ("Gateway", n.gateway.clone()), ("DNS", dns(&n.dns))] { if !v.is_empty() { controls::row(ui, t, |ui| controls::value(ui, &v)); } }
            if let Some(z) = &o.clock { controls::row(ui, "Clock", |ui| controls::value(ui, &[z.time.as_str(), &z.zone].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "))); }
            ui.horizontal_wrapped(|ui| {
                if controls::button_with(ui, Icon::Edit, "Change its own address...", controls::Tone::Normal, on, wait).clicked() { act = Some(edit(&d.id, What::Own { device: d.id.clone(), name: d.label().into(), to: Address::of(n.dhcp != Some(false), &n.address, &n.mask, &n.gateway, &n.dns.iter().filter(|d| !d.is_empty()).cloned().collect::<Vec<_>>()) })) }
                if o.can_go_back && controls::button_with(ui, Icon::Undo, "Its address as before...", controls::Tone::Normal, on, wait).clicked() { act = Some(ask(&d.id, "network_back", json!({ "device": d.id, "what": "address" }))) }
            });
        }
        act
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<Act> {
        self.want(cx, l);
        let mut act = None;
        let mut again = [false; 3];
        let c = colors();
        scroll(ui, "ovrc network", |ui| controls::padded(ui, |ui| {
            if let Some((_, s)) = said.filter(|s| s.0 == l) { s.ui(ui); ui.add_space(4.0); }
            let button = |ui: &mut Ui, icon, t: &str, name: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, on, wait), if name.is_empty() { t } else { name }).clicked();
            controls::card(ui, "Always the same address", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add(egui::Label::new("What a driver finds by its address has to keep it. The router does that, and the device stays as it is.").wrap());
                let Some(f) = &self.fixed.now else { again[0] = waiting(ui, &self.fixed, "Asking the router..."); return };
                ui.add(egui::Label::new(&f.says).wrap());
                if f.router.is_none() || !f.known { return }
                for x in &f.reservations {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(if x.name.is_empty() { &x.device_name } else { &x.name }).font(body_medium()).color(c.strong));
                        ui.label(&x.address);
                        controls::hint(ui, &x.mac);
                        if x.on == Some(false) { controls::badge(ui, "Off", c.grey); }
                        if !x.has_now.is_empty() && x.has_now != x.address { controls::badge(ui, &format!("Has {} right now", x.has_now), c.warn).on_hover_text("It takes the other one when it asks the next time. Restart it"); }
                        if button(ui, Icon::Edit, "Change...", &format!("Change the address of {}...", x.name)) { act = Some(edit(l, What::Reserve { location: l.into(), mac: x.mac.clone(), name: x.name.clone(), address: x.address.clone(), set: true, was: (x.name.clone(), x.address.clone()) })) }
                        if button(ui, Icon::Remove, "Remove...", &format!("Remove the address of {}...", x.name)) { act = Some(ask(l, "reserve", json!({ "location": l, "mac": x.mac, "remove": true }))) }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if button(ui, Icon::Add, "Add one...", "Add a fixed address...") { act = Some(edit(l, What::Reserve { location: l.into(), mac: String::new(), name: String::new(), address: String::new(), set: false, was: Default::default() })) }
                    if f.can_go_back && let Some(r) = &f.router && button(ui, Icon::Undo, "As before...", "Fixed addresses as before...") { act = Some(ask(l, "reservations_back", json!({ "device": r.id }))) }
                });
                controls::hint(ui, "For a device in the list: open it under Devices, \"Always give it this address...\".");
            });
            if let Some(r) = self.fixed.now.as_ref().and_then(|f| f.router.as_ref()) {
                match &self.rules.now { None => { ui.add_space(8.0); again[1] = waiting(ui, &self.rules, "Reading the settings of the router...") } Some(k) => if let Some(a) = k.ui(ui, l, r, &button) { act = Some(a) } }
            }
            ui.add_space(8.0);
            controls::card(ui, "The hub", |ui| match &self.hub.now { None => again[2] = waiting(ui, &self.hub, "Asking the hub..."), Some(h) => if let Some(a) = h.ui(ui, l, &button) { act = Some(a) } });
        }));
        if again[0] { self.fixed.again() }
        if again[1] { self.rules.again() }
        if again[2] { self.hub.again() }
        act
    }
}
type Press<'a> = &'a dyn Fn(&mut Ui, Icon, &str, &str) -> bool;
fn edit(key: &str, what: What) -> Act { Act::Edit(Edit::Net(Form { key: key.into(), what })) }
fn dns(all: &[String]) -> String { all.iter().filter(|d| !d.is_empty()).cloned().collect::<Vec<_>>().join(", ") }
/// Nothing is there yet: still reading, or why not. True: try again.
fn waiting<T: serde::de::DeserializeOwned>(ui: &mut Ui, k: &Kept<T>, text: &str) -> bool {
    match &k.error {
        Some(e) if !k.busy() => { let (t, x) = trouble(e); states::note(ui, Icon::Warning, &format!("{t}. {x}")); controls::button(ui, Icon::Refresh, "Try again").clicked() }
        _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, text); }); false }
    }
}

impl Rules {
    fn ui(&self, ui: &mut Ui, l: &str, r: &Router, button: Press) -> Option<Act> {
        let mut act = None;
        let c = colors();
        // The way back of a piece stands on its own card.
        let back = |ui: &mut Ui, what: &str, name: &str| (self.can_go_back.iter().any(|x| x == what) && button(ui, Icon::Undo, "As before...", &format!("{name} as before..."))).then(|| ask(l, "network_back", json!({ "device": r.id, "what": what })));
        const NOT: &str = "OvrC does not show this for this router.";
        let title = |ui: &mut Ui, t: &str| { ui.spacing_mut().item_spacing.y = 4.0; controls::hint(ui, t); };
        ui.add_space(8.0);
        controls::card(ui, "Which addresses the router hands out", |ui| {
            title(ui, "Every device that is not told otherwise gets one of these.");
            let Some(all) = &self.networks else { controls::hint(ui, NOT); return };
            for n in all {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&n.name).font(body_medium()).color(c.strong));
                    ui.label(if n.hands_out { format!("{} to {}", n.from, n.to) } else { "Hands out none".into() });
                    controls::hint(ui, &format!("Router {}, mask {}{}", n.router, n.mask, if n.hands_out { if n.own_dns { ", answers the questions for names itself".into() } else { format!(", DNS {}", dns(&n.dns)) } } else { String::new() }));
                    if !n.hands_out { return }
                    if button(ui, Icon::Edit, "Addresses...", &format!("Change the addresses of {}...", n.name)) { act = Some(edit(l, What::Range { router: r.id.clone(), network: n.network.clone(), label: n.name.clone(), from: n.from.clone(), to: n.to.clone() })) }
                    if button(ui, Icon::Edit, "DNS...", &format!("Change the DNS of {}...", n.name)) { act = Some(edit(l, What::Dns { router: r.id.clone(), network: n.network.clone(), label: n.name.clone(), own: n.own_dns, dns1: n.dns.first().cloned().unwrap_or_default(), dns2: n.dns.get(1).cloned().unwrap_or_default() })) }
                });
            }
            if let Some(a) = back(ui, "ranges", "Addresses") { act = Some(a) }
        });
        ui.add_space(8.0);
        controls::card(ui, "VLANs", |ui| {
            title(ui, "Networks beside each other, like one for guests. A new one, and which port is in which, still go over the router's own page.");
            let Some(all) = &self.vlans else { controls::hint(ui, NOT); return };
            for v in all {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{} {}", v.vlan, v.name)).font(body_medium()).color(c.strong));
                    if let Some(on) = v.routing { controls::hint(ui, if on { "Its devices reach the other networks" } else { "Its devices stay among themselves" }); }
                    if button(ui, Icon::Edit, "Change...", &format!("Change VLAN {}...", v.vlan)) { act = Some(edit(l, What::Vlan { router: r.id.clone(), vlan: v.vlan, was: (v.name.clone(), v.routing == Some(true)), name: v.name.clone(), routing: v.routing == Some(true) })) }
                });
            }
            if let Some(a) = back(ui, "vlans", "VLANs") { act = Some(a) }
        });
        ui.add_space(8.0);
        controls::card(ui, "Open from the internet", |ui| {
            title(ui, "What stands here can be reached by everybody. OvrC and Control4 need none of it.");
            if !self.open_to_one.is_empty() { states::note(ui, Icon::Warning, &format!("Everything from the internet goes to {} (DMZ).", self.open_to_one)) }
            let Some(all) = &self.forwards else { controls::hint(ui, NOT); return };
            if all.is_empty() { ui.label("Nothing is open."); }
            for f in all {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&f.name).font(body_medium()).color(c.strong));
                    ui.label(format!("port {}{} to {}{}", f.port, f.port_to.map_or(String::new(), |t| format!(" to {t}")), f.address, f.inside.filter(|i| *i != f.port).map_or(String::new(), |i| format!(", port {i}"))));
                    controls::hint(ui, &f.protocol);
                    if f.by_itself { controls::badge(ui, "Opened by a device itself", c.warn).on_hover_text("A device in the house asked the router for it (UPnP)"); }
                    if f.on == Some(false) { controls::badge(ui, "Off", c.grey); }
                    let go = |what: &str| ask(l, "forward_change", json!({ "device": r.id, "do": what, "name": f.name, "port": f.port }));
                    let (t, what) = if f.on == Some(false) { ("Switch on...", "on") } else { ("Switch off...", "off") };
                    if button(ui, Icon::None, t, &format!("{} {}...", t.trim_end_matches("..."), f.name)) { act = Some(go(what)) }
                    if button(ui, Icon::Remove, "Delete...", &format!("Delete {}...", f.name)) { act = Some(go("remove")) }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if button(ui, Icon::Add, "Open a port...", "") { act = Some(edit(l, What::Forward { router: r.id.clone(), name: String::new(), address: String::new(), port: String::new(), port_to: String::new(), inside: String::new(), protocol: self.protocols.last().cloned().unwrap_or_default(), protocols: self.protocols.clone() })) }
                if let Some(a) = back(ui, "forwards", "Open ports") { act = Some(a) }
            });
        });
        ui.add_space(8.0);
        controls::card(ui, "Firewall", |ui| {
            title(ui, "Each switch asks first.");
            let Some(all) = &self.firewall else { controls::hint(ui, NOT); return };
            for s in all {
                let mut on = s.on;
                controls::switch(ui, &mut on, &s.name);
                if on != s.on { act = Some(if s.what == "remoteManagement" && on { edit(l, What::Remote { router: r.id.clone(), port: String::new() }) } else { ask(l, "firewall_change", json!({ "device": r.id, "what": s.what, "on": on })) }) }
            }
            if let Some(a) = back(ui, "firewall", "Firewall") { act = Some(a) }
        });
        ui.add_space(8.0);
        controls::card(ui, "The line to the internet", |ui| {
            title(ui, "A wrong value here cuts the house off. Only with the provider's own paper in the hand.");
            let Some(all) = &self.internet else { controls::hint(ui, NOT); return };
            for (i, w) in all.iter().enumerate() {
                ui.label(match w.how.to_ascii_uppercase().as_str() { "DHCP" => "The provider gives the address".into(), "STATIC" => "A fixed address".to_string(), h => h.to_string() });
                for (t, v) in [("Address", w.address.clone()), ("Mask", w.mask.clone()), ("Gateway", w.gateway.clone()), ("DNS", dns(&w.dns))] { if !v.is_empty() { controls::row(ui, t, |ui| controls::value(ui, &v)); } }
                if w.can_change { if button(ui, Icon::Edit, "Change...", "Change the line to the internet...") { act = Some(edit(l, What::Internet { router: r.id.clone(), line: i, to: Address::of(w.how.eq_ignore_ascii_case("DHCP"), &w.address, &w.mask, &w.gateway, &w.dns) })) } }
                else {
                    controls::hint(ui, "It signs in at the provider with a password, which this program does not touch.");
                    if button(ui, Icon::Jump, "Open the router's own page...", "") { act = Some(ask(l, "device_web", json!({ "device": r.id }))) }
                }
            }
            if let Some(a) = back(ui, "internet", "The line") { act = Some(a) }
        });
        if let Some(k) = &self.auto_restart {
            ui.add_space(8.0);
            controls::card(ui, "Restart by the clock", |ui| {
                title(ui, "The house is off the internet for some minutes each time.");
                let mut on = k.on;
                controls::switch(ui, &mut on, &if k.time.is_empty() { "The router restarts by itself".into() } else { format!("The router restarts by itself, at {}", k.time) });
                if on != k.on { act = Some(ask(l, "auto_restart", json!({ "device": r.id, "on": on }))) }
                if let Some(a) = back(ui, "auto_restart", "The clock") { act = Some(a) }
            });
        }
        act
    }
}
impl Hub {
    fn ui(&self, ui: &mut Ui, l: &str, button: Press) -> Option<Act> {
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        controls::hint(ui, "The device OvrC has in the house to look around.");
        if let Some(n) = self.load { controls::row(ui, "Load", |ui| controls::value(ui, &format!("{n:.0}%"))); }
        if let Some(n) = self.memory { controls::row(ui, "Memory in use", |ui| controls::value(ui, &format!("{n:.0}%"))); }
        if self.searched > 0 { controls::row(ui, "Looked around", |ui| controls::value(ui, &ago(self.searched))); }
        if let Some(was) = self.auto_claim { let mut on = was; controls::switch(ui, &mut on, "Take new devices into OvrC by itself"); if on != was { act = Some(ask(l, "auto_claim", json!({ "location": l, "on": on }))) } }
        if let Some(f) = &self.filter { ui.horizontal_wrapped(|ui| { ui.label(if f.on { format!("The content filter is on, level {}", f.level.to_lowercase()) } else { "The content filter is off".into() }); if button(ui, Icon::Edit, "Change...", "Change the content filter...") { act = Some(edit(l, What::Filter { location: l.into(), was: (f.on, f.level.clone()), on: f.on, level: if f.level.is_empty() { "BASIC".into() } else { f.level.clone() } })) } }); }
        for k in self.clocks.iter().flatten() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}: {}{}", sentence(&k.name), k.every_says, if k.by_name.is_empty() { String::new() } else { format!(", from {}", k.by_name) }));
                if k.may.len() > 1 && button(ui, Icon::Edit, "Change...", &format!("Change {}...", k.name)) { act = Some(edit(l, What::Often { location: l.into(), what: k.what.clone(), name: sentence(&k.name), was: k.every, every: k.every, may: k.may.clone() })) }
            });
        }
        if let Some(all) = &self.ports {
            ui.add_space(4.0);
            ui.label(RichText::new("Ports it looks at on every device").font(body_medium()).color(colors().strong));
            for p in all { ui.horizontal_wrapped(|ui| { ui.label(format!("{} ({} {})", p.name, p.protocol, p.port)); if button(ui, Icon::Remove, "Remove...", &format!("Do not look at port {}...", p.port)) { act = Some(ask(l, "hub_watch", json!({ "location": l, "port": p.port, "remove": true }))) } }); }
            ui.horizontal_wrapped(|ui| { if button(ui, Icon::Add, "Add a port...", "") { act = Some(edit(l, What::WatchPort { location: l.into(), name: String::new(), port: String::new(), protocol: "HTTP".into() })) } if let Some(a) = self.back(ui, l, "watch_ports", "Ports", button) { act = Some(a) } });
        }
        if let Some(all) = &self.vlans {
            ui.add_space(4.0);
            ui.label(RichText::new("Networks it looks into").font(body_medium()).color(colors().strong));
            if all.is_empty() { controls::hint(ui, "Only the one it is in."); }
            for v in all { ui.horizontal_wrapped(|ui| { ui.label(format!("VLAN {}, as {}", v.vlan, v.address)); if button(ui, Icon::Remove, "Remove...", &format!("Do not look into VLAN {}...", v.vlan)) { act = Some(ask(l, "hub_watch", json!({ "location": l, "vlan": v.vlan, "remove": true }))) } }); }
            ui.horizontal_wrapped(|ui| { if button(ui, Icon::Add, "Add a network...", "") { act = Some(edit(l, What::WatchVlan { location: l.into(), vlan: String::new(), address: String::new(), mask: "255.255.255.0".into() })) } if let Some(a) = self.back(ui, l, "watch_vlans", "Networks", button) { act = Some(a) } });
        }
        act
    }
    fn back(&self, ui: &mut Ui, l: &str, what: &str, name: &str, button: Press) -> Option<Act> { (self.can_go_back.iter().any(|x| x == what) && button(ui, Icon::Undo, "As before...", &format!("{name} as before..."))).then(|| ask(l, "network_back", json!({ "device": self.hub.id, "what": what }))) }
}
/// "the speed test" at the start of a line.
fn sentence(t: &str) -> String { let t = t.strip_prefix("the ").unwrap_or(t); let mut c = t.chars(); c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()) }

#[cfg(test)]
mod tests {
    use super::*;
    fn form(what: What) -> Form { Form { key: "k".into(), what } }
    #[test]
    fn what_cannot_be_is_said_before_it_is_sent() {
        let one = |mac: &str, name: &str, address: &str| form(What::Reserve { location: "l".into(), mac: mac.into(), name: name.into(), address: address.into(), set: false, was: ("A".into(), "192.0.2.1".into()) });
        assert!(one("00:0F", "B", "192.0.2.2").why_not().unwrap().contains("12 letters"));
        assert!(one("000FFF000001", "B", "192.0.2").why_not().unwrap().contains("192.168.1.20"));
        assert_eq!(one("000FFF000001", "A", "192.0.2.1").why_not().unwrap(), SAME);
        assert_eq!(one("000FFF000001", "B", "192.0.2.1").why_not(), None);
        let to = Address { address: "192.0.2.5".into(), mask: "255.255.255.0".into(), gateway: "192.0.2.1".into(), ..Default::default() };
        assert!(form(What::Internet { router: "r".into(), line: 0, to: to.clone() }).why_not().unwrap().contains("DNS server"));
        assert_eq!(form(What::Own { device: "d".into(), name: "x".into(), to }).call().1, json!({ "device": "d", "dhcp": false, "address": "192.0.2.5", "mask": "255.255.255.0", "gateway": "192.0.2.1" }));
        assert_eq!(form(What::Vlan { router: "r".into(), vlan: 20, was: ("G".into(), true), name: "G".into(), routing: false }).call().1, json!({ "device": "r", "vlan": 20, "routing": false }));
    }
}
