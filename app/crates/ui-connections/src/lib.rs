//! Connections: what is wired to what, and what could be.
//!
//! * `data.rs`: the answers, one [`Line`] per connection point, and what fits what.
//! * `lib.rs`: the page, its state, making and removing connections, the questions before it.
//! * `wires.rs`: the panes: project tree, connection points, what fits, rooms.
//! * `map.rs`: the wiring map, where connections are lines that a person pulls.
//! * `net.rs`: the Network view.
//! * `known.rs`: what Control4, the scan of this computer and OvrC know about the same device. System Design uses it too.
//!
//! Three ways to connect, all ending in [`Page::offer`]: drag any end onto the other (or onto a
//! device in the tree), double-click a partner below, or type its name and press Enter.
mod data;
pub mod known;
mod map;
mod net;
mod wires;

use area::{Area, Call, Command, Cx, Jobs, LiveEvent, Module, Msg, Step, Value, json, op_set};
use data::{AllReply, BindingsReply, End, FitsReply, Line, Project, RoomsReply, TreeReply, fits, key, all_lines, lines, options, partners, unkey};
use egui::{Key, Modifiers, Ui};
use kit::{Ask, Held, Icon, Table, Tree, controls, dialog, states};
use std::rc::Rc;
use std::sync::Arc;

pub fn module() -> Module { Module::new().area(Page::default()).ops(op_set!(c4_area_connections)).ops(op_set!(c4_area_system)) }

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum View { #[default] Devices, Map, Rooms, All, Network }
/// What each view is for, in plain words, on the view itself.
fn about(view: View) -> &'static kit::About {
    const DEVICES: kit::About = kit::About { icon: Icon::Bind, title: "Control/AV", what: "What each device is plugged into: pick a device, pick a socket, then what goes in it.", when: "After you added a device, and when a button or a remote does nothing.", example: "Pick the TV, click HDMI 1, type the name of the player and press Enter.", get: "The controller knows how to switch the picture, the sound and the volume." };
    const MAP: kit::About = kit::About { icon: Icon::Compare, title: "Map", what: "The same connections as a picture: every device with its cables.", when: "To see how one device hangs together with the rest.", example: "Drag from one dot to another to connect them.", get: "" };
    const ROOMS: kit::About = kit::About { icon: Icon::Room, title: "Rooms", what: "Where each room gets its picture and its sound, all rooms side by side.", when: "A room has no sound, or its volume keys do nothing.", example: "Click the cell of a room and type the name of its TV or amplifier.", get: "" };
    const ALL: kit::About = kit::About { icon: Icon::Bind, title: "Everything", what: "Every connection of the project in one list, to search and to clean up.", when: "", example: "", get: "" };
    const NETWORK: kit::About = kit::About { icon: Icon::Network, title: "Network", what: "Which address each device has, and whether it answers.", when: "A device is offline or was swapped for a new one.", example: "Select the device on the left, what was found on the right, and press Use.", get: "The controller talks to the device again. Click a device to see where it is, ping it or open its web page." };
    match view { View::Devices => &DEVICES, View::Map => &MAP, View::Rooms => &ROOMS, View::All => &ALL, View::Network => &NETWORK }
}
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum State { #[default] Any, Open, Connected }
pub(crate) const STATES: &[(State, &str)] = &[(State::Any, "All Connections"), (State::Open, "Not Connected"), (State::Connected, "Connected")];
impl State { fn takes(self, l: &Line) -> bool { match self { State::Any => true, State::Open => !l.bound(), State::Connected => l.bound() } } }

/// Composer's two first, by Composer's names.
const TABS: &[(View, &str, &str)] = &[
    (View::Devices, "Control/AV", ""), (View::Network, "Network", ""), (View::Map, "Map", "Every connection as a drawing. Pull a line to connect."),
    (View::Rooms, "Rooms", "Where picture, sound and volume of every room go."), (View::All, "Everything", "All connections of the project in one list."),
];

/// What a running change is for.
pub(crate) enum Todo {
    /// A change: what to say when it worked, its name in the undo list, and the call itself.
    Change { said: String, title: String, again: Call, link: Option<Link>, at: Stand },
    /// What would be sent, without sending it.
    Practice(String),
    Identify(data::NetRow),
    StopIdentify,
    /// The controller was told to stop waiting for one device: go on to this one, or stay on the one that is shown.
    Step(Option<data::NetRow>),
    /// The router keeps an address for the device of this name.
    Lease(String),
    /// Whether a device answers on this port.
    Port(String, u16),
    Scan,
    /// OvrC asks before it restarts something: its page has the question.
    Restart,
}
/// The two ends a change is about.
#[derive(Clone)]
pub(crate) struct Link { pub a: End, pub b: End, /** It is taken away, not made. */ pub cut: bool, /** Made with Enter in the box below: the words that stood there. */ pub typed: Option<String> }
impl Link {
    fn now(&self) -> &'static str { if self.cut { "Disconnecting..." } else { "Connecting..." } }
    fn is(&self, a: i64, b: i64) -> bool { (self.a.key(), self.b.key()) == (a, b) || (self.b.key(), self.a.key()) == (a, b) }
}
/// Where the page stood when something was changed: the tab, the device or room in the tree, and the row it was about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Stand { view: View, device: Option<i64>, point: Option<i64> }
/// A step of the undo list that was made here, and where. `typed`: with Enter in the box below.
struct Made { title: String, typed: bool, at: Stand }
/// What a question on screen is about.
pub(crate) enum Question { Go { said: String, title: String, call: Call }, Lease(String, Call), ClearAll { network: &'static str, count: usize } }
/// A connection that needs a decision first: which cable, or what it replaces.
struct Plan { a: End, b: End, ways: Vec<String>, way: String, typed: Option<String> }
/// Several points take what was dropped: of one device, or anywhere when no device is named.
struct Pick { device: String, from: End, to: Vec<Line>, words: String }

/// Rows made once per answer.
type Kept<T, R> = Option<(Arc<T>, Rc<R>)>;
fn keep<T, R>(slot: &mut Kept<T, R>, v: &Arc<T>, make: impl FnOnce(&T) -> R) -> Rc<R> {
    if let Some((was, rows)) = slot && Arc::ptr_eq(was, v) { return rows.clone() }
    let rows = Rc::new(make(v));
    *slot = Some((v.clone(), rows.clone()));
    rows
}

#[derive(Default)]
pub struct Page {
    /// The Watts that are being typed for a light, and the two ends to connect once the controller has them.
    watts: (i64, String), then_join: Option<(End, End)>,
    view: View,
    tree: Tree,
    project: Kept<TreeReply, Project>,
    /// The device or room whose points are shown.
    device: Option<i64>,
    /// Go to this item, and to this point of it, as soon as the tree is known.
    goto: Option<(i64, Option<i64>)>,
    /// The point everything is about: its partners are listed below.
    point: Option<i64>,
    points: Table, points_rows: Kept<BindingsReply, Vec<Line>>, points_state: State, reveal: bool,
    /// The connections below a floor, a building or the whole project.
    under: Table, under_ids: Option<(i64, std::collections::HashSet<i64>)>,
    all: Table, all_rows: Kept<AllReply, Vec<Line>>, all_state: State, all_class: String, all_room: i64,
    links: bool,
    fits: Table, fits_rows: Kept<FitsReply, Vec<Line>>, fits_state: State, fits_room: i64, /** Of a lighting panel: with or without arc fault, dimming or relay modules. */ fits_arc: Option<bool>, fits_dims: Option<bool>, to_search: bool, /** The cursor goes behind the words in that box. */ to_end: bool,
    /// The words the marked row below belongs to, and whether the person picked another one since.
    marked: String, by_hand: bool,
    /// Enter was pressed while the list below was still being read.
    enter_waits: bool,
    /// Also the picture and sound jacks of the selected device itself.
    own: bool,
    rooms: Table, rooms_rows: Kept<RoomsReply, wires::Rooms>,
    /// A room got its sound: the point that was set, and what it was set to. Its volume may want the same.
    /// The cursor goes to the search of this tab.
    to_find: bool,
    /// The search of the tree, to know whether the keyboard is in it, and what was looked for before.
    tree_field: Option<egui::Id>, searches: Vec<String>,
    /// The end that is being dragged. Kept here because its list may be gone before it lands.
    carried: Option<End>,
    rest: Option<(i64, f64)>,
    net: net::Net,
    map: map::Wiring,
    jobs: Jobs<Todo>,
    /// The search field of what fits as egui knows it: to ask, before it is drawn, whether the keyboard is in it.
    fits_field: Option<egui::Id>,
    /// The words in that field when the last change was confirmed. As long as they are the same, Ctrl+Z in the
    /// field is about the changes that were made from here, newest first, and not about the typing.
    done_with: Option<String>,
    made: Vec<Made>, unmade: Vec<Made>,
    /// The last frame this page was drawn in: what is undone while another page is on screen moves nothing here.
    drawn: u64,
    /// How much of the list above is left to the messages now.
    strip: f32, wanted_strip: f32,
    /// The point the words in that field belong to: for another one the field forgets what was typed before.
    words_of: Option<i64>,
    /// The two ends that are being joined or parted now, until the lists have been read again.
    doing: Option<Link>,
    /// Undo was asked for while the change was still on its way: it is taken back as soon as it is confirmed.
    take_back: bool,
    ask: Option<Ask<Question>>,
    plan: Option<Plan>,
    pick: Option<Pick>,
    practice: Option<(String, String)>,
}

/// Said wherever something would change a system that is marked look only.
const LOOK_ONLY: &str = "This system is marked look only. File > Look Only allows changes again";
fn look_only(cx: &Cx) -> bool { cx.ops.status()["read_only"] == true }
/// The same, and it is said: before a question or a window opens that could only end in a refusal.
fn locked(cx: &Cx) -> bool { let l = look_only(cx); if l { kit::toast::warn(cx.ctx, LOOK_ONLY) } l }
/// Why a line of a menu or a button is off: look only comes first, then `other`.
fn off(look: bool, other: &str) -> &str { if look { LOOK_ONLY } else { other } }
/// A line of a menu that takes something away: red, and grey with the reason in a system that is look only.
fn risky(ui: &mut Ui, look: bool, icon: Icon, text: &str, key: &str) -> egui::Response { if look { kit::menu::item_with(ui, icon, text, key, None, LOOK_ONLY) } else { kit::menu::danger(ui, icon, text, key) } }

impl Page {
    /// A point by its key, from whatever is on screen.
    fn line(&self, k: i64) -> Option<Line> {
        let lists = [self.points_rows.as_ref().map(|r| &r.1), self.fits_rows.as_ref().map(|r| &r.1), self.all_rows.as_ref().map(|r| &r.1)];
        lists.into_iter().flatten().flat_map(|l| l.iter()).find(|l| l.key() == k).cloned().or_else(|| self.rooms_rows.as_ref()?.1.line(k).cloned())
    }
    fn point_line(&self) -> Option<Line> {
        let k = self.point?;
        // The answer about its partners is the freshest.
        self.fits_rows.as_ref().filter(|(r, _)| key(r.point.device_id, r.point.binding_id) == k).map(|(r, _)| Line::new(&r.point)).or_else(|| self.line(k))
    }
    /// The table the point was picked in.
    fn list(&self) -> &Table { if self.view == View::All { &self.all } else if self.on_place() { &self.under } else { &self.points } }
    /// A floor, a building or the project is selected in the tree.
    fn on_place(&self) -> bool { self.view == View::Devices && self.device.is_some_and(|d| self.project.as_ref().is_some_and(|p| p.1.is_place(d))) }
    /// Another tab. The lower list goes with the row that is selected there, never with one of the tab before.
    fn turn_to(&mut self, view: View) {
        if self.view == view { return }
        self.view = view;
        let point = match view {
            View::Rooms => self.point.filter(|k| self.rooms_rows.as_ref().is_some_and(|r| r.1.line(*k).is_some())),
            View::All | View::Devices => self.list().one(),
            View::Map | View::Network => return,
        };
        self.select(point);
    }
    /// The rows that Disconnect is about.
    fn chosen(&self) -> Vec<Line> {
        let t = self.list();
        if !matches!(self.view, View::Rooms | View::Map) && t.selected.len() > 1 { t.selected.iter().filter_map(|k| self.line(*k)).collect() } else { self.point_line().into_iter().collect() }
    }
    fn fit_line(&self) -> Option<Line> { let k = self.fits.one()?; self.fits_rows.as_ref()?.1.iter().find(|l| l.key() == k).cloned() }

    /// Show a device or room, and one of its points.
    fn open(&mut self, id: i64, point: Option<i64>, cx: &mut Cx) {
        let id = self.project.as_ref().and_then(|p| p.1.alias.get(&id).copied()).unwrap_or(id);
        self.turn_to(View::Devices);
        self.device = Some(id);
        self.tree.select(id);
        self.select(point);
        self.points.selected = point.into_iter().collect();
        self.points.cursor = point;
        // A filter must not hide where we are going.
        if point.is_some() { self.points.filter.clear(); self.points_state = State::Any; self.reveal = true }
        cx.shared.items = vec![self.id_outside(id)];
    }
    /// The next room or device that the search in the tree finds, or the one before: it opens at the right.
    fn find_next(&mut self, back: bool, cx: &mut Cx) {
        let found = self.found_in_tree();
        let n = found.len();
        if n == 0 { return }
        let at = self.device.and_then(|d| found.iter().position(|f| *f == d));
        let to = match (at, back) { (None, false) => 0, (None, true) => n - 1, (Some(a), false) => (a + 1) % n, (Some(a), true) => (a + n - 1) % n };
        self.open(found[to], None, cx);
        // The words that found something are kept, the last ones first, for the next time.
        let words = self.tree.filter.trim().to_string();
        self.searches.retain(|s| !s.eq_ignore_ascii_case(&words));
        self.searches.insert(0, words);
        self.searches.truncate(10);
    }
    fn found_in_tree(&self) -> Vec<i64> { self.project.as_ref().map_or(Vec::new(), |p| data::found(&p.1.rows, &self.tree.filter)) }
    /// The id the other pages know this item by.
    fn id_outside(&self, id: i64) -> i64 { self.project.as_ref().map_or(id, |p| p.1.id_outside(id)) }
    fn is_agent(&self, id: i64) -> bool { self.project.as_ref().is_some_and(|p| p.1.node(id).is_some_and(|n| n.icon == Icon::Agent)) }
    /// Open an item on another page. An agent does not stand in System Design: it has a page of its own.
    fn show_in(&self, area: &'static str, id: i64, cx: &mut Cx) {
        cx.publish(Msg::OpenItem { area: if area == "system" && self.is_agent(id) { "agents" } else { area }, id: self.id_outside(id) })
    }
    /// Open a device in System Design and ask there what to replace it with.
    fn replace_device(&self, id: i64, cx: &mut Cx) { self.show_in("system", id, cx); cx.publish(Msg::Run("system.replace".into())) }
    /// System Design with this keypad open on its tab Buttons.
    fn open_buttons(&self, id: i64, cx: &mut Cx) {
        self.show_in("system", id, cx);
        cx.publish(Msg::Other { to: "system", what: "tab", data: json!({ "id": self.id_outside(id), "tab": "buttons" }) });
    }
    fn select(&mut self, point: Option<i64>) {
        if self.point != point { self.fits.selected.clear(); self.fits.filter.clear(); self.fits_room = 0; self.fits_state = State::Any; self.fits_arc = None; self.fits_dims = None; self.enter_waits = false; self.own = false; self.by_hand = false; self.marked.clear() }
        self.point = point;
    }

    /// Every point of the project: for the Everything view and for whatever is being dragged.
    fn everything(&mut self, cx: &Cx) -> Option<Rc<Vec<Line>>> {
        let r = cx.ops.read::<AllReply>("connections", "all", json!({})).value?;
        Some(keep(&mut self.all_rows, &r, |r| all_lines(&r.points)))
    }

    /// A connection is being made or taken away: nothing else is sent until the controller has answered.
    fn linking(&self) -> bool { self.jobs.running(|t| matches!(t, Todo::Change { link: Some(_), .. })) }
    /// Join two ends. Asks only when there is something to decide or to lose.
    fn offer(&mut self, a: &End, b: &End, cx: &mut Cx) { self.offer_typed(a, b, None, cx) }
    /// `typed`: the words in the box below, when Enter there asked for it.
    fn offer_typed(&mut self, a: &End, b: &End, typed: Option<String>, cx: &mut Cx) {
        if self.linking() || locked(cx) { return }
        let ways = match fits(a, b) { Ok(w) => w, Err(why) => return kit::toast::info(cx.ctx, why) };
        // A light the module cannot carry: say why, and send nothing.
        if let Some(why) = self.refused(a, b) {
            // The line over the list below says it already when that row is the one that is marked.
            if self.fits.one().is_none_or(|k| k != a.key() && k != b.key()) || self.view == View::Map { kit::toast::warn(cx.ctx, why) }
            return
        }
        if ways.len() == 1 && a.replaces(b).is_empty() && a.doubles(b).is_empty() && a.in_use_by.is_empty() && b.in_use_by.is_empty() { return self.join(a, b, &ways[0], typed, cx) }
        self.plan = Some(Plan { a: a.clone(), b: b.clone(), way: ways[0].clone(), ways, typed });
    }
    /// What the list below says against this pair, when it is about one of the two.
    fn refused(&self, a: &End, b: &End) -> Option<String> {
        let (r, rows) = self.fits_rows.as_ref()?;
        let point = key(r.point.device_id, r.point.binding_id);
        let other = if point == a.key() { b } else if point == b.key() { a } else { return None };
        rows.iter().find(|l| l.key() == other.key()).map(|l| l.refused.clone()).filter(|w| !w.is_empty())
    }
    fn args(a: &End, b: &End, way: &str) -> Value {
        let mut v = json!({ "device": a.device, "binding": a.binding, "to_device": b.device, "to_binding": b.binding, "class": way });
        if !a.replaces(b).is_empty() || !a.in_use_by.is_empty() || !b.in_use_by.is_empty() { v["replace"] = json!(true) }
        v
    }
    fn join(&mut self, a: &End, b: &End, way: &str, typed: Option<String>, cx: &mut Cx) {
        let link = Link { a: a.clone(), b: b.clone(), cut: false, typed };
        self.go_link(format!("Connected {} to {}", self.told(a), self.told(b)), area::said("connect", &self.told(a), "", &self.told(b)), Self::connect(a, b, way), Some(link), cx);
    }
    fn connect(a: &End, b: &End, way: &str) -> Call { Call::new("connections", "connect", Self::args(a, b, way)) }
    /// The name of an end, with its room when the project has more than one device of that name.
    fn told(&self, e: &End) -> String { if self.twice(&e.name) { e.with_room() } else { e.label.clone() } }
    /// The project has more than one device of this name.
    fn twice(&self, name: &str) -> bool {
        match &self.project {
            Some(p) => p.1.rows.iter().filter(|n| n.label == name && !matches!(n.icon, Icon::Room)).count() > 1,
            None => self.all_rows.as_ref().is_some_and(|r| r.1.iter().filter(|l| l.device == name).map(|l| l.end.node).collect::<std::collections::HashSet<_>>().len() > 1),
        }
    }
    /// Where the page stands for this change: on the row of the upper list that is one of its two ends, else on the one
    /// that is selected. For an address it is the device in the list of the Network tab.
    fn stand(&self, call: &Call, link: Option<&Link>) -> Stand {
        let here = |k: i64| match self.view {
            View::Devices if !self.on_place() => self.points_rows.as_ref().is_some_and(|r| r.1.iter().any(|l| l.key() == k)),
            View::Rooms => self.rooms_rows.as_ref().is_some_and(|r| r.1.line(k).is_some()),
            _ => true,
        };
        let ends = link.map(|l| [l.a.key(), l.b.key()]);
        let of = |v: &str| call.args[v].as_i64();
        let point = if call.op.starts_with("network_") { of("device").zip(of("binding")).map(|(d, b)| key(d, b)) }
            else { ends.and_then(|e| self.point.filter(|p| e.contains(p) && here(*p)).or_else(|| e.into_iter().find(|k| here(*k)))).or(self.point) };
        Stand { view: self.view, device: self.device, point }
    }
    /// Back to where a change was made, when it is taken back or done again somewhere else on this page.
    fn go_back(&mut self, m: &Made, cx: &mut Cx) {
        let at = m.at;
        // The same list, and other words in the box: somebody is typing there.
        if self.view == at.view && self.device == at.device && !self.fits.filter.is_empty() { return }
        if (self.view, self.point) == (at.view, at.point) && (at.view != View::Devices || self.device == at.device) { return }
        match (at.view, at.point) {
            (View::Map, _) => return self.turn_to(View::Map),
            (View::Network, k) => { self.turn_to(View::Network); if let Some(k) = k { self.net.go_to(k) } return }
            (View::Rooms, _) => { self.turn_to(View::Rooms); self.select(at.point) }
            (View::All, None) => self.turn_to(View::All),
            (View::All, Some(k)) => {
                self.turn_to(View::All);
                // A filter that was set since must not hide it.
                if self.all_rows.as_ref().is_some_and(|r| r.1.iter().any(|l| l.key() == k && !(self.all_state.takes(l) && (self.all_room == 0 || l.room_id == self.all_room) && (self.all_class.is_empty() || l.end.offers.contains(&self.all_class))))) { self.all_state = State::Any; self.all_room = 0; self.all_class.clear() }
                if !self.line(k).is_some_and(|l| wires::has_words(&l, &self.all.filter)) { self.all.filter.clear() }
                self.all.select(k);
                self.select(Some(k));
            }
            (View::Devices, point) => if let Some(d) = at.device {
                if self.view != View::Devices || self.device != at.device { self.open(d, None, cx) }
                if self.on_place() {
                    self.under_of(d);
                    if let Some(k) = point { if !self.line(k).is_some_and(|l| wires::has_words(&l, &self.under.filter)) { self.under.filter.clear() } self.under.select(k) }
                    self.points_state = State::Any;
                    self.select(point)
                } else if point.is_some() { self.open(d, point, cx) }
            }
        }
        self.reveal = true;
        self.to_search |= m.typed;
        self.done_with = Some(self.fits.filter.clone());
    }
    /// The list of everything below this floor or building, empty of what was picked in another one.
    fn under_of(&mut self, id: i64) { if self.under_ids.as_ref().is_none_or(|u| u.0 != id) { self.under = Table::default(); self.under_ids = self.project.as_ref().map(|p| (id, p.1.under(id))) } }
    pub(crate) fn go(&mut self, said: String, title: String, call: Call, cx: &mut Cx) { self.go_link(said, title, call, None, cx) }
    fn go_link(&mut self, said: String, title: String, call: Call, link: Option<Link>, cx: &mut Cx) {
        if locked(cx) { return }
        let at = self.stand(&call, link.as_ref());
        if link.is_some() { if self.linking() { return } self.doing = link.clone() }
        let job = cx.run(&call.area, &call.op, call.args.clone());
        self.jobs.start(Todo::Change { said, title, again: call, link, at }, job);
    }
    /// Something was dropped on a device: one place takes it, or the user says which.
    fn offer_device(&mut self, from: &End, to: Vec<Line>, cx: &mut Cx) {
        if locked(cx) { return }
        match to.as_slice() { [] => {} [one] => { let end = one.end.clone(); self.offer(from, &end, cx) } many => self.pick = Some(Pick { device: many[0].device.clone(), from: from.clone(), to: to.clone(), words: String::new() }) }
    }

    /// Remove the connections of these rows. One goes at once and the message has the way back; several are asked about.
    fn cut(&mut self, rows: &[Line], cx: &mut Cx) {
        let pairs = cuts(rows, |n| self.twice(n));
        let Some(first) = pairs.first() else { return };
        if locked(cx) { return }
        if pairs.len() == 1 {
            let call = Call::new("connections", "disconnect", first.0.clone());
            let link = rows.iter().find_map(|l| l.end.bound.first().map(|o| Link { a: l.end.clone(), b: End { device: o.device_id, binding: o.binding_id, ..Default::default() }, cut: true, typed: None }));
            return self.go_link(format!("Disconnected {}.", first.1), format!("disconnect {}", first.1), call, link, cx);
        }
        let list = pairs.iter().take(12).map(|p| format!("\n{}", p.1)).collect::<String>();
        let more = if pairs.len() > 12 { format!("\nand {} more", pairs.len() - 12) } else { String::new() };
        let call = Call::new("connections", "disconnect_many", json!({ "points": pairs.iter().map(|p| &p.0).collect::<Vec<_>>() }));
        let text = format!("Remove these {} connections? What runs over them stops working.{list}{more}", pairs.len());
        self.ask = Some(Ask::danger("Remove the connections?", text, "Disconnect", Question::Go { title: format!("disconnect {} connections", pairs.len()), said: format!("Removed {} connections", pairs.len()), call }));
    }
    /// The next row below that is still open and of the same sort: where the next name goes. In the order that is on screen.
    fn next_open(&self) -> Option<i64> {
        let (now, rows) = (self.point?, &self.points_rows.as_ref()?.1);
        let me = rows.iter().find(|l| l.key() == now)?;
        // A room's rows are all different things: there the next one means something else.
        if me.device_icon == Icon::Room { return None }
        let v = wires::on_screen(&self.points, wires::POINTS, rows, |l| l.key() == now || (self.links || !l.internal) && self.points_state.takes(l));
        let at = v.iter().position(|l| l.key() == now)?;
        v[at + 1..].iter().find(|l| !l.bound() && l.end.in_use_by.is_empty() && l.class == me.class && l.end.output == me.end.output).map(|l| l.key())
    }
    /// Select a point of the device that is shown, with the cursor staying in the box below.
    fn step_to(&mut self, k: i64) { self.points.select(k); self.reveal = true; self.to_search = true; self.select(Some(k)) }

    /// Finished changes: say so, and remember how to take them back. The op itself says how.
    fn finish(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => {
                if matches!(todo, Todo::StopIdentify) { self.net.identify = None }
                // Asked to wait and refused (a system that is look only): the window stays, and says that it does not wait.
                if let Todo::Identify(row) = &todo && self.net.identify.is_some() { self.net.identify = Some(net::Waiting { row: row.clone(), since: None, asked: 0.0 }) }
                self.take_back = false;
                if let Todo::Change { again, .. } = &todo && again.op == "set_setup" { self.then_join = None }
                if matches!(todo, Todo::Change { link: Some(_), .. }) { self.doing = None }
                // An address that cannot be one: the question comes back with what was typed, to be put right.
                if let Todo::Change { again, .. } = &todo && again.op == "network_set" && e.code == "bad_request" && let Some((row, text)) = self.net.typed.take() { self.net.asking = Some(net::Asking::new(&row, text, Some(e.message.clone()))); continue }
                // The router wants to know who we are, or it is one that only has a web page: the page for it has all that.
                if let Todo::Lease(_) = &todo { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.leases") }) }
                cx.error(&e); continue
            } };
            match todo {
                Todo::Change { said, title, again, link, at } => {
                    // A typed address was taken: the next device without one is marked, ready for its own.
                    if again.op == "network_set" && let Some((row, _)) = self.net.typed.take() && self.view == View::Network && self.net.identify.is_none() { self.net.next_without(&row) }
                    if again.op == "network_set" { self.watch_new(&again.args, cx) }
                    // A light has its watts: what fits has to be asked again.
                    if again.op == "set_setup" { cx.ops.refresh("connections/candidates"); self.watts = Default::default() }
                    let back: Vec<Call> = v["undo"].as_array().into_iter().flatten().filter_map(|c| Some(Call::new(c["area"].as_str().unwrap_or("connections"), c["op"].as_str()?, c["args"].clone()))).collect();
                    let wanted = std::mem::take(&mut self.take_back);
                    let typed = link.as_ref().is_some_and(|l| l.typed.is_some());
                    if !back.is_empty() {
                        cx.undo.push(Step { title: title.clone(), back, again: vec![again] });
                        let made = Made { title, typed, at };
                        self.unmade.clear();
                        if wanted { cx.undo.undo(cx.ops); self.unmade.push(made) } else { self.made.push(made) }
                    }
                    let Some(link) = link.filter(|_| !wanted) else { cx.ok(said); self.done_with = Some(self.fits.filter.clone()); continue };
                    // Made with Enter: the box is empty again, every time, with the cursor in it, and the message says what the
                    // next name goes to. Only when the box still has the same words: who types on is not interrupted.
                    if !link.cut && link.typed.as_ref() == Some(&self.fits.filter) {
                        match (self.view == View::Devices).then(|| self.next_open()) {
                            Some(Some(k)) => { self.step_to(k); cx.ok(format!("{said}. Next is {}.", self.line(k).map_or(String::new(), |l| l.name))) }
                            _ => {
                                self.fits.filter.clear(); self.fits.selected.clear(); self.marked.clear(); self.by_hand = false; self.to_search = true; self.words_of = None;
                                cx.ok(said)
                            }
                        }
                    } else { cx.ok(said) }
                    self.done_with = Some(self.fits.filter.clone());
                }
                Todo::Practice(title) => self.practice = Some((title, practice_text(&v))),
                Todo::Identify(row) => self.net.identify = Some(net::Waiting { row, since: Some(cx.ctx.input(|i| i.time)), asked: 0.0 }),
                Todo::StopIdentify => self.net.identify = None,
                Todo::Lease(name) => cx.ok(if v["already"] == true { format!("The router already keeps this address for {name}.") } else { format!("The router keeps this address for {name} from now on.") }),
                Todo::Port(name, p) => if v["open"].as_array().is_some_and(|o| o.iter().any(|x| x.as_u64() == Some(p.into()))) { cx.ok(format!("{name} answers on port {p}. Control4 should find it again soon.")) } else { kit::toast::warn(cx.ctx, format!("{name} does not answer on port {p}. That part of it is off or blocked: look in its own settings, or restart it.")) },
                Todo::Scan => cx.ok("Looking on the network. What is found is added to the list."),
                Todo::Restart => cx.publish(Msg::Show("ovrc")),
                Todo::Step(Some(row)) => self.arrive(row, cx),
                Todo::Step(None) => if let Some(w) = &mut self.net.identify { w.since = None },
            }
        }
    }

    fn questions(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some((q, text)) = Ask::show(&mut self.ask, ui.ctx()) {
            match q {
                Question::Go { said, title, call } => self.go(said, title, call, cx),
                Question::Lease(name, call) => { let job = cx.run(&call.area, &call.op, call.args); self.jobs.start(Todo::Lease(name), job) }
                Question::ClearAll { network, count } => if text == count.to_string() { let what = if count == 1 { "1 address".to_string() } else { format!("{count} addresses") }; self.go(format!("Removed {what}"), format!("removal of {what}"), Call::new("connections", "network_clear_all", json!({ "network": network, "expect": count })), cx) } else { kit::toast::info(cx.ctx, format!("Nothing was removed: {count} has to be typed.")) },
            }
        }
        if let Some(p) = &mut self.plan {
            let (output, input) = if p.a.output { (&p.a, &p.b) } else { (&p.b, &p.a) };
            let old: Vec<String> = p.a.replaces(&p.b).iter().map(|(end, o)| format!("{} is connected to {} now. That connection is removed first.", end.label, o.label)).collect();
            // An output for picture or sound that already goes somewhere.
            let also = p.a.doubles(&p.b).iter().map(|o| o.label.clone()).collect::<Vec<_>>().join(", ");
            // Two points on one physical port: the controller keeps one connection on it, and the other goes.
            let shared: Vec<String> = [output, input].iter().filter(|e| !e.in_use_by.is_empty()).map(|e| format!("{} shares its port with {}, which is connected{}. Only one of them can be. That connection is removed first.", e.label, e.in_use_by.join(", "), if e.in_use_to.is_empty() { String::new() } else { format!(" to {}", e.in_use_to.join(", ")) })).collect();
            let gone = !old.is_empty() || !shared.is_empty();
            let (mut yes, mut no) = (false, false);
            // Only the cable is open: one click on it connects.
            let simple = old.is_empty() && also.is_empty() && shared.is_empty();
            let mut cable = None;
            let open = dialog::show(ui.ctx(), if simple { "Which cable?" } else if gone { "Replace a connection" } else if !also.is_empty() { "Connect it to a second input?" } else { "Connect these two" }, 470.0, |ui| {
                controls::row(ui, "Output", |ui| controls::value(ui, &output.label));
                controls::row(ui, "Input", |ui| controls::value(ui, &input.label));
                if simple { ui.add_space(4.0); ui.horizontal_wrapped(|ui| for w in &p.ways { if controls::button(ui, data::cable_icon(w), w).clicked() { cable = Some(w.clone()) } }); }
                else if p.ways.len() > 1 {
                    let all: Vec<(String, &str)> = p.ways.iter().map(|w| (w.clone(), w.as_str())).collect();
                    controls::row(ui, "Which cable", |ui| controls::choice(ui, "Which cable", &mut p.way, &all, 240.0));
                }
                for o in &old { ui.add_space(4.0); states::note(ui, Icon::Warning, o); }
                if !also.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Warning, &if old.is_empty() { format!("{} already goes to {also}. An output has one socket. Connect it to both only when the signal is split on the way.", output.label) } else { format!("{} also stays connected to {also}. Disconnect it there when the cable moves.", output.label) }); }
                for s in &shared { ui.add_space(4.0); states::note(ui, Icon::Warning, s); }
            }, |ui| {
                if !simple { yes = if gone { controls::danger(ui, Icon::None, "Replace") } else { controls::primary(ui, Icon::None, if also.is_empty() { "Connect" } else { "Connect to both" }) }.clicked(); }
                no = controls::button(ui, Icon::None, "Cancel").clicked();
            });
            if let Some(w) = cable { p.way = w; yes = true }
            if yes { if let Some(p) = self.plan.take() { self.join(&p.a, &p.b, &p.way, p.typed, cx) } } else if no || !open { self.plan = None }
        }
        if let Some(p) = &mut self.pick {
            let (mut picked, mut no) = (None, false);
            let anywhere = p.device.is_empty();
            let many = p.to.len() > 9;
            let title = if anywhere { format!("What does {} go to?", p.from.label) } else { format!("Which one on {}?", p.device) };
            let open = dialog::show(ui.ctx(), &title, 520.0, |ui| {
                if !anywhere { controls::hint(ui, &format!("{} fits more than one place.", p.from.label)); }
                let mut enter = false;
                if many {
                    let r = controls::search(ui, &mut p.words, &kit::keys::named("Type a device or room, then Enter"), 0.0);
                    if p.words.is_empty() && ui.memory(|m| m.focused().is_none()) { r.request_focus() }
                    enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                }
                let words = p.words.to_lowercase();
                let mut left: Vec<&Line> = p.to.iter().filter(|l| { let t = format!("{} {} {}", l.device, l.name, l.room).to_lowercase(); words.split_whitespace().all(|w| t.contains(w)) }).collect();
                left.sort_by_key(|l| l.used());
                if left.is_empty() { controls::hint(ui, "Nothing that fits has these words."); }
                // What is free stands on top, and the first of it is what Enter takes.
                let split = left.partition_point(|l| !l.used());
                let mut list = |ui: &mut Ui| for (i, l) in left.iter().take(200).enumerate() {
                    if i == split { ui.add_space(4.0); controls::heading(ui, "In use"); }
                    ui.horizontal(|ui| {
                        let name = if anywhere { format!("{}, {}", l.device, l.name) } else { l.name.clone() };
                        let tone = if i == 0 && split > 0 { controls::Tone::Primary } else { controls::Tone::Normal };
                        if controls::button_with(ui, if anywhere { l.device_icon } else { l.icon }, &name, tone, true, "").clicked() { picked = Some(l.end.clone()) }
                        let state = l.state();
                        controls::hint(ui, &if anywhere && l.room != l.device && !l.room.is_empty() { format!("{}. {state}", l.room) } else { state });
                    });
                };
                if many { ui.allocate_ui(egui::vec2(ui.available_width(), 380.0), |ui| kit::scroll(ui, "what fits", list)); } else { list(ui) }
                // Without a search field Enter is pressed on the window itself.
                enter |= !many && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                if enter && let Some(l) = left[..split].first() { picked = Some(l.end.clone()) }
            }, |ui| no = controls::button(ui, Icon::None, "Cancel").clicked());
            let from = p.from.clone();
            if let Some(end) = picked { self.pick = None; self.offer(&from, &end, cx) } else if no || !open { self.pick = None }
        }
        if let Some((title, text)) = &self.practice {
            let mut close = false;
            let open = dialog::show(ui.ctx(), title, 560.0, |ui| { controls::value(ui, text); ui.add_space(4.0); controls::hint(ui, "Checked against the controller. Nothing was sent."); }, |ui| close = controls::button(ui, Icon::None, "OK").clicked());
            if close || !open { self.practice = None }
        }
        self.address_window(ui, cx);
        self.identify_dialog(ui, cx);
    }

    /// Remember what was picked up, on the frame it was picked up.
    fn follow_drag(&mut self, cx: &Cx) {
        match kit::drag::held(cx.ctx) {
            Some(h) if h.kind == "connection" => if self.carried.as_ref().map(End::key) != h.ids.first().copied() { self.carried = h.ids.first().and_then(|k| self.line(*k)).map(|l| l.end) },
            Some(h) if h.kind == "item" => self.carried = None,
            _ => { self.carried = None; self.rest = None }
        }
    }
    /// May what is held be joined to this point? For a device: does it have a place for it?
    fn may(h: &Held, carried: Option<&End>, all: Option<&[Line]>, to: &End) -> Result<(), String> {
        match h.kind {
            "connection" if h.ids.len() > 1 => Err("One connection at a time".into()),
            "connection" => fits(carried.ok_or("This connection is gone")?, to).map(|_| ()),
            "item" => options(all.ok_or("Reading the connections...")?, h.ids.first().copied().unwrap_or(0), to).map(|_| ()),
            _ => Err("This is not a connection".into()),
        }
    }
    fn drop_on(&mut self, h: &Held, to: &End, all: Option<&[Line]>, cx: &mut Cx) {
        match h.kind {
            "connection" => if let Some(a) = self.carried.take() { self.offer(&a, to, cx) },
            "item" => if let Some(Ok(v)) = all.map(|a| options(a, h.ids.first().copied().unwrap_or(0), to)) { self.offer_device(to, v, cx) },
            _ => {}
        }
    }
}

/// The calls that remove the connections of these rows, each connection once: an output and
/// its input may both be selected. `twice`: the project has more than one device of this name, so its room is said.
fn cuts(rows: &[Line], twice: impl Fn(&str) -> bool) -> Vec<(Value, String)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for l in rows { for o in &l.end.bound {
        let (me, it) = ((l.end.device, l.end.binding), (o.device_id, o.binding_id));
        let input = if l.end.output { it } else { me };
        let output = if l.end.output { me } else { it };
        if seen.insert((input, output)) { out.push((json!({ "device": me.0, "binding": me.1, "from_device": it.0, "from_binding": it.1 }), format!("{} from {}", if twice(&l.end.name) { l.end.with_room() } else { l.end.label.clone() }, if twice(&o.device_name) { o.with_room() } else { o.label.clone() }))) }
    } }
    out
}
/// The answer of a practice run in words a person can check: what would be disconnected first, what would
/// be connected and as what, and what to know about it. The calls themselves stay in the op's answer.
fn practice_text(v: &Value) -> String {
    let p = &v["would_send"];
    let words = |k: &str| p[k].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
    let (output, input, class) = (p["output"].as_str().unwrap_or("The output"), p["input"].as_str().unwrap_or("the input"), p["params"]["class"].as_str().unwrap_or(""));
    let mut out: Vec<String> = words("removed").iter().map(|r| format!("First {} would be disconnected from {}.", r.split_once(" from ").map_or(&**r, |x| x.0), r.split_once(" from ").map_or("", |x| x.1))).collect();
    out.push(format!("{}{output} would be connected to {input}{}.", if out.is_empty() { "" } else { "Then " }, if class.is_empty() { String::new() } else { format!(", as {class}") }));
    out.join("\n")
}

impl Area for Page {
    fn key(&self) -> &'static str { "connections" }
    fn name(&self) -> &'static str { "Connections" }
    fn icon(&self) -> Icon { Icon::AreaConnections }
    fn order(&self) -> i32 { 20 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.finish(cx);
        self.check_new(cx);
        self.follow_undo(cx);
        self.follow_drag(cx);
        let mut view = self.view;
        if kit::tabs_with(ui, "view", &mut view, TABS) { self.turn_to(view) }
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 1)).show(ui, |ui| about(self.view).line(ui));
        match self.view { View::Devices => self.devices(ui, cx), View::Map => self.wiring(ui, cx), View::Rooms => self.room_grid(ui, cx), View::All => self.whole(ui, cx), View::Network => self.network(ui, cx) }
        self.follow_drag(cx);
        self.questions(ui, cx);
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let (net, map) = (self.view == View::Network, self.view == View::Map);
        let (point, fit) = (self.point_line(), self.fit_line().filter(|_| !map));
        let many = !net && cuts(&self.chosen(), |_| false).len() > 1;
        let bound = if net || map && self.map.on_net() { self.net.row().is_some_and(|r| r.identified) } else { self.chosen().iter().any(Line::bound) };
        let row = net && self.net.row().is_some();
        // A menu has only what this tab can do. The rest is still found by the command search.
        let edit = |c: Command, here: bool| if here { c.menu("Edit") } else { c };
        let look = look_only(cx);
        let may = |c: Command| c.only_if(!look, LOOK_ONLY);
        let ready = !net && point.is_some() && fit.as_ref().is_some_and(|f| !f.here);
        let mut v = vec![
            may(edit(Command::new("connections.connect", "Connect", Icon::Bind), !net && !map).only_if(ready, "Select a connection, and then what to connect it to")),
            may(Command::new("connections.disconnect", if net || many { "Disconnect..." } else { "Disconnect" }, Icon::Unbind).menu("Edit").key(Modifiers::NONE, Key::Delete).only_if(bound, if net { "Select a device that has an address" } else { "Select something that is connected" })),
            edit(Command::new("connections.other_end", "Go to the Other End", Icon::Jump), !net).only_if(!net && point.as_ref().is_some_and(Line::bound), "Select something that is connected"),
            may(edit(Command::new("connections.identify", "Identify...", Icon::Target), net)),
            may(edit(Command::new("connections.address", "Set address...", Icon::Edit), net).only_if(row, "Select a device under Network first")),
            Command::new("connections.find", "Find a room or device", Icon::Search).menu("Edit").key(Modifiers::COMMAND, Key::F),
        ];
        if self.view == View::Devices {
            let typed = !self.tree.filter.trim().is_empty();
            v.push(Command::new("connections.next", "Find Next", Icon::Down).menu("Edit").key(Modifiers::NONE, Key::F3).only_if(typed, "Type what to find first"));
            v.push(Command::new("connections.previous", "Find Previous", Icon::Up).menu("Edit").key(Modifiers::SHIFT, Key::F3).only_if(typed, "Type what to find first"));
        }
        if cx.settings.flag("app.debug") { v.push(edit(Command::new("connections.practice", "Show what would be sent", Icon::Eye), !net && !map).only_if(ready, "Select a connection, and then what to connect it to")) }
        if net { v.extend(self.net.clear_commands().into_iter().map(may)) }
        v.extend(shows());
        v
    }
    fn anywhere(&self) -> Vec<Command> { let mut v = shows(); v.push(Command::new("connections.identify", "Identify...", Icon::Target)); v }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id {
            "connections.connect" if self.view != View::Map => if let (Some(a), Some(b)) = (self.point_line(), self.fit_line()) { self.offer(&a.end, &b.end, cx) },
            "connections.practice" => if let (Some(a), Some(b)) = (self.point_line(), self.fit_line()) {
                match fits(&a.end, &b.end) {
                    Ok(ways) => { let mut args = Self::args(&a.end, &b.end, &ways[0]); args["dry_run"] = json!(true); let job = cx.run("connections", "connect", args); self.jobs.start(Todo::Practice(format!("Connect {}", a.end.label)), job) }
                    Err(why) => kit::toast::info(cx.ctx, why),
                }
            },
            "connections.disconnect" if self.view == View::Network => self.ask_clear(cx),
            "connections.disconnect" if self.view == View::Map => self.cut_on_map(cx),
            "connections.disconnect" => { let rows = self.chosen(); self.cut(&rows, cx) }
            "connections.other_end" => if let Some(o) = self.point_line().and_then(|l| l.end.bound.first().cloned()) { self.open(o.node_id, Some(key(o.device_id, o.binding_id)), cx) },
            "connections.identify" => self.identify_selected(cx),
            "connections.address" => self.ask_address(cx),
            "connections.clear_ip" => self.ask_clear_all("ip", cx),
            "connections.clear_zigbee" => self.ask_clear_all("zigbee", cx),
            "connections.find" => self.to_find = true,
            "connections.next" => self.find_next(false, cx),
            "connections.previous" => self.find_next(true, cx),
            "connections.clear_zwave" => self.ask_clear_all("zwave", cx),
            "connections.show_devices" => self.turn_to(View::Devices),
            "connections.show_map" => { self.turn_to(View::Map); self.map.goto = self.device }
            "connections.show_rooms" => self.turn_to(View::Rooms),
            "connections.show_all" => self.turn_to(View::All),
            "connections.show_network" => self.turn_to(View::Network),
            _ => {}
        }
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { .. }) || matches!(m, Msg::Other { to: "connections", .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            Msg::OpenItem { id, .. } => { self.turn_to(View::Devices); self.goto = Some((id, None)); cx.shared.items = vec![id] }
            // From other pages: `what` is "network" or "identify", with the item id in `data` when there is one.
            // Control/AV shows the same device when somebody goes there next.
            Msg::Other { what: "network", data, .. } => { self.turn_to(View::Network); if let Some(s) = data["sheet"].as_str().or(data.as_str()) { self.net.turn_to(s) } if let Some(id) = data["id"].as_i64() { self.goto = Some((id, None)); self.net.show(id, net::Then::Show) } }
            Msg::Other { what: "identify", data, .. } => match data["id"].as_i64() { Some(id) => { self.turn_to(View::Network); self.goto = Some((id, None)); self.net.show(id, net::Then::Identify) } None => self.identify_selected(cx) },
            _ => {}
        }
    }
    /// Whether a device answers moves by itself; the frame refreshes only what changes the project.
    fn events(&self) -> &'static [&'static str] { &["OnNetworkBindingStatusChanged", "OnNetworkBindingRegistered", "OnNetworkBindingUnregistered", "OnSDDPDevice", "OnDeviceIdentified"] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        cx.ops.refresh(if e.name.starts_with("OnSDDP") { "connections/available" } else { "connections/network" });
    }
}

/// The tabs, for the command search: under the name they have on screen.
fn shows() -> Vec<Command> {
    [("connections.show_devices", Icon::AreaConnections, 0), ("connections.show_network", Icon::Network, 1), ("connections.show_map", Icon::Compare, 2), ("connections.show_rooms", Icon::Room, 3), ("connections.show_all", Icon::List, 4)]
        .into_iter().map(|(id, icon, i): (&'static str, Icon, usize)| Command::new(id, format!("Connections: {}", TABS[i].1), icon)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_practice_run_is_told_in_plain_words() {
        let v = json!({ "dry_run": true, "would_send": { "method": "AddBinding", "params": { "idproviderdevice": 76, "class": "HDMI" }, "steps": [{ "method": "RemoveBinding" }, { "method": "AddBinding" }],
            "output": "Movie Player->HDMI Out", "input": "TV->HDMI 3", "replaces": ["Receiver->HDMI Out"], "removed": ["TV->HDMI 3 from Receiver->HDMI Out", "Controller->Serial 1 from Projector->Serial"] } });
        let t = practice_text(&v);
        assert_eq!(t, "First TV->HDMI 3 would be disconnected from Receiver->HDMI Out.\nFirst Controller->Serial 1 would be disconnected from Projector->Serial.\nThen Movie Player->HDMI Out would be connected to TV->HDMI 3, as HDMI.");
        assert!(!t.contains("Binding") && !t.contains("idprovider"), "no wire words on screen");
    }
    #[test]
    fn a_connection_selected_at_both_ends_is_cut_once() {
        let other = |d, b| data::Other { device_id: d, binding_id: b, label: format!("{d}->{b}"), ..Default::default() };
        let line = |d, b, output, o| Line { end: End { device: d, binding: b, output, bound: vec![o], label: format!("{d}->{b}"), ..Default::default() }, ..Default::default() };
        let v = cuts(&[line(1, 5, true, other(2, 6)), line(2, 6, false, other(1, 5))], |_| false);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, json!({ "device": 1, "binding": 5, "from_device": 2, "from_binding": 6 }));
    }
}
