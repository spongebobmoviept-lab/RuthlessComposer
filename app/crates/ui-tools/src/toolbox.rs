//! The C4 ToolBox: all its jobs by its own words, and the pages that are no part of System Diagnostics: the export of the
//! History agent, and the troubleshooter of this computer (reachability, ports, support zip).
//!
//! Its checks, restarts and what erases a controller run on the controller itself (`toolbox_run`, `toolbox_erase`), with
//! the scripts Control4 put there. What it prints is shown on the page while it comes.
use crate::back::Back;
use crate::keep::Safe;
use crate::oops::{self, Tell};
use crate::{Page, Saves, many, text, title};
use area::{AreaError, Cx, Job, Msg, Run, Value, json};
use egui::Ui;
use kit::{Ask, Column, Icon, Table, controls, dialog, states, theme};
use std::time::{Duration, Instant};

/// Which controller a page or a job is about.
#[derive(Clone, PartialEq, Default, Debug)]
pub enum Who { #[default] Here, Other(i64, String), All }
impl Who {
    /// Added to what an op is given.
    pub fn with(&self, mut args: Value) -> Value { match self { Who::Here => {} Who::Other(id, _) => args["id"] = json!(id), Who::All => args["all"] = json!(true) } args }
    /// For a page that shows one controller.
    pub fn one(&self) -> Who { if *self == Who::All { Who::Here } else { self.clone() } }
    /// " on Theater": behind what is done. Nothing for the one that is connected.
    pub fn on(&self) -> String { match self { Who::Here => String::new(), Who::Other(_, n) => format!(" on {}", short(n)), Who::All => " on every controller".into() } }
    /// The choice, only where the project has more than one controller. True: another one now.
    pub fn choose(&mut self, ui: &mut Ui, cx: &mut Cx, all: bool) -> bool {
        let v = cx.read("tools", "controllers_other", json!({})).value;
        let there: Vec<&Value> = v.iter().flat_map(|v| v["controllers"].as_array().into_iter().flatten()).collect();
        let was = self.clone();
        // It is gone from the project, or this is another project.
        if v.is_some() && match self { Who::Here => false, Who::Other(id, _) => !there.iter().any(|c| c["id"] == *id), Who::All => there.is_empty() } { *self = Who::Here }
        if !there.is_empty() {
            let names: Vec<(Who, String)> = there.iter().map(|c| { let n = text(&c["name"]); let shown = if c["online"] == false { format!("{n} (offline)") } else { n.clone() }; (Who::Other(c["id"].as_i64().unwrap_or(0), n), shown) }).collect();
            let mut list: Vec<(Who, &str)> = vec![(Who::Here, "The connected controller")];
            list.extend(names.iter().map(|(w, n)| (w.clone(), n.as_str())));
            if all { list.push((Who::All, "Every controller")) }
            let mut now = if all { self.clone() } else { self.one() };
            controls::hint(ui, "Controller");
            if controls::choice(ui, "Which controller", &mut now, &list, 200.0) { *self = now }
        }
        was != *self
    }
}

/// A name that somebody made very long, so that what stands beside it keeps its place.
pub fn short(n: &str) -> String { if n.chars().count() > 34 { format!("{}...", n.chars().take(32).collect::<String>().trim_end()) } else { n.into() } }
/// A button, and next to it what it is good for. True: pressed.
pub fn line(ui: &mut Ui, icon: Icon, button: &str, why: &str, off: &str) -> bool {
    let mut hit = false;
    ui.horizontal(|ui| {
        ui.scope(|ui| { ui.set_min_width(270.0); hit = controls::button_with(ui, icon, button, controls::Tone::Normal, off.is_empty(), off).clicked(); });
        ui.add(egui::Label::new(egui::RichText::new(why).font(theme::small()).color(theme::colors().muted)).wrap());
    });
    hit
}

/// Where a job of the ToolBox is done here.
pub enum Way {
    Page(Page),
    /// The controller does it itself. The job, the question before it where it stops something, and whether it is about one
    /// controller and not about the project.
    Script(&'static str, &'static str, bool),
    /// It erases a controller: a window of its own, where the name has to be typed.
    Erase(&'static str),
}
pub struct Task { pub id: &'static str, pub menu: &'static str, pub word: &'static str, pub icon: Icon, pub line: &'static str, pub way: Way }
const fn t(id: &'static str, menu: &'static str, word: &'static str, icon: Icon, line: &'static str, way: Way) -> Task { Task { id, menu, word, icon, line, way } }
const ZIGBEE: &str = "The Zigbee devices of the project start again: dimmers, keypads and remotes. They do not answer meanwhile.";
const INTERCOM: &str = "Every intercom and doorbell of the project starts again. A call that is on ends.";
const MENUS: &str = "The menus of every controller start again. The TV shows nothing of them meanwhile.";
const SECONDARY: &str = "Every other controller and touch screen of the project reboots. The main controller stays on. What is connected to the others does not work until they are back.";
const HARD: &str = "The processor works as hard as it can for the test, so the house can be slow meanwhile.";
const TROUBLE: &str = "Composer Troubleshooter (this computer)";
/// Every job of the C4 ToolBox, in the order of its menus and with its words.
pub const TASKS: &[Task] = &[
    t("tools.toolbox.health", "Diagnostics", "System Health", Icon::Ok, "Processor, memory, network, services and logs of a controller, with a plain verdict.", Way::Page(Page::Health)),
    t("tools.toolbox.check", "Diagnostics", "Health Check on the Controller", Icon::Controller, "The controller's own check, line by line. It also looks at its disk.", Way::Script("health", "", true)),
    t("tools.toolbox.inspector", "Diagnostics", "Inspector Report", Icon::File, "Settings, versions, services and addresses of a controller in one file. The button is on System Health.", Way::Page(Page::Health)),
    t("tools.toolbox.inspect", "Diagnostics", "Run Inspector on the Controller", Icon::Controller, "The controller looks at itself for known problems.", Way::Script("inspector", "", true)),
    t("tools.toolbox.history", "Diagnostics", "Export History", Icon::History, "What the History agent recorded, as a table for a spreadsheet.", Way::Page(Page::History)),
    t("tools.toolbox.unused", "Diagnostics", "Unused Driver Files", Icon::Driver, "Lists what old drivers left behind on the controller. To remove driver files: Drivers > Manage > Not used.", Way::Script("unused", "", false)),
    t("tools.toolbox.light", "Diagnostics", "Ambient Light Sensor", Icon::Sun, "The light every sensor of the project measures now.", Way::Script("light", "", false)),
    t("tools.toolbox.thermal", "Diagnostics", "Thermal Test", Icon::Thermostat, "Whether a CORE controller gets too hot. Only for CORE controllers.", Way::Script("thermal", HARD, true)),
    t("tools.toolbox.airplay", "Diagnostics", "AirPlay 2 Chip Test", Icon::Music, "Whether the AirPlay chip answers. Only for CORE controllers.", Way::Script("airplay", "", true)),
    t("tools.toolbox.debug", "Logging", "Debug Logging On", Icon::Log, "Every program writes all it does, on one controller or on all of them.", Way::Page(Page::Maintenance)),
    t("tools.toolbox.default", "Logging", "Debug Logging Back to Default", Icon::Log, "Puts the logs back to normal, on one controller or on all of them.", Way::Page(Page::Maintenance)),
    t("tools.toolbox.logs", "Logging", "Read One Log", Icon::Log, "Pick one program, choose how much it writes, and read along.", Way::Page(Page::Logging)),
    t("tools.toolbox.reboot", "Device Operations", "Reboot a Controller", Icon::Power, "The connected one, or another one of the project.", Way::Page(Page::Maintenance)),
    t("tools.toolbox.reboot_all", "Device Operations", "Reboot All Secondary Devices", Icon::Power, "Every other controller, and the touch screens too.", Way::Script("reboot_all", SECONDARY, false)),
    t("tools.toolbox.intercom", "Device Operations", "Restart Intercom Devices", Icon::Restart, "Every intercom and doorbell of the project: calls do not go through.", Way::Script("intercom", INTERCOM, false)),
    t("tools.toolbox.zigbee", "Device Operations", "Restart Zigbee Devices", Icon::Restart, "The dimmers, keypads and remotes themselves, for example after a power cut or on a generator.", Way::Script("zigbee", ZIGBEE, false)),
    t("tools.toolbox.navigators", "Device Operations", "Restart All Navigators", Icon::Touchscreen, "The on-screen menus of every controller: they hang or show something old.", Way::Script("navigators", MENUS, false)),
    t("tools.toolbox.services", "Device Operations", "Turn Services On or Off", Icon::Controller, "Director and all the others: what each one does, Start, Stop and Restart.", Way::Page(Page::Services)),
    t("tools.toolbox.factory", "Recovery", "Factory Restore", Icon::Delete, "Erases a controller and puts it back as it came from the factory.", Way::Erase("factory")),
    t("tools.toolbox.image", "Recovery", "Device Image Updater", Icon::Download, "Installs the system of a controller anew and erases it, the project too. To go to a newer version and keep the project: Update Manager.", Way::Erase("image")),
    t("tools.toolbox.patches", "Patches", "Patches", Icon::Download, "What Control4 has mended since: what is installed on a controller, and what can be.", Way::Page(Page::Patches)),
    t("tools.toolbox.ports", TROUBLE, "Port Checker", Icon::Network, "Which ports are taken, and by which program.", Way::Page(Page::Ports)),
    t("tools.toolbox.reach", TROUBLE, "Service Reachability", Icon::Wifi, "Whether this computer reaches Control4, OvrC and the internet.", Way::Page(Page::Reach)),
    t("tools.toolbox.zip", TROUBLE, "Support Zip", Icon::File, "The logs of the last 3 days and what happened, in one file for support.", Way::Page(Page::Support)),
];
/// What erases a controller is asked: what was typed so far.
struct Erase { key: &'static str, word: &'static str, who: Who, typed: String, version: String, repository: String, /** The version is typed, not taken from the list. */ own: bool, safe: Safe }
/// Whether there is a whole backup of the open project from the last hour: nothing is erased without one. The engine
/// looks again (`toolbox_erase`).
fn fresh(backups: Option<&Value>) -> bool {
    let since = (chrono::Local::now() - chrono::Duration::hours(1)).format("%Y-%m-%dT%H:%M:%S").to_string();
    let now = backups.map(|v| text(&v["project"])).unwrap_or_default();
    backups.and_then(|v| v["backups"].as_array()).into_iter().flatten().any(|b| b["origin"] == "this" && b["copy"] != true && b["complete"] == true && text(&b["system"]).trim() == now.trim() && text(&b["made"]) >= since)
}
/// What wipes a controller and what does not, side by side.
const WIPES: &str = "This is not the Update Manager. The Update Manager keeps the project; this erases the controller and puts the system on it anew. Use it only when an update does not get through or the controller is broken.";

#[derive(Default)]
pub struct ToolBox {
    pub who: Who,
    /// The question before a job, and the job with what it is given.
    ask: Option<Ask<(&'static str, Value)>>,
    erase: Option<Erase>,
    begun: Option<Job>,
    halt: Option<Job>,
    /// What it prints is on the page. Closed: until the next one.
    shown: bool,
    /// Only the lines the controller marked red or yellow.
    wrong: bool,
    ran: bool,
    patches: Table,
    /// The question before a patch, and what is sent then.
    patch: Option<Ask<Value>>,
    looked: Option<Instant>,
    ports: Table,
    /// Every port of this computer, not only the ones the ToolBox looks at.
    every: bool,
    also: String,
    reach: Option<Job>,
    /// The last answer, and when it came.
    reached: Option<(Value, String)>,
    note: String,
    /// The report of the controller stays out of the zip.
    bare: bool,
    zip: Option<Job>,
    zipped: Option<Value>,
    /// Days back, and which severities.
    days: i64,
    severity: String,
    export: Option<Job>,
    exported: Option<Value>,
    /// How far the export and the zip are, by what they took the last time.
    takes: Option<Run>,
    /// The patch that is being installed works only after a reboot of this controller.
    then: Option<Who>,
    reboot: Option<Ask<Who>>,
    boots: Option<(Who, Job)>,
    /// The snapshot the controller makes of itself goes with the zip.
    snapshot: bool,
    shot: Option<Job>,
    shots: Option<Result<String, String>>,
}
fn done(job: &mut Option<Job>) -> Option<Result<Value, AreaError>> { let r = job.as_mut()?.take()?; *job = None; Some(r) }
/// A file that was made: where it lies, and the folder at one press.
fn made(ui: &mut Ui, cx: &Cx, head: &str, file: &str) {
    states::note(ui, Icon::Ok, &format!("{head} {file}"));
    if let Some(dir) = std::path::Path::new(file).parent().filter(|d| !d.as_os_str().is_empty()) && controls::button(ui, Icon::Folder, "Show in Folder").clicked() && let Err(e) = kit::outside::open(&dir.to_string_lossy()) { cx.error(&AreaError::conflict(e)) }
}

const EXPORT: &str = "tools.history_export";
const ZIP: &str = "tools.support_zip";
impl ToolBox {
    /// What came back, also while another page is open.
    pub fn finish(&mut self, cx: &mut Cx, back: &mut Back) {
        if let Some((who, j)) = &mut self.boots && let Some(r) = j.take() {
            match r { Ok(v) => { cx.ok(text(&v["note"])); match who { Who::Other(id, n) => back.follow(n, true, Some(*id), None), _ => back.follow("The controller", true, None, None) } } Err(e) => oops::error(cx, &e) }
            self.boots = None;
        }
        if let Some(r) = done(&mut self.shot) { self.shots = Some(match r { Ok(v) => Ok(text(&v["file"])), Err(e) => Err(oops::plain(&e).0) }); self.zip_now(cx) }
        for (busy, key) in [(self.export.is_some(), EXPORT), (self.zip.is_some() || self.shot.is_some(), ZIP)] { if busy && self.takes.is_none() { self.takes = Some(Run::start(cx.settings, key, if key == EXPORT { "Reading the history" } else { "Making the zip" })) } }
        if let Some(r) = done(&mut self.begun) { cx.ops.refresh("tools/toolbox_output"); match r { Ok(_) => self.shown = true, Err(e) => { self.then = None; oops::error(cx, &e) } } }
        if let Some(r) = done(&mut self.halt) { cx.ops.refresh("tools/toolbox_output"); if let Err(e) = r { oops::error(cx, &e) } }
        if let Some(r) = done(&mut self.reach) { match r { Ok(v) => self.reached = Some((v, kit::when::now().time())), Err(e) => oops::error(cx, &e) } }
        if let Some(r) = done(&mut self.zip) { if let Some(t) = self.takes.take() { t.end(cx.settings, r.is_ok()); } match r { Ok(v) => { cx.ok("The support zip is made"); self.zipped = Some(v) } Err(e) => oops::error(cx, &e) } }
        if let Some(r) = done(&mut self.export) { if let Some(t) = self.takes.take() { t.end(cx.settings, r.is_ok()); } match r { Ok(v) => { if v["file"].is_string() { cx.ok("The history is saved") } self.exported = Some(v) } Err(e) => oops::error(cx, &e) } }
    }
    fn zip_now(&mut self, cx: &Cx) { self.zip = Some(cx.run("tools", "support_zip", json!({ "note": self.note, "report": cx.ops.is_connected() && !self.bare }))) }
    fn run(&mut self, op: &'static str, args: Value, cx: &mut Cx) { if self.begun.is_none() { self.begun = Some(cx.run("tools", op, args)) } }
    /// A job was chosen, here, on another page or in the search. What stops something asks first.
    pub fn begin(&mut self, id: &str, who: Who, cx: &mut Cx) {
        let Some(t) = TASKS.iter().find(|t| t.id == id) else { return };
        if !cx.ops.is_connected() { return kit::toast::info(cx.ctx, "Connect to a system first") }
        match t.way {
            Way::Script(key, asks, one) => {
                let who = if one { who.one() } else { Who::Here };
                let args = who.with(json!({ "job": key }));
                if asks.is_empty() { return self.run("toolbox_run", args, cx) }
                let mut args = args;
                args["confirm"] = json!(true);
                self.ask = Some(Ask::danger(format!("{}{}?", t.word, who.on()), format!("{asks} The project is not changed. It can take some minutes."), t.word.split(' ').next().unwrap_or("Start").replace("Thermal", "Start Test"), (key, args)));
            }
            Way::Erase(key) => self.erase = Some(Erase { key, word: t.word, who: who.one(), typed: String::new(), version: String::new(), repository: "release".into(), own: false, safe: Safe::default() }),
            _ => {}
        }
    }
    pub fn dialogs(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some((args, _)) = Ask::show(&mut self.patch, ctx) { self.run("toolbox_patch_install", args, cx) }
        if let Some((who, _)) = Ask::show(&mut self.reboot, ctx) { let j = cx.run("tools", "controller_reboot", who.with(json!({ "confirm": true }))); self.boots = Some((who, j)) }
        if let Some(((_, args), _)) = Ask::show(&mut self.ask, ctx) { self.run("toolbox_run", args, cx) }
        let Some(e) = &mut self.erase else { return };
        let (mut go, mut stop) = (false, false);
        let read = cx.read("tools", "toolbox_jobs", e.who.with(json!({})));
        let name = read.value.as_ref().map(|v| text(&v["name"])).unwrap_or_default().trim().to_string();
        let there = read.value.as_ref().is_some_and(|v| v["jobs"].as_array().into_iter().flatten().any(|j| j["key"] == e.key && j["there"] == true));
        let named = kit::same_name(&e.typed, &name);
        let image = e.key == "image";
        // The project is on the connected one: it goes with it. Another controller has none of its own.
        let here = e.who == Who::Here;
        let saved = !here || fresh(cx.read("tools", "backups", json!({})).value.as_deref());
        // Only Control4's list: which devices are behind does not matter for a controller that is erased.
        let offers = if image && here && there { Some(cx.read("tools", "update_versions", json!({ "devices": false }))) } else { None };
        let versioned = !e.version.trim().is_empty();
        let open = dialog::show(ctx, &format!("{}{}?", e.word, e.who.on()), 540.0, |ui| {
            if let (None, Some(e)) = (&read.value, &read.error) { return oops::note(ui, "", e) }
            if read.value.is_none() { return states::loading(ui, "Asking the controller. Nothing is changed by this.") }
            if !there { return states::note(ui, Icon::Blocked, "This controller cannot do it: its system has no such script.") }
            if name.is_empty() { return states::note(ui, Icon::Blocked, "What this controller is called in the project cannot be told, so it is not erased from here.") }
            states::note(ui, Icon::Warning, &format!("{name} is erased. {}", if e.who == Who::Here { "The whole project on it is gone: rooms, devices, programming and settings. The house does not work until a project is loaded again." } else { "What is connected to it does not work until it is set up again." }));
            if image { controls::hint(ui, WIPES); }
            controls::hint(ui, "This cannot be undone, and nobody tried it from this program on a real controller yet.");
            if here {
                ui.add_space(theme::sizes().pad / 2.0);
                if !saved { states::note(ui, Icon::Warning, "Nothing is erased without a whole backup from the last hour.") }
                e.safe.ui(ui, cx);
                controls::hint(ui, "Afterwards the project is put back like this: connect again, register the controller if it asks for it, then Tools > Backup and Restore > Restore...");
            }
            ui.add_space(theme::sizes().pad);
            if image {
                let list: Vec<String> = offers.iter().filter_map(|o| o.value.as_ref()).flat_map(|v| std::iter::once(text(&v["current_version"])).chain(v["versions"].as_array().into_iter().flatten().filter(|x| x["here"] == true).map(|x| text(&x["version"])))).filter(|v| v.contains('.')).collect();
                if !e.own && !list.is_empty() {
                    let mut all: Vec<(String, &str)> = vec![(String::new(), "Choose a version")];
                    all.extend(list.iter().map(|v| (v.clone(), v.as_str())));
                    controls::row(ui, "Version", |ui| {
                        controls::choice(ui, "Version to install", &mut e.version, &all, 200.0);
                        if controls::link(ui, "Type another one").clicked() { e.own = true }
                    });
                } else {
                    controls::row(ui, "Version", |ui| {
                        controls::named(controls::field(ui, &mut e.version, "3.4.3.741643-res", 200.0), "Version to install");
                        if offers.as_ref().is_some_and(|o| o.busy) { states::busy(ui); controls::hint(ui, "Asking Control4 for its versions"); }
                    });
                }
                controls::row(ui, "Repository", |ui| { controls::choice(ui, "Repository to use", &mut e.repository, &[("release".to_string(), "Release"), ("experience".into(), "Experience")], 200.0); });
                controls::hint(ui, "It has to be a version that Control4 has for this controller. The one that runs now can be installed anew too. OS 4 is not installed from here.");
                ui.add_space(theme::sizes().pad);
            }
            dialog::type_name(ui, &name, &mut e.typed);
        }, |ui| {
            let off = if there && !saved { "Make a backup first" } else if !there || !named { "Type the name of the controller first" } else if image && !versioned { "Type the version first" } else { "" };
            go = controls::button_with(ui, Icon::Delete, if image { "Erase and Install" } else { "Erase Controller" }, controls::Tone::Danger, off.is_empty(), off).clicked();
            stop = controls::button(ui, Icon::Close, "Cancel").clicked();
        });
        if go && let Some(e) = &self.erase {
            let mut a = e.who.with(json!({ "job": e.key, "typed": e.typed.trim(), "confirm": true }));
            if image { a["version"] = json!(e.version.trim()); a["repository"] = json!(e.repository) }
            self.run("toolbox_erase", a, cx);
        }
        if go || stop || !open { self.erase = None }
    }
    /// What the running or the last job printed. True: one runs.
    fn printed(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) -> bool {
        let v = cx.read("tools", "toolbox_output", json!({})).value;
        let running = v.as_ref().is_some_and(|v| v["running"] == true);
        if running {
            self.shown = true;
            if self.looked.is_none_or(|t| t.elapsed() > Duration::from_millis(900)) { self.looked = Some(Instant::now()); cx.ops.refresh("tools/toolbox_output") }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            self.ran = true;
        } else if self.ran {
            // It has ended: what it was about is read again.
            self.ran = false;
            // The list of patches takes the controller 10 seconds and more: only what was installed changes it.
            let patch = v.as_ref().is_some_and(|v| v["key"] == "patch");
            if patch { cx.ops.refresh("tools/toolbox_patches") }
            cx.ops.refresh("tools/controller_health");
            // It works only after a reboot: ask for it now, not in a sentence that somebody has to remember.
            if let Some(who) = self.then.take().filter(|_| patch && v.as_ref().is_some_and(|v| v["state"] == "ok")) {
                self.reboot = Some(Ask::danger(format!("Reboot now{}?", who.on()), "The patch is installed, and it works after a reboot. Nothing on that controller works until it is back: that takes a few minutes. Later is possible too: Tools > Maintenance.", "Reboot Now", who));
            }
        }
        let Some(v) = v.filter(|v| self.shown && !text(&v["key"]).is_empty()) else { return running };
        let none = vec![];
        let lines = v["lines"].as_array().unwrap_or(&none);
        let marked = |l: &Value| matches!(l["tone"].as_str(), Some("bad" | "look"));
        let some = lines.iter().any(marked);
        let name = format!("{}, {}", text(&v["title"]), text(&v["on"]));
        controls::toolbar(ui, |ui| {
            if running { states::busy(ui) } else { let (icon, ink) = state(&text(&v["state"])); icon.show_with(ui, theme::sizes().icon, ink); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if running { if controls::button_with(ui, Icon::Stop, "Stop Waiting", controls::Tone::Normal, self.halt.is_none(), "One moment").on_hover_text("The controller may go on with it: nothing is known that ends it there").clicked() { self.halt = Some(cx.run("tools", "toolbox_stop", json!({}))) } }
                else {
                    if controls::icon_button(ui, Icon::Close, "Close the Answer").clicked() { self.shown = false }
                    if !lines.is_empty() {
                        let all = || lines.iter().map(|l| text(&l["text"]) + "\n").collect::<String>();
                        if controls::icon_button(ui, Icon::Save, "Save the Answer").clicked() { saves.start(cx, &format!("{}.txt", text(&v["title"])), all()) }
                        if controls::icon_button(ui, Icon::Copy, "Copy the Answer").clicked() { ui.ctx().copy_text(all()) }
                    }
                }
                if some { controls::switch(ui, &mut self.wrong, "Only what is marked"); }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.add(egui::Label::new(if running { format!("{name}: the controller is at it. This can take some minutes.") } else { format!("{name}: {}.", text(&v["says"])) }).truncate()); });
            });
        });
        // A heading stays only where something of it is left.
        let seen: Vec<&Value> = if self.wrong && some {
            let mut out: Vec<&Value> = vec![];
            let mut head = None;
            for l in lines { if l["head"] == true { head = Some(l) } else if marked(l) { out.extend(head.take()); out.push(l) } }
            out
        } else { lines.iter().collect() };
        if !seen.is_empty() {
            let c = theme::colors();
            let h = theme::mono().size + 5.0;
            let high = (h * seen.len() as f32 + 6.0).min((ui.available_height() * 0.5).max(120.0));
            ui.scope(|ui| {
                (ui.spacing_mut().interact_size.y, ui.spacing_mut().item_spacing.y) = (h, 0.0);
                egui::ScrollArea::both().id_salt("toolbox-lines").max_height(high).auto_shrink([false, true]).stick_to_bottom(running).show_rows(ui, h, seen.len(), |ui, rows| {
                    for l in rows.map(|r| seen[r]) {
                        let t = egui::RichText::new(text(&l["text"])).font(theme::mono());
                        let t = if l["head"] == true { t.strong().color(c.accent) } else { match l["tone"].as_str() { Some("bad") => t.color(c.danger), Some("look") => t.color(c.warn), _ => t } };
                        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); ui.add(egui::Label::new(t).selectable(true).extend()); });
                    }
                });
            });
        }
        ui.separator();
        running
    }
    /// All jobs of the ToolBox.
    pub fn jobs(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) -> Option<Page> {
        title(ui, Page::ToolBox, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/toolbox_jobs") });
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.who.choose(ui, cx, false) });
        let running = self.printed(ui, cx, saves) || self.begun.is_some();
        let on = cx.ops.is_connected();
        let has = if on { Some(cx.read("tools", "toolbox_jobs", self.who.with(json!({})))) } else { None };
        let known = has.as_ref().and_then(|h| h.value.as_ref());
        let why = has.as_ref().filter(|h| h.value.is_none()).and_then(|h| h.error.as_ref()).map(|e| e.message.clone());
        // Empty: the controller can do it.
        let off = |key: &str| -> String {
            if !on { return "Connect to a system first".into() }
            if running { return "One job at a time".into() }
            match (known, &why) {
                (Some(v), _) => if v["jobs"].as_array().into_iter().flatten().any(|j| j["key"] == key && j["there"] == true) { String::new() } else { "This controller has no script for it".into() },
                (_, Some(e)) => e.clone(),
                _ => "Asking the controller what it can do".into(),
            }
        };
        let (mut go, mut start) = (None, None);
        kit::scroll(ui, "toolbox", |ui| controls::padded(ui, |ui| {
            if let Some(e) = has.as_ref().filter(|_| why.is_some()).and_then(|h| h.error.as_ref()) { oops::note(ui, "What the controller does itself is grey here.", e) }
            else if on && known.is_none() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the controller what it can do. Until then its own jobs are grey."); }); }
            else if !on { states::note(ui, Icon::Info, "Not connected: only what looks at this computer works now.") }
            let mut menu = "";
            for t in TASKS {
                if t.menu != menu { if !menu.is_empty() { ui.add_space(theme::sizes().pad) } menu = t.menu; controls::heading(ui, menu) }
                let (word, off, line_) = match t.way {
                    Way::Page(_) => (t.word.to_string(), String::new(), t.line.to_string()),
                    Way::Script(key, asks, _) => (if asks.is_empty() { t.word.into() } else { format!("{}...", t.word) }, off(key), t.line.into()),
                    Way::Erase(key) => (format!("{}...", t.word), off(key), t.line.into()),
                };
                if line(ui, t.icon, &word, &line_, &off) { match t.way { Way::Page(p) => go = Some(p), Way::Script(..) | Way::Erase(_) => start = Some(t.id) } }
            }
        }));
        if let Some(id) = start { let who = self.who.clone(); self.begin(id, who, cx) }
        go
    }

    /// Patches of Control4: what is there, and what can be installed. One at a time.
    pub fn patch_page(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        let answer = if cx.ops.is_connected() { Some(cx.read("tools", "toolbox_patches", self.who.with(json!({})))) } else { None };
        let running = cx.read("tools", "toolbox_output", json!({})).value.is_some_and(|v| v["running"] == true) || self.begun.is_some();
        let none = vec![];
        let list = answer.as_ref().and_then(|a| a.value.clone());
        let rows = list.as_ref().and_then(|v| v["patches"].as_array()).unwrap_or(&none);
        let id = |p: &Value| kit::tree::key(&(text(&p["folder"]), text(&p["version"])));
        let one = self.patches.one().and_then(|i| rows.iter().find(|p| id(p) == i));
        let mut ask = None;
        title(ui, Page::Patches, |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/toolbox_patches") }
            if let Some(a) = &answer { a.mark(ui, cx.ops) }
            let off = match one { None => "Select a patch first", Some(p) if p["installed"] == true => "It is installed", _ if running => "One job at a time", _ => "" };
            if controls::button_with(ui, Icon::Download, "Install...", controls::Tone::Primary, off.is_empty(), off).clicked() { ask = one }
            let page = one.map(|p| text(&p["url"])).unwrap_or_default();
            if controls::button_with(ui, Icon::Open, "Read About It", controls::Tone::Normal, page.starts_with("https://"), "Select a patch first").on_hover_text("Opens the page of Control4 in your browser. It asks for your dealer login.").clicked() && let Err(e) = kit::outside::open(&page) { cx.error(&AreaError::conflict(e)) }
        });
        if let Some(p) = ask {
            let old = p["older"] == true;
            let mut args = self.who.with(json!({ "folder": p["folder"], "version": p["version"], "confirm": true }));
            if old { args["older"] = json!(true) }
            let mut t = String::from("It changes the system of the controller, and it cannot be taken off again from here. The project is not changed.");
            if old { t = format!("This one is OLDER than what is installed ({}). There is hardly a reason to do it. {t}", text(&p["has"])) }
            if p["reboot"] == true { t += " It works only after a reboot, which is asked for when it is installed." }
            if p["primary_only"] == true { t += " It is meant for the main controller only." }
            self.then = (p["reboot"] == true).then(|| self.who.one());
            self.patch = Some(Ask::danger(format!("Install {} {}{}?", text(&p["title"]), text(&p["version"]), self.who.on()), t, "Install", args));
        }
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); self.who.choose(ui, cx, false) });
        self.printed(ui, cx, saves);
        let Some(answer) = answer else { return states::empty(ui, Icon::Download, "Not connected", "Connect to a system first.") };
        let old = answer.error.clone().filter(|_| answer.value.is_some());
        if answer.tell(ui, cx.ops, "tools/toolbox_patches", "The controller asks Control4 for its patches. That takes 10 to 15 seconds; after that the list stays here.").is_none() { return }
        if let Some(e) = &old { oops::note(ui, "The list could not be read again.", e) }
        let c = theme::colors();
        const COLS: &[Column] = &[Column::new("title", "Patch", 260.0).grow(), Column::new("version", "Version", 120.0), Column::new("status", "Status", 210.0), Column::new("reboot", "Reboot", 80.0), Column::new("for", "For", 150.0)];
        self.patches.view(COLS, rows.len(), |r| id(&rows[r])).single().empty("Control4 has no patch for this controller")
            .text(|r, k| { let p = &rows[r]; match k { 0 => text(&p["title"]), 1 => text(&p["version"]), 2 => if p["older"] == true { "Older than what is installed".into() } else { text(&p["status"]) }, 3 => if p["installed"] == true { "" } else if p["reboot"] == true { "Needed" } else { "No" }.into(), _ => if p["primary_only"] == true { "Main controller" } else { "Every controller" }.into() }.into() })
            .icon(|r| if rows[r]["installed"] == true { (Icon::Ok, Some(c.ok)) } else if rows[r]["older"] == true { (Icon::Info, Some(c.muted)) } else { (Icon::Download, Some(c.accent)) }).show(ui);
    }

    pub fn history(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, Page::History, |_| {});
        if self.days == 0 { self.days = 7 }
        let busy = self.export.is_some();
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Time span", &mut self.days, &[(1, "Last 24 hours"), (7, "Last 7 days"), (30, "Last 30 days"), (365, "Everything it keeps")], 160.0);
            controls::choice(ui, "Severity", &mut self.severity, &[(String::new(), "Any severity"), ("Critical".into(), "Critical"), ("Critical:Warning".into(), "Critical and warning"), ("Warning".into(), "Warning"), ("Info".into(), "Info")], 160.0);
            if controls::button_with(ui, Icon::Save, "Export History", controls::Tone::Primary, !busy && cx.ops.is_connected(), if busy { "It is being read" } else { "Connect to a system first" }).clicked() {
                let now = chrono::Local::now().timestamp();
                let mut a = json!({ "from": now - self.days * 86_400, "to": now });
                if !self.severity.is_empty() { a["severity"] = json!(self.severity) }
                self.exported = None;
                self.export = Some(cx.run("tools", "history_export", a));
            }
        });
        if busy {
            controls::padded(ui, |ui| {
                if let Some(t) = &self.takes { t.show(ui, kit::progress::Stop::Never); }
                controls::hint(ui, "Reading the history. A long one can take some minutes. You can go to another page: a message says when it is saved.");
            });
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            return;
        }
        let Some(v) = &self.exported else { return states::empty(ui, Icon::History, "Save what the house did", "Choose a time and press Export History. The file is a table (.csv) in your downloads folder. To only look: Agents > History.") };
        controls::padded(ui, |ui| {
            match v["file"].as_str() { Some(f) => made(ui, cx, &format!("{} saved as", many(v["count"].as_u64().unwrap_or(0), "event")), f), None => states::note(ui, Icon::Info, "Nothing was recorded in this time, so no file was made. Whether the History agent records at all: Agents > History > Configuration.") }
            if let Some(n) = v["note"].as_str().filter(|n| !n.is_empty() && v["file"].is_string()) { states::note(ui, Icon::Warning, n) }
        });
    }

    pub fn reach(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        let busy = self.reach.is_some();
        title(ui, Page::Reach, |ui| if controls::button_with(ui, Icon::Refresh, if busy { "Checking..." } else { "Check Now" }, controls::Tone::Primary, !busy, "One moment").clicked() { self.reach = Some(cx.run("tools", "computer_reach", if self.also.trim().is_empty() { json!({}) } else { json!({ "also": self.also.trim() }) })) });
        controls::toolbar(ui, |ui| { controls::hint(ui, "Also check"); controls::named(controls::field(ui, &mut self.also, "www.example.com", 240.0), "An address of your own"); });
        if busy { states::loading(ui, "Asking each of them..."); return None }
        let Some((v, at)) = &self.reached else { states::empty(ui, Icon::Wifi, "Not checked yet", "Check Now opens a connection to Control4, OvrC and three big websites, and closes it at once. Nothing is sent. The list is the one of the C4 ToolBox."); return None };
        let c = theme::colors();
        let mut go = None;
        kit::scroll(ui, "reach", |ui| controls::padded(ui, |ui| {
            states::note(ui, state(&text(&v["state"])).0, &format!("{} Checked at {at}.", text(&v["says"])));
            let mut group = String::new();
            for r in v["rows"].as_array().into_iter().flatten() {
                let g = text(&r["group"]);
                if g != group { controls::heading(ui, &g); group = g }
                controls::row(ui, &text(&r["name"]), |ui| {
                    let ok = r["ok"] == true;
                    if ok { Icon::Ok.show_with(ui, theme::sizes().icon, c.ok) } else { Icon::Error.show_with(ui, theme::sizes().icon, c.danger) };
                    controls::value(ui, &if ok { format!("Reached in {} ms", text(&r["ms"])) } else { text(&r["why"]) });
                    controls::hint(ui, &format!("{}, port {}", text(&r["host"]), text(&r["port"])));
                });
            }
            ui.add_space(theme::sizes().pad);
            controls::hint(ui, "This is what this computer reaches. Whether the controller reaches Control4 by itself:");
            if controls::link(ui, "Account Services").clicked() { go = Some(Page::Account) }
        }));
        go
    }

    pub fn ports(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let answer = cx.read("tools", "computer_ports", json!({}));
        title(ui, Page::Ports, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/computer_ports") });
        let Some(v) = answer.tell(ui, cx.ops, "tools/computer_ports", "Asking this computer...") else { return };
        let c = theme::colors();
        controls::toolbar(ui, |ui| {
            controls::hint(ui, "This page is about this computer. The ports of a TV, a camera or a controller:");
            if controls::link(ui, "Ports of a Device").on_hover_text("Opens Network > Ports").clicked() { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.ports") }) }
            if controls::link(ui, "The Same List in Network").on_hover_text("Opens Network > Ports in use, with what this program needs").clicked() { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.own_ports") }) }
        });
        controls::padded(ui, |ui| {
            for n in v["needs"].as_array().into_iter().flatten() {
                let (free, mine) = (n["free"] == true, n["mine"] == true);
                let t = format!("{} {}, needed for: {}. {}", text(&n["kind"]), text(&n["port"]), text(&n["what"]), if mine { "This program has it.".to_string() } else if free { "It is free.".into() } else { format!("{} has it: close that program, or add controllers by their address.", text(&n["program"])) });
                states::note(ui, if free || mine { Icon::Ok } else { Icon::Warning }, &t);
            }
        });
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Which ports", &mut self.every, &[(false, "The ones the C4 ToolBox checks"), (true, "Every port that is taken")], 250.0);
            controls::search(ui, &mut self.ports.filter, "Search a port or a program", 0.0);
        });
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        // The number that is looked for has to be this one, not one that has it somewhere inside. It is looked for among all.
        let want: Option<u64> = self.ports.filter.trim().parse().ok();
        let every = self.every || want.is_some();
        let rows: Vec<Value> = list(if every { "ports" } else { "toolbox" }).into_iter().filter(|r| want.is_none_or(|w| r["port"] == w)).collect();
        let empty = want.map_or("No program of this name".to_string(), |w| format!("Port {w} is free: no program on this computer waits on it"));
        const COLS: &[Column] = &[Column::new("port", "Port", 100.0).right(), Column::new("status", "Status", 80.0), Column::new("program", "Program", 200.0).grow(), Column::new("pid", "PID", 90.0).right(), Column::new("what", "What for", 230.0)];
        const ALL: &[Column] = &[Column::new("port", "Port", 100.0).right(), Column::new("kind", "Type", 80.0), Column::new("program", "Program", 200.0).grow(), Column::new("pid", "PID", 90.0).right(), Column::new("from", "Open for", 230.0)];
        self.ports.view(if every { ALL } else { COLS }, rows.len(), |r| kit::tree::key(&(text(&rows[r]["port"]), text(&rows[r]["kind"]), text(&rows[r]["pid"])))).single().empty(&empty)
            .text(|r, k| { let p = &rows[r]; match k { 0 => text(&p["port"]), 1 if every => text(&p["kind"]), 1 => if p["free"] == true { "Free" } else { "Taken" }.into(), 2 => text(&p["program"]), 3 => text(&p["pid"]), _ if !every => text(&p["what"]), _ => if p["only_here"] == true { "This computer only" } else { "The whole network" }.into() }.into() })
            .icon(|r| { let p = &rows[r]; if !every && p["free"] == true { (Icon::Ok, Some(c.ok)) } else if !every && p["program"] != "this program" { (Icon::Warning, Some(c.warn)) } else { (Icon::Network, (p["program"] == "this program").then_some(c.ok)) } }).show(ui);
    }

    pub fn support(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, Page::Support, |_| {});
        let there = cx.ops.is_connected();
        let busy = self.zip.is_some() || self.shot.is_some();
        kit::scroll(ui, "support", |ui| controls::padded(ui, |ui| {
            controls::heading(ui, "What happened?");
            controls::lines(ui, &mut self.note, "What happened", "What did you do, what did you expect, what came instead, and at what time", 6);
            ui.add_space(theme::sizes().pad / 2.0);
            if there { let mut with = !self.bare; if controls::switch(ui, &mut with, "Put the Inspector report of the controller in it").changed() { self.bare = !with }
                controls::switch(ui, &mut self.snapshot, "With the controller's snapshot").on_hover_text("Every log of the controller itself, as a second zip next to this one. Control4's support asks for it. It takes some minutes and can hold names and addresses of the house.");
            }
            ui.add_space(theme::sizes().pad / 2.0);
            ui.horizontal(|ui| {
                if controls::button_with(ui, Icon::Save, if busy { "Making It..." } else { "Make Support Zip" }, controls::Tone::Primary, !busy, "One moment").clicked() {
                    (self.zipped, self.shots) = (None, None);
                    // The snapshot first: it takes the longest, and the zip is made in any case.
                    if there && self.snapshot { self.shot = Some(cx.run("tools", "controller_snapshot", json!({}))) } else { self.zip_now(cx) }
                }
            });
            if busy {
                if let Some(t) = &self.takes { t.show(ui, kit::progress::Stop::Never); }
                controls::hint(ui, if self.shot.is_some() { "The controller packs its own logs. This takes half a minute to some minutes. You can go on working." } else { "Collecting the logs of this computer and the report." });
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            ui.add_space(theme::sizes().pad);
            if let Some(v) = &self.zipped {
                made(ui, cx, "Saved as", &text(&v["file"]));
                controls::row(ui, "In it", |ui| controls::value(ui, &v["holds"].as_array().into_iter().flatten().map(text).collect::<Vec<_>>().join(", ")));
                for l in v["left_out"].as_array().into_iter().flatten() { controls::hint(ui, &text(l)); }
            }
            match &self.shots {
                Some(Ok(f)) if !busy => made(ui, cx, "The snapshot of the controller is a file of its own. Send both:", f),
                Some(Err(e)) => states::note(ui, Icon::Warning, &format!("The controller made no snapshot: {e} The zip is made without it.")),
                _ => {}
            }
            controls::heading(ui, "Who it is for");
            controls::hint(ui, "For whoever helps you with this program, and for Control4's support when they ask for logs. Nobody gets it by itself.");
            controls::heading(ui, "What goes in");
            for l in ["What you write above, and what kind of computer this is.", "The log of this program of the last 3 days. The logs on the controller itself come with its snapshot, or read them in System Diagnostics > Logging.", "Passwords, certificates, keys and mail addresses are taken out. Names of rooms and devices, and addresses on the network, stay in.", "Nothing is sent. The file is put in your downloads folder: you decide who gets it."] { controls::hint(ui, l); }
        }));
    }
}
/// The icon and the colour of a verdict.
pub fn state(s: &str) -> (Icon, egui::Color32) {
    let c = theme::colors();
    match s { "ok" => (Icon::Ok, c.ok), "look" => (Icon::Warning, c.warn), "bad" => (Icon::Error, c.danger), _ => (Icon::Info, c.muted) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_whole_backup_of_this_project_from_the_last_hour_counts() {
        let at = |min: i64| (chrono::Local::now() - chrono::Duration::minutes(min)).format("%Y-%m-%dT%H:%M:%S").to_string();
        let list = |origin: &str, system: &str, whole: bool, min: i64| json!({ "project": "Lake House", "backups": [{ "origin": origin, "system": system, "complete": whole, "made": at(min) }] });
        assert!(fresh(Some(&list("this", "Lake House", true, 5))));
        for bad in [list("this", "Lake House", true, 90), list("this", "Lake House", false, 5), list("other", "Lake House", true, 5), list("this", "Beach House", true, 5)] { assert!(!fresh(Some(&bad)), "{bad}") }
        assert!(!fresh(None));
    }
}
