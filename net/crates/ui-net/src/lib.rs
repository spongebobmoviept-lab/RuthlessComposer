//! Two pages of the program that work without a controller. Network: one list of everything on the network where this
//! computer is, and the tools around it. OvrC (`ovrc_tab.rs`): the customers of the dealer, wherever they are.
//!
//! `list.rs` holds the devices for all pages, every other file is one page.
mod cameras;
mod control4;
mod device;
mod dhcp;
mod known;
mod list;
mod nets;
mod ovrc;
mod ovrc_tab;
mod ping;
mod project;
mod room;
mod rows;
mod scan;
mod site;
mod speed;
mod terminal;
mod through;
mod tools;
mod unifi;
mod wifi;
mod words;

use area::{Area, Command, Cx, LiveEvent, Module, Msg, op_set};
use egui::{Key, Modifiers, Ui};
use kit::{Icon, Size, controls, pane, split};

#[cfg(unix)]
pub use c4_area_net::outside;

pub fn module() -> Module {
    let ovrc = ovrc::Shared::default();
    Module::new().area(Net { ovrc: ovrc.clone(), ..Default::default() }).area(ovrc_tab::OvrcTab::new(ovrc)).ops(op_set!(c4_area_net)).ops(op_set!(c4_area_ovrc))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page { #[default] Scan, Control4, Cameras, Ping, Speed, Wifi, Terminal, Tools }
/// The page, its name, its icon, its command, and what the command search finds it by.
const PAGES: &[(Page, &str, Icon, &str, &str)] = &[
    (Page::Scan, "Devices", Icon::List, "net.devices", "Network devices (IP scan)"), (Page::Control4, "Control4", Icon::Controller, "net.control4", "Control4 on the network (SDDP)"),
    (Page::Cameras, "Cameras", Icon::Camera, "net.cameras", "Cameras (ONVIF)"), (Page::Ping, "Ping", Icon::Sensor, "net.ping", "Ping, trace route and DNS"),
    (Page::Speed, "Speed", Icon::Gauge, "net.speed", "Speed test"), (Page::Wifi, "Wi-Fi", Icon::Wifi, "net.wifi", "Wi-Fi (WiFi analyzer)"),
    (Page::Terminal, "Terminal", Icon::Serial, "net.terminal", "Terminal (SSH, Telnet, serial)"), (Page::Tools, "Tools", Icon::AreaTools, "net.tools", "More network tools"),
];
/// Every page as a command. The open one has a tick. The single tools stand in no menu, but the
/// command search finds them.
fn pages(open: Option<Page>) -> Vec<Command> {
    let pages = PAGES.iter().map(|(p, _, icon, id, title)| {
        // "Network" is a page of the Tools area in this menu.
        let c = Command::new(id, *title, *icon).menu("Tools/Network tools");
        if let Some(o) = open { c.checked(o == *p) } else { c }
    });
    pages.chain(tools::all().map(|(_, _, icon, id, title)| Command::new(id, *title, *icon))).collect()
}

/// What one page wants from another.
pub enum Go { Page(Page), /** The tab OvrC as it is. */ Ovrc, /** The house of the open project there. */ OvrcHouse, Scan, /** Begin a list for the house of the open project. */ NewJob, /** A tool, by its command. */ Tool(&'static str), Camera(String), Device(i64), Watch(String), Trace(String), Terminal { kind: &'static str, host: String, model: String, /** Another port than the usual one. */ port: Option<u16> }, Switch(String), Speed(String), Outlets(String), Reserve(site::Want) }

#[derive(Default)]
pub struct Net {
    page: Page,
    list: list::List,
    /// The job that the pages know.
    job: String,
    /// Another area wants to see the device at this address.
    wanted: Option<String>,
    project: project::Project,
    scan: scan::Scan,
    control4: control4::Control4,
    /// For the device that is open here. Its own place is the tab OvrC.
    ovrc: ovrc::Shared,
    cameras: cameras::Cameras,
    ping: ping::Ping,
    speed: speed::Speed,
    wifi: wifi::Wifi,
    terminal: terminal::Terminal,
    tools: tools::Tools,
    /// The frame in which this page was drawn last: events are only sent while it is on screen.
    drawn: u64,
}

/// A part of a page with fields. egui knows a field by its place: with one line more above it, it
/// would be another field, and somebody who types there would lose the keyboard.
pub fn steady<R>(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R { ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::unique(("net", id))), add).inner }

/// After a sign-in that should be remembered: say so when that was not possible, and why.
pub fn signed_in(cx: &Cx, v: &area::Value, keep: bool) {
    let kept = v["kept"].as_str().unwrap_or("");
    if keep && !kept.starts_with("in the") { cx.ok(format!("Signed in. It is kept {kept}")) }
}

/// Nothing is here yet, and the one button that changes that. True when it was pressed.
pub fn nothing(ui: &mut Ui, icon: Icon, title: &str, text: &str, (go, does): (Icon, &str)) -> bool {
    let r = ui.available_rect_before_wrap();
    ui.advance_cursor_after_rect(r);
    // The words and the button together stand a bit above the middle, like the other empty pages.
    let top = (r.center().y - r.height() * 0.08 - 85.0).max(r.top());
    let part = |top: f32, height: f32| egui::UiBuilder::new().id_salt(("nothing", height as i32)).max_rect(egui::Rect::from_min_size(egui::pos2(r.left(), top), egui::vec2(r.width(), height)));
    kit::states::empty(&mut ui.new_child(part(top + 10.0, 130.0)), icon, title, text);
    ui.new_child(part(top + 118.0, 40.0)).vertical_centered(|ui| controls::primary(ui, go, does).clicked()).inner
}

impl Net {
    /// Another job is another house, often with the same addresses. What was learned about the
    /// devices of the first one must not stand there as if it were known of these.
    fn other_house(&mut self) {
        self.cameras = Default::default();
        self.scan.other_house();
        self.control4.other_house();
        self.speed.other_house();
        self.tools.other_house();
    }
    fn go(&mut self, g: Go, cx: &mut Cx) {
        match g {
            Go::Page(p) => self.page = p,
            Go::Ovrc => cx.publish(Msg::Show("ovrc")),
            Go::OvrcHouse => { self.ovrc.borrow_mut().this_house(); cx.publish(Msg::Show("ovrc")) }
            Go::Scan => { self.page = Page::Scan; self.scan.begin(cx) }
            Go::NewJob => { self.page = Page::Scan; self.scan.new_job(&self.list, &self.project) }
            Go::Tool(id) => self.open(id),
            Go::Camera(ip) => { self.page = Page::Cameras; self.cameras.open(&ip) }
            Go::Device(id) => { self.page = Page::Scan; self.scan.select(id) }
            Go::Watch(ip) => { self.page = Page::Ping; self.ping.watch(cx, &ip) }
            Go::Trace(ip) => { self.page = Page::Ping; self.ping.trace(cx, &ip) }
            Go::Terminal { kind, host, model, port } => { self.page = Page::Terminal; self.terminal.prepare(kind, &host, &model, port) }
            Go::Speed(ip) => { self.page = Page::Speed; self.speed.to(&ip) }
            Go::Outlets(ip) => { self.page = Page::Tools; self.tools.outlets(&ip) }
            Go::Reserve(w) => { self.page = Page::Tools; self.tools.reserve(w) }
            Go::Switch(ip) => { self.page = Page::Tools; self.tools.switch(&ip) }
        }
    }
    fn nav(&mut self, ui: &mut Ui) {
        controls::pane_title(ui, "Network", |_| {});
        ui.add_space(6.0);
        for (p, name, icon, ..) in PAGES {
            let count = match p { Page::Scan => self.list.here().count(), Page::Control4 => control4::found(&self.list), Page::Cameras => self.list.rows.iter().filter(|d| cameras::is_camera(d)).count(), Page::Ping => self.ping.count(), Page::Speed => self.speed.count(), Page::Wifi => self.wifi.count(), Page::Terminal => self.terminal.count(), Page::Tools => self.tools.count() };
            if site::nav_row(ui, name, *icon, self.page == *p, count) { self.page = *p }
        }
    }
}

impl Net {
    /// The page or the tool with this command.
    fn open(&mut self, id: &str) { if let Some(p) = PAGES.iter().find(|p| p.3 == id) { self.page = p.0 } else if self.tools.open(id) { self.page = Page::Tools } }
}
impl Area for Net {
    fn key(&self) -> &'static str { "net" }
    fn name(&self) -> &'static str { "Network" }
    fn icon(&self) -> Icon { Icon::Hub }
    /// Between Drivers (70) and Guides (75).
    fn order(&self) -> i32 { 72 }
    fn alone(&self) -> bool { true }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let frame = cx.ctx.cumulative_frame_nr();
        // The program was somewhere else, and events only go to the area on the screen.
        if frame > self.drawn + 2 || !self.list.loaded && self.drawn == 0 { self.list.reload(); self.terminal.again() }
        self.drawn = frame;
        self.list.poll(cx);
        if self.job != self.list.job {
            if !self.job.is_empty() { self.other_house() }
            self.job = self.list.job.clone();
        }
        if self.list.loaded && let Some(ip) = self.wanted.take() {
            match self.list.rows.iter().find(|d| d.ip == ip || d.also.contains(&ip)) { Some(d) => self.scan.select(d.id), None => cx.ok(format!("{ip} is not in this list. A scan looks for it")) }
        }
        self.project.poll(cx, &self.list);
        self.project.dialogs(cx, &self.list);
        let [nav, main] = split::columns(ui, "net", [Size::Fixed(168.0, 130.0), Size::Rest(560.0)]);
        pane(ui, nav, |ui| self.nav(ui));
        if self.page != Page::Scan { self.scan.detail.save(cx) }
        let mut go = None;
        pane(ui, main, |ui| match self.page {
            Page::Scan => self.scan.ui(ui, cx, &mut self.list, &mut self.project, &self.ovrc, &mut go),
            Page::Control4 => self.control4.ui(ui, cx, &self.list, &mut self.project, &mut go),
            Page::Cameras => self.cameras.ui(ui, cx, &self.list, &mut go),
            Page::Ping => self.ping.ui(ui, cx, &self.list, &mut go),
            Page::Speed => self.speed.ui(ui, cx, &self.list, &mut go),
            Page::Wifi => self.wifi.ui(ui, cx, &self.list.job),
            Page::Terminal => self.terminal.ui(ui, cx, &self.list),
            Page::Tools => self.tools.ui(ui, cx, &self.list, &mut go),
        });
        if let Some(w) = self.project.wish.take() { go = Some(Go::Reserve(w)) }
        if let Some(g) = go { self.go(g, cx) }
    }
    fn anywhere(&self) -> Vec<Command> { pages(None) }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Other { to: "net", .. }) }
    /// Another area can open a page or a tool here by its command, `Msg::Other { to: "net", what: "open", data: "net.cameras" }`, or ask for
    /// something with an address, `what`: `device`, `camera`, `outlets`, `ping`, `route`, `terminal` or `reach` (does a controller answer there?), `data`:
    /// `{ "address": "10.0.0.5" }`. Send `Msg::Show("net")` first.
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        let Msg::Other { what, data, .. } = m else { return };
        let ip = data["address"].as_str().unwrap_or("").to_string();
        match what {
            "open" => self.open(data.as_str().unwrap_or("")),
            "device" => { self.page = Page::Scan; self.wanted = Some(ip) }
            "camera" => self.go(Go::Camera(ip), cx),
            "outlets" => self.go(Go::Outlets(ip), cx),
            "reach" => { self.page = Page::Control4; self.control4.reach(cx, &ip) }
            "ping" => self.go(Go::Watch(ip), cx),
            "route" => self.go(Go::Trace(ip), cx),
            "terminal" => self.go(Go::Terminal { kind: "ssh", host: ip, model: data["model"].as_str().unwrap_or("").into(), port: None }, cx),
            _ => {}
        }
    }
    fn commands(&self, _: &Cx) -> Vec<Command> {
        let on = self.list.status.running;
        let mut all = pages(Some(self.page));
        all.extend([
            Command::new("net.scan", "Scan the network", Icon::Search).menu("Tools").key(Modifiers::COMMAND, Key::R).only_if(!on, "A scan is running"),
            Command::new("net.stop", "Stop the scan", Icon::Stop).menu("Tools").only_if(on, "No scan is running"),
            Command::new("net.export", "Export the device list...", Icon::Export).menu("Tools").only_if(!self.list.rows.is_empty(), "There is nothing to export yet"),
        ]);
        all
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id { "net.scan" => { self.page = Page::Scan; self.scan.start(cx, None) } "net.stop" => self.scan.stop(cx), "net.export" => self.scan.export(cx, "xlsx"), id => self.open(id) }
    }
    fn events(&self) -> &'static [&'static str] { &["net."] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) { match e.name.as_str() { "net.devices" => self.list.event(e), "net.ports" => self.list.checked(&e.data), "net.trace" => self.ping.step(&e.data), "net.term" => self.terminal.event(&e.data), "net.file" => self.terminal.way(&e.data, cx), "net.heard" => self.tools.heard(), "net.said" => self.control4.heard(), "net.nets" => self.scan.nets.found(&e.data), "net.speed" => self.speed.step(&e.data), _ => {} } }
}
