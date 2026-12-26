//! What can be done with the gear itself: the name, the note, the room and the notifications of a device, its own web page, the
//! names of its outlets and ports, a ping from inside the house; and the page Overview of a location. Each change is a question
//! of the engine first (`newjob_ask.rs`). What the house hangs on goes through the ops for a person only, which want its name typed.
use super::cameras::{self, Cameras};
use super::client::{self, Services};
use super::control::{self, Control};
use super::entertainment::{self, Entertainment};
use super::network::{self, Network};
use super::newjob_ask::{Asking, Came, Said, how};
use super::own::{self, Own};
use super::shapes::{Controller, Customer, Kept, One, Outlet, Outlets, Row, Thing, trouble};
use super::power::{self, Power};
use super::updates::{Click, Updates};
use super::wifi::{self, Wifi};
use crate::list::ago;
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{RichText, Ui};
use kit::theme::{body_medium, small};
use kit::{Icon, colors, controls, dialog, scroll, states};
use serde::Deserialize;
use std::time::Duration;

const OLD: Duration = Duration::from_secs(60);
const NUMBERS: Duration = Duration::from_secs(5 * 60);
pub const THEIRS: &str = "This customer belongs to another dealer, who only lets you in";

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Ports { /** The names from before the last change are kept. */ pub can_go_back: bool, pub known: bool, pub ports: Vec<Port>, pub says: String }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Port { /** `lan-3`: its key. */ pub port: String, pub name: String, pub label: String, pub speed: String, pub up: Option<bool>, pub watts: Option<f64>, pub on: Vec<Thing>, /** Keeps the house online. */ pub network: bool, pub why_network: String, pub can_restart: bool, pub restart_by_name: bool, pub why_not_restart: String, /** Its power is on, or switched off for good. */ pub powered: Option<bool>, pub can_power: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Happened { pub items: Vec<Event>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Event { pub at: i64, pub says: String, pub name: String, pub by_person: Option<bool> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Overview { pub online: Option<i64>, pub limited: Option<i64>, pub offline: Option<i64>, pub updates: Option<i64>, pub public_address: String, pub speed: Option<Speed>, pub ping_house: Option<Ping>, pub ping_internet: Option<Ping>, pub can_speed: Option<bool>, pub can_ping: Option<bool> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Speed { pub down: f64, pub up: Option<f64>, pub at: i64 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Ping { pub ms: f64, pub at: i64 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Clients { pub known: bool, pub clients: Vec<Client>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Client { pub name: String, pub maker: String, pub mac: String, pub address: String, pub wifi: bool, pub through: String, pub network: String, pub signal: Option<i64> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Links { pub known: bool, pub links: Vec<Link>, pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Link { pub says: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Totals { pub attention: Option<i64>, pub updates: Option<i64>, pub unseen: Option<i64> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Reached { pub says: String, pub there: Option<bool>, pub lines: Vec<String> }

/// What is filled in before the question.
#[derive(Clone, PartialEq)]
pub enum Edit {
    Name { device: String, was: String, name: String },
    Note { device: String, name: String, was: String, note: String },
    Room { device: String, location: String, name: String, was: String, room: String, rooms: Vec<Thing> },
    Outlet { device: String, was: Box<Outlet>, name: String, mode: String, delay: String },
    Port { device: String, was: Box<Port>, name: String },
    /// A setting of the network.
    Net(network::Form),
    /// What a WattBox does by itself.
    Power(power::Form),
    Wifi(wifi::Form),
    Control(control::Form),
    Camera(cameras::Form),
    Av(entertainment::Form),
    Client(client::Form),
    Own(own::Form),
}
/// What was clicked.
pub enum Act {
    Edit(Edit),
    /// Ask the engine: its answer stands with `key`, a device or a location.
    Ask { key: String, op: &'static str, args: Value },
    /// From inside the house to an address.
    Reach { location: String, host: String, trace: bool },
    /// "What happened lately", open or closed.
    Happened,
    PortsAgain,
    /// Its own network settings, open or closed.
    Own,
    OwnAgain,
    /// What a WattBox does by itself: open or closed, or once more.
    Power(power::Do),
    /// What a Lynk speaker or a Lutron bridge says: open, closed, or once more.
    Av(entertainment::Do),
    /// The code that is shown once was read.
    CodeSeen,
}
pub fn ask(key: &str, op: &'static str, args: Value) -> Act { Act::Ask { key: key.into(), op, args } }

#[derive(Clone)]
struct About { key: String, op: &'static str, args: Value }
enum Todo { Ports(String), Happened(String), Overview(String), Clients(String), Links(String), Lately(String, bool), Totals, Reach(String) }
pub enum Out { Stay, SignedOut(AreaError), /** What stands about the devices is old now. */ Changed }

/// What is read about the location on the page Overview.
#[derive(Default)]
struct House { location: String, overview: Kept<Overview>, clients: Kept<Clients>, ask_clients: bool, links: Kept<Links>, network: Kept<Happened>, power: Kept<Happened>, host: String }

#[derive(Default)]
pub struct Gear {
    asking: Asking<About>, jobs: Jobs<Todo>, window: Option<Edit>,
    device: String, ports: Kept<Ports>, happened: Kept<Happened>, lately: bool,
    house: House, totals: Kept<Totals>, updates: Updates, net: Network, power: Power, wifi: Wifi, control: Control, cameras: Cameras, av: Entertainment, client: Services, own: Own,
    /// The code for the Lutron app, and of which bridge. It is there once.
    code: Option<(String, String)>,
    /// What became of the last change, with what it was about.
    said: Option<(String, Said)>,
    /// The last ping, and to where.
    reached: Option<(String, Result<Reached, AreaError>)>,
}

/// The changes that are asked about here.
const OPS: &[&str] = &["device_change", "device_room", "device_bell", "house_bell", "device_web", "outlet_change", "outlets_back", "names_write", "names_network", "ports_back", "location_scan", "port_change", "port_restart", "port_network", "unit_restart", "line_test", "device_forget", "hub_log", "map_look", "notices_seen",
    "port_power", "update_start", "update_stop", "os_update", "os_stop", "reserve", "reservations_back", "range_change", "vlan_change", "firewall_change", "forward_change", "internet_change", "auto_restart", "network_back", "address_change", "hub_watch", "auto_claim", "filter_change", "hub_clock",
    "outlets_restart", "self_restart", "self_restart_host", "self_restart_rule", "self_restart_times", "timer_set", "battery_change", "battery_alarm", "voltage_range", "local_control", "sensor_change", "alarm_change", "button_name", "button_empty", "button_press", "power_back",
    "wifi_radio", "wifi_radio_back", "wifi_net_change", "wifi_net_new", "wifi_net_delete", "wifi_net_back", "wifi_apply", "wifi_best", "wifi_share", "wifi_group_pause",
    "routine_add", "routine_change", "routine_set", "routine_delete", "cec_set", "program_set", "director_stop", "program_log_level", "controller_check_in", "controller_sync", "controller_logs", "controller_command", "cloud_backup_now", "cloud_backup_clock", "cloud_backup_restore", "room_add", "room_rename", "room_delete", "rooms_take",
    "camera_set", "camera_messages", "camera_back", "camera_picture_reset", "camera_siren", "camera_name", "camera_move", "camera_do", "camera_delete", "recorder_erase", "recorder_raid", "recorder_raid_new", "recorder_raid_delete", "bridge_area", "recorder_users", "cameras_hand_over", "cameras_ask_access",
    "av_set", "av_set_own", "av_back", "av_do", "av_delete", "av_wall_new", "av_profile_new", "av_message_new", "av_sound_new", "av_sign_in_set", "av_key_set", "lynk_set", "lutron_remote",
    "client_invite", "client_invite_again", "client_reach", "client_change", "client_delete", "client_buttons", "button_new", "button_change", "button_place", "button_delete", "button_run", "plan_new", "plan_mail_again", "plan_four", "customer_data", "house_link_set", "house_link_delete", "bulb_flash",
    "group_new", "group_change", "group_delete", "colleague_change", "colleague_mail_again", "colleague_delete", "company_owner", "dealer_link", "dealer_unlink", "my_settings_set", "banner_seen", "password_change", "code_sure", "company_change", "company_logo", "company_logo_delete"];
/// These are about you and your company, and stand on that page.
fn is_own(op: &str) -> bool { ["group_", "colleague_", "company_", "dealer_", "my_", "banner_", "password_", "code_"].iter().any(|b| op.starts_with(b)) }
/// The same for what the house hangs on: the op, and its `do`.
fn for_a_person(op: &str) -> Option<(&'static str, &'static str)> { match op { "port_change" => Some(("port_network", "name")), "port_restart" => Some(("port_network", "restart")), "port_power" => Some(("port_network", "off")), "outlet_set" => Some(("outlet_network", "")), "names_write" | "ports_back" => Some(("names_network", "")), _ => None } }
pub fn knows(q: &Value) -> bool { q["op"].as_str().is_some_and(|op| OPS.contains(&op)) }

impl Gear {
    pub fn over(&mut self) -> Vec<String> { std::mem::take(&mut self.asking.over) }
    pub fn busy(&self) -> bool { self.asking.busy() }
    pub fn open(&self) -> bool { self.window.is_some() || self.asking.open() }
    pub fn signed_out(&mut self) { self.asking.forget(); let window = self.window.take(); *self = Gear { asking: std::mem::take(&mut self.asking), window, ..Default::default() } }
    /// An AI asked for something: show its question, so that a person can answer.
    pub fn asked(&mut self, q: &Value) {
        let Some(op) = OPS.iter().find(|op| q["op"] == **op) else { return };
        let key = ["device", "location", "customer"].iter().find_map(|k| q[*k].as_str()).unwrap_or(if is_own(op) { own::KEY } else { "notices" }).to_string();
        self.asking.show(About { key, op, args: Value::Null }, how(op), q);
    }
    pub fn again(&mut self) { (self.ports.again(), self.happened.again(), self.house.overview.again(), self.house.clients.again(), self.house.links.again(), self.house.network.again(), self.house.power.again(), self.totals.again(), self.updates.again(), self.net.again(), self.power.again(), self.wifi.again(), self.control.again(), self.cameras.again(), self.av.again(), self.client.again(), self.own.again()); }

    // ------------------------------------------------------------ what is read

    /// The device at the right. `ports`: it is a switch or a router.
    pub fn want_device(&mut self, cx: &Cx, device: &str, ports: bool) {
        if self.device != device { (self.device, self.ports, self.happened, self.lately, self.reached) = (device.into(), Kept::default(), Kept::default(), false, None) }
        self.net.want_device(cx, device);
        self.power.want_device(cx, device);
        self.av.want_device(cx, device);
        if self.code.as_ref().is_some_and(|c| c.0 != device) { self.code = None }
        let of = json!({ "device": device });
        if ports && let Some(a) = self.ports.due(OLD) { self.jobs.start(Todo::Ports(device.into()), cx.run("ovrc", "ports", super::args(of.clone(), a))) }
        if self.lately && let Some(a) = self.happened.due(OLD) { self.jobs.start(Todo::Happened(device.into()), cx.run("ovrc", "activities", super::args(of, a))) }
    }
    pub fn want_totals(&mut self, cx: &Cx) { if self.totals.due(NUMBERS).is_some() { self.jobs.start(Todo::Totals, cx.run("ovrc", "totals", json!({}))) } }
    fn want_house(&mut self, cx: &Cx, l: &str) {
        if self.house.location != l { self.house = House { location: l.into(), ..Default::default() }; self.reached = None }
        let h = &mut self.house;
        let of = |a| super::args(json!({ "location": l }), a);
        if let Some(a) = h.overview.due(OLD) { self.jobs.start(Todo::Overview(l.into()), cx.run("ovrc", "overview", of(a))) }
        if let Some(a) = h.links.due(NUMBERS) { self.jobs.start(Todo::Links(l.into()), cx.run("ovrc", "links", of(a))) }
        for power in [false, true] {
            if let Some(a) = if power { &mut h.power } else { &mut h.network }.due(NUMBERS) { let mut v = of(a); v["of"] = json!(if power { "power" } else { "network" }); self.jobs.start(Todo::Lately(l.into(), power), cx.run("ovrc", "activities", v)) }
        }
        // Who is there is only read when somebody wants to see it.
        if h.ask_clients && let Some(a) = h.clients.due(Duration::MAX) { self.jobs.start(Todo::Clients(l.into()), cx.run("ovrc", "clients", of(a))) }
    }

    /// Call it in every frame.
    pub fn ui(&mut self, cx: &mut Cx) -> Out {
        for (todo, r) in self.jobs.done() {
            if let Err(e) = &r && (e.code == "not_signed_in" || e.status == 401) { return Out::SignedOut(e.clone()) }
            let here = |l: &String| self.house.location == *l;
            match todo {
                Todo::Ports(d) => if self.device == d { self.ports.take(r) },
                Todo::Happened(d) => if self.device == d { self.happened.take(r) },
                Todo::Overview(l) => if here(&l) { self.house.overview.take(r) },
                Todo::Clients(l) => if here(&l) { self.house.clients.take(r) },
                Todo::Links(l) => if here(&l) { self.house.links.take(r) },
                Todo::Lately(l, power) => if here(&l) { if power { self.house.power.take(r) } else { self.house.network.take(r) } },
                Todo::Totals => self.totals.take(r),
                Todo::Reach(host) => self.reached = Some((host, r.and_then(super::shapes::read))),
            }
        }
        if let Some(e) = self.updates.work().or_else(|| self.net.work()).or_else(|| self.power.work()).or_else(|| self.wifi.work()).or_else(|| self.control.work()).or_else(|| self.cameras.work(cx.ctx)).or_else(|| self.av.work(cx.ctx)).or_else(|| self.client.work()).or_else(|| self.own.work(cx.ctx)) { return Out::SignedOut(e) }
        // A network that was read to be changed, with its password.
        if let Some(f) = self.wifi.form.take() && !self.open() { (self.said, self.window) = (None, Some(Edit::Wifi(f))) }
        if let Some(f) = self.av.form.take() && !self.open() { (self.said, self.window) = (None, Some(Edit::Av(f))) }
        match self.asking.ui(cx) {
            None => {}
            Some(Came::SignedOut(e)) => return Out::SignedOut(e),
            // Back to what was filled in, as it was.
            Some(Came::No(_)) => {}
            // Keeps the house online, and OvrC knew that only now: the same through the op that wants the name typed.
            Some(Came::Failed(a, e)) if e.code == "person_only" && for_a_person(a.op).is_some() => {
                let (op, what) = for_a_person(a.op).unwrap_or_default();
                let mut args = a.args;
                if !what.is_empty() { args["do"] = json!(what) }
                self.want(cx, a.key, op, args);
            }
            Some(Came::Failed(a, e)) => { if self.window.is_none() { cx.error(&e) } self.said = Some((a.key, Said::failed(&e))); return Out::Changed }
            Some(Came::Done(a, w)) => {
                let said = Said::went(&w);
                if said.good || w.done.is_none() { self.window = None }
                if (said.good || w.done.is_none()) && matches!(a.op, "camera_set" | "camera_messages" | "camera_back" | "camera_picture_reset" | "bridge_area") { self.cameras.saved() }
                if said.good || w.done.is_none() { if a.op.starts_with("av_") { self.av.saved() } if is_own(a.op) { self.own.saved(a.op) } }
                if !w.code.is_empty() { self.code = Some((a.key.clone(), w.code.clone())) }
                if a.op == "controller_command" { self.control.output = Some(w.output.clone()) }
                if !w.link.is_empty() { cx.ctx.open_url(egui::OpenUrl::new_tab(&w.link)) }
                if said.good { cx.ok(said.text.clone()) }
                self.said = Some((a.key, said));
                self.again();
                return Out::Changed
            }
        }
        if !self.asking.open() { self.form(cx) }
        Out::Stay
    }
    fn want(&mut self, cx: &Cx, key: String, op: &'static str, args: Value) {
        if self.busy() { return }
        self.said = None;
        self.asking.want(cx, About { key, op, args: args.clone() }, how(op), op, args);
    }
    pub fn act(&mut self, cx: &Cx, act: Act) {
        match act {
            Act::Edit(e) => { self.said = None; self.window = Some(e) }
            Act::Ask { key, op, args } => self.want(cx, key, op, args),
            Act::Reach { location, host, trace } => {
                self.reached = None;
                let mut a = json!({ "location": location, "host": host.trim() });
                if trace { a["trace"] = json!(true) }
                self.jobs.start(Todo::Reach(host.trim().into()), cx.run("ovrc", "reach", a));
            }
            Act::Happened => self.lately ^= true,
            Act::PortsAgain => self.ports.again(),
            Act::Own => self.net.toggle_own(),
            Act::OwnAgain => self.net.again(),
            Act::Power(d) => self.power.act(cx, d),
            Act::Av(d) => self.av.do_(d),
            Act::CodeSeen => self.code = None,
        }
    }

    // ------------------------------------------------------------ what is filled in

    fn form(&mut self, cx: &mut Cx) {
        let Some(mut e) = self.window.take() else { return };
        let busy = self.busy();
        let (mut go, mut close) = (false, false);
        let title = match &e { Edit::Name { .. } => "Rename the device", Edit::Note { .. } => "Note", Edit::Room { .. } => "Room", Edit::Outlet { .. } => "Change the outlet", Edit::Port { .. } => "Rename the port", Edit::Net(f) => f.title(), Edit::Power(f) => f.title(), Edit::Wifi(f) => f.title(), Edit::Control(f) => f.title(), Edit::Camera(f) => f.title(), Edit::Av(f) => f.title(), Edit::Client(f) => f.title(), Edit::Own(f) => f.title() };
        let why = e.why_not();
        let key = e.device().to_string();
        let w = (cx.ctx.content_rect().width() - 48.0).min(crate::room::scaled(460.0));
        let stay = dialog::show(cx.ctx, title, w, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some((_, s)) = self.said.as_ref().filter(|s| s.0 == key && !s.1.good) { s.ui(ui) }
            e.ui(ui);
        }, |ui| {
            go = controls::button_with(ui, Icon::None, "Save...", controls::Tone::Primary, !busy && why.is_none(), if busy { "One moment..." } else { why.as_deref().unwrap_or("") }).on_hover_text("It asks before it is sent").clicked();
            close = controls::button(ui, Icon::None, "Cancel").clicked();
            if busy { states::busy(ui) } else if let Some(t) = &why { crate::room::help(ui, t); }
        });
        if go { let (op, a) = e.call(); self.want(cx, key, op, a) }
        if stay && !close || busy { self.window = Some(e) }
    }

    // ------------------------------------------------------------ one device

    /// Its name, note, room, notifications and page. `found`: only seen by the hub.
    pub fn device_part(&self, ui: &mut Ui, d: &Row, more: &One, found: bool, theirs: bool) -> Option<Act> {
        let mut act = None;
        let (off, wait) = (theirs || self.busy(), if theirs { THEIRS } else { "One moment..." });
        let button = |ui: &mut Ui, icon, t: &str, tip: &str, on: bool, why: &str| controls::button_with(ui, icon, t, controls::Tone::Normal, on && !off, if off { wait } else { why }).on_hover_text(tip).clicked();
        if let Some((_, s)) = self.said.as_ref().filter(|s| s.0 == d.id) { ui.add_space(2.0); s.ui(ui) }
        let id = || json!({ "device": d.id });
        if !more.note.is_empty() { states::note(ui, Icon::Edit, &more.note) }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, Icon::Edit, "Rename...", "Its name in OvrC", true, "") { act = Some(Act::Edit(Edit::Name { device: d.id.clone(), was: d.name.clone(), name: d.name.clone() })) }
            if button(ui, Icon::Edit, "Note...", "A note about it, for you and your company", true, "") { act = Some(Act::Edit(Edit::Note { device: d.id.clone(), name: d.label().into(), was: more.note.clone(), note: more.note.clone() })) }
            if button(ui, Icon::Building, "Room...", "In which room of OvrC it stands", !more.rooms.is_empty(), "OvrC has no rooms in this house") { act = Some(Act::Edit(Edit::Room { device: d.id.clone(), location: more.location.clone(), name: d.label().into(), was: more.room_id.clone(), room: more.room_id.clone(), rooms: more.rooms.clone() })) }
            if more.unit && button(ui, Icon::Restart, "Restart this unit...", "It hangs behind a controller of its own. It wants its name typed", true, "") { act = Some(ask(&d.id, "unit_restart", id())) }
            if !d.mac.is_empty() && !more.location.is_empty() && !d.is("ROUTER_HUB") && !d.is("ROUTER") && button(ui, Icon::Pin, "Always give it this address...", "The router of the house then keeps this address for it. The device itself stays as it is", true, "") { act = Some(network::reserve(&d.id, &more.location, d)) }
            if found && button(ui, Icon::Remove, "Take it out of the list...", "For a device that is not in the house any more. When the hub sees it again, it comes back", true, "") { act = Some(ask(&d.id, "device_forget", id())) }
        });
        if let Some(was) = more.bell.filter(|_| !found) {
            let mut on = was;
            ui.add_enabled_ui(!off && (was || !d.name.is_empty()), |ui| controls::switch(ui, &mut on, "Tell me when it goes down"));
            if d.name.is_empty() { controls::hint(ui, "OvrC only does that for a device with a name. Rename it first."); }
            if on != was { act = Some(ask(&d.id, "device_bell", json!({ "devices": [d.id], "on": on }))) }
        }
        ui.horizontal_wrapped(|ui| {
            for w in &more.web {
                let t = if more.web.len() == 1 { "Its web page...".to_string() } else { format!("Its web page ({} {})...", w.protocol.to_lowercase(), w.port) };
                if button(ui, Icon::Jump, &t, "Opens the device's own page in the browser, from anywhere", d.state != "offline", "It does not answer") { act = Some(ask(&d.id, "device_web", json!({ "device": d.id, "port": w.port }))) }
            }
            if !d.address.is_empty() && !more.location.is_empty() {
                let busy = self.jobs.running(|t| matches!(t, Todo::Reach(_)));
                let mut reach = |trace| act = Some(Act::Reach { location: more.location.clone(), host: d.address.clone(), trace });
                if controls::button_with(ui, Icon::Network, "Ping it", controls::Tone::Normal, !busy, "One moment...").on_hover_text("From the hub of its house").clicked() { reach(false) }
                if controls::button_with(ui, Icon::Network, "Trace the route", controls::Tone::Normal, !busy, "One moment...").on_hover_text("Over which devices the hub of its house reaches it").clicked() { reach(true) }
                if busy { states::busy(ui) }
            }
        });
        if !d.address.is_empty() { self.reached_ui(ui, Some(&d.address)) }
        act
    }
    fn reached_ui(&self, ui: &mut Ui, host: Option<&str>) {
        let Some((_, r)) = self.reached.as_ref().filter(|r| host.is_none_or(|h| r.0 == h)) else { return };
        match r {
            Ok(r) => { states::note(ui, if r.there == Some(false) { Icon::Warning } else { Icon::Info }, &r.says); for l in &r.lines { controls::code(ui, l); } }
            Err(e) => states::note(ui, Icon::Warning, &trouble(e).1),
        }
    }
    /// Its own address and clock. Read when somebody opens it.
    pub fn own_part(&self, ui: &mut Ui, d: &Row, theirs: bool) -> Option<Act> { self.net.own_part(ui, d, !theirs && !self.busy(), if theirs { THEIRS } else { "One moment..." }) }
    /// The page Updates. True: show the page Control.
    pub fn updates_ui(&mut self, ui: &mut Ui, cx: &mut Cx, l: &str, theirs: bool) -> bool {
        let on = !theirs && !self.busy();
        match self.updates.ui(ui, cx, l, on, if theirs { THEIRS } else { "One moment..." }, self.said.as_ref()) { Some(Click::Act(a)) => { self.act(cx, a); false } Some(Click::Control) => true, None => false }
    }
    /// The page Network.
    pub fn network_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, theirs: bool) {
        let on = !theirs && !self.busy();
        if let Some(a) = self.net.ui(ui, cx, l, on, if theirs { THEIRS } else { "One moment..." }, self.said.as_ref()) { self.act(cx, a) }
    }
    /// What a WattBox does by itself. Read when somebody opens it.
    pub fn care_part(&self, ui: &mut Ui, d: &Row, theirs: bool) -> Option<Act> { self.power.care_part(ui, d, !theirs && !self.busy(), if theirs { THEIRS } else { "One moment..." }) }
    /// The page Power. What comes back leads somewhere else.
    pub fn power_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, theirs: bool) -> Option<power::To> {
        let on = !theirs && !self.busy();
        match self.power.page_ui(ui, cx, l, on, if theirs { THEIRS } else { "One moment..." }, self.said.as_ref()) { Some(power::To::Act(a)) => { self.act(cx, a); None } to => to }
    }
    /// The device comes on screen with that part open.
    pub fn show_care(&mut self, d: &str) { self.power.show(d) }
    /// The page Wi-Fi.
    pub fn wifi_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, theirs: bool) {
        let on = !theirs && !self.busy();
        if let Some(a) = self.wifi.ui(ui, cx, l, on, if theirs { THEIRS } else { "One moment..." }, self.said.as_ref()) { self.act(cx, a) }
    }
    /// The parts of the page Control. True: the list of controllers is on screen, which is drawn by the one who asks.
    pub fn control_ui(&mut self, ui: &mut Ui, cx: &mut Cx, l: &str, all: &[Controller]) -> bool {
        if self.control.parts(ui, l, !all.is_empty()) == control::Part::Controllers { return true }
        let on = !self.busy();
        if let Some(a) = self.control.ui(ui, cx, l, all, on, "One moment...", self.said.as_ref()) { self.act(cx, a) }
        false
    }
    /// The page Control starts with its controllers.
    pub fn controllers_first(&mut self) { self.control.part = control::Part::Controllers }
    /// The page Cameras. What comes back is a device to show.
    pub fn cameras_ui(&mut self, ui: &mut Ui, cx: &mut Cx, l: &str, theirs: bool) -> Option<String> {
        if theirs { states::empty(ui, Icon::Camera, "Not for you", THEIRS); return None }
        let on = !self.busy();
        match self.cameras.ui(ui, cx, l, on, "One moment...", self.said.as_ref())? { cameras::To::Act(a) => { self.act(cx, a); None } cameras::To::Device(d) => Some(d), cameras::To::Live => { cameras::live(cx); None } }
    }
    /// The page Cameras comes on screen with this one open.
    pub fn show_camera(&mut self, l: &str, device: &str) { self.cameras.show(l, device) }
    /// The page Entertainment. What comes back is a place to go to: a device, or nothing for the list of all.
    pub fn av_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, theirs: bool) -> Option<Option<String>> {
        if theirs { states::empty(ui, Icon::Amplifier, "Not for you", THEIRS); return None }
        let on = !self.busy();
        match self.av.ui(ui, cx, l, on, "One moment...", self.said.as_ref())? { entertainment::To::Act(a) => { self.act(cx, a); None } entertainment::To::Device(d) => Some(Some(d)), entertainment::To::Devices => Some(None) }
    }
    /// The page Entertainment comes on screen with this one open.
    pub fn show_av(&mut self, l: &str, device: &str) { self.av.show(l, device) }
    /// What only a Lynk speaker or a Lutron bridge has.
    pub fn speaker_part(&self, ui: &mut Ui, d: &Row, theirs: bool) -> Option<Act> {
        let mut act = self.av.device_part(ui, d, !theirs && !self.busy(), if theirs { THEIRS } else { "One moment..." });
        if let Some((_, code)) = self.code.as_ref().filter(|c| c.0 == d.id) {
            let mut hide = false;
            controls::card(ui, "The code for the Lutron app", |ui| { controls::code(ui, code); controls::hint(ui, "In the Lutron app: Contractor Mode. OvrC shows it once."); ui.horizontal(|ui| { if controls::button(ui, Icon::Copy, "Copy the code").clicked() { ui.ctx().copy_text(code.clone()) } hide = controls::button(ui, Icon::Hidden, "Hide the code").clicked() }); });
            if hide { act = Some(Act::CodeSeen) }
        }
        act
    }
    /// The page "Client Services".
    pub fn client_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, c: &Customer) {
        if c.shared { return states::empty(ui, Icon::Users, "Not for you", THEIRS) }
        let on = !self.busy();
        if let Some(a) = self.client.ui(ui, cx, l, c, on, "One moment...", self.said.as_ref()) { self.act(cx, a) }
    }
    /// "You and your company".
    pub fn own_ui(&mut self, ui: &mut Ui, cx: &Cx, user: &str, customers: &[Customer]) {
        let on = !self.busy();
        if let Some(a) = self.own.ui(ui, cx, user, customers, on, "One moment...", self.said.as_ref()) { self.act(cx, a) }
    }
    /// What happened to it lately. Read when somebody opens it.
    pub fn happened_part(&self, ui: &mut Ui) -> Option<Act> {
        ui.add_space(6.0);
        let act = controls::link(ui, if self.lately { "Hide what happened lately" } else { "What happened lately" }).clicked().then_some(Act::Happened);
        if self.lately { events(ui, &self.happened, 30) }
        act
    }
    pub fn ports_part(&self, ui: &mut Ui, d: &Row, theirs: bool) -> Option<Act> {
        let mut act = None;
        let c = colors();
        ui.add_space(8.0);
        controls::heading(ui, "Ports");
        let Some(p) = &self.ports.now else {
            if waiting(ui, &self.ports, "Reading the ports...") { act = Some(Act::PortsAgain) }
            return act;
        };
        if let Some(e) = &self.ports.error { states::note(ui, Icon::Warning, &trouble(e).1) }
        if !p.known { states::note(ui, Icon::Info, &p.says); return act }
        let busy = self.busy();
        let wait = if theirs { THEIRS } else { "One moment..." };
        for x in &p.ports {
            controls::card(ui, "", |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&x.label).font(body_medium()).color(c.strong));
                    match x.up { Some(true) => controls::hint(ui, &if x.speed.parse::<f64>().is_ok() { format!("{} Mbps", x.speed) } else { x.speed.clone() }), Some(false) => controls::hint(ui, "Nothing plugged in"), None => controls::hint(ui, "Not known") };
                    if let Some(w) = x.watts.filter(|w| *w > 0.0) { controls::hint(ui, &format!("{w:.1} W")); }
                    if x.powered == Some(false) { controls::badge(ui, "No power", c.warn).on_hover_text("Somebody switched the power of this port off. What is plugged into it stays off until it is switched on again"); }
                    if x.network { controls::badge(ui, "Keeps the house online", c.info).on_hover_text(&x.why_network); }
                });
                if !x.on.is_empty() { ui.add(egui::Label::new(things(&x.on)).wrap()); }
                ui.horizontal_wrapped(|ui| {
                    if controls::named(controls::button_with(ui, Icon::Edit, "Rename...", controls::Tone::Normal, !busy && !theirs, wait), &format!("Rename {}...", x.label)).clicked() { act = Some(Act::Edit(Edit::Port { device: d.id.clone(), was: Box::new(x.clone()), name: x.name.clone() })) }
                    if x.can_restart && controls::named(controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Normal, !busy && !theirs, wait), &format!("Restart {}...", x.label)).on_hover_text("Takes the power off this port for a moment, so that what is plugged into it starts again").clicked() {
                        let (op, mut a) = (if x.restart_by_name { "port_network" } else { "port_restart" }, json!({ "device": d.id, "port": x.port }));
                        if x.restart_by_name { a["do"] = json!("restart") }
                        act = Some(ask(&d.id, op, a));
                    }
                    if x.can_power && let Some(was) = x.powered {
                        let t = if was { "Power off..." } else { "Power on..." };
                        if controls::named(controls::button_with(ui, Icon::Power, t, controls::Tone::Normal, !busy && !theirs, wait), &format!("{} {}...", t.trim_end_matches("..."), x.label)).on_hover_text(if was { "What is plugged into it stays off until somebody switches it on again" } else { "What is plugged into it starts" }).clicked() {
                            act = Some(if was && x.restart_by_name { ask(&d.id, "port_network", json!({ "device": d.id, "port": x.port, "do": "off" })) } else { ask(&d.id, "port_power", json!({ "device": d.id, "port": x.port, "on": !was })) });
                        }
                    }
                });
            });
        }
        ui.horizontal_wrapped(|ui| {
            let names = free_names(p.ports.iter().map(|x| (json!(x.port), x.name.as_str(), &x.on[..])), 30, false);
            if let Some(a) = name_all(ui, &d.id, "ports", names, !busy && !theirs, wait) { act = Some(a) }
            if p.can_go_back && controls::button_with(ui, Icon::Undo, "Names as before...", controls::Tone::Normal, !busy && !theirs, wait).on_hover_text("Puts the names of the ports back as they were before the last change made on this computer").clicked() { act = Some(ask(&d.id, "ports_back", json!({ "device": d.id }))) }
        });
        act
    }
    /// Under the outlets: the names of what hangs on them, and the way back.
    pub fn outlets_foot(&self, ui: &mut Ui, d: &Row, o: &Outlets) -> Option<Act> {
        let names = free_names(o.outlets.iter().map(|x| (x.outlet.clone(), x.name.as_str(), &x.plugged[..])), 31, true);
        if let Some(a) = name_all(ui, &d.id, "outlets", names, !self.busy(), "One moment...") { return Some(a) }
        (o.can_go_back && controls::button_with(ui, Icon::Undo, "Names and settings as before...", controls::Tone::Normal, !self.busy(), "One moment...").on_hover_text("Puts the outlets back as they were before the last change made on this computer. The power stays as it is").clicked()).then(|| ask(&d.id, "outlets_back", json!({ "device": d.id })))
    }

    // ------------------------------------------------------------ the page Overview

    /// One line under the customers: what waits in the whole company.
    pub fn totals_line(&self, ui: &mut Ui) {
        let Some(t) = &self.totals.now else { return };
        let part = |n: Option<i64>, one: &str, more: &str| n.filter(|n| *n > 0).map(|n| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") });
        let all: Vec<String> = [part(t.attention, "customer needs attention", "customers need attention"), part(t.updates, "firmware update", "firmware updates")].into_iter().flatten().collect();
        if !all.is_empty() { controls::padded(ui, |ui| ui.add(egui::Label::new(RichText::new(all.join(", ")).font(small()).color(colors().muted)).wrap())); }
    }
    /// Above the notifications: how many nobody looked at, and the bell of the whole house.
    pub fn notices_part(&mut self, ui: &mut Ui, cx: &Cx, l: &str, theirs: bool) {
        let mut act = None;
        for (_, s) in self.said.iter().filter(|s| s.0 == "notices" || s.0 == l) { controls::padded(ui, |ui| s.ui(ui)); }
        let busy = self.busy();
        controls::toolbar(ui, |ui| {
            if let Some(n) = self.totals.now.as_ref().and_then(|t| t.unseen).filter(|n| *n > 0) {
                if controls::button_with(ui, Icon::Ok, "Mark all as seen...", controls::Tone::Normal, !busy, "One moment...").on_hover_text(format!("{n} in all your houses that you have not looked at yet")).clicked() { act = Some(ask("notices", "notices_seen", json!({}))) }
            }
            bells(ui, "this house", !busy && !theirs, if theirs { THEIRS } else { "One moment..." }, |on| act = Some(ask(l, "house_bell", json!({ "location": l, "on": on }))));
        });
        if let Some(a) = act { self.act(cx, a) }
    }
    /// The bell for all houses of a customer.
    pub fn customer_bell(&mut self, ui: &mut Ui, cx: &Cx, customer: &str, theirs: bool) {
        let mut on = None;
        if let Some((_, s)) = self.said.as_ref().filter(|s| s.0 == customer) { controls::padded(ui, |ui| s.ui(ui)); }
        let busy = self.busy();
        controls::toolbar(ui, |ui| bells(ui, "all his houses", !busy && !theirs, if theirs { THEIRS } else { "One moment..." }, |b| on = Some(b)));
        if let Some(on) = on { self.act(cx, ask(customer, "house_bell", json!({ "customer": customer, "on": on }))) }
    }

    pub fn overview_ui(&mut self, ui: &mut Ui, cx: &Cx, l: &str, theirs: bool) {
        self.want_house(cx, l);
        let mut act = None;
        let (busy, c) = (self.busy(), colors());
        let on = !busy && !theirs;
        let wait = if theirs { THEIRS } else { "One moment..." };
        let mut host = std::mem::take(&mut self.house.host);
        let (mut more, mut again) = (false, [false; 3]);
        scroll(ui, "ovrc overview", |ui| controls::padded(ui, |ui| {
            if let Some((_, s)) = self.said.as_ref().filter(|s| s.0 == l) { s.ui(ui); ui.add_space(4.0); }
            controls::card(ui, "The house", |ui| match &self.house.overview.now {
                None => again[0] = waiting(ui, &self.house.overview, "Reading the numbers..."),
                Some(o) => {
                    ui.horizontal_wrapped(|ui| {
                        for (n, word, ink) in [(o.online, "online", c.ok), (o.limited, "limited", c.info), (o.offline, "offline", c.warn), (o.updates, "with newer firmware", c.accent)] { if let Some(n) = n { controls::badge(ui, &format!("{n} {word}"), if n == 0 { c.grey } else { ink }); } }
                    });
                    if !o.public_address.is_empty() { controls::row(ui, "Address on the internet", |ui| controls::value(ui, &o.public_address)); }
                    controls::row(ui, "Last speed test", |ui| controls::value(ui, &o.speed.as_ref().map_or("None yet".into(), |s| format!("{:.0} Mbps down{}{}", s.down, s.up.map_or(String::new(), |u| format!(", {u:.0} Mbps up")), when(s.at)))));
                    let one = |p: &Option<Ping>| p.as_ref().map(|p| format!("{:.0} ms{}", p.ms, when(p.at)));
                    if let Some(t) = one(&o.ping_house) { controls::row(ui, "Last ping in the house", |ui| controls::value(ui, &t)); }
                    if let Some(t) = one(&o.ping_internet) { controls::row(ui, "Last ping to the internet", |ui| controls::value(ui, &t)); }
                    ui.horizontal_wrapped(|ui| {
                        const NOT: &str = "OvrC says the hub of this house cannot do that";
                        for (t, what, can) in [("Test the speed...", "speed", o.can_speed), ("Test the ping...", "ping", o.can_ping)] {
                            if controls::button_with(ui, Icon::Play, t, controls::Tone::Normal, on && can != Some(false), if on { NOT } else { wait }).clicked() { act = Some(ask(l, "line_test", json!({ "location": l, "do": what }))) }
                        }
                        if o.can_speed == Some(false) || o.can_ping == Some(false) { controls::hint(ui, NOT); }
                    });
                }
            });
            ui.add_space(8.0);
            controls::card(ui, "Reach something from the house", |ui| {
                ui.add(egui::Label::new("The hub asks, not this computer. So it also works from anywhere.").wrap());
                let run = self.jobs.running(|t| matches!(t, Todo::Reach(_)));
                ui.horizontal_wrapped(|ui| {
                    controls::named(controls::field(ui, &mut host, "192.168.1.1 or google.com", crate::room::scaled(200.0)), "Address or name");
                    let can = !run && !host.trim().is_empty();
                    for (t, trace) in [("Ping", false), ("Trace the route", true)] { if controls::button_with(ui, Icon::Network, t, controls::Tone::Normal, can, if run { "One moment..." } else { "Type an address first" }).clicked() { act = Some(Act::Reach { location: l.into(), host: host.clone(), trace }) } }
                    if run { states::busy(ui) }
                });
                self.reached_ui(ui, None);
            });
            ui.add_space(8.0);
            controls::card(ui, "Who is on the network", |ui| {
                if !self.house.ask_clients { more = controls::button(ui, Icon::Search, "Show who is on the network").on_hover_text("Phones, televisions and so on, as OvrC's routers and access points know them").clicked(); return }
                match &self.house.clients.now {
                    None => again[1] = waiting(ui, &self.house.clients, "Asking the routers and access points..."),
                    Some(k) => {
                        ui.label(&k.says);
                        for x in &k.clients {
                            ui.horizontal_wrapped(|ui| {
                                if x.wifi { Icon::Wifi } else { Icon::Network }.show(ui);
                                ui.label(RichText::new([&x.name, &x.maker, &x.address, &x.mac].into_iter().find(|s| !s.is_empty()).map_or("No name", |s| s)).font(body_medium()).color(c.strong));
                                let more = [x.address.clone(), x.mac.clone(), x.maker.clone(), if x.network.is_empty() { x.through.clone() } else { format!("{} over {}", x.network, x.through) }, x.signal.map_or(String::new(), |s| format!("{s} dBm"))];
                                controls::hint(ui, &more.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                            });
                        }
                    }
                }
            });
            ui.add_space(8.0);
            controls::card(ui, "What is plugged in where", |ui| {
                match &self.house.links.now {
                    None => again[2] = waiting(ui, &self.house.links, "Reading what is plugged in where..."),
                    Some(k) => { if !k.says.is_empty() { ui.add(egui::Label::new(&k.says).wrap()); } for x in &k.links { ui.add(egui::Label::new(&x.says).wrap()); } }
                }
                if controls::button_with(ui, Icon::Refresh, "Let OvrC look again...", controls::Tone::Normal, on, wait).clicked() { act = Some(ask(l, "map_look", json!({ "location": l }))) }
                if controls::button_with(ui, Icon::Search, "Search the house for new devices...", controls::Tone::Normal, on, wait).on_hover_text("The hub looks over the network once. What it finds stands under Devices, Also seen on the network").clicked() { act = Some(ask(l, "location_scan", json!({ "location": l }))) }
            });
            ui.add_space(8.0);
            controls::card(ui, "What happened to the network lately", |ui| events(ui, &self.house.network, 40));
            ui.add_space(8.0);
            controls::card(ui, "What happened to the power lately", |ui| events(ui, &self.house.power, 40));
            ui.add_space(8.0);
            controls::card(ui, "The log of the hub", |ui| {
                ui.add(egui::Label::new("For somebody who looks into a fault. OvrC collects it and mails you a link.").wrap());
                if controls::button_with(ui, Icon::Email, "Mail me the log...", controls::Tone::Normal, on, wait).clicked() { act = Some(ask(l, "hub_log", json!({ "location": l }))) }
            });
        }));
        self.house.host = host;
        if more { self.house.ask_clients = true }
        if again[0] { self.house.overview.again() }
        if again[1] { self.house.clients.again() }
        if again[2] { self.house.links.again() }
        if let Some(a) = act { self.act(cx, a) }
    }
}

impl Edit {
    pub fn outlet(device: &str, o: &Outlet) -> Edit { Edit::Outlet { device: device.into(), was: Box::new(o.clone()), name: o.name.clone(), mode: o.mode.clone(), delay: o.delay.map_or(String::new(), |d| d.to_string()) } }
    fn device(&self) -> &str { match self { Edit::Name { device, .. } | Edit::Note { device, .. } | Edit::Room { device, .. } | Edit::Outlet { device, .. } | Edit::Port { device, .. } => device, Edit::Net(f) => &f.key, Edit::Power(f) => &f.key, Edit::Wifi(f) => &f.key, Edit::Control(f) => &f.key, Edit::Camera(f) => &f.key, Edit::Av(f) => &f.key, Edit::Client(f) => &f.key, Edit::Own(_) => own::KEY } }
    /// Why it cannot go out yet. The rules are those of OvrC's own page.
    fn why_not(&self) -> Option<String> {
        let name = |n: &str, most: usize| if n.trim().is_empty() { Some("It needs a name".to_string()) } else if n.trim().chars().count() > most { Some(format!("A name has at most {most} characters")) } else { None };
        const SAME: &str = "Nothing is different yet";
        match self {
            Edit::Name { was, name: n, .. } => name(n, 30).or_else(|| (n.trim() == was).then(|| SAME.into())),
            Edit::Note { was, note, .. } => (note.trim() == was).then(|| SAME.into()),
            Edit::Room { was, room, .. } => if room.is_empty() { Some("Choose a room".into()) } else { (room == was).then(|| SAME.into()) },
            Edit::Net(f) => f.why_not(),
            Edit::Power(f) => f.why_not(),
            Edit::Wifi(f) => f.why_not(),
            Edit::Control(f) => f.why_not(),
            Edit::Camera(f) => f.why_not(),
            Edit::Av(f) => f.why_not(),
            Edit::Client(f) => f.why_not(),
            Edit::Own(f) => f.why_not(),
            Edit::Port { was, name: n, .. } => name(n, 30).or_else(|| (n.trim() == was.name).then(|| SAME.into())),
            Edit::Outlet { was, name: n, delay, .. } => {
                if n.trim() != was.name && let Some(t) = name(n, 31) { return Some(t) }
                if n.contains(['\'', '"', ';', '/', '\\']) { return Some("The name cannot have ' \" ; / or \\ in it".into()) }
                if !delay.trim().is_empty() && !delay.trim().parse::<i64>().is_ok_and(|d| (1..=600).contains(&d)) { return Some("The wait is 1 to 600 seconds".into()) }
                (self.call().1.as_object().is_some_and(|o| o.len() == 2)).then(|| SAME.into())
            }
        }
    }
    /// Only what is different.
    fn call(&self) -> (&'static str, Value) {
        match self {
            Edit::Name { device, name, .. } => ("device_change", json!({ "device": device, "name": name.trim() })),
            Edit::Note { device, note, .. } => ("device_change", json!({ "device": device, "note": note.trim() })),
            Edit::Room { device, location, room, .. } => ("device_room", json!({ "location": location, "devices": [device], "room": room })),
            Edit::Net(f) => f.call(),
            Edit::Power(f) => f.call(),
            Edit::Wifi(f) => f.call(),
            Edit::Control(f) => f.call(),
            Edit::Camera(f) => f.call(),
            Edit::Av(f) => f.call(),
            Edit::Client(f) => f.call(),
            Edit::Own(f) => f.call(),
            Edit::Port { device, was, name } if was.network => ("port_network", json!({ "device": device, "port": was.port, "do": "name", "name": name.trim() })),
            Edit::Port { device, was, name } => ("port_change", json!({ "device": device, "port": was.port, "name": name.trim() })),
            Edit::Outlet { device, was, name, mode, delay } => {
                let mut a = json!({ "device": device, "outlet": was.outlet });
                if name.trim() != was.name { a["name"] = json!(name.trim()) }
                if *mode != was.mode { a["mode"] = json!(mode) }
                if let Some(d) = delay.trim().parse::<i64>().ok().filter(|d| was.delay != Some(*d)) { a["delay"] = json!(d) }
                ("outlet_change", a)
            }
        }
    }
    fn ui(&mut self, ui: &mut Ui) {
        let line = |ui: &mut Ui, label: &str, t: &mut String| { ui.label(label); controls::named(controls::start_here(controls::field(ui, t, "", 0.0)), label); };
        match self {
            Edit::Net(f) => f.ui(ui),
            Edit::Power(f) => f.ui(ui),
            Edit::Wifi(f) => f.ui(ui),
            Edit::Control(f) => f.ui(ui),
            Edit::Camera(f) => f.ui(ui),
            Edit::Av(f) => f.ui(ui),
            Edit::Client(f) => f.ui(ui),
            Edit::Own(f) => f.ui(ui),
            Edit::Name { was, name, .. } => { if !was.is_empty() { controls::hint(ui, &format!("Now: {was}")); } line(ui, "New name", name) }
            Edit::Note { name, note, .. } => { controls::hint(ui, name); controls::lines(ui, note, "Note", "What the next one should know about it", 4); }
            Edit::Room { name, room, rooms, .. } => {
                controls::hint(ui, name);
                let all: Vec<(String, &str)> = rooms.iter().map(|r| (r.id.clone(), r.name.as_str())).collect();
                controls::row(ui, "Room", |ui| controls::choice(ui, "Room", room, &all, 220.0));
            }
            Edit::Port { was, name, .. } => {
                controls::hint(ui, &if was.on.is_empty() { was.label.clone() } else { format!("{}: {}", was.label, things(&was.on)) });
                line(ui, "New name", name);
                if let [t] = &was.on[..] && *name != t.name && controls::link(ui, &format!("Name it after what is plugged in: {}", t.name)).clicked() { *name = t.name.chars().take(30).collect() }
            }
            Edit::Outlet { was, name, mode, delay, .. } => {
                controls::hint(ui, &if was.plugged.is_empty() { format!("Outlet {}", was.number()) } else { format!("Outlet {}: {}", was.number(), things(&was.plugged)) });
                line(ui, "Name", name);
                // Only one that is good as the name of an outlet.
                if let [t] = &was.plugged[..] && *name != t.name && !t.name.contains(['\'', '"', ';', '/', '\\']) && controls::link(ui, &format!("Name it after what is plugged in: {}", t.name)).clicked() { *name = t.name.chars().take(31).collect() }
                if !was.modes.is_empty() {
                    let all: Vec<(String, &str)> = was.modes.iter().map(|m| (m.clone(), mode_name(m))).collect();
                    controls::row(ui, "What it may do", |ui| controls::choice(ui, "What it may do", mode, &all, 220.0));
                    controls::hint(ui, match mode.as_str() { "RESET_ONLY" => "It can only be restarted, never switched off. Right for the modem, the router and the switch.", "DISABLED" => "Nobody can switch it from OvrC.", _ => "It can be switched on, off and restarted." });
                }
                if was.delay.is_some() {
                    controls::row(ui, "Wait before it comes on", |ui| { controls::named(controls::field(ui, delay, "", 70.0), "Wait before it comes on"); ui.label("seconds"); });
                    controls::hint(ui, "After a power cut. Each outlet needs its own, so that they do not all come on at once.");
                }
            }
        }
    }
}
/// What has no name yet and carries one thing that has one. `plain`: an outlet, which takes fewer signs.
fn free_names<'a>(all: impl Iterator<Item = (Value, &'a str, &'a [Thing])>, most: usize, plain: bool) -> Vec<Value> {
    all.filter_map(|(at, name, on)| match on {
        [t] if name.is_empty() => { let n: String = t.name.chars().filter(|c| !plain || !['\'', '"', ';', '/', '\\'].contains(c)).take(most).collect(); (!n.trim().is_empty()).then(|| json!({ "at": at, "name": n.trim() })) }
        _ => None,
    }).collect()
}
fn name_all(ui: &mut Ui, device: &str, what: &str, names: Vec<Value>, on: bool, why: &str) -> Option<Act> {
    if names.is_empty() { return None }
    controls::button_with(ui, Icon::Edit, &if names.len() == 1 { format!("Name 1 {} after what is plugged in...", what.trim_end_matches('s')) } else { format!("Name {} {what} after what is plugged in...", names.len()) }, controls::Tone::Normal, on, why).on_hover_text("Only those without a name. It shows each of them before it is sent").clicked().then(|| ask(device, "names_write", json!({ "device": device, "names": names })))
}
/// The names OvrC's page gives the modes.
fn mode_name(m: &str) -> &str { match m { "NORMAL" => "Normal", "ENABLED" => "Enabled", "DISABLED" => "Disabled", "RESET_ONLY" => "Network device (restart only)", m => m } }
pub fn things(all: &[Thing]) -> String { all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ") }
fn when(at: i64) -> String { if at > 0 { format!(", {}", ago(at)) } else { String::new() } }
fn bells(ui: &mut Ui, whose: &str, on: bool, why: &str, mut go: impl FnMut(bool)) {
    for (t, b) in [("Notifications on...", true), ("Notifications off...", false)] { if controls::button_with(ui, Icon::None, t, controls::Tone::Quiet, on, why).on_hover_text(format!("For all devices of {whose}. It says how many before it does it")).clicked() { go(b) } }
}
/// Nothing is there yet: still reading, or why not. True: try again.
fn waiting<T: serde::de::DeserializeOwned>(ui: &mut Ui, k: &Kept<T>, text: &str) -> bool {
    match &k.error {
        Some(e) if !k.busy() => { let (t, x) = trouble(e); states::note(ui, Icon::Warning, &format!("{t}. {x}")); controls::button(ui, Icon::Refresh, "Try again").clicked() }
        _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, text); }); false }
    }
}
fn events(ui: &mut Ui, k: &Kept<Happened>, most: usize) {
    let Some(h) = &k.now else {
        match &k.error { Some(e) => states::note(ui, Icon::Warning, &trouble(e).1), None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading..."); }); } }
        return;
    };
    if h.items.is_empty() { controls::hint(ui, &h.says); }
    for x in h.items.iter().take(most) {
        ui.horizontal_wrapped(|ui| {
            if x.at > 0 { controls::hint(ui, &ago(x.at)); }
            ui.add(egui::Label::new(if x.name.is_empty() { x.says.clone() } else { format!("{}: {}", x.name, x.says) }).wrap());
            if x.by_person == Some(true) { controls::hint(ui, "by a person"); }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn outlet() -> Outlet { super::super::shapes::read(json!({ "outlet": 2, "name": "Fan", "mode": "NORMAL", "modes": ["NORMAL", "RESET_ONLY"], "delay": 4 })).unwrap() }
    #[test]
    fn a_name_that_somebody_gave_stays() {
        let on = |n: &str| vec![Thing { id: "x".into(), name: n.into() }];
        let (a, b, two) = (on("TV / Den"), on("Amp"), [on("One"), on("Two")].concat());
        let all = [(json!(1), "", &a[..]), (json!(2), "Mine", &b[..]), (json!(3), "", &two[..]), (json!(4), "", &[][..])];
        assert_eq!(free_names(all.into_iter(), 31, true), [json!({ "at": 1, "name": "TV  Den" })]);
    }
    #[test]
    fn only_what_is_different_goes_out() {
        let Edit::Outlet { device, was, .. } = Edit::outlet("a", &outlet()) else { panic!() };
        let e = |name: &str, mode: &str, delay: &str| Edit::Outlet { device: device.clone(), was: was.clone(), name: name.into(), mode: mode.into(), delay: delay.into() };
        assert_eq!(e("Fan", "NORMAL", "4").why_not().unwrap(), "Nothing is different yet");
        assert_eq!(e("Fan 2", "NORMAL", "4").call().1, json!({ "device": "a", "outlet": 2, "name": "Fan 2" }));
        assert_eq!(e("Fan", "RESET_ONLY", "9").call().1, json!({ "device": "a", "outlet": 2, "mode": "RESET_ONLY", "delay": 9 }));
        assert!(e("A/B", "NORMAL", "4").why_not().unwrap().contains("cannot have") && e("Fan", "NORMAL", "700").why_not().unwrap().contains("1 to 600"));
    }
}
