//! The page Wi-Fi of a location: its networks, its access points with their channels, and what waits. Nothing changes in the house before
//! "Apply". A password is read only when somebody opens a network or wants to see it, stands on the screen only until then, and is kept nowhere.
use super::gear::{Act, Edit, ask};
use super::newjob_ask::Said;
use super::power::{theirs, waiting};
use super::shapes::{Kept, trouble};
use area::{AreaError, AreaResult, Cx, Jobs, Value, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};
use serde::Deserialize;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(5 * 60);
/// While OvrC sends or looks for channels.
const SOON: Duration = Duration::from_secs(15);

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Air { pub points: Vec<Point>, pub networks: Vec<Net>, /** What the house does not have yet, in words. */ pub waiting: Vec<String>, pub waits: bool, pub applying: bool, pub picking: bool, pub can_go_back: bool, pub why_not: String, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Point { pub device: String, pub name: String, pub family: String, pub online: Option<bool>, pub failed: bool, pub waits: bool, pub radios: Vec<Radio>, pub securities: Vec<Choice>, pub guest_securities: Vec<Choice>, pub six: bool, pub can_change: bool, pub why_not: String, pub can_go_back: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Radio { pub band: String, pub channel: String, pub auto: bool, pub now: String, pub width: String, pub width_name: String, pub power: String, pub power_name: String, pub widths: Vec<Width>, pub powers: Vec<Choice>, pub power_from: Option<i64>, pub power_to: Option<i64>, pub can_change: bool }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Width { pub value: String, pub label: String, pub channels: Vec<Choice> }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Choice { pub value: String, pub label: String, pub password: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Net { pub network: String, pub name: String, pub security: String, pub bands: Vec<String>, pub points: Option<i64>, pub clients: Option<i64>, pub vlan: Option<Value>, pub guest: bool, pub primary: bool, pub shared: bool, pub state: String, pub waits: bool, pub goes: bool, pub failed: bool, pub can_change: bool, pub why_not: String, pub can_delete: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Guests { guests: Vec<Net>, says: String }
/// One network with its password.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Opened { network: String, name: String, password_secret: String, security: String, on: Option<bool>, shown: Option<bool>, apart: Option<bool>, vlan: Option<i64>, bands: Vec<String>, on_points: Vec<On>, guest: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
struct On { device: String }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Groups { groups: Vec<Group>, says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Group { group: String, name: String, paused: bool, devices: i64 }

// ------------------------------------------------------------------- what is filled in

#[derive(Clone, PartialEq)]
pub struct Form { pub key: String, pub what: What }
#[derive(Clone, PartialEq)]
pub enum What {
    /// `id`: none, a new one. `range`: a new guest network, with its own addresses (router, mask, first, last).
    Net { id: Option<String>, was: Box<Set>, now: Box<Set>, securities: Vec<Choice>, look: bool, guest: bool, range: Option<[String; 4]> },
    Radio { device: String, name: String, band: String, was: [String; 3], now: [String; 3], widths: Vec<Width>, powers: Vec<Choice> },
}
/// What a network can be set to.
#[derive(Clone, Default, PartialEq)]
pub struct Set { name: String, password: String, security: String, on: bool, shown: bool, apart: bool, vlan: String, bands: Vec<(String, bool)>, points: Vec<(String, String, bool)> }
impl Set {
    fn bands(&self) -> Vec<&str> { self.bands.iter().filter(|b| b.1).map(|b| b.0.as_str()).collect() }
    fn points(&self) -> Vec<&str> { self.points.iter().filter(|p| p.2).map(|p| p.0.as_str()).collect() }
}
const SAME: &str = "Nothing is different yet";
fn needs_password(all: &[Choice], s: &str) -> bool { all.iter().find(|c| c.value == s).is_none_or(|c| c.password) }

impl Form {
    pub fn title(&self) -> &'static str { match &self.what { What::Net { id: Some(_), .. } => "Change the network", What::Net { guest: true, .. } => "A new network for guests", What::Net { .. } => "A new network", What::Radio { .. } => "Change the channel" } }
    pub fn why_not(&self) -> Option<String> {
        match &self.what {
            What::Net { was, now, securities, range, .. } => {
                let pw = now.password.as_str();
                if !(1..=32).contains(&now.name.trim().len()) { Some("The name has 1 to 32 characters".into()) }
                else if needs_password(securities, &now.security) && !(8..=63).contains(&pw.chars().count()) { Some("The password has 8 to 63 characters".into()) }
                else if now.bands().is_empty() { Some("Choose a band".into()) }
                else if now.points().is_empty() { Some("Choose an access point".into()) }
                else if !now.vlan.trim().is_empty() && !now.vlan.trim().parse::<i64>().is_ok_and(|v| v == 0 || (2..=4092).contains(&v)) { Some("The number of a VLAN is 2 to 4092. Empty: none".into()) }
                else if range.as_ref().is_some_and(|r| r.iter().any(|a| a.trim().parse::<std::net::Ipv4Addr>().is_err())) { Some("The addresses have to look like 192.168.50.1".into()) }
                else { (was == now).then(|| SAME.into()) }
            }
            What::Radio { was, now, .. } => (was == now).then(|| SAME.into()),
        }
    }
    /// Only what is different.
    pub fn call(&self) -> (&'static str, Value) {
        let mut a = json!({ "location": self.key });
        match &self.what {
            What::Net { id, was, now, securities, range, .. } => {
                let new = id.is_none();
                let vlan = |s: &Set| s.vlan.trim().parse::<i64>().unwrap_or(0);
                if let Some(id) = id { a["network"] = json!(id) }
                if new || was.name != now.name.trim() { a["name"] = json!(now.name.trim()) }
                if needs_password(securities, &now.security) && (new || was.password != now.password) { a["password_secret"] = json!(now.password) }
                if new || was.security != now.security { a["security"] = json!(now.security) }
                if !new && was.on != now.on { a["on"] = json!(now.on) }
                if new || was.shown != now.shown { a["shown"] = json!(now.shown) }
                if new || was.apart != now.apart { a["apart"] = json!(now.apart) }
                if vlan(was) != vlan(now) { a["vlan"] = json!(vlan(now)) }
                if new || was.bands != now.bands { a["bands"] = json!(now.bands()) }
                if new || was.points != now.points { a["points"] = json!(now.points()) }
                if let Some([g, m, f, t]) = range { a["guest"] = json!({ "gateway": g.trim(), "mask": m.trim(), "from": f.trim(), "to": t.trim() }) }
                (if new { "wifi_net_new" } else { "wifi_net_change" }, a)
            }
            What::Radio { device, band, was, now, .. } => {
                (a["device"], a["band"]) = (json!(device), json!(band));
                // A width has its own channels: with another width the channel always goes along.
                if was[0] != now[0] || was[1] != now[1] { a["channel"] = json!(now[0]) }
                for (i, k) in [(1, "width"), (2, "power")] { if was[i] != now[i] { a[k] = json!(now[i]) } }
                ("wifi_radio", a)
            }
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        match &mut self.what {
            What::Net { id, was, now, securities, look, guest, range } => {
                help(ui, "It is only kept in OvrC first. The house gets it when you press Apply.");
                line(ui, "Name", &mut now.name, "Lake House");
                let all: Vec<(String, &str)> = securities.iter().map(|s| (s.value.clone(), s.label.as_str())).collect();
                controls::row(ui, "Protection", |ui| controls::choice(ui, "Protection", &mut now.security, &all, 200.0));
                if needs_password(securities, &now.security) {
                    ui.label("Password");
                    controls::named(if *look { controls::field(ui, &mut now.password, "", 0.0) } else { controls::password(ui, &mut now.password, "", 0.0) }, "Password");
                    controls::switch(ui, look, "Show it");
                } else { states::note(ui, Icon::Warning, "Without a password everybody near the house can use it.") }
                if id.is_some() && (was.name != now.name.trim() || was.password != now.password) { states::note(ui, Icon::Warning, "Every phone, touch screen and speaker on it has to be joined again by hand.") }
                controls::hint(ui, "Bands");
                ui.horizontal_wrapped(|ui| for (b, on) in &mut now.bands { if controls::chip(ui, &format!("{b} GHz"), *on).clicked() { *on ^= true } });
                controls::hint(ui, "2.4 reaches farther, 5 and 6 are faster. Many small devices only know 2.4.");
                controls::hint(ui, "Sent by");
                ui.horizontal_wrapped(|ui| for (_, n, on) in &mut now.points { if controls::chip(ui, n, *on).clicked() { *on ^= true } });
                if id.is_some() { controls::switch(ui, &mut now.on, "The network is on"); }
                controls::switch(ui, &mut now.shown, "Phones show its name");
                controls::switch(ui, &mut now.apart, "Its devices do not see each other");
                if now.apart && !*guest { controls::hint(ui, "Good for guests. Control4 then does not reach what is on it."); }
                controls::row(ui, "VLAN", |ui| controls::named(controls::field(ui, &mut now.vlan, "None", 80.0), "VLAN"));
                if let Some(r) = range {
                    controls::hint(ui, "The guests get addresses of their own, so that they do not reach the house.");
                    for (t, v) in ["Address of the router there", "Mask", "First address", "Last address"].into_iter().zip(r) { line(ui, t, v, "") }
                }
            }
            What::Radio { name, band, now, widths, powers, .. } => {
                controls::hint(ui, &format!("{name}, {band} GHz"));
                help(ui, "Two access points near each other should not send on the same channel. \"Auto\" lets the access point choose.");
                if !widths.is_empty() {
                    let all: Vec<(String, &str)> = widths.iter().map(|w| (w.value.clone(), w.label.as_str())).collect();
                    let other = controls::row(ui, "Width", |ui| controls::choice(ui, "Width", &mut now[1], &all, 160.0));
                    let all: Vec<(String, &str)> = widths.iter().find(|w| w.value == now[1]).iter().flat_map(|w| &w.channels).map(|c| (c.value.clone(), c.label.as_str())).collect();
                    if other && !all.iter().any(|c| c.0 == now[0]) && let Some(c) = all.first() { now[0] = c.0.clone() }
                    controls::row(ui, "Channel", |ui| controls::choice(ui, "Channel", &mut now[0], &all, 160.0));
                    controls::hint(ui, "Wider is faster, and meets more of the neighbours.");
                }
                if !powers.is_empty() {
                    let mut all: Vec<(String, &str)> = powers.iter().map(|p| (p.value.clone(), p.label.as_str())).collect();
                    let own = format!("{} dBm", now[2]);
                    if !all.iter().any(|p| p.0 == now[2]) { all.push((now[2].clone(), &own)) }
                    controls::row(ui, "Power", |ui| controls::choice(ui, "Power", &mut now[2], &all, 160.0));
                }
            }
        }
    }
}
fn help(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(t).wrap()); }
fn line(ui: &mut Ui, label: &str, t: &mut String, hint: &str) { ui.label(label); controls::named(controls::field(ui, t, hint, 0.0), label); }

// ------------------------------------------------------------------- what is read

enum Todo { Air(String), Guests(String), Groups(String), /** A network with its password: to change it, or only to show the password. */ Open { location: String, change: bool } }
#[derive(Default)]
pub struct Wifi {
    jobs: Jobs<Todo>, location: String, air: Kept<Air>, guests: Kept<Guests>, guests_open: bool, groups: Kept<Groups>, groups_open: bool,
    /// The number of a network and its password, while somebody looks at it.
    shown: Option<(String, String)>,
    /// Why a network could not be opened.
    failed: Option<AreaError>,
    /// The window that comes next.
    pub form: Option<Form>,
}
impl Wifi {
    pub fn again(&mut self) { (self.air.again(), self.guests.again(), self.groups.again()); self.shown = None }
    pub fn work(&mut self) -> Option<AreaError> {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Some(e.clone()) }
            match todo {
                Todo::Air(l) => if self.location == l { self.air.take(r) },
                Todo::Guests(l) => if self.location == l { self.guests.take(r) },
                Todo::Groups(l) => if self.location == l { self.groups.take(r) },
                Todo::Open { location, change } => if self.location == location { self.opened(r, change) },
            }
        }
        None
    }
    fn opened(&mut self, r: AreaResult, change: bool) {
        match r.and_then(super::shapes::read::<Opened>) {
            Err(e) => self.failed = Some(e),
            Ok(o) if !change => self.shown = Some((o.network, o.password_secret)),
            Ok(o) => {
                let Some(air) = &self.air.now else { return };
                let on: Vec<&str> = o.on_points.iter().map(|p| p.device.as_str()).collect();
                let mut set = Set { name: o.name, password: o.password_secret, security: o.security, on: o.on != Some(false), shown: o.shown != Some(false), apart: o.apart == Some(true), vlan: o.vlan.filter(|v| *v > 0).map_or(String::new(), |v| v.to_string()), ..air.blank(&on, &o.bands) };
                // What stands there and is no choice of the access points stays a choice here.
                let mut securities = air.securities(o.guest);
                if !securities.iter().any(|s| s.value == set.security) { securities.push(Choice { value: set.security.clone(), label: set.security.clone(), password: !set.password.is_empty() }) }
                if !needs_password(&securities, &set.security) { set.password.clear() }
                self.form = Some(Form { key: self.location.clone(), what: What::Net { id: Some(o.network), was: Box::new(set.clone()), now: Box::new(set), securities, look: false, guest: o.guest, range: None } });
            }
        }
    }
    fn open(&mut self, cx: &Cx, l: &str, network: &str, change: bool) {
        (self.failed, self.shown) = (None, None);
        self.jobs.start(Todo::Open { location: l.into(), change }, cx.run("ovrc", "wifi_net", json!({ "location": l, "network": network })));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, on: bool, wait: &str, said: Option<&(String, Said)>) -> Option<Act> {
        if self.location != l { *self = Wifi { location: l.into(), ..Default::default() } }
        let of = |a| super::args(json!({ "location": l }), a);
        let runs = self.air.now.as_ref().is_some_and(|a| a.applying || a.picking);
        if let Some(a) = self.air.due(if runs { SOON } else { OLD }) { self.jobs.start(Todo::Air(l.into()), cx.run("ovrc", "wifi", of(a || runs))) }
        if runs { cx.ctx.request_repaint_after(SOON) }
        if self.guests_open && self.guests.due(OLD).is_some() { self.jobs.start(Todo::Guests(l.into()), cx.run("ovrc", "wifi_net", json!({ "location": l }))) }
        if self.groups_open && self.groups.due(OLD).is_some() { self.jobs.start(Todo::Groups(l.into()), cx.run("ovrc", "wifi_groups", json!({ "location": l }))) }
        let (mut act, mut open, mut again, c) = (None, None, [false; 3], colors());
        let (mut guests, mut groups, mut hide) = (false, false, false);
        let reading = self.jobs.running(|t| matches!(t, Todo::Open { .. }));
        scroll(ui, "ovrc wifi", |ui| controls::padded(ui, |ui| {
            if let Some((_, s)) = said.filter(|s| s.0 == l) { s.ui(ui); ui.add_space(4.0); }
            let Some(air) = &self.air.now else { again[0] = waiting(ui, &self.air, "Asking about the Wi-Fi..."); return };
            if let Some(e) = &self.air.error { states::note(ui, Icon::Warning, &trouble(e).1) }
            if air.points.is_empty() && air.networks.is_empty() { states::note(ui, Icon::Info, &air.says); theirs(ui, "An access point that hangs in the house has to be in OvrC first.", "Look in OvrC"); return }
            let (free, why) = (on && air.why_not.is_empty(), if on { air.why_not.as_str() } else { wait });
            let button = |ui: &mut Ui, icon, t: &str, name: &str| controls::named(controls::button_with(ui, icon, t, controls::Tone::Normal, free, why), if name.is_empty() { t } else { name }).clicked();
            let strong = |ui: &mut Ui, t: &str| { ui.label(RichText::new(t).font(body_medium()).color(c.strong)); };
            if air.applying || air.picking { ui.horizontal(|ui| { states::busy(ui); ui.add(egui::Label::new(if air.applying { "OvrC is sending the settings to the house. The Wi-Fi is gone for about a minute." } else { "OvrC is looking for the best channels." }).wrap()); }); ui.add_space(4.0); }
            else if !air.why_not.is_empty() { states::note(ui, Icon::Info, &air.why_not); ui.add_space(4.0) }
            if air.waits && !air.applying {
                controls::card(ui, "Not in the house yet", |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for w in &air.waiting { ui.add(egui::Label::new(w).wrap()); }
                    help(ui, "Apply sends all of it at once. The Wi-Fi of the house is gone for about a minute then.");
                    if controls::button_with(ui, Icon::Upload, "Apply...", controls::Tone::Primary, free, why).clicked() { act = Some(ask(l, "wifi_apply", json!({ "location": l }))) }
                });
                ui.add_space(8.0);
            }
            controls::card(ui, "Networks", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                help(ui, "What phones see when they look for Wi-Fi. A change waits here until you press Apply.");
                let list = [air.networks.iter().collect::<Vec<_>>(), if self.guests_open { self.guests.now.iter().flat_map(|g| &g.guests).collect() } else { vec![] }].concat();
                for n in list {
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &n.name);
                        controls::badge(ui, &n.state, if n.failed { c.warn } else if n.waits { c.info } else if n.state == "on" { c.ok } else { c.grey });
                        if n.guest { controls::badge(ui, "Guests", c.info); }
                        if n.shared { controls::badge(ui, "In the Control4 app", c.info).on_hover_text("The owner sees its name and password in his app and on the touch screens"); }
                    });
                    let some = |n: Option<i64>, one: &str, many: &str| n.map_or(String::new(), |n| format!("{n} {}", if n == 1 { one } else { many }));
                    let facts = [air.name_of(&n.security, n.guest), if n.bands.is_empty() { String::new() } else { format!("{} GHz", n.bands.join(" and ")) }, some(n.points, "access point", "access points"), some(n.clients, "device on it", "devices on it"), n.vlan.as_ref().map_or(String::new(), |v| format!("VLAN {}", v.as_str().map_or(v.to_string(), str::to_string)))];
                    controls::hint(ui, &facts.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
                    if let Some((_, pw)) = self.shown.as_ref().filter(|s| s.0 == n.network) {
                        ui.horizontal_wrapped(|ui| { ui.label("Password:"); controls::code(ui, if pw.is_empty() { "It has none" } else { pw }); if controls::link(ui, "Hide it").clicked() { hide = true } });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !reading && n.can_change && button(ui, Icon::Edit, "Change...", &format!("Change {}...", n.name)) { open = Some((n.network.clone(), true)) }
                        if n.can_change && controls::named(controls::button_with(ui, Icon::Eye, "Show the password", controls::Tone::Normal, !reading, "One moment..."), &format!("Show the password of {}", n.name)).clicked() { open = Some((n.network.clone(), false)) }
                        if n.can_change && !n.shared && !n.guest && button(ui, Icon::Phone, "Show it in the Control4 app...", &format!("Show {} in the Control4 app...", n.name)) { act = Some(ask(l, "wifi_share", json!({ "location": l, "network": n.network }))) }
                        if n.can_delete && button(ui, Icon::Delete, "Delete...", &format!("Delete {}...", n.name)) { act = Some(ask(l, "wifi_net_delete", json!({ "location": l, "network": n.network }))) }
                    });
                    if !n.can_change { if n.goes { controls::hint(ui, &n.why_not); } else { theirs(ui, &n.why_not, "Change it in OvrC") } }
                }
                if reading { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the network..."); }); }
                if let Some(e) = &self.failed { states::note(ui, Icon::Warning, &trouble(e).1) }
                if self.guests_open { match &self.guests.now { None => again[1] = waiting(ui, &self.guests, "Reading the networks for guests..."), Some(g) => { controls::hint(ui, &g.says); } } }
                ui.horizontal_wrapped(|ui| {
                    if air.points.iter().any(|p| p.can_change) { for (t, guest) in [("Add a network...", false), ("Add one for guests...", true)] { if button(ui, Icon::Add, t, "") { act = Some(Act::Edit(Edit::Wifi(air.new_net(l, guest)))) } } }
                    if air.can_go_back && button(ui, Icon::Undo, "The last change back...", "The last network as before...") { act = Some(ask(l, "wifi_net_back", json!({ "location": l }))) }
                });
                if controls::link(ui, if self.guests_open { "Hide the networks for guests" } else { "Show the networks for guests" }).clicked() { guests = true }
            });
            ui.add_space(8.0);
            controls::card(ui, "Access points", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for p in &air.points {
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &p.name);
                        controls::hint(ui, &p.family);
                        if p.online == Some(false) { controls::badge(ui, "No answer", c.warn); }
                        if p.waits { controls::badge(ui, "waits for Apply", c.info); }
                        if p.failed { controls::badge(ui, "the last Apply failed", c.warn); }
                        if p.can_go_back && button(ui, Icon::Undo, "As before...", &format!("{} as before...", p.name)) { act = Some(ask(l, "wifi_radio_back", json!({ "location": l, "device": p.device }))) }
                    });
                    for r in &p.radios {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::Label::new(r.says()).wrap());
                            if p.can_change && r.can_change && button(ui, Icon::Edit, "Change...", &format!("Change {} GHz of {}...", r.band, p.name)) {
                                let was = [r.channel.clone(), r.width.clone(), r.power.clone()];
                                act = Some(Act::Edit(Edit::Wifi(Form { key: l.into(), what: What::Radio { device: p.device.clone(), name: p.name.clone(), band: r.band.clone(), now: was.clone(), was, widths: r.widths.clone(), powers: r.powers.clone() } })))
                            }
                        });
                    }
                    if !p.can_change { theirs(ui, &p.why_not, "Change it in OvrC") }
                }
                if air.points.iter().any(|p| p.can_change) {
                    help(ui, "The access points can listen to the neighbours and choose the best channels themselves. The Wi-Fi can drop for a moment then.");
                    if button(ui, Icon::Search, "Find the best channels...", "") { act = Some(ask(l, "wifi_best", json!({ "location": l }))) }
                }
            });
            ui.add_space(8.0);
            controls::card(ui, "Groups of the owner", |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                help(ui, "Phones and tablets the owner put together in his OvrC app, like those of the children. A paused group has no Wi-Fi.");
                if controls::link(ui, if self.groups_open { "Hide them" } else { "Show them" }).clicked() { groups = true }
                if !self.groups_open { return }
                let Some(g) = &self.groups.now else { again[2] = waiting(ui, &self.groups, "Reading the groups..."); return };
                controls::hint(ui, &g.says);
                for x in &g.groups {
                    ui.horizontal_wrapped(|ui| {
                        strong(ui, &x.name);
                        controls::hint(ui, &if x.devices == 1 { "1 device".to_string() } else { format!("{} devices", x.devices) });
                        if x.paused { controls::badge(ui, "Paused", c.warn); }
                        let t = if x.paused { "Let them on again..." } else { "Pause..." };
                        if controls::named(controls::button_with(ui, if x.paused { Icon::Play } else { Icon::Pause }, t, controls::Tone::Normal, on, wait), &format!("{} {}...", t.trim_end_matches("..."), x.name)).clicked() { act = Some(ask(l, "wifi_group_pause", json!({ "location": l, "group": x.group, "on": !x.paused }))) }
                    });
                }
            });
        }));
        self.guests_open ^= guests;
        self.groups_open ^= groups;
        if hide { self.shown = None }
        if again[0] { self.air.again() }
        if again[1] { self.guests.again() }
        if again[2] { self.groups.again() }
        if let Some((n, change)) = open { self.open(cx, l, &n, change) }
        act
    }
}
impl Radio {
    fn says(&self) -> String {
        let channel = if self.auto { format!("channel {} (its own choice)", if self.now.is_empty() { "not known" } else { &self.now }) } else { format!("channel {}", self.channel) };
        [format!("{} GHz: {channel}", self.band), self.width_name.clone(), if self.power_name.is_empty() { String::new() } else { format!("power {}", self.power_name.to_lowercase()) }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
    }
}
impl Air {
    /// What every access point that can be changed here can do.
    fn securities(&self, guest: bool) -> Vec<Choice> {
        let all: Vec<&Vec<Choice>> = self.points.iter().filter(|p| p.can_change).map(|p| if guest { &p.guest_securities } else { &p.securities }).collect();
        all.first().map_or(vec![], |f| f.iter().filter(|c| all.iter().all(|a| a.iter().any(|x| x.value == c.value))).cloned().collect())
    }
    fn name_of(&self, security: &str, guest: bool) -> String { self.points.iter().flat_map(|p| if guest { &p.guest_securities } else { &p.securities }).find(|c| c.value == security).map_or(security.into(), |c| c.label.clone()) }
    /// The bands and access points to choose from, with these chosen.
    fn blank(&self, on: &[&str], bands: &[String]) -> Set {
        let six = self.points.iter().any(|p| p.six);
        Set {
            bands: ["2.4", "5", "6"].into_iter().filter(|b| *b != "6" || six).map(|b| (b.to_string(), bands.iter().any(|x| x == b))).collect(),
            points: self.points.iter().filter(|p| p.can_change || on.contains(&p.device.as_str())).map(|p| (p.device.clone(), p.name.clone(), on.contains(&p.device.as_str()))).collect(), ..Default::default()
        }
    }
    fn new_net(&self, l: &str, guest: bool) -> Form {
        let all: Vec<&str> = self.points.iter().filter(|p| p.can_change).map(|p| p.device.as_str()).collect();
        let securities = self.securities(guest);
        let first = securities.iter().find(|s| s.value == "WPA2-PSK").or_else(|| securities.iter().find(|s| s.password)).or(securities.first()).map_or(String::new(), |s| s.value.clone());
        let set = Set { security: first, on: true, shown: true, apart: guest, ..self.blank(&all, &["2.4".into(), "5".into()]) };
        let range = guest.then(|| ["192.168.50.1", "255.255.255.0", "192.168.50.10", "192.168.50.200"].map(String::from));
        Form { key: l.into(), what: What::Net { id: None, was: Box::new(Set::default()), now: Box::new(set), securities, look: true, guest, range } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change(f: impl Fn(&mut Set)) -> Form {
        let set = Set { name: "Lake".into(), password: "MADE-UP-1".into(), security: "WPA2-PSK".into(), on: true, shown: true, bands: vec![("2.4".into(), true), ("5".into(), true)], points: vec![("p1".into(), "Hall".into(), true)], ..Default::default() };
        let mut now = set.clone();
        f(&mut now);
        let c = |v: &str, password| Choice { value: v.into(), label: v.into(), password };
        Form { key: "l".into(), what: What::Net { id: Some("n".into()), was: Box::new(set), now: Box::new(now), securities: vec![c("OPEN", false), c("WPA2-PSK", true)], look: false, guest: false, range: None } }
    }
    #[test]
    fn a_password_goes_out_only_when_it_is_another_one() {
        assert_eq!(change(|_| {}).why_not().unwrap(), SAME);
        assert_eq!(change(|s| s.name = "Lake 2 ".into()).call().1, json!({ "location": "l", "network": "n", "name": "Lake 2" }));
        assert_eq!(change(|s| s.password = "MADE-UP-2".into()).call().1, json!({ "location": "l", "network": "n", "password_secret": "MADE-UP-2" }));
        assert_eq!(change(|s| (s.security, s.password) = ("OPEN".into(), String::new())).call().1, json!({ "location": "l", "network": "n", "security": "OPEN" }));
        assert!(change(|s| s.password = "short".into()).why_not().unwrap().contains("8 to 63"));
        assert!(change(|s| s.points[0].2 = false).why_not().unwrap().contains("access point"));
    }
}
