//! The small tools: a list at the left, one of them at the right.
use crate::list::{List, whole};
use crate::ping::length;
use crate::room::{self, Chip, chips, squeeze};
use crate::{Go, words};
use crate::site::{Leases, Outlets, Sip, Want, nav_row};
use area::{Cx, Job, Jobs, Msg, Value, json};
use egui::{Align, Key, Layout, RichText, Ui, vec2};
use kit::theme::{body_medium, mono};
use kit::{Icon, Size, colors, controls, pane, scroll, split, states};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum Tab { #[default] Outlets, Leases, Dhcp, Ports, Unifi, Own, Sip, Mac, Subnet, Web, Snmp, Listen, Share }
/// A tool, its name in the list, its icon, its command, and what the command search finds it by.
type Tool = (Tab, &'static str, Icon, &'static str, &'static str);
const SITE: &[Tool] = &[
    (Tab::Outlets, "Power outlets", Icon::Outlet, "net.outlets", "Power outlets (WattBox)"), (Tab::Leases, "Fixed addresses", Icon::Lock, "net.leases", "Fixed addresses (DHCP reservations)"), (Tab::Dhcp, "Address servers", Icon::Hub, "net.dhcp", "Address servers (DHCP check)"),
    (Tab::Ports, "Switch ports", Icon::Network, "net.ports", "Switch ports"), (Tab::Unifi, "UniFi", Icon::NetworkSwitch, "net.unifi", "UniFi devices and ports (sign in)"), (Tab::Own, "Ports in use", Icon::Computer, "net.own_ports", "Ports in use on this computer (Port Checker)"), (Tab::Sip, "Phone sign-in", Icon::Phone, "net.sip", "Phone sign-in test (SIP)"), (Tab::Mac, "MAC and wake", Icon::Power, "net.mac", "MAC address and wake up"),
];
const MORE: &[Tool] = &[
    (Tab::Subnet, "Subnet", Icon::Grid, "net.subnet", "Subnet calculator"), (Tab::Web, "Web request", Icon::Cloud, "net.web", "Web request (HTTP)"), (Tab::Snmp, "SNMP", Icon::Database, "net.snmp", "SNMP"),
    (Tab::Listen, "Listen", Icon::Sensor, "net.listen", "Listen for messages (UDP, TCP)"), (Tab::Share, "Share a folder", Icon::Folder, "net.share", "Share a folder (web, TFTP)"),
];
pub(crate) fn all() -> impl Iterator<Item = &'static Tool> { SITE.iter().chain(MORE) }
enum Todo { Mac, Wake, Web, Snmp, Ports, Service }

#[derive(Default)]
pub struct Tools {
    tab: Tab,
    outlets: Outlets,
    /// A port of a switch that OvrC has is restarted there.
    through: crate::through::Through,
    leases: Leases,
    dhcp: crate::dhcp::Dhcp,
    sip: Sip,
    jobs: Jobs<Todo>,
    text: [String; 7],
    subnet: Option<Result<Value, String>>,
    mac: Option<Result<Value, String>>,
    web: Option<Result<Value, String>>,
    snmp: Option<Result<Value, String>>,
    ports: Option<Result<Value, String>>,
    /// The switch in OvrC whose ports are shown.
    theirs: Option<String>,
    unifi: crate::unifi::Page,
    /// The address belongs to a UniFi switch, whose ports are shown.
    in_unifi: bool,
    restart: crate::unifi::Restart,
    find: String,
    method: String,
    body: String,
    community: String,
    udp: bool,
    folder: String,
    how: String,
    services: Value,
    reading: Option<Job>,
    read_at: Option<Instant>,
}
fn enter(ui: &Ui, r: &egui::Response) -> bool { r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) }
fn line(ui: &mut Ui, k: &str, v: &str) { controls::row(ui, k, |ui| { ui.horizontal(|ui| { controls::code(ui, v); if controls::icon_button(ui, Icon::Copy, &format!("Copy {k}")).clicked() { ui.ctx().copy_text(v.into()); kit::toast::ok(ui.ctx(), format!("Copied {v}")) } }); }) }

impl Tools {
    pub fn count(&self) -> usize { self.services["services"].as_array().map_or(0, |s| s.iter().filter(|s| s["kind"] != "speed").count()) }
    /// The tool with this command. False: there is none.
    pub fn open(&mut self, id: &str) -> bool { all().find(|t| t.3 == id).map(|t| self.tab = t.0).is_some() }
    pub fn switch(&mut self, ip: &str) { self.tab = Tab::Ports; self.text[3] = ip.into(); self.ports = None }
    pub fn outlets(&mut self, ip: &str) { self.tab = Tab::Outlets; self.outlets.to(ip) }
    pub fn reserve(&mut self, w: Want) { self.tab = Tab::Leases; self.leases.want(w) }
    pub fn heard(&mut self) { self.read_at = None }
    pub fn other_house(&mut self) {
        (self.outlets, self.leases, self.sip, self.community) = Default::default();
        self.dhcp = Default::default();
        (self.web, self.snmp, self.ports, self.theirs, self.in_unifi) = (None, None, None, None, false);
        self.restart = Default::default();
        for i in [2, 3, 4] { self.text[i].clear() }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        for (t, r) in self.jobs.done() {
            let r = r.map_err(|e| e.message);
            match t {
                Todo::Mac => self.mac = Some(r),
                Todo::Web => self.web = Some(r),
                Todo::Snmp => self.snmp = Some(r),
                Todo::Ports => self.ports = Some(r),
                Todo::Wake => match r { Ok(_) => cx.ok("Sent. A computer needs up to a minute, and it must be set up to wake"), Err(e) => kit::toast::error(cx.ctx, e) },
                Todo::Service => { self.read_at = None; if let Err(e) = r { kit::toast::error(cx.ctx, e) } }
            }
        }
        if let Some(r) = self.reading.as_mut().and_then(|j| j.take()) { self.reading = None; if let Ok(v) = r { self.services = v } }
        if self.reading.is_none() && self.read_at.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) { self.read_at = Some(Instant::now()); self.reading = Some(cx.run("net", "services", json!({}))) }
        let [left, right] = split::columns(ui, "net.tools", [Size::Fixed(room::scaled(176.0), 140.0), Size::Rest(420.0)]);
        let running = |kinds: &[&str]| self.services["services"].as_array().into_iter().flatten().filter(|s| kinds.contains(&s["kind"].as_str().unwrap_or(""))).count();
        let (hears, shares) = (running(&["udp", "tcp"]), running(&["web", "tftp"]));
        pane(ui, left, |ui| {
            controls::pane_title(ui, "Tools", |_| {});
            ui.add_space(6.0);
            // In a small window they do not all have room.
            scroll(ui, "tools", |ui| for (i, group) in [SITE, MORE].into_iter().enumerate() {
                if i > 0 { ui.add_space(5.0); let r = ui.available_rect_before_wrap(); ui.painter().hline(r.left() + 12.0..=r.right() - 12.0, r.top(), egui::Stroke::new(1.0, colors().line)); ui.add_space(6.0); }
                for (t, name, icon, ..) in group { if nav_row(ui, name, *icon, self.tab == *t, match t { Tab::Listen => hears, Tab::Share => shares, _ => 0 }) { self.tab = *t } }
            });
        });
        pane(ui, right, |ui| self.show(ui, cx, list, go));
    }
    /// The words of a tool, and whether they stand in its empty space already.
    fn about(&self) -> (&'static kit::About, bool) {
        match self.tab {
            Tab::Outlets => (&words::OUTLETS, self.outlets.empty()), Tab::Leases => (&words::LEASES, self.leases.empty()), Tab::Dhcp => (&words::DHCP, self.dhcp.empty()), Tab::Ports => (&words::PORTS, self.ports.is_none() && self.theirs.is_none() && !self.in_unifi), Tab::Unifi => (&words::UNIFI, false), Tab::Own => (&words::OWN_PORTS, false),
            Tab::Sip => (&words::SIP, false), Tab::Mac => (&words::MAC, false), Tab::Subnet => (&words::SUBNET, false), Tab::Web => (&words::WEB, self.web.is_none()), Tab::Snmp => (&words::SNMP, self.snmp.is_none()),
            Tab::Listen => (&words::LISTEN, !self.any(&["udp", "tcp"])), Tab::Share => (&words::SHARE, !self.any(&["web", "tftp"])),
        }
    }
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        let name = all().find(|t| t.0 == self.tab).map_or("", |t| t.1);
        controls::pane_title(ui, name, |_| {});
        if let (about, false) = self.about() { crate::words::line(ui, about) }
        // The line above comes and goes; a field in which somebody types stays the same field.
        crate::steady(ui, "tool", |ui| match self.tab { Tab::Outlets => self.outlets.ui(ui, cx, list, go), Tab::Leases => self.leases.ui(ui, cx, list, go), Tab::Dhcp => self.dhcp.ui(ui, cx, list), Tab::Unifi => self.unifi.ui(ui, cx, list, go), Tab::Own => self.own(ui, cx, go), Tab::Sip => self.sip.ui(ui, cx), Tab::Subnet => self.subnet(ui, list), Tab::Mac => self.mac(ui, cx, list), Tab::Web => self.web(ui, cx), Tab::Ports => self.switch_ports(ui, cx, list, go), Tab::Snmp => self.snmp(ui, cx), Tab::Listen => self.listen(ui, cx), Tab::Share => self.share(ui, cx) });
    }

    fn subnet(&mut self, ui: &mut Ui, list: &List) {
        if self.text[0].is_empty() && self.subnet.is_none() && !self.jobs.any() { self.text[0] = list.ranges.split(',').next().filter(|r| r.contains('/')).unwrap_or("192.168.1.0/24").into(); self.subnet = Some(c4_area_net::subnet(&self.text[0]).map_err(|e| e.message)) }
        controls::toolbar(ui, |ui| { controls::hint(ui, "Address and size"); if controls::field(ui, &mut self.text[0], "192.168.1.20/24 or 192.168.1.20 255.255.255.0", 330.0).changed() {
            // Worked out right here: half an address is no mistake that belongs in the log.
            self.subnet = Some(c4_area_net::subnet(&self.text[0]).map_err(|e| e.message));
        } });
        controls::padded(ui, |ui| match &self.subnet {
            Some(Ok(v)) => { let s = |k: &str| v[k].as_str().map_or(v[k].to_string(), str::to_string); for (k, f) in [("Network", format!("{}/{}", s("network"), v["prefix"])), ("Mask", s("mask")), ("First address", s("first")), ("Last address", s("last")), ("Broadcast", s("broadcast")), ("Devices it can hold", s("hosts")), ("Next network", s("next"))] { line(ui, k, &f) } }
            Some(Err(e)) => { controls::hint(ui, e); }
            None => {}
        });
    }

    fn mac(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        controls::toolbar(ui, |ui| if room::first(controls::field(ui, &mut self.text[1], "MAC address or name of a maker", 300.0), &self.text[1]).changed() { if self.text[1].trim().len() > 1 { self.jobs.start(Todo::Mac, cx.run("net", "maker", json!({ "text": self.text[1] }))) } else { self.mac = None } });
        let known: Vec<_> = list.rows.iter().filter(|d| !d.mac.is_empty() && !d.is_me() && matches!(d.kind.as_str(), "computer" | "storage" | "media-player" | "tv")).take(12).cloned().collect();
        if self.mac.is_none() && known.is_empty() { controls::padded(ui, |ui| controls::hint(ui, "Type the first six signs of a MAC address, or all of it.")); return }
        let mut wake = None;
        scroll(ui, "mac", |ui| controls::padded(ui, |ui| {
            match &self.mac {
                Some(Ok(v)) if v["found"].is_array() => {
                    let all = v["found"].as_array().unwrap();
                    if all.is_empty() { controls::hint(ui, "No maker has this in its name."); }
                    for m in all { controls::row(ui, m["maker"].as_str().unwrap_or(""), |ui| { let p: Vec<&str> = m["prefixes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect(); controls::code(ui, &format!("{}{}", p.iter().take(12).copied().collect::<Vec<_>>().join("  "), if p.len() > 12 { format!("  and {} more", p.len() - 12) } else { String::new() })); }) }
                }
                Some(Ok(v)) => {
                    let m = v["maker"].as_str().unwrap_or(if v["random"] == true { "None: the device made this address up itself (phones do, for privacy)" } else { "Not in the public list" });
                    controls::row(ui, "Maker", |ui| ui.label(RichText::new(m).font(body_medium()).color(colors().strong)));
                    if let Some(mac) = v["mac"].as_str() { line(ui, "MAC address", mac); if controls::button(ui, Icon::Power, "Wake it").clicked() { wake = Some(mac.to_string()) } }
                }
                _ => {}
            }
            if !known.is_empty() { controls::heading(ui, "Wake one of these"); for d in &known { ui.horizontal(|ui| { if controls::button(ui, Icon::Power, "Wake").clicked() { wake = Some(d.mac.clone()) } crate::list::kind_icon(&d.kind).show(ui); ui.label(d.label()); controls::hint(ui, &format!("{}  {}", d.ip, d.mac)); }); } }
        }));
        if let Some(m) = wake { self.jobs.start(Todo::Wake, cx.run("net", "wake", json!({ "mac": m }))) }
    }

    fn web(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.method.is_empty() { self.method = "GET".into() }
        let busy = self.jobs.running(|t| matches!(t, Todo::Web));
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Method", &mut self.method, &["GET", "POST", "PUT", "DELETE", "HEAD"].map(|m| (m.to_string(), m)), 90.0);
            let r = room::first(controls::field(ui, &mut self.text[2], "http://192.168.1.20/", (ui.available_width() - 96.0).max(120.0)), &self.text[2]);
            let ok = !busy && !self.text[2].trim().is_empty();
            if (controls::button_with(ui, Icon::Play, "Send", controls::Tone::Primary, ok, "Type an address first").clicked() || enter(ui, &r)) && ok { self.web = None; let mut a = json!({ "url": self.text[2].trim(), "method": self.method }); if !matches!(self.method.as_str(), "GET" | "HEAD") && !self.body.is_empty() { a["body"] = json!(self.body) } self.jobs.start(Todo::Web, cx.run("net", "web_request", a)) }
        });
        let get = matches!(self.method.as_str(), "GET" | "HEAD");
        if self.web.is_none() && !busy && get { words::WEB.fill(ui, &[]); return }
        scroll(ui, "web", |ui| controls::padded(ui, |ui| {
            if !get { controls::named(ui.add(egui::TextEdit::multiline(&mut self.body).font(egui::TextStyle::Monospace).hint_text("What to send").desired_rows(4).desired_width(f32::INFINITY)), "What to send"); }
            if busy { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Waiting for the answer...") }); }
            match &self.web {
                None => {}
                Some(Err(e)) => states::note(ui, Icon::Error, e),
                Some(Ok(v)) => {
                    let n = v["status"].as_u64().unwrap_or(0);
                    ui.horizontal(|ui| { controls::badge(ui, &format!("{n} {}", v["reason"].as_str().unwrap_or("")), if n < 300 { colors().ok } else if n < 400 { colors().info } else { colors().danger }); controls::hint(ui, &format!("{} from {}", kit::say::size(v["size"].as_u64().unwrap_or(0)), v["address"].as_str().unwrap_or(""))); });
                    let t = &v["times"];
                    controls::hint(ui, &[("dns", "Name"), ("connect", "Connection"), ("tls", "Encryption"), ("first_byte", "First answer"), ("total", "Everything")].iter().filter_map(|(k, n)| Some(format!("{n} {}", whole(t[k].as_f64().filter(|x| *x > 0.0)?)))).collect::<Vec<_>>().join("   "));
                    if v["tls"].is_object() { let t = &v["tls"]; let good = t["trusted"] == true; states::note(ui, if good { Icon::Lock } else { Icon::Unlock }, &if good { "The certificate is fine.".to_string() } else { format!("The certificate is not trusted: {}. Usual for a device in the house.", t["why_not"].as_str().unwrap_or("?")) }); }
                    controls::heading(ui, "Headers");
                    let high = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 16.0);
                    for h in v["headers"].as_array().into_iter().flatten() { ui.horizontal_wrapped(|ui| { ui.label(RichText::new(h[0].as_str().unwrap_or("")).font(mono()).color(colors().muted)); controls::code(ui, h[1].as_str().unwrap_or("")); }); }
                    ui.spacing_mut().interact_size.y = high;
                    controls::heading(ui, "Text");
                    let b = v["body"].as_str().unwrap_or("");
                    controls::code(ui, &b.chars().take(20_000).collect::<String>());
                }
            }
        }));
    }

    fn community(&mut self, ui: &mut Ui, width: f32) { room::password(ui, &mut self.community, "Community word", "Community", width); }
    /// The ports that programs on this computer wait on. The same answer as the Port Checker of Tools.
    fn own(&mut self, ui: &mut Ui, cx: &mut Cx, go: &mut Option<Go>) {
        controls::toolbar(ui, |ui| {
            if controls::button(ui, Icon::Refresh, "Read again").clicked() { cx.ops.refresh("tools/computer_ports") }
            if controls::button(ui, Icon::Search, "Ports of a device").on_hover_text("Click a device in the list, then \"Check its ports\"").clicked() { *go = Some(Go::Page(crate::Page::Scan)) }
            if controls::button(ui, Icon::Network, "Ports of a switch").clicked() { self.tab = Tab::Ports }
            if cx.ops.has("tools") && controls::link(ui, "Port Checker").on_hover_text("Opens Tools > Port Checker: the ports the C4 ToolBox looks at").clicked() { cx.publish(Msg::Show("tools")); cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.ports") }) }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { room::search(ui, &mut self.find, "Search port or program", ui.available_width().min(220.0)); });
        });
        let r = cx.read("tools", "computer_ports", json!({}));
        let Some(v) = r.value else { match r.error { Some(e) if !r.busy => controls::padded(ui, |ui| states::note(ui, Icon::Error, &e.message)), _ => states::loading(ui, "Reading the ports of this computer...") } return };
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let find = self.find.trim().to_lowercase();
        scroll(ui, "own ports", |ui| controls::padded(ui, |ui| {
            if find.is_empty() && let Some(all) = v["needs"].as_array().filter(|a| !a.is_empty()) {
                controls::heading(ui, "What this program needs");
                for n in all {
                    let taken = n["free"] != true && n["mine"] != true;
                    ui.horizontal(|ui| {
                        if taken { Icon::Warning.show_with(ui, 14.0, colors().warn) } else { Icon::Ok.show_with(ui, 14.0, colors().ok) };
                        ui.label(RichText::new(format!("{} {}", n["port"], s(n, "kind").to_uppercase())).font(body_medium()));
                        controls::hint(ui, &format!("{}. {}", s(n, "what").trim_end_matches('.'), if n["mine"] == true { "In use by this program, as it should be".into() } else if taken { format!("Taken by {}", Some(s(n, "program")).filter(|p| !p.is_empty()).unwrap_or("another program".into())) } else { "Free".into() }));
                    });
                }
                ui.add_space(8.0);
            }
            let all: Vec<&Value> = v["ports"].as_array().into_iter().flatten().filter(|p| find.is_empty() || p["port"].to_string().contains(&find) || s(p, "program").to_lowercase().contains(&find)).collect();
            controls::heading(ui, &format!("In use now ({})", all.len()));
            if all.is_empty() { controls::hint(ui, "No program waits on such a port."); }
            for p in all { ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(room::scaled(92.0), 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(room::scaled(92.0)); ui.label(RichText::new(format!("{} {}", p["port"], s(p, "kind").to_uppercase())).font(mono())) });
                ui.label(Some(s(p, "program")).filter(|n| !n.is_empty()).unwrap_or("Program not known".into()));
                if p["only_here"] == true { controls::hint(ui, "only for this computer itself"); }
            }); }
        }));
    }
    /// The ports of a switch as OvrC tells them: no sign-in to the switch is needed.
    fn ovrc_ports(&mut self, ui: &mut Ui, cx: &mut Cx, id: &str, go: &mut Option<Go>) {
        let r = cx.read("ovrc", "ports", json!({ "device": id }));
        ui.horizontal(|ui| { controls::heading(ui, "From OvrC"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if controls::link(ui, "Open OvrC").on_hover_text("There a port can be named, and its power switched off").clicked() { *go = Some(Go::OvrcHouse) }); });
        let Some(v) = r.value else { match r.error { Some(e) if !r.busy => states::note(ui, Icon::Warning, &e.message), _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking OvrC..."); }); } } return };
        if v["known"] == false { controls::hint(ui, v["says"].as_str().unwrap_or("OvrC does not know the ports of this switch.")); return }
        let tiles: Vec<Tile> = v["ports"].as_array().into_iter().flatten().map(|p| {
            let on: Vec<&str> = p["on"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
            let watts = p["watts"].as_f64().filter(|w| *w > 0.0).map(|w| format!(", {}", kit::say::watts(w))).unwrap_or_default();
            Tile { name: p["label"].as_str().or(p["name"].as_str()).unwrap_or("Port").into(), up: p["up"].as_bool(), speed: p["speed"].as_str().and_then(|s| s.trim().parse().ok()), slow: false, can: p["can_restart"] == true && !self.through.busy(), more: if on.is_empty() { format!("What hangs on it is not known{watts}") } else { format!("{}{watts}", on.join(", ")) } }
        }).collect();
        if v["ports"].as_array().into_iter().flatten().any(|p| p["can_restart"] == true) { controls::hint(ui, "Click a port to take its power away for a moment: what is plugged in there starts again. It asks first."); ui.add_space(4.0) }
        if let Some(p) = tiles_of(ui, &tiles).and_then(|i| v["ports"].get(i)) { self.through.restart_port(cx, id, p) }
    }
    fn switch_ports(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, go: &mut Option<Go>) {
        let busy = self.jobs.running(|t| matches!(t, Todo::Ports));
        if self.text[3].is_empty() && let Some(d) = list.here().find(|d| d.kind == "switch") { self.text[3] = d.ip.clone() }
        controls::toolbar(ui, |ui| {
            let k = squeeze(ui, 350.0, 180.0);
            room::first(room::field(ui, &mut self.text[3], "Address of the switch", "Address", 180.0 * k), &self.text[3]);
            self.community(ui, 170.0 * k);
            let ok = !busy && !self.text[3].trim().is_empty() && !self.community.is_empty();
            if controls::button_with(ui, Icon::Search, "Read the ports", controls::Tone::Primary, ok, "Type the address and the community word").clicked() { self.jobs.start(Todo::Ports, cx.run("net", "switch_ports", json!({ "address": self.text[3].trim(), "community_secret": self.community }))) }
            if busy { states::busy(ui) }
        });
        // Every switch that is known, found here or in OvrC, one click away.
        let now = self.text[3].trim().to_string();
        let mut all: Vec<Chip> = list.here().filter(|d| d.kind == "switch" && d.ip != now).map(|d| Chip { icon: Icon::NetworkSwitch, text: d.label(), count: 0, on: false, ink: colors().accent, hint: d.ip.clone() }).collect();
        for t in list.known.gear("SWITCH") { if !t.address.is_empty() && t.address != now && !all.iter().any(|c| c.hint == t.address) { all.push(Chip { icon: Icon::Cloud, text: t.name.clone(), count: 0, on: false, ink: colors().info, hint: t.address.clone() }) } }
        for g in list.unifi.switches() { if !g.address.is_empty() && g.address != now && !all.iter().any(|c| c.hint == g.address) { all.push(Chip { icon: Icon::Cloud, text: g.name.clone(), count: 0, on: false, ink: colors().info, hint: g.address.clone() }) } }
        if !all.is_empty() { controls::toolbar(ui, |ui| { controls::hint(ui, "Other switches"); if let Some(i) = chips(ui, &all, usize::MAX, 0.0) { self.switch(&all[i].hint) } }) }
        let at = list.at(&now);
        self.theirs = list.known.gear("SWITCH").find(|t| !now.is_empty() && (t.address == now || at.is_some_and(|d| crate::known::same_mac(&d.mac, &t.mac)))).map(|t| t.id.clone());
        let page = at.and_then(crate::scan::page).map(str::to_string);
        self.restart.poll(cx);
        self.through.poll(cx);
        let in_unifi = list.unifi.switch_at(&now, list);
        self.in_unifi = in_unifi.is_some();
        if self.ports.is_none() && self.theirs.is_none() && !self.in_unifi {
            if busy { return states::loading(ui, "Asking the switch...") }
            if words::PORTS.fill(ui, if page.is_some() { &[(Icon::Jump, "Open its web page")] } else { &[] }).is_some() && let Some(p) = page { cx.ctx.open_url(egui::OpenUrl::new_tab(p)) }
            return;
        }
        let theirs = self.theirs.clone();
        scroll(ui, "ports", |ui| controls::padded(ui, |ui| { if let Some(g) = in_unifi { crate::unifi::ports(ui, cx, &list.unifi, g, &mut self.restart); ui.add_space(8.0) } if let Some(id) = &theirs { self.ovrc_ports(ui, cx, id, go); ui.add_space(8.0) } match &self.ports {
            None => {}
            Some(Err(e)) => states::note(ui, Icon::Error, e),
            Some(Ok(v)) => {
                let all = v["ports"].as_array().cloned().unwrap_or_default();
                for p in all.iter().filter(|p| p["slow"] == true) { states::note(ui, Icon::Warning, &format!("{} only runs at {} Mb. Often a bad cable or plug; some devices have no faster port.", p["name"].as_str().unwrap_or("A port"), p["speed"])) }
                ui.add_space(4.0);
                if theirs.is_some() || in_unifi.is_some() { controls::heading(ui, "From the switch itself") }
                let tiles: Vec<Tile> = all.iter().map(|p| Tile { name: p["name"].as_str().unwrap_or("?").into(), up: p["up"].as_bool(), speed: p["speed"].as_u64(), slow: p["slow"] == true, can: false, more: format!("{}{}", p["label"].as_str().unwrap_or("No label"), p["errors"].as_u64().map_or(String::new(), |e| format!("\nErrors since it started: {e}"))) }).collect();
                tiles_of(ui, &tiles);
            }
        } }));
    }
    fn snmp(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let busy = self.jobs.running(|t| matches!(t, Todo::Snmp));
        controls::toolbar(ui, |ui| {
            let k = squeeze(ui, 520.0, 125.0);
            room::first(controls::field(ui, &mut self.text[4], "Address", 160.0 * k), &self.text[4]);
            self.community(ui, 170.0 * k);
            room::field(ui, &mut self.text[5], "Under (1.3.6.1.2.1.1)", "Under", 190.0 * k);
            let ok = !busy && !self.text[4].trim().is_empty() && !self.community.is_empty();
            if controls::button_with(ui, Icon::Search, "Ask", controls::Tone::Primary, ok, "Type the address and the community word").clicked() { self.jobs.start(Todo::Snmp, cx.run("net", "snmp_walk", json!({ "address": self.text[4].trim(), "community_secret": self.community, "root": self.text[5].trim() }))) }
            if busy { states::busy(ui) }
        });
        if self.snmp.is_none() { return if busy { states::loading(ui, "Asking...") } else { words::SNMP.fill(ui, &[]); } }
        scroll(ui, "snmp", |ui| controls::padded(ui, |ui| match &self.snmp {
            None => {}
            Some(Err(e)) => states::note(ui, Icon::Error, e),
            Some(Ok(v)) => {
                let all = v["values"].as_array().cloned().unwrap_or_default();
                if all.is_empty() { controls::hint(ui, "It has nothing under this number."); }
                ui.spacing_mut().interact_size.y = 18.0;
                for x in all {
                    let oid = x["oid"].as_str().unwrap_or("");
                    let (name, says) = in_words(oid, x["value"].as_str().unwrap_or(""));
                    controls::row(ui, &name, |ui| { controls::code(ui, &says).on_hover_text(oid); })
                }
            }
        }));
    }

    fn running(&mut self, ui: &mut Ui, cx: &mut Cx, kinds: &[&str]) {
        for s in self.services["services"].as_array().cloned().unwrap_or_default().iter().filter(|s| kinds.contains(&s["kind"].as_str().unwrap_or(""))) {
            controls::card(ui, s["about"].as_str().unwrap_or(""), |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| for a in s["addresses"].as_array().into_iter().flatten().filter_map(Value::as_str) { ui.horizontal(|ui| { controls::code(ui, a); if controls::icon_button(ui, Icon::Copy, "Copy").clicked() { ui.ctx().copy_text(a.into()) } }); });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if controls::danger(ui, Icon::Stop, "Stop").clicked() { self.jobs.start(Todo::Service, cx.run("net", "service_stop", json!({ "id": s["id"] }))) });
                });
                let heard = s["heard"].as_array().cloned().unwrap_or_default();
                if heard.is_empty() { controls::hint(ui, "Nothing came yet"); }
                for h in heard.iter().take(200) {
                    let text = h["text"].as_str().unwrap_or("");
                    let odd = text.contains('\u{fffd}');
                    ui.horizontal_top(|ui| { controls::hint(ui, &format!("{}  {}", crate::list::clock(h["at"].as_i64().unwrap_or(0)), h["from"].as_str().unwrap_or(""))); controls::code(ui, if odd { h["hex"].as_str().unwrap_or("") } else { text }).on_hover_text(h["hex"].as_str().unwrap_or("")); });
                }
            });
            ui.add_space(8.0);
        }
    }
    fn listen(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.udp, &[(false, "TCP"), (true, "UDP")]);
            let r = controls::field(ui, &mut self.text[6], "Port", 90.0);
            let port = self.text[6].trim().parse::<u16>().ok().filter(|p| *p > 0);
            if controls::button_with(ui, Icon::Play, "Listen", controls::Tone::Primary, port.is_some(), "Type a port").clicked() || enter(ui, &r) && port.is_some() { self.jobs.start(Todo::Service, cx.run("net", "listen", json!({ "kind": if self.udp { "udp" } else { "tcp" }, "port": port }))) }
            if controls::button(ui, Icon::Log, "Syslog").on_hover_text("UDP port 5514. Set the device to send its log there.").clicked() { self.jobs.start(Todo::Service, cx.run("net", "listen", json!({ "kind": "udp", "port": 5514 }))) }
        });
        if !self.any(&["udp", "tcp"]) { words::LISTEN.fill(ui, &[]); return }
        scroll(ui, "listen", |ui| controls::padded(ui, |ui| self.running(ui, cx, &["udp", "tcp"])));
    }
    fn any(&self, kinds: &[&str]) -> bool { self.services["services"].as_array().into_iter().flatten().any(|s| kinds.contains(&s["kind"].as_str().unwrap_or(""))) }
    fn share(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.how.is_empty() { self.how = "web".into() }
        for f in ui.input(|i| i.raw.dropped_files.clone()) { { let p = f.path(); self.folder = if p.is_dir() { p } else { p.parent().unwrap_or(p) }.display().to_string() } }
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.how, &[("web".to_string(), "Web"), ("tftp".into(), "TFTP")]);
            controls::field(ui, &mut self.folder, "Folder, or drop one here", (ui.available_width() - 100.0).max(120.0));
            if controls::button_with(ui, Icon::Play, "Share", controls::Tone::Primary, !self.folder.trim().is_empty(), "Choose a folder").clicked() { self.jobs.start(Todo::Service, cx.run("net", "share_folder", json!({ "kind": self.how, "folder": self.folder.trim() }))) }
        });
        if !self.any(&["web", "tftp"]) { words::SHARE.fill(ui, &[]); return }
        scroll(ui, "share", |ui| controls::padded(ui, |ui| { states::note(ui, Icon::Info, "Everybody on the network can read this folder until you stop it. Nobody can change it."); ui.add_space(6.0); self.running(ui, cx, &["web", "tftp"]) }));
    }
}
/// One port of a switch. `speed` in Mb/s. `can`: a click on it does something.
pub(crate) struct Tile { pub name: String, pub up: Option<bool>, pub speed: Option<u64>, pub slow: bool, pub can: bool, pub more: String }
/// The one that was clicked.
pub(crate) fn tiles_of(ui: &mut Ui, all: &[Tile]) -> Option<usize> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (i, p) in all.iter().enumerate() {
            let c = colors();
            let (r, resp) = ui.allocate_exact_size(vec2(104.0, 58.0), if p.can { egui::Sense::click() } else { egui::Sense::hover() });
            let (ink, says) = match (p.up, p.speed) { (Some(false), _) => (c.faint, "No link".to_string()), (None, _) => (c.muted, "Not known".into()), (_, Some(s)) if s >= 1000 => (c.ok, format!("{} Gb", s as f64 / 1000.0)), (_, Some(s)) if s > 0 => (if p.slow { c.warn } else { c.info }, format!("{s} Mb")), _ => (c.ok, "Link, speed not known".into()) };
            resp.widget_info(|| egui::WidgetInfo::labeled(if p.can { egui::Role::Button } else { egui::Role::Label }, true, format!("{} {says}", p.name)));
            ui.painter().rect(r, 6, c.raised, egui::Stroke::new(1.0, if p.can && resp.hovered() { c.accent } else if p.slow { c.warn } else { c.line }), egui::StrokeKind::Inside);
            ui.painter().circle_filled(r.min + vec2(14.0, 17.0), 4.0, ink);
            ui.painter_at(r.shrink(4.0)).text(r.min + vec2(25.0, 17.0), egui::Align2::LEFT_CENTER, &p.name, body_medium(), c.strong);
            ui.painter_at(r.shrink(4.0)).text(r.min + vec2(12.0, 40.0), egui::Align2::LEFT_CENTER, says, kit::theme::small(), ink);
            if resp.on_hover_text(&p.more).clicked() { out = Some(i) }
        }
    });
    out
}
/// The numbers of SNMP that nearly every device has, by name. The others stay numbers.
fn in_words(oid: &str, value: &str) -> (String, String) {
    let n = |start: &str| oid.strip_prefix(start).and_then(|r| r.strip_prefix('.')).map(str::to_string);
    let port = |what: &str, i: &str| format!("Port {i}: {what}");
    if let Some(rest) = n("1.3.6.1.2.1.1") {
        let name = match rest.as_str() { "1.0" => "What it is", "2.0" => "Number of its type", "3.0" => return ("Running for".into(), value.parse::<i64>().map_or(value.into(), |v| length(v * 10))), "4.0" => "Contact", "5.0" => "Name", "6.0" => "Place", _ => return (oid.into(), value.into()) };
        return (name.into(), value.into());
    }
    if let Some((column, i)) = n("1.3.6.1.2.1.2.2.1").as_deref().and_then(|r| r.split_once('.')) {
        match column {
            "2" => return (port("name", i), value.into()),
            "5" => return (port("speed", i), value.parse::<f64>().map_or(value.into(), |v| format!("{} Mb", v / 1e6))),
            "6" => return (port("MAC address", i), value.into()),
            "8" => return (port("link", i), match value { "1" => "Up", "2" => "Down", v => v }.into()),
            _ => {}
        }
    }
    if let Some((column, i)) = n("1.3.6.1.2.1.31.1.1.1").as_deref().and_then(|r| r.split_once('.')) && let Some(what) = match column { "1" => Some("short name"), "18" => Some("label"), _ => None } { return (port(what, i), value.into()) }
    (oid.into(), value.into())
}

