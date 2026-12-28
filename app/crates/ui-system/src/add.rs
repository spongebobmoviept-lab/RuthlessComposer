//! The pane at the right with what can be added: locations, drivers, and what the controller
//! found on the network. Drag it into the tree, or double-click to add it where you are.
use crate::data::*;
use crate::tall::{self, Line};
use area::{Cx, LiveEvent, Value, json};
use egui::{RichText, Ui};
use kit::theme::small;
use kit::{Column, Held, Icon, Node, Size, Table, Tree, colors, controls, split, states, tabs, tree};
use std::sync::Arc;
use ui_connections::known::{Loose, Watch};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab { #[default] Places, Found, Mine, Search }
/// Where the drivers of the search come from.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum From { #[default] All, Project, Controller }
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Order { #[default] Relevance, Name, Back, New, Old, Maker, Used }
const ORDERS: &[(Order, &str)] = &[(Order::Relevance, "Relevance"), (Order::Name, "Name A-Z"), (Order::Back, "Name Z-A"), (Order::New, "New to Old"), (Order::Old, "Old to New"), (Order::Maker, "Manufacturer A-Z"), (Order::Used, "Most Used")];
#[derive(Default)]
pub struct Add {
    pub tab: Tab, places: Tree, drivers: Table, found: Table, source: From, order: Order, category: String,
    /// More to narrow the drivers by, as Composer's search has it.
    maker: String, kind: String,
    /// The folder of My Drivers that is open, empty for all of them, and the name of a new one while it is typed.
    folder: String, new_folder: Option<String>,
    /// What to narrow them by is open.
    filters: bool,
    /// The cursor goes into the search field, with its text marked. A window that has just closed still keeps the keys for a
    /// moment, so it is tried for this many frames.
    find: u8,
    /// The last frame in which the search or My Drivers was on screen.
    searching: u64,
    /// The driver file whose Info is open.
    about: Option<String>,
    /// The file My Drivers is saved to (true) or loaded from.
    list: Option<kit::Files<bool>>,
    /// What the rows stand for, so a drop can be turned back into it.
    templates: Vec<(i64, Template)>, files: Vec<Driver>, near: Vec<Found>, seen: Option<Arc<Drivers>>,
    /// The device whose identify button was pressed, by its host name, and when; the one that was told as new just before.
    pressed: Option<(String, Instant)>, first: Option<String>,
    /// Add a device when its button is pressed.
    auto: bool,
    /// Which drivers the search looks through: the ones on this computer and the controller, the online ones. Online only
    /// when the dealer asks for it.
    no_local: bool, online: bool,
    /// What was typed and since when, and what the online drivers were asked for.
    typed: Option<(String, Instant)>, ask: String, web: Vec<OnlineDriver>,
    /// What the scan of this computer and OvrC found besides, and whether a scan is asked for.
    watch: Watch, pub scan: bool,
    /// The pane is to be closed.
    pub shut: bool,
    /// Another page wants this one selected: its address.
    seek: Option<String>,
}
/// One thing to add: its icon decides where it may go.
#[derive(Clone, Debug, PartialEq)]
pub struct New { pub icon: Icon, pub name: String, area: &'static str, op: &'static str, args: Value, /** Where it stands on the network, when it was found there. */ pub at: Option<Loose> }
impl New {
    pub fn args(&self, parent: i64) -> Value { let mut a = self.args.clone(); a[if self.online() { "room" } else { "parent" }] = json!(parent); a }
    pub fn op(&self) -> &'static str { self.op }
    pub fn area(&self) -> &'static str { self.area }
    /// Its driver is not on this computer: the drivers area fetches it, puts it on the controller and adds the device.
    pub fn online(&self) -> bool { self.area == "drivers" }
    fn web(d: &OnlineDriver) -> New { New { icon: Icon::Device, name: d.name.clone(), area: "drivers", op: "add_device", args: json!({ "file": d.file, "name": d.name }), at: None } }
    pub fn place(kind: &str, name: &str) -> New { New { icon: Icon::named(kind), name: name.into(), area: "system", op: "add_location", args: json!({ "kind": kind, "name": name, "template": name }), at: None } }
    /// With a name of the user's own; it gets the picture of a template that is called the same.
    pub fn called(kind: &str, name: &str, known: &[(i64, Template)]) -> New {
        let like = known.iter().find(|(_, t)| t.kind == kind && t.name.eq_ignore_ascii_case(name)).map_or(if kind == "room" { "Room" } else { "Main" }, |(_, t)| &t.name);
        New { icon: Icon::named(kind), name: name.into(), area: "system", op: "add_location", args: json!({ "kind": kind, "name": name, "template": like }), at: None }
    }
    fn driver(file: &str, name: &str, icon: &str) -> New { New { icon: Icon::named(icon), name: name.into(), area: "system", op: "add_device", args: json!({ "driver": file, "name": name }), at: None } }
    /// It gets its address along with its driver.
    fn found(f: &Found) -> New { let mut n = New::driver(&f.driver, &found_name(f), "device"); n.args["found"] = json!(f.uuid); n }
    /// One that does not name its driver, or that only the scan or OvrC found: the driver that fits it, and its address asked
    /// for right after, already filled in. Which driver that is was looked up online too, so the drivers area adds it.
    fn matched(f: &Found, file: &str) -> New { New { icon: Icon::Device, name: found_name(f), area: "drivers", op: "add_device", args: json!({ "file": file, "name": found_name(f) }), at: Some(Loose { name: f.host.clone(), ip: f.address.clone(), uuid: f.uuid.clone(), kind: f.what.clone(), maker: f.manufacturer.clone(), model: f.model.clone(), from: if f.from.is_empty() { vec!["Control4"] } else { f.from.clone() }, ..Default::default() }) } }
}
/// The selected line: what it would add, and what is said about it.
struct Pick { new: Option<New>, title: String, about: String, there: Option<i64>, /** The driver file, for a line of the driver list. */ file: String }
/// The dealer's own short list of drivers, kept with the settings of this program.
const MY_DRIVERS: &str = "system.my_drivers";
fn my_drivers(cx: &Cx) -> Vec<String> { cx.settings.get(MY_DRIVERS).and_then(Value::as_array).map(|a| a.iter().filter_map(|f| f.as_str().map(String::from)).collect()).unwrap_or_default() }
const MY_FOLDERS: &str = "system.my_driver_folders";
/// The folders of My Drivers: name, and the driver files in it. A driver stands in one folder or in none.
type Folders = Vec<(String, Vec<String>)>;
fn my_folders(cx: &Cx) -> Folders { cx.settings.get(MY_FOLDERS).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default() }
fn folder_of<'a>(all: &'a Folders, file: &str) -> Option<&'a str> { all.iter().find(|f| f.1.iter().any(|x| x.eq_ignore_ascii_case(file))).map(|f| f.0.as_str()) }
/// `to` empty: into none.
fn into_folder(all: &mut Folders, file: &str, to: &str) { for f in all { f.1.retain(|x| !x.eq_ignore_ascii_case(file)); if f.0 == to { f.1.push(file.into()) } } }
/// The driver one place up or down among those that are shown.
fn moved(mine: &[String], shown: impl Fn(&str) -> bool, file: &str, up: bool) -> Option<Vec<String>> {
    let at = mine.iter().position(|f| f.eq_ignore_ascii_case(file))?;
    let to = if up { (0..at).rev().find(|i| shown(&mine[*i])) } else { (at + 1..mine.len()).find(|i| shown(&mine[*i])) }?;
    let mut all = mine.to_vec();
    all.swap(at, to);
    Some(all)
}
/// Double click adds. Enter does not: it was too easy to add a second one without seeing it.
fn doubled(ui: &Ui, activated: Option<i64>) -> Option<i64> { activated.filter(|_| !ui.input(|i| i.key_pressed(egui::Key::Enter))) }
/// The label of one of the choices above the list, taken away with a click.
fn worn(ui: &mut Ui, value: &mut String, said: &str) { if !value.is_empty() && controls::button_with(ui, Icon::Close, said, controls::Tone::Quiet, true, "").on_hover_text("Take this filter away").clicked() { value.clear() } }
/// The window has just got the keyboard again.
fn back(ui: &Ui) -> bool { ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)))) }
/// One driver file on each line.
fn saved(mine: &[String]) -> String { mine.iter().map(|f| format!("{f}\n")).collect() }
/// The list with what is new in the text, and how many that are. None when a line names no driver.
fn loaded(mine: &[String], text: &str) -> Option<(Vec<String>, usize)> {
    let mut all = mine.to_vec();
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    lines.peek()?;
    for f in lines {
        let low = f.to_ascii_lowercase();
        if !(low.ends_with(".c4i") || low.ends_with(".c4z")) || f.contains(['/', '\\']) { return None }
        if !all.iter().any(|m| m.eq_ignore_ascii_case(f)) { all.push(f.into()) }
    }
    let more = all.len() - mine.len();
    Some((all, more))
}
pub fn mark_all(ui: &Ui, f: &egui::Response, text: &str) {
    f.request_focus();
    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), f.id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
    st.store(ui.ctx(), f.id);
}
const TRIES: u8 = 20;
fn web_key(file: &str) -> i64 { tree::key(&("online", file.to_ascii_lowercase())) }
pub fn file_key(file: &str) -> i64 { tree::key(&file.to_ascii_lowercase()) }

impl Add {
    /// The driver search, with the cursor in its field.
    pub fn look(&mut self) { if self.tab != Tab::Mine { self.tab = Tab::Search } self.find = TRIES }
    pub fn look_for(&mut self, text: &str) { self.tab = Tab::Search; self.drivers.filter = text.into(); self.find = TRIES }
    /// Discovered, on the device with this address.
    pub fn show_found(&mut self, address: &str) { self.tab = Tab::Found; self.found.filter.clear(); self.seek = Some(address.into()) }
    pub fn turn_to(&mut self, tab: &str) { self.tab = match tab { "discovered" => Tab::Found, "my_drivers" => Tab::Mine, "search" => { self.find = TRIES; Tab::Search } _ => Tab::Places } }
    pub fn called(&self, kind: &str, name: &str) -> New { New::called(kind, name, &self.templates) }
    /// What is held, if it is something that can be added here. Drivers may also come from the
    /// Drivers page: their rows have the same numbers.
    pub fn held(&self, h: &Held) -> Vec<New> {
        h.ids.iter().filter_map(|id| match h.kind {
            "location" => self.templates.iter().find(|(k, _)| k == id).map(|(_, t)| New::place(&t.kind, &t.name)),
            "driver" => self.files.iter().find(|d| file_key(&d.file) == *id).map(|d| New::driver(&d.file, &d.name, &d.icon)).or_else(|| self.web.iter().find(|d| web_key(&d.file) == *id).map(New::web)),
            "found" => self.near.iter().find(|f| f.key() == *id && !f.driver.is_empty()).map(|f| if f.from.is_empty() { New::found(f) } else { New::matched(f, &f.driver) }),
            _ => None,
        }).collect()
    }
    /// What the controller tells about devices on the network. A pressed identify button is the notice that
    /// comes alone: a device it did not know is told as added first, and one that only says that it is
    /// still there, or has another address, is not told at all (seen on 3.4.2 and 4.3.0).
    pub fn heard(&mut self, e: &LiveEvent) {
        let who = e.data["uuid"].as_str().unwrap_or("");
        match e.name.as_str() {
            "OnPhysicalDeviceAdded" => self.first = Some(who.into()),
            "OnSDDPDeviceDiscover" => {
                let new = self.first.take().is_some_and(|f| f.ends_with(who));
                let there = match &e.data["discovered"] { Value::Bool(b) => *b, Value::Number(n) => n.as_i64() == Some(1), v => v.as_str().is_some_and(|t| t == "1" || t.eq_ignore_ascii_case("true")) };
                if there && !new { self.pressed = Some((who.into(), Instant::now())) }
            }
            _ => {}
        }
    }
    /// `where_to` says into what a thing with this icon would be added, or why it cannot.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, notice: Option<&(String, bool)>, where_to: impl Fn(Icon) -> Result<String, &'static str>) -> Vec<New> {
        let (mut out, mut pick) = (vec![], None);
        controls::pane_title(ui, "Items", |ui| if controls::icon_button(ui, Icon::Close, "Close this pane").clicked() { self.shut = true });
        if tabs(ui, "add", &mut self.tab, &[(Tab::Places, "Locations"), (Tab::Found, "Discovered"), (Tab::Mine, "My Drivers"), (Tab::Search, "Search")]) && self.tab == Tab::Search { self.find = TRIES }
        // The search is opened, or somebody comes back to it from another program: a driver file copied into the folder by hand
        // since is in the list then. Only files of this computer are looked at again.
        let now = ui.ctx().cumulative_pass_nr();
        if matches!(self.tab, Tab::Search | Tab::Mine) {
            if now.saturating_sub(self.searching) > 2 || back(ui) { cx.ops.refresh("system/drivers") }
            self.searching = now;
        }
        // Known from the start, so a driver dragged here from its own page is recognised too.
        // The controller's own list takes a moment: until it is there, what is known without it.
        let mut drivers = cx.ops.read::<Drivers>("system", "drivers", json!({}));
        let waiting = drivers.busy;
        if drivers.value.is_none() { drivers = cx.ops.read::<Drivers>("system", "drivers", json!({ "source": "here" })) }
        if let Some(d) = &drivers.value && !self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, d)) { self.files = d.drivers.clone(); self.seen = Some(d.clone()) }
        // What is selected is described below the list: the lines never move, so the second half of
        // a double click hits the same one.
        let [list, foot] = split::rows(ui, "system.add", [Size::Rest(140.0), Size::Fixed(150.0, 60.0)]);
        kit::pane(ui, list, |ui| match self.tab {
            Tab::Places => pick = self.places(ui, cx, &mut out),
            Tab::Mine | Tab::Search => if let Some(d) = drivers.show(ui, cx.ops, "Reading the drivers...") { pick = self.drivers(ui, cx, &d, waiting, &mut out) },
            Tab::Found => pick = self.found(ui, cx, &mut out),
        });
        // The messages stand to the LEFT of the Items pane, never over the list or the add buttons.
        kit::toast::beside(ui.ctx(), foot);
        kit::pane(ui, foot, |ui| {
            let new = pick.as_ref().and_then(|p| p.new.clone());
            // The two buttons stand on two lines when the pane is narrow.
            controls::padded(ui, |ui| ui.horizontal_wrapped(|ui| {
                if let Some(id) = pick.as_ref().and_then(|p| p.there) { if controls::button(ui, Icon::Jump, "Show it in the project").clicked() { cx.publish(area::Msg::OpenItem { area: "system", id }) } return }
                let (text, off) = if crate::look_only(cx) { ("Add".into(), Some(crate::LOOK_ONLY)) } else { match (&new, &pick) { (Some(n), _) => match where_to(n.icon) { Ok(place) => (format!("Add to {place}"), None), Err(why) => ("Add".into(), Some(why)) }, (None, Some(_)) => ("Add".into(), Some("It does not say which driver it needs. Pick one on the tab Search")), _ => ("Add".into(), Some("Select something in the list first")) } };
                if controls::button_with(ui, Icon::Add, &text, controls::Tone::Primary, off.is_none(), off.unwrap_or("")).clicked() { out.extend(new) }
                // The dealer's own list: one click puts a driver on it or takes it off.
                if let Some(file) = pick.as_ref().map(|p| p.file.clone()).filter(|f| !f.is_empty()) {
                    let mut mine = my_drivers(cx);
                    let on = mine.iter().any(|f| f.eq_ignore_ascii_case(&file));
                    if controls::button_with(ui, Icon::None, if on { "Remove from My Drivers" } else { "Add to My Drivers" }, controls::Tone::Quiet, true, "").clicked() {
                        if on { mine.retain(|f| !f.eq_ignore_ascii_case(&file)) } else { mine.push(file) }
                        cx.settings.set(MY_DRIVERS, json!(mine));
                    }
                }
            }));
            if let Some((text, undo)) = notice { controls::padded(ui, |ui| ui.horizontal_top(|ui| {
                Icon::Ok.show(ui);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(text.as_str()).wrap().selectable(true));
                    if *undo && controls::link(ui, "Undo").on_hover_text(kit::keys::named("Takes this back (Ctrl+Z)")).clicked() { cx.publish(area::Msg::Run("app.undo".into())) }
                });
            })); }
            kit::scroll(ui, "about", |ui| controls::padded(ui, |ui| match &pick {
                Some(p) => {
                    ui.label(RichText::new(&p.title).font(kit::theme::body_medium()).color(colors().strong));
                    ui.add(egui::Label::new(RichText::new(&p.about).font(small()).color(colors().muted)).wrap());
                }
                None => { controls::hint(ui, "Drag it into the tree, or double-click it."); }
            }));
        });
        self.info(ui, cx);
        out
    }
    /// Composer's Info... of a driver that is in no project yet: what its file says about itself.
    fn info(&mut self, ui: &Ui, cx: &mut Cx) {
        let Some(file) = self.about.clone() else { return };
        let read = cx.ops.read::<Value>("system", "driver_info", json!({ "file": file }));
        let rows: Vec<kit::Prop> = read.value.iter().flat_map(|v| {
            let d = &v["driver"];
            let kinds = d["proxies"].as_array().into_iter().flatten().filter_map(Value::as_str).map(crate::kind_name).collect::<Vec<_>>().join(", ");
            let os = d["needs_os"].as_str().filter(|o| !o.is_empty()).map(|o| format!("{o} or later")).unwrap_or_default();
            [("Driver", d["name"].as_str()), ("Manufacturer", d["manufacturer"].as_str()), ("Model", d["model"].as_str()), ("Version", d["version"].as_str()), ("Creator", d["creator"].as_str()), ("Last changed", d["modified"].as_str()), ("Category", d["category"].as_str()), ("Device Type", Some(kinds.as_str())), ("Made for OS", Some(os.as_str())), ("File", Some(file.as_str()))].into_iter().filter_map(|(l, t)| Some(kit::Prop::read(l, t.filter(|t| !t.is_empty())?))).collect::<Vec<_>>()
        }).collect();
        let mut no = false;
        let open = kit::dialog::show(ui.ctx(), "Driver Information", 460.0, |ui| match &read.error {
            Some(e) if rows.is_empty() => states::note(ui, Icon::Warning, &e.message),
            _ if rows.is_empty() => states::busy(ui),
            _ => { kit::Props::default().show(ui, "driver file", &rows); }
        }, |ui| {
            if controls::button(ui, Icon::None, "Close").clicked() { no = true }
            if controls::button(ui, Icon::Copy, "Copy as text").clicked() { ui.ctx().copy_text(crate::detail::as_text(&rows)); cx.ok("Copied") }
        });
        if no || !open { self.about = None }
    }
    fn places(&mut self, ui: &mut Ui, cx: &Cx, out: &mut Vec<New>) -> Option<Pick> {
        let t = cx.ops.read::<Templates>("system", "templates", json!({})).show(ui, cx.ops, "Reading...")?;
        if self.templates.is_empty() {
            self.templates = t.groups.iter().flat_map(|g| &g.templates).map(|t| (tree::key(&(&t.kind, &t.name)), t.clone())).collect();
            self.places.open = t.groups.iter().map(|g| tree::key(&g.kind)).collect();
        }
        let rows: Vec<Node> = t.groups.iter().flat_map(|g| {
            let icon = Icon::named(&g.kind);
            std::iter::once(Node::new(tree::key(&g.kind), 0, g.label.clone(), Icon::Folder)).chain(g.templates.iter().map(move |t| Node::new(tree::key(&(&t.kind, &t.name)), 1, t.name.clone(), icon)))
        }).collect();
        let o = self.places.view(&rows).drag("location").accept(|_, _| Err("Put it into the tree at the left".into())).single().show(ui);
        let of = |id: i64| self.templates.iter().find(|(k, _)| *k == id).map(|(_, t)| New::place(&t.kind, &t.name));
        out.extend(doubled(ui, o.activated).and_then(of));
        self.places.one().and_then(of).map(|n| Pick { title: n.name.clone(), about: "It gets this name. Change it at any time with F2.".into(), new: Some(n), there: None, file: String::new() })
    }
    fn drivers(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Drivers, waiting: bool, out: &mut Vec<New>) -> Option<Pick> {
        let mine = my_drivers(cx);
        let own = self.tab == Tab::Mine;
        let folders = my_folders(cx);
        if !folders.iter().any(|f| f.0 == self.folder) { self.folder.clear() }
        let folder = self.folder.clone();
        let here = |file: &str| folder.is_empty() || folder_of(&folders, file) == Some(folder.as_str());
        let from = |d: &&Driver| if own { mine.iter().any(|f| f.eq_ignore_ascii_case(&d.file)) && here(&d.file) } else { match self.source { From::All => true, From::Project => d.in_project, From::Controller => d.on_controller } };
        let all: Vec<&Driver> = d.drivers.iter().filter(from).collect();
        // Manufacturer and type: only those that are among what is listed now.
        let distinct = |of: &dyn Fn(&Driver) -> String| { let mut v: Vec<String> = all.iter().filter(|d| self.category.is_empty() || d.category == self.category).map(|d| of(d)).filter(|v| !v.is_empty()).collect(); v.sort_by_key(|v| v.to_lowercase()); v.dedup(); v };
        let (makers, kinds) = (distinct(&|d| d.manufacturer.clone()), distinct(&|d| d.proxies.first().map(|p| crate::kind_name(p)).unwrap_or_default()));
        let on = !(self.category.is_empty() && self.maker.is_empty() && self.kind.is_empty());
        let mut field = None;
        controls::toolbar(ui, |ui| { ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if controls::icon_toggle(ui, Icon::Filter, "Filter", on || self.filters).clicked() { self.filters = !self.filters }
            // The number of the field after it stays the same either way: another one would take the cursor out of it.
            if waiting { states::busy(ui) } else { ui.skip_ahead_auto_ids(1) }
            field = Some(controls::search(ui, &mut self.drivers.filter, "Search drivers by name, maker or model", 0.0));
        }); });
        if let Some(f) = field && self.find > 0 {
            self.find = if f.has_focus() { 0 } else { self.find - 1 };
            if self.find > 0 { mark_all(ui, &f, &self.drivers.filter); ui.ctx().request_repaint() }
        }
        if !own { controls::toolbar(ui, |ui| { controls::segments(ui, &mut self.source, &[(From::All, "All"), (From::Project, "In this project"), (From::Controller, "On the controller")]); }) }
        // Composer's folders of drivers: a category is chosen without opening the filter.
        if !own { controls::toolbar(ui, |ui| {
            let mut lines = vec![kit::Item::new(-1, "All categories", "", Icon::None)];
            lines.extend(d.categories.iter().enumerate().map(|(i, v)| kit::Item::new(i as i64, v, "", Icon::Folder)));
            let mut now = Some(d.categories.iter().position(|v| *v == self.category).map_or(-1, |i| i as i64));
            if crate::detail::pick(ui, "Category", &mut now, &lines, "All categories", 0.0) { self.category = now.and_then(|i| d.categories.get(usize::try_from(i).ok()?)).cloned().unwrap_or_default() }
        }) }
        if !own { controls::toolbar(ui, |ui| {
            let mut local = !self.no_local;
            if ui.checkbox(&mut local, "Local").on_hover_text("The drivers on this computer and on the controller").changed() { self.no_local = !local }
            ui.checkbox(&mut self.online, "Online").on_hover_text("The online driver database too. It is asked when you stop typing.");
        }) }
        let (local, web) = (own || !self.no_local, !own && self.online);
        // It stands in the pane and not in a window of its own: the lists to pick from would close that.
        if self.filters { controls::padded(ui, |ui| {
            // A long list is searched by typing in its picker.
            for (title, hint, value, list) in [("Manufacturer", "All", &mut self.maker, &makers), ("Device Type", "All", &mut self.kind, &kinds)] {
                let mut lines = vec![kit::Item::new(-1, hint, "", Icon::None)];
                lines.extend(list.iter().enumerate().map(|(i, v)| kit::Item::new(i as i64, v, "", Icon::None)));
                let mut now = Some(list.iter().position(|v| v == value).map_or(-1, |i| i as i64));
                ui.label(title);
                if crate::detail::pick(ui, title, &mut now, &lines, hint, 0.0) { *value = now.and_then(|i| list.get(usize::try_from(i).ok()?)).cloned().unwrap_or_default() }
            }
            ui.label("Sort");
            let lines: Vec<_> = ORDERS.iter().enumerate().map(|(i, o)| kit::Item::new(i as i64, o.1, "", Icon::None)).collect();
            let mut now = ORDERS.iter().position(|o| o.0 == self.order).map(|i| i as i64);
            if crate::detail::pick(ui, "Sort", &mut now, &lines, "Relevance", 0.0) && let Some(o) = now.and_then(|i| ORDERS.get(i as usize)) { self.order = o.0 }
            ui.add_space(6.0);
            if controls::button_with(ui, Icon::Close, "Clear All Filters", controls::Tone::Normal, on, "No filter is on").clicked() { self.category.clear(); self.maker.clear(); self.kind.clear() }
        }); }
        // A filter that is on is seen, and gone with one click.
        if !self.filters && !(self.maker.is_empty() && self.kind.is_empty()) { controls::padded(ui, |ui| ui.horizontal_wrapped(|ui| {
            let (maker, kind) = (self.maker.clone(), self.kind.clone());
            worn(ui, &mut self.maker, &maker); worn(ui, &mut self.kind, &kind);
        })); }
        let rows: Vec<&Driver> = all.into_iter().filter(|d| (self.category.is_empty() || d.category == self.category) && (self.maker.is_empty() || d.manufacturer == self.maker) && (self.kind.is_empty() || d.proxies.first().is_some_and(|p| crate::kind_name(p) == self.kind))).collect();
        if own {
            // Composer's Save List and Load List, for another computer or another dealer.
            controls::toolbar(ui, |ui| {
                if controls::button_with(ui, Icon::None, "Save List...", controls::Tone::Quiet, !mine.is_empty(), "There is nothing in it yet").clicked() { self.list = Some(kit::Files::save("Save My Drivers", "My Drivers.txt", true).kind("List of drivers", &["txt"])) }
                if controls::button_with(ui, Icon::None, "Load List...", controls::Tone::Quiet, true, "").on_hover_text("Adds the drivers of a saved list to these").clicked() { self.list = Some(kit::Files::open("Load a list of drivers", "Load", false).kind("List of drivers", &["txt"])) }
            });
            controls::toolbar(ui, |ui| if let Some(mut name) = self.new_folder.take() {
                let f = controls::named(controls::field(ui, &mut name, "Name of the folder", 150.0), "Name of the folder");
                if !f.has_focus() && !f.lost_focus() { f.request_focus() }
                let clean = name.trim().to_string();
                let taken = folders.iter().any(|f| f.0.eq_ignore_ascii_case(&clean));
                let yes = controls::button_with(ui, Icon::None, "Create", controls::Tone::Primary, !clean.is_empty() && !taken, if taken { "There is a folder with this name" } else { "Type a name first" }).clicked() || f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !clean.is_empty() && !taken;
                let no = controls::button_with(ui, Icon::None, "Cancel", controls::Tone::Quiet, true, "").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                if yes { let mut all = folders.clone(); all.push((clean.clone(), vec![])); cx.settings.set(MY_FOLDERS, json!(all)); self.folder = clean; } else if !no { self.new_folder = Some(name) }
            } else {
                if !folders.is_empty() {
                    let mut all = vec![(String::new(), "All Folders")]; all.extend(folders.iter().map(|f| (f.0.clone(), f.0.as_str())));
                    controls::choice(ui, "Folder", &mut self.folder, &all, 130.0);
                }
                if controls::button_with(ui, Icon::None, "New Folder...", controls::Tone::Quiet, true, "").clicked() { self.new_folder = Some(String::new()) }
                if !folder.is_empty() && controls::icon_button(ui, Icon::Delete, "Delete this folder. The drivers in it stay in My Drivers").clicked() { let mut all = folders.clone(); all.retain(|f| f.0 != folder); cx.settings.set(MY_FOLDERS, json!(all)); }
            });
            if let Some((save, paths)) = kit::Files::show(&mut self.list, ui.ctx()) && let Some(p) = paths.first() {
                if save { match std::fs::write(p, saved(&mine)) { Ok(()) => cx.ok(format!("Saved {} drivers", mine.len())), Err(e) => kit::toast::error(cx.ctx, format!("The list was not saved: {e}")) } }
                else { match std::fs::read_to_string(p).map(|t| loaded(&mine, &t)) {
                    Ok(Some((all, more))) => { cx.settings.set(MY_DRIVERS, json!(all)); cx.ok(if more == 0 { "Everything in this list is in My Drivers already".to_string() } else { format!("{more} added to My Drivers") }) }
                    Ok(None) => kit::toast::error(cx.ctx, "This file is no list of drivers. Choose one that was made with Save List."),
                    Err(e) => kit::toast::error(cx.ctx, format!("The list could not be read: {e}")),
                } }
            }
        }
        if own && mine.is_empty() { states::note(ui, Icon::Info, "No drivers here yet. In Search, right-click a driver and choose Add to My Drivers.");
            controls::hint(ui, "  Or look through all drivers:");
            kit::scroll(ui, "categories", |ui| controls::padded(ui, |ui| for v in &d.categories {
                let n = d.drivers.iter().filter(|d| d.category == *v).count();
                if n > 0 { ui.horizontal(|ui| { Icon::Folder.show(ui); if controls::link(ui, v).on_hover_text("Shows them in Search").clicked() { (self.tab, self.find) = (Tab::Search, TRIES); (self.category, self.source) = (v.clone(), From::All); self.maker.clear(); self.kind.clear(); self.drivers.filter.clear() } controls::hint(ui, &n.to_string()); }); }
            }));
            return None
        }
        let bare = own && !folder.is_empty() && !mine.iter().any(|f| here(f));
        if bare { states::note(ui, Icon::Info, "This folder is empty. In All Folders, right-click a driver and choose Move to Folder.") }
        if !own && self.source == From::Controller && let Some(why) = &d.controller_error { states::note(ui, Icon::Info, why); }
        let text = self.drivers.filter.trim().to_string();
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
        let find = |d: &Driver| format!("{} {} {} {} {} {}", d.name, d.manufacturer, d.model, d.file, d.category, d.proxies.first().map(|p| crate::kind_name(p)).unwrap_or_default());
        // The online drivers are asked for what stands there when the typing stops, or at once with the link below.
        self.web.clear();
        let mut asked = None;
        if web && text.chars().count() > 1 {
            if self.typed.as_ref().is_none_or(|t| t.0 != text) { self.typed = Some((text.clone(), Instant::now())) }
            let rest = Duration::from_millis(700).saturating_sub(self.typed.as_ref().map_or(Duration::ZERO, |t| t.1.elapsed()));
            if self.ask != text { if rest.is_zero() { self.ask = text.clone() } else { ui.ctx().request_repaint_after(rest) } }
            if self.ask == text { asked = Some(cx.ops.read::<Online>("drivers", "online_search", json!({ "q": text, "agents": false }))) }
        }
        if let Some(a) = &asked {
            controls::padded(ui, |ui| match (&a.value, &a.error) {
                (Some(v), _) if v.results.is_empty() => { controls::hint(ui, &format!("No online driver matches \"{text}\"")); }
                (Some(_), _) => {}
                (None, Some(e)) => {
                    states::note(ui, Icon::Info, if e.code == "offline" { "There is no internet, so the online drivers were not searched." } else { &e.message });
                    if controls::link(ui, "Try again").clicked() { cx.ops.refresh("drivers/online_search") }
                }
                _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Searching the online drivers..."); }); }
            });
            // One that is here already is listed as such, and not a second time.
            self.web = a.value.iter().flat_map(|v| &v.results).filter(|r| !local || !d.drivers.iter().any(|d| d.file.eq_ignore_ascii_case(&r.file))).cloned().collect();
        }
        if local && !bare && !text.is_empty() && !rows.iter().any(|d| { let t = find(d).to_lowercase(); words.iter().all(|w| t.contains(w)) }) {
            controls::padded(ui, |ui| {
                controls::hint(ui, &format!("No driver on this computer or the controller matches \"{text}\""));
                if !web && !own && controls::link(ui, &format!("Search online for \"{text}\"")).clicked() { self.online = true; self.ask = text.clone() }
                if controls::link(ui, "Pick a driver file...").on_hover_text("Opens the Drivers page").clicked() { cx.publish(area::Msg::Show("drivers")); cx.publish(area::Msg::Run("drivers.import".into())) }
                if (on || !own && self.source != From::All) && controls::link(ui, "Clear the filters").clicked() { self.category.clear(); self.maker.clear(); self.kind.clear(); self.source = From::All }
            });
        }
        let mut rows: Vec<&Driver> = rows.into_iter().filter(|_| local).filter(|d| { let t = find(d).to_lowercase(); words.iter().all(|w| t.contains(w)) }).collect();
        match self.order {
            Order::Name => {}
            // The dealer's own order, until something is searched for.
            Order::Relevance if words.is_empty() => if own { rows.sort_by_key(|d| mine.iter().position(|f| f.eq_ignore_ascii_case(&d.file))) },
            Order::Relevance => rows.sort_by_cached_key(|d| d.rank(&text)),
            Order::Back => rows.reverse(),
            // Without a date it is neither new nor old: last both ways.
            Order::New => rows.sort_by_key(|d| std::cmp::Reverse(d.day())),
            Order::Old => rows.sort_by_key(|d| d.day().unwrap_or(i64::MAX)),
            Order::Maker => rows.sort_by_key(|d| (d.manufacturer.is_empty(), d.manufacturer.to_lowercase())), Order::Used => rows.sort_by_key(|d| std::cmp::Reverse(d.used)) }
        // What nothing comes of stands last, whatever the order.
        rows.sort_by_key(|d| d.placeholder || !d.no_device.is_empty());
        let mut lines: Vec<Line> = rows.iter().map(|d| Line {
            dim: d.placeholder || !d.no_device.is_empty(),
            id: file_key(&d.file), name: d.name.clone(), icon: Icon::named(&d.icon), right: if d.used > 0 { format!("Used {}", d.used) } else { String::new() },
            below: [if !d.no_device.is_empty() { PART.into() } else if d.placeholder { PLACEHOLDER.into() } else if d.app() { APP.into() } else { String::new() }, if d.general() { GENERAL.into() } else { d.manufacturer.clone() }, d.model.clone(), if d.version.is_empty() { String::new() } else { format!("version {}", d.version) }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "),
        }).collect();
        lines.extend(self.web.iter().map(|d| Line {
            id: web_key(&d.file), name: d.name.clone(), icon: Icon::Download, right: String::new(), dim: false,
            below: ["Online", &d.manufacturer, &d.model].into_iter().filter(|t| !t.is_empty()).map(String::from).chain((!d.version.is_empty()).then(|| format!("version {}", d.version))).collect::<Vec<_>>().join(", "),
        }));
        let (mut chosen, mut put, mut ask) = (None, None, None);
        let twice = tall::show(ui, &mut self.drivers, &lines, "driver", if d.total == 0 { "There are no driver files here" } else if text.is_empty() && web { "Type what to look for" } else if text.is_empty() { "No driver matches" } else { "" }, |ui, id| {
            use kit::menu::item;
            if item(ui, Icon::Add, "Add to the project", "").clicked() { chosen = Some((Do::Add, id)) }
            let Some(d) = rows.iter().find(|d| file_key(&d.file) == id) else { return };
            kit::menu::separator(ui);
            let at = mine.iter().position(|f| f.eq_ignore_ascii_case(&d.file));
            if item(ui, Icon::None, if at.is_some() { "Remove from My Drivers" } else { "Add to My Drivers" }, "").clicked() { chosen = Some((Do::Mine, id)) }
            if own && at.is_some() {
                if !folders.is_empty() { kit::menu::sub(ui, "Move to Folder", |ui| {
                    let now = folder_of(&folders, &d.file).unwrap_or("");
                    for (to, name) in std::iter::once(("", "No Folder")).chain(folders.iter().map(|f| (f.0.as_str(), f.0.as_str()))) { if kit::menu::item_with(ui, Icon::None, name, "", Some(now == to), "").clicked() { put = Some((d.file.clone(), to.to_string())) } }
                }) }
                if moved(&mine, here, &d.file, true).is_some() && item(ui, Icon::Up, "Move Up", "").clicked() { chosen = Some((Do::Up, id)) }
                if moved(&mine, here, &d.file, false).is_some() && item(ui, Icon::Down, "Move Down", "").clicked() { chosen = Some((Do::Down, id)) }
            }
            kit::menu::separator(ui);
            if item(ui, Icon::Info, "Info...", "").clicked() { ask = Some(d.file.clone()) }
            if item(ui, Icon::Copy, "Copy the file name", "").clicked() { ui.ctx().copy_text(d.file.clone()) }
        });
        let of = |id: i64| rows.iter().find(|d| file_key(&d.file) == id);
        let net = |id: i64| self.web.iter().find(|d| web_key(&d.file) == id);
        out.extend(twice.and_then(|id| of(id).map(|d| New::driver(&d.file, &d.name, &d.icon)).or_else(|| net(id).map(New::web))));
        if ask.is_some() { self.about = ask }
        if let Some((file, to)) = put { let mut all = folders.clone(); into_folder(&mut all, &file, &to); cx.settings.set(MY_FOLDERS, json!(all)); }
        if let Some((what, id)) = chosen {
            if what == Do::Add { out.extend(of(id).map(|d| New::driver(&d.file, &d.name, &d.icon)).or_else(|| net(id).map(New::web))) }
            else if let Some(d) = of(id) {
                let mut mine = mine.clone();
                match (what, mine.iter().position(|f| f.eq_ignore_ascii_case(&d.file))) {
                    (Do::Mine, Some(at)) => { mine.remove(at); }
                    (Do::Up | Do::Down, _) => if let Some(all) = moved(&mine, here, &d.file, what == Do::Up) { mine = all },
                    (Do::Mine, None) => mine.push(d.file.clone()),
                    _ => {}
                }
                cx.settings.set(MY_DRIVERS, json!(mine));
            }
        }
        if let Some(d) = self.drivers.one().and_then(net) {
            let version = if d.version.is_empty() { "Version unknown".into() } else { format!("Version {}", d.version) };
            let about = format!("{} {}\n{}\n{version}. Online: it is fetched when you add it.{}", d.manufacturer, d.model, d.file, d.notes.first().map(|n| format!("\n{n}")).unwrap_or_default());
            return Some(Pick { new: Some(New::web(d)), title: d.name.clone(), about, there: None, file: String::new() })
        }
        self.drivers.one().and_then(of).map(|d| {
            let used = match (d.used, d.in_library && !d.on_controller) { (0, true) => "On this computer; copied to the controller when it is added".into(), (0, false) => "On the controller".into(), (1, _) => "Used once in this project".into(), (n, _) => format!("Used {n} times in this project") };
            // The controller's own list does not say for which version a driver is made. Its file does.
            let asked = if d.on_controller && !d.in_project && !d.in_library { cx.ops.read::<DriverInfo>("system", "driver_info", json!({ "file": d.file })).value } else { None };
            let os = asked.as_ref().map_or(&d.needs_os, |a| &a.driver.needs_os);
            let old = if os.is_empty() { String::new() } else { format!("Made for OS {os} or later. This controller has an older one.\n") };
            let version = if d.version.is_empty() { "Version unknown".into() } else { format!("Version {}", d.version) };
            Pick { new: Some(New::driver(&d.file, &d.name, &d.icon)), title: d.name.clone(), about: format!("{old}{} {}\n{}\n{version}. {used}", d.manufacturer, d.model, d.file), there: None, file: d.file.clone() }
        })
    }
    fn found(&mut self, ui: &mut Ui, cx: &Cx, out: &mut Vec<New>) -> Option<Pick> {
        let knows = self.watch.read(cx);
        crate::about::line(ui, &crate::about::FOUND);
        controls::toolbar(ui, |ui| {
            ui.checkbox(&mut self.auto, "Auto add identified devices").on_hover_text("Press the identify button on the device itself: it is added to the room that is selected in the tree. The first press may only bring it into this list.");
            let on = knows.scanning();
            if controls::named(controls::button_with(ui, Icon::Search, if on { "Scanning..." } else { "Scan" }, controls::Tone::Quiet, !on, "The scan is running"), "Scan the network").on_hover_text("This computer looks for every device on the network, also for those that do not announce themselves to Control4. They are added to this list.").clicked() { self.scan = true }
        });
        let d = cx.ops.read::<Discovered>("system", "discovered", json!({})).show(ui, cx.ops, "Asking the controller...")?;
        self.near = d.devices.clone();
        // The button of one was pressed: here it is. What was pressed while nobody looked does not count.
        if let Some((host, _)) = self.pressed.take_if(|(h, at)| at.elapsed() > Duration::from_secs(8) || self.near.iter().any(|f| f.host == *h)) && let Some(f) = self.near.iter().find(|f| f.host == host) {
            self.found.select(f.key());
            if self.auto && f.device_id.is_none() && !f.driver.is_empty() { out.push(New::found(f)) }
        }
        let more: Vec<Found> = knows.loose().iter().filter(|l| !l.ip.is_empty() && !self.near.iter().any(|f| f.address == l.ip)).map(|l| Found { host: l.name.clone(), address: l.ip.clone(), manufacturer: l.maker.clone(), model: l.model.clone(), driver: l.driver.clone(), from: l.from.clone(), ..Default::default() }).collect();
        self.near.extend(more);
        if self.near.is_empty() { states::empty(ui, Icon::Network, "Nothing found", "The controller has not found devices that announce themselves on the network. Press Scan: this computer looks for all others."); return None }
        if let Some(f) = self.seek.as_ref().and_then(|a| self.near.iter().find(|f| f.address == *a)) { self.found.select(f.key()); self.seek = None }
        let rows = &self.near;
        const COLS: &[Column] = &[Column::new("what", "Device", 110.0).grow(), Column::new("maker", "Manufacturer", 80.0), Column::new("in", "Project", 50.0), Column::new("from", "Source", 60.0)];
        let o = self.found.view(COLS, rows.len(), |r| rows[r].key()).drag("found").single()
            .text(|r, c| match c { 0 => found_name(&rows[r]).into(), 1 => rows[r].manufacturer.as_str().into(), 2 => if rows[r].device_id.is_some() { "Yes" } else { "" }.into(), _ => rows[r].source(knows.also(&rows[r].address)).into() }).icon(|_| (Icon::Network, None)).show(ui);
        let of = |id: i64| rows.iter().find(|f| f.key() == id);
        let one = self.found.one().and_then(of);
        // One that does not name its driver: which one fits, by its type, its maker and its model.
        let asked = one.filter(|f| f.driver.is_empty() && f.device_id.is_none() && !(f.what.is_empty() && f.model.is_empty() && f.manufacturer.is_empty()));
        let fits = asked.map(|f| cx.ops.read::<Value>("drivers", "match_driver", json!({ "type": f.what, "model": f.model, "manufacturer": f.manufacturer })));
        let (file, how) = fits.as_ref().and_then(|r| r.value.as_ref()).map(|v| (v["file"].as_str().unwrap_or("").to_string(), v["how"].as_str().unwrap_or("").to_string())).unwrap_or_default();
        let new = |f: &Found| if f.driver.is_empty() { (!file.is_empty()).then(|| New::matched(f, &file)) } else if f.from.is_empty() { Some(New::found(f)) } else { Some(New::matched(f, &f.driver)) };
        out.extend(doubled(ui, o.activated).and_then(of).filter(|f| f.device_id.is_none()).and_then(new));
        one.map(|f| Pick {
            new: new(f), title: found_name(f), there: f.device_id, file: String::new(),
            about: format!("{} {}\n{}\nDriver: {}\nType: {}{}", f.manufacturer, f.model, [&f.host, &f.address].into_iter().filter(|t| !t.is_empty()).map(String::as_str).collect::<Vec<_>>().join(", "),
                if !f.driver.is_empty() { f.driver.clone() } else if !file.is_empty() { format!("it does not name one. {file} fits{}", if how.is_empty() { String::new() } else { format!(" ({how})") }) } else if fits.as_ref().is_some_and(|r| r.value.is_none() && r.error.is_none()) { "looking for one that fits...".into() } else { "it does not name one".into() },
                if f.what.is_empty() { &f.kind } else { &f.what }, match f.source(knows.also(&f.address)) { s if s == "Control4" => String::new(), s => format!("\nFound by: {s}") }),
        })
    }
}
const PART: &str = "Part of a device only, its driver brings it along";
const PLACEHOLDER: &str = "No connections, a placeholder only";
const APP: &str = "App button only, it needs a streaming player";
const GENERAL: &str = "General driver, for no certain product";
/// What was chosen in the menu of a driver.
#[derive(Clone, Copy, PartialEq)]
enum Do { Add, Mine, Up, Down }
fn found_name(f: &Found) -> String { if !f.model.is_empty() { f.model.clone() } else if !f.what.is_empty() { f.what.clone() } else { f.host.clone() } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_list_of_drivers_goes_to_another_computer() {
        let mine = vec!["tv.c4i".to_string(), "keypad.c4z".into()];
        assert_eq!(loaded(&["Keypad.c4z".into()], &saved(&mine)), Some((vec!["Keypad.c4z".into(), "tv.c4i".into()], 1)), "nothing that is there goes, nothing comes twice");
        assert_eq!(loaded(&mine, "shopping: milk"), None);
        assert_eq!(loaded(&mine, " \n"), None);
        // Folders: a driver stands in one, and moves among those that are shown.
        let mut f: Folders = vec![("TVs".into(), vec![]), ("Rack".into(), vec!["amp.c4i".into()])];
        into_folder(&mut f, "tv.c4i", "TVs"); into_folder(&mut f, "amp.c4i", "TVs");
        assert_eq!(f, [("TVs".to_string(), vec!["tv.c4i".to_string(), "amp.c4i".into()]), ("Rack".into(), vec![])]);
        into_folder(&mut f, "TV.c4i", "");
        assert_eq!((folder_of(&f, "tv.c4i"), folder_of(&f, "AMP.c4i")), (None, Some("TVs")));
        let all = ["a.c4i", "b.c4i", "c.c4i"].map(String::from);
        assert_eq!(moved(&all, |x| x != "b.c4i", "c.c4i", true).unwrap(), ["c.c4i", "b.c4i", "a.c4i"]);
        assert!(moved(&all, |_| true, "a.c4i", true).is_none());
    }
}
