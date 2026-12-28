//! Network: which device has which address, whether it answers, and the devices that announce
//! themselves. An address is given by dragging a found device onto a project device (or the other
//! way round), by double-clicking it, by typing it, or by Identify.
use super::*;
use crate::data::{Found, FoundReply, NetReply, NetRow, item_icon};
use egui::RichText;
use kit::table::Column;
use kit::{Node, Size, colors, drag, menu, pane, sizes, split};
use crate::known::{self, Do, Knows, Loose, One};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Sheet { #[default] Ip, Zigbee, Zwave }
const SHEETS: &[(Sheet, &str, Icon)] = &[(Sheet::Ip, "IP Network", Icon::Network), (Sheet::Zigbee, "Zigbee Network", Icon::Zigbee), (Sheet::Zwave, "Z-Wave Network", Icon::Wifi)];
impl Sheet { fn key(self) -> &'static str { match self { Sheet::Ip => "ip", Sheet::Zigbee => "zigbee", Sheet::Zwave => "zwave" } } }
/// What to do with a device that another page or tab sent here, once the list has been read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Then { Show, Identify, Address }

/// The Identify window: the devices of one network, one after the other.
pub struct Waiting {
    pub row: NetRow,
    /// Since when the controller waits for this device to announce itself. `None`: it does not wait.
    pub since: Option<f64>,
    pub asked: f64,
}

#[derive(Default)]
pub struct Net {
    /// How well the controller hears each Zigbee device was asked for.
    signal: bool,
    sheet: Sheet, side: Tree, list: bool, closed: HashSet<i64>,
    rows: Table, kept: Option<Arc<NetReply>>, found: Table, kept_found: Option<Arc<FoundReply>>,
    /// The row that was picked up; its table may be gone before it lands.
    pub identify: Option<Waiting>,
    /// The table had the keyboard in the last frame: then its selected row is in the strong colour.
    lively: bool,
    wish: Option<(i64, Then)>,
    /// The fold with everything else about a device.
    more: bool,
    /// The address that was typed last and for which device, until the controller has taken it.
    pub typed: Option<(NetRow, String)>,
    /// The devices the Identify window walks through, in the order of the list.
    pub walk: Vec<NetRow>,
    /// What the scan of this computer and OvrC know about the same devices, and those of them that are not in the project.
    watch: known::Watch, pub knows: Rc<Knows>, others: Vec<Found>, others_of: (usize, usize),
    /// The window that asks for an address.
    pub asking: Option<Asking>,
    /// An address was just given: whether the device answers there.
    check: Option<known::Expect>,
}
/// The window that asks for an address: the devices it could be, best first, and a field to type one.
pub struct Asking { pub row: NetRow, text: String, /** Why what was typed before cannot be one. */ wrong: Option<String>, fresh: bool }
impl Asking { pub fn new(row: &NetRow, text: String, wrong: Option<String>) -> Self { Asking { row: row.clone(), text, wrong, fresh: true } } }
impl Net {
    pub fn row(&self) -> Option<NetRow> { let k = self.rows.one()?; self.kept.as_ref()?.rows.iter().find(|r| r.key() == k && r.network == self.sheet.key()).cloned() }
    pub fn by_key(&self, k: i64) -> Option<NetRow> { self.kept.as_ref()?.rows.iter().find(|r| r.key() == k).cloned() }
    /// One of the networks, by its key: another page asks for it.
    pub fn turn_to(&mut self, key: &str) { if let Some(s) = SHEETS.iter().find(|s| s.0.key() == key) { if self.sheet != s.0 { self.rows.selected.clear() } self.sheet = s.0 } }
    /// The list with this device marked, on its own network and in an open room.
    pub fn go_to(&mut self, k: i64) { if let Some(r) = self.take(k) { self.closed.remove(&room_key(&r)); if self.row().is_some() { self.rows.filter.clear() } } }
    fn found(&self, k: i64) -> Option<Found> { self.kept_found.iter().flat_map(|f| &f.devices).chain(&self.others).find(|f| f.key() == k).cloned() }
    /// Reads what everybody knows. The devices that Control4 did not hear, but the scan or OvrC did, stand below those it heard.
    pub fn know(&mut self, cx: &Cx) {
        self.knows = self.watch.read(cx);
        let of = (Rc::as_ptr(&self.knows) as usize, self.kept_found.as_ref().map_or(0, |f| Arc::as_ptr(f) as usize));
        if self.others_of == of { return }
        self.others_of = of;
        let heard = self.kept_found.as_ref().map_or(&[][..], |f| &f.devices);
        self.others = self.knows.loose().iter().filter(|l| !l.ip.is_empty() && !heard.iter().any(|f| f.address == l.ip)).map(|l: &Loose| Found { host: l.name.clone(), address: l.ip.clone(), manufacturer: l.maker.clone(), model: l.model.clone(), driver: l.driver.clone(), from: l.from.join(", "), web: l.web.clone(), mac: l.mac.clone(), ..Default::default() }).collect();
    }
    pub fn show(&mut self, item: i64, then: Then) { self.wish = Some((item, then)); self.rows.filter.clear() }
    /// The rows of the network that is shown which have an address.
    fn known(&self, network: &str) -> usize { self.kept.iter().flat_map(|k| k.rows.iter()).filter(|r| r.network == network && r.identified).count() }
    /// The devices of one network, room by room as the list shows them.
    fn in_order(&self, network: &str) -> Vec<NetRow> {
        let mut all: Vec<NetRow> = self.kept.iter().flat_map(|k| k.rows.iter()).filter(|x| x.network == network).cloned().collect();
        in_tree_order(&mut all);
        all
    }
    /// Mark the next device below this one that has no address. None below: the mark stays.
    pub fn next_without(&mut self, r: &NetRow) {
        let all = self.in_order(&r.network);
        let Some(at) = all.iter().position(|x| x.key() == r.key()) else { return };
        if let Some(n) = all[at + 1..].iter().find(|x| !x.identified) { self.closed.remove(&room_key(n)); self.rows.select(n.key()) }
    }
    /// For the Edit menu.
    pub fn clear_commands(&self) -> Vec<Command> {
        [("connections.clear_ip", "ip", "IP"), ("connections.clear_zigbee", "zigbee", "Zigbee"), ("connections.clear_zwave", "zwave", "Z-Wave")].into_iter()
            .map(|(id, key, word)| Command::new(id, format!("Disconnect All {word}..."), Icon::Unbind).menu("Edit").only_if(self.known(key) > 0, &format!("No {word} device has an address"))).collect()
    }
    /// Make this the row that Identify, Set address and Disconnect are about.
    pub fn take(&mut self, k: i64) -> Option<NetRow> {
        let r = self.by_key(k)?;
        self.sheet = match r.network.as_str() { "zigbee" => Sheet::Zigbee, "zwave" => Sheet::Zwave, _ => Sheet::Ip };
        self.rows.select(k);
        Some(r)
    }
    pub fn learn(&mut self, rows: &Arc<NetReply>, found: Option<Arc<FoundReply>>) { self.kept = Some(rows.clone()); if found.is_some() { self.kept_found = found } }
    /// The address of a row that a person can use.
    pub fn address(&self, r: &NetRow) -> String { shown(r, self.kept_found.as_deref()) }
    /// The found devices that could be this one: what its driver looks for comes first, then what the scan takes for it, then
    /// what is of the same maker or model.
    pub fn could_be(&self, r: &NetRow) -> Vec<Found> {
        let mut v: Vec<(u8, Found)> = self.kept_found.iter().flat_map(|f| f.devices.iter()).chain(&self.others).filter(|f| may_use(Some(f), Some(r)).is_ok()).map(|f| (self.rank(f, r), f.clone())).collect();
        v.sort_by_key(|(n, f)| (*n, f.used_by.is_some(), f.name().to_lowercase()));
        v.into_iter().map(|x| x.1).collect()
    }
    /// 0: exactly what its driver looks for. 3: only another device on the network.
    fn rank(&self, f: &Found, r: &NetRow) -> u8 {
        if f.fits(r) { return 0 }
        if self.knows.one(r).is_some_and(|o| o.maybe.iter().chain(o.moved()).any(|s| s.at(&f.address))) { return 1 }
        let as_loose = Loose { maker: f.manufacturer.clone(), model: f.model.clone(), driver: f.driver.clone(), ..Default::default() };
        if as_loose.fits("", r.model.as_deref().unwrap_or(""), r.driver.as_deref().unwrap_or("")) > 0 { 2 } else { 3 }
    }
}

/// One row of the middle table: a room heading, or a device.
enum Row<'a> { Room(i64, &'a str, usize, usize), Device(&'a NetRow) }
const IP: &[Column] = &[Column::new("device", "Device", 170.0).grow().unsorted(), Column::new("address", "Address", 116.0).unsorted(), Column::new("port", "Port", 60.0).right().unsorted(), Column::new("state", "Status", 126.0).unsorted(), Column::new("model", "Model", 130.0).grow().unsorted()];
/// Composer's columns in Composer's order, and then what only stands here.
const IP_LIST: &[Column] = &[Column::new("device", "Device", 160.0).grow(), Column::new("room", "Room", 116.0), Column::new("type", "Type", 130.0), Column::new("kind", "Address Type", 112.0), Column::new("known", "Address", 130.0), Column::new("ip", "IP Address", 112.0), Column::new("port", "Port", 56.0).right(), Column::new("state", "Status", 130.0), Column::new("model", "Model", 120.0).grow()];
const RADIO: &[Column] = &[Column::new("device", "Device", 170.0).grow().unsorted(), Column::new("address", "Address", 160.0).unsorted(), Column::new("state", "Status", 130.0).unsorted()];
const RADIO_LIST: &[Column] = &[Column::new("device", "Device", 160.0).grow(), Column::new("room", "Room", 116.0), Column::new("type", "Type", 130.0), Column::new("address", "Address", 150.0), Column::new("state", "Status", 130.0), Column::new("model", "Model", 100.0)];
/// What goes when there is no room for all of them, the first of these first. Name, address and status always stay.
const GIVE_WAY: &[&str] = &["model", "port", "ip", "kind", "type", "room"];
/// The same for the list of what a connection of a lighting panel fits: the room, which a row also tells.
const PANEL_WAY: &[&str] = &["room", "arc"];
pub(super) fn panel_columns(all: &[Column], width: f32) -> Vec<Column> { drop_columns(all, width, PANEL_WAY).0 }
/// The same for the list of everything in a house or on a floor, and for the connections of one device. Their columns can give a
/// quarter or a third of their width before a name in them cannot be read.
pub(super) fn list_columns(all: &[Column], width: f32) -> (Vec<Column>, Vec<Column>) { if all.iter().any(|c| c.key == "device") { drop_columns(all, width / 0.72, &["kind", "room", "side"]) } else { drop_columns(all, width / 0.66, &["kind", "side", "class"]) } }
/// The columns that can be read in this width, and those that cannot be shown: a row tells them when the pointer rests on it.
/// Squeezing all of them in would leave every name as "...".
const SIGNAL: Column = Column::new("signal", "Signal", 86.0).unsorted();
/// How well the controller hears this device: the strength in dBm, else the quality of the way to it, else that it was not heard.
fn heard(nodes: &Value, r: &NetRow) -> String {
    let id = |n: &Value| n["device_id"].as_i64().or_else(|| n["device_id"].as_str()?.parse().ok());
    let Some(n) = nodes["nodes"].as_array().and_then(|a| a.iter().find(|n| id(n).is_some_and(|i| i == r.device_id || i == r.node_id))) else { return if r.identified { "not heard".into() } else { String::new() } };
    match (n["rssi"].as_f64(), n["lqi"].as_f64()) {
        (Some(s), _) if s < 0.0 => format!("{s:.0} dBm{}", if s <= -80.0 { ", weak" } else { "" }),
        (_, Some(q)) => format!("quality {q:.0}{}", if q < 80.0 { ", poor" } else { "" }),
        _ => "not told".into(),
    }
}
fn columns_for(all: &[Column], width: f32) -> (Vec<Column>, Vec<Column>) { drop_columns(all, width, GIVE_WAY) }
fn drop_columns(all: &[Column], width: f32, way: &[&str]) -> (Vec<Column>, Vec<Column>) {
    let (mut show, mut gone) = (all.to_vec(), Vec::new());
    for key in way {
        if show.iter().map(|c| c.width).sum::<f32>() <= width { break }
        if let Some(i) = show.iter().position(|c| c.key == *key) { gone.insert(0, show.remove(i)) }
    }
    (show, gone)
}
const FOUND: &[Column] = &[Column::new("name", "Device", 130.0).grow(), Column::new("address", "Address", 100.0), Column::new("used", "Used By", 80.0).grow(), Column::new("from", "Source", 70.0)];

/// The model as the device itself reported it. Before it answers the controller puts the name of the project device
/// there, which says nothing new.
fn model(r: &NetRow) -> &str { r.model.as_deref().filter(|m| *m != r.device_name).unwrap_or("") }
/// What a device could get: a found device that says its unique id, or one that the scan or OvrC found, by its address.
fn may_use(f: Option<&Found>, r: Option<&NetRow>) -> Result<(), String> {
    let (f, r) = (f.ok_or("Drop it on an available device")?, r.ok_or("Drop it on a device")?);
    if r.network != "ip" { return Err("This device is not on the IP network".into()) }
    if f.uuid.is_empty() && f.from.is_empty() { return Err("This device did not say its unique id".into()) }
    if f.uuid.is_empty() { return if f.address == r.shown() { Err(format!("{} already has this address", r.device_name)) } else { Ok(()) } }
    if f.uuid.eq_ignore_ascii_case(&r.uuid) { return Err(format!("{} already has this one", r.device_name)) }
    Ok(())
}

impl Page {
    pub(super) fn network(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let [left, right] = split::columns(ui, "connections.net", [Size::Fixed(210.0, 160.0), Size::Rest(617.0)]);
        let answer = cx.ops.read::<NetReply>("connections", "network", json!({}));
        if let Some(v) = &answer.value { self.net.kept = Some(v.clone()); if !answer.busy { self.grant(v, cx) } }
        if let Some(v) = &cx.ops.read::<FoundReply>("connections", "available", json!({})).value { self.net.kept_found = Some(v.clone()) }
        self.net.know(cx);
        pane(ui, left, |ui| {
            controls::pane_title(ui, "Networks", |_| {});
            let r = self.net.kept.clone();
            let nodes: Vec<Node> = SHEETS.iter().enumerate().map(|(i, (s, name, icon))| {
                let n = r.as_ref().map(|r| r.rows.iter().filter(|x| x.network == s.key()).count()).unwrap_or(0);
                Node::new(i as i64, 1, *name, *icon).detail(if n > 0 { n.to_string() } else { String::new() })
            }).collect();
            if self.net.side.selected.is_empty() || SHEETS.get(self.net.side.one().unwrap_or(0) as usize).is_none_or(|s| s.0 != self.net.sheet) { self.net.side.select(SHEETS.iter().position(|s| s.0 == self.net.sheet).unwrap_or(0) as i64) }
            if self.net.side.view(&nodes).single().show(ui).changed && let Some(i) = self.net.side.one() { self.net.sheet = SHEETS[i as usize].0; self.net.rows.selected.clear() }
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right).id_salt("net"), |ui| {
            let [mid, side] = split::columns(ui, "connections.net.side", [Size::Rest(402.0), Size::Fixed(340.0, 214.0)]);
            pane(ui, mid, |ui| self.addresses(ui, cx, answer));
            ui.scope_builder(egui::UiBuilder::new().max_rect(side).id_salt("side"), |ui| {
                // Only the IP network has devices that announce themselves.
                if self.net.sheet != Sheet::Ip { let r = ui.available_rect_before_wrap(); return pane(ui, r, |ui| self.facts(ui, cx)) }
                let [top, below] = split::rows(ui, "connections.net.facts", [Size::Rest(200.0), Size::Fixed(390.0, 120.0)]);
                pane(ui, top, |ui| self.available(ui, cx));
                pane(ui, below, |ui| self.facts(ui, cx));
            });
        });
    }
    /// The device another page asked for: its network opens and its row is marked, and then what was wanted with it.
    fn grant(&mut self, all: &NetReply, cx: &mut Cx) {
        let Some((id, then)) = self.net.wish else { return };
        // Another page may know the device by the id of its proxy: the tree says which device that belongs to. Until it is
        // read, nothing can be said about a number that is not in the list.
        if self.project.is_none() && !all.rows.iter().any(|r| r.device_id == id || r.node_id == id) {
            let tree = cx.ops.read::<TreeReply>("connections", "tree", json!({}));
            match &tree.value { Some(t) => { keep(&mut self.project, t, TreeReply::project); } None if tree.error.is_none() => return, None => {} }
        }
        self.net.wish = None;
        let whole = |id: i64| self.project.as_ref().and_then(|p| p.1.alias.get(&id).copied()).unwrap_or(id);
        let Some(k) = all.rows.iter().find(|r| r.device_id == id || r.node_id == id).or_else(|| all.rows.iter().find(|r| whole(r.device_id) == whole(id))).map(NetRow::key) else {
            return kit::toast::info(cx.ctx, if then == Then::Identify { "The controller lists no network address for this device, so there is nothing to identify. If it has a jack, connect it under Control/AV; if it should be on the network, look for another driver in System Design." } else { "The controller lists no network address for this device." })
        };
        let Some(r) = self.net.take(k) else { return };
        // It may stand in a room that is folded up.
        self.net.closed.remove(&room_key(&r));
        match then { Then::Show => {} Then::Identify => self.begin(r, cx), Then::Address => self.ask_address(cx) }
    }

    fn addresses(&mut self, ui: &mut Ui, cx: &mut Cx, answer: area::Loaded<NetReply>) {
        let (_, name, icon) = SHEETS[SHEETS.iter().position(|s| s.0 == self.net.sheet).unwrap_or(0)];
        let mut mine: Vec<NetRow> = answer.value.as_ref().map(|r| r.rows.iter().filter(|x| x.network == self.net.sheet.key()).cloned().collect()).unwrap_or_default();
        in_tree_order(&mut mine);
        let (known, online) = (mine.iter().filter(|r| r.identified).count(), mine.iter().filter(|r| r.online == Some(true)).count());
        let mut all = false;
        let zigbee = self.net.sheet == Sheet::Zigbee;
        let signal = (zigbee && self.net.signal).then(|| cx.ops.read::<Value>("tools", "zigbee_nodes", json!({})));
        let hearing = signal.as_ref().is_some_and(|s| s.busy);
        // In a narrow pane the title keeps its room: what belongs to the network goes into the line of tools below.
        let narrow = ui.available_width() < 600.0;
        let count = if mine.is_empty() { String::new() } else { format!("{}, {known} identified, {online} online", if mine.len() == 1 { "1 device".to_string() } else { format!("{} devices", mine.len()) }) };
        let mesh = |ui: &mut Ui, me: &mut Self, cx: &mut Cx| {
            // Signal, routes and versions of the mesh are read by listening for a while: that page is in Tools.
            if zigbee && controls::button(ui, Icon::Zigbee, "Zigbee health").on_hover_text("Signal, route, version and state of every Zigbee device. It opens in Tools.").clicked() { cx.publish(Msg::Run("tools.zigbee".into())) }
            if zigbee && !mine.is_empty() && controls::button_with(ui, Icon::Wifi, if hearing { "Listening..." } else { "Read signal" }, controls::Tone::Normal, !hearing, "The controller is being asked").on_hover_text("How well the controller hears each device, beside it in the list").clicked() { if me.net.signal { cx.ops.refresh("tools/zigbee_nodes") } me.net.signal = true }
        };
        controls::pane_title(ui, &format!("{name} Connections"), |ui| {
            if !narrow || mine.is_empty() { mesh(ui, self, cx) }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("connections/network") }
            // Composer's button, in Composer's place. It asks, and the number has to be typed.
            if !mine.is_empty() && controls::button_with(ui, Icon::None, &format!("Disconnect All {}", word_of(self.net.sheet.key())), controls::Tone::Normal, known > 0 && !look_only(cx), if look_only(cx) { LOOK_ONLY } else { "No device here has an address" }).clicked() { all = true }
            ui.add_space(4.0);
            if !narrow && !count.is_empty() { controls::hint(ui, &count); }
            if self.jobs.any() { states::busy(ui) }
        });
        if all { self.ask_clear_all(self.net.sheet.key(), cx) }
        if answer.show(ui, cx.ops, "Reading the addresses...").is_none() { return }
        if mine.is_empty() {
            // A Z-Wave lamp may be here, or on an outlet module: that one is a connection of its own, under Control/AV.
            if self.net.sheet == Sheet::Zwave {
                let seen = match self.net.kept_found.as_ref().and_then(|f| f.other.get("zwavedevices").copied()) { Some(n) if n > 0 => format!("The controller sees {n} Z-Wave devices. "), _ => String::new() };
                match states::offer(ui, icon, "No device of this project has a Z-Wave address.", &format!("{seen}A device whose driver has a Z-Wave connection is listed here as soon as it is in the project. A lamp on an outlet module is connected to its module, under Control/AV."), &[(Icon::AreaSystem, "Go to System Design"), (Icon::AreaConnections, "Go to Control/AV")]) {
                    Some(0) => cx.publish(Msg::Show("system")),
                    Some(_) => self.turn_to(View::Devices),
                    None => {}
                }
                return;
            }
            let word = if self.net.sheet == Sheet::Zigbee { "Zigbee" } else { "IP" };
            if states::offer(ui, icon, &format!("No device of this project is on the {word} network."), "Add it in System Design, then Identify it here.", &[(Icon::AreaSystem, "Go to System Design")]).is_some() { cx.publish(Msg::Show("system")) }
            return;
        }
        let row = self.net.row();
        if let Some(s) = &signal {
            if let Some(e) = &s.error { states::note(ui, Icon::Warning, &format!("The signal could not be read: {}", e.message)) }
            else if let Some(n) = s.value.as_ref().filter(|v| v["nodes"].as_array().is_some_and(Vec::is_empty)).and_then(|v| v["note"].as_str()) { states::note(ui, Icon::Info, n) }
        }
        let mut run = None;
        // In a narrow pane the search stands on a line of its own: beside the buttons it would lie on them.
        controls::toolbar(ui, |ui| {
            let (one, why) = if look_only(cx) { (false, LOOK_ONLY) } else { (row.is_some(), "Select a device first") };
            if controls::button_with(ui, Icon::Target, "Identify", controls::Tone::Normal, one, why).on_hover_text("The controller waits. Press the button on the device and the project learns its address.").clicked() { run = Some(Wish::Identify) }
            if controls::button_with(ui, Icon::Edit, "Set address", controls::Tone::Normal, one, why).on_hover_text("Type the address yourself.").clicked() { run = Some(Wish::Address) }
            let has = one && row.as_ref().is_some_and(|r| r.identified);
            if controls::button_with(ui, Icon::Unbind, "Disconnect", controls::Tone::Normal, has, if one { "This device has no address" } else { why }).on_hover_text("Takes the address away from this device. It asks first.").clicked() { run = Some(Wish::Clear) }
            controls::segments(ui, &mut self.net.list, &[(false, "Tree"), (true, "List")]);
            if narrow { mesh(ui, self, cx); controls::hint(ui, &count); } else { self.find_address(ui) }
        });
        if narrow { controls::toolbar(ui, |ui| self.find_address(ui)) }
        if self.elsewhere(ui, cx, &mine) { return }
        // By room, or as a list that can be sorted. While searching it is always the list.
        let list = self.net.list || !self.net.rows.filter.trim().is_empty();
        let mut rows: Vec<Row> = Vec::new();
        if list { rows.extend(mine.iter().map(Row::Device)) } else {
            // The rooms stand as they do in the project tree, and the devices in them too.
            let mut by: Vec<(&str, Vec<&NetRow>)> = Vec::new();
            for r in &mine { let room = room_of(r); match by.iter_mut().find(|b| b.0 == room) { Some(b) => b.1.push(r), None => by.push((room, vec![r])) } }
            for (room, v) in by {
                let id = kit::tree::key(&("room", room));
                rows.push(Row::Room(id, room, v.len(), v.iter().filter(|r| r.online == Some(true)).count()));
                if !self.net.closed.contains(&id) { rows.extend(v.into_iter().map(Row::Device)) }
            }
        }
        let mut cols = match (self.net.sheet, list) { (Sheet::Ip, true) => IP_LIST, (Sheet::Ip, false) => IP, (_, true) => RADIO_LIST, (_, false) => RADIO }.to_vec();
        if signal.is_some() { cols.push(SIGNAL) }
        let (cols, gone) = columns_for(&cols, ui.available_width());
        let nodes = signal.as_ref().and_then(|s| s.value.clone());
        // Without a column for the IP address the one for the address has it, when it is known.
        let own_ip = cols.iter().any(|c| c.key == "ip");
        let knows = self.net.knows.clone();
        let one = |r: &NetRow| knows.one(r);
        let state = |r: &NetRow| -> String { match one(r).map_or("", One::word) { "" => r.state().to_string(), w => w.to_string() } };
        let c = colors();
        let kept = self.net.kept_found.clone();
        let held_found = drag::held(ui.ctx()).filter(|h| h.kind == "found").and_then(|h| self.net.found(*h.ids.first()?));
        let mut t = std::mem::take(&mut self.net.rows);
        let lit = t.one().filter(|_| self.net.lively);
        if !list { t.sort = None }
        let at = |k: i64| mine.iter().find(|r| r.key() == k);
        let say = |r: &NetRow, key: &str| -> String { match key {
            "device" => r.device_name.clone(), "room" => r.room.clone().unwrap_or_default(), "address" => shown(r, kept.as_deref()), "port" => r.port.map(|p| p.to_string()).unwrap_or_default(),
            "type" => r.sort().to_string(), "kind" => if r.identified { r.address_type_label.clone() } else { String::new() }, "known" => if own_ip { r.address.clone() } else { shown(r, kept.as_deref()) },
            "ip" => { let a = shown(r, kept.as_deref()); if a.parse::<std::net::IpAddr>().is_ok() { a } else { String::new() } }
            "state" => state(r), "signal" => nodes.as_ref().map_or(String::new(), |v| heard(v, r)), _ => model(r).to_string(),
        } };
        let out = t.view(&cols, rows.len(), |i| match &rows[i] { Row::Room(id, ..) => *id, Row::Device(r) => r.key() })
            .text(|i, col| match &rows[i] {
                Row::Room(_, name, n, on) => match cols[col].key { "device" => format!("{name}  ({n})"), "state" if *on > 0 => format!("{on} online"), _ => String::new() }.into(),
                Row::Device(r) => say(r, cols[col].key).into(),
            })
            .icon(|i| match &rows[i] { Row::Room(id, ..) => (if self.net.closed.contains(id) { Icon::Expand } else { Icon::Collapse }, None), Row::Device(_) if !list => (Icon::None, None), Row::Device(r) => (item_icon(&r.device_kind, r.driver.as_deref()), None) })
            .tone(|i| match &rows[i] { Row::Room(..) => Some(c.strong), Row::Device(r) => match &held_found { Some(f) if may_use(Some(f), Some(r)).is_err() => Some(c.faint), Some(f) if f.fits(r) => Some(c.ok), _ => None } })
            .cell(|ui, i, col| match (&rows[i], cols[col].key) {
                // Under its room a device stands one step in.
                (Row::Device(r), "device") if !list => { let i = item_icon(&r.device_kind, r.driver.as_deref()); if lit == Some(r.key()) { i.show_with(ui, sizes().icon, c.select_text); } else { i.show(ui); } ui.add(egui::Label::new(RichText::new(&r.device_name).color(if lit == Some(r.key()) { c.select_text } else if held_found.as_ref().is_some_and(|f| f.fits(r)) { c.ok } else { c.text })).truncate().selectable(false)); true }
                (Row::Device(r), "state") => { let (icon, ink) = if !r.identified { (Icon::Blocked, c.faint) } else { match r.online { Some(true) => (Icon::Online, c.ok), Some(false) => (Icon::Offline, c.danger), None => (Icon::Pending, c.muted) } }; let (icon, ink) = if one(r).is_some_and(|o| !o.word().is_empty()) { (Icon::Warning, c.warn) } else { (icon, ink) }; let ink = if lit == Some(r.key()) { c.select_text } else { ink }; icon.show_with(ui, sizes().icon - 2.0, ink); ui.add(egui::Label::new(RichText::new(state(r)).color(ink)).truncate().selectable(false)); true }
                // Its web page, one click away, where its address stands.
                (Row::Device(r), "address" | "known") if one(r).is_some_and(|o| o.seen.as_ref().is_some_and(|s| !s.web.is_empty())) => {
                    let url = one(r).and_then(|o| o.seen.as_ref()).map_or("", |s| s.web.as_str());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        known::web(ui, &r.device_name, url);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(RichText::new(say(r, cols[col].key)).color(if lit == Some(r.key()) { c.select_text } else { c.text })).truncate().selectable(false)));
                    });
                    true
                }
                _ => false,
            })
            .tip(|i| match &rows[i] { Row::Device(r) => one(r).and_then(One::says).map(|s| s.1).into_iter().chain(gone.iter().map(|c| (c.title, say(r, c.key))).filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| format!("{k}: {v}"))).collect::<Vec<_>>().join("\n"), Row::Room(..) => String::new() })
            .single().drag("net-device")
            .accept(|h, k| if h.kind == "found" { may_use(held_found.as_ref(), k.and_then(at)) } else { Err("Only an available device can be dropped here".into()) })
            .empty("No device like that").show(ui);
        if self.net.lively != out.focused { self.net.lively = out.focused; ui.ctx().request_repaint() }
        // A room heading only opens and closes.
        if out.changed && let Some(k) = t.one() && at(k).is_none() { t.selected.clear(); if !ui.input(|i| i.pointer.button_released(egui::PointerButton::Secondary)) && !self.net.closed.remove(&k) { self.net.closed.insert(k); } }
        // On the address a double click types it, as in Composer. Anywhere else, and Enter, is Identify.
        if out.activated.is_some_and(|k| at(k).is_some()) {
            let typing = !out.entered && out.column.and_then(|n| cols.get(n)).is_some_and(|c| matches!(c.key, "address" | "known" | "ip"));
            run = Some(if typing { Wish::Address } else { Wish::Identify });
        }
        let (mut open, mut swap, mut terminal, mut fold, mut tool) = (None, None, None, None, None);
        let look = look_only(cx);
        out.menu(|ui, k| if let Some(r) = at(k) {
            if menu::item_with(ui, Icon::Target, "Identify...", "Enter", None, off(look, "")).clicked() { run = Some(Wish::Identify) }
            if menu::item_with(ui, Icon::Edit, "Set address...", "", None, off(look, "")).clicked() { run = Some(Wish::Address) }
            if r.identified { if risky(ui, look, Icon::Unbind, "Disconnect...", "Del").clicked() { run = Some(Wish::Clear) } } else { menu::item_with(ui, Icon::Unbind, "Disconnect...", "Del", None, "This device has no address"); }
            if menu::item_with(ui, Icon::Compare, "Replace with another device...", "", None, off(look, "")).clicked() { swap = Some(r.node_id) }
            menu::separator(ui);
            if menu::item_with(ui, Icon::Copy, "Copy address", "", None, if r.address.is_empty() { "This device has no address" } else { "" }).clicked() { ui.ctx().copy_text(shown(r, kept.as_deref())) }
            if menu::item(ui, Icon::Jump, "Show in Control/AV", "").clicked() { open = Some(r.node_id) }
            if r.network == "ip" {
                let (o, at) = (one(r), shown(r, kept.as_deref()));
                let url = o.and_then(|o| o.seen.as_ref()).map_or("", |s| s.web.as_str());
                if menu::item_with(ui, Icon::Network, "Open its web page", "", None, if url.is_empty() { "No web page was found on it" } else { "" }).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(url)) }
                let why = if at.parse::<std::net::IpAddr>().is_ok() { "" } else { "Its IP address is not known" };
                if menu::item_with(ui, Icon::Online, "Ping", "", None, why).clicked() { tool = Some(Do::Ping(at.clone())) }
                if menu::item_with(ui, Icon::List, "Show in Network", "", None, why).clicked() { tool = Some(Do::Network(at)) }
            }
            // Composer's way into a device that has an address. The files of the device are on the same page.
            if r.network == "ip" && menu::item_with(ui, Icon::Serial, "Terminal and File Browser", "", None, if shown(r, kept.as_deref()).parse::<std::net::IpAddr>().is_ok() { "" } else { "The IP address of this device is not known. Identify it first" }).clicked() { terminal = Some((shown(r, kept.as_deref()), model(r).to_string())) }
            menu::separator(ui);
            Self::fold_menu(ui, list, &mut fold);
            if menu::item(ui, Icon::Refresh, "Refresh", "").clicked() { fold = Some(Fold::Read) }
        } else {
            Self::fold_menu(ui, list, &mut fold);
            if menu::item(ui, Icon::Refresh, "Refresh", "").clicked() { fold = Some(Fold::Read) }
        });
        if !list && !mine.is_empty() && out.focused && ui.input(|i| i.key_pressed(Key::ArrowLeft)) && let Some(r) = t.one().and_then(at) { let id = room_key(r); self.net.closed.insert(id); t.selected.clear() }
        let landed = out.dropped().and_then(|(_, k)| Some((held_found.clone()?, at(k?)?.clone())));
        self.net.rows = t;
        if let Some((f, r)) = landed { self.assign(&r, &f, cx) }
        match fold {
            Some(Fold::Read) => cx.ops.refresh("connections/network"),
            Some(Fold::All) => self.net.closed.clear(),
            Some(Fold::Rooms) => { self.net.closed = mine.iter().map(room_key).collect(); self.net.rows.selected.clear() }
            None => {}
        }
        if let Some((address, model)) = terminal { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "terminal", data: json!({ "address": address, "model": model }) }) }
        if let Some(t) = tool { self.tool(t, cx) }
        if let Some(id) = open { self.open(id, None, cx) }
        if let Some(id) = swap { self.replace_device(id, cx) }
        match run { Some(Wish::Identify) => if let Some(r) = self.net.row() { self.begin(r, cx) }, Some(Wish::Address) => self.ask_address(cx), Some(Wish::Clear) => self.ask_clear(cx), None => {} }
    }
    /// Composer's two lines for the whole list. As a list there is nothing to fold.
    fn fold_menu(ui: &mut Ui, list: bool, fold: &mut Option<Fold>) {
        let why = if list { "Only in the Tree view" } else { "" };
        if menu::item_with(ui, Icon::Expand, "Collapse to Room", "", None, why).clicked() { *fold = Some(Fold::Rooms) }
        if menu::item_with(ui, Icon::Collapse, "Expand All", "", None, why).clicked() { *fold = Some(Fold::All) }
    }
    fn find_address(&mut self, ui: &mut Ui) {
        let r = controls::search(ui, &mut self.net.rows.filter, "Find a device or address", 0.0);
        if std::mem::take(&mut self.to_find) { r.request_focus() }
    }
    /// The words that were searched have no row in this network: where the device is. True when it said so.
    fn elsewhere(&mut self, ui: &mut Ui, cx: &mut Cx, mine: &[NetRow]) -> bool {
        let words = self.net.rows.filter.to_lowercase();
        if words.trim().is_empty() || self.net.kept.is_none() { return false }
        let has = |t: String| { let t = t.to_lowercase(); words.split_whitespace().all(|w| t.contains(w)) };
        let kept = self.net.kept_found.clone();
        let row = |r: &NetRow| has(format!("{} {} {} {} {} {}", r.device_name, r.room.as_deref().unwrap_or(""), shown(r, kept.as_deref()), r.port.map_or(String::new(), |p| p.to_string()), r.state(), model(r)));
        if mine.iter().any(row) { return false }
        if let Some(r) = self.net.kept.iter().flat_map(|k| k.rows.iter()).find(|r| r.network != self.net.sheet.key() && row(r)).cloned() {
            let place = SHEETS.iter().find(|s| s.0.key() == r.network).map_or("another network", |s| s.1);
            if states::offer(ui, Icon::Info, &format!("{} is under {place}.", r.device_name), "", &[(Icon::Jump, "Show it")]).is_some() { self.net.show(r.device_id, Then::Show) }
            return true;
        }
        // In the project, but not in any of these lists. The names come from the tree.
        let Some(tree) = cx.ops.read::<TreeReply>("connections", "tree", json!({})).value else { return false };
        let project = keep(&mut self.project, &tree, TreeReply::project);
        let Some(n) = project.rows.iter().find(|n| project.drivers.contains_key(&n.id) && n.icon != Icon::Room && !project.is_place(n.id) && has(n.label.clone())) else { return false };
        match states::offer(ui, Icon::Info, &format!("{} is in the project, but the controller lists no network address for it.", n.label), "", &[(Icon::AreaSystem, "Show in System Design"), (Icon::Compare, "Replace with another device...")]) {
            Some(0) => self.show_in("system", n.id, cx),
            Some(_) => self.replace_device(n.id, cx),
            None => {}
        }
        true
    }

    /// The devices that announce themselves.
    fn available(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let row = self.net.row();
        let picked = self.net.found.one().and_then(|k| self.net.found(k));
        let (mut give, mut scan, mut add) = (None, false, None);
        let answer = cx.ops.read::<FoundReply>("connections", "available", json!({}));
        let narrow = ui.available_width() < 300.0;
        controls::pane_title(ui, "Available Devices", |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("connections/available") }
            let on = self.net.knows.scanning();
            const ABOUT: &str = "This computer looks for every device on the network, also for those that do not announce themselves to Control4. They are added to this list.";
            if controls::button_with(ui, Icon::Search, if on { "Scanning..." } else { "Scan" }, controls::Tone::Quiet, !on, "The scan is running").on_hover_text(ABOUT).clicked() { scan = true }
        });
        if scan { self.tool(Do::Scan, cx) }
        controls::toolbar(ui, |ui| {
            let why = match (&row, &picked) { _ if look_only(cx) => LOOK_ONLY.to_string(), (None, _) => "Select the project device first".to_string(), (_, None) => "Select an available device below".to_string(), (r, f) => may_use(f.as_ref(), r.as_ref()).err().unwrap_or_default() };
            let label = row.as_ref().map_or("Use".to_string(), |r| format!("Use for {}", wires::cut_to(&r.device_name, 22)));
            let b = controls::button_with(ui, Icon::Bind, &label, controls::Tone::Primary, why.is_empty(), &why);
            give = if b.clicked() { picked.clone() } else { None };
            if why.is_empty() { b.on_hover_text("Give the selected project device this one's address"); }
        });
        let Some(reply) = answer.show(ui, cx.ops, "Looking on the network...") else { return };
        self.net.kept_found = Some(reply.clone());
        let more = self.net.others.clone();
        let v: Vec<&Found> = reply.devices.iter().chain(&more).collect();
        let knows = self.net.knows.clone();
        let from = |f: &Found| if f.from.is_empty() { if knows.also(&f.address) { "Control4, Scan" } else { "Control4" }.to_string() } else { f.from.clone() };
        // The number stands at the bottom, as in Composer.
        let total = if more.is_empty() { format!("Total Available Devices: {}", v.len()) } else { format!("Total Available Devices: {}, {} of them only found by the scan or OvrC", v.len(), more.len()) };
        let whole = ui.available_rect_before_wrap();
        let (list, foot) = whole.split_top_bottom_at_y(whole.bottom() - sizes().row);
        ui.painter().text(foot.left_center() + egui::vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, total.clone(), kit::theme::small(), colors().muted);
        let told = ui.interact(foot, ui.scope_id().with("total"), egui::Sense::hover());
        told.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, total.clone()));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("available").max_rect(list));
        let ui = &mut ui;
        let held = drag::held(ui.ctx()).filter(|h| h.kind == "net-device").and_then(|h| self.net.by_key(*h.ids.first()?));
        let c = colors();
        let mut t = std::mem::take(&mut self.net.found);
        let find = |k: i64| v.iter().find(|f| f.key() == k).copied();
        // What gives way in a narrow pane is told when the pointer rests on a row.
        let cols = drop_columns(FOUND, if narrow { 240.0 } else { f32::INFINITY }, &["from", "used"]).0;
        let out = t.view(&cols, v.len(), |i| v[i].key())
            .text(|i, col| match cols[col].key { "name" => v[i].name().into(), "address" => v[i].address.as_str().into(), "from" => from(v[i]).into(), _ => v[i].used_by.as_ref().map_or("", |u| u.device_name.as_str()).into() })
            .icon(|i| if row.as_ref().is_some_and(|r| v[i].fits(r)) { (Icon::Check, None) } else { (item_icon("device", Some(&v[i].driver)), None) })
            .tone(|i| if row.as_ref().or(held.as_ref()).is_some_and(|r| v[i].fits(r)) { Some(c.ok) } else if v[i].used_by.is_some() { Some(c.muted) } else { None })
            .tip(|i| [("Maker", v[i].manufacturer.clone()), ("Model", v[i].model.clone()), ("MAC", v[i].mac.clone()), ("Found by", from(v[i])), ("Used by", v[i].used_by.as_ref().map_or(String::new(), |u| u.device_name.clone()))].into_iter().filter(|(_, t)| !t.is_empty()).map(|(k, t)| format!("{k}: {t}")).collect::<Vec<_>>().join("\n"))
            .single().drag("found")
            .accept(|h, k| if h.kind == "net-device" { may_use(k.and_then(find), held.as_ref()) } else { Err("Only a project device can be dropped here".into()) })
            .empty("No available devices. Is the address known? Select the device and press Set address.").show(ui);
        out.menu(|ui, k| if let Some(f) = find(k) {
            let why = match &row { _ if look_only(cx) => LOOK_ONLY.to_string(), None => "Select the project device first".to_string(), r => may_use(Some(f), r.as_ref()).err().unwrap_or_default() };
            if menu::item_with(ui, Icon::Bind, &row.as_ref().map_or("Use".to_string(), |r| format!("Use for {}", r.device_name)), "", None, &why).clicked() { give = Some(f.clone()) }
            if menu::item_with(ui, Icon::Add, "Add to the project...", "", None, match &f.used_by { _ if look_only(cx) => LOOK_ONLY, Some(_) => "It is in the project already", None => "" }).on_hover_text("Opens System Design with the driver that fits and this address.").clicked() { add = Some(f.clone()) }
            menu::separator(ui);
            if menu::item_with(ui, Icon::Jump, "Open its web page", "", None, if f.web.is_empty() { "No web page was found on it" } else { "" }).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&f.web)) }
            if menu::item(ui, Icon::Copy, "Copy address", "").clicked() { ui.ctx().copy_text(f.address.clone()) }
        });
        if let Some(f) = add { cx.publish(Msg::Show("system")); cx.publish(Msg::Other { to: "system", what: "add_found", data: json!({ "address": f.address, "uuid": f.uuid, "type": f.kind, "name": f.name(), "driver": f.driver, "manufacturer": f.manufacturer, "model": f.model }) }) }
        if let Some(k) = out.activated && let Some(f) = find(k) { match (&row, may_use(Some(f), row.as_ref())) { (None, _) => kit::toast::info(cx.ctx, "Select the project device first."), (_, Err(why)) => kit::toast::info(cx.ctx, why), _ => give = Some(f.clone()) } }
        let landed = out.dropped().and_then(|(_, k)| Some((held.clone()?, find(k?)?.clone())));
        self.net.found = t;
        if let Some((r, f)) = landed { self.assign(&r, &f, cx) } else if let (Some(r), Some(f)) = (row, give) { self.assign(&r, &f, cx) }
    }

    fn facts(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let row = self.net.row();
        let knows = self.net.knows.clone();
        let one = row.as_ref().and_then(|r| knows.one(r));
        let found = self.net.found.one().and_then(|k| self.net.found(k));
        controls::pane_title(ui, row.as_ref().map(|r| r.device_name.as_str()).or(found.as_ref().map(Found::name)).unwrap_or("Details"), |ui| if let Some((o, s)) = one.and_then(|o| Some((o, o.seen.as_ref()?))) { known::web(ui, &o.row.device_name, &s.web); });
        // A line with nothing to say is left out.
        let mut list: Vec<(&str, String)> = Vec::new();
        let mut more: Vec<(&str, String)> = Vec::new();
        if let Some(r) = &row {
            let ip = r.network == "ip";
            let address = self.net.address(r);
            list.push(("Status", r.state().to_string()));
            list.push(("Address", address.clone()));
            if ip && r.ip != address { list.push(("IP address", r.ip.clone())) }
            if r.identified { list.push(("Address type", r.address_type_label.clone())) }
            list.push(("Type", r.sort().to_string()));
            list.push(("Model", model(r).to_string()));
            list.push(("Firmware", r.firmware.clone()));
            if let Some(o) = one {
                if let Some(s) = &o.seen { list.push(("MAC", s.mac.clone())); list.push(("Scan", format!("{} at {}{}", s.label(), s.ip, if s.last_seen > 0 { format!(", {}", kit::when::ms(s.last_seen).ago()) } else { String::new() }))) }
                if let Some(t) = &o.theirs { list.push(("OvrC", [known::ovrc(t).1.trim_start_matches("OvrC: ").to_string(), t.name.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))) }
                list.extend(knows.plugs(cx, o));
            }
            if ip {
                more.push(("Port", r.port.map_or(String::new(), |p| p.to_string())));
                more.push(("UUID", r.uuid.clone()));
                more.push(("Gateway", r.gateway.clone()));
            }
            more.push(("Network link", match r.link_up { Some(true) => "up", Some(false) => "down", None => "" }.into()));
            more.push(("Device ID", r.device_id.to_string()));
        } else if let Some(f) = &found {
            list = vec![("Address", f.address.clone()), ("Type", f.kind.clone()), ("Manufacturer", f.manufacturer.clone()), ("Model", f.model.clone()), ("Driver", f.driver.clone()), ("Used By", f.used_by.as_ref().map_or(String::new(), |u| u.device_name.clone())), ("MAC", f.mac.clone()), ("Found by", f.from.clone())];
            more = vec![("UUID", f.uuid.clone())];
        } else { return states::empty(ui, Icon::Info, "Nothing selected", "Select a device to see all about its address.") }
        for l in [&mut list, &mut more] { l.retain(|(_, v)| !v.trim().is_empty()) }
        let line = |ui: &mut Ui, k: &str, v: &str| { ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(104.0, sizes().row - 5.0), egui::Sense::hover());
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, k, kit::theme::body(), colors().muted);
            controls::value(ui, v);
        }); };
        let look = look_only(cx);
        let (mut tool, mut take, mut lease, mut port) = (None, None, None, None);
        kit::scroll(ui, "facts", |ui| controls::padded(ui, |ui| {
            if let Some(o) = one
                && let Some((how, text)) = o.says() {
                    states::note(ui, if how == known::Tone::Bad { Icon::Warning } else { Icon::Info }, &text);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(s) = o.moved() && controls::button_with(ui, Icon::Bind, &format!("Use {}", s.ip), controls::Tone::Primary, !look, LOOK_ONLY).on_hover_text("The project looks for it at its new address").clicked() { take = Some((o.clone(), s.clone())) }
                        if let Some(p) = o.port_shut().filter(|_| o.row.online == Some(false)) && controls::button(ui, Icon::Serial, &format!("Try port {p}")).on_hover_text("Asks the device on that port now").clicked() { port = Some((o.clone(), p)) }
                    });
                    ui.add_space(4.0);
                }
            if let Some(o) = one {
                // Above its lines: what one can do with it is what one came for.
                tool = known::tools(ui, o, look);
                // Asked for ahead: which router it is has to be known when the button is pressed.
                let _ = cx.ops.read::<Value>("net", "networks", json!({}));
                if let Some(s) = o.seen.as_ref().filter(|s| !s.mac.is_empty() && !s.ip.is_empty()) && controls::button_with(ui, Icon::Lock, "Always give it this address...", controls::Tone::Quiet, true, "").on_hover_text("The router keeps this address for it, so that it is still there tomorrow").clicked() { lease = Some((o.row.device_name.clone(), s.clone())) }
                ui.add_space(4.0);
            }
            for (k, v) in &list { line(ui, k, v) }
            if more.is_empty() { return }
            ui.add_space(4.0);
            if ui.horizontal(|ui| { if self.net.more { Icon::Collapse } else { Icon::Expand }.show(ui); controls::link(ui, if self.net.more { "Less" } else { "More" }).clicked() }).inner { self.net.more = !self.net.more }
            if self.net.more { for (k, v) in &more { line(ui, k, v) } }
        }));
        if let Some(t) = tool { self.tool(t, cx) }
        if let Some((o, s)) = take { self.take_over(&o, &s, cx) }
        if let Some((o, p)) = port { let job = cx.run("net", "port_check", json!({ "address": o.ip, "ports": p.to_string(), "wait": true })); self.jobs.start(Todo::Port(o.row.device_name.clone(), p), job) }
        if let Some((name, s)) = lease { self.ask_lease(name, &s, cx) }
    }
    /// A button beside a device: another page opens, or something is done here.
    pub(super) fn tool(&mut self, t: Do, cx: &mut Cx) {
        let scan = t == Do::Scan;
        if let Some(call) = known::follow(cx, t) { let job = cx.run(&call.area, &call.op, call.args); self.jobs.start(if scan { Todo::Scan } else { Todo::Restart }, job) }
    }
    /// The project looks for a device where it is now.
    fn take_over(&mut self, o: &One, to: &known::Seen, cx: &mut Cx) {
        let call = o.give(to, &self.net.knows);
        self.go(format!("{} is now looked for at {}", o.row.device_name, to.ip), area::said("change", &format!("address of {}", o.row.device_name), o.row.shown(), &to.ip), call, cx);
    }
    /// The router keeps the address of a device. Which router: the one of the network that this address is in.
    fn ask_lease(&mut self, name: String, s: &known::Seen, cx: &Cx) {
        let nets = cx.ops.read::<Value>("net", "networks", json!({}));
        let Some(router) = nets.value.as_ref().and_then(|v| known::router_of(v, &s.ip)) else {
            if nets.busy { return kit::toast::info(cx.ctx, "Still reading which networks this computer is on. Try again in a moment.") }
            return kit::toast::info(cx.ctx, format!("{} is in a network that this computer is not on, so its router is not known. Open Network > Tools > Fixed addresses and type the router.", s.ip))
        };
        let call = Call::new("net", "lease_fix", json!({ "router": router, "mac": s.mac, "address": s.ip, "name": name }));
        self.ask = Some(Ask::new(format!("Always give {name} this address?"), format!("The router at {router} keeps {} for {name} ({}). Nothing changes at the device. It works with a MikroTik router; for another one its web page opens.", s.ip, s.mac), "Keep it", Question::Lease(name, call)));
    }
    /// An address was given: from now on it is looked at whether the device answers there.
    pub(super) fn watch_new(&mut self, args: &Value, cx: &Cx) {
        let of = |k: &str| args[k].as_i64().unwrap_or(0);
        if self.net.by_key(key(of("device"), of("binding"))).is_some_and(|r| r.network == "ip") { self.net.check = known::Expect::new(args, cx) }
    }
    pub(super) fn check_new(&mut self, cx: &Cx) { let knows = self.net.knows.clone(); self.net.check.take_if(|c| c.look(cx, &knows)); }

    // ---- changes

    pub(super) fn assign(&mut self, r: &NetRow, f: &Found, cx: &mut Cx) {
        if locked(cx) { return }
        let call = Call::new("connections", "network_set", if f.uuid.is_empty() { json!({ "device": r.device_id, "binding": r.binding_id, "address": f.address, "type": 2, "search_type": r.ssdp_type }) } else { json!({ "device": r.device_id, "binding": r.binding_id, "address": f.uuid, "type": 1, "search_type": f.kind }) });
        let (said, title) = (format!("{} is now {}", r.device_name, f.name()), area::said("change", &format!("address of {}", r.device_name), r.shown(), f.name()));
        // Say it when another device loses it, when an address goes, or when it is another sort of device.
        let mut why = Vec::new();
        if let Some(u) = &f.used_by { why.push(format!("{} is used by {}.", f.name(), u.device_name)) }
        if r.identified { why.push(format!("{} now has {}. That is replaced.", r.device_name, r.shown())) }
        if !r.sort().is_empty() && !f.kind.is_empty() && !f.fits(r) { why.push(format!("The driver expects {}, this one is {}.", r.sort(), f.kind)) }
        if why.is_empty() { self.go(said, title, call, cx) } else { self.ask = Some(Ask::danger(format!("Use {} for {}?", f.name(), r.device_name), why.join("\n"), "Use", Question::Go { said, title, call })) }
    }
    pub(super) fn ask_address(&mut self, cx: &Cx) {
        let Some(r) = self.net.row().filter(|_| !locked(cx)) else { return };
        self.net.asking = Some(Asking::new(&r, r.addr.clone(), None));
    }
    pub(super) fn set_address(&mut self, r: &NetRow, text: &str, cx: &mut Cx) {
        if text == r.addr { return }
        // A slip of the finger is no error of the controller: it is caught before anything is sent.
        if let Err(e) = c4_area_connections::check_address(c4_area_connections::address_kind(r.address_type, text), text) { self.net.asking = Some(Asking::new(r, text.to_string(), Some(e.message.clone()))); return }
        self.net.typed = Some((r.clone(), text.to_string()));
        // The driver keeps looking for the same sort of device. What sort of address it is follows from the text and the device.
        let call = Call::new("connections", "network_set", json!({ "device": r.device_id, "binding": r.binding_id, "address": text, "search_type": r.ssdp_type }));
        self.go(format!("{} now has the address {text}", r.device_name), area::said("change", &format!("address of {}", r.device_name), r.shown(), text), call, cx);
    }
    pub(super) fn ask_clear(&mut self, cx: &Cx) { if let Some(r) = self.net.row() { self.ask_clear_of(r, cx) } }
    /// The question before a device loses its address. `r` is the device as it is known now: the Identify window may
    /// know an address that the list has not read yet.
    pub(super) fn ask_clear_of(&mut self, r: NetRow, cx: &Cx) {
        if !r.identified || locked(cx) { return }
        let call = Call::new("connections", "network_clear", json!({ "device": r.device_id, "binding": r.binding_id }));
        self.ask = Some(Ask::danger("Take the address away?", format!("Take the address {} away from {}? The controller cannot reach the device until it is identified again.", r.shown(), r.device_name), "Disconnect", Question::Go { said: format!("{} no longer has an address", r.device_name), title: area::said("remove", &format!("address {} of {}", r.shown(), r.device_name), "", ""), call }));
    }
    pub(super) fn ask_clear_all(&mut self, network: &'static str, cx: &Cx) {
        let count = self.net.known(network);
        if count == 0 || locked(cx) { return }
        let word = word_of(network);
        let text = if count == 1 { format!("This takes the address away from the only {word} device that has one. It does not work until it is identified again. Type 1 to go on.") } else { format!("This takes the address away from all {count} {word} devices of this project. None of them works until it is identified again. Type {count} to go on.") };
        self.ask = Some(Ask::text(format!("Disconnect All {word}"), text, "", "Disconnect all", Question::ClearAll { network, count }));
    }
    fn walk_from(&mut self, r: &NetRow) { self.net.walk = self.net.in_order(&r.network) }
    /// Identify, asked for on the Network tab itself: one without an address is waited for at once, one that has an
    /// address is only shown. A stray press on some device must never replace a good address.
    /// In a system that is look only the window would have nothing that can be pressed: the reason is said instead.
    pub(super) fn begin(&mut self, r: NetRow, cx: &mut Cx) { if locked(cx) { return } self.walk_from(&r); self.arrive(r, cx) }
    /// The person has just pressed Identify for this very device: the controller waits now.
    pub(super) fn wait_from(&mut self, r: NetRow, cx: &mut Cx) { if locked(cx) { return } self.walk_from(&r); self.wait_for(r, cx) }
    /// Identify for the device that is selected, on whatever tab that is.
    pub(super) fn identify_selected(&mut self, cx: &mut Cx) {
        if locked(cx) { return }
        if self.view == View::Network { return match self.net.row() { Some(r) => self.begin(r, cx), None => kit::toast::info(cx.ctx, "Select a device, then Identify.") } }
        let device = match self.view { View::Devices => self.device.filter(|d| !self.on_place() && self.project.as_ref().and_then(|p| p.1.node(*d)).is_none_or(|n| n.icon != Icon::Room)), View::All => self.point_line().map(|l| l.end.node), _ => None };
        self.turn_to(View::Network);
        match device { Some(id) => self.net.show(id, Then::Identify), None => kit::toast::info(cx.ctx, "Select a device, then Identify.") }
    }
    /// Go to a device in the Identify window. One that has no address is waited for at once, as in Composer; one
    /// that has one is only shown.
    pub(super) fn arrive(&mut self, r: NetRow, cx: &mut Cx) {
        if r.identified { self.net.identify = Some(Waiting { row: r, since: None, asked: 0.0 }) } else { self.wait_for(r, cx) }
    }
    pub(super) fn wait_for(&mut self, r: NetRow, cx: &mut Cx) { if locked(cx) { return } let job = cx.run("connections", "identify", json!({ "device": r.device_id, "binding": r.binding_id })); self.jobs.start(Todo::Identify(r), job) }

    /// The Identify window. The controller waits; so do we, and look every three seconds whether the address came.
    /// Previous and Next walk through the devices of the network in one sitting.
    pub(super) fn identify_dialog(&mut self, ui: &mut Ui, cx: &mut Cx) {
        // A question about this device (Disconnect) is answered first.
        if self.ask.is_some() || self.net.asking.is_some() { return }
        let Some(w) = &mut self.net.identify else { return };
        let now = ui.input(|i| i.time);
        let waiting = w.since.is_some();
        if waiting && now - w.asked.max(w.since.unwrap_or(now)) > 3.0 { w.asked = now; cx.ops.refresh("connections/network_device") }
        let live = cx.ops.read::<NetReply>("connections", "network_device", json!({ "id": w.row.device_id })).value;
        let is = live.as_ref().and_then(|r| r.rows.iter().find(|r| r.key() == w.row.key())).cloned().unwrap_or_else(|| w.row.clone());
        let came = waiting && is.identified && is.address != w.row.address;
        let at = self.net.walk.iter().position(|r| r.key() == w.row.key());
        let (before, after) = (at.filter(|a| *a > 0).map(|a| a - 1), at.map(|a| a + 1).filter(|a| *a < self.net.walk.len()));
        let busy = self.jobs.running(|t| matches!(t, Todo::Identify(_) | Todo::StopIdentify | Todo::Step(_)));
        let name = w.row.device_name.clone();
        // Look only may be switched on while this window is open.
        let look = look_only(cx);
        let mut hit = None;
        let open = dialog::show(ui.ctx(), &format!("Identify {}", placed(&w.row)), 600.0, |ui| {
            if let Some(a) = at { controls::hint(ui, &format!("Device {} of {}", a + 1, self.net.walk.len())); }
            ui.add_space(6.0);
            if came { states::note(ui, Icon::Ok, &format!("{name} now has the address {}.{}", is.shown(), if is.online == Some(true) { " It is online." } else { "" })) }
            else if waiting {
                ui.horizontal(|ui| { states::busy(ui); ui.label("Waiting for the device..."); });
                ui.label(what_to_press(&is));
                if is.network == "ip" { controls::hint(ui, "It has no such button? Press Set address and type its address."); }
                controls::hint(ui, &format!("Address now: {}", if is.identified { is.shown() } else { "none" }));
            }
            else if is.identified { states::note(ui, Icon::Info, &format!("Already identified. Its address is {}.", is.shown())) }
            else { controls::hint(ui, "It has no address. Identify waits for the button on the device."); }
        }, |ui| {
            // From the right: the way on first.
            let last = after.is_none();
            if controls::button_with(ui, Icon::None, if last && came { "Done" } else { "Next >" }, if came { controls::Tone::Primary } else { controls::Tone::Normal }, (!last || came) && !busy, if last { "This is the last device" } else { "" }).clicked() { hit = Some(if last { Walk::Close } else { Walk::To(after.unwrap_or(0)) }) }
            if controls::button_with(ui, Icon::None, "< Previous", controls::Tone::Normal, before.is_some() && !busy, if before.is_none() { "This is the first device" } else { "" }).clicked() { hit = before.map(Walk::To) }
            if waiting && !came { if controls::button(ui, Icon::None, "Stop waiting").clicked() { hit = Some(Walk::Stop) } }
            else if controls::button_with(ui, Icon::Target, if is.identified { "Identify again" } else { "Identify" }, if is.identified || came { controls::Tone::Normal } else { controls::Tone::Primary }, !busy && !look, off(look, "")).clicked() { hit = Some(Walk::Wait) }
            if is.identified && controls::button_with(ui, Icon::Unbind, "Disconnect", controls::Tone::Normal, !look, off(look, "")).on_hover_text("Take its address away").clicked() { hit = Some(Walk::Cut) }
            if controls::button_with(ui, Icon::Edit, "Set address", controls::Tone::Normal, !look, off(look, "")).clicked() { hit = Some(Walk::Type) }
        });
        if waiting && !came { ui.ctx().request_repaint_after(std::time::Duration::from_millis(500)) }
        let hit = hit.or((!open).then_some(Walk::Close));
        // The controller stops waiting for this one before anything else is asked of it.
        let (device, binding) = (is.device_id, is.binding_id);
        let stop = move |page: &mut Page, then: Todo, cx: &mut Cx| if !page.jobs.running(|t| matches!(t, Todo::StopIdentify | Todo::Step(_))) { page.jobs.start(then, cx.run("connections", "identify_cancel", json!({ "device": device, "binding": binding }))) };
        let listening = waiting && !came;
        match hit {
            None => {}
            Some(Walk::Close) => { if came { cx.ops.refresh("connections") } if listening { stop(self, Todo::StopIdentify, cx) } else { self.net.identify = None } }
            Some(Walk::Stop) => stop(self, Todo::Step(None), cx),
            Some(Walk::To(n)) => if let Some(next) = self.net.walk.get(n).cloned() {
                if came { cx.ops.refresh("connections") }
                // What the list knows may be older than what the controller says now.
                let next = self.net.by_key(next.key()).unwrap_or(next);
                self.net.rows.select(next.key());
                if listening { stop(self, Todo::Step(Some(next)), cx) } else { self.arrive(next, cx) }
            },
            Some(Walk::Wait) => self.wait_for(is, cx),
            Some(Walk::Cut) => { self.net.rows.select(is.key()); if listening { stop(self, Todo::Step(None), cx) } self.ask_clear_of(is, cx) }
            Some(Walk::Type) => { self.net.rows.select(is.key()); if listening { stop(self, Todo::StopIdentify, cx) } else { self.net.identify = None } self.ask_address(cx) }
        }
    }
}
/// What to do at the device, by what sort of device it is.
fn what_to_press(r: &NetRow) -> String {
    let (name, icon) = (&r.device_name, item_icon(&r.device_kind, r.driver.as_deref()));
    match (r.network.as_str(), icon) {
        ("zigbee", _) => format!("Tap a button on {name} four times now."),
        ("zwave", _) => format!("Press the button on {name} now."),
        (_, Icon::Controller) => format!("Press the identify button on the controller {name} now."),
        _ => format!("Press the identify button on {name} now."),
    }
}
/// "Family Room > Cans": a house has more than one of that name.
fn placed(r: &NetRow) -> String { match &r.room { Some(room) if !room.is_empty() => format!("{room} > {}", r.device_name), _ => r.device_name.clone() } }
/// The name of a network as it stands on screen.
fn word_of(network: &str) -> &'static str { match network { "zigbee" => "Zigbee", "zwave" => "Z-Wave", _ => "IP" } }
/// What was pressed in the Identify window.
enum Walk { To(usize), Wait, Stop, Cut, Type, Close }
enum Wish { Identify, Address, Clear }
/// What the menu of a row does with the whole list.
enum Fold { Rooms, All, Read }
fn room_of(r: &NetRow) -> &str { r.room.as_deref().unwrap_or("Not in a room") }
/// Room by room as the project tree has them; what stands in no room comes last.
fn in_tree_order(v: &mut [NetRow]) {
    let mut first: std::collections::HashMap<String, i64> = Default::default();
    for r in v.iter() { let at = r.place.unwrap_or(i64::MAX); let e = first.entry(room_of(r).to_string()).or_insert(at); *e = (*e).min(at) }
    v.sort_by_cached_key(|r| (r.room.is_none(), first[room_of(r)], room_of(r).to_string(), r.place.unwrap_or(i64::MAX), r.binding_id));
}
/// The fold of a room in the list.
fn room_key(r: &NetRow) -> i64 { kit::tree::key(&("room", room_of(r))) }
/// What stands over the field for an address. `wrong`: why what was typed before cannot be one; it stands in the field again.
fn address_text(r: &NetRow, wrong: Option<&str>) -> String {
    let what = match r.network.as_str() { "zigbee" => "Zigbee address (16 characters)", "zwave" => "Z-Wave address: three parts with a colon between them, the last one is the node", _ => "IP address or host name" };
    wrong.map_or(what.to_string(), |w| if r.network == "zwave" { format!("{w} Change it and try again.") } else { format!("{w} Change it and try again.\n{what}") })
}
impl Page {
    /// Asks for an address: what was found and could be this device first, so that nothing has to be typed.
    pub(super) fn address_window(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(row) = self.net.asking.as_ref().map(|a| a.row.clone()) else { return };
        let could = if row.network == "ip" { self.net.could_be(&row) } else { vec![] };
        // Every device of the house is no help: only those with something that speaks for them.
        let good: Vec<&Found> = could.iter().filter(|f| self.net.rank(f, &row) < 3).take(5).collect();
        let (scanning, scanned) = (self.net.knows.scanning(), self.net.knows.scanned());
        let Some(a) = &mut self.net.asking else { return };
        let text = address_text(&row, a.wrong.as_deref());
        let (mut yes, mut no, mut pick, mut scan) = (false, false, None, false);
        let ready = !a.text.trim().is_empty();
        let open = dialog::show(ui.ctx(), &format!("Address of {}", row.device_name), 480.0, |ui| {
            if !good.is_empty() {
                controls::heading(ui, "Found on the network");
                for f in &good { ui.horizontal(|ui| {
                    if controls::button_with(ui, if f.fits(&row) { Icon::Check } else { item_icon("device", Some(&f.driver)) }, &format!("{}  {}", f.address, f.name()), controls::Tone::Normal, true, "").clicked() { pick = Some((*f).clone()) }
                    controls::hint(ui, &[format!("{} {}", f.manufacturer, f.model).trim().to_string(), f.used_by.as_ref().map(|u| format!("used by {}", u.device_name)).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                }); }
                if could.len() > good.len() { controls::hint(ui, &format!("{} more under Available Devices.", could.len() - good.len())); }
                ui.add_space(6.0);
            } else if row.network == "ip" {
                ui.horizontal_wrapped(|ui| {
                    controls::hint(ui, if scanning { "The scan is running. What it finds stands here." } else if scanned { "Nothing on the network looks like this device." } else { "This computer has not looked for it yet." });
                    if !scanning && controls::button(ui, Icon::Search, "Scan the network").clicked() { scan = true }
                });
            }
            ui.label(&text);
            ui.add_space(4.0);
            let r = controls::field(ui, &mut a.text, "", 0.0);
            r.ctx.accesskit_node_builder(r.id, |b| b.set_label(text.clone()));
            if a.fresh {
                r.request_focus();
                let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(a.text.chars().count()))));
                st.store(ui.ctx(), r.id);
            }
        }, |ui| {
            yes = controls::button_with(ui, Icon::None, "Set address", controls::Tone::Primary, ready, "Type something first").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        yes |= ready && !a.fresh && !no && open && ui.input(|i| i.key_pressed(Key::Enter));
        a.fresh = false;
        if scan { self.tool(Do::Scan, cx) }
        if let Some(f) = pick { self.net.asking = None; return self.assign(&row, &f, cx) }
        if yes { if let Some(a) = self.net.asking.take() { self.set_address(&a.row, a.text.trim(), cx) } } else if no || !open { self.net.asking = None }
    }
}

/// The address a person can use: the IP address if anything knows it, else the unique id.
fn shown(r: &NetRow, found: Option<&FoundReply>) -> String {
    if !r.ip.is_empty() { return r.ip.clone() }
    found.and_then(|f| f.devices.iter().find(|d| !r.uuid.is_empty() && d.uuid.eq_ignore_ascii_case(&r.uuid) && !d.address.is_empty())).map(|d| d.address.clone()).unwrap_or_else(|| r.address.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_signal_is_told_in_words() {
        let r = |id: i64| NetRow { device_id: id, identified: true, ..Default::default() };
        let v = json!({ "nodes": [{ "device_id": 1, "rssi": -84.0, "lqi": 90 }, { "device_id": 2, "rssi": -60.0 }, { "device_id": "3", "lqi": 40 }, { "device_id": 4 }] });
        assert_eq!([1, 2, 3, 4, 5].map(|i| heard(&v, &r(i))), ["-84 dBm, weak", "-60 dBm", "quality 40, poor", "not told", "not heard"]);
    }
    #[test]
    fn names_can_be_read_in_a_narrow_pane() {
        for all in [IP, IP_LIST, RADIO, RADIO_LIST] {
            for width in [420.0, 628.0, 800.0, 1000.0, 1300.0] {
                let (show, gone) = columns_for(all, width);
                assert!(show.iter().any(|c| c.key == "device") && show.iter().any(|c| c.key == "state"));
                assert!(show.iter().map(|c| c.width).sum::<f32>() <= width.max(460.0), "{width}: {:?}", show.iter().map(|c| c.key).collect::<Vec<_>>());
                assert_eq!(show.len() + gone.len(), all.len(), "what is not shown is told");
            }
        }
        assert!(columns_for(IP_LIST, 1300.0).1.is_empty(), "a wide window has all of Composer's columns");
    }
}
