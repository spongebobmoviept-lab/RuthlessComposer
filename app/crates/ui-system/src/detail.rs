//! The selected item: its head, and tabs with everything that can be read or changed about it.
//! Drawing only returns what the user wants; the area does it.
use crate::data::*;
use crate::{lists, pages, place};
use area::{Call, Cx, Value, json};
use egui::{Align, FontId, Layout, RichText, Ui, vec2};
use kit::props::Kind;
use kit::theme::{medium, parse_hex, semibold, small, to_hex};
use kit::{Icon, Prop, Props, colors, controls, pickers, sizes, states, tabs};
use std::collections::HashMap;
use ui_connections::known::{self, Do, One, Watch};

/// One setting to change. The answer of the op says how to take it back.
pub struct Edit { pub op: &'static str, pub key: String, pub label: String, pub args: Value }
/// What the user wants done. The area does it.
pub enum Want {
    /// Restart this controller.
    Restart,
    Edit(Edit),
    /// Anything else: (op, arguments, what to say when it worked).
    Do(&'static str, Value, String),
    /// A change of several things at once: (op, arguments, its label). The answer lists what could not be done.
    Many(&'static str, Value, String),
    /// Give devices what the project gives to new ones.
    Defaults(std::collections::BTreeSet<i64>),
    /// Pick what a setting of the driver holds (devices, a variable): its place in `properties`.
    Choose(usize),
    /// An action of the driver, which may ask for values first.
    Press(usize),
    Open(i64),
    /// Open the window that works this device.
    Control(i64),
    Rename,
    Apply,
    CopyMenus(Vec<String>),
    AddPreset, RemovePreset(i64, String),
    /// Choose the lights of a load group.
    Group,
    AddButton(i64), RemoveButton(Option<i64>, String),
    Script { device: i64, event: i64, title: String },
    Lua(String),
    /// Connect or disconnect something: (op, arguments, what to say).
    Link(&'static str, Value, String),
    /// Show this item in Connections.
    Connections,
    /// Show another item in Connections.
    Wire(i64), /** Connections waits for the device to identify itself. */ Identify,
    /// Show an agent, by its item: the lighting scenes are in one.
    /// An agent, and which of its connections: a button of one lighting scene.
    Agent(i64, i64),
    /// Open a page of Tools.
    Tools(&'static str),
    /// Ask OvrC to change something of the house: it asks once more, on its own page.
    Ovrc(&'static str, Value),
    /// Something another area does: the call, its name in the undo list, what to say when it worked.
    Run(Call, String, String),
    /// A button beside a device on the network.
    Known(Do),
    /// The driver of this item has a newer version: update it there.
    Update(String),
}
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tab { /** The one that stands first for this kind of item. */ #[default] First, Settings, Information, Lighting, Networks, Engraving, Av, Menus, Group, Zones, Screens, Week, /** Work it by hand; of a camera its live picture. */ Control, Shown, Advanced }
/// The three views of the middle pane, as in Composer.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum View { #[default] Properties, Summary, List }
/// What stands under Advanced.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum More { #[default] Actions, Lua, Docs }

#[derive(Default)]
pub struct Detail {
    pub tab: Tab, pub view: View, pub more: More, /** One for each part of the page: a grid forgets why it refused a value when it is shown other settings. */ grids: HashMap<egui::Id, Props>,
    /// Nothing here can be changed: the system is marked look only.
    look: bool,
    /// List View shows what is engraved in this place.
    sheet: bool,
    /// The device that is known to have no network address, so there is nothing to identify.
    pub no_address: Option<i64>,
    /// The controls of a device: its window and its tab.
    pub control: ui_media::Control,
    /// The line of the list that is worked, since when, and whether it was brought into sight.
    chosen: Option<(i64, f64, bool)>,
    /// Another page sent the person here to type this setting: the cursor goes into it once it is on screen.
    pub type_in: Option<String>,
    errors: HashMap<String, String>, /** The settings that are on the page, each with a place for its error. */ drawn: std::collections::HashSet<String>, pub pages: pages::Pages, lists: lists::Lists, plates: crate::engraving::Plates,
    place: place::Placing,
    /// What Control4, the scan of this computer and OvrC know about the devices on the network.
    pub watch: Watch,
    /// Drivers that take far too much memory, by device, with the sentence about it.
    pub leaks: HashMap<i64, String>,
    /// Driver pictures by item, decoded once.
    pictures: HashMap<i64, Option<egui::TextureHandle>>,
}

const ROOM: &[(&str, &str, &str)] = &[
    ("use_default_volumes", "Enable Default Volume", "Volume Control"), ("default_audio_volume", "Audio Volume", "Volume Control"), ("default_video_volume", "Video Volume", "Volume Control"), ("mute_when_paused", "Mute When Paused", "Volume Control"),
    ("announcements_disabled", "Announcements Disabled", "Announcements"), ("room_hidden", "Hide Room in Location Menu", MENU), ("temperature_hidden", "Hide Room's Thermostat", MENU), (EQ, "Show EQ in Navigator", MENU),
];
/// The heading of what stands above the menus of a room.
const MENU: &str = "Menu Settings";
/// The controller keeps whether the equalizer is hidden; the switch says whether it is shown, as Composer's does.
const EQ: &str = "eq_hidden";
fn turned(op: &str, key: &str) -> bool { op == "set_room" && key == EQ }

impl Detail {
    /// Another item is selected: it opens on its first tab. Who reads the Summary of one after the other goes on reading it.
    pub fn reset(&mut self) { (self.tab, self.more, self.sheet) = Default::default(); if self.view == View::List { self.view = View::Properties } self.grids.clear(); self.errors.clear(); self.pages.reset(); self.plates.reset() }
    /// Why a setting was not taken. True when it stands under its field now.
    pub fn failed(&mut self, key: &str, why: &str) -> bool { self.errors.insert(key.into(), why.into()); self.drawn.contains(key) }

    /// The switch in the title of the pane.
    pub fn views(&mut self, ui: &mut Ui) {
        let all = [(View::Properties, "Properties"), (View::Summary, "Summary"), (View::List, "List View")];
        // The title of a pane is filled from the right: these three still read from the left, in as much room as they take.
        let wide: f32 = all.iter().map(|a| ui.painter().layout_no_wrap(a.1.into(), kit::theme::body_medium(), colors().text).size().x + 22.0).sum();
        ui.allocate_ui_with_layout(egui::vec2(wide, kit::theme::sizes().control), egui::Layout::left_to_right(egui::Align::Center), |ui| controls::segments(ui, &mut self.view, &all));
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, busy: impl Fn(&str) -> bool) -> Option<Want> {
        self.look = crate::look_only(cx);
        let look = self.look;
        let mut want = self.head(ui, cx, item);
        self.drawn.clear();
        match self.view {
            View::Summary => return self.summary(ui, cx, item).or(want),
            View::List => return self.list(ui, cx, item, busy("engraving")).or(want),
            View::Properties => {}
        }
        let place = matches!(item.kind.as_str(), "project" | "site" | "building" | "floor");
        let mut list = vec![];
        // An alarm panel has nothing but its zones: they come first then.
        let bare = (!item.zones.is_empty() || item.schedule.is_some()) && settings(item).is_empty();
        if item.kind == "project" { list.extend([(Tab::Settings, "Project Settings"), (Tab::Information, "Information"), (Tab::Lighting, "Lighting Defaults"), (Tab::Networks, "Allowed Networks"), (Tab::Engraving, "Engraving")]) } else if item.kind == "room" { list.extend([(Tab::Av, "Audio Video Devices"), (Tab::Menus, "Navigator"), (Tab::Settings, "Miscellaneous")]) } else if !place && !bare { list.push((Tab::Settings, "Properties")) }
        for (on, tab, name) in [(item.group.is_some(), Tab::Group, "Lights"), (!item.zones.is_empty(), Tab::Zones, "Zones"), (item.screens.is_some(), Tab::Screens, "UI Associations"), (item.schedule.is_some(), Tab::Week, "Schedule")] { if on { list.push((tab, name)) } }
        if item.kind == "device" && !crate::controller(item) { list.push((Tab::Control, if crate::proxy(item).starts_with("camera") { "Live View" } else { "Control" })) }
        if item.kind == "device" { list.push((Tab::Shown, "Room Visibility")); list.push((Tab::Advanced, "Advanced")) }
        if list.is_empty() {
            controls::padded(ui, |ui| {
                states::note(ui, Icon::Info, NOTHING);
                if controls::link(ui, "Show its devices").clicked() { self.view = View::List }
            });
            return want
        }
        let mut now = if list.iter().any(|(t, _)| *t == self.tab) { self.tab } else { list[0].0 };
        if tabs(ui, "detail", &mut now, &list) { self.tab = now }
        if let Some(a) = crate::about::of(now, item.kind == "project") { crate::about::line(ui, a) }
        match now {
            Tab::First => {}
            Tab::Engraving => want = self.plates.ui(ui, cx, item, busy("engraving")).or(want),
            Tab::Av => want = self.pages.av(ui, cx, item).or(want),
            Tab::Menus => {
                let rows: Vec<_> = settings(item).into_iter().filter(|(p, _)| p.group == MENU).collect();
                if !rows.is_empty() { controls::padded(ui, |ui| self.rows(ui, "menu settings", item.id, rows, &busy, &mut want)) }
                want = self.pages.menus(ui, cx, item, busy("menu")).or(want)
            }
            Tab::Control => self.control.page(ui, cx, item.id, item.device_id, &item.name),
            Tab::Shown => want = self.pages.shown(ui, cx, item, busy("shown")).or(want),
            Tab::Advanced => want = self.advanced(ui, cx, item, busy("lua")).or(want),
            Tab::Group => { grey(ui, look); want = self.lists.group(ui, item, item.group.as_deref().unwrap_or_default(), look).or(want) },
            Tab::Zones => { grey(ui, look); want = self.lists.zones(ui, cx, item, &|k: &str| look || busy(k)).or(want) },
            Tab::Screens => { grey(ui, look); want = self.lists.screens(ui, item, item.screens.as_deref().unwrap_or_default(), &|k: &str| look || busy(k)).or(want) },
            Tab::Week => if let Some(w) = &item.schedule { grey(ui, look); want = self.lists.week(ui, cx, item, w, busy("week"), look).or(want) },
            Tab::Settings if item.kind == "project" => kit::scroll(ui, "detail", |ui| controls::padded(ui, |ui| self.project(ui, cx, now, &busy, &mut want))),
            Tab::Information => kit::scroll(ui, "detail", |ui| controls::padded(ui, |ui| {
                let on = !crate::look_only(cx);
                if !on { states::note(ui, Icon::Lock, crate::LOOK_ONLY) }
                ui.add_enabled_ui(on, |ui| information(ui, cx, &busy, &mut want));
            })),
            Tab::Lighting | Tab::Networks => kit::scroll(ui, "detail", |ui| controls::padded(ui, |ui| self.project(ui, cx, now, &busy, &mut want))),
            Tab::Settings => kit::scroll(ui, "detail", |ui| controls::padded(ui, |ui| {
                let rows: Vec<_> = settings(item).into_iter().filter(|(p, _)| p.group != MENU).collect();
                let keypad = item.can_add_buttons || item.buttons.iter().any(|b| !matches!(b.of.as_str(), "light" | "fan" | "blind"));
                let buttons = !item.buttons.is_empty() || item.can_add_buttons;
                if rows.is_empty() && !buttons && item.presets.is_empty() { states::note(ui, Icon::Info, NOTHING); return }
                if let Some(w) = crate::lists::unlike(ui, cx, item, look) { want = Some(w) }
                // At the top: a dimmer has more settings than fit on a screen.
                if controls::button_with(ui, Icon::Copy, "Apply To...", controls::Tone::Quiet, !crate::look_only(cx) && rows.iter().any(|(p, _)| !matches!(p.kind, Kind::Read | Kind::Password(_))), if crate::look_only(cx) { crate::LOOK_ONLY } else { "This item has nothing to give to others" }).on_hover_text("Give other items the same settings").clicked() { want = Some(Want::Apply) }
                // Of a keypad its buttons are what it is about.
                if buttons && keypad { let on = !crate::look_only(cx); if !on { states::note(ui, Icon::Lock, crate::LOOK_ONLY) } want = ui.add_enabled_ui(on, |ui| pages::buttons(ui, cx, item, &busy)).inner.or(want.take()) }
                // What the driver sets itself stands below everything else.
                let (own, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|(_, op)| matches!(*op, "set_property" | ""));
                if !rest.is_empty() { self.settings(ui, item, rest, &busy, &mut want) }
                if !item.presets.is_empty() { controls::heading(ui, "Brightness Presets for Button Connections"); want = ui.add_enabled_ui(!look, |ui| pages::presets(ui, item, &busy)).inner.or(want.take()) }
                if buttons && !keypad { want = ui.add_enabled_ui(!look, |ui| pages::buttons(ui, cx, item, &busy)).inner.or(want.take()) }
                if !own.is_empty() { ui.push_id("driver", |ui| self.settings(ui, item, own, &busy, &mut want)); }
            })),
        }
        want
    }

    /// Composer's Summary: what uses the item, and facts about its driver. Every heading is always there.
    fn summary(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) -> Option<Want> {
        let mut want = None;
        kit::scroll(ui, "summary", |ui| controls::padded(ui, |ui| {
            want = self.pages.summary(ui, cx, item);
            controls::heading(ui, "Device info");
            let rows = info(item);
            self.grids.entry(ui.scope_id().with("info")).or_default().show(ui, "info", &rows);
            if let Some(f) = crate::dialogs::newer_driver(ui, cx, item) { want = Some(Want::Update(f)) }
            ui.add_space(8.0);
            if controls::button(ui, Icon::Copy, "Copy as text").clicked() { ui.ctx().copy_text(as_text(&rows)); cx.ok("Copied") }
            inside(ui, item, &mut want);
        }));
        want
    }
    /// Every device in the place that is selected; for a device in the room it stands in.
    fn list(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, saving: bool) -> Option<Want> {
        let place = if item.kind == "device" { item.path.len().checked_sub(2).map_or(item.id, |i| item.path[i].id) } else { item.id };
        if item.kind != "device" && item.kind != "project" {
            controls::toolbar(ui, |ui| if controls::link(ui, if self.sheet { "Back to the devices" } else { "Engraving of what is in it" }).clicked() { self.sheet = !self.sheet });
            if self.sheet { return self.plates.ui(ui, cx, item, saving) }
        }
        self.control.follow(cx);
        // What is clicked is worked beside the list, or under it in a narrow window.
        let Some((id, name)) = self.pages.picked() else {
            self.chosen = None;
            let want = self.pages.devices(ui, cx, place, &|id| self.control.now(id));
            return want;
        };
        let at = ui.available_rect_before_wrap();
        let [list, side] = if at.width() >= 860.0 { kit::split::columns(ui, "list.control", [kit::split::Size::Rest(400.0), kit::split::Size::Fixed(440.0, 340.0)]) } else { kit::split::rows(ui, "list.control.under", [kit::split::Size::Rest(150.0), kit::split::Size::Fixed((at.height() * 0.5).max(180.0), 160.0)]) };
        let mut want = kit::split::pane(ui, list, |ui| self.pages.devices(ui, cx, place, &|id| self.control.now(id)));
        kit::split::pane(ui, side, |ui| {
            controls::pane_title(ui, &name, |ui| {
                if controls::icon_button(ui, Icon::Jump, "Go to the device").clicked() { want = Some(Want::Open(id)) }
                if controls::icon_button(ui, Icon::Remote, "Open it in its own window").clicked() { want = Some(Want::Control(id)) }
            });
            // The second click of a double-click lands on what has just appeared under the pointer. It is no press of a button.
            let time = ui.input(|i| i.time);
            if self.chosen.is_none_or(|c| c.0 != id) { self.chosen = Some((id, time, false)) }
            let wait = ui.ctx().options(|o| o.input_options.max_double_click_delay) + 0.15;
            let fresh = self.chosen.is_some_and(|c| time - c.1 < wait);
            if fresh {
                ui.visuals_mut().disabled_alpha = 1.0;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
                if ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary)) { want = Some(Want::Control(id)) }
            } else if let Some(c) = &mut self.chosen && !std::mem::replace(&mut c.2, true) { self.pages.reveal() }
            ui.add_enabled_ui(!fresh, |ui| self.control.page(ui, cx, id, 0, &name));
        });
        want
    }
    fn advanced(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, busy: bool) -> Option<Want> {
        let mut all = vec![];
        if !item.actions.is_empty() { all.push((More::Actions, "Actions")) }
        if item.lua { all.push((More::Lua, "Lua")) }
        all.push((More::Docs, "Documentation"));
        let mut now = if all.iter().any(|m| m.0 == self.more) { self.more } else { all[0].0 };
        if all.len() > 1 { controls::toolbar(ui, |ui| if controls::segments(ui, &mut now, &all) { self.more = now }) }
        let mut want = None;
        match now {
            More::Lua => want = self.pages.lua(ui, cx, item, busy),
            More::Docs => self.pages.docs(ui, cx, item),
            More::Actions => kit::scroll(ui, "actions", |ui| controls::padded(ui, |ui| {
                controls::hint(ui, "These buttons are made by the driver. It does not report back what they did.");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| for (i, a) in item.actions.iter().enumerate() {
                    let name = if a.params.is_empty() { a.name.clone() } else { format!("{}...", a.name) };
                    if controls::button_with(ui, Icon::Play, &name, controls::Tone::Normal, !self.look, crate::LOOK_ONLY).clicked() { want = Some(Want::Press(i)) }
                });
            })),
        }
        want
    }
    /// Another page asks for a tab, by its word there.
    pub fn open(&mut self, tab: &str) {
        self.view = View::Properties;
        match tab { "engraving" => self.tab = Tab::Engraving, "lighting" => self.tab = Tab::Lighting, "networks" => self.tab = Tab::Networks, "information" => self.tab = Tab::Information, "navigator" => self.tab = Tab::Menus, "av" => self.tab = Tab::Av, "rooms" => self.tab = Tab::Shown, "advanced" => self.tab = Tab::Advanced, "summary" => self.view = View::Summary, "list" => self.view = View::List, _ => self.tab = Tab::Settings }
    }
    /// Whether what the driver prints is on screen.
    pub fn prints(&self) -> bool { self.view == View::Properties && self.tab == Tab::Advanced && self.more == More::Lua }

    /// A grid of settings, each with the op that changes it.
    fn rows(&mut self, ui: &mut Ui, id: &str, item: i64, mut rows: Vec<(Prop, &'static str)>, busy: &impl Fn(&str) -> bool, want: &mut Option<Want>) {
        self.drawn.extend(rows.iter().map(|(p, _)| p.key.clone()));
        for (p, _) in &mut rows { p.busy = busy(&p.key); if let Some(e) = self.errors.get(&p.key) { p.error = e.clone() } }
        let show: Vec<Prop> = rows.iter().map(|(p, _)| p.clone()).collect();
        let grid = self.grids.entry(ui.scope_id().with(id)).or_default();
        if let Some(key) = self.type_in.take_if(|k| show.iter().any(|p| p.key == *k)) { grid.focus(&key) }
        if let Some(c) = grid.show(ui, id, &show) && let Some((p, op)) = rows.iter().find(|(p, _)| p.key == c.key) {
            self.errors.remove(&c.key);
            // A value the page can already see is wrong is shown under the field, like a bad number, and
            // not sent: so a typo never becomes a system error in the status bar.
            if let Some(why) = client_bad(op, &c.key, &c.value) { self.errors.insert(c.key.clone(), why); }
            else { *want = Some(Want::Edit(Edit { op, key: c.key.clone(), label: p.label.clone(), args: change(op, item, &p.key, sent(op, p, &c.value)) })) }
        }
    }

    /// The settings in the driver's own order: the grid, and between its parts the ones that hold a
    /// device, a variable or a web page.
    fn settings(&mut self, ui: &mut Ui, item: &Item, rows: Vec<(Prop, &'static str)>, busy: &impl Fn(&str) -> bool, want: &mut Option<Want>) {
        let (mut part, mut parts, mut group): (Vec<(Prop, &'static str)>, _, _) = (vec![], 0, String::new());
        for row in rows.into_iter().map(Some).chain([None]) {
            let own = row.as_ref().filter(|(_, op)| *op == "set_property").and_then(|(p, _)| item.properties.iter().position(|q| q.name == p.key && held(q)));
            let row = match row { Some(r) if own.is_none() => { part.push(r); continue } r => r };
            if let Some(last) = part.last().map(|(p, _)| p.group.clone()) {
                // The heading that stands above already is not said again.
                for (p, _) in part.iter_mut().take_while(|(p, _)| p.group == group) { p.group.clear() }
                self.rows(ui, &format!("settings{parts}"), item.id, std::mem::take(&mut part), busy, want);
                (parts, group) = (parts + 1, last);
            }
            let (Some(i), Some((p, _))) = (own, row) else { return };
            if p.group != group { ui.add_space(4.0); ui.label(RichText::new(&p.group).font(FontId::new(sizes().small, medium())).color(colors().muted)); group = p.group.clone() }
            self.held(ui, item, i, busy(&p.key), want);
        }
    }
    /// One setting that is picked or opened, laid out like a line of the grid.
    fn held(&mut self, ui: &mut Ui, item: &Item, i: usize, busy: bool, want: &mut Option<Want>) {
        let (p, c, gap) = (&item.properties[i], colors(), ui.spacing().item_spacing.x);
        self.drawn.insert(p.name.clone());
        let width = ui.available_width().min(720.0);
        let split = (width * 0.38).clamp(110.0, 260.0);
        ui.horizontal(|ui| {
            // Painted, like the names in the grid: the control itself carries the name.
            let (r, name) = ui.allocate_exact_size(vec2(split - gap, sizes().control), egui::Sense::hover());
            let mut job = egui::text::LayoutJob::simple_singleline(p.name.clone(), kit::theme::body(), c.muted);
            job.wrap = egui::text::TextWrapping::truncate_at_width(split - gap - 10.0);
            let g = ui.painter().layout_job(job);
            let help = if p.description.is_empty() { &p.name } else { &p.description };
            if g.elided || !p.description.is_empty() { name.on_hover_text(help); }
            ui.painter().galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, c.muted);
            if busy { states::busy(ui) }
            if busy || self.look && p.kind != "LINK" { ui.disable() }
            let v = text(&p.value);
            if p.kind == "LINK" {
                if !(v.starts_with("http://") || v.starts_with("https://")) { ui.label(if v.is_empty() { "-" } else { &v }); } else if controls::link(ui, &v).on_hover_text("Open it in the browser").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(&v)) }
            } else if p.kind == "DEVICE_SELECTOR" && !p.multiselect {
                let mut to = Some(v.trim().parse::<i64>().unwrap_or(0));
                if pick(ui, &p.name, &mut to, &lines(&p.choices, true), "Pick one", width - split) && let Some(to) = to {
                    let v = if to == 0 { String::new() } else { to.to_string() };
                    *want = Some(Want::Edit(Edit { op: "set_property", key: p.name.clone(), label: p.name.clone(), args: change("set_property", item.id, &p.name, json!(v)) }))
                }
            } else {
                if controls::button(ui, Icon::Edit, "Choose...").on_hover_text(format!("What {} works with", item.name)).clicked() { *want = Some(Want::Choose(i)) }
                ui.add(egui::Label::new(holds(p)).wrap());
            }
        });
        if let Some(e) = self.errors.get(&p.name) { ui.horizontal(|ui| { ui.add_space(split); ui.label(RichText::new(e).font(small()).color(c.danger)) }); }
    }

    fn project(&mut self, ui: &mut Ui, cx: &mut Cx, tab: Tab, busy: &impl Fn(&str) -> bool, want: &mut Option<Want>) {
        let Some(p) = cx.ops.read::<Project>("system", "project", json!({})).show(ui, cx.ops, "Reading the project settings...") else { return };
        let get = |k: &str| p.data.get(k).map(text).unwrap_or_default();
        // What can be picked, in the words of the op. A value that is not among it stays there to be seen.
        let of = |k: &str, now: String| { let mut all: Vec<(String, String)> = p.choices.get(k).into_iter().flatten().map(|c| (c.value.clone(), c.label.clone())).collect(); if !all.iter().any(|c| c.0 == now) { all.insert(0, (now.clone(), if now.is_empty() { "Not set".into() } else { now })) } Kind::Choice(all) };
        let mut rows = vec![];
        if tab == Tab::Lighting {
            controls::hint(ui, "What new keypads and dimmers start with. Devices that are in the project already keep theirs.");
            if controls::button_with(ui, Icon::Copy, "Apply To...", controls::Tone::Normal, !self.look, crate::LOOK_ONLY).on_hover_text("Give these to devices that are in the project already").clicked() { *want = Some(Want::Defaults(Default::default())) }
            for (k, l, g) in [("top_on", "Top/Scene - On Color", "Status LED"), ("top_off", "Top/Scene - Off Color", "Status LED"), ("bottom_on", "Bottom - On Color", "Status LED"), ("bottom_off", "Bottom - Off Color", "Status LED"), ("toggle_on", "Toggle - On Color", "Status LED"), ("toggle_off", "Toggle - Off Color", "Status LED"), ("backlight", "Backlight Color", "Backlight")] {
                if p.data.contains_key(k) { rows.push((Prop::new(k, l, format!("#{}", get(k)), Kind::Color).group(g), "set_project")) }
            }
            for (k, l, g) in [("keycap_finish", "Button Finish", "Button Style and Finish"), ("text_size", "Engraving Size", "Button Style and Finish"), ("text_alignment", "Engraving Alignment", "Button Style and Finish"), ("lux_keycap_finish", "Button Finish, Lux", "Lux Style"), ("lux_text_size", "Engraving Size, Lux", "Lux Style"), ("lux_text_alignment", "Engraving Alignment, Lux", "Lux Style")] {
                if p.data.contains_key(k) { rows.push((Prop::new(k, l, get(k), of(k, get(k))).group(g), "set_project")) }
            }
            for (k, l, kind) in [("nominal_voltage", "Nominal Voltage", of("nominal_voltage", get("nominal_voltage"))), ("din_rail_c4_panel", "Centralized Modules in Control4 Panel", Kind::Bool), ("din_rail_arc_fault", "Centralized Modules Use Arc Fault Breaker", Kind::Bool)] {
                if p.data.contains_key(k) { rows.push((Prop::new(k, l, get(k), kind).group("Centralized"), "set_project")) }
            }
        } else if tab == Tab::Networks {
            // Kept with ":" between them; typed and read with ", ".
            if p.data.contains_key("cidr_rules") {
                let mut row = Prop::new("cidr_rules", "Subnets", get("cidr_rules").replace(':', ", "), Kind::Text).group("Allowed Networks");
                row.help = "The networks that may reach the controller, for example 192.168.1.0/24, with a comma between them. Empty: every network.".into();
                rows.push((row, "set_project"));
                rows.push((Prop::new("cidr_rules.how", "", "Empty: every network. Otherwise like 192.168.1.0/24, 10.0.0.0/8", Kind::Read).group("Allowed Networks"), ""));
            }
        } else {
            // As many decimals behind one as behind the other. Two numbers copied together, as maps and phones give them, fill both.
            let spot = place::even(&get("latitude"), &get("longitude"));
            let mut add = |k: &str, l: &str, g: &str, kind: Kind| if p.data.contains_key(k) { let mut row = Prop::new(k, l, match k { "latitude" => spot.0.clone(), "longitude" => spot.1.clone(), _ => get(k) }, kind).group(g); if k == "latitude" { row.help = "Latitude and longitude can be pasted here together: 28.06, -82.54".into() } rows.push((row, "set_project")) };
            for (k, l) in [("city_name", "City"), ("zipcode", "ZIP code"), ("latitude", "Latitude"), ("longitude", "Longitude")] { add(k, l, "Location", Kind::Text) }
            if p.data.contains_key("country_code") { let now = get("country_code"); let mut all = of("country", now.clone()); if let Kind::Choice(all) = &mut all && all[0].0 == now && !now.is_empty() && all[0].1 == now { all[0].1 = get("country_name") } rows.push((Prop::new("country", "Country", now, all).group("Location"), "set_project")) }
            let mut add = |k: &str, l: &str, g: &str, kind: Kind| if p.data.contains_key(k) { rows.push((Prop::new(k, l, get(k), kind).group(g), "set_project")) };
            add("use_24hour_clock", "24-hour clock", "Display", Kind::Bool);
            add("scale", "Temperature", "Display", Kind::Choice(vec![("FAHRENHEIT".into(), "Fahrenheit".into()), ("CELSIUS".into(), "Celsius".into())]));
            add("push_settings", "Push settings from project", "Controller", Kind::Bool);
            for (l, v) in [("Locale", match p.locale.as_ref().and_then(|l| l.get("locale")).map(text).unwrap_or_default().as_str() { "C" | "" => "Standard".into(), l => l.to_string() }), ("Controller version", p.director_version.clone().unwrap_or_default()), ("Date", p.date.clone().unwrap_or_else(|| "The controller does not tell it".into())), ("Time", p.time.clone().unwrap_or_else(|| "The controller does not tell it".into()))] { if !v.is_empty() { rows.push((Prop::read(l, v).group("Read Only"), "")) } }
        }
        if tab == Tab::Settings { ui.horizontal(|ui| for (name, page) in [("Zigbee Configuration", "tools.zigbee"), ("Z-Wave Configuration", "zwave")] { if controls::link(ui, name).on_hover_text(if page == "zwave" { "Opens the networks in Connections" } else { "Opens it in Tools" }).clicked() { *want = Some(Want::Tools(page)) } }); radios(ui, cx); ui.add_space(4.0) }
        if rows.is_empty() { states::note(ui, Icon::Info, "This controller does not keep these settings in the project."); return }
        if tab == Tab::Settings && crate::look_only(cx) {
            // Nothing can be picked then: one list, with its reason said once.
            let at = rows.iter().position(|(p, _)| p.group != "Location").unwrap_or(rows.len());
            if p.data.contains_key("timezone") { rows.insert(at, (Prop::new("timezone", "Timezone", get("timezone").replace('_', " "), Kind::Read).group("Location"), "")) }
            return self.rows(ui, "project", 0, rows, busy, want)
        }
        if tab == Tab::Settings {
            // The place first, then the time zone, which is searched by typing, then the rest.
            let (place, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|(p, _)| p.group == "Location");
            self.rows(ui, "place", 0, place, busy, want);
            self.place.typed(want);
            if p.data.contains_key("zipcode") { let sent = busy("zipcode") || busy("latitude"); self.place.ui(ui, cx, &p, sent, want); }
            if p.data.contains_key("timezone") {
                let zone = get("timezone");
                // Those of the country. The one the project has is there too, whatever it is.
                let zones = Some(get("country_code")).filter(|c| !c.is_empty()).and_then(|c| cx.ops.read::<place::Zones>("place", "zones", json!({ "country": c })).value);
                let mut all: Vec<&str> = zones.iter().flat_map(|z| &z.timezones).map(String::as_str).collect();
                if !all.contains(&zone.as_str()) { all.insert(0, &zone) }
                self.drawn.insert("timezone".into());
                beside(ui, "Timezone", |ui| {
                    let lines: Vec<pickers::Item> = all.iter().enumerate().map(|(i, z)| pickers::Item::new(i as i64, z.replace('_', " "), "", Icon::None)).collect();
                    let was = all.iter().position(|z| *z == zone).map(|i| i as i64);
                    let mut now = was;
                    if pick(ui, "Timezone", &mut now, &lines, "Not set", ui.available_width().min(230.0)) && now != was && let Some(z) = now.and_then(|i| all.get(i as usize)) { *want = Some(Want::Edit(Edit { op: "set_project", key: "timezone".into(), label: "Timezone".into(), args: change("set_project", 0, "timezone", json!(z)) })) }
                    if busy("timezone") { states::busy(ui) }
                });
                if let Some(e) = self.errors.get("timezone") { states::note(ui, Icon::Warning, e) }
                beside(ui, "", |ui| ui.add(egui::Label::new(RichText::new("It follows from the place: when the two do not fit, that is said above. A change restarts the controller. Undo does not take it back.").font(small()).color(colors().muted)).wrap()));
            }
            clock(ui, cx, want);
            newer_os(ui, cx, want);
            return self.rows(ui, "project", 0, rest, busy, want)
        }
        self.rows(ui, match tab { Tab::Lighting => "lighting", _ => "networks" }, 0, rows, busy, want);
        if self.look { return }
        if tab == Tab::Networks { my_networks(ui, cx, &get("cidr_rules"), want) }
        if tab == Tab::Lighting && let Some(v) = place::volts(&get("country_code")).filter(|v| p.data.contains_key("nominal_voltage") && get("nominal_voltage") != *v && p.choices.get("nominal_voltage").is_some_and(|c| c.iter().any(|c| c.value == *v))) {
            ui.horizontal_wrapped(|ui| {
                Icon::Info.show(ui);
                ui.label(format!("Homes in {} normally have {v} V. The project says {} V.", if get("country_name").is_empty() { get("country_code") } else { get("country_name") }, get("nominal_voltage")));
                if controls::button(ui, Icon::None, &format!("Use {v} V")).clicked() { *want = Some(Want::Edit(Edit { op: "set_project", key: "nominal_voltage".into(), label: "Nominal Voltage".into(), args: change("set_project", 0, "nominal_voltage", json!(v)) })) }
            });
        }
    }

    /// Under the name of a device on the network: what the scan of this computer and OvrC say, with the buttons for it.
    fn reach(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item, want: &mut Option<Want>) {
        let c = colors();
        let knows = self.watch.read(cx);
        let all = knows.of(item.id);
        // A device with more than one connection: which of them is off, and not "the device".
        if all.len() > 1 && all.iter().any(|o| o.row.online == Some(false)) { ui.horizontal_wrapped(|ui| {
            for o in &all {
                let (icon, ink, word) = match o.row.online { Some(true) => (Icon::Online, c.ok, "Online"), Some(false) => (Icon::Offline, c.danger, "Offline"), None => (Icon::Pending, c.muted, "not known") };
                icon.show_with(ui, sizes().icon - 3.0, ink);
                ui.label(RichText::new(format!("{}: {word}", part_name(o))).font(small()).color(ink));
            }
        }); }
        for o in &all { if let Some((tone, text)) = o.says() {
            ui.horizontal_wrapped(|ui| {
                let ink = if tone == known::Tone::Bad { c.danger } else { c.warn };
                Icon::Warning.show_with(ui, sizes().icon - 2.0, ink);
                ui.label(RichText::new(&text).font(small()).color(ink));
                if let Some(s) = o.moved() && controls::button_with(ui, Icon::Bind, &format!("Use {}", s.ip), controls::Tone::Normal, !self.look, crate::LOOK_ONLY).on_hover_text("The project looks for it at its new address").clicked() { *want = Some(Want::Run(o.give(s, &knows), format!("address of {}", item.name), format!("{} is now looked for at {}", item.name, s.ip))) }
            });
        } }
        let Some(o) = all.iter().find(|o| !o.ip.is_empty()).or(all.first()) else { return };
        if let Some(t) = &o.theirs { ui.horizontal(|ui| {
            let (icon, text, ink) = known::ovrc(t);
            icon.show_with(ui, sizes().icon - 3.0, ink);
            if ui.add(egui::Label::new(RichText::new(text).font(small()).color(ink)).sense(egui::Sense::click())).on_hover_text("Show OvrC").clicked() { *want = Some(Want::Known(Do::OvrC)) }
        }); }
        if o.row.identified && let Some(d) = known::tools(ui, o, self.look) { *want = Some(Want::Known(d)) }
    }

    /// Picture, name, and where it is; each step of the path opens that item.
    fn head(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Item) -> Option<Want> {
        let (c, z) = (colors(), sizes());
        let mut want = None;
        let icon = Icon::named(&item.icon);
        let picture = if item.kind == "device" { self.picture(cx, item.id) } else { None };
        let id = format!("{} {}", crate::id_name(&item.kind), item.id);
        let small_one = FontId::new(z.small, medium());
        let number = ui.painter().layout_no_wrap(id.clone(), small_one.clone(), c.faint).size().x;
        egui::Frame::new().inner_margin(egui::Margin { left: z.pad as i8, right: z.pad as i8, top: 12, bottom: 8 }).show(ui, |ui| ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(42.0, 42.0), egui::Sense::hover());
            ui.painter().rect_filled(r, egui::CornerRadius::same(9), icon.hue().gamma_multiply(0.15));
            match picture {
                Some(t) => { let s = t.resolution_vec2(); let s = s * (32.0 / s.max_elem()).min(2.0); ui.painter().image(t.id(), egui::Rect::from_center_size(r.center(), s), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE); }
                None => icon.paint(ui.painter(), r.center(), 23.0, icon.hue()),
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    // Its number at the right and the pencil have their room first: a long name would push them, and the whole page, off the edge.
                    ui.scope(|ui| { ui.set_max_width((ui.available_width() - number - z.control - 16.0).max(60.0)); ui.add(egui::Label::new(RichText::new(&item.name).font(FontId::new(z.title + 1.0, semibold())).color(c.strong)).truncate()) });
                    ui.add_enabled_ui(!self.look, |ui| if controls::icon_button(ui, Icon::Edit, "Rename (F2)").clicked() { want = Some(Want::Rename) });
                });
                // Wrapped: a path that is wider than the page would make the whole page wider than its pane.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let above = item.path.len().saturating_sub(1);
                    for (i, p) in item.path.iter().take(above).enumerate() {
                        if i > 0 { Icon::Right.show_with(ui, 8.0, c.faint); }
                        let r = ui.add(egui::Label::new(RichText::new(&p.name).font(small()).color(c.muted)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.clicked() { want = Some(Want::Open(p.id)) }
                    }
                });
                // How it is now: a light can be worked from here, a network device says whether it answers.
                let net = if item.kind == "device" { cx.ops.read::<Network>("connections", "network_device", json!({ "id": item.id })).value } else { None };
                if let Some(n) = &net { self.no_address = n.rows.is_empty().then_some(item.id) }
                // The line keeps its height while the network is read, and is not there when it has nothing to say.
                if item.icon == "light" || item.kind == "device" && net.as_ref().is_none_or(|n| !n.rows.is_empty()) { ui.horizontal(|ui| {
                    if item.icon == "light" && let Some(w) = ui.add_enabled_ui(!self.look, |ui| self.pages.light(ui, cx, item.id, &item.name)).inner { want = Some(w) }
                    if let Some(n) = net.as_ref().and_then(|n| n.rows.first()) {
                        let (said, ink) = if !n.identified { ("Not identified yet".to_string(), c.muted) } else { match n.online { Some(true) => (format!("{} Online", n.address), c.ok), Some(false) => (format!("{} Offline", n.address), c.danger), None => (n.address.clone(), c.muted) } };
                        if n.identified { ui.label(RichText::new(said.trim()).font(small()).color(ink)); } else if controls::link(ui, &said).on_hover_text("Opens Connections, Network, and waits there for the device to identify itself").clicked() { want = Some(Want::Identify) }
                        if item.icon == "controller" { newer_os(ui, cx, &mut want) }
                    }
                }); }
                if let Some(says) = self.leaks.get(&item.device_id) { ui.horizontal_wrapped(|ui| {
                    Icon::Error.show_with(ui, z.icon - 2.0, c.danger);
                    ui.label(RichText::new(says).font(small()).color(c.danger));
                    if controls::link(ui, "What to do").on_hover_text("Opens Tools, Controller Performance").clicked() { want = Some(Want::Tools("tools.memory")) }
                }); }
                if item.icon == "controller" && controls::button_with(ui, Icon::Restart, "Restart...", controls::Tone::Quiet, !self.look, crate::LOOK_ONLY).on_hover_text("Restarts this controller. Asks first").clicked() { want = Some(Want::Restart) }
                if net.as_ref().is_some_and(|n| n.rows.iter().any(|r| r.network == "ip")) { self.reach(ui, cx, item, &mut want) }
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| ui.label(RichText::new(id).font(small_one).color(c.faint)));
        }));
        want
    }
    /// The driver's own picture. Nothing while it is read, and nothing when it has none.
    fn picture(&mut self, cx: &Cx, id: i64) -> Option<egui::TextureHandle> {
        if let Some(t) = self.pictures.get(&id) { return t.clone() }
        let p = cx.ops.read::<Picture>("system", "picture", json!({ "id": id })).value?;
        if self.pictures.len() > 200 { self.pictures.clear() }
        let t = (p.available).then(|| decode(&p.data)).flatten().map(|i| cx.ctx.load_texture(format!("driver-{id}"), i, egui::TextureOptions::LINEAR));
        self.pictures.insert(id, t.clone());
        t
    }
}
/// The dealer's own lines for Dealer Information, kept with the settings of this program.
const MINE: &str = "system.dealer";
/// One of several connections of a device: by its port, else by its number.
fn part_name(o: &One) -> String { match o.row.port.filter(|p| *p > 0) { Some(p) => format!("Port {p}"), None => format!("Connection {}", o.row.binding_id) } }
/// What there is to say about the Zigbee and the Z-Wave of the house, where Composer has its two buttons.
fn radios(ui: &mut Ui, cx: &Cx) {
    let net = cx.ops.read::<Value>("connections", "network", json!({}));
    let rows: Vec<Value> = net.value.as_ref().and_then(|v| v["rows"].as_array().cloned()).unwrap_or_default();
    for (key, name) in [("zigbee", "Zigbee"), ("zwave", "Z-Wave")] {
        let mine: Vec<&Value> = rows.iter().filter(|r| r["network"] == key).collect();
        if mine.is_empty() { continue }
        let known: Vec<&&Value> = mine.iter().filter(|r| r["identified"] == true).collect();
        let lost = known.iter().filter(|r| r["online"] == false).count();
        ui.horizontal_wrapped(|ui| {
            (if lost > 0 { Icon::Warning } else { Icon::Online }).show(ui);
            let mut said = format!("{name}: {}, {} online", if mine.len() == 1 { "1 device".into() } else { format!("{} devices", mine.len()) }, known.len() - lost);
            if lost > 0 { said += &format!(", {lost} offline") }
            if known.len() < mine.len() { said += &format!(", {} not identified yet", mine.len() - known.len()) }
            ui.label(said);
        });
    }
    controls::hint(ui, "The channel cannot be read or changed here: use Composer for that.");
}
/// The clock of the controller beside the one of this computer. Schedules and logs go by it.
fn clock(ui: &mut Ui, cx: &mut Cx, want: &mut Option<Want>) {
    let r = cx.ops.read::<Value>("tools", "controller_setup", json!({}));
    let Some(ahead) = r.value.as_ref().and_then(|v| v["clock"]["ahead_seconds"].as_i64()) else { return };
    // Seconds that have passed since it was read are the same on both clocks.
    if ahead.abs() < 120 { return }
    states::note(ui, Icon::Warning, &format!("The clock of the controller is {} {} the one of this computer. Schedules run at the wrong time.", kit::when::lasts(ahead.unsigned_abs() as f64), if ahead > 0 { "ahead of" } else { "behind" }));
    if controls::button(ui, Icon::Clock, "Set the clock").on_hover_text("Gives the controller the time of this computer").clicked() { *want = Some(Want::Run(Call::new("tools", "controller_clock_set", json!({})), "clock of the controller".into(), "The clock of the controller is right again".into())) }
    ui.add_space(6.0);
}
/// Whether Control4 has a newer version for the controller, with the way to it.
fn newer_os(ui: &mut Ui, cx: &mut Cx, want: &mut Option<Want>) {
    // Only Control4's list: the page is read again after every change in the house, and the devices are not shown here.
    let r = cx.ops.read::<Value>("tools", "update_versions", json!({ "devices": false }));
    let Some(v) = r.value.as_ref().and_then(|v| v["versions"].as_array()?.iter().filter_map(|x| x["version"].as_str()).max_by_key(|v| v.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<u64>().ok()).collect::<Vec<_>>()).map(str::to_string)) else { return };
    ui.horizontal(|ui| {
        Icon::Download.show_with(ui, sizes().icon - 2.0, colors().accent);
        if controls::link(ui, &format!("Update {v} is available")).on_hover_text("Opens Tools, Update Manager").clicked() { *want = Some(Want::Tools("tools.update")) }
    });
}
/// The networks this computer is on, each with one click into the list of those that may reach the controller.
fn my_networks(ui: &mut Ui, cx: &mut Cx, rules: &str, want: &mut Option<Want>) {
    let Some(v) = cx.ops.read::<Value>("net", "networks", json!({})).value else { return };
    let own: Vec<(String, String, String)> = v["networks"].as_array().into_iter().flatten().filter_map(|n| {
        let (ip, prefix) = (n["ip"].as_str()?.parse::<std::net::Ipv4Addr>().ok()?, n["prefix"].as_u64().filter(|p| (1..=32).contains(p))? as u32);
        let net = std::net::Ipv4Addr::from(u32::from(ip) & (u32::MAX << (32 - prefix)));
        Some((format!("{net}/{prefix}"), ip.to_string(), n["label"].as_str().unwrap_or("").to_string()))
    }).collect();
    if own.is_empty() { return }
    let list: Vec<&str> = rules.split(|c: char| matches!(c, ':' | ',' | ';') || c.is_whitespace()).filter(|r| !r.is_empty()).collect();
    let has = |ip: &str| list.iter().any(|r| r.split_once('/').and_then(|(a, b)| Some(known::within(ip.parse().ok()?, a, b.parse().ok()?))).unwrap_or(false));
    ui.add_space(6.0);
    if !list.is_empty() && !own.iter().any(|n| has(&n.1)) { states::note(ui, Icon::Warning, "This computer is in none of these networks. Once they count, this program cannot reach the controller from here any more.") }
    for (net, ip, label) in &own { ui.horizontal_wrapped(|ui| {
        controls::hint(ui, &format!("This computer is at {ip}{}.", if label.is_empty() { String::new() } else { format!(" ({label})") }));
        if has(ip) { Icon::Ok.show(ui); controls::hint(ui, "It may reach the controller."); return }
        if controls::button(ui, Icon::Add, &if list.is_empty() { format!("Allow only {net}") } else { format!("Add {net}") }).on_hover_text("Asks first").clicked() {
            let all = list.iter().copied().chain([net.as_str()]).collect::<Vec<_>>().join(", ");
            *want = Some(Want::Edit(Edit { op: "set_project", key: "cidr_rules".into(), label: "Subnets".into(), args: change("set_project", 0, "cidr_rules", json!(all)) }))
        }
    }); }
}
/// Composer's Information: the owner, the dealer and the notes of the project. Each is saved when its field is left.
fn information(ui: &mut Ui, cx: &mut Cx, busy: &impl Fn(&str) -> bool, want: &mut Option<Want>) {
    let Some(p) = cx.ops.read::<Project>("system", "project", json!({})).show(ui, cx.ops, "Reading the project...") else { return };
    const TABS: [(&str, &str, &[(&str, &str, f32)]); 3] = [
        ("owner", "System Owner", &[("name", "Name", 0.0), ("address", "Address", 62.0), ("phone", "Phone", 0.0), ("email", "Email", 0.0)]),
        ("dealer", "Dealer Information", &[("name", "Name", 0.0), ("address", "Address", 62.0), ("phone", "Phone", 0.0), ("email", "Email", 0.0), ("primary_contact", "Primary Contact", 0.0), ("lead_installer", "Lead Installer", 0.0), ("installed", "Original Install Date", 0.0), ("updated", "Date of Last Update", 0.0)]),
        ("notes", "Project Notes", &[("notes", "", 180.0)]),
    ];
    let dealer = |f: &str| p.information.get("dealer").and_then(|t| t.get(f)).cloned().unwrap_or_default();
    for (tab, title, fields) in TABS {
        controls::heading(ui, title);
        if tab == "dealer" { ui.horizontal_wrapped(|ui| {
            // What every job has the same: kept with the settings of this program.
            const SAME: [&str; 6] = ["name", "address", "phone", "email", "primary_contact", "lead_installer"];
            let mine: HashMap<String, String> = cx.settings.get(MINE).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
            let fill: serde_json::Map<String, Value> = SAME.iter().filter(|f| dealer(f).trim().is_empty()).filter_map(|f| Some((f.to_string(), json!(mine.get(*f).filter(|v| !v.is_empty())?)))).collect();
            if !mine.is_empty() && controls::button_with(ui, Icon::Edit, "Fill in mine", controls::Tone::Normal, !fill.is_empty() && !busy("info.dealer"), "None of the fields that you keep is empty here").on_hover_text("Fills the empty fields with what is kept on this computer").clicked() { *want = Some(Want::Edit(Edit { op: "set_information", key: "info.dealer".into(), label: "Dealer Information".into(), args: json!({ "tab": "dealer", "values": fill }) })) }
            let now: HashMap<&str, String> = SAME.iter().map(|f| (*f, dealer(f))).filter(|(_, v)| !v.trim().is_empty()).collect();
            let same = now.iter().all(|(k, v)| mine.get(*k) == Some(v)) && now.len() == mine.len();
            if !now.is_empty() && !same && controls::button_with(ui, Icon::Download, "Keep these as mine", controls::Tone::Quiet, true, "").on_hover_text("Keeps them on this computer, for the next project").clicked() { cx.settings.set(MINE, json!(now)); cx.ok("Kept on this computer. In the next project they are one click away.") }
        }); }
        for (field, label, high) in fields {
            let key = format!("info.{tab}.{field}");
            let now = p.information.get(tab).and_then(|t| t.get(*field)).map_or("", String::as_str);
            let name = if label.is_empty() { title.to_string() } else { format!("{label} ({title})") };
            let mut line = |ui: &mut Ui| {
                let date = matches!(*field, "installed" | "updated");
                let wide = (ui.available_width() - if busy(&key) { 26.0 } else { 0.0 } - if date { 90.0 } else { 0.0 }).min(520.0);
                let new = if *high > 0.0 { lists::typed_lines(ui, &name, now, vec2(wide, *high)) } else { lists::typed(ui, &name, now, vec2(wide, sizes().control)) };
                if busy(&key) { states::busy(ui) }
                let today = kit::when::day(kit::when::today());
                let press = date && now != today && controls::named(controls::button(ui, Icon::None, "Today"), &format!("Today for {name}")).clicked();
                if let Some(v) = new.or(press.then_some(today)) { *want = Some(Want::Edit(Edit { op: "set_information", key: key.clone(), label: if label.is_empty() { title.into() } else { format!("{title}, {label}") }, args: json!({ "tab": tab, "field": field, "value": v }) })) }
            };
            if label.is_empty() { ui.horizontal(line); } else { controls::row(ui, label, |ui| line(ui)); }
        }
        // Something was changed in this visit, and the date still says another day.
        if tab == "dealer" && cx.undo.next_undo().is_some() && !dealer("updated").is_empty() && dealer("updated") != kit::when::day(kit::when::today()) {
            ui.horizontal_wrapped(|ui| { Icon::Info.show(ui); controls::hint(ui, "This project was changed since. Press Today to say so in Date of Last Update."); });
        }
        if tab == "owner" { ui.add_space(4.0); place::beside(ui, cx, busy("info.owner"), want, true) }
        ui.add_space(8.0);
    }
}
pub fn decode(b64: &str) -> Option<egui::ColorImage> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let i = image::load_from_memory(&bytes).ok()?;
    let i = if i.width().max(i.height()) > 128 { i.thumbnail(128, 128) } else { i }.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i))
}

/// The arguments of an op that sets one thing.
/// A value the page can see is wrong before anything is sent. Only the plain shape is checked here; the
/// controller still has the last word (a network it keeps for itself, or one that would lock this program
/// out). Kept in step with the format `c4_area_system::project::networks` accepts.
fn client_bad(op: &str, key: &str, typed: &str) -> Option<String> {
    if op != "set_project" || key != "cidr_rules" { return None }
    for rule in typed.split(|c: char| matches!(c, ':' | ',' | ';') || c.is_whitespace()).map(str::trim).filter(|r| !r.is_empty()) {
        let ok = rule.split_once('/').is_some_and(|(a, b)| a.trim().parse::<std::net::Ipv4Addr>().is_ok() && b.trim().parse::<u32>().is_ok_and(|n| n <= 32));
        if !ok { return Some(format!("\"{rule}\" is not a network. Write an address, a slash and the number of bits, for example 192.168.1.0/24.")) }
    }
    None
}
pub fn change(op: &str, id: i64, key: &str, v: Value) -> Value {
    match op {
        "set_property" => json!({ "id": id, "name": key, "value": v }), "set_setup" => json!({ "id": id, "key": key, "value": v }),
        "set_project" => json!({ "field": key, "value": match v { Value::String(s) => s.trim_start_matches('#').to_string(), v => v.to_string() } }),
        _ => json!({ "id": id, "field": key, "value": v }),
    }
}
/// What `set_many` calls the settings an op changes.
pub fn many_kind(op: &str) -> &'static str { match op { "set_property" => "property", "set_light" => "light", "set_room" => "room", _ => "setup" } }

/// A page that is made of lists says at the top why nothing in it can be changed.
fn grey(ui: &mut Ui, look: bool) { if look { controls::padded(ui, |ui| states::note(ui, Icon::Lock, crate::LOOK_ONLY)) } }
/// The values of the grid are text; an op wants the real type.
pub fn typed(op: &str, kind: &Kind, v: &str) -> Value {
    match kind { Kind::Bool if op != "set_property" => json!(v == "true"), Kind::Number { whole: false, .. } if op != "set_property" => v.trim().parse::<f64>().map(|n| json!((n * 1000.0).round() as i64)).unwrap_or(Value::Null), Kind::Number { .. } if op != "set_property" => v.trim().parse::<i64>().map(Value::from).unwrap_or(Value::Null), Kind::Color if op == "set_property" => json!(rgb(v)), _ => json!(v) }
}
/// The same as the controller keeps it.
pub fn sent(op: &str, p: &Prop, v: &str) -> Value { let v = typed(op, &p.kind, v); match v { Value::Bool(b) if turned(op, &p.key) => json!(!b), v => v } }
/// A setting that is picked or opened, not typed: devices, a variable, a web page.
fn held(p: &Property) -> bool { p.kind == "LINK" || matches!(p.kind.as_str(), "DEVICE_SELECTOR" | "VARIABLE_SELECTOR") && !p.readonly }
/// What it holds, in words.
fn holds(p: &Property) -> String {
    if p.kind == "VARIABLE_SELECTOR" { return p.shown.clone().unwrap_or_else(|| "None".into()) }
    if p.kind != "DEVICE_SELECTOR" { return text(&p.value) }
    let names: Vec<&str> = ids_of(p).iter().map(|id| p.choices.iter().find(|c| c.value == id.to_string()).map_or("One that is gone", |c| c.label.as_str())).collect();
    if names.is_empty() { "None".into() } else { names.join(", ") }
}
/// The kit's picker, called by the name of what it sets.
pub fn pick(ui: &mut Ui, name: &str, value: &mut Option<i64>, all: &[pickers::Item], hint: &str, width: f32) -> bool {
    let me = ui.scope_id().with(("pick", name));
    let changed = pickers::pick(ui, name, value, all, hint, width);
    let shown = value.and_then(|v| all.iter().find(|i| i.id == v)).map_or("", |i| i.label.as_str());
    ui.ctx().accesskit_node_builder(me, |b| { b.set_label(name); b.set_value(shown) });
    changed
}
/// Devices for a picker: "Lamp (Kitchen)" is the lamp, with its room at the right.
pub fn lines(all: &[Choice], none: bool) -> Vec<pickers::Item> {
    let line = |c: &Choice| { let (name, room) = c.label.strip_suffix(')').and_then(|l| l.rsplit_once(" (")).unwrap_or((&c.label, "")); Some(pickers::Item::new(c.value.parse().ok()?, name, room, Icon::None)) };
    none.then(|| pickers::Item::new(0, "None", "", Icon::None)).into_iter().chain(all.iter().filter_map(line)).collect()
}
/// The numbers in a setting like `"12,40"`.
pub fn ids_of(p: &Property) -> Vec<i64> { text(&p.value).split(',').filter_map(|v| v.trim().parse().ok()).collect() }
pub fn text(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() } }

/// A line that stands like those of the settings grid: its label takes as much room as theirs.
pub(crate) fn beside<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let wide = (ui.available_width().min(720.0) * 0.38).clamp(110.0, 260.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(wide - ui.spacing().item_spacing.x, sizes().control), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, label, kit::theme::body(), colors().muted);
        ui.push_id(label, add).inner
    }).inner
}
/// "28.06, -82.54": what a map gives when a place is copied.
pub(crate) fn two_numbers(t: &str) -> Option<(f64, f64)> {
    let n: Vec<f64> = t.split([',', ' ', ';']).filter(|p| !p.is_empty()).map(|p| p.trim_end_matches('°').parse()).collect::<Result<_, _>>().ok()?;
    match n[..] { [a, b] => Some((a, b)), _ => None }
}
/// A number for the grid. Long times are kept in ms and read in seconds; `typed` turns them back.
fn number(key: &str, label: &str, value: String, unit: &str, (min, max): (Option<f64>, Option<f64>)) -> Prop {
    if unit == "ms" && max.is_none_or(|m| m > 1000.0) {
        let s = |n: f64| n / 1000.0;
        return Prop::new(key, label, value.parse().map(|n: f64| s(n).to_string()).unwrap_or(value), Kind::Number { min: min.map(s), max: max.map(s), whole: false }).unit("s");
    }
    Prop::new(key, label, value, Kind::Number { min, max, whole: true }).unit(unit)
}

const NOTHING: &str = "There are no properties for the selected item.";
/// Composer's groups for how a light behaves. Click and hold rates stand together under the one word
/// Composer uses, "Rates"; the field names keep them apart. Cold start is its own.
fn light_head(key: &str) -> &'static str { let key = key.to_lowercase(); if key.contains("click") || key.contains("hold") || key.contains("ramp") { "Rates" } else if key.contains("cold") { "Cold Start" } else { "Brightness" } }
pub fn as_text(rows: &[Prop]) -> String { rows.iter().map(|r| format!("{}: {}", r.label, r.value)).collect::<Vec<_>>().join("\n") }
/// Every setting with the op that changes it.
pub fn settings(item: &Item) -> Vec<(Prop, &'static str)> {
    let mut out = Vec::new();
    if let Some(room) = &item.room {
        for (key, label, group) in ROOM {
            let Some(v) = room.get(*key).filter(|v| !v.is_null()) else { continue };
            let kind = if v.is_boolean() { Kind::Bool } else { Kind::Number { min: Some(0.0), max: Some(100.0), whole: true } };
            let now = v.as_bool().filter(|_| turned("set_room", key)).map_or_else(|| text(v), |b| (!b).to_string());
            let p = Prop::new(*key, *label, now, kind).group(*group);
            out.push((if v.is_boolean() { p } else { p.unit("%") }, "set_room"));
        }
    }
    for l in &item.light { out.push((number(&l.key, &l.label, l.value.to_string(), &l.unit, (l.min, l.max)).group(light_head(&l.key)), "set_light")) }
    // One heading holds all of its kind, also when two parts of the device keep them.
    let mut heads = vec![];
    for (p, _) in &out { if !heads.contains(&p.group) { heads.push(p.group.clone()) } }
    for s in &item.setup { if !heads.contains(&s.group) { heads.push(s.group.clone()) } }
    // Composer shows a light's Brightness, Rates and Color first, in that order; keep them at the top so a
    // dealer who comes looking for those words finds them without scrolling. The rest keep their order.
    heads.sort_by_key(|h| match h.as_str() { "Brightness" => 0, "Rates" => 1, "Color" => 2, _ => 3 });
    let mut setup: Vec<_> = item.setup.iter().collect();
    setup.sort_by_key(|s| heads.iter().position(|h| *h == s.group));
    for s in setup {
        let kind = match s.kind.as_str() {
            "bool" => Kind::Bool, "color" => Kind::Color, "password" => Kind::Password(s.has_value), "read" => Kind::Read,
            // What is set is always among it: an empty box would say nothing.
            "choice" => { let now = text(&s.value); Kind::Choice((!s.choices.iter().any(|c| c.value == now)).then(|| (now.clone(), if now.is_empty() { "Not set".to_string() } else { now.clone() })).into_iter().chain(s.choices.iter().map(|c| (c.value.clone(), c.label.clone()))).collect()) }
            _ => Kind::Text,
        };
        let p = if s.kind == "number" { number(&s.key, &s.label, text(&s.value), &s.unit, (s.min, s.max)) } else { Prop::new(&s.key, &s.label, text(&s.value), kind).unit(&s.unit) };
        let mut p = p.group(&s.group);
        p.help = s.help.clone();
        out.push((p, "set_setup"));
    }
    // What a light keeps in two places stands under one heading.
    out.sort_by_key(|(p, _)| heads.iter().position(|h| *h == p.group));
    // Drivers write headings between their settings: "------ Network ------".
    let (mut group, mut alone) = ("Advanced Properties".to_string(), None);
    for p in item.properties.iter().filter(|p| !p.hidden) {
        let mut v = text(&p.value);
        if p.kind == "LABEL" {
            out.extend(alone.take());
            let words = v.trim_matches(|c: char| c.is_whitespace() || "-=*_#~.".contains(c));
            if words.is_empty() { continue }
            let said = (Prop::new(&p.name, "", words, Kind::Read).group(&group), "");
            // A long one is a text for the reader. So is one that nothing comes after.
            if words.chars().count() > 60 { out.push(said) } else { group = words.to_string(); alone = Some(said) }
            continue;
        }
        alone = None;
        let mut help = p.description.clone();
        let kind = if p.password { Kind::Password(p.has_value) } else if held(p) { Kind::Choice(vec![(v.clone(), holds(p))]) } else if p.readonly { Kind::Read } else {
            match p.kind.as_str() {
                "LIST" | "DYNAMIC_LIST" if !p.options.is_empty() => Kind::List(p.options.clone()),
                "DYNAMIC_LIST" => { if v.trim().is_empty() { v = "Nothing to choose from yet. The driver fills this list itself.".into() } else { help = "The driver has nothing else to choose from yet".into() } Kind::Read }
                "RANGED_INTEGER" | "SCROLL" | "TRACK" => Kind::Number { min: p.min, max: p.max, whole: true },
                "RANGED_FLOAT" => Kind::Number { min: p.min, max: p.max, whole: false },
                // Stored as "255,128,0".
                "COLOR_SELECTOR" => { v = hex(&v); Kind::Color }
                _ => Kind::Text,
            }
        };
        let mut row = Prop::new(&p.name, &p.name, v, kind).group(&group);
        row.help = help;
        out.push((row, "set_property"));
    }
    out.extend(alone);
    out
}
/// "255,128,0", as drivers keep a color, as "#ff8000", and back.
pub fn hex(v: &str) -> String { let n: Vec<u8> = v.split(',').filter_map(|n| n.trim().parse().ok()).collect(); let at = |i: usize| n.get(i).copied().unwrap_or(0); to_hex(egui::Color32::from_rgb(at(0), at(1), at(2))) }
pub fn rgb(v: &str) -> String { let c = parse_hex(v).unwrap_or_default(); format!("{},{},{}", c.r(), c.g(), c.b()) }
pub fn info(item: &Item) -> Vec<Prop> {
    const NAMES: &[(&str, &str, &str)] = &[("device_id", "Device ID", "Item"), ("proxy_id", "Proxy ID", "Item"), ("name", "Driver", "Driver"), ("proxy", "Proxy", "Driver"), ("manufacturer", "Manufacturer", "Driver"), ("model", "Model", "Driver"), ("version", "Version", "Driver"), ("creator", "Creator", "Driver"), ("created", "Creation Date", "Driver"), ("modified", "Modified Date", "Driver"), ("category", "Category", "Driver"), ("control_method", "Control Method", "Driver"), ("device_file", "Device File", "Driver"), ("proxy_file", "Proxy File", "Driver")];
    let mut out = vec![Prop::read("Name", item.name.clone()).group("Item"), Prop::read("Type", if item.kind.is_empty() { "Item".into() } else { let mut k = item.kind.clone(); k[..1].make_ascii_uppercase(); k }).group("Item")];
    if item.kind != "device" { out.push(Prop::read(crate::id_name(&item.kind), item.id.to_string()).group("Item")) }
    for (k, l) in [("rooms", "Rooms"), ("devices", "Devices")] { if let Some(v) = item.counts.as_ref().and_then(|c| c.get(k)) { out.push(Prop::read(l, text(v)).group("Item")) } }
    if let Some(i) = &item.info { for (k, l, g) in NAMES { let v = i.get(*k).map(text).unwrap_or_default(); if !v.is_empty() { out.push(Prop::read(*l, v).group(*g)) } } }
    out
}
/// What is in it: a room's devices, a device's other parts.
fn inside(ui: &mut Ui, item: &Item, want: &mut Option<Want>) {
    let Some(kids) = item.children.as_ref().filter(|k| !k.is_empty()) else { return };
    ui.add_space(6.0);
    controls::heading(ui, if item.kind == "device" { "Its other parts" } else { "Contains" });
    ui.horizontal_wrapped(|ui| for k in kids {
        if controls::button_with(ui, Icon::named(&k.icon), &k.name, controls::Tone::Quiet, true, "").clicked() { *want = Some(Want::Open(k.id)) }
    });
}
