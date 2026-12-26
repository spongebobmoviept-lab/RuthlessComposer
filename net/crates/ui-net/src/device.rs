//! Everything about one device, at the right of the list.
use crate::Go;
use crate::list::{Check, Device, ago, kind_icon, kind_name, maker_model, millis};
use crate::project::{Mark, Project, State};
use area::{Cx, Jobs, json};
use egui::{Align, FontId, Layout, RichText, Ui, vec2};
use kit::theme::{mono, semibold, small};
use kit::{Icon, colors, controls, menu, scroll, sizes, states};
use c4_area_net::services::Open;
use std::time::{Duration, Instant};

/// The address of the controller that is open, when Tools can restart it.
pub fn ours(cx: &Cx) -> String { if cx.ops.is_connected() && cx.ops.has("tools") { cx.ops.status()["host"].as_str().unwrap_or("").to_string() } else { String::new() } }
fn has(d: &Device, ip: &str) -> bool { !ip.is_empty() && (d.ip == ip || d.also.iter().any(|a| a == ip)) }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { /** Restart the controller that is open. */ Restart, Ping, Trace, Speed, Ssh, Ports, Web, Camera, CopyIp, CopyMac, Forget, /** Put it into the open project as a new device. */ Add, /** It is a device that the project already has. */ Use, /** The project has an old address of it. */ Update, /** Show it in the project. */ Show, Outlets, Reserve, Wake, /** The page on this port. */ Page(u16), SshAt(u16), TelnetAt(u16), /** Does its video play? */ Stream(u16), CopyAt(u16) }
enum Todo { Set, Forget, Wake(String), Stream, Check }
const REST: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Detail {
    id: i64,
    name: String,
    note: String,
    kind: String,
    facts: bool,
    jobs: Jobs<Todo>,
    /// Name and note as they were saved last.
    kept: [String; 2],
    /// The last letter came then, and is not saved yet.
    typed: Option<Instant>,
    /// Something was typed since the field was entered.
    changed: bool,
    /// Say "Saved" when it is.
    say: bool,
    /// The port whose video is or was tested, and how it went.
    stream: Option<(u16, Option<Result<area::Value, String>>)>,
    /// Ports that somebody types.
    ports: String,
    wrong: String,
}

/// The menu of a device, the same everywhere.
pub fn menu(ui: &mut Ui, d: &Device, p: &Project, ours: &str) -> Option<Act> {
    let mut a = None;
    if p.ready() && !d.is_me() {
        match p.mark(d.id) {
            Mark::In(l) => if menu::item(ui, Icon::Jump, &format!("Show {} in the project", l.short()), "").clicked() { a = Some(Act::Show) },
            Mark::Moved(_) => { if menu::item(ui, Icon::Refresh, "Update the address in the project...", "").clicked() { a = Some(Act::Update) } }
            _ => {
                if menu::item(ui, Icon::Add, "Add to the project...", "").clicked() { a = Some(Act::Add) }
                if menu::item(ui, Icon::Bind, "Use it for a device in the project...", "").clicked() { a = Some(Act::Use) }
            }
        }
        menu::separator(ui);
    }
    if menu::item_with(ui, Icon::Jump, "Open its web page", "", None, if crate::scan::page(d).is_none() { "No web page was found on it" } else { "" }).clicked() { a = Some(Act::Web) }
    for s in d.answers.iter().filter(|s| s.open == Open::Web && s.url != d.web).take(4) { if let Some(p) = s.port && menu::item(ui, Icon::Jump, &format!("Open the page on port {p}"), "").clicked() { a = Some(Act::Page(p)) } }
    if crate::cameras::is_camera(d) && menu::item(ui, Icon::Camera, "Show the camera", "").clicked() { a = Some(Act::Camera) }
    menu::separator(ui);
    if menu::item(ui, Icon::Sensor, "Watch it with ping", "").clicked() { a = Some(Act::Ping) }
    if menu::item(ui, Icon::Hub, "Find the route to it", "").clicked() { a = Some(Act::Trace) }
    if d.kind == "computer" && !d.is_me() && menu::item(ui, Icon::Gauge, "Speed test to it", "").clicked() { a = Some(Act::Speed) }
    if menu::item(ui, Icon::Serial, "Terminal (SSH)", "").clicked() { a = Some(at(d, Open::Ssh).map_or(Act::Ssh, Act::SshAt)) }
    if let Some(p) = at(d, Open::Telnet) && menu::item(ui, Icon::Serial, "Terminal (Telnet)", "").clicked() { a = Some(Act::TelnetAt(p)) }
    if d.kind == "switch" && menu::item(ui, Icon::Network, "Ports and speeds", "").clicked() { a = Some(Act::Ports) }
    if d.kind == "outlet" && menu::item(ui, Icon::Outlet, "Its power outlets", "").clicked() { a = Some(Act::Outlets) }
    if !d.mac.is_empty() && !d.is_me() && d.kind != "router" && menu::item(ui, Icon::Lock, "Always give it this address...", "").clicked() { a = Some(Act::Reserve) }
    if has(d, ours) && menu::item(ui, Icon::Restart, "Restart Controller...", "").clicked() { a = Some(Act::Restart) }
    if !d.mac.is_empty() && !d.is_me() && (d.kind == "computer" || d.mark == "gone") && menu::item(ui, Icon::Power, "Wake it up", "").clicked() { a = Some(Act::Wake) }
    menu::separator(ui);
    if menu::item(ui, Icon::Copy, "Copy the address", &d.ip).clicked() { a = Some(Act::CopyIp) }
    if !d.mac.is_empty() && menu::item(ui, Icon::Copy, "Copy the MAC address", "").clicked() { a = Some(Act::CopyMac) }
    menu::separator(ui);
    if menu::item(ui, Icon::Remove, "Take off the list", "").clicked() { a = Some(Act::Forget) }
    a
}

/// The port where this can be opened.
fn at(d: &Device, open: Open) -> Option<u16> { d.answers.iter().find(|s| s.open == open).and_then(|s| s.port) }

impl Detail {
    /// Save what was typed, if anything was. A click on another device or another page takes the fields
    /// away before they can say that they were left, so whoever takes them away calls this.
    pub fn save(&mut self, cx: &mut Cx) {
        for (key, now, kept) in [("name", &self.name, 0), ("note", &self.note, 1)] {
            let now = now.trim();
            if now == self.kept[kept] { continue }
            self.jobs.start(Todo::Set, cx.run("net", "device_set", json!({ "id": self.id, key: now })));
            self.kept[kept] = now.into();
        }
        self.typed = None;
    }
    pub fn act(&mut self, a: Act, d: &Device, cx: &mut Cx, p: &mut Project, go: &mut Option<Go>) {
        match a {
            Act::Add => p.add(cx, d),
            Act::Use => p.choose(d),
            Act::Update => { let l = match p.mark(d.id) { Mark::Moved(l) => Some(l.clone()), _ => None }; if let Some(l) = l { p.ask_update(&[l]) } }
            Act::Show => if let Mark::In(l) | Mark::Moved(l) = p.mark(d.id) { cx.publish(area::Msg::Show("connections")); cx.publish(area::Msg::Other { to: "connections", what: "network", data: json!({ "id": l.device_id }) }) },
            // Tools asks first and tells when it is back.
            Act::Restart => { cx.publish(area::Msg::Show("tools")); cx.publish(area::Msg::Other { to: "tools", what: "reboot", data: json!({ "alone": true, "name": d.label() }) }) }
            Act::Web => match crate::scan::page(d) { Some(url) => cx.ctx.open_url(egui::OpenUrl::new_tab(url)), None => cx.ok("No web page was found on this device") },
            Act::Ping => *go = Some(Go::Watch(d.ip.clone())),
            Act::Trace => *go = Some(Go::Trace(d.ip.clone())),
            Act::Speed => *go = Some(Go::Speed(d.ip.clone())),
            Act::Ssh | Act::SshAt(_) => *go = Some(Go::Terminal { kind: "ssh", host: d.ip.clone(), model: d.model.clone(), port: match a { Act::SshAt(p) if p != 22 => Some(p), _ => None } }),
            Act::TelnetAt(p) => *go = Some(Go::Terminal { kind: "telnet", host: d.ip.clone(), model: d.model.clone(), port: (p != 23).then_some(p) }),
            Act::Page(p) => if let Some(s) = d.answers.iter().find(|s| s.port == Some(p) && !s.url.is_empty()) { cx.ctx.open_url(egui::OpenUrl::new_tab(&s.url)) },
            Act::Stream(p) => { self.stream = Some((p, None)); self.jobs.start(Todo::Stream, cx.run("net", "stream_test", json!({ "url": format!("rtsp://{}:{p}/", d.ip), "seconds": 4 }))) }
            Act::CopyAt(p) => { let t = format!("{}:{p}", d.ip); cx.ctx.copy_text(t.clone()); cx.ok(format!("Copied {t}")) }
            Act::Ports => *go = Some(Go::Switch(d.ip.clone())),
            Act::Outlets => *go = Some(Go::Outlets(d.ip.clone())),
            Act::Reserve => *go = Some(Go::Reserve(crate::site::Want { ip: d.ip.clone(), mac: d.mac.clone(), name: d.label() })),
            Act::Camera => *go = Some(Go::Camera(d.ip.clone())),
            Act::CopyIp => { cx.ctx.copy_text(d.ip.clone()); cx.ok(format!("Copied {}", d.ip)) }
            Act::CopyMac => { cx.ctx.copy_text(d.mac.clone()); cx.ok(format!("Copied {}", d.mac)) }
            Act::Wake => self.jobs.start(Todo::Wake(d.label()), cx.run("net", "wake", json!({ "mac": d.mac }))),
            Act::Forget => self.jobs.start(Todo::Forget, cx.run("net", "device_forget", json!({ "id": d.id }))),
        }
    }
    /// Names that somebody gave it already, in the project and in OvrC, each one click away.
    fn names(&mut self, ui: &mut Ui, d: &Device, p: &Project, known: &crate::known::Known) {
        let project = match p.mark(d.id) { Mark::In(l) | Mark::Moved(l) => l.short(), _ => "" };
        let ovrc = known.name(&d.mac);
        let mut all = vec![(Icon::Controller, project, "Its name in the project"), (Icon::Cloud, ovrc, "Its name in OvrC")];
        if ovrc == project { all.pop(); }
        all.retain(|(_, n, _)| !n.is_empty() && *n != self.name.trim());
        if all.is_empty() { return }
        ui.horizontal_wrapped(|ui| {
            controls::hint(ui, "Take over");
            for (icon, n, what) in all { if controls::named(controls::button(ui, icon, n), &format!("Call it {n}")).on_hover_text(what).clicked() { self.name = n.into(); (self.typed, self.say) = (Some(Instant::now() - REST), true) } }
        });
    }
    /// True when it should close.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Device, known: &crate::known::Known, unifi: &crate::unifi::Unifi, p: &mut Project, ovrc: &crate::ovrc::Shared, check: &Check, busy: bool, go: &mut Option<Go>) -> bool {
        for (t, r) in self.jobs.done() { match (t, r) { (Todo::Stream, r) => if let Some(s) = &mut self.stream { s.1 = Some(r.map_err(|e| e.message)) }, (Todo::Check, Err(e)) => self.wrong = e.message, (Todo::Check, Ok(_)) => {} (_, Err(e)) => cx.error(&e), (Todo::Set, Ok(_)) => {} (Todo::Wake(n), Ok(_)) => cx.ok(format!("Sent the wake-up call to {n}")), (Todo::Forget, Ok(_)) => {} } }
        if self.id != d.id {
            self.save(cx);
            *self = Detail { id: d.id, name: d.given.clone(), note: d.note.clone(), kind: if d.kind_given { d.kind.clone() } else { String::new() }, facts: self.facts, jobs: std::mem::take(&mut self.jobs), kept: [d.given.clone(), d.note.clone()], typed: None, changed: false, say: self.say || self.changed, ..Default::default() };
        }
        if self.say && !self.jobs.running(|t| matches!(t, Todo::Set)) { self.say = false; cx.ok("Saved") }
        let (c, z) = (colors(), sizes());
        let mut close = false;
        controls::pane_title(ui, &d.label(), |ui| close = controls::icon_button(ui, Icon::Close, "Close the details").clicked());
        // Another device starts at its top.
        scroll(ui, &format!("device {}", d.id), |ui| controls::padded(ui, |ui| {
            let high = ui.spacing().interact_size.y;
            ui.horizontal(|ui| {
                kind_icon(&d.kind).show_with(ui, 34.0, kind_icon(&d.kind).hue());
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(RichText::new(maker_model(&d.maker, &d.model)).font(FontId::new(z.font + 1.0, semibold())).color(c.strong)).truncate());
                    let state = match d.mark.as_str() { "gone" => format!("Did not answer. Last seen {}", ago(d.last_seen)), "unchecked" => format!("Not checked now. Last seen {}", ago(d.last_seen)), _ => format!("{}, seen {}", if d.kind.is_empty() { "Kind not known" } else { kind_name(&d.kind) }, ago(d.last_seen)) };
                    controls::hint(ui, &state);
                });
            });
            for p in &d.problems { ui.add_space(2.0); states::note(ui, Icon::Error, p); }
            for p in &d.changes { ui.add_space(2.0); states::note(ui, Icon::Info, p); }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if crate::cameras::is_camera(d) && controls::button(ui, Icon::Camera, "Camera").clicked() { self.act(Act::Camera, d, cx, p, go) }
                if let Some(url) = crate::scan::page(d) && controls::button(ui, Icon::Jump, "Web page").on_hover_text(url).clicked() { self.act(Act::Web, d, cx, p, go) }
                if has(d, &ours(cx)) && controls::button(ui, Icon::Restart, "Restart...").on_hover_text("Restarts the controller that is open. Asks first").clicked() { self.act(Act::Restart, d, cx, p, go) }
                if d.kind == "outlet" && controls::button(ui, Icon::Outlet, "Outlets").clicked() { self.act(Act::Outlets, d, cx, p, go) }
                if d.kind == "switch" && controls::button(ui, Icon::Network, "Ports").clicked() { self.act(Act::Ports, d, cx, p, go) }
                if let Some(at) = at(d, Open::Ssh) && controls::button(ui, Icon::Serial, "Terminal").clicked() { self.act(Act::SshAt(at), d, cx, p, go) }
                if d.is_me() && controls::button(ui, Icon::Computer, "Ports in use").on_hover_text("Which program on this computer uses which port").clicked() { *go = Some(Go::Tool("net.own_ports")) }
                if controls::button(ui, Icon::Sensor, "Ping").clicked() { self.act(Act::Ping, d, cx, p, go) }
            });
            ui.add_space(6.0);
            ui.spacing_mut().interact_size.y = 18.0;
            let line = |ui: &mut Ui, label: &str, v: &str| { if v.is_empty() { return } ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(104.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(104.0); controls::hint(ui, label) });
                let r = ui.add(egui::Label::new(RichText::new(v).font(if matches!(label, "Address" | "MAC address" | "Serial number" | "Also at") { mono() } else { kit::theme::body() })).truncate().selectable(true).sense(egui::Sense::click()));
                if r.on_hover_text(format!("{v}\nClick to copy")).clicked() { ui.ctx().copy_text(v.into()); kit::toast::ok(ui.ctx(), format!("Copied {v}")) }
            }); };
            line(ui, "Address", &d.ip);
            line(ui, "Also at", &d.also.join(", "));
            line(ui, "MAC address", &d.mac);
            line(ui, "Serial number", &d.serial);
            line(ui, "Firmware", &d.firmware);
            line(ui, "Control4 driver", &d.driver);
            line(ui, "Answer time", &d.ms.map_or(String::new(), millis));
            line(ui, "Reached over", &d.over);
            line(ui, "Plugged into", &unifi.plugged(&d.mac));
            line(ui, "First seen", &ago(d.first_seen));

            if d.mac.is_empty() && !d.is_me() && !d.ip.starts_with("169.254.") { ui.add_space(3.0); ui.add(egui::Label::new(RichText::new("It is behind the router. From here its MAC address, maker and most names cannot be seen.").font(small()).color(c.muted)).wrap()); }

            ui.add_space(8.0);
            ui.spacing_mut().interact_size.y = high;
            if p.open() && !d.is_me() { controls::heading(ui, "In the project"); if let Some(a) = in_project(ui, d, p) { self.act(a, d, cx, p, go) } ui.add_space(8.0); }
            // Restart and outlets, when OvrC has it too. The same code draws them in the tab OvrC.
            if !d.mac.is_empty() && !d.is_me() && ovrc.borrow_mut().beside(ui, cx, &d.mac, go) { *go = Some(Go::Ovrc) }
            controls::heading(ui, "What answers on it");
            if let Some(a) = self.answers(ui, cx, d, check, busy) { self.act(a, d, cx, p, go) }
            ui.add_space(8.0);
            // While a scan runs, lines above it come and go.
            crate::steady(ui, "yours", |ui| {
                controls::heading(ui, "Yours");
                let two = [controls::field(ui, &mut self.name, "Your name for it", 0.0), controls::field(ui, &mut self.note, "Note", 0.0)];
                self.names(ui, d, p, known);
                if two.iter().any(|r| r.changed()) { (self.typed, self.changed) = (Some(Instant::now()), true) }
                let left = two.iter().any(|r| r.lost_focus());
                if left && self.changed { (self.changed, self.say) = (false, true) }
                // After a short rest, too: somebody can go anywhere from here.
                if left || self.typed.is_some_and(|t| t.elapsed() >= REST) { self.save(cx) } else if self.typed.is_some() { cx.ctx.request_repaint_after(REST) }
                if controls::choice(ui, "kind", &mut self.kind, &crate::scan::kind_choices(), 0.0) { self.say = true; self.jobs.start(Todo::Set, cx.run("net", "device_set", json!({ "id": d.id, "kind": self.kind }))) }
            });

            ui.add_space(8.0);
            let r = controls::link(ui, if self.facts { "Hide who said what" } else { "Who said what" });
            if r.clicked() { self.facts ^= true }
            if self.facts {
                for (what, said) in &d.facts { for (who, v) in said { ui.horizontal(|ui| { ui.allocate_ui_with_layout(vec2(104.0, 16.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(104.0); controls::hint(ui, &format!("{what} ({who})")) }); ui.add(egui::Label::new(RichText::new(v).font(small())).truncate().selectable(true)).on_hover_text(v); }); } }
                if !d.services.is_empty() { controls::hint(ui, &format!("Services: {}", d.services.iter().cloned().collect::<Vec<_>>().join(", "))); }
            }
        }));
        close
    }

    /// Its services with what can be done with each, and more ports on demand.
    fn answers(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Device, check: &Check, busy: bool) -> Option<Act> {
        let (c, high) = (colors(), sizes().control);
        let mut act = None;
        let here = check.address == d.ip;
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 1.0);
        if d.answers.is_empty() { controls::hint(ui, if d.via.contains("ports") { "None of the usual ports answered." } else { "Its ports were not looked at yet." }); }
        for s in &d.answers {
            let r = ui.allocate_ui_with_layout(vec2(ui.available_width(), high), Layout::right_to_left(Align::Center), |ui| {
                ui.set_min_height(high);
                ui.spacing_mut().item_spacing.x = 2.0;
                if let Some(p) = s.port {
                    if controls::icon_button(ui, Icon::Copy, &format!("Copy {}:{p}", d.ip)).clicked() { act = Some(Act::CopyAt(p)) }
                    match s.open {
                        Open::Web => if controls::icon_button(ui, Icon::Jump, &format!("Open {}", s.url)).clicked() { act = Some(Act::Page(p)) },
                        Open::Ssh => if controls::icon_button(ui, Icon::Serial, &format!("Terminal (SSH) on port {p}")).clicked() { act = Some(Act::SshAt(p)) },
                        Open::Telnet => if controls::icon_button(ui, Icon::Serial, &format!("Terminal (Telnet) on port {p}")).clicked() { act = Some(Act::TelnetAt(p)) },
                        Open::Video => if controls::icon_button(ui, Icon::Play, &format!("Test the video on port {p}")).clicked() { act = Some(Act::Stream(p)) },
                        Open::None => {}
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // "Port 6000" says its number already.
                    if let Some(p) = s.port.filter(|_| !s.name.starts_with("Port ")) {
                        ui.add(egui::Label::new(RichText::new(&s.name).color(c.strong)));
                        controls::hint(ui, &p.to_string());
                    } else { ui.label(RichText::new(&s.name).color(c.strong)); }
                    if !s.says.is_empty() { ui.add(egui::Label::new(RichText::new(&s.says).font(small()).color(c.muted)).truncate()).on_hover_text(&s.says); }
                });
            });
            let _ = r;
            if let Some((p, result)) = &self.stream && Some(*p) == s.port {
                match result {
                    None => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Playing it for a few seconds..."); }); }
                    Some(Ok(v)) => states::note(ui, if v["ok"] == true { Icon::Ok } else { Icon::Warning }, &played(v)),
                    // Without the sign-in this is as far as it goes, and there the camera is fine.
                    Some(Err(e)) if e.contains("user name") && crate::cameras::is_camera(d) => states::note(ui, Icon::Info, "The video answers and wants a sign-in. Press Camera above to sign in and test it there."),
                    Some(Err(e)) => states::note(ui, Icon::Warning, e),
                }
            }
        }
        ui.spacing_mut().item_spacing.y = gap;
        ui.add_space(3.0);
        if here && check.running {
            ui.horizontal(|ui| {
                states::busy(ui);
                controls::hint(ui, &format!("{} of {} ports, {} open", check.done, check.total, check.open.len()));
                if controls::button(ui, Icon::Stop, "Stop").clicked() { self.jobs.start(Todo::Check, cx.run("net", "port_check_stop", json!({}))) }
            });
            return act;
        }
        let mut ask: Option<String> = None;
        let off = if d.ip.is_empty() { "It has no address" } else if busy { "A scan is running" } else if check.running { "The ports of another device are being checked" } else { "" };
        let (usual, more) = (c4_area_net::port_list("usual").unwrap_or(0), c4_area_net::port_list("more").unwrap_or(0));
        ui.horizontal(|ui| if off.is_empty() {
            menu::button(ui, Icon::Search, "Check its ports", |ui| {
                if menu::item(ui, Icon::Search, &format!("The {usual} usual ones"), "a few seconds").clicked() { ask = Some("usual".into()) }
                if menu::item(ui, Icon::Search, &format!("{more} known ones"), "a few seconds").clicked() { ask = Some("more".into()) }
                if menu::item(ui, Icon::Search, "All 65535", "3 to 10 minutes").clicked() { ask = Some("all".into()) }
            });
            let w = (ui.available_width() - 4.0).clamp(60.0, 170.0);
            let r = controls::named(crate::room::field(ui, &mut self.ports, "or 80, 8000-8100", "or type", w), "Ports to check");
            if r.changed() { self.wrong.clear() }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.ports.trim().is_empty() { ask = Some(self.ports.clone()) }
        } else { controls::button_with(ui, Icon::Search, "Check its ports", controls::Tone::Normal, false, off); });
        if let Some(t) = ask {
            match c4_area_net::port_list(&t) { Ok(_) => { self.wrong.clear(); self.jobs.start(Todo::Check, cx.run("net", "port_check", json!({ "address": d.ip, "ports": t }))) } Err(e) => self.wrong = e }
        }
        if !self.wrong.is_empty() { ui.add(egui::Label::new(RichText::new(&self.wrong).font(small()).color(c.danger)).wrap()); }
        else if here && check.total > 0 {
            let t = if check.stopped { format!("Stopped after {} of {} ports", check.done, check.total) } else { format!("Checked {} ports", check.total) };
            ui.add(egui::Label::new(RichText::new(format!("{t}: {} open. {}", check.open.len(), check.note)).font(small()).color(c.muted)).wrap());
        }
        act
    }
}
/// How a stream did, in one sentence.
fn played(v: &area::Value) -> String { v["verdict"].as_str().or(v["message"].as_str()).unwrap_or("It answers.").to_string() }

/// What Control4 says about it beside what was found here.
fn two(ui: &mut Ui, p: &Project, l: &crate::project::Line) {
    let Some(on) = p.online(l) else { return };
    ui.horizontal(|ui| {
        let (icon, ink) = if on { (Icon::Online, colors().ok) } else { (Icon::Offline, colors().warn) };
        icon.show_with(ui, 14.0, ink);
        controls::hint(ui, &format!("Control4 says: {}. This computer: it answers.", if on { "online" } else { "offline" }));
    });
    if let Some(t) = p.apart(l) { states::note(ui, Icon::Warning, t) }
}
/// What the open project says about it, and the one thing to do next.
fn in_project(ui: &mut Ui, d: &Device, p: &Project) -> Option<Act> {
    let mut a = None;
    match &p.state {
        State::Failed(e) => { controls::hint(ui, &format!("The project could not be read: {e}")); return None }
        State::OtherJob { project, .. } => { controls::hint(ui, &format!("Not compared: this list belongs to the project \"{project}\".")); return None }
        State::Ready => {}
        _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Comparing with the project..."); }); return None }
    }
    let new = |ui: &mut Ui, first: bool, a: &mut Option<Act>| ui.horizontal_wrapped(|ui| {
        if controls::button_with(ui, Icon::Add, "Add to the project...", if first { controls::Tone::Primary } else { controls::Tone::Normal }, !p.looking(), "Working...").clicked() { *a = Some(Act::Add) }
        if controls::button(ui, Icon::Bind, "Use it for...").on_hover_text("It is a device that the project already has").clicked() { *a = Some(Act::Use) }
    });
    match p.mark(d.id) {
        Mark::In(l) => {
            if controls::link(ui, &l.name).on_hover_text("Show its address in Connections").clicked() { a = Some(Act::Show) }
            if !l.why.is_empty() { controls::hint(ui, &l.why); }
            two(ui, p, l);
        }
        Mark::Moved(l) => {
            states::note(ui, Icon::Warning, &format!("{} is this device, but the project looks for it at {}.", l.name, l.address));
            two(ui, p, l);
            ui.add_space(2.0);
            if controls::button_with(ui, Icon::Refresh, "Update the address...", controls::Tone::Primary, !p.looking(), "Working...").clicked() { a = Some(Act::Update) }
        }
        Mark::Took(l) => {
            states::note(ui, Icon::Warning, &format!("The project looks for {} at this address, but this is another device.", l.name));
            ui.add_space(2.0);
            new(ui, false, &mut a);
        }
        Mark::Perhaps(l) => {
            let but = match l.result.as_str() { "none" => "which has no address yet".to_string(), "other" => format!("but another device answers at its address {}", l.address), _ if l.address.is_empty() => "which was not found so far".into(), _ => format!("which does not answer at {}", l.address) };
            controls::hint(ui, &format!("Not in the project yet. It could be {}, {but}.", l.name));
            if controls::button_with(ui, Icon::Bind, "Use it for...", controls::Tone::Primary, !p.looking(), "Working...").clicked() { a = Some(Act::Use) }
            if controls::link(ui, "Add it as a new device").clicked() { a = Some(Act::Add) }
        }
        _ => { controls::hint(ui, "Not in the project."); new(ui, true, &mut a); }
    }
    a
}
