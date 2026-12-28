//! The panes for control, audio, video and room connections.
use super::*;
use data::{drop_options, nothing_fits, other_cables, own_jack};
use egui::{CornerRadius, Sense, Stroke, StrokeKind};
use kit::table::Column;
use kit::{Place, Size, colors, drag, menu, pane, sizes, split};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};

pub(super) const POINTS: &[Column] = &[Column::new("name", "Name", 170.0).grow(), Column::new("kind", "Type", 76.0), Column::new("class", "Connection", 150.0), Column::new("side", "Input/Output", 104.0), Column::new("to", "Connected To", 230.0).grow()];
const ALL: &[Column] = &[Column::new("device", "Device", 170.0).grow(), Column::new("name", "Name", 170.0).grow(), Column::new("room", "Room", 120.0), Column::new("kind", "Type", 80.0), Column::new("class", "Connection", 150.0), Column::new("side", "Input/Output", 104.0), Column::new("to", "Connected To", 220.0).grow()];
const FITS: &[Column] = &[Column::new("device", "Device", 160.0), Column::new("name", "Name", 220.0).grow(), Column::new("room", "Location", 120.0), Column::new("class", "Connection Type", 130.0), Column::new("state", "Connections", 240.0).grow()];
/// The channels of the modules of a lighting panel, and the lights for them, with Composer's columns.
const MODULES: &[Column] = &[FITS[0], Column::new("name", "Name", 130.0).grow(), FITS[2], Column::new("watts", "Watts", 64.0).right(), Column::new("arc", "Arc Fault", 74.0), Column::new("state", "Connections", 160.0).grow(), Column::new("left", "Available Watts", 116.0).right(), Column::new("dim", "Available Dimming", 130.0).right()];
const LOADS: &[Column] = &[FITS[0], Column::new("name", "Name", 130.0).grow(), FITS[2], Column::new("watts", "Watts", 64.0).right(), Column::new("arc", "Arc Fault", 74.0), Column::new("state", "Connections", 160.0).grow()];
/// The columns for what is below: a panel has its own.
fn fits_cols(rows: &[Line]) -> &'static [Column] { if rows.iter().any(|l| l.end.one) { MODULES } else if rows.iter().any(|l| l.load.is_some()) { LOADS } else { FITS } }
/// What the box below looks at to choose a row: never what a row is connected to.
const NAMES: &[Column] = &[FITS[0], FITS[1], FITS[2]];
/// The columns of the rooms that are always there. The others show when a room uses them, or all of them on request.
const ALWAYS: usize = 5;

fn cell(l: &Line, key: &str) -> String {
    let load = |f: fn(&data::Load) -> Option<String>| l.load.as_ref().and_then(f).unwrap_or_default();
    match key {
        "watts" => return load(|l| Some(l.watts.to_string())),
        "arc" => return load(|l| Some(if l.arc_fault { "Yes" } else { "No" }.into())),
        "left" => return load(|l| l.available.map(|w| w.to_string())),
        "dim" => return load(|l| l.available_dimming.map(|w| w.to_string())),
        "device" => &l.device, "name" => &l.name, "room" => &l.room, "kind" => &l.kind, "class" => &l.class, "side" => l.side(), "state" => return l.state(), _ => &l.to }.to_string()
}
fn matches(l: &Line, cols: &[Column], words: &str) -> bool {
    let t = cols.iter().map(|c| cell(l, c.key).to_lowercase()).collect::<Vec<_>>().join(" ");
    words.to_lowercase().split_whitespace().all(|w| t.contains(w))
}
/// What a search looks through: also the columns that gave way in a narrow window.
fn searched(cols: &[Column]) -> &[Column] { if cols.iter().any(|c| c.key == "device") && cols.iter().any(|c| c.key == "to") { ALL } else { cols } }
/// Would this row stay in the list of everything with these words in its search?
pub(super) fn has_words(l: &Line, words: &str) -> bool { matches(l, ALL, words) }
/// The rows of a list in the order they have on screen: filtered by its search and sorted by its column.
pub(super) fn on_screen<'a>(t: &Table, cols: &[Column], rows: &'a [Line], keep: impl Fn(&Line) -> bool) -> Vec<&'a Line> {
    let mut v: Vec<&Line> = rows.iter().filter(|l| keep(l) && matches(l, searched(cols), &t.filter)).collect();
    if let Some((c, up)) = t.sort && let Some(c) = cols.get(c) {
        v.sort_by(|a, b| { let (x, y) = (cell(a, c.key), cell(b, c.key)); x.is_empty().cmp(&y.is_empty()).then_with(|| if up { kit::table::natural(&x, &y) } else { kit::table::natural(&y, &x) }) });
    }
    v
}
/// "HDMI Input Devices", as Composer calls it; the classes themselves when there are several.
fn wanted_title(e: &End) -> (String, String) {
    let side = if e.output { "Input" } else { "Output" };
    match e.offers.as_slice() { [one] => (format!("{one} {side} Devices"), String::new()), many => (format!("{side} Devices"), many.join(", ")) }
}
/// The title of a pane in two parts. When the space is short the first is cut, never the "for ...".
fn title_for(ui: &mut Ui, first: &str, tip: &str, second: &str, tools: impl FnOnce(&mut Ui)) {
    controls::pane_title(ui, "", |ui| {
        tools(ui);
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let c = colors();
            let quiet = egui::RichText::new(second).color(c.muted);
            let w = if second.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(second.to_string(), kit::theme::body(), c.muted).size().x + 8.0 };
            let left = (ui.available_width() - w).max(60.0);
            let bold = egui::RichText::new(first).font(egui::FontId::new(sizes().font + 0.5, kit::theme::semibold())).color(c.strong);
            let r = ui.scope(|ui| { ui.set_max_width(left); ui.add(egui::Label::new(bold).truncate()) }).inner;
            if !tip.is_empty() { r.on_hover_text(tip); }
            if !second.is_empty() { ui.add_space(4.0); ui.add(egui::Label::new(quiet).truncate()); }
        });
    });
}
/// Where the messages of the program are now, if there are any.
fn messages(ctx: &egui::Context) -> Option<egui::Rect> {
    let id = egui::Id::unique("toasts");
    ctx.memory(|m| m.area_rect(id).filter(|r| r.height() > 4.0 && m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Foreground, id))))
}
/// What the box below says while it is empty.
const HINT: &str = "Type a device or room, Enter connects the first free one";
/// The field has other words now that nobody typed: Ctrl+Z in it must not bring back the ones before.
fn forget_typing(ui: &Ui, id: egui::Id) { if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), id) { st.clear_undoer(); st.store(ui.ctx(), id) } }
/// A name on a button: not longer than this.
pub(super) fn cut_to(s: &str, n: usize) -> String { if s.chars().count() <= n { s.to_string() } else { format!("{}...", s.chars().take(n).collect::<String>().trim_end()) } }
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Keypad { can_add_buttons: bool, buttons: Vec<Pushed> }
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Pushed { of: String }

/// Column titles live as long as the program; the rooms bring their own few, each kept once.
fn title(s: &str) -> &'static str {
    thread_local! { static ALL: RefCell<HashSet<&'static str>> = RefCell::default(); }
    ALL.with_borrow_mut(|a| match a.get(s) { Some(t) => t, None => { let t: &'static str = Box::leak(s.to_string().into_boxed_str()); a.insert(t); t } })
}

/// The rooms and their own points, column by column.
pub struct Rooms { rows: Vec<(i64, String, Vec<Option<Line>>)>, cols: Vec<Column>, used: Vec<bool> }
impl Rooms {
    pub fn line(&self, k: i64) -> Option<&Line> { self.rows.iter().flat_map(|r| r.2.iter().flatten()).find(|l| l.key() == k) }
    /// The volume that belongs to the sound of this point, in the same room: "Audio End-Point 1" has "Audio Volume 1".
    fn volume_of(&self, k: i64) -> Option<&Line> {
        let row = self.rows.iter().find(|r| r.2.iter().flatten().any(|l| l.key() == k))?;
        let name = &row.2.iter().flatten().find(|l| l.key() == k)?.name;
        let want = match name.strip_prefix("Audio End-Point ") { Some(n) => format!("Audio Volume {n}"), None => format!("Video Volume {}", name.strip_prefix("Video's Audio End-Point ")?) };
        row.2.iter().flatten().find(|l| l.name == want)
    }
    /// Where the sound comes out while watching, in the room of this picture.
    fn sound_of(&self, k: i64) -> Option<&Line> { self.rows.iter().find(|r| r.2.iter().flatten().any(|l| l.key() == k))?.2.iter().flatten().find(|l| l.name == "Video's Audio End-Point 1") }
    fn new(r: &RoomsReply) -> Rooms {
        let rows: Vec<_> = r.rooms.iter().map(|room| (room.id, room.name.clone(), r.columns.iter().map(|c| room.points.iter().find(|p| p.name == *c).map(Line::new)).collect::<Vec<_>>())).collect();
        let used = (0..r.columns.len()).map(|i| rows.iter().any(|r: &(i64, String, Vec<Option<Line>>)| r.2[i].as_ref().is_some_and(Line::bound))).collect();
        Rooms { rows, cols: r.columns.iter().map(|c| Column::new("point", title(c), 178.0).grow()).collect(), used }
    }
}
/// What a column of the rooms is for.
fn about_column(name: &str) -> &'static str {
    match name {
        "Video End-Point" => "Where the picture of this room comes out.",
        "Audio End-Point 1" => "Where the sound comes out while listening.",
        "Video's Audio End-Point 1" => "Where the sound comes out while watching.",
        "Video Volume 1" => "What the volume keys change while watching.",
        "Audio Volume 1" => "What the volume keys change while listening.",
        _ => "",
    }
}

impl Page {
    pub(super) fn devices(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.letters(ui);
        let [left, right] = split::columns(ui, "connections", [Size::Fixed(310.0, 200.0), Size::Rest(420.0)]);
        pane(ui, left, |ui| self.tree(ui, cx));
        ui.scope_builder(egui::UiBuilder::new().max_rect(right).id_salt("right"), |ui| {
            let [top, below] = split::rows(ui, "connections.points", [Size::Rest(160.0), Size::Fixed(330.0, 150.0)]);
            self.above(ui, top, |page, ui| page.points(ui, cx));
            pane(ui, below, |ui| self.partners(ui, cx));
        });
    }

    /// The upper list. The messages stand at its lower end: as long as there are some it ends above them, so that they
    /// cover no row, neither here nor in the list below.
    fn above(&mut self, ui: &mut Ui, rect: egui::Rect, add: impl FnOnce(&mut Page, &mut Ui)) {
        let messages = messages(ui.ctx()).filter(|m| m.intersects(rect));
        // A few rows stay, however many messages there are.
        let want = messages.map_or(0.0, |m| (rect.bottom() - m.top() + 8.0).clamp(0.0, (rect.height() - 150.0).max(0.0)));
        // A new message is measured in its first frame and then has another size: what is the same twice counts, or the list
        // would jump.
        let strip = if want == self.wanted_strip { want } else { ui.ctx().request_repaint(); self.strip.min(want) };
        self.wanted_strip = want;
        // The row this is about stays in sight.
        if strip > self.strip + 1.0 { self.reveal = true }
        self.strip = strip;
        // When the last message is gone nobody else draws again.
        if strip > 0.0 { ui.ctx().request_repaint_after(std::time::Duration::from_millis(250)) }
        pane(ui, rect, |ui| {
            let mut list = ui.new_child(egui::UiBuilder::new().id_salt("above").max_rect(rect.with_max_y(rect.bottom() - strip)));
            list.shrink_clip_rect(rect.with_max_y(rect.bottom() - strip));
            add(self, &mut list)
        });
    }

    fn tree(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let answer = cx.ops.read::<TreeReply>("connections", "tree", json!({}));
        let totals = answer.value.as_ref().map(|r| r.totals).unwrap_or_default();
        controls::pane_title(ui, "Connections", |ui| if totals.points > 0 { controls::hint(ui, &format!("{} of {} connected", totals.bound, totals.points)); });
        let Some(reply) = answer.show(ui, cx.ops, "Reading the project...") else { return };
        let first = self.project.is_none();
        let p = keep(&mut self.project, &reply, TreeReply::project);
        if first {
            self.tree.open = p.open.iter().copied().collect();
            if self.goto.is_none() { self.goto = cx.shared.items.first().copied().filter(|i| p.alias.contains_key(i)).or(p.first_room).map(|i| (i, None)) }
        }
        if let Some((id, point)) = self.goto.take() { self.open(id, point, cx) }
        self.search_tree(ui, cx);

        let held = drag::held(ui.ctx());
        let all = if held.as_ref().is_some_and(|h| matches!(h.kind, "connection" | "item")) { self.everything(cx) } else { None };
        let from = self.carried.clone();
        let over = Cell::new(None);
        let area = ui.available_rect_before_wrap();
        let out = self.tree.view(&p.rows).single().drag("item").accept(|h, to| {
            if h.kind == "item" { return Err("Drop a device on a connection at the right".into()) }
            let Some(from) = from.as_ref().filter(|_| h.kind == "connection") else { return Err("This is not a connection".into()) };
            // A device is one target, whatever part of its row the pointer is on.
            let Place::Into(id) = to else { return Err("Drop it on a room or device".into()) };
            over.set(Some(id));
            drop_options(all.as_deref().ok_or("Reading the connections...")?, id, from).map(|_| ())
        }).show(ui);
        // Resting on a device shows its connections, with the drag still going. Only with the pointer on the tree: it is
        // asked about the row at the pointer's height wherever the pointer is, also over the lists at the right.
        if let Some(id) = over.get().filter(|_| ui.rect_contains_pointer(area)) {
            let now = ui.input(|i| i.time);
            match self.rest {
                Some((was, since)) if was == id => { if now - since > 0.8 && self.device != Some(id) { let keep = self.point; self.open(id, None, cx); self.point = keep } }
                _ => self.rest = Some((id, now)),
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else { self.rest = None }
        if out.changed && held.is_none() && drag::held(ui.ctx()).is_none() && let Some(id) = self.tree.one() { self.open(id, None, cx) }
        // A device that was picked up and let go again left its mark in the tree, though the lists at the right are
        // still about the other one: a click on it would then do nothing.
        else if held.is_none() && drag::held(ui.ctx()).is_none() && !ui.input(|i| i.pointer.any_down()) && let (Some(d), Some(marked)) = (self.device, self.tree.one()) && marked != d { self.tree.selected = [d].into(); self.tree.cursor = Some(d) }
        let (mut open, mut on_map, mut net) = (None, None, None);
        let network = cx.ops.read::<data::NetReply>("connections", "network", json!({})).value;
        let look = look_only(cx);
        out.menu(|ui, id| {
            // Which of them the controller can reach over a network: only those have an address to set.
            let mine = |r: &&data::NetRow| r.node_id == id || r.device_id == id;
            let row = network.as_ref().and_then(|n| n.rows.iter().find(mine));
            let why = if network.is_none() { "Reading the addresses..." } else if row.is_none() { "The controller lists no network address for this device" } else { "" };
            if menu::item(ui, Icon::Compare, "Show on the map", "").clicked() { on_map = Some(id) }
            if menu::item_with(ui, Icon::Network, "Show in Network", "", None, why).clicked() { net = Some((id, net::Then::Show)) }
            if menu::item_with(ui, Icon::Target, "Identify...", "", None, off(look, why)).clicked() { net = Some((id, net::Then::Identify)) }
            if menu::item_with(ui, Icon::Edit, "Set address...", "", None, off(look, why)).clicked() { net = Some((id, net::Then::Address)) }
            menu::separator(ui);
            let (icon, name) = if self.is_agent(id) { (Icon::AreaAgents, "Show in Agents") } else { (Icon::AreaSystem, "Show in System Design") };
            if menu::item(ui, icon, name, "").clicked() { open = Some(("system", id)) }
            if menu::item(ui, Icon::AreaProgramming, "Open in Programming", "").clicked() { open = Some(("script", id)) }
        });
        if let Some((area, id)) = open { self.show_in(area, id, cx) }
        if on_map.is_some() { self.turn_to(View::Map); self.map.goto = on_map }
        if let Some((id, then)) = net { self.turn_to(View::Network); self.net.show(id, then) }
        if let Some(d) = out.dropped && let (Place::Into(id), Some(from), Some(all)) = (d.to, from, all) && let Ok(v) = drop_options(&all, id, &from) { self.offer_device(&from, v, cx) }
    }

    /// Composer's search over the tree: Enter, Down or F3 open the next one that is found, Shift with them the one before, and
    /// the button at its end has what was looked for earlier. The cursor stays in the box.
    fn search_tree(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut step = None;
        // A text field keeps the keys without Ctrl to itself: ask for them before it is drawn.
        if self.tree_field.is_some_and(|f| ui.memory(|m| m.has_focus(f))) && !self.tree.filter.trim().is_empty() {
            for (keys, key, back) in [(Modifiers::SHIFT, Key::F3, true), (Modifiers::NONE, Key::F3, false), (Modifiers::NONE, Key::ArrowDown, false), (Modifiers::NONE, Key::ArrowUp, true)] { if ui.input_mut(|i| i.consume_key(keys, key)) { step = Some(back) } }
        }
        let found = self.found_in_tree();
        let mut field = None;
        controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !found.is_empty() {
                if controls::icon_button(ui, Icon::Down, "Find Next (F3)").clicked() { step = Some(false) }
                if controls::icon_button(ui, Icon::Up, "Find Previous (Shift+F3)").clicked() { step = Some(true) }
                let at = self.device.and_then(|d| found.iter().position(|f| *f == d));
                controls::hint(ui, &at.map_or(found.len().to_string(), |at| format!("{} of {}", at + 1, found.len())));
            } else if self.tree.filter.trim().is_empty() && !self.searches.is_empty() {
                let r = controls::icon_button(ui, Icon::History, "What you looked for before");
                egui::Popup::menu(&r).show(|ui| { ui.set_min_width(180.0); for s in self.searches.clone() { if menu::item(ui, Icon::Search, &s, "").clicked() { self.tree.filter = s; self.to_find = true } } });
            }
            // An id of its own: what stands beside it comes and goes while somebody types, and the cursor must stay.
            field = Some(ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::unique("connections.find")), |ui| controls::search(ui, &mut self.tree.filter, "Find a room or device", 0.0)).inner);
        }); });
        let Some(field) = field else { return };
        self.tree_field = Some(field.id);
        if std::mem::take(&mut self.to_find) { field.request_focus() }
        if field.lost_focus() && let Some(back) = ui.input(|i| i.key_pressed(Key::Enter).then_some(i.modifiers.shift)) { step = Some(back); field.request_focus() }
        if let Some(back) = step { self.find_next(back, cx) }
    }

    fn links_switch(&mut self, ui: &mut Ui) {
        let tip = if self.links { "Hide the links between drivers and their parts" } else { "Show the links between drivers and their parts" };
        if controls::icon_toggle(ui, Icon::Proxy, tip, self.links).clicked() { self.links = !self.links }
    }

    fn points(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.on_place() { return self.below(ui, cx) }
        let name = self.device.and_then(|d| self.project.as_ref()?.1.node(d).map(|n| n.label.clone()));
        let busy = self.jobs.any();
        let hidden = self.points_rows.as_ref().map_or(0, |r| r.1.iter().filter(|l| l.internal).count());
        controls::pane_title(ui, name.as_deref().unwrap_or("Connections"), |ui| {
            if hidden > 0 { self.links_switch(ui) }
            if busy { states::busy(ui) }
        });
        let Some(id) = self.device else { return states::empty(ui, Icon::AreaConnections, "Nothing selected", "Select a room or a device to see its connections.") };
        let Some(reply) = cx.ops.read::<BindingsReply>("connections", "bindings", json!({ "id": id })).show(ui, cx.ops, "Reading its connections...") else { return };
        let rows = keep(&mut self.points_rows, &reply, |r| lines(&r.points));
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Show", &mut self.points_state, STATES, 150.0);
            controls::search(ui, &mut self.points.filter, "Find a connection", 0.0);
        });
        let bare = self.no_buttons(id, cx);
        let show: Vec<usize> = (0..rows.len()).filter(|&i| (self.links || !rows[i].internal) && self.points_state.takes(&rows[i])).collect();
        if !show.iter().any(|&i| matches(&rows[i], POINTS, &self.points.filter)) && drag::held(ui.ctx()).is_none() { return self.why_empty(ui, cx, id, &rows, bare) }
        if bare { let mut go = false; controls::toolbar(ui, |ui| { Icon::Info.show(ui); controls::hint(ui, NO_BUTTONS); go = controls::link(ui, ADD_BUTTONS).clicked() }); if go { self.open_buttons(id, cx) } }
        let mut t = std::mem::take(&mut self.points);
        self.list_of_points(ui, cx, &mut t, POINTS, &rows, &show, "No connection like that here");
        // Going somewhere else has set its own selection: keep that, and the rest of the view.
        if self.reveal || self.device != Some(id) {
            t.selected = std::mem::take(&mut self.points.selected);
            t.cursor = self.points.cursor;
            if self.reveal { t.filter.clear() }
        }
        self.points = t;
    }
    /// A keypad that can have buttons and has none: its button connections come with them.
    fn no_buttons(&self, id: i64, cx: &Cx) -> bool {
        if !self.project.as_ref().and_then(|p| p.1.drivers.get(&id)).is_some_and(|d| d.to_lowercase().contains("keypad")) { return false }
        cx.ops.read::<Keypad>("system", "item", json!({ "id": id })).value.is_some_and(|k| k.can_add_buttons && !k.buttons.iter().any(|b| b.of == "keypad"))
    }
    /// The upper list has nothing to show: why, and the way out.
    fn why_empty(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64, rows: &[Line], bare: bool) {
        #[derive(Clone, Copy)]
        enum Way { Clear, Part(i64), Network, Replace, Buttons, Links }
        let has = rows.iter().filter(|l| self.links || !l.internal).count();
        let internal = rows.iter().any(|l| l.internal) && !self.links;
        let name = self.project.as_ref().and_then(|p| p.1.node(id)).map(|n| n.label.clone()).unwrap_or_default();
        let is_room = self.project.as_ref().and_then(|p| p.1.node(id)).is_some_and(|n| n.icon == Icon::Room);
        let parts = self.project.as_ref().and_then(|p| p.1.parts.get(&id)).cloned().unwrap_or_default();
        let network = cx.ops.read::<data::NetReply>("connections", "network", json!({})).value.is_some_and(|n| n.rows.iter().any(|r| r.node_id == id || r.device_id == id));
        let mut ways: Vec<(Icon, String, Way)> = Vec::new();
        let (title, text) = if has > 0 {
            ways.push((Icon::Close, "Clear Filters".into(), Way::Clear));
            (if has == 1 { "This device has 1 connection. The filter hides it.".to_string() } else { format!("This device has {has} connections. The filter hides them.") }, String::new())
        } else if bare {
            ways.push((Icon::Keypad, ADD_BUTTONS.into(), Way::Buttons));
            (NO_BUTTONS.to_string(), String::new())
        } else if !parts.is_empty() {
            for (i, n) in &parts { ways.push((Icon::Jump, n.clone(), Way::Part(*i))) }
            (format!("The connections of {name} are on its parts."), String::new())
        } else if network {
            ways.push((Icon::Network, "Show in Network".into(), Way::Network));
            ("It is reached over the network. Its address is under Network.".to_string(), String::new())
        } else if is_room {
            ("This room has no connections.".to_string(), String::new())
        } else {
            ways.push((Icon::Compare, "Replace with another device...".into(), Way::Replace));
            ("This device has no connections.".to_string(), "Its driver brings no inputs or outputs. Another driver for the same model may have them.".to_string())
        };
        if internal && has == 0 { ways.push((Icon::Proxy, "Show the links between drivers and their parts".into(), Way::Links)) }
        let shown: Vec<(Icon, &str)> = ways.iter().map(|w| (w.0, w.1.as_str())).collect();
        match states::offer(ui, Icon::AreaConnections, &title, &text, &shown).map(|i| ways[i].2) {
            Some(Way::Clear) => { self.points.filter.clear(); self.points_state = State::Any }
            Some(Way::Part(i)) => self.open(i, None, cx),
            Some(Way::Network) => { self.turn_to(View::Network); self.net.show(id, net::Then::Show) }
            Some(Way::Replace) => self.replace_device(id, cx),
            Some(Way::Buttons) => self.open_buttons(id, cx),
            Some(Way::Links) => self.links = true,
            None => {}
        }
    }
    /// The project, a building or a floor: every connection of what stands in it.
    fn below(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(id) = self.device else { return };
        let name = self.project.as_ref().and_then(|p| p.1.node(id)).map(|n| n.label.clone()).unwrap_or_default();
        let answer = cx.ops.read::<AllReply>("connections", "all", json!({}));
        let busy = self.jobs.any();
        title_for(ui, &name, "", "and everything in it", |ui| { self.links_switch(ui); if busy { states::busy(ui) } });
        let Some(reply) = answer.show(ui, cx.ops, "Reading every connection...") else { return };
        let rows = keep(&mut self.all_rows, &reply, |r| all_lines(&r.points));
        self.under_of(id);
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Show", &mut self.points_state, STATES, 150.0);
            controls::search(ui, &mut self.under.filter, "Find a connection", 0.0);
        });
        let inside = self.under_ids.as_ref().map(|u| &u.1);
        let show: Vec<usize> = (0..rows.len()).filter(|&i| { let l = &rows[i]; (self.links || !l.internal) && self.points_state.takes(l) && inside.is_some_and(|u| u.contains(&l.end.node)) }).collect();
        let mut t = std::mem::take(&mut self.under);
        self.list_of_points(ui, cx, &mut t, ALL, &rows, &show, "Nothing in here has a connection like that");
        self.under = t;
    }

    /// The list of connection points, for one device and for the whole project.
    #[allow(clippy::too_many_arguments)]
    fn list_of_points(&mut self, ui: &mut Ui, cx: &mut Cx, t: &mut Table, cols: &'static [Column], rows: &[Line], show: &[usize], empty: &str) {
        let (cols, gone) = super::net::list_columns(cols, ui.available_width());
        let cols = &cols[..];
        if std::mem::take(&mut self.reveal) && let Some(k) = self.point {
            let there: HashSet<i64> = show.iter().map(|&i| rows[i].key()).collect();
            if let Some(at) = on_screen(t, cols, rows, |l| there.contains(&l.key())).iter().position(|l| l.key() == k) { t.rows.reveal(at) }
        }
        let held = drag::held(ui.ctx());
        let all = if held.as_ref().is_some_and(|h| h.kind == "item") { self.everything(cx) } else { None };
        let from = self.carried.clone();
        let by_device = cols[0].key == "device";
        let c = colors();
        let find = |k: i64| rows.iter().find(|l| l.key() == k);
        // The row whose connection is being taken away says so until the controller has answered.
        let going = self.doing.clone().filter(|d| d.cut);
        let doing = |l: &Line| going.as_ref().filter(|d| d.a.key() == l.key() || d.b.key() == l.key()).map(Link::now);
        let out = t.view(cols, show.len(), |r| rows[show[r]].key())
            .text(|r, i| { let l = &rows[show[r]]; if cols[i].key == "to" && let Some(d) = doing(l) { d.into() } else { cell(l, cols[i].key).into() } })
            .icon(|r| { let l = &rows[show[r]]; (if by_device { l.device_icon } else { l.icon }, (!l.bound()).then_some(c.faint)) })
            .tone(|r| { let l = &rows[show[r]]; if let Some(h) = &held { Self::may(h, from.as_ref(), all.as_deref().map(|v| v.as_slice()), &l.end).is_err().then_some(c.faint) } else if l.bound() { None } else { Some(c.muted) } })
            .find(|r| searched(cols).iter().map(|c| cell(&rows[show[r]], c.key)).collect::<Vec<_>>().join(" ").into())
            .tip(|r| gone.iter().map(|c| (c.title, cell(&rows[show[r]], c.key))).filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n"))
            .drag("connection")
            .accept(|h, k| Self::may(h, from.as_ref(), all.as_deref().map(|v| v.as_slice()), &k.and_then(find).ok_or("Drop it on a connection")?.end))
            .empty(empty).show(ui);
        if out.changed { self.select(t.one()) }
        if out.activated.is_some() { self.to_search = true }
        let (mut wish, look) = (None, look_only(cx));
        out.menu(|ui, k| if let Some(l) = find(k) { wish = Self::point_menu(ui, l, t.selected.len(), look) });
        if let Some((h, Some(k))) = out.dropped() && let Some(l) = find(k) { let h = h.clone(); self.drop_on(&h, &l.end.clone(), all.as_deref().map(|v| v.as_slice()), cx) }
        if let Some(w) = wish { let chosen: Vec<Line> = t.selected.iter().filter_map(|k| find(*k).cloned()).collect(); self.grant_wish(ui, w, &chosen, cx) }
    }
    fn grant_wish(&mut self, ui: &Ui, w: Wish, chosen: &[Line], cx: &mut Cx) {
        match w {
            Wish::Partner => self.to_search = true,
            Wish::Cut(l) => self.cut(&[l], cx),
            Wish::CutAll => self.cut(chosen, cx),
            Wish::Go(node, k) => self.open(node, Some(k), cx),
            Wish::Copy(s) => { ui.ctx().copy_text(s); cx.ok("Copied") }
        }
    }
    fn point_menu(ui: &mut Ui, l: &Line, selected: usize, look: bool) -> Option<Wish> {
        let mut w = None;
        if menu::item(ui, Icon::Bind, "Find a device to connect", "Enter").clicked() { w = Some(Wish::Partner) }
        if selected > 1 { if risky(ui, look, Icon::Unbind, &format!("Disconnect the {selected} selected..."), "Del").clicked() { w = Some(Wish::CutAll) } }
        else if !l.bound() { menu::item_with(ui, Icon::Unbind, "Disconnect", "Del", None, "Not Connected"); }
        else if let [_] = l.end.bound.as_slice() { if risky(ui, look, Icon::Unbind, "Disconnect", "Del").clicked() { w = Some(Wish::Cut(l.clone())) } }
        else {
            for o in &l.end.bound { if risky(ui, look, Icon::Unbind, &format!("Disconnect {}", o.label), "").clicked() { let mut one = l.clone(); one.end.bound = vec![o.clone()]; w = Some(Wish::Cut(one)) } }
            if risky(ui, look, Icon::Unbind, &format!("Disconnect all {}...", l.end.bound.len()), "Del").clicked() { w = Some(Wish::Cut(l.clone())) }
        }
        menu::separator(ui);
        for o in &l.end.bound { if menu::item(ui, Icon::Jump, &format!("Go to {}", o.label), "").clicked() { w = Some(Wish::Go(o.node_id, key(o.device_id, o.binding_id))) } }
        if menu::item(ui, Icon::Jump, &format!("Show {}", l.device), "").clicked() { w = Some(Wish::Go(l.end.node, l.key())) }
        if menu::item(ui, Icon::Copy, "Copy this row", "").clicked() { w = Some(Wish::Copy([&l.device, &l.name, &l.kind, &l.class, l.side(), &l.to].join("\t"))) }
        w
    }

    /// What the selected point can be connected to.
    pub(super) fn partners(&mut self, ui: &mut Ui, cx: &mut Cx) {
        // The messages stand above this list: whoever wires several in a row needs its rows, and their state is at the right.
        // The list above makes room for them, see `above`.
        kit::toast::keep_clear(ui.ctx(), ui.available_rect_before_wrap());
        let Some(k) = self.point else {
            title_for(ui, "Input and Output Devices", "", "", |_| {});
            let (title, text) = match self.view {
                View::Rooms => ("Click a cell", "Then type or double-click what it goes to."),
                View::All => ("Click a row", "Then type or double-click what it goes to."),
                _ => ("Select a connection above to see what can be connected to it.", "Then type a name, double-click a row, or drag one onto the other. A connection can also be dropped on a device in the tree, and a device on a connection."),
            };
            return states::empty(ui, Icon::Bind, title, text);
        };
        let (device, binding) = unkey(k);
        let answer = cx.ops.read::<FitsReply>("connections", "candidates", json!({ "id": device, "binding": binding }));
        let (linking, reading) = (self.linking(), answer.busy);
        // "Connecting..." stands until the lists are read again, not only until the answer.
        if !linking && !reading { self.doing = None }
        let rows = answer.value.as_ref().map(|v| keep(&mut self.fits_rows, v, partners));
        let point = self.point_line();
        if let Some(rows) = &rows { self.mark(rows) }
        // The light has its watts now and what fits was asked again: here is the connection they were typed for.
        if !reading && !self.jobs.any() && let Some((a, b)) = self.then_join.take() && let Some(l) = rows.as_ref().filter(|_| a.key() == k).and_then(|r| r.iter().find(|l| l.key() == b.key())) && l.refused.is_empty() { let to = l.end.clone(); self.offer(&a, &to, cx) }
        let fit = self.fit_line().filter(|_| rows.is_some());

        let mut go = false;
        let (first, tip) = point.as_ref().map_or(("Input and Output Devices".to_string(), String::new()), |p| wanted_title(&p.end));
        title_for(ui, &first, &tip, &point.as_ref().map_or(String::new(), |p| format!("for {}", p.end.label)), |ui| {
            let label = match (&self.doing, &fit) { (Some(d), _) if !d.cut => "Connecting...".to_string(), (_, Some(f)) if !f.here => {
                // What it has now goes away when an input gets another one; dots where a question comes first.
                let (gone, asks) = point.as_ref().map_or((false, false), |p| ((!p.end.output || p.end.one) && p.bound(), f.used() || !p.end.replaces(&f.end).is_empty() || !p.end.doubles(&f.end).is_empty() || !p.end.in_use_by.is_empty()));
                format!("{}{}", cut_to(&format!("{} {}, {}", if gone { "Replace with" } else { "Connect to" }, f.device, f.name), 46), if asks { "..." } else { "" })
            } _ => "Connect".to_string() };
            let (ok, why) = match &fit { _ if linking => (false, "The controller has not answered yet"), _ if look_only(cx) => (false, LOOK_ONLY), None => (false, "Select a row below first"), Some(f) if f.here => (false, "These two are already connected"), Some(f) if !f.refused.is_empty() => (false, f.refused.as_str()), _ => (true, "") };
            let r = controls::button_with(ui, Icon::Bind, &label, controls::Tone::Primary, ok, why);
            go = r.clicked();
            if ok && let (Some(p), Some(f)) = (&point, &fit) { let old = p.end.replaces(&f.end).iter().map(|(_, o)| o.label.clone()).collect::<Vec<_>>().join(", "); r.on_hover_text(if old.is_empty() { format!("{} connects {} to {}", kit::keys::named("Enter"), p.end.label, f.end.label) } else { format!("Connects {} to {} instead of {old}. It asks first.", p.end.label, f.end.label) }); }
        });
        self.offer_volume(ui, cx);

        let mut names: Vec<(i64, &str)> = vec![(0, "All rooms")];
        if let Some(r) = &answer.value { names.extend(r.rooms.iter().map(|r| (r.id, r.name.as_str()))) }
        if self.words_of != Some(k) { self.words_of = Some(k); if let Some(id) = self.fits_field { forget_typing(ui, id) } }
        self.undo_in_search(ui, cx);
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Room of the partner", &mut self.fits_room, &names, 150.0);
            controls::choice(ui, "Show partners", &mut self.fits_state, STATES, 150.0);
            // Composer's own filters for the modules of a lighting panel.
            if rows.as_ref().is_some_and(|r| r.iter().any(|l| l.end.one)) {
                controls::choice(ui, "Modules", &mut self.fits_dims, &[(None, "All Modules"), (Some(false), "Relay Modules"), (Some(true), "Dimming Modules")], 140.0);
                controls::choice(ui, "Arc Fault", &mut self.fits_arc, &[(None, "Arc Fault: All"), (Some(true), "Arc Fault"), (Some(false), "Non-Arc Fault")], 124.0);
            }
            let on = self.fits_room != 0 || self.fits_arc.is_some() || self.fits_dims.is_some() || self.fits_state != State::Any || !self.fits.filter.is_empty();
            if controls::button_with(ui, Icon::None, "Clear Filters", controls::Tone::Quiet, on, "No filter is on").clicked() { self.clear_fits() }
            // An id of its own: the lines above it come and go, and the cursor must stay.
            let r = ui.scope_builder(egui::UiBuilder::new().scope_id(egui::Id::unique("connections.partner")), |ui| controls::search(ui, &mut self.fits.filter, &kit::keys::named(HINT), 0.0)).inner;
            self.fits_field = Some(r.id);
            if std::mem::take(&mut self.to_search) { r.request_focus() }
            if std::mem::take(&mut self.to_end) && let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), r.id) { let end = egui::text::CCursor::new(self.fits.filter.chars().count()); st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end))); st.store(ui.ctx(), r.id) }
            if r.changed() { self.enter_waits = false }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { self.enter_waits = !linking; r.request_focus() }
            // Up and down pick a row without leaving the field.
            let step = if r.has_focus() { ui.input(|i| i.key_pressed(Key::ArrowDown) as i64 - i.key_pressed(Key::ArrowUp) as i64) } else { 0 };
            if step != 0 && let Some(rows) = &rows {
                let v: Vec<i64> = self.found(rows).iter().map(|l| l.key()).collect();
                if !v.is_empty() { let at = self.fits.one().and_then(|k| v.iter().position(|l| *l == k)); let n = at.map_or(0, |a| (a as i64 + step).clamp(0, v.len() as i64 - 1) as usize); self.fits.select(v[n]); self.fits.rows.reveal(n); self.by_hand = true }
            }
        });
        let Some(_) = answer.show(ui, cx.ops, "Looking for what fits...") else { return };
        let (Some(rows), Some(point)) = (rows, point) else { return };

        // Enter counts only for the list of the selected connection: while it is read, it waits.
        self.mark(&rows);
        let mut join = None;
        if !reading && !linking && std::mem::take(&mut self.enter_waits) {
            join = self.fit_line().filter(|f| !f.here);
            if join.is_none() && self.fits.filter.trim().is_empty() { kit::toast::info(cx.ctx, "Type a device or room first, or pick a row.") }
        }
        let typed = join.is_some().then(|| self.fits.filter.clone());
        let hidden = if self.hides_own(&rows) { rows.iter().filter(|l| own_jack(l, &point.end)).count() } else { 0 };
        // What a module says no to, for the row that is marked.
        if let Some(l) = self.fit_line().filter(|l| !l.here && !l.refused.is_empty()) {
            // The light is one of the two; without its watts no module takes it.
            let light = if point.end.one { &l } else { &point };
            let bare = light.load.as_ref().is_some_and(|x| x.watts == 0 && x.circuit.is_none());
            let mut go = false;
            controls::toolbar(ui, |ui| {
                Icon::Warning.show(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if bare { go = self.watts_box(ui, light.end.node, true, look_only(cx)) }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&l.refused).truncate()).on_hover_text(&l.refused));
                });
            });
            if go { self.set_watts(&light.clone(), Some((point.end.clone(), l.end.clone())), cx) }
        }
        else if let Some((text, bare)) = self.none_possible(&rows, &point) {
            let mut go = false;
            controls::toolbar(ui, |ui| {
                Icon::Warning.show(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if bare { go = self.watts_box(ui, point.end.node, false, look_only(cx)) }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text));
                });
            });
            if go { self.set_watts(&point, None, cx) }
        }
        if let Some(text) = self.no_mark(&rows) { controls::toolbar(ui, |ui| { Icon::Info.show(ui); ui.add(egui::Label::new(text).truncate()); }) }
        if hidden > 0 { controls::toolbar(ui, |ui| { controls::hint(ui, &if hidden == 1 { format!("1 place on {} itself is hidden.", point.device) } else { format!("{hidden} places on {} itself are hidden.", point.device) }); if controls::link(ui, "Show them").clicked() { self.own = true } }) }

        let held = drag::held(ui.ctx());
        let show: Vec<usize> = (0..rows.len()).filter(|&i| self.fits_takes(&rows, &rows[i])).collect();
        if show.is_empty() && held.is_none() {
            if rows.is_empty() { let instead = if point.end.cable { self.everything(cx).map_or(String::new(), |all| other_cables(&point.end, &point.kind, &all)) } else { String::new() }; if states::offer(ui, Icon::Bind, &nothing_fits(&point.end), &instead, &[(Icon::AreaSystem, "Go to System Design")]).is_some() { self.show_in("system", point.end.node, cx) } }
            else if states::offer(ui, Icon::Bind, "Nothing here with these filters", "", &[(Icon::Close, "Clear Filters")]).is_some() { self.clear_fits() }
            return
        }
        let from = self.carried.clone();
        let c = colors();
        let find = |k: i64| rows.iter().find(|l| l.key() == k);
        let point_end = &point.end;
        let doing = self.doing.clone();
        let debug = cx.settings.flag("app.debug");
        let all = fits_cols(&rows);
        let shown = if !all.iter().any(|c| c.key == "watts") { all.to_vec() } else { super::net::panel_columns(all, ui.available_width()) };
        let cols = shown.as_slice();
        let mut t = std::mem::take(&mut self.fits);
        let out = t.view(cols, show.len(), |r| rows[show[r]].key())
            .text(|r, i| { let l = &rows[show[r]]; if cols[i].key == "state" && let Some(d) = doing.as_ref().filter(|d| d.is(l.key(), k)) { d.now().into() } else { cell(l, cols[i].key).into() } })
            .icon(|r| { let l = &rows[show[r]]; if l.here { (Icon::Ok, None) } else { (l.device_icon, None) } })
            .tone(|r| { let l = &rows[show[r]]; if l.here { Some(c.ok) } else if held.is_some() && from.as_ref().is_some_and(|f| fits(f, &l.end).is_err()) || l.used() || !l.refused.is_empty() { Some(c.muted) } else { None } })
            .tip(|r| { let l = &rows[show[r]]; let place = if cols.iter().any(|c| c.key == "room") || l.room.is_empty() { String::new() } else { format!("{}, {}\nLocation: {}", l.device, l.name, l.room) }; [place, l.refused.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n") })
            .single().drag("connection")
            .accept(|h, k| {
                if h.kind == "item" { return Err("Drop the device on the connection above".into()) }
                let to = &k.and_then(find).ok_or("Drop it on a row")?.end;
                Self::may(h, from.as_ref(), None, to)
            })
            .show(ui);
        let (mut wish, look) = (None, look_only(cx));
        out.menu(|ui, k| if let Some(l) = find(k) {
            if l.here { if risky(ui, look, Icon::Unbind, "Disconnect", "").clicked() { wish = Some((l.clone(), 0)) } }
            else if menu::item_with(ui, Icon::Bind, if point_end.replaces(&l.end).is_empty() { "Connect" } else { "Replace a connection..." }, "", None, off(look, &l.refused)).clicked() { wish = Some((l.clone(), 1)) }
            if debug && menu::item_with(ui, Icon::Eye, "Show what would be sent", "", None, if l.here { "Already connected" } else { "" }).clicked() { wish = Some((l.clone(), 2)) }
            menu::separator(ui);
            if menu::item(ui, Icon::Jump, &format!("Show {}", l.device), "").clicked() { wish = Some((l.clone(), 3)) }
        });
        let dropped = out.dropped().and_then(|(h, k)| Some((h.clone(), find(k?)?.end.clone())));
        let twice = out.activated.and_then(find).cloned();
        if out.changed { self.by_hand = true }
        self.fits = t;
        if let Some(l) = twice.or(if go { fit } else { None }) { self.offer(&point.end, &l.end, cx) }
        else if let Some(l) = join { self.offer_typed(&point.end, &l.end, typed, cx) }
        if let Some((h, to)) = dropped { self.drop_on(&h, &to, None, cx) }
        match wish {
            Some((l, 0)) => { let mut one = point.clone(); one.end.bound.retain(|o| (o.device_id, o.binding_id) == (l.end.device, l.end.binding)); self.cut(&[one], cx) }
            Some((l, 1)) => self.offer(&point.end, &l.end, cx),
            Some((l, 2)) => { self.fits.select(l.key()); self.by_hand = true; self.run("connections.practice", cx) }
            Some((l, _)) => self.open(l.end.node, Some(l.key()), cx),
            None => {}
        }
    }
    /// "Click a row, then type": the letters go to the box below, wherever the keyboard is in the list.
    fn letters(&mut self, ui: &Ui) {
        if self.point.is_none() || self.typing_somewhere(ui) || self.ask.is_some() || self.net.asking.is_some() || self.plan.is_some() || self.pick.is_some() || self.practice.is_some() || egui::Popup::is_any_open(ui.ctx()) { return }
        let text: String = ui.input_mut(|i| { let mut t = String::new(); i.events.retain(|e| if let egui::Event::Text(s) = e && !s.trim().is_empty() { t += s; false } else { true }); t });
        if !text.is_empty() { self.fits.filter += &text; self.to_search = true; self.to_end = true }
    }
    /// The keyboard is in one of the two boxes of this tab.
    fn typing_somewhere(&self, ui: &Ui) -> bool { ui.ctx().text_edit_focused() || self.fits_field.is_some_and(|f| ui.memory(|m| m.has_focus(f))) }
    fn clear_fits(&mut self) { self.fits_arc = None; self.fits_dims = None; self.fits_room = 0; self.fits_state = State::Any; self.fits.filter.clear() }
    /// While words are in the box, the first row that can be used is marked by itself: Enter takes it. A row the
    /// person picked stays picked until the words change.
    fn mark(&mut self, rows: &[Line]) {
        let words = self.fits.filter.trim().to_string();
        let marked = !self.marked.is_empty();
        if words != self.marked { self.by_hand = false; self.marked = words.clone() }
        if self.by_hand { return }
        if words.is_empty() { if marked { self.fits.selected.clear() } return }
        let first = self.found(rows).iter().position(|l| !l.used() && !l.here && l.refused.is_empty() && matches(l, NAMES, &words));
        match first {
            Some(n) => { let k = self.found(rows)[n].key(); if self.fits.one() != Some(k) { self.fits.select(k); self.fits.rows.reveal(n) } }
            None => self.fits.selected.clear(),
        }
    }
    /// The watts of a light, typed where they are missing. It stands at the right end of the line that says so. True: set them.
    fn watts_box(&mut self, ui: &mut Ui, light: i64, join: bool, look: bool) -> bool {
        if self.watts.0 != light { self.watts = (light, String::new()) }
        let ok = self.watts.1.trim().parse::<u32>().is_ok_and(|w| (1..=10_000).contains(&w));
        let go = controls::button_with(ui, Icon::None, if join { "Set and Connect" } else { "Set" }, controls::Tone::Primary, ok && !look, if look { LOOK_ONLY } else { "Type how many watts the light has, all its lamps together" }).clicked();
        let r = controls::named(controls::field(ui, &mut self.watts.1, "Watts", 64.0), "Watts of this light");
        go || ok && !look && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }
    /// The controller gets the watts. With `join` the two ends are connected as soon as it has them.
    fn set_watts(&mut self, light: &Line, join: Option<(End, End)>, cx: &mut Cx) {
        let Ok(w) = self.watts.1.trim().parse::<u32>() else { return };
        self.then_join = join;
        let call = Call::new("system", "set_setup", json!({ "id": self.id_outside(light.end.node), "key": "load.WATTS", "value": w }));
        self.go(format!("{} has {w} W now", light.device), area::said("change", &format!("Watts of {}", light.device), "0 W", &format!("{w} W")), call, cx)
    }
    /// No row is marked and not one of them is possible: why, before somebody tries them one by one. True: the light that is
    /// selected above has no watts, which can be put right.
    fn none_possible(&self, rows: &[Line], point: &Line) -> Option<(String, bool)> {
        if self.fits.one().is_some() || !self.fits.filter.trim().is_empty() { return None }
        let mut why = rows.iter().filter(|l| !l.here).map(|l| l.refused.as_str());
        let first = why.next().filter(|w| !w.is_empty())?;
        let mut same = true;
        for w in why { if w.is_empty() { return None } same &= w == first }
        let bare = !point.end.one && point.load.as_ref().is_some_and(|x| x.watts == 0 && x.circuit.is_none());
        Some((if same && !point.end.one { first.to_string() } else if point.end.one { "None of these lights can go on this channel. Click one to see why.".into() } else { "No channel here can take this light. Click one to see why.".into() }, bare))
    }
    /// Words are in the box and nothing is marked: why Enter would do nothing.
    fn no_mark(&self, rows: &[Line]) -> Option<String> {
        let words = self.fits.filter.trim();
        if words.is_empty() || self.fits.one().is_some() { return None }
        let found = self.found(rows);
        let v: Vec<&&Line> = found.iter().filter(|l| matches(l, NAMES, words)).collect();
        if let Some(l) = v.iter().find(|l| !l.refused.is_empty()) && v.iter().all(|l| l.used() || !l.refused.is_empty()) { return Some(format!("{}, {}: {}", l.device, l.name, l.refused)) }
        // With no row at all the list says so itself.
        Some(match v.as_slice() {
            [] => { if found.is_empty() { return None } "Nothing here has these words.".to_string() }
            v if v.iter().any(|l| l.here) => v.iter().find(|l| l.here).map(|l| format!("{}, {} is connected.", l.device, l.name))?,
            [l] => {
                let by = l.end.bound.first().map_or_else(|| l.end.in_use_by.join(", "), |o| if o.device_name.is_empty() { o.label.clone() } else { o.device_name.clone() });
                format!("{}, {} is in use by {by}. {}", l.device, l.name, if l.end.output && l.end.in_use_by.is_empty() { "Pick the row to use it here too." } else { "Pick the row to replace that connection." })
            }
            many => format!("All {} that match are in use. Pick one to replace its connection.", many.len()),
        })
    }
    /// The selected device's own jacks stay out of the list as long as something else fits.
    fn hides_own(&self, rows: &[Line]) -> bool {
        let Some((r, _)) = &self.fits_rows else { return false };
        !self.own && rows.iter().any(|l| l.end.node != r.point.node_id || l.here)
    }
    fn fits_takes(&self, rows: &[Line], l: &Line) -> bool {
        (self.fits_room == 0 || l.room_id == self.fits_room) && self.fits_state.takes(l)
            && self.fits_arc.is_none_or(|want| l.load.as_ref().is_some_and(|x| x.arc_fault == want)) && self.fits_dims.is_none_or(|want| l.load.as_ref().is_some_and(|x| x.dimming_module == Some(want)))
            && !(l.end.cable && !l.here && self.hides_own(rows) && self.fits_rows.as_ref().is_some_and(|(r, _)| r.point.node_id == l.end.node))
    }
    /// The rows below that the box leaves, in the order they have on screen.
    fn found<'a>(&self, rows: &'a [Line]) -> Vec<&'a Line> { on_screen(&self.fits, fits_cols(rows), rows, |l| self.fits_takes(rows, l)) }

    /// The sound of the selected cell is set and its volume is not: offer the same device for it, as long as that is so.
    fn offer_volume(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.view != View::Rooms || self.linking() { return }
        let Some(k) = self.point else { return };
        // What its sound comes from now, and the volume that belongs to it while that is not set.
        // For a picture it is the sound of the same device.
        let Some((from, to, name)) = self.rooms_rows.as_ref().and_then(|r| {
            let l = r.1.line(k)?;
            let (picture, v) = if l.name == "Video End-Point" { (true, r.1.sound_of(k)?) } else { (false, r.1.volume_of(k)?) };
            let o = l.end.bound.first().filter(|_| !v.bound())?;
            Some((if picture { Err(o.device_id) } else { Ok(key(o.device_id, o.binding_id)) }, v.end.clone(), v.name.clone()))
        }) else { return };
        let Some(out) = self.everything(cx).and_then(|all| all.iter().find(|l| match from { Ok(k) => l.key() == k, Err(device) => l.end.device == device && fits(&l.end, &to).is_ok() }).map(|l| l.end.clone())).filter(|out| fits(out, &to).is_ok()) else { return };
        let mut go = false;
        controls::toolbar(ui, |ui| {
            Icon::AudioOut.show(ui);
            ui.label(format!("{name} is not set, so {} yet.", if from.is_err() { "there is no sound while watching" } else { "the volume keys do nothing" }));
            go = controls::button_with(ui, Icon::None, &format!("Set it to {} too", out.name), controls::Tone::Normal, !look_only(cx), LOOK_ONLY).clicked();
        });
        if go { self.offer(&to, &out, cx) }
    }
    /// Undo and redo of what was made here go back to the row it was about, wherever the page has gone since: by the menu,
    /// the button, a key or the link of a message. The box below does its own, see `undo_in_search`.
    pub(super) fn follow_undo(&mut self, cx: &mut Cx) {
        let now = cx.ctx.cumulative_frame_nr();
        // Drawn in the frame before too: else it happened while another page was on screen, and the place here stays.
        let here = now <= self.drawn + 1;
        self.drawn = now;
        let is = |now: Option<&str>, m: Option<&Made>| m.is_some_and(|m| now == Some(m.title.as_str()));
        loop {
            if is(cx.undo.next_redo(), self.made.last()) && !is(cx.undo.next_undo(), self.made.last()) && let Some(m) = self.made.pop() {
                if here { self.go_back(&m, cx) }
                self.unmade.push(m)
            } else if is(cx.undo.next_undo(), self.unmade.last()) && !is(cx.undo.next_redo(), self.unmade.last()) && let Some(m) = self.unmade.pop() {
                if here { self.go_back(&m, cx) }
                self.made.push(m)
            } else { return }
        }
    }
    /// Undo with the cursor in the box below. A text field keeps Ctrl+Z for its own typing, but the connections made
    /// from it are newer than the words: they go first, newest first, as long as the words are the ones the last was
    /// made with. An empty field has nothing of its own to take back. Called before the field sees the keys.
    fn undo_in_search(&mut self, ui: &Ui, cx: &mut Cx) {
        if !self.fits_field.is_some_and(|id| ui.memory(|m| m.has_focus(id))) { return }
        let empty = self.fits.filter.is_empty();
        let same = self.done_with.as_deref() == Some(self.fits.filter.as_str());
        let changing = self.linking();
        let mine = same && self.made.last().is_some_and(|m| cx.undo.next_undo() == Some(m.title.as_str()));
        let gone = same && self.unmade.last().is_some_and(|m| cx.undo.next_redo() == Some(m.title.as_str()));
        let (can_back, can_again) = (changing || mine || empty && cx.undo.next_undo().is_some(), gone || empty && cx.undo.next_redo().is_some());
        let (mut back, mut again) = (false, false);
        ui.input_mut(|i| {
            // Ctrl+Shift+Z also counts as Ctrl+Z for egui: ask for it first.
            if i.modifiers.shift { if can_again { again = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) } }
            else if can_again && i.consume_key(Modifiers::COMMAND, Key::Y) { again = true }
            else if can_back { back = i.consume_key(Modifiers::COMMAND, Key::Z) }
        });
        if back && changing { self.take_back = true }
        else if back {
            let step = self.made.pop_if(|m| cx.undo.next_undo() == Some(m.title.as_str()));
            cx.undo.undo(cx.ops);
            self.by_hand = false;
            if let Some(m) = step { self.go_back(&m, cx); self.unmade.push(m) }
        }
        if again { let step = self.unmade.pop_if(|m| cx.undo.next_redo() == Some(m.title.as_str())); cx.undo.redo(cx.ops); if let Some(m) = step { self.go_back(&m, cx); self.made.push(m) } }
    }

    /// Everything: every point of the project in one list, for finding and for checking.
    pub(super) fn whole(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.letters(ui);
        let [top, below] = split::rows(ui, "connections.all", [Size::Rest(200.0), Size::Fixed(300.0, 150.0)]);
        self.above(ui, top, |page, ui| page.every(ui, cx));
        pane(ui, below, |ui| self.partners(ui, cx));
    }
    fn every(&mut self, ui: &mut Ui, cx: &mut Cx) {
            let answer = cx.ops.read::<AllReply>("connections", "all", json!({}));
            let totals = answer.value.as_ref().map(|r| r.totals).unwrap_or_default();
            controls::pane_title(ui, "Every connection", |ui| {
                self.links_switch(ui);
                if totals.points > 0 { controls::hint(ui, &format!("{} of {} connected", totals.bound, totals.points)); }
                if self.jobs.any() { states::busy(ui) }
            });
            let Some(reply) = answer.show(ui, cx.ops, "Reading every connection...") else { return };
            let rows = keep(&mut self.all_rows, &reply, |r| all_lines(&r.points));
            controls::toolbar(ui, |ui| {
                controls::choice(ui, "Show", &mut self.all_state, STATES, 140.0);
                // The types come from the drivers of this project, never from a list of ours.
                let names: Vec<(String, String)> = std::iter::once((String::new(), "Connection: All".to_string())).chain(reply.classes.iter().map(|c| (c.class.clone(), format!("{} ({})", c.class, c.count)))).collect();
                controls::choice(ui, "Connection type", &mut self.all_class, &names.iter().map(|(a, b)| (a.clone(), b.as_str())).collect::<Vec<_>>(), 210.0);
                let rooms: BTreeSet<(&str, i64)> = rows.iter().filter(|l| l.room_id != 0).map(|l| (l.room.as_str(), l.room_id)).collect();
                controls::choice(ui, "Room", &mut self.all_room, &std::iter::once((0, "All rooms")).chain(rooms.into_iter().map(|(n, i)| (i, n))).collect::<Vec<_>>(), 150.0);
                let r = controls::search(ui, &mut self.all.filter, "Find a device, room or connection", 0.0);
                if std::mem::take(&mut self.to_find) { r.request_focus() }
            });
            let show: Vec<usize> = (0..rows.len()).filter(|&i| { let l = &rows[i]; (self.links || !l.internal) && self.all_state.takes(l) && (self.all_room == 0 || l.room_id == self.all_room) && (self.all_class.is_empty() || l.end.offers.contains(&self.all_class)) }).collect();
            let mut t = std::mem::take(&mut self.all);
            self.list_of_points(ui, cx, &mut t, ALL, &rows, &show, "Nothing with these filters");
            self.all = t;
    }

    /// Rooms: where every room's picture and sound come out, side by side.
    pub(super) fn room_grid(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let [top, below] = split::rows(ui, "connections.rooms", [Size::Rest(160.0), Size::Fixed(330.0, 150.0)]);
        self.letters(ui);
        self.above(ui, top, |page, ui| page.grid(ui, cx));
        pane(ui, below, |ui| self.partners(ui, cx));
    }
    fn grid(&mut self, ui: &mut Ui, cx: &mut Cx) {
            controls::pane_title(ui, "Rooms", |ui| if self.jobs.any() { states::busy(ui) });
            let Some(reply) = cx.ops.read::<RoomsReply>("connections", "rooms", json!({})).show(ui, cx.ops, "Reading the rooms...") else { return };
            let rooms = keep(&mut self.rooms_rows, &reply, Rooms::new);
            if rooms.rows.is_empty() { return states::empty(ui, Icon::Room, "No rooms", "This project has no rooms yet.") }
            let always = |i: usize| i < ALWAYS || rooms.used[i];
            let mut every = cx.settings.flag("connections.all_columns");
            controls::toolbar(ui, |ui| {
                if (0..rooms.cols.len()).any(|i| !always(i)) && controls::switch(ui, &mut every, "All columns").changed() { cx.settings.set("connections.all_columns", every) }
                let r = controls::search(ui, &mut self.rooms.filter, "Find a room or what it is set to", 0.0);
                if std::mem::take(&mut self.to_find) { r.request_focus() }
            });
            let which: Vec<usize> = (0..rooms.cols.len()).filter(|&i| every || always(i)).collect();
            let cols: Vec<Column> = std::iter::once(Column::new("room", "Room", 150.0)).chain(which.iter().map(|&i| rooms.cols[i])).collect();
            let held = drag::held(ui.ctx());
            let all = if held.as_ref().is_some_and(|h| h.kind == "item") { self.everything(cx) } else { None };
            let (from, point, doing, look) = (self.carried.clone(), self.point, self.doing.clone(), look_only(cx));
            let (mut picked, mut dropped, mut wish) = (None, None, None);
            let at = |row: usize, col: usize| rooms.rows[row].2[which[col - 1]].as_ref();
            if std::mem::take(&mut self.reveal) && self.rooms.sort.is_none() && let Some(at) = point.and_then(|k| rooms.rows.iter().position(|r| r.2.iter().flatten().any(|l| l.key() == k))) {
                // Without its search every room is there.
                if self.strip == 0.0 { self.rooms.filter.clear() }
                if self.rooms.filter.is_empty() { self.rooms.rows.reveal(at) }
            }
            let mut t = std::mem::take(&mut self.rooms);
            // Where the cells stand, for the words on the titles and for the room names that stay in sight.
            let seen: RefCell<Vec<(usize, usize, egui::Rect)>> = RefCell::default();
            // More columns than fit at a width that can be read: the grid keeps its widths and goes sideways.
            let (space, need) = (ui.available_rect_before_wrap(), cols.iter().map(|c| c.width).sum::<f32>());
            let mut table = |ui: &mut Ui| {
                let titles = ui.available_rect_before_wrap();
                let out = t.view(&cols, rooms.rows.len(), |r| rooms.rows[r].0)
                    .text(|r, i| if i == 0 { rooms.rows[r].1.as_str().into() } else { at(r, i).map_or("", |l| l.to.as_str()).into() })
                    .icon(|_| (Icon::Room, None))
                    .cell(|ui, r, i| {
                        if i == 0 { return false }
                        let c = colors();
                        let rect = ui.available_rect_before_wrap();
                        seen.borrow_mut().push((r, i, rect));
                        let Some(l) = at(r, i) else { ui.label(egui::RichText::new("-").color(c.faint)).on_hover_text("This room does not have this"); return true };
                        let name = format!("{}: {}", rooms.rows[r].1, l.name);
                        let resp = ui.interact(rect, ui.scope_id().with("point"), Sense::click());
                        let on = point == Some(l.key());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
                        let now = doing.as_ref().filter(|d| d.a.key() == l.key() || d.b.key() == l.key()).map(Link::now);
                        let (text, ink) = if let Some(now) = now { (now, c.muted) } else if l.to.is_empty() { ("Not Connected", c.faint) } else { (l.short.as_str(), c.text) };
                        let area = rect.shrink2(egui::vec2(0.0, 2.0));
                        let p = ui.painter();
                        let laid = |text: &str, w: f32| { let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), kit::theme::body(), ink); job.wrap = egui::text::TextWrapping::truncate_at_width(w); p.layout_job(job) };
                        let g = laid(text, f32::INFINITY);
                        // Too long: the device has to be told from the others, so its jack is cut and not its name. The rest is in the tip.
                        let (g, jack) = match l.end.bound.as_slice() {
                            [_] if g.size().x > area.width() - 12.0 && text.contains(", ") => { let at = text.find(", ").unwrap_or(0); let name = laid(&text[..at], area.width() - 12.0); let left = area.width() - 12.0 - name.size().x; (name, (left > 24.0).then(|| laid(&text[at..], left))) }
                            _ => (laid(text, area.width() - 12.0), None),
                        };
                        if on { p.rect(area, CornerRadius::same(4), c.accent_soft, Stroke::new(1.0, c.accent), StrokeKind::Inside); } else if resp.hovered() { p.rect_filled(area, CornerRadius::same(4), c.hover); }
                        let (at, after) = (egui::pos2(area.left() + 6.0, area.center().y - g.size().y / 2.0), g.size().x);
                        p.galley(at, g, ink);
                        if let Some(jack) = jack { p.galley(at + egui::vec2(after, 0.0), jack, ink); }
                        if let Some(o) = drag::target(ui, area, |h| Self::may(h, from.as_ref(), all.as_deref().map(|v| v.as_slice()), &l.end)) && o.dropped { dropped = Some((o.held.clone(), l.end.clone())) }
                        if resp.clicked() { picked = Some((l.key(), false)) }
                        if kit::controls::twice(&resp) { picked = Some((l.key(), true)) }
                        // The right button marks the cell too, as on every list.
                        if resp.secondary_clicked() { picked = Some((l.key(), false)) }
                        menu::context(&resp, |ui| if let Some(w) = Self::point_menu(ui, l, 1, look) { wish = Some((l.clone(), w)) });
                        resp.on_hover_text(format!("{name}\n{}", if l.to.is_empty() { "Not Connected" } else { l.to.as_str() }));
                        true
                    }).single().show(ui);
                // What a column is for, when the pointer rests on its title.
                let seen = seen.borrow();
                if let Some(first) = seen.first().map(|s| s.0) {
                    for (_, i, b) in seen.iter().filter(|s| s.0 == first) {
                        let about = about_column(cols[*i].title);
                        if about.is_empty() { continue }
                        let r = egui::Rect::from_x_y_ranges(b.x_range(), titles.top()..=titles.top() + sizes().row);
                        ui.interact(r, ui.scope_id().with(("about", *i)), Sense::hover()).on_hover_text(about);
                    }
                }
                out
            };
            let mut go = None;
            let out = if need <= space.width() { table(ui) } else {
                let r = ui.scope(|ui| {
                    // A bar of its own that is always there: it is what says that there is more to the right.
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                    egui::ScrollArea::horizontal().id_salt("rooms across").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
                        let r = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(need, (space.height() - 14.0).max(60.0)));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(r), table).inner
                    })
                }).inner;
                // Gone to the right, the names of the rooms stay where they are.
                if r.state.clamped_offset().x > 0.5 { go = Self::names_that_stay(ui, &rooms, &seen.borrow(), space, r.state.clamped_offset().x, t.one()) }
                r.inner
            };
            self.rooms = t;
            if let Some((k, search)) = picked { self.select(Some(k)); self.to_search |= search }
            if let Some((l, w)) = wish { self.select(Some(l.key())); self.grant_wish(ui, w, &[], cx) }
            if let Some(id) = out.activated.filter(|_| picked.is_none()).or(go) { self.open(id, None, cx) }
            let mut show = None;
            out.menu(|ui, id| if menu::item(ui, Icon::Jump, "Show in Control/AV", "").clicked() { show = Some(id) });
            if let Some(id) = show { self.open(id, None, cx) }
            if let Some((h, to)) = dropped { self.drop_on(&h, &to, all.as_deref().map(|v| v.as_slice()), cx) }
    }
    /// The first column of the rooms over a grid that has gone `by` to the right. Answers the room that was double-clicked.
    fn names_that_stay(ui: &mut Ui, rooms: &Rooms, seen: &[(usize, usize, egui::Rect)], space: egui::Rect, by: f32, chosen: Option<i64>) -> Option<i64> {
        let (c, z) = (colors(), sizes());
        // The second column begins where the first ends, and a cell stands ten points inside its column.
        let w = seen.iter().find(|s| s.1 == 1).map(|s| s.2.left() - 10.0 + by - space.left())?;
        let mut go = None;
        let p = ui.painter_at(space);
        let line = |p: &egui::Painter, r: egui::Rect| { p.vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, c.line_strong)); };
        let head = egui::Rect::from_min_size(space.min, egui::vec2(w, z.row));
        p.rect_filled(head, CornerRadius::ZERO, c.raised);
        p.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, c.line));
        p.text(egui::pos2(head.left() + 10.0, head.center().y), egui::Align2::LEFT_CENTER, "Room", kit::theme::small(), c.muted);
        line(&p, head);
        for (n, (row, _, b)) in seen.iter().filter(|s| s.1 == 1).enumerate() {
            let r = egui::Rect::from_min_size(egui::pos2(space.left(), b.center().y - z.row / 2.0), egui::vec2(w, z.row));
            let (id, name, _) = &rooms.rows[*row];
            let resp = ui.interact(r, ui.scope_id().with(("room", *id)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Room {name}")));
            p.rect_filled(r, CornerRadius::ZERO, c.pane);
            if chosen == Some(*id) { p.rect_filled(r, CornerRadius::ZERO, c.select_idle); } else if resp.hovered() { p.rect_filled(r, CornerRadius::ZERO, c.row_hover); } else if n % 2 == 1 { p.rect_filled(r, CornerRadius::ZERO, c.row_alt); }
            Icon::Room.paint(&p, egui::pos2(r.left() + 10.0 + z.icon / 2.0, r.center().y), z.icon, Icon::Room.hue());
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), kit::theme::body(), c.text);
            job.wrap = egui::text::TextWrapping::truncate_at_width(w - 28.0 - z.icon);
            let g = p.layout_job(job);
            p.galley(egui::pos2(r.left() + 18.0 + z.icon, r.center().y - g.size().y / 2.0), g, c.text);
            line(&p, r);
            if kit::controls::twice(&resp) { go = Some(*id) }
        }
        go
    }
}
/// What was chosen in the menu of a point.
enum Wish { Partner, Cut(Line), CutAll, Go(i64, i64), Copy(String) }

const NO_BUTTONS: &str = "This keypad has no buttons yet. Its button connections appear here as soon as it has some.";
const ADD_BUTTONS: &str = "Add buttons in System Design";
