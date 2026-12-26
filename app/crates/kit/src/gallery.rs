//! Every widget on one page, to look at and to test. `composer --gallery`.
use crate::props::Kind;
use crate::theme::{Density, Preset, Theme};
use crate::*;
use egui::{Color32, Ui};

pub struct Gallery {
    pub theme: Theme, pub tree: Tree, pub nodes: Vec<Node>, table: Table, props: Props, values: Vec<Prop>, tab: usize, page: usize, text: String, find: String, on: bool, seg: usize, pick: Option<i64>, color: Color32, time: u32, code: String, dialog: bool, ask: Option<Ask<&'static str>>, pub said: String, undo: Vec<Vec<Node>>, ask_box: AskBox, waits: Waits<i64, bool>,
}

/// Made-up rooms and devices, `rows` lines in total.
pub fn demo(rows: usize) -> Vec<Node> {
    let mut out = vec![Node::new(1, 0, "Demo Project", Icon::Project).holds(), Node::new(2, 1, "House", Icon::Building).holds()];
    let rooms = ["Family Room", "Kitchen", "Theater", "Primary Bedroom", "Office", "Patio", "Garage", "Equipment Rack"];
    let devs = [("Television", Icon::Tv), ("Receiver", Icon::Receiver), ("Ceiling Lights", Icon::Light), ("Keypad", Icon::Keypad), ("Media Player", Icon::MediaPlayer), ("Shade", Icon::Blinds), ("Thermostat", Icon::Thermostat), ("Speaker", Icon::Speaker), ("Camera", Icon::Camera)];
    while out.len() < rows {
        let id = out.len() as i64 + 1; let k = (id as usize - 3) / 10; let i = (id as usize - 3) % 10;
        out.push(if i == 0 { Node::new(id, 2, format!("{} {}", rooms[k % 8], k / 8 + 1), Icon::Room).holds() } else { Node::new(id, 3, devs[i - 1].0, devs[i - 1].1).detail(id.to_string()) });
    }
    out
}
fn end(n: &[Node], i: usize) -> usize { (i + 1..n.len()).find(|&j| n[j].depth <= n[i].depth).unwrap_or(n.len()) }

impl Gallery {
    pub fn new(rows: usize) -> Gallery {
        let nodes = demo(rows);
        let p = |k: &str, l: &str, v: &str, kind| Prop::new(k, l, v, kind);
        Gallery {
            theme: Theme::default(), tree: Tree::opened(nodes.iter().filter(|n| n.holds).map(|n| n.id)), nodes, table: Table::default(), props: Props::default(), tab: 0, page: 0, text: "Kitchen".into(), find: String::new(), on: true, seg: 1, pick: Some(5), color: Color32::from_rgb(47, 125, 240), time: 1170, dialog: false, ask: None, said: String::new(), undo: vec![], ask_box: AskBox::default(), waits: Waits::default(),
            values: vec![p("level", "Log level", "Trace", Kind::List(vec!["Off".into(), "Errors".into(), "Trace".into()])).group("Driver"), p("addr", "Address", "9", Kind::Number { min: Some(1.0), max: Some(64.0), whole: true }).group("Driver"), p("rate", "Ramp rate", "750", Kind::Number { min: Some(0.0), max: None, whole: true }).unit("ms").group("Driver"), p("warm", "Warm dimming", "true", Kind::Bool).group("Driver"), p("name", "Shown as", "Island pendants", Kind::Text).group("Driver"), p("pw", "Password", "", Kind::Password(true)).group("Driver"), p("led", "LED color", "#2f7df0", Kind::Color).group("Look"), Prop::read("Version", "104").group("About"), Prop::read("File", "light_v2.c4i").group("About")],
            code: "-- Turns the light on when the door opens\nfunction OnDoor(id, open)\n  if open and Level < 10 then\n    C4:SendToDevice(id, \"ON\", {})  -- once\n  end\nend\n".into(),
        }
    }
    fn refuse(nodes: &[Node], held: &Held, to: Place) -> Result<(), String> {
        let (Place::Before(t) | Place::Into(t) | Place::After(t)) = to;
        let Some(t) = nodes.iter().position(|n| n.id == t) else { return Err("That is gone".into()) };
        for i in held.ids.iter().filter_map(|id| nodes.iter().position(|n| n.id == *id)) {
            if (i..end(nodes, i)).contains(&t) { return Err("Can't put something inside itself".into()) }
            let depth = nodes[t].depth + matches!(to, Place::Into(_)) as usize;
            if nodes[i].depth != depth { return Err(if nodes[i].depth == 3 { "Devices go in a room" } else { "Rooms go in a building" }.into()) }
        }
        Ok(())
    }
    /// Move rows and what is in them.
    pub fn put(&mut self, ids: &[i64], to: Place) {
        self.undo.push(self.nodes.clone());
        let mut lifted = Vec::new();
        for id in ids { if let Some(i) = self.nodes.iter().position(|n| n.id == *id) { let e = end(&self.nodes, i); lifted.extend(self.nodes.drain(i..e)); } }
        let (Place::Before(t) | Place::Into(t) | Place::After(t)) = to;
        let t = self.nodes.iter().position(|n| n.id == t).unwrap();
        let at = if let Place::Before(_) = to { t } else { end(&self.nodes, t) };
        self.nodes.splice(at..at, lifted);
        self.said = format!("Moved {}", ids.len());
    }
    pub fn undo(&mut self) { if let Some(n) = self.undo.pop() { self.nodes = n } }

    pub fn show(&mut self, ui: &mut Ui) {
        let [left, main] = split::columns(ui, "gallery", [Size::Fixed(330.0, 200.0), Size::Rest(400.0)]);
        pane(ui, left, |ui| {
            pane_title(ui, "Tree", |ui| { if icon_button(ui, Icon::Undo, "Undo the last move").clicked() { self.undo() } });
            toolbar(ui, |ui| { search(ui, &mut self.tree.filter, "Search the tree", 0.0); });
            let nodes = &self.nodes;
            let out = self.tree.view(nodes).drag("row").accept(|h, to| Self::refuse(nodes, h, to)).show(ui);
            let mut write = None;
            out.menu(|ui, id| {
                if menu::item(ui, Icon::Rename, "Rename", "").clicked() { write = Some(id) }
                if menu::item(ui, Icon::Edit, "Rename in a window...", "").clicked() { self.ask = Some(Ask::text("Rename", "New name", "Kitchen", "Rename", "rename")) }
                menu::item_with(ui, Icon::Paste, "Paste", "Ctrl+V", None, "Nothing was copied");
                menu::separator(ui);
                if menu::danger(ui, Icon::Delete, "Remove", "Del").clicked() { self.ask = Some(Ask::danger("Remove item", format!("Remove item {id}? This cannot be undone."), "Remove", "remove")) }
            });
            if let Some(n) = write.and_then(|id| self.nodes.iter().find(|n| n.id == id)) { self.tree.rename(n.id, &n.label) }
            if let Some((id, name)) = out.renamed && let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) { n.label = name }
            if let Some(d) = out.dropped { self.put(&d.held.ids, d.to) }
        });
        pane(ui, main, |ui| {
            pane_title(ui, "Widgets", |ui| {
                let mut t = self.theme.clone();
                choice(ui, "density", &mut t.density, &Density::ALL.map(|d| (d, d.name())), 100.0);
                choice(ui, "preset", &mut t.preset, &Preset::ALL.map(|d| (d, d.name())), 100.0);
                if t != self.theme { theme::apply(ui.ctx(), &t); self.theme = t }
            });
            tabs(ui, "pages", &mut self.page, &[(0, "Controls"), (1, "Table"), (2, "Code"), (3, "Icons"), (4, "Colors"), (5, "States"), (6, "Kinds"), (7, "Shared")]);
            match self.page {
                0 => scroll(ui, "controls", |ui| padded(ui, |ui| self.controls(ui))),
                1 => {
                    const COLS: &[Column] = &[Column::new("name", "Name", 220.0).grow(), Column::new("room", "Room", 160.0), Column::new("id", "ID", 80.0).right()];
                    let n = &self.nodes;
                    self.table.view(COLS, n.len(), |r| n[r].id).icon(|r| (n[r].icon, None)).drag("row").text(|r, c| match c { 0 => n[r].label.as_str().into(), 1 => ["Kitchen", "Office", "Patio"][r % 3].into(), _ => n[r].id.to_string().into() }).show(ui);
                }
                2 => { code::editor(ui, "demo", &mut self.code, code::Lang::Lua, true); }
                3 => scroll(ui, "icons", |ui| padded(ui, |ui| { ui.horizontal_wrapped(|ui| for i in Icon::ALL {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(104.0, 58.0), egui::Sense::hover());
                    i.paint(ui.painter(), r.center_top() + egui::vec2(0.0, 18.0), 22.0, i.hue());
                    ui.painter().text(r.center_bottom() - egui::vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, i.key(), theme::small(), colors().muted);
                }); })),
                4 => scroll(ui, "colours", |ui| padded(ui, |ui| { ui.horizontal_wrapped(|ui| for n in theme::Colors::NAMES {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(120.0, 54.0), egui::Sense::hover());
                    ui.painter().rect(egui::Rect::from_min_size(r.min, egui::vec2(112.0, 30.0)), egui::CornerRadius::same(5), colors().get(n).unwrap(), egui::Stroke::new(1.0, colors().line_strong), egui::StrokeKind::Inside);
                    ui.painter().text(r.left_bottom() - egui::vec2(0.0, 12.0), egui::Align2::LEFT_CENTER, n, theme::small(), colors().muted);
                }); })),
                6 => scroll(ui, "kinds", |ui| padded(ui, |ui| { ui.horizontal_wrapped(|ui| for k in kind::KINDS {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(150.0, 58.0), egui::Sense::hover());
                    k.icon.paint(ui.painter(), r.center_top() + egui::vec2(0.0, 18.0), 22.0, k.color());
                    ui.painter().text(r.center_bottom() - egui::vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, k.name, theme::small(), colors().muted);
                }); })),
                7 => scroll(ui, "shared", |ui| padded(ui, |ui| {
                    const PING: About = About { icon: Icon::Gauge, title: "Ping", what: "Asks a device over and over whether it is there.", when: "Something drops out now and then, and you want to see when.", example: "Type the address of a TV and leave it running while you walk around.", get: "How many answers came back, and how long they took." };
                    PING.line(ui);
                    heading(ui, "Slow work");
                    let p = Progress { title: "Back to Normal", now: "Restarting Zigbee", done: 12, total: 47, secs: 20.0, last: Some(79.0), stop: progress::Stop::Yes, ..Default::default() };
                    if p.show(ui) { self.said = "stopped".into() }
                    heading(ui, "A switch that waits for the light");
                    self.waits.switch(ui, 1, false, "Nobody answers this one: it goes back after four seconds", "Pendants on");
                    if button(ui, Icon::Delete, "Erase...").clicked() { self.ask = Some(Ask::typed("Erase the controller", "The project on it goes. This cannot be undone.", "Lake House", "Erase", "erase")) }
                    heading(ui, "A question to an AI");
                    if self.ask_box.show(ui, &ask::AskLook { name: "Question", hint: "For example: turn the kitchen off when nobody is home", send: "Ask", ..Default::default() }) { self.said = self.ask_box.take().0 }
                    heading(ui, "The empty space of a tool");
                    PING.fill(ui, &[(Icon::Play, "Start")]);
                })),
                _ => {
                    let [a, b, c] = split::rows(ui, "states", [Size::Rest(120.0), Size::Rest(120.0), Size::Rest(120.0)]);
                    pane(ui, a, |ui| states::loading(ui, "Reading the project..."));
                    pane(ui, b, |ui| states::empty(ui, Icon::Scene, "No scenes yet", "Add one to set several lights with a single command."));
                    pane(ui, c, |ui| { states::error(ui, "The controller did not answer", "It may be restarting. Check that it has power and that this computer is on the same network."); });
                }
            }
        });
        if let Some((what, text)) = Ask::show(&mut self.ask, ui.ctx()) { self.said = format!("{what} {text}"); toast::ok(ui.ctx(), self.said.clone()) }
        if self.dialog && !dialog::show(ui.ctx(), "Add a room", 440.0, |ui| { row(ui, "Name", |ui| field(ui, &mut self.text, "Name", 0.0)); row(ui, "Floor", |ui| choice(ui, "f", &mut self.seg, &[(0, "Main"), (1, "Upper")], 0.0)); }, |ui| { primary(ui, Icon::None, "Add room"); button(ui, Icon::None, "Cancel"); }) { self.dialog = false }
    }
    fn controls(&mut self, ui: &mut Ui) {
        heading(ui, "Buttons");
        ui.horizontal(|ui| { if primary(ui, Icon::Add, "Add device").clicked() { self.dialog = true } button(ui, Icon::Refresh, "Read again"); danger(ui, Icon::Delete, "Remove"); button_with(ui, Icon::Play, "Run", Tone::Normal, false, "Select an event first"); icon_button(ui, Icon::Settings, "Settings"); icon_toggle(ui, Icon::Pin, "Pinned", true); menu::button(ui, Icon::More, "More", |ui| { menu::item(ui, Icon::Copy, "Copy", "Ctrl+C"); menu::item_with(ui, Icon::None, "Show hidden", "", Some(true), ""); }); });
        ui.horizontal(|ui| { if button(ui, Icon::None, "Say it worked").clicked() { toast::ok_with(ui.ctx(), "Renamed to Kitchen", "Undo", "undo") } if button(ui, Icon::None, "Say it failed").clicked() { toast::error(ui.ctx(), "The controller accepted the change but still has the old value.") } badge(ui, "Online", colors().ok); badge(ui, "Update available", colors().warn); badge(ui, "Offline", colors().danger); states::busy(ui); });
        heading(ui, "Fields");
        row(ui, "Text", |ui| field(ui, &mut self.text, "Name", 260.0));
        row(ui, "Search", |ui| search(ui, &mut self.find, "Search devices", 260.0));
        row(ui, "Drop-down", |ui| choice(ui, "seg", &mut self.seg, &[(0, "List"), (1, "Day"), (2, "Week")], 260.0));
        row(ui, "Views", |ui| segments(ui, &mut self.seg, &[(0, "List"), (1, "Day"), (2, "Week")]));
        row(ui, "Switch", |ui| switch(ui, &mut self.on, "Send a notification"));
        row(ui, "Device", |ui| { let items: Vec<Item> = self.nodes.iter().skip(3).take(400).map(|n| Item::new(n.id, &n.label, format!("Kitchen  {}", n.id), n.icon)).collect(); pickers::pick(ui, "device", &mut self.pick, &items, "Choose a device", 260.0) });
        row(ui, "Color", |ui| pickers::color(ui, "led", &mut self.color));
        row(ui, "Time", |ui| pickers::time(ui, "at", &mut self.time));
        states::note(ui, Icon::Warning, "This loop has no delay and no way out. It can hang the controller.");
        tabs(ui, "inner", &mut self.tab, &[(0, "Properties"), (1, "Actions"), (2, "Documentation"), (3, "Lua")]);
        ui.add_space(4.0);
        if let Some(ch) = self.props.show(ui, "props", &self.values) { if let Some(p) = self.values.iter_mut().find(|p| p.key == ch.key) { p.value = ch.value.clone() } self.said = format!("{} = {}", ch.key, ch.value) }
    }
}
