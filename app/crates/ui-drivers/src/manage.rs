//! Two lists about the open project: the drivers it uses with their versions everywhere, and
//! the devices that announce themselves on the network.
use crate::Want;
use crate::data::{Check, Entry, facts, Held, HeldFile, Project, Row, State, Used, count, file_key, mark, merge, mine};
use crate::find::{Around, row_menu};
use area::{AreaError, Cx, json};
use egui::{Sense, Ui};
use kit::controls::Tone;
use kit::{About, Column, Icon, Table, colors, controls, dialog, menu, states};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Default)]
enum Show { #[default] All, Updates, NoCopy, Unused }
pub struct Manage {
    pub table: Table, show: Show,
    /// The files no device uses have a table of their own: it has other columns.
    pub unused: Table,
    /// Leave out what is part of the controller's own software.
    exclude: bool,
    /// Under "Not used": Control4's own files too, which stay.
    own: bool,
    /// The full text of what went wrong is open.
    details: bool,
    /// A driver another page wants to show: a built-in one must be on the list then.
    wanted: Option<i64>,
}
impl Default for Manage { fn default() -> Self { Manage { table: Table::default(), show: Show::All, unused: Table::default(), exclude: true, own: false, details: false, wanted: None } } }

const HELD: &[Column] = &[Column::new("name", "Name", 210.0).grow(), Column::new("state", "Status", 150.0), Column::new("there", "Controller Version", 128.0).right(), Column::new("maker", "Driver Creator", 140.0), Column::new("changed", "Modified", 100.0), Column::new("file", "Filename", 190.0).grow()];
const COLS: &[Column] = &[Column::new("name", "Name", 200.0).grow(), Column::new("state", "Status", 180.0), Column::new("online", "Online Version", 112.0).right(), Column::new("here", "Local Version", 106.0).right(), Column::new("there", "Controller Version", 130.0).right(), Column::new("n", "Used by", 70.0).right(), Column::new("file", "Filename", 170.0).grow(), Column::new("kind", "Kind", 130.0)];
const STATUS: usize = 1;
const ONLINE: usize = 2;
const THERE: usize = 4;
const KIND: usize = 7;
/// What a driver of the project is for.
fn kind(u: &Used) -> &'static kit::Kind { kit::Kind::of(&facts(&u.proxy, "", &u.name, &u.file, u.agent)) }
/// Which columns there is room for. The name and the three versions always stay; the icon says the status where the
/// words have no room.
fn columns(wide: f32) -> &'static [usize] { if wide < 700.0 { &[0, 2, 3, 4] } else if wide < 800.0 { &[0, 1, 2, 3, 4] } else if wide < 925.0 { &[0, 1, 2, 3, 4, 5] } else if wide < 1100.0 { &[0, KIND, 1, 2, 3, 4, 5] } else { &[0, KIND, 1, 2, 3, 4, 5, 6] } }

/// What the online database said about one file.
#[derive(Clone, Copy)]
pub enum Online<'a> { Has(&'a Entry), Without, Unknown }
pub fn online<'a>(check: Option<&'a Check>, file: &str) -> Online<'a> { match check.and_then(|c| c.files.get(file)) { Some(Some(e)) => Online::Has(e), Some(None) => Online::Without, None => Online::Unknown } }
impl<'a> Online<'a> { pub fn entry(self) -> Option<&'a Entry> { if let Online::Has(e) = self { Some(e) } else { None } } }

/// The drivers of the project that have an update, as far as it is known.
pub fn updates(p: &Project, check: Option<&Check>, held: Option<&Held>) -> Vec<String> { p.drivers.iter().filter(|u| state(u, check, held).can_update()).map(|u| u.file.clone()).collect() }
/// How a driver of the project stands, with everything that is known of it.
pub fn state(u: &Used, check: Option<&Check>, held: Option<&Held>) -> State { State::of(u, online(check, &u.file).entry(), held.and_then(|h| h.of(&u.file)).map(|f| f.version.as_str())) }

/// The version of the file on the controller, when the devices run another one than that.
fn waiting<'a>(u: &Used, held: Option<&'a Held>) -> Option<&'a str> { crate::data::other_file(&u.controller_version, held.and_then(|h| h.of(&u.file)).map(|f| f.version.as_str())) }

const ABOUT: About = About {
    icon: Icon::AreaDrivers, title: "Manage Drivers and Agents", what: "Every driver and agent this house uses, with its version on the controller, on this computer and online.",
    when: "To bring the drivers of a house up to date, and to keep a copy of each on this computer.",
    example: "The ones with an update stand on top. Click one to see its versions and who uses it, or press Update all.",
    get: "The newer file on the controller. The version it had is kept here first, so Undo can put it back.",
};
impl Manage {
    /// Show this driver, whatever is typed and filtered now.
    pub fn look_at(&mut self, id: i64) { self.show = Show::All; self.table.filter.clear(); self.table.select(id); self.wanted = Some(id) }
    /// Nothing is selected any more: the side of the page closes.
    pub fn close(&mut self) { for t in [&mut self.table, &mut self.unused] { t.selected.clear() } }
    /// The list that is on screen.
    pub fn now(&self) -> &Table { if self.show == Show::Unused { &self.unused } else { &self.table } }
    pub fn on_unused(&self) -> bool { self.show == Show::Unused }
    /// After files were taken away: what is gone is not selected any more.
    pub fn forget(&mut self, file: &str) { let k = file_key(file); self.unused.selected.remove(&k); if self.unused.cursor == Some(k) { self.unused.cursor = None } }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, busy: bool) -> Option<Want> {
        let mut want = None;
        let answer = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let net = cx.ops.read::<Check>("drivers", "check_online", json!({}));
        ABOUT.line(ui);
        let Some(p) = answer.show(ui, cx.ops, "Reading the drivers of this project...") else { return None };
        let check = net.value.as_deref();
        let asked = |u: &Used| online(check, &u.file);
        // What the controller holds: files that no device uses, and newer ones that its devices did not take yet.
        let held = cx.ops.read::<Held>("drivers", "controller_files", json!({}));
        let there = held.value.clone();
        let mut all: Vec<(&Used, State)> = p.drivers.iter().map(|u| (u, state(u, check, there.as_deref()))).collect();
        // What can be updated stands on top, until a column head is clicked. The rest goes by its kind, then by its name.
        let name = |u: &Used| if u.name.is_empty() { u.file.clone() } else { u.name.clone() };
        all.sort_by(|(a, x), (b, y)| y.can_update().cmp(&x.can_update()).then_with(|| kind(a).name.cmp(kind(b).name)).then_with(|| kit::table::natural(&name(a), &name(b))));
        if let Some(id) = self.wanted.take() && all.iter().any(|(u, s)| file_key(&u.file) == id && *s == State::NoNumber) { self.exclude = false }
        let no_copy = |u: &Used, s: State| s != State::NoNumber && u.local_version.is_none();
        let (updates, unsaved) = (all.iter().filter(|(_, s)| s.can_update()).count(), all.iter().filter(|(u, s)| no_copy(u, *s)).count());
        // While somebody looks for a name, built-in items are looked through as well.
        let exclude = self.exclude && self.table.filter.trim().is_empty();
        let hidden = if exclude { all.iter().filter(|(_, s)| *s == State::NoNumber).count() } else { 0 };
        let rows: Vec<&(&Used, State)> = all.iter().filter(|(u, s)| match self.show { Show::All | Show::Unused => true, Show::Updates => s.can_update(), Show::NoCopy => no_copy(u, *s) }).filter(|(_, s)| !exclude || *s != State::NoNumber).collect();
        let mut free: Vec<&HeldFile> = there.iter().flat_map(|h| &h.files).filter(|f| f.used == 0 && (self.own || !f.control4)).collect();
        free.sort_by_key(|f| !f.can_remove);
        let unused = self.show == Show::Unused;
        let picked: Vec<&&(&Used, State)> = rows.iter().filter(|(u, _)| self.table.selected.contains(&file_key(&u.file))).collect();
        // How many updates there are is known only when the online database has answered for all, or this computer has them.
        let known = check.is_some_and(|c| c.failed == 0) && !net.busy;

        // ---- find, filter, update
        let wide = ui.available_width() >= 900.0;
        let mut find = std::mem::take(&mut self.table.filter);
        let search = |ui: &mut Ui, find: &mut String, w: f32| { controls::start_here(controls::search(ui, find, "Find a driver or agent", w)); };
        // Bars touch each other, also when one of them has ids of its own.
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
        if !wide { ui.push_id("find", |ui| controls::toolbar(ui, |ui| search(ui, &mut find, 0.0))); }
        controls::toolbar(ui, |ui| {
            let (a, b, c) = (format!("All ({})", all.len() - if self.exclude { all.iter().filter(|(_, s)| *s == State::NoNumber).count() } else { 0 }), if known || updates > 0 { format!("Updates ({updates})") } else { "Updates".into() }, format!("Only on the controller ({unsaved})"));
            let d = match &there { Some(h) => format!("Not used ({})", h.can_remove), None => "Not used".to_string() };
            let list = [(Show::All, a.as_str()), (Show::Updates, &b), (Show::NoCopy, &c), (Show::Unused, &d)];
            const TIPS: [&str; 4] = ["", "", "The controller has these and this computer has no copy. They work as they are. Copy them to this computer to keep a spare.", "Driver files on the controller that no device uses."];
            // The button takes its room first, then the filters; what is left is the find box.
            let up: Vec<String> = picked.iter().filter(|(_, s)| s.can_update()).map(|(u, _)| u.file.clone()).collect();
            let can: Vec<&&&(&Used, State)> = picked.iter().filter(|(_, s)| *s != State::NoNumber).collect();
            let go: Vec<String> = free.iter().filter(|f| f.can_remove && self.unused.selected.contains(&file_key(&f.file))).map(|f| f.file.clone()).collect();
            let everything = self.table.selected.is_empty() && updates > 1;
            let text = if unused { if go.len() > 1 { format!("Remove {} from the Controller...", go.len()) } else { "Remove from the Controller...".into() } }
                else if everything { format!("Update all {updates}...") } else if up.len() > 1 { format!("Update {} Drivers...", up.len()) } else { "Update Driver...".into() };
            let width = |ui: &Ui, s: &str| ui.painter().layout_no_wrap(s.to_string(), kit::theme::body_medium(), colors().text).size().x;
            let button = width(ui, &text) + 28.0 + kit::sizes().icon + 5.0;
            let tabs: f32 = list.iter().map(|(_, s)| width(ui, s) + 22.0).sum::<f32>() + 8.0;
            if wide { search(ui, &mut find, (ui.available_width() - button - tabs - 16.0).max(110.0)) }
            let changed = if ui.available_width() > button + tabs {
                let at = ui.cursor().min;
                let hit = controls::segments(ui, &mut self.show, &list);
                let mut x = at.x;
                for ((_, s), tip) in list.iter().zip(TIPS) {
                    let r = egui::Rect::from_min_size(egui::pos2(x, at.y), egui::vec2(width(ui, s) + 22.0, kit::sizes().bar));
                    x = r.right();
                    if !tip.is_empty() { ui.interact(r, ui.scope_id().with(("tip", *s)), Sense::hover()).on_hover_text(tip); }
                }
                hit
            } else { controls::choice(ui, "Show", &mut self.show, &list, (ui.available_width() - button - 14.0).clamp(90.0, 230.0)) };
            if changed { self.table.selected.clear(); self.unused.selected.clear() }
            if unused {
                if controls::button_with(ui, Icon::Delete, &text, Tone::Danger, !go.is_empty() && !busy, if busy { "Working on it" } else { "Select a file that can be removed from the controller" }).on_hover_text("A copy of each file is kept on this computer.").clicked() { want = Some(Want::TakeOff(go)) }
                return;
            }
            let (on, why) = if busy { (false, "Working on it") } else if everything || !up.is_empty() || can.len() == 1 { (true, "") }
                else if picked.is_empty() { (false, "Select a driver first") } else if can.is_empty() { (false, State::NoNumber.why()) } else { (false, "None of these has an update") };
            if controls::button_with(ui, Icon::Upload, &text, Tone::Primary, on, why).clicked() {
                want = Some(if everything { Want::UpdateMany(all.iter().filter(|(_, s)| s.can_update()).map(|(u, _)| u.file.clone()).collect()) } else if up.len() > 1 { Want::UpdateMany(up) } else { Want::Update(up.into_iter().next().unwrap_or_else(|| can[0].0.file.clone())) })
            }
        });
        ui.spacing_mut().item_spacing.y = gap;
        self.unused.filter = find.clone();
        self.table.filter = find;

        // ---- under the list: how many, look again, what is left out, copy
        let bar = kit::sizes().bar;
        let area = ui.available_rect_before_wrap();
        let trouble = net.error.as_ref().filter(|_| !net.busy);
        let failed = check.map_or(0, |c| c.failed);
        let tight = area.width() < 800.0;
        let lines = 1 + (tight && !unused) as usize + (!unused && !net.busy && (trouble.is_some() || failed > 0)) as usize;
        let (list, foot) = area.split_top_bottom_at_y(area.bottom() - bar * lines as f32);
        kit::pane(ui, foot, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if unused {
                return controls::toolbar(ui, |ui| {
                    controls::hint(ui, &there.as_ref().map_or(String::new(), |h| format!("{} no device uses.", count(h.can_remove, "driver file", "driver files"))));
                    if held.busy { states::busy(ui) } else if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("drivers/controller_files") }
                    controls::switch(ui, &mut self.own, "Show Control4's own too").on_hover_text("Also list the files that are part of the controller's own software. They stay on the controller.");
                });
            }
            if !net.busy && (trouble.is_some() || failed > 0) { ui.push_id("trouble", |ui| controls::toolbar(ui, |ui| {
                Icon::Offline.show_with(ui, kit::sizes().icon, colors().muted);
                let (text, why) = match trouble { Some(e) => (offline(e), match &e.detail { Some(d) => format!("{}\n{d}", e.message), None => e.message.clone() }), None => (if failed == 1 { "1 driver could not be checked online.".into() } else { format!("{failed} drivers could not be checked online.") }, String::new()) };
                let h = controls::hint(ui, &text);
                if !why.is_empty() { h.on_hover_text(why); }
                if controls::link(ui, "Try again").clicked() { cx.ops.refresh("drivers/check_online") }
            })); }
            let mut copy = |ui: &mut Ui| {
                let save: Vec<String> = picked.iter().map(|(u, _)| u.file.clone()).collect();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| if controls::button_with(ui, Icon::Backup, if save.is_empty() { "Copy all to this computer" } else { "Copy to this computer" }, Tone::Normal, !busy, "Working on it").on_hover_text("Copies driver files from the controller to this computer. Every version is kept. The controller is not changed.").clicked() { want = Some(Want::SaveHere(save)) });
            };
            controls::toolbar(ui, |ui| {
                let shown = count(rows.len(), "driver or agent", "drivers and agents");
                controls::hint(ui, &match hidden { 0 => format!("{shown}."), 1 => format!("{shown}. 1 built-in item is left out."), n => format!("{shown}. {n} built-in items are left out.") });
                if net.busy { states::busy(ui) } else if controls::icon_button(ui, Icon::Refresh, "Look for updates again").clicked() { cx.ops.refresh("drivers/check_online"); cx.ops.refresh("drivers/in_project") }
                if !tight { controls::switch(ui, &mut self.exclude, "Exclude built-in items").on_hover_text(BUILT_IN); copy(ui) }
            });
            if tight { ui.push_id("second", |ui| controls::toolbar(ui, |ui| { controls::switch(ui, &mut self.exclude, "Exclude built-in items").on_hover_text(BUILT_IN); copy(ui) })); }
        });

        // ---- the list
        if unused { kit::pane(ui, list, |ui| {
            let c = colors();
            if there.is_none() {
                if held.busy || held.error.is_none() { return states::loading(ui, "Reading the files on the controller...") }
                match states::offer(ui, Icon::Warning, "The controller did not list its driver files", NO_FILES, &[(Icon::Refresh, "Try again"), (Icon::Info, "Show details")]) { Some(0) => cx.ops.refresh("drivers/controller_files"), Some(_) => self.details = true, None => {} }
                return
            }
            let show: &[usize] = if ui.available_width() < 620.0 { &[0, 1, 2] } else if ui.available_width() < 860.0 { &[0, 1, 2, 3] } else { &[0, 1, 2, 3, 4, 5] };
            let cols: Vec<Column> = show.iter().map(|&i| HELD[i]).collect();
            let out = self.unused.view(&cols, free.len(), |r| file_key(&free[r].file)).drag("driver")
                .icon(|r| kit::Kind::of(&facts("", "", &free[r].name, &free[r].file, free[r].kind == "agent")).look())
                .mark(|r| (!free[r].can_remove).then_some((Icon::Lock, "Stays on the controller")))
                .number(|r, i| if show[i] == 4 { crate::data::day(&free[r].modified) } else { None })
                .tone(|r| (!free[r].can_remove).then_some(c.muted))
                .text(|r, i| { let f = free[r]; match show[i] { 0 => if f.name.is_empty() { f.file.as_str() } else { &f.name }.into(), 1 => if f.can_remove { "Not used" } else { "Built in" }.into(), 2 => f.version.as_str().into(), 3 => f.creator.as_str().into(), 4 => kit::when::written(&f.modified).into(), _ => f.file.as_str().into() } })
                .empty("Every driver file on the controller is used by a device, or is part of the controller's own software.").show(ui);
            let marked = &self.unused.selected;
            out.menu(|ui, id| if marked.len() > 1 && marked.contains(&id) {
                let l: Vec<_> = free.iter().filter(|f| marked.contains(&file_key(&f.file))).collect();
                let go: Vec<String> = l.iter().filter(|f| f.can_remove).map(|f| f.file.clone()).collect();
                if menu::item_with(ui, Icon::Delete, &if go.is_empty() { "Remove from the Controller...".to_string() } else { format!("Remove {} from the Controller...", go.len()) }, "", None, if go.is_empty() { "None of these files can be removed" } else { "" }).clicked() { want = Some(Want::TakeOff(go)) }
                if menu::item(ui, Icon::Backup, &format!("Copy {} from the controller to this computer", l.len()), "").on_hover_text("The controller is not changed.").clicked() { want = Some(Want::SaveHere(l.iter().map(|f| f.file.clone()).collect())) }
            } else if let Some(f) = free.iter().find(|f| file_key(&f.file) == id) {
                if menu::item_with(ui, Icon::Delete, "Remove from the Controller...", "", None, &f.why_not).clicked() { want = Some(Want::TakeOff(vec![f.file.clone()])) }
                if menu::item(ui, Icon::Backup, "Copy from the controller to this computer", "").on_hover_text("The controller is not changed.").clicked() { want = Some(Want::SaveHere(vec![f.file.clone()])) }
                if menu::item(ui, Icon::Search, "Show it under Find a Driver", "").clicked() { want = Some(Want::Look(f.file.clone())) }
            });
        }) } else { kit::pane(ui, list, |ui| {
            let c = colors();
            let show = columns(ui.available_width());
            // Where it is tight the name gets the room; the full words are told when the pointer rests on the cell.
            let tight = ui.available_width() < 700.0;
            let cols: Vec<Column> = show.iter().map(|&i| Column { width: if tight { [130.0, 0.0, 104.0, 98.0, 122.0][i.min(4)] } else { COLS[i].width }, ..COLS[i] }).collect();
            let empty = match self.show {
                Show::Updates if net.busy => "Looking for updates...",
                Show::Updates if known => "Nothing newer was found, neither online nor on this computer.",
                Show::Updates => "Nothing newer on this computer. The online database could not be asked.",
                Show::NoCopy => "This computer has a copy of every driver file of this project.",
                _ if hidden > 0 => "This project uses only what is built into the controller.",
                _ => "This project has no drivers yet.",
            };
            let out = self.table.view(&cols, rows.len(), |r| file_key(&rows[r].0.file)).drag("driver")
                .icon(|r| kind(rows[r].0).look())
                .mark(|r| match rows[r].1 { State::UpdateOnline | State::UpdateHere | State::Behind | State::Unsaved => Some((rows[r].1.icon(), rows[r].1.words())), _ => None })
                .tone(|r| match rows[r].1 { State::UpdateOnline | State::UpdateHere | State::Behind => Some(c.strong), State::NoNumber => Some(c.muted), _ => None })
                .text(|r, i| { let (u, s) = rows[r]; match show[i] {
                    0 => { let n = if u.name.is_empty() { u.file.as_str() } else { &u.name }; if u.agent { format!("{n} (agent)").into() } else { n.into() } }
                    1 => s.words().into(),
                    2 => if *s == State::NoNumber { "".into() } else { match asked(u) { Online::Has(o) => o.version.as_str().into(), Online::Without => "n/a".into(), Online::Unknown => if net.busy { "" } else { "?" }.into() } },
                    3 => u.local_version.clone().unwrap_or_default().into(), 4 => match waiting(u, there.as_deref()) { Some(t) => format!("{t} (runs {})", u.controller_version).into(), None => u.controller_version.as_str().into() }, 5 => u.used_by.len().to_string().into(), KIND => kind(u).name.into(), _ => u.file.as_str().into(),
                } })
                // The words of a cell are short; what they mean is told when the pointer rests on them.
                .cell(|ui, r, i| {
                    let (u, s) = rows[r];
                    let unknown = *s != State::NoNumber && !net.busy && matches!(asked(u), Online::Unknown);
                    let two = waiting(u, there.as_deref()).map(|t| format!("The file on the controller is version {t}. The devices still run version {}.", u.controller_version));
                    let tip = match show[i] { THERE if two.is_some() => two.as_deref().unwrap_or(""), 0 if tight => s.why(), STATUS => s.why(), ONLINE if unknown => "The online database could not be asked", ONLINE if *s != State::NoNumber && matches!(asked(u), Online::Without) => "The online database does not have this driver", _ => return false };
                    let r = ui.max_rect();
                    ui.interact(r, ui.scope_id().with("tip"), Sense::hover()).on_hover_text(tip);
                    false
                })
                .empty(empty).show(ui);
            if let Some((u, _)) = out.activated.and_then(|id| rows.iter().find(|(u, _)| file_key(&u.file) == id)) {
                // It goes to what uses the driver. An update is never one careless double-click away.
                want = match &u.used_by[..] { [b] => Some(Want::Item(b.id, b.kind == "agent")), _ => Some(Want::Info) }
            }
            let marked = &self.table.selected;
            out.menu(|ui, id| if marked.len() > 1 && marked.contains(&id) {
                let l: Vec<_> = rows.iter().filter(|(u, _)| marked.contains(&file_key(&u.file))).collect();
                let up: Vec<String> = l.iter().filter(|(_, s)| s.can_update()).map(|(u, _)| u.file.clone()).collect();
                if menu::item_with(ui, Icon::Upload, &if up.is_empty() { "Update Drivers...".to_string() } else { format!("Update {}...", crate::data::count(up.len(), "Driver", "Drivers")) }, "", None, if up.is_empty() { "None of these has another version to update to" } else { "" }).clicked() { want = Some(Want::UpdateMany(up)) }
                if menu::item(ui, Icon::Backup, &format!("Copy {} from the controller to this computer", l.len()), "").on_hover_text("The controller is not changed.").clicked() { want = Some(Want::SaveHere(l.iter().map(|(u, _)| u.file.clone()).collect())) }
            } else if let Some((u, _)) = rows.iter().find(|(u, _)| file_key(&u.file) == id) {
                let lib = cx.ops.read::<crate::data::Library>("drivers", "library", json!({})).value;
                let mut row: Row = mark(merge(lib.as_deref(), Some(&*p), &[]), &mine(cx)).into_iter().find(|r| r.id == id).unwrap_or_default();
                row.online = asked(u).entry().map(|e| e.version.clone());
                if let Some(w) = row_menu(ui, &row, &Around { held: there.as_deref(), used: Some(u), manage: true, beside: &[] }) { want = Some(w) }
            });
        }) }
        if self.details {
            let text = held.error.as_ref().map_or("The controller has answered in the meantime.".to_string(), |e| match &e.detail { Some(d) => format!("{}\n{d}", e.message), None => e.message.clone() });
            let (mut copy, mut close) = (false, false);
            let open = dialog::show(ui.ctx(), "What went wrong", 480.0, |ui| { ui.add(egui::Label::new(&text).selectable(true).wrap()); }, |ui| { close = controls::primary(ui, Icon::None, "Close").clicked(); copy = controls::button(ui, Icon::Copy, "Copy").clicked(); });
            if copy { ui.ctx().copy_text(text); cx.ok("Copied") }
            if close || !open { self.details = false }
        }
        want
    }
}
const BUILT_IN: &str = "Leave out what is part of the controller's own software. While you look for a name, built-in items are looked through as well.";
/// What still works, and what may not, while the controller's file service does not answer.
pub const NO_FILES: &str = "The list of drivers in this project still works. Copying from the controller and updating may not work until it answers.";
/// Why the online versions are not known, in one line. The reason itself stands behind it: without it nobody can help.
pub fn offline(e: &AreaError) -> String {
    if no_internet(&e.message) { return "Online versions could not be checked: no internet.".into() }
    let why = e.detail.as_ref().and_then(|d| d["why"].as_str()).unwrap_or(&e.message).trim().trim_end_matches('.');
    let short: String = why.chars().take(140).collect();
    if short.is_empty() { "Online versions could not be checked.".into() } else { format!("Online versions could not be checked: {short}.") }
}
pub fn no_internet(why: &str) -> bool { why.contains("has no internet") }

/// A room name that fits on a button.
pub fn short(name: &str) -> String { if name.chars().count() <= 22 { name.into() } else { format!("{}...", name.chars().take(20).collect::<String>().trim_end()) } }

/// Every room a selection may point at: the room itself, when one is selected on another page.
pub fn room_of(selected: &[i64], p: Option<&Project>) -> Option<i64> {
    let p = p?;
    let rooms: BTreeSet<i64> = p.rooms.iter().map(|r| r.id).collect();
    let id = *selected.first()?;
    if rooms.contains(&id) { return Some(id) }
    // A device: the room it is in.
    let b = p.drivers.iter().flat_map(|d| &d.used_by).find(|b| b.id == id)?;
    if b.room_id != 0 { return rooms.contains(&b.room_id).then_some(b.room_id) }
    // The number is not known: the name says it only when no other room has it.
    let mut same = p.rooms.iter().filter(|r| r.name == b.room);
    same.next().filter(|_| same.next().is_none()).map(|r| r.id)
}
