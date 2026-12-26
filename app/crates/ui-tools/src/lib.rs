//! Tools: look into the controller, find problems, and work on the project as a whole.
//!
//! * `lib.rs`: the list of tools, commands, and what the pages share.
//! * `system.rs`: controller, memory, network, Zigbee.
//! * `toolbox.rs`: every job of the C4 ToolBox by its own word, the history export, and the troubleshooter of this computer.
//! * `watch.rs`: live events, variables that change, driver Lua.
//! * `account.rs`: Account Services, registering with the 10-digit code.
//! * `find.rs`: connections, programming, mistakes in the project, report.
//! * `console.rs`: every call the controller knows, by hand.
//! * `keep.rs`: backup, restore, compare.
//! * `about.rs`: what every page is for, when one needs it, an example, what one gets.
//! * `back.rs`: follows a controller that reboots until it answers again. `oops.rs`: errors in plain words.
//!
//! The Live Log window and the back up at the end of a session belong to the shell.
mod about;
mod account;
mod back;
mod console;
mod find;
mod keep;
mod migrate;
mod oops;
mod system;
mod setup;
mod toolbox;
mod watch;

use area::{Area, Command, Cx, Job, LiveEvent, Module, Msg, Value, json, op_set};
use egui::{Key, Modifiers, Ui};
use kit::{Icon, Node, Size, Tree, controls, pane, split, theme};
use std::sync::Arc;

pub fn module() -> Module { Module::new().area(Tools::default()).ops(op_set!(c4_area_tools)).ops(op_set!(c4_area_system)).ops(op_set!(c4_area_migrate)).ops(op_set!(c4_area_lab)) }

/// New pages go at the end: the open page is remembered by its number.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Page { #[default] Controller, Memory, Network, Zigbee, Events, Variables, Lua, Connections, Programming, Check, Console, Backup, Compare, Report, Update, Services, Logging, Account, Maintenance, ToolBox, Health, History, Reach, Ports, Support, Patches, Setup, Migrate }

/// One page, or one tab of a page.
struct Entry {
    page: Page,
    name: &'static str,
    icon: Icon,
    /// The command that opens it. These never change: an AI uses them.
    id: &'static str,
    /// What the search of the list at the left finds it by as well.
    also: &'static str,
}
const fn e(page: Page, name: &'static str, icon: Icon, id: &'static str, also: &'static str) -> Entry { Entry { page, name, icon, id, also } }

/// The groups of the list at the left; each page with its tabs (the first one is the page itself).
const LIST: &[(&str, &[(&str, &[Entry])])] = &[
    ("Controller", &[
        ("System Diagnostics", &[
            e(Page::Controller, "System Info", Icon::Controller, "tools.system", "versions state services information manager reboot restart"),
            e(Page::Memory, "Controller Performance", Icon::Sensor, "tools.memory", "memory driver use over time cpu processor processes load"),
            e(Page::Network, "Controller Networking", Icon::Network, "tools.network", "network sessions ports discovered"),
            e(Page::Setup, "Clock and Address", Icon::Clock, "tools.setup", "time date zone ntp server clock set ip address static fixed dhcp dns gateway domain snapshot configure"),
            e(Page::Services, "Services", Icon::Controller, "tools.services", "running stopped start stop restart turn on off director"),
            e(Page::Logging, "Logging", Icon::Log, "tools.logging", "log files tail level controller log"),
        ]),
        ("Update Manager", &[e(Page::Update, "Update Manager", Icon::Controller, "tools.update", "version of the controller and every device os update upgrade start")]),
        ("Account Services", &[e(Page::Account, "Account Services", Icon::Account, "tools.account_services", "manual registration code register registering unregister check in 10 digit customer control4 account remote access")]),
        ("Controller Migration", &[e(Page::Migrate, "Controller Migration", Icon::Controller, "tools.migrate", "controller migration wizard replace upgrade swap migrate project old new")]),
        ("Zigbee Health", &[e(Page::Zigbee, "Zigbee Health", Icon::Zigbee, "tools.zigbee", "signal route state mesh")]),
    ]),
    ("C4 ToolBox", &[
        ("All Jobs", &[e(Page::ToolBox, "All Jobs", Icon::AreaTools, TOOLBOX, "c4 toolbox patches light sensor thermal airplay factory restore image")]),
        ("System Health", &[e(Page::Health, "System Health", Icon::Ok, "tools.health", "inspector report processor cpu memory disk network services verdict")]),
        ("Maintenance", &[e(Page::Maintenance, "Maintenance", Icon::Restart, "tools.maintenance", "restart reboot director navigator intercom zigbee refresh toolbox debug logs fix secondary")]),
        ("Patches", &[e(Page::Patches, "Patches", Icon::Download, "tools.patches", "patch install update fix control4 certificate")]),
        ("Export History", &[e(Page::History, "Export History", Icon::History, "tools.history", "history agent events csv spreadsheet save")]),
        ("This Computer", &[
            e(Page::Reach, "Service Reachability", Icon::Wifi, "tools.reach", "troubleshooter internet control4 ovrc cloud firewall dns connection test"),
            e(Page::Ports, "Port Checker", Icon::Network, "tools.ports", "troubleshooter tcp udp port taken in use program"),
            e(Page::Support, "Support Zip", Icon::File, "tools.support", "troubleshooter logs send help"),
        ]),
    ]),
    ("Logs", &[
        ("Device Logs", &[
            e(Page::Events, "Messages", Icon::Event, "tools.events", "live events director"),
            e(Page::Lua, "Lua Output", Icon::Lua, "tools.lua", "driver lua print command"),
        ]),
        ("Variable Watch", &[e(Page::Variables, "Variable Watch", Icon::Variable, "tools.variables", "values now and before")]),
    ]),
    ("Project", &[
        ("Detective Suite", &[
            e(Page::Programming, "Programming", Icon::Event, "tools.programming", "all programming events scripts"),
            e(Page::Connections, "Connections", Icon::Bind, "tools.all_connections", "all connections bindings"),
        ]),
        ("Validate Project", &[e(Page::Check, "Validate Project", Icon::Ok, "tools.check", "check problems mistakes errors")]),
        ("Backup and Restore", &[
            e(Page::Backup, "Backups", Icon::Backup, "tools.backup", "load project back up as c4p"),
            e(Page::Compare, "Compare Projects", Icon::Compare, "tools.compare", "difference"),
        ]),
        ("Reports", &[e(Page::Report, "Reports", Icon::File, "tools.report", "system report panel report module report load schedule engraving text")]),
    ]),
    ("Advanced", &[("Command Console", &[e(Page::Console, "Command Console", Icon::Command, "tools.console", "every call the controller knows")])]),
];
/// The Tools menu, in Composer's order: command, what it says there, and the page it opens. `None`: the page of its
/// tabs that was used last. What stands in the list above and not here is found by the command search.
const MENU: &[(&str, &str, Page)] = &[
    (SYSMAN, "System Manager", Page::Controller),
    ("tools.zigbee", "Zigbee Health", Page::Zigbee),
    (DETECTIVE, "Detective Suite", Page::Programming),
    ("tools.report", "Reports", Page::Report),
    ("tools.logs", "Device Logs", Page::Events),
    ("tools.system", "System Diagnostics", Page::Controller),
    (TOOLBOX, "C4 ToolBox", Page::ToolBox),
    ("tools.maintenance", "Maintenance", Page::Maintenance),
    ("tools.update", "Update Manager", Page::Update),
    (ACCOUNT, "Account Services...", Page::Account),
    ("tools.migrate", "Controller Migration...", Page::Migrate),
    ("tools.check", "Validate Project", Page::Check),
    ("tools.backup", "Backup and Restore", Page::Backup),
    ("tools.compare", "Compare Projects", Page::Compare),
    ("tools.reach", "This Computer", Page::Reach),
    ("tools.variables", "Variable Watch", Page::Variables),
    ("tools.console", "Command Console", Page::Console),
];
/// The reports beside the System Report.
const REPORTS: &[(&str, &str, find::Paper)] = &[
    ("tools.report_panels", "Panel Report", find::Paper::Panels), ("tools.report_modules", "Module Report", find::Paper::Modules),
    ("tools.report_loads", "Load Schedule", find::Paper::Loads), ("tools.report_engraving", "Keypad Engraving", find::Paper::Engraving),
];
/// Composer's System Manager is the list of the controllers on the network, which stands in Network Tools.
const SYSMAN: &str = "tools.c4.sysman";
/// Composer's C4 ToolBox, with its key.
const TOOLBOX: &str = "tools.toolbox";
/// Composer's File > Clear Project. It asks first, on the page of the backups: there the way back stands.
const CLEAR: &str = "tools.clear_project";
/// Registering the old way: Composer's window of this name. OvrC's way starts from a button on its page.
const ACCOUNT: &str = "tools.account_services";
/// Composer's Detective Suite: it opens with the programming.
const DETECTIVE: &str = "tools.detective";
/// The switch under the list: pages that are for experts only stand in the list and in the menu.
const EXPERT: &str = "tools.expert";
fn for_experts(p: Page) -> bool { p == Page::Console }
/// Reads of a page that can take long. Left: they stop, so that what is looked at now does not wait behind them.
fn reads(p: Page) -> &'static [&'static str] {
    match p {
        Page::Programming => &["tools/programming"], Page::Connections => &["tools/connections"], Page::Check => &["tools/check", "find/problems"], Page::Compare => &["tools/compare"],
        Page::Network => &["tools/devices", "connections/available"], Page::Zigbee => &["tools/zigbee"], Page::Health => &["tools/controller_health"], Page::Patches => &["tools/toolbox_patches"], Page::Variables => &["tools/variables"], _ => &[],
    }
}
type Group = (&'static str, &'static [Entry]);
fn groups() -> impl Iterator<Item = &'static Group> { LIST.iter().flat_map(|(_, l)| l.iter()) }
fn entries() -> impl Iterator<Item = &'static Entry> { groups().flat_map(|(_, t)| t.iter()) }
/// The page this one is a tab of (or is itself).
fn head(p: Page) -> &'static Group { groups().find(|(_, t)| t.iter().any(|e| e.page == p)).unwrap() }
fn entry(p: Page) -> &'static Entry { entries().find(|e| e.page == p).unwrap() }
fn node_id(p: Page) -> i64 { p as i64 + 1 }

#[derive(Default)]
pub struct Tools {
    page: Page,
    /// The page was restored from the settings.
    started: bool,
    tree: Tree,
    nodes: Vec<Node>,
    system: system::System,
    watch: watch::Watch,
    find: find::Find,
    console: console::Console,
    account: account::Account,
    keep: keep::Keep,
    toolbox: toolbox::ToolBox,
    setup: setup::Setup,
    migrate: migrate::Migrate,
    saves: Saves,
    /// The tab of Device Logs that was open last.
    log: Option<Page>,
    /// The last picture this was in.
    drawn: u64,
    /// What an AI asks for in Account Services.
    asked: Option<String>,
    /// Controllers that reboot, until they are back.
    back: back::Back,
    /// Pages for experts stand in the list too.
    expert: bool,
    /// The page that was on screen in the last picture: its slow reads are stopped when it is left.
    open: Option<Page>,
    /// The recorder of messages was asked to start.
    listens: Option<Job>,
}

impl Tools {
    /// The page on screen was left.
    fn left(&mut self, cx: &Cx) { if let Some(p) = self.open.take() { for what in reads(p) { cx.ops.leave(what) } } }
    fn go(&mut self, p: Page, cx: &mut Cx) {
        self.page = p;
        self.started = true;
        self.tree.select(node_id(head(p).1[0].page));
        if matches!(p, Page::Events | Page::Lua) { self.log = Some(p) }
        self.watch.missed();
        cx.settings.set("tools.page", p as i64);
        cx.ctx.request_repaint();
    }
    fn list(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::pane_title(ui, "Tools", |_| {});
        if self.nodes.is_empty() {
            for (n, (group, list)) in LIST.iter().enumerate() {
                let above = -(n as i64) - 1;
                if !self.expert && list.iter().all(|(_, t)| for_experts(t[0].page)) { continue }
                self.nodes.push(Node::new(above, 0, *group, Icon::Folder));
                self.tree.open.insert(above);
                for (name, tabs) in list.iter().filter(|(_, t)| self.expert || !for_experts(t[0].page)) {
                    // A page is found by its tabs too.
                    let also = tabs.iter().map(|e| format!("{} {}", e.name, e.also)).collect::<Vec<_>>().join(" ");
                    self.nodes.push(Node::new(node_id(tabs[0].page), 1, *name, tabs[0].icon).also(also));
                }
            }
        }
        let foot = ui.available_height() - theme::sizes().control - theme::sizes().pad * 2.0;
        let out = ui.allocate_ui(egui::vec2(ui.available_width(), foot.max(60.0)), |ui| { ui.set_min_height(foot.max(60.0)); self.tree.view(&self.nodes).single().show(ui) }).inner;
        controls::padded(ui, |ui| if controls::switch(ui, &mut self.expert, "Expert Tools").on_hover_text("Also shows the Command Console: every call the controller knows, by hand. Nobody needs it for normal work.").changed() { cx.settings.set(EXPERT, self.expert); self.nodes.clear() });
        // A click on the page that is open already leaves its tab as it is.
        if out.changed && let Some(p) = self.tree.one().and_then(|id| groups().find(|(_, t)| node_id(t[0].page) == id)).map(|(_, t)| t[0].page).filter(|p| head(self.page).1[0].page != *p) {
            let p = if p == Page::Events { self.log.unwrap_or(p) } else { p };
            self.go(p, cx)
        }
    }
}

/// Every page of Tools as a command; the open one has a tick.
fn pages(open: Option<Page>, expert: bool) -> Vec<Command> {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let at = open.map(|p| head(p).1[0].page);
    let mut out: Vec<Command> = MENU.iter().map(|(id, title, page)| {
        let c = Command::new(id, *title, if *id == SYSMAN { Icon::Network } else { entry(*page).icon });
        // For experts: without the switch only the search finds it.
        let c = if for_experts(*page) && !expert { c } else { c.menu("Tools") };
        // Compare Projects has a line of its own, though it is a tab.
        let here = if *page == Page::Compare || open == Some(Page::Compare) { open == Some(*page) } else { at == Some(*page) };
        let c = if open.is_some() && *id != SYSMAN { c.checked(here) } else { c };
        // Composer's keys.
        match *id {
            SYSMAN => c.key(shift, Key::S),
            "tools.zigbee" => c.key(shift, Key::Z),
            DETECTIVE => c.key(shift, Key::D),
            "tools.report" => c.key(shift, Key::R),
            TOOLBOX => c.key(shift, Key::T).about("Every job of Control4's C4 ToolBox: health, reboots, restarts, debug logs, reachability, ports, support zip."),
            "tools.logs" => c.key(shift, Key::L).or_key(shift, Key::J),
            "tools.check" => c.key(Modifiers::COMMAND, Key::F5),
            ACCOUNT => c.about("Registers the controller with the 10-digit registration code, checks it in, or unregisters it. It asks before anything is sent."),
            _ => c,
        }
    }).collect();
    // The other tabs, for the search only.
    out.extend(entries().filter(|e| !MENU.iter().any(|m| m.0 == e.id)).map(|e| {
        let name = format!("{}{}", e.name, if e.page == Page::Logging { " (Controller Log)" } else { "" });
        Command::new(e.id, if head(e.page).0 == e.name { name } else { format!("{}: {name}", head(e.page).0) }, e.icon)
    }));
    // The jobs of the ToolBox by its own words, for the search.
    out.extend(toolbox::TASKS.iter().map(|t| Command::new(t.id, format!("ToolBox: {}", t.word), t.icon).about(t.line)));
    // Composer's other reports, by their names: also for the search only.
    out.extend(REPORTS.iter().map(|(id, name, _)| Command::new(id, format!("Reports: {name}"), Icon::File)));
    out.push(Command::new(CLEAR, "Clear Project...", Icon::Delete).menu("File").key(Modifiers::COMMAND, Key::N).about("Leaves the controller with an empty project. Makes a backup first, and asks."));
    out
}

impl Area for Tools {
    fn key(&self) -> &'static str { "tools" }
    fn name(&self) -> &'static str { "Tools" }
    /// What looks at this computer needs no controller: often it is opened because none answers.
    fn alone(&self) -> bool { self.started && matches!(self.page, Page::Reach | Page::Ports | Page::Support) }
    fn icon(&self) -> Icon { Icon::AreaTools }
    fn order(&self) -> i32 { 60 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !self.started {
            let last = cx.settings.get("tools.page").and_then(Value::as_i64);
            let p = entries().map(|e| e.page).find(|p| Some(*p as i64) == last).unwrap_or_default();
            self.go(p, cx);
        }
        // Nobody told it what happened while something else was on screen.
        let now = ui.ctx().cumulative_frame_nr();
        if std::mem::replace(&mut self.drawn, now) + 1 < now { self.watch.missed() }
        if self.open != Some(self.page) { self.left(cx); self.open = Some(self.page) }
        self.saves.finish(cx);
        self.toolbox.finish(cx, &mut self.back);
        let [left, main] = split::columns(ui, "tools", [Size::Fixed(210.0, 160.0), Size::Rest(420.0)]);
        pane(ui, left, |ui| self.list(ui, cx));
        pane(ui, main, |ui| {
            self.back.ui(ui, cx);
            let (mut go, mut asked) = (None, false);
            if self.page != Page::Account && let Some(q) = &self.asked {
                controls::padded(ui, |ui| { kit::states::note(ui, Icon::Ai, q); if controls::button(ui, Icon::Account, "Open Account Services").clicked() { asked = true } });
            }
            let was = [self.system.who.clone(), self.toolbox.who.clone(), self.setup.who.clone()];
            let s = &mut self.saves;
            match self.page {
                Page::Controller => self.system.controller(ui, cx),
                Page::Setup => go = self.setup.ui(ui, cx),
                Page::Migrate => go = self.migrate.ui(ui, cx, s),
                Page::Services => self.system.services(ui, cx),
                Page::Logging => go = self.system.logging(ui, cx, s),
                Page::Memory => self.system.performance(ui, cx),
                Page::Network => self.system.network(ui, cx),
                Page::Zigbee => self.system.zigbee(ui, cx),
                Page::Update => go = self.system.update(ui, cx),
                Page::Maintenance => self.system.maintenance(ui, cx),
                Page::ToolBox => go = self.toolbox.jobs(ui, cx, s),
                Page::Health => go = self.system.health(ui, cx),
                Page::History => self.toolbox.history(ui, cx),
                Page::Patches => self.toolbox.patch_page(ui, cx, s),
                Page::Reach => go = self.toolbox.reach(ui, cx),
                Page::Ports => self.toolbox.ports(ui, cx),
                Page::Support => self.toolbox.support(ui, cx),
                Page::Events => self.watch.events(ui, cx, s),
                Page::Variables => self.watch.variables(ui, cx),
                Page::Lua => self.watch.lua(ui, cx, s),
                Page::Connections => self.find.connections(ui, cx, s),
                Page::Programming => self.find.programming(ui, cx, s),
                Page::Check => self.find.check(ui, cx),
                Page::Report => self.find.report(ui, cx, s),
                Page::Account => self.account.ui(ui, cx),
                Page::Console => self.console.ui(ui, cx, s),
                Page::Backup => go = self.keep.backup(ui, cx),
                Page::Compare => go = self.keep.compare(ui, cx),
            }
            // One choice of the controller for all pages: what was chosen on one stays chosen on the page it leads to.
            let now = [&self.system.who, &self.toolbox.who, &self.setup.who];
            if let Some(w) = now.iter().zip(&was).find(|(n, w)| **n != *w).map(|(n, _)| (*n).clone()) {
                if self.system.who.one() != w.one() || w == toolbox::Who::All { self.system.now_on(w.clone()) }
                (self.toolbox.who, self.setup.who) = (w.one(), w.one());
            }
            if let Some((id, who)) = self.system.wants.take() { self.toolbox.begin(id, who, cx); go = Some(Page::ToolBox) }
            if let Some(p) = asked.then_some(Page::Account).or(go).or_else(|| tab_pressed(ui)) { self.go(p, cx) }
        });
        self.system.dialogs(ui.ctx(), cx, &mut self.back);
        self.setup.dialogs(ui.ctx(), cx, &mut self.back);
        self.migrate.dialogs(ui.ctx(), cx);
        self.toolbox.dialogs(ui.ctx(), cx);
        self.keep.dialogs(ui.ctx(), cx);
        self.console.dialogs(ui.ctx(), cx);
    }

    /// The logs begin with the program, not when somebody opens them: what was just done has to be in there.
    fn over(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        self.expert = cx.settings.get(EXPERT).and_then(Value::as_bool).unwrap_or(false);
        self.back.over(cx);
        // Another area is on screen.
        if self.open.is_some() && self.drawn + 1 < ctx.cumulative_frame_nr() { self.left(cx) }
        if self.listens.is_none() { self.listens = Some(cx.run("tools", "events_recent", json!({ "limit": 1 }))) }
        self.migrate.over(ctx, cx, &mut self.saves);
        let asked = self.account.over(ctx, cx);
        if asked != self.asked {
            // The line in the status bar leads to Tools: then its page has to be the right one.
            let away = self.drawn != ctx.cumulative_frame_nr();
            if let Some(q) = &asked && away { kit::toast::info(ctx, format!("{q} Answer it in Tools > Account Services.")); self.go(Page::Account, cx) }
            match &asked { Some(q) => { cx.shared.notes.insert("tools", q.clone()); } None => { cx.shared.notes.remove("tools"); } }
            self.asked = asked;
            ctx.request_repaint();
        }
        // File > Load Project from another page: that page stays until a file is chosen.
        if self.drawn != ctx.cumulative_frame_nr() && self.keep.files(ctx, cx) { self.go(Page::Backup, cx); cx.publish(Msg::Show("tools")) }
    }

    fn commands(&self, _: &Cx) -> Vec<Command> { pages(Some(self.page), self.expert) }
    fn anywhere(&self) -> Vec<Command> { pages(None, self.expert) }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        if id == SYSMAN {
            cx.publish(Msg::Show("net"));
            cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.control4") });
            return;
        }
        if let Some((_, _, paper)) = REPORTS.iter().find(|r| r.0 == id) { self.find.open(*paper); return self.go(Page::Report, cx) }
        if let Some(t) = toolbox::TASKS.iter().find(|t| t.id == id) {
            return match t.way { toolbox::Way::Page(p) => self.go(p, cx), _ => { self.go(Page::ToolBox, cx); self.toolbox.begin(t.id, toolbox::Who::Here, cx) } };
        }
        let page = match id {
            // File > Load Project: the file window at once. What is chosen joins the list and is selected.
            "tools.load_file" => { self.keep.open_file(); (self.drawn + 1 >= cx.ctx.cumulative_frame_nr()).then_some(Page::Backup) }
            CLEAR => { self.keep.ask_clear(cx); Some(Page::Backup) }
            "tools.logs" => Some(self.log.unwrap_or(Page::Events)),
            DETECTIVE => Some(Page::Programming),
            _ => entries().find(|e| e.id == id).map(|e| e.page),
        };
        if let Some(p) = page { self.go(p, cx) }
    }
    /// Another area can open a page here: `Msg::Other { to: "tools", what: "open", data: "tools.lua" }`.
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Other { to: "tools", .. }) }
    /// And ask for a name for a backup that was just made: `what: "name_backup"`, `data`: its `name`.
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        let Msg::Other { what, data, .. } = m else { return };
        if what == "reboot" { self.go(Page::Maintenance, cx); return self.system.reboot_one(data["id"].as_i64().unwrap_or(0), text(&data["name"]), data["alone"] == true) }
        let data = data.as_str().unwrap_or("").to_string();
        match what { "open" => self.run(&data, cx), "name_backup" if !data.is_empty() => { self.go(Page::Backup, cx); self.keep.name_it(data, cx) } _ => {} }
    }
    /// Only these pages show what the controller does, and it always does something: the others would be drawn all day for it.
    fn events(&self) -> &'static [&'static str] { if matches!(self.page, Page::Events | Page::Variables | Page::Lua) { &["On", "tools.", "migrate."] } else { &["tools.", "migrate."] } }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        if e.name == "tools.backup" {
            // A restore or a cleared project: all that any page holds is from before.
            let whole = matches!(e.data["what"].as_str(), Some("restore" | "clear")) && e.data["state"] != "running";
            cx.ops.refresh(if whole { "" } else { "tools/backup_status" })
        } else if e.name.starts_with("migrate.") { self.migrate.on_event(e, cx) } else if e.name == "tools.levels" { self.system.levels_at(&e.data) } else if e.name == "tools.account" { self.account.on_event(e, cx) } else { self.watch.on_event(&e.name) }
    }
}

// ---------------------------------------------------------------- shared by the pages

/// Text being written to a file, and what became of it.
#[derive(Default)]
pub struct Saves(Vec<Job>);
impl Saves {
    pub fn start(&mut self, cx: &Cx, name: &str, text: impl Into<String>) { self.0.push(cx.run("tools", "save_text", json!({ "name": name, "text": text.into() }))) }
    fn finish(&mut self, cx: &Cx) {
        self.0.retain_mut(|j| match j.take() {
            None => true,
            Some(r) => { match r { Ok(v) => cx.ok(format!("Saved as {}", v["file"].as_str().unwrap_or("a file"))), Err(e) => oops::error(cx, &e) } false }
        })
    }
}

/// The title of a page with its buttons, its tabs where it has some, and the line that says what it is for.
fn title(ui: &mut Ui, p: Page, tools: impl FnOnce(&mut Ui)) {
    let (name, tabs) = head(p);
    controls::pane_title(ui, name, tools);
    if tabs.len() > 1 {
        let mut now = p;
        let all: Vec<(Page, &str)> = tabs.iter().map(|e| (e.page, e.name)).collect();
        if kit::tabs(ui, name, &mut now, &all) && now != p { ui.data_mut(|d| d.insert_temp(tab_id(), now as i64)); }
    }
    controls::padded(ui, |ui| about::about(p).line(ui));
}
fn tab_id() -> egui::Id { egui::Id::unique("tools-tab") }
/// The tab somebody pressed in this picture.
fn tab_pressed(ui: &Ui) -> Option<Page> {
    let n = ui.data_mut(|d| d.remove_temp::<i64>(tab_id()))?;
    entries().map(|e| e.page).find(|p| *p as i64 == n)
}
/// The time of something that was just reported, with its seconds.
fn clock(ms: u64) -> String { kit::when::ms(ms as i64).exact() }
fn size(bytes: f64) -> String { kit::say::size(bytes.max(0.0) as u64) }
/// "1 step", "4 steps".
fn many(n: u64, one: &str) -> String { format!("{n} {one}{}", if n == 1 { "" } else { "s" }) }
/// Text of a JSON value, without quotes.
fn text(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.clone(), Value::Bool(b) => if *b { "Yes" } else { "No" }.into(), v => v.to_string() } }
/// Keeps something made from an answer until the answer changes.
struct Made<T, R> { from: Option<Arc<T>>, made: R }
impl<T, R: Default> Default for Made<T, R> { fn default() -> Self { Made { from: None, made: R::default() } } }
impl<T, R> Made<T, R> {
    fn get(&mut self, of: &Arc<T>, make: impl FnOnce(&T) -> R) -> &R {
        if !self.from.as_ref().is_some_and(|f| Arc::ptr_eq(f, of)) { self.made = make(of); self.from = Some(of.clone()) }
        &self.made
    }
}
