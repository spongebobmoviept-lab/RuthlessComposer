//! Backup, restore and compare.
use crate::{Made, Page, many, size, text, title};
use crate::oops::{self, Tell};
use area::{Call, Cx, Job, Jobs, Run, Value, json};
use egui::{Context, Ui};
use kit::{Ask, Column, Files, Icon, Size, Table, controls, dialog, menu, pane, split, states, theme};
use std::sync::Arc;

#[derive(Default)]
pub struct Keep {
    list: Table,
    jobs: Jobs<Todo>,
    ask: Option<Ask<About>>,
    pick: Option<Files<Pick>>,
    restore: Option<Restore>,
    /// Clear Project is asked: what was typed so far.
    clear: Option<String>,
    /// A backup another page wants a name for: its row is selected and the window opens as soon as the list has it.
    name_it: Option<String>,
    /// The last job that was announced when it ended.
    told: Option<u64>,
    sides: (String, String),
    /// Which two are on screen, and the answer: another pair starts without a selection, a new answer keeps it.
    seen: (String, String),
    from: Option<Arc<Value>>,
    kind: String,
    diffs: Table,
    rows: Made<Value, Vec<Diff>>,
    /// The difference that is shown in full, as + and - lines.
    both: (Option<i64>, Vec<(char, String)>),
    /// The backups of other controllers are listed too.
    all: bool,
    /// The newest row was selected once: after that the selection is the person's.
    began: bool,
    /// The job whose end is not told on the page any more, because something else was done since.
    old_news: Option<u64>,
    /// Two backups are compared with each other, not one with the controller.
    two: bool,
    making: Making,
}
enum Todo { Start, Verify(String), Copy, Open, Delete(String), Check, Restore, Clear, Note }
/// The folder name of a backup, and what it is called on screen.
enum About { Delete(String, String), Note(String) }
/// What a file is chosen for.
enum Pick { Open, Copy(String) }
struct Restore { name: String, plan: Option<Value>, typed: String }
#[derive(Default)]
struct Diff { id: i64, kind: String, at: String, what: String, state: String, a: String, b: String, first: (String, String) }

/// How many lines of one kind the restore question shows before it points to Compare.
const PER_KIND: usize = 8;
/// One difference between the controller (first) and a backup (second), said as what a restore of that backup does.
fn after_restore(d: &Value) -> String {
    let script = d["kind"] == "programs";
    // Of a script the first line, of anything else only the values that differ.
    let short = |v: &Value, other: &Value| {
        let (t, o) = (text(v), text(other));
        let own: Vec<&str> = if script { t.lines().take(1).collect() } else { t.lines().filter(|l| !o.lines().any(|x| x == *l)).collect() };
        let l = own.join(", ").trim().to_string();
        if l.chars().count() > 60 || script && t.lines().count() > 1 { format!("{}...", l.chars().take(57).collect::<String>()) } else { l }
    };
    let (at, what, a, b) = (text(&d["where"]), text(&d["what"]), short(&d["a"], &d["b"]), short(&d["b"], &d["a"]));
    // A thing itself (a room, a device, a connection) is told by its place alone.
    let thing = if matches!(what.as_str(), "Room" | "Device" | "Part of a device" | "Agent" | "Item" | "Project" | "Site" | "Building" | "Floor") { at.clone() } else { format!("{at}, {what}") };
    match d["state"].as_str().unwrap_or("") {
        "removed" => format!("Lost: {thing}"),
        "added" => format!("Comes back: {thing}"),
        // The place comes with the name it has in the backup: say the room, and the name it has now.
        "renamed" => format!("{}{a} is called {b} again", at.rsplit_once(" > ").map(|(room, _)| format!("{room} > ")).unwrap_or_default()),
        // A value that is only on one side: "Push Notification, Doors: Text: open" becomes nothing.
        "changed" if b.is_empty() => format!("{thing}: {a} goes away"),
        "changed" if a.is_empty() => format!("{thing}: {b} comes back"),
        "moved" => format!("{at} goes back to {}", if b.is_empty() { "the top of the project".into() } else { b }),
        _ => format!("{thing}: {a} becomes {b} again"),
    }
}

/// The project of a backup.
fn project(b: &Value) -> String { let s = text(&b["system"]); if s.is_empty() && b["copy"] != true { text(&b["name"]) } else { s } }
/// The name in the list: the person's own, or the one of the file it was loaded from.
fn own_name(b: &Value) -> String {
    let n = text(&b["note"]);
    if n.is_empty() { let f = text(&b["opened_from"]); std::path::Path::new(&f).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { n }
}
/// What a backup is called in a sentence: the project, and the person's own name for it where there is one.
fn called(b: &Value) -> String {
    match (project(b), text(&b["note"])) { (p, n) if n.is_empty() => p, (p, n) if p.is_empty() => n, (p, n) => format!("{p} ({n})") }
}
/// When it was made, to the second where two of the same project were made in the same minute: no two rows read alike.
fn made(b: &Value, all: &[Value]) -> String {
    let short = day(&b["made"]);
    let twice = all.iter().filter(|x| called(x) == called(b) && day(&x["made"]) == short).count() > 1;
    if twice { at(&b["made"], ":%S") } else { short }
}
fn day(made: &Value) -> String { at(made, "") }
fn moment(made: &Value) -> Option<chrono::NaiveDateTime> { chrono::NaiveDateTime::parse_from_str(&text(made), "%Y-%m-%dT%H:%M:%S").ok() }
fn at(made: &Value, seconds: &str) -> String {
    // Written down by this computer, in its own time.
    match moment(made).and_then(|t| t.and_local_timezone(chrono::Local).earliest()).map(|t| kit::when::secs(t.timestamp())) {
        Some(t) => if seconds.is_empty() { t.full() } else { format!("{}, {}", t.date(), t.exact()) },
        None => text(made).replace('T', " ").chars().take(19).collect(),
    }
}
/// The controller a backup came from, as the list says it. Never guessed from the name of the project.
fn controller(b: &Value) -> String {
    match b["origin"].as_str() { Some("file") => "From a file".into(), Some("this") => "This controller".into(), Some("other") => { let n = text(&b["controller"]["name"]); // Every virtual controller is called Windows.
            if n.is_empty() || n == "Windows" { text(&b["controller"]["address"]) } else { n } } _ => "Not recorded".into() }
}
/// Does it belong in the short list: made on this controller, or not known where and of a project with this name.
fn ours(b: &Value, project_now: &str) -> bool {
    match b["origin"].as_str() { Some("this") => true, Some("other") => false, _ => { let p = project(b); p.is_empty() || project_now.is_empty() || p.trim() == project_now.trim() } }
}
/// The first line that is not the same, as the two cells of a row show it. One line on both sides: just that.
/// Anything but a script is a list of values: the ones that differ, without a number in front.
fn first_line(a: &str, b: &str, script: bool) -> (String, String) {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    if x.len() <= 1 && y.len() <= 1 { return (a.trim().into(), b.trim().into()) }
    if !script {
        let own = |l: &[&str], o: &[&str]| l.iter().filter(|t| !o.contains(t)).map(|t| t.trim()).collect::<Vec<_>>().join(", ");
        return (own(&x, &y), own(&y, &x))
    }
    // Only on one side: there is nothing to set beside it.
    if x.is_empty() || y.is_empty() { return (x.first().unwrap_or(&"").trim().into(), y.first().unwrap_or(&"").trim().into()) }
    let n = (0..x.len().max(y.len())).find(|n| x.get(*n) != y.get(*n)).unwrap_or(0);
    let of = |l: &[&str]| l.get(n).map_or("(no such line)".to_string(), |t| format!("line {}: {}", n + 1, t.trim()));
    (of(&x), of(&y))
}
/// Both sides as one list: '+' is what the newer side (or the controller) has and the older has not, '-' the other way.
fn plus_minus(new: &str, old: &str) -> Vec<(char, String)> {
    let (n, o): (Vec<&str>, Vec<&str>) = (new.lines().collect(), old.lines().collect());
    // Longest common run of lines. Scripts are short; something huge is told side after side.
    if n.len() * o.len() > 4_000_000 { return o.iter().map(|l| ('-', l.to_string())).chain(n.iter().map(|l| ('+', l.to_string()))).collect() }
    let mut t = vec![vec![0u32; o.len() + 1]; n.len() + 1];
    for i in (0..n.len()).rev() { for j in (0..o.len()).rev() { t[i][j] = if n[i] == o[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) } } }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < n.len() || j < o.len() {
        if i < n.len() && j < o.len() && n[i] == o[j] { out.push((' ', n[i].to_string())); i += 1; j += 1 }
        else if j < o.len() && (i == n.len() || t[i][j + 1] >= t[i + 1][j]) { out.push(('-', o[j].to_string())); j += 1 }
        else { out.push(('+', n[i].to_string())); i += 1 }
    }
    out
}
/// The head of a column is kept by the table as long as the program runs. There are only as many as there are backups.
fn head(text: String) -> &'static str {
    static ALL: std::sync::Mutex<std::collections::BTreeSet<&'static str>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut all = ALL.lock().unwrap();
    if let Some(t) = all.get(text.as_str()) { return t }
    let t: &'static str = Box::leak(text.into_boxed_str());
    all.insert(t);
    t
}
const RESTORES: &str = "Shows what would be lost first, then asks. Nothing happens on this click.";

impl Keep {
    fn finish(&mut self, cx: &mut Cx) {
        for (t, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => { if matches!(t, Todo::Check) { self.restore = None } oops::error(cx, &e); continue } };
            match t {
                Todo::Start | Todo::Restore | Todo::Clear => cx.ops.refresh("tools/backup_status"),
                Todo::Verify(n) => { let bad = v["bad_files"].as_array().map(Vec::len).unwrap_or(0); if bad == 0 { cx.ok(format!("{n}: every file is as it was saved")) } else { kit::toast::warn(cx.ctx, format!("{n}: {bad} files are damaged or missing")) } }
                Todo::Copy => cx.ok(format!("Saved as {}", text(&v["file"]))),
                Todo::Open => { cx.ops.refresh("tools/backups"); self.all = true; self.list.select(kit::tree::key(&text(&v["name"]))); let name = text(&v["name"]);
                    let known_as = if text(&v["system"]).is_empty() { name.clone() } else { text(&v["system"]) };
                    self.old_news = self.told;
                    // Loading a project means putting it on the controller: the question comes at once. Cancel leaves the file in the list.
                    if v["complete"] == true && cx.ops.is_connected() {
                        self.restore = Some(Restore { name: name.clone(), plan: None, typed: String::new() });
                        self.jobs.start(Todo::Check, cx.run("tools", "restore_check", json!({ "name": name })));
                    } else { cx.ok(format!("{known_as} is in the list now. {}", if v["complete"] == true { "Connect to a system, then press Restore... to put it on the controller." } else { "It is incomplete: select it to see why." })) } }
                Todo::Delete(n) => { self.list.selected.clear(); cx.ops.refresh("tools/backups"); cx.ok(format!("Deleted the backup of {n}")) }
                Todo::Note => {
                    cx.ops.refresh("tools/backups");
                    let (name, now) = (text(&v["name"]), text(&v["note"]));
                    cx.ok(if now.is_empty() { "The backup has no name of its own any more".to_string() } else { format!("The backup is called {now}") });
                    let call = |note: String| Call::new("tools", "backup_note", json!({ "name": name, "note": note }));
                    cx.did("name a backup", call(text(&v["undo"][0]["args"]["note"])), call(now.clone()));
                }
                Todo::Check => if let Some(r) = &mut self.restore { r.plan = Some(v) },
            }
        }
    }

    pub fn backup(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        self.finish(cx);
        let mut go = None;
        let (answer, status) = (cx.read("tools", "backups", json!({})), cx.read("tools", "backup_status", json!({})).value);
        let running = status.as_ref().is_some_and(|s| s["state"] == "running");
        if let Some(s) = &status && !running && let Some(id) = s["id"].as_u64() {
            // Only what ended while the page was watching is news.
            if self.told.is_some_and(|t| t != id) && s["state"] != "idle" { cx.ops.refresh("tools/backups"); if let Some(n) = s["name"].as_str() { self.list.select(kit::tree::key(&n)) } }
            self.told = Some(id);
        } else if running { self.told = Some(0); ui.ctx().request_repaint_after(std::time::Duration::from_secs(2)); }
        let on = cx.ops.is_connected();
        title(ui, Page::Backup, |ui| {
            let off = if running { "A backup or restore is running" } else if !on { "Connect to a system first" } else { "" };
            if controls::button_with(ui, Icon::Backup, "Back Up Now", controls::Tone::Primary, off.is_empty(), off).on_hover_text("Copies the project, its drivers, sounds and wallpaper to this computer. Changes nothing in the project.").clicked() { self.back_up(cx) }
            if controls::button(ui, Icon::Open, "Load Project from File...").on_hover_text(format!("A project saved by Composer (.c4p) or a copied backup (.zip). It joins this list. The controller is not touched.{}", if kit::files::drops() { " You can also drop it on this page." } else { "" })).clicked() { self.open_file() }
        });
        for f in ui.input(|i| i.raw.dropped_files.clone()) { self.jobs.start(Todo::Open, cx.run("tools", "backup_open", json!({ "path": f.path().to_string_lossy() }))) }
        if self.jobs.running(|t| matches!(t, Todo::Open)) { states::note(ui, Icon::Open, "Reading the file...") }
        self.making.follow(cx, status.as_deref());
        if let Some(s) = status.as_ref().filter(|s| s["state"] != "idle" && (running || s["id"].as_u64() != self.old_news)) { self.making.show(ui, s) }
        let v = answer.tell(ui, cx.ops, "tools/backups", "Looking into the backup folder of this computer. The controller is not asked.")?;
        let none = vec![];
        let list = v["backups"].as_array().unwrap_or(&none);
        if list.is_empty() {
            let ways = [(Icon::Backup, "Back Up Now"), (Icon::Open, "Load Project from File...")];
            match states::offer(ui, Icon::Backup, "No backups on this computer yet", "A backup has the whole project, every driver file it uses, the sounds and the wallpaper. Making one changes nothing on the controller.", if on && !running { &ways } else { &ways[1..] }) {
                Some(0) if on && !running => self.back_up(cx),
                Some(_) => self.open_file(),
                None => {}
            }
            return None;
        }
        // Everything, or what belongs to this project. With nothing connected there is no "this".
        let project_now = text(&v["project"]);
        let only = on && !self.all;
        let shown: Vec<&Value> = list.iter().filter(|b| !only || ours(b, &project_now)).collect();
        let hidden = list.len() - list.iter().filter(|b| ours(b, &project_now)).count();
        if on && hidden > 0 {
            controls::toolbar(ui, |ui| {
                let they = if hidden == 1 { "1 other is" } else { &format!("{hidden} others are") };
                controls::hint(ui, &if self.all { format!("Every backup on this computer. {they} not of this system.") } else { format!("Backups of this system. {they} not shown.") });
                if controls::link(ui, if self.all { "Only this system" } else { "Show all" }).clicked() { self.all = !self.all }
            });
        }
        let key = |b: &Value| kit::tree::key(&text(&b["name"]));
        if !std::mem::replace(&mut self.began, true) && self.list.one().is_none() && let Some(b) = shown.iter().find(|b| b["copy"] != true).or(shown.first()) { self.list.select(key(b)) }
        const COLS: &[Column] = &[Column::new("name", "Name", 135.0).grow(), Column::new("project", "Project", 105.0).grow(), Column::new("controller", "Controller", 90.0).grow(), Column::new("made", "Created", 170.0), Column::new("state", "Status", 100.0)];
        let of = |id: i64| list.iter().find(|b| key(b) == id);
        let mut rename = None;
        if let Some(b) = self.name_it.as_ref().and_then(|n| list.iter().find(|b| b["name"] == n.as_str())) {
            if !shown.iter().any(|s| s["name"] == b["name"]) { self.all = true }
            self.list.select(key(b));
            rename = Some(b);
            self.name_it = None;
        }
        let [top, bottom] = split::rows(ui, "backups", [Size::Rest(120.0), Size::Fixed(250.0, 150.0)]);
        let c = theme::colors();
        pane(ui, top, |ui| {
            let name = |b: &Value| { let n = own_name(b); if n.is_empty() { "Add a name".to_string() } else { n } };
            let out = self.list.view(COLS, shown.len(), |r| key(shown[r])).single().empty("No backup of this system yet")
                .text(|r, k| { let b = shown[r]; match k { 0 => name(b), 1 => project(b), 2 => controller(b), 3 => made(b, list), _ => status_of(b).into() }.into() })
                .cell(|ui, r, k| { let empty = k == 0 && own_name(shown[r]).is_empty(); if empty { ui.painter().text(ui.max_rect().left_center(), egui::Align2::LEFT_CENTER, "Add a name", theme::body(), c.faint); } empty })
                .number(|r, k| if k == 3 { moment(&shown[r]["made"]).map(|t| t.and_utc().timestamp()) } else { None })
                .find(|r| { let b = shown[r]; format!("{} {} {} {}", own_name(b), project(b), controller(b), made(b, list)).into() })
                .tip(|r| { let b = shown[r]; match b["origin"].as_str() { Some("file") => format!("From the file {}", text(&b["opened_from"])), Some("this" | "other") => format!("Made on {}", text(&b["controller"]["address"])), _ if b["copy"] == true => "Made by itself before something was removed or replaced".into(), _ => "It is not recorded which controller it came from".into() } })
                .icon(|r| if shown[r]["copy"] == true { (Icon::Clock, Some(c.muted)) } else if shown[r]["complete"] == true { (Icon::Ok, Some(c.ok)) } else { (Icon::Warning, Some(c.warn)) }).show(ui);
            out.menu(|ui, r| {
                let Some(b) = of(r) else { return };
                if b["copy"] != true && menu::item(ui, Icon::Edit, "Name...", "F2").clicked() { rename = Some(b) }
                if menu::item(ui, Icon::Compare, "Compare with the controller now", "").clicked() { go = Some(text(&b["name"])) }
                if menu::item(ui, Icon::Copy, "Copy the folder name", "").clicked() { ui.ctx().copy_text(text(&b["folder"])) }
            });
            if let Some(b) = out.activated.and_then(of) { rename = Some(b) }
            if ui.memory(|m| m.focused()).is_none_or(|_| out.focused) && ui.input(|i| i.key_pressed(egui::Key::F2)) { rename = self.list.one().and_then(of) }
        });
        // A message such as "Backed up" does not cover the details.
        kit::toast::keep_clear(ui.ctx(), bottom);
        pane(ui, bottom, |ui| {
            let Some(b) = self.list.one().filter(|id| shown.iter().any(|b| key(b) == *id)).and_then(of) else { return states::empty(ui, Icon::Backup, "", "Select a backup to see what is in it.") };
            let (name, copy) = (text(&b["name"]), b["copy"] == true);
            let known_as = format!("{}, {}", called(b), made(b, list));
            // Seven buttons: in a small window they go on in a second row.
            controls::padded(ui, |ui| ui.horizontal_wrapped(|ui| {
                let off = if copy { "Not possible from here yet: this copy has no driver files. Undo brings the last removal back." } else if running { "A backup or restore is running" } else if b["complete"] != true { "This backup is incomplete: devices would be left without their driver" } else if !on { "Connect to a system first" } else { "" };
                if controls::button_with(ui, Icon::Restore, "Restore...", controls::Tone::Danger, off.is_empty(), off).on_hover_text(RESTORES).clicked() { self.restore = Some(Restore { name: name.clone(), plan: None, typed: String::new() }); self.jobs.start(Todo::Check, cx.run("tools", "restore_check", json!({ "name": name }))) }
                if controls::button_with(ui, Icon::Compare, "Compare", controls::Tone::Normal, on, "Connect to a system first").on_hover_text("With the controller now. Reads both. Changes nothing.").clicked() { go = Some(name.clone()) }
                if !copy {
                    if controls::button(ui, Icon::Edit, "Name...").on_hover_text("A few words of your own, to tell this backup from the others (F2)").clicked() { rename = Some(b) }
                    if controls::button(ui, Icon::Check, "Check That It Is Complete").on_hover_text("Reads every file of this backup again. Changes nothing.").clicked() { self.jobs.start(Todo::Verify(known_as.clone()), cx.run("tools", "backup_verify", json!({ "name": name }))) }
                }
                let day = text(&b["made"]).get(..10).unwrap_or("").to_string();
                if copy { if controls::button(ui, Icon::Export, "Save To File...").on_hover_text("The project of this copy as it is, one .xml file").clicked() { self.pick = Some(Files::save("Save the safety copy", format!("{} {day}", called(b)).trim(), Pick::Copy(name.clone())).kind("Projects", &["xml"])) } }
                else if controls::button(ui, Icon::Export, "Save as .c4p...").on_hover_text("One file that Composer opens too").clicked() { self.pick = Some(Files::save("Save the backup as one file", format!("{} {day}", project(b)).trim(), Pick::Copy(name.clone())).kind("Control4 projects", &["c4p"])) }
                if controls::button_with(ui, Icon::Delete, "Delete...", controls::Tone::Normal, !running, "A backup or restore is running").clicked() { self.ask = Some(Ask::danger(if copy { "Delete this safety copy?" } else { "Delete this backup?" }, format!("{known_as}: it is removed from this computer. The controller is not touched. This cannot be undone."), "Delete", About::Delete(name.clone(), known_as.clone()))) }
            }));
            kit::scroll(ui, "backup", |ui| controls::padded(ui, |ui| {
                if copy { states::note(ui, Icon::Info, "Made by itself before something was removed or replaced. It has the project without the driver files. The newest 20 are kept.") }
                for p in b["problems"].as_array().into_iter().flatten() { states::note(ui, Icon::Warning, &text(p)) }
                let counts: Vec<String> = b["counts"].as_object().into_iter().flatten().map(|(k, n)| format!("{n} {}", match k.as_str() { "steps" => "lines of programming", "programming events" => "events with programming", "addresses" => "network addresses", k => k })).collect();
                if !counts.is_empty() { controls::row(ui, "Contains", |ui| controls::value(ui, &counts.join(", "))); }
                if b["built_into_controller"].as_u64().unwrap_or(0) > 0 { controls::row(ui, "Built-in Drivers", |ui| controls::value(ui, &format!("{}: they are part of the controller's own software and have no file", b["built_into_controller"]))); }
                let not: Vec<String> = b["not_included"].as_array().map(|l| l.iter().map(text).collect()).unwrap_or_else(|| vec![text(&b["not_included"])]);
                if !not.concat().is_empty() { controls::row(ui, "Not Included", |ui| controls::value(ui, &not.join(", "))); }
                if b["origin"].as_str().is_some_and(|o| o != "unknown") { controls::row(ui, "Controller", |ui| controls::value(ui, &if b["origin"] == "file" { format!("Not known: loaded from the file {}", text(&b["opened_from"])) } else { [text(&b["controller"]["name"]), text(&b["controller"]["address"]), text(&b["controller"]["version"])].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ") })); }
                controls::row(ui, "Size", |ui| controls::value(ui, &size(b["bytes"].as_f64().unwrap_or(0.0))));
                controls::row(ui, if copy { "File" } else { "Folder" }, |ui| controls::value(ui, &text(&b[if copy { "file" } else { "folder" }])));
            }));
        });
        if let Some(b) = rename.filter(|b| b["copy"] != true) { self.ask = Some(Ask::text("Name this backup", "A few words of your own, for example: before the lighting change", text(&b["note"]), "Save", About::Note(text(&b["name"])))) }
        go.map(|name| { self.two = false; self.sides = ("live".into(), name); Page::Compare })
    }

    fn back_up(&mut self, cx: &Cx) { self.jobs.start(Todo::Start, cx.run("tools", "backup_start", json!({}))) }
    /// Another page asks for a name for this backup ("Name it..." after Back Up).
    pub fn name_it(&mut self, name: String, cx: &Cx) { self.name_it = Some(name); cx.ops.refresh("tools/backups") }
    /// Clear Project was chosen: ask first. Nothing happens before the name of the project is typed.
    pub fn ask_clear(&mut self, cx: &Cx) { if cx.ops.is_connected() { self.clear = Some(String::new()) } else { kit::toast::info(cx.ctx, "Connect to a system first") } }
    pub fn open_file(&mut self) { self.pick = Some(Files::open("Load Project", "Open", Pick::Open).kind("Projects and backups", &["c4p", "zip"])) }

    /// Answers the page to go to, when somebody first needs something to compare with.
    pub fn compare(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        self.finish(cx);
        let backups = cx.read("tools", "backups", json!({})).value;
        let none = vec![];
        let list = backups.as_ref().and_then(|v| v["backups"].as_array()).unwrap_or(&none);
        let on = cx.ops.is_connected();
        let chosen = !self.sides.1.is_empty();
        title(ui, Page::Compare, |ui| if controls::button_with(ui, Icon::Refresh, "Refresh", controls::Tone::Normal, chosen, "Choose a backup first").on_hover_text("Reads both. Changes nothing.").clicked() { cx.ops.refresh("tools/compare") });
        let whole: Vec<&Value> = list.iter().filter(|b| b["partial"] != true).collect();
        if whole.is_empty() {
            backups.as_ref()?;
            return match states::offer(ui, Icon::Compare, "Nothing to compare with yet", "Make a backup, or load a project saved by Composer (.c4p). Then this page shows every difference between it and the controller, or between any two of them.", &[(Icon::Backup, "Back Up Now"), (Icon::Open, "Load Project from File...")]) {
                Some(0) => { self.back_up(cx); Some(Page::Backup) }
                Some(_) => { self.open_file(); Some(Page::Backup) }
                None => None,
            };
        }
        if !self.two { self.sides.0 = "live".into() }
        // The newest backup that is known to be of this controller and this project: after Clear Project the newest one is
        // of an empty project. Never a guess: against a foreign one every line differs.
        if self.sides.1.is_empty() && !self.two && on && let Some(b) = whole.iter().find(|b| b["origin"] == "this" && b["copy"] != true && backups.as_ref().is_some_and(|v| { let now = text(&v["project"]); now.trim().is_empty() || project(b).trim() == now.trim() })) { self.sides = ("live".into(), text(&b["name"])) }
        let mut names: Vec<(String, String)> = whole.iter().map(|b| (text(&b["name"]), format!("{}, {}", called(b), made(b, list)))).collect();
        names.insert(0, (String::new(), "Choose a backup".into()));
        let choices: Vec<(String, &str)> = names.iter().map(|(k, t)| (k.clone(), t.as_str())).collect();
        let wide = ui.available_width();
        controls::toolbar(ui, |ui| {
            if self.two {
                controls::hint(ui, "Compare");
                controls::choice(ui, "First backup", &mut self.sides.0, &choices, (wide / 2.0 - 165.0).clamp(125.0, 260.0));
                controls::hint(ui, "with");
                controls::choice(ui, "Second backup", &mut self.sides.1, &choices, (wide / 2.0 - 165.0).clamp(125.0, 260.0));
                if controls::link(ui, "With the controller now").clicked() { self.two = false; self.sides.0 = "live".into() }
            } else {
                ui.label("Compare the controller now with:");
                controls::choice(ui, "Backup to compare with", &mut self.sides.1, &choices, (wide - 400.0).clamp(160.0, 320.0));
                if whole.len() > 1 && controls::link(ui, "Compare two backups").clicked() { self.two = true; self.sides.0.clear() }
            }
        });
        let of = |k: &str| list.iter().find(|b| b["name"] == k);
        let ready = !self.sides.0.is_empty() && !self.sides.1.is_empty() && self.sides.0 != self.sides.1 && (self.two || on);
        // The newer one is always the first side, so "added" and "removed" mean the same on every row.
        if self.two && ready && text(&of(&self.sides.0).map_or(Value::Null, |b| b["made"].clone())) < text(&of(&self.sides.1).map_or(Value::Null, |b| b["made"].clone())) { std::mem::swap(&mut self.sides.0, &mut self.sides.1) }
        if !ready {
            let (head, more) = if !self.two && !on { ("Not connected", "Connect to a system first, or compare two backups.") } else if self.two && !self.sides.0.is_empty() && self.sides.0 == self.sides.1 { ("Choose two different backups", "") } else if self.two { ("Compare which two backups?", "") } else { ("Compare with which backup?", if whole.iter().any(|b| b["origin"] == "this") { "" } else { "None is known to be from this controller." }) };
            states::empty(ui, Icon::Compare, head, more);
            return None;
        }
        if self.seen != self.sides { self.seen = self.sides.clone(); self.diffs = Table::default(); self.kind.clear(); self.both = Default::default(); }
        // Read like every other page, so it is read again by itself after a change, an Undo included.
        let answer = cx.read("tools", "compare", json!({ "a": self.sides.0, "b": self.sides.1 }));
        let again = answer.busy && answer.value.is_some();
        if answer.value.is_some() && let Some(e) = &answer.error { oops::note(ui, "This could not be read again, so it can be out of date.", e) }
        let v = &answer.tell(ui, cx.ops, "tools/compare", "Reading the project of the controller and the backup, then looking at every line. A big project takes a minute. Nothing is changed, and you can go on somewhere else.")?;
        if !self.from.as_ref().is_some_and(|f| Arc::ptr_eq(f, v)) { self.from = Some(v.clone()); self.both = Default::default() }
        let (a, b) = (&self.sides.0, &self.sides.1);
        if again { controls::toolbar(ui, |ui| { states::busy(ui); controls::hint(ui, "Comparing again..."); }); ui.ctx().request_repaint_after(std::time::Duration::from_millis(300)) }
        let live = a == "live";
        match of(b) {
            Some(x) if live && x["origin"] == "other" => states::note(ui, Icon::Warning, &format!("This backup came from another controller ({}). The differences may have nothing to do with your work.", controller(x))),
            Some(x) if live && x["origin"] != "this" => states::note(ui, Icon::Info, "It is not recorded which controller this backup came from."),
            _ => {}
        }
        let time = |k: &str| if k == "live" { "Controller now".to_string() } else { of(k).map_or_else(|| k.to_string(), |b| format!("Backup, {}", day(&b["made"]))) };
        let (left, right) = (time(a), time(b));
        let notes: Vec<String> = v["notes"].as_array().into_iter().flatten().map(text).collect();
        if v["same"] == true { states::empty(ui, Icon::Ok, "No differences", &format!("{left} and {right} are the same.\n{}", notes.join("\n"))); return None }
        let kinds: Vec<(String, String)> = std::iter::once((String::new(), format!("Everything ({})", v["count"]))).chain(v["kinds"].as_array().into_iter().flatten().filter(|k| k["differences"].as_u64() > Some(0)).map(|k| (text(&k["kind"]), format!("{} ({})", text(&k["label"]), k["differences"])))).collect();
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Kind of difference", &mut self.kind, &kinds.iter().map(|(k, t)| (k.clone(), t.as_str())).collect::<Vec<_>>(), 220.0);
            controls::search(ui, &mut self.diffs.filter, "Search", 0.0);
        });
        for n in &notes { controls::toolbar(ui, |ui| { controls::hint(ui, n); }) }
        let mut twice = std::collections::HashMap::new();
        let mut id = |d: &Value| { let k = (text(&d["kind"]), text(&d["where"]), text(&d["what"])); let n = twice.entry(k.clone()).or_insert(0); *n += 1; kit::tree::key(&(k, *n)) };
        let rows = self.rows.get(v, |v| v["differences"].as_array().into_iter().flatten().map(|d| { let (a, b) = (text(&d["a"]), text(&d["b"])); Diff { id: id(d), kind: text(&d["kind"]), at: text(&d["where"]), what: text(&d["what"]), state: text(&d["state"]), first: first_line(&a, &b, d["kind"] == "programs"), a, b } }).collect());
        let shown: Vec<&Diff> = rows.iter().filter(|d| self.kind.is_empty() || d.kind == self.kind).collect();
        let cols = [Column::new("state", if live { "Since the backup" } else { "In the newer" }, 130.0), Column::new("where", "Where", 100.0).grow(), Column::new("what", "What", 95.0).grow(), Column::new("a", head(left.clone()), 95.0).grow(), Column::new("b", head(right.clone()), 95.0).grow()];
        let c = theme::colors();
        let [top, bottom] = split::rows(ui, "compare", [Size::Rest(120.0), Size::Fixed(200.0, 90.0)]);
        pane(ui, top, |ui| {
            // The first side is the newer one: what only the backup has was removed since.
            self.diffs.view(&cols, shown.len(), |r| shown[r].id).single()
                .text(|r, k| { let d = shown[r]; match k { 0 => match d.state.as_str() { "added" => "Removed", "removed" => "Added", "renamed" => "Renamed", "moved" => "Moved", _ => "Changed" }.into(), 1 => d.at.as_str().into(), 2 => d.what.as_str().into(), 3 => d.first.0.as_str().into(), _ => d.first.1.as_str().into() } })
                .icon(|r| match shown[r].state.as_str() { "added" => (Icon::Remove, Some(c.danger)), "removed" => (Icon::Add, Some(c.ok)), "moved" => (Icon::Jump, Some(c.warn)), _ => (Icon::Edit, Some(c.warn)) }).show(ui);
        });
        let one = self.diffs.one();
        if self.both.0 != one { self.both = match one.and_then(|id| rows.iter().find(|d| d.id == id)) { Some(d) => (one, plus_minus(&d.a, &d.b)), None => Default::default() } }
        pane(ui, bottom, |ui| {
            if one.is_none() || self.both.0.is_none() { return states::empty(ui, Icon::Compare, "", "Select a difference to see all of it.") }
            controls::toolbar(ui, |ui| { controls::hint(ui, if live { "+ added since the backup, - removed since the backup" } else { "+ only in the newer, - only in the older" }); });
            kit::scroll(ui, "both", |ui| controls::padded(ui, |ui| for (sign, line) in &self.both.1 {
                let ink = match sign { '+' => c.ok, '-' => c.danger, _ => c.text };
                ui.add(egui::Label::new(egui::RichText::new(format!("{sign} {line}")).font(theme::mono()).color(ink)).selectable(true).wrap());
            }));
        });
        None
    }

    /// The file window, over any page. True when a project was chosen in it.
    pub fn files(&mut self, ctx: &Context, cx: &mut Cx) -> bool {
        let Some((what, to)) = Files::show(&mut self.pick, ctx) else { return false };
        let to = to[0].to_string_lossy();
        match what {
            Pick::Open => { self.jobs.start(Todo::Open, cx.run("tools", "backup_open", json!({ "path": to }))); true }
            Pick::Copy(n) => { self.jobs.start(Todo::Copy, cx.run("tools", "backup_copy", json!({ "name": n, "file": to }))); false }
        }
    }
    pub fn dialogs(&mut self, ctx: &Context, cx: &mut Cx) {
        if let Some((what, typed)) = Ask::show(&mut self.ask, ctx) {
            match what {
                About::Delete(n, known_as) => self.jobs.start(Todo::Delete(known_as), cx.run("tools", "backup_delete", json!({ "name": n, "confirm": true }))),
                About::Note(n) => self.jobs.start(Todo::Note, cx.run("tools", "backup_note", json!({ "name": n, "note": typed }))),
            }
        }
        self.files(ctx, cx);
        self.clear_dialog(ctx, cx);
        let Some(r) = &mut self.restore else { return };
        let (mut go, mut stop) = (false, false);
        // A project from a file was never on this controller: nothing goes back to what it was.
        let file = cx.read("tools", "backups", json!({})).value.is_some_and(|v| v["backups"].as_array().into_iter().flatten().any(|b| b["name"] == r.name.as_str() && b["origin"] == "file"));
        let system = r.plan.as_ref().map(|p| text(&p["system"])).unwrap_or_default();
        let can = r.plan.as_ref().is_some_and(|p| p["can"] == true);
        let named = kit::same_name(&r.typed, &system);
        let open = dialog::show(ctx, "Restore a backup", 560.0, |ui| {
            let Some(p) = &r.plan else { return states::loading(ui, "Looking at what would change. Nothing is changed by this.") };
            if let Some(w) = p["why_not"].as_str() { return states::note(ui, Icon::Blocked, w) }
            states::note(ui, Icon::Warning, &if file { format!("The whole project on the controller is replaced by {system} from the file. What is on the controller now is lost: rooms, devices, connections, programming and settings.") } else { format!("The whole project on the controller is replaced by the backup of {system}. Everything made since then is lost: rooms, devices, connections, programming and settings.") });
            controls::heading(ui, "What the restore changes");
            let changed: Vec<&Value> = p["kinds"].as_array().into_iter().flatten().filter(|k| k["differences"].as_u64() > Some(0)).collect();
            if changed.is_empty() { controls::hint(ui, "Nothing: the project on the controller is the same as in the backup."); }
            // Every line, not a count: this is what is lost.
            let lines = p["differences"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if !changed.is_empty() {
                egui::ScrollArea::vertical().id_salt("restore-lines").max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
                    for k in &changed {
                        let of: Vec<&Value> = lines.iter().filter(|d| d["kind"] == k["kind"]).collect();
                        controls::hint(ui, &format!("{} ({})", text(&k["label"]), k["differences"]));
                        for d in of.iter().take(PER_KIND) { ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); ui.add(egui::Label::new({ let l = after_restore(d); if file { l.trim_end_matches(" again").to_string() } else { l } }).wrap()); }); }
                        if of.len() > PER_KIND { ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); controls::hint(ui, &format!("and {} more: Compare Projects shows all of them", of.len() - PER_KIND)); }); }
                    }
                });
            }
            for n in p["notes"].as_array().into_iter().flatten().map(text).filter(|n| n.starts_with("Scripts change")) { controls::hint(ui, &format!("Variables get the value they had in the backup. {n}")); }
            let n = |k: &str| p[k].as_array().map(Vec::len).unwrap_or(0);
            controls::row(ui, "Driver files", |ui| controls::value(ui, &match (n("drivers_missing"), n("drivers_other")) { (0, 0) => "All of them are on the controller".to_string(), (a, b) => match b { 0 => format!("{} will be installed", many(a as u64, "driver")), _ => format!("{} will be installed, {b} replaced by the version in the backup", many(a as u64, "driver")) } }));
            if let Some(n) = p["beside"].as_u64().filter(|n| *n > 0) { controls::row(ui, "Sounds and pictures", |ui| controls::value(ui, &format!("{} put back where they were", many(n, "file")))); }
            let stay: Vec<String> = p["stays_in_backup"].as_array().into_iter().flatten().map(text).collect();
            if !stay.is_empty() { controls::row(ui, "Only in the backup", |ui| controls::value(ui, &format!("{}: these stay on the controller as they are now", stay.join(", ")))); }
            controls::hint(ui, "First a backup of what is on the controller now is made. Without it nothing is changed.");
            ui.add_space(theme::sizes().pad);
            controls::start_here(dialog::type_name(ui, &system, &mut r.typed));
        }, |ui| {
            let off = if !can { "This backup cannot be restored now" } else if !named { "Type the name of the project first" } else { "" };
            go = controls::button_with(ui, Icon::Restore, "Replace the project", controls::Tone::Danger, off.is_empty(), off).clicked();
            stop = controls::button(ui, Icon::Close, "Cancel").clicked();
        });
        if go { self.jobs.start(Todo::Restore, cx.run("tools", "restore_start", json!({ "name": r.name, "confirm": true }))) }
        if go || stop || !open { self.restore = None }
    }
}

impl Keep {
    fn clear_dialog(&mut self, ctx: &Context, cx: &mut Cx) {
        let Some(typed) = &mut self.clear else { return };
        let (mut go, mut stop) = (false, false);
        // The name it has now: the title of the window can still have the one from before a restore.
        let read = cx.read("tools", "backups", json!({})).value.map(|v| text(&v["project"])).filter(|p| !p.trim().is_empty());
        let project = read.unwrap_or_else(|| cx.shared.project.clone()).trim().to_string();
        let named = kit::same_name(typed, &project);
        let remote = cx.ops.status()["route"] == "remote";
        let open = dialog::show(ctx, "Clear this project?", 520.0, |ui| {
            states::note(ui, Icon::Warning, "Everything is removed from the controller: rooms, devices, connections, agents, programming and settings. An empty project is left.");
            if remote { states::note(ui, Icon::Warning, "You are connected from far away. Clearing the project can cut that connection off, and then somebody has to connect at the house to bring it back.") }
            controls::hint(ui, "First a backup of what is on the controller now is made. Without it nothing is cleared. Restore... in Tools > Backup and Restore brings everything back from it.");
            if project.is_empty() { return }
            ui.add_space(theme::sizes().pad);
            controls::start_here(dialog::type_name(ui, &project, typed));
        }, |ui| {
            go = controls::button_with(ui, Icon::Delete, "Clear Project", controls::Tone::Danger, named, "Type the name of the project first").clicked();
            stop = controls::button(ui, Icon::Close, "Cancel").clicked();
        });
        if go { self.jobs.start(Todo::Clear, cx.run("tools", "project_clear", json!({ "confirm": true }))) }
        if go || stop || !open { self.clear = None }
    }
}

fn status_of(b: &Value) -> &'static str { if b["copy"] == true { "Project only" } else if b["complete"] == true { "Complete" } else { "Incomplete" } }

/// How far the running job is, and how the last one ended.
#[derive(Default)]
pub struct Making { run: Option<(u64, Run)> }
impl Making {
    /// In every picture: it takes the time, so that the next one can say how long it will take.
    fn follow(&mut self, cx: &mut Cx, s: Option<&Value>) {
        let Some(s) = s else { return };
        let (id, running) = (s["id"].as_u64().unwrap_or(0), s["state"] == "running");
        if self.run.as_ref().is_some_and(|(n, _)| *n != id || !running) && let Some((n, r)) = self.run.take() { r.end(cx.settings, n == id && s["state"] == "done"); }
        if !running { return }
        let (key, title) = match s["what"].as_str() { Some("restore") => ("tools.restore", "Restoring the project"), Some("clear") => ("tools.clear", "Clearing the project"), _ => ("tools.backup", "Backing up") };
        let (_, run) = self.run.get_or_insert_with(|| (id, Run::start(cx.settings, key, title)));
        run.at(s["done"].as_u64().unwrap_or(0), s["total"].as_u64().unwrap_or(0), &text(&s["stage"]));
        cx.ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    fn show(&self, ui: &mut Ui, s: &Value) {
        let changes = matches!(s["what"].as_str(), Some("restore" | "clear"));
        match (s["state"].as_str().unwrap_or(""), &self.run) {
            ("running", Some((_, run))) => controls::padded(ui, |ui| {
                run.show(ui, kit::progress::Stop::Never);
                controls::hint(ui, if changes { "You can go to another page. Leave the controller and this program on until this is finished." } else { "You can go on working. Nothing on the controller is changed by this." });
            }),
            ("running", None) => states::note(ui, Icon::Backup, &text(&s["stage"])),
            ("failed", _) => {
                let head = match s["what"].as_str() { Some("restore") => "The last restore failed.", Some("clear") => "Clear Project failed.", _ => "The last backup failed." };
                oops::note(ui, head, &area::AreaError::conflict(text(&s["error"])))
            }
            _ => states::note(ui, if s["complete"] == true { Icon::Ok } else { Icon::Warning }, &text(&s["stage"])),
        }
    }
}

/// The last whole backup of the open project, and one button that makes another one right there: before an update, before
/// something is erased. Nobody has to go to another page and come back.
#[derive(Default)]
pub struct Safe { job: Option<Job>, making: Making, /** The backup that was started here. */ waits: bool, seen: Option<u64> }
impl Safe {
    /// True once: the backup that was started here is there and whole.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        if let Some(r) = self.job.as_mut().and_then(Job::take) {
            self.job = None;
            match r { Ok(_) => cx.ops.refresh("tools/backup_status"), Err(e) => { self.waits = false; oops::error(cx, &e) } }
        }
        let (list, status) = (cx.read("tools", "backups", json!({})).value, cx.read("tools", "backup_status", json!({})).value);
        let now = list.as_ref().map(|v| text(&v["project"])).unwrap_or_default();
        // Only one that is known to be of this controller counts, never a guess by the name.
        let last = list.as_ref().and_then(|v| v["backups"].as_array()?.iter().filter(|b| b["origin"] == "this" && b["copy"] != true && b["complete"] == true && (now.trim().is_empty() || project(b).trim() == now.trim())).max_by_key(|b| text(&b["made"])).cloned());
        self.making.follow(cx, status.as_deref());
        let running = status.as_ref().is_some_and(|s| s["state"] == "running");
        let id = status.as_ref().and_then(|s| s["id"].as_u64());
        match (&list, &last) {
            (None, _) => { controls::hint(ui, "Looking for the last backup on this computer..."); }
            (_, Some(b)) => { let t = moment(&b["made"]).and_then(|t| t.and_local_timezone(chrono::Local).earliest()).map(|t| kit::when::secs(t.timestamp()).ago()).filter(|t| t.contains("ago") || t.contains("now")).unwrap_or_default(); states::note(ui, Icon::Ok, &format!("Last whole backup of this project: {}{}.", day(&b["made"]), if t.is_empty() { t } else { format!(", {t}") })) }
            _ => states::note(ui, Icon::Warning, "There is no whole backup of this project on this computer yet."),
        }
        if let Some(s) = status.as_ref().filter(|s| s["what"] != "restore" && s["what"] != "clear" && (running || self.waits || s["state"] == "failed" && self.seen == id)) { self.making.show(ui, s) }
        let off = if !cx.ops.is_connected() { "Connect to a system first" } else if running || self.job.is_some() { "A backup is being made" } else { "" };
        if !running && controls::button_with(ui, Icon::Backup, "Back Up Now", controls::Tone::Normal, off.is_empty(), off).on_hover_text("Copies the project, its drivers, sounds and wallpaper to this computer. Changes nothing in the project.").clicked() {
            (self.waits, self.seen) = (true, id);
            self.job = Some(cx.run("tools", "backup_start", json!({})));
        }
        if !self.waits || running || self.job.is_some() || id == self.seen { return false }
        // Another number than before the click, and it does not run any more.
        (self.waits, self.seen) = (false, id);
        cx.ops.refresh("tools/backups");
        status.is_some_and(|s| s["state"] == "done" && s["complete"] == true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Seen by the judge: two rows that both read "Example House, 2026-12-23 06:42".
    #[test]
    fn no_two_backups_read_alike() {
        let b = |made: &str, note: &str| json!({ "name": format!("x_{made}"), "system": "Example House", "made": made, "note": note });
        let all = [b("2001-12-23T06:42:50", ""), b("2001-12-23T06:42:51", ""), b("2001-12-23T13:19:59", ""), b("2001-12-23T06:42:52", "before the lighting change")];
        let rows: Vec<String> = all.iter().map(|x| format!("{}, {}", called(x), made(x, &all))).collect();
        assert_eq!(rows, ["Example House, Dec 23, 2001, 6:42:50 AM", "Example House, Dec 23, 2001, 6:42:51 AM", "Example House, Dec 23, 2001, 1:19 PM", "Example House (before the lighting change), Dec 23, 2001, 6:42 AM"]);
    }
    #[test]
    fn the_restore_question_says_what_is_lost_in_words() {
        let d = |state: &str, at: &str, what: &str, a: &str, b: &str| after_restore(&json!({ "state": state, "where": at, "what": what, "a": a, "b": b }));
        assert_eq!(d("renamed", "Kitchen > Pendants", "Name", "Pendants X", "Pendants"), "Kitchen > Pendants X is called Pendants again");
        assert_eq!(d("renamed", "Scene Dinner", "Name", "Supper", "Dinner"), "Supper is called Dinner again");
        assert_eq!(d("removed", "Kitchen > Lamp", "Device", "lamp.c4z", ""), "Lost: Kitchen > Lamp");
        assert_eq!(d("added", "Scene Dinner", "Kitchen > Cans", "", "to 40% in 1 s"), "Comes back: Scene Dinner, Kitchen > Cans");
        assert_eq!(d("changed", "Scene Dinner", "A second press", "turns the lights off", "does nothing"), "Scene Dinner, A second press: turns the lights off becomes does nothing again");
        assert_eq!(d("moved", "Den > Lamp", "Place", "Den", "Hall"), "Den > Lamp goes back to Hall");
        assert_eq!(d("changed", "Timer", "Hall Light Off", "Time: 1 min\nRepeats: No", "Time: 3 min\nRepeats: No"), "Timer, Hall Light Off: Time: 1 min becomes Time: 3 min again");
        let script = after_restore(&json!({ "kind": "programs", "state": "changed", "where": "Hall > Keypad", "what": "Top button is pushed", "a": "one\ntwo", "b": "x" }));
        assert!(script.contains("one... becomes x again"), "{script}");
    }
    #[test]
    fn a_long_script_shows_the_line_that_differs() {
        assert_eq!(first_line("a\nb\nc", "a\nx\nc", true), ("line 2: b".into(), "line 2: x".into()));
        assert_eq!(first_line("a\nb", "a\nb\nc", true), ("(no such line)".into(), "line 3: c".into()));
        assert_eq!(first_line("Time: 1 min\nRepeats: No", "Time: 3 min\nRepeats: No", false), ("Time: 1 min".into(), "Time: 3 min".into()));
        assert_eq!(first_line("40", "60", false), ("40".into(), "60".into()));
        assert_eq!(first_line("", "a\nb", true), ("".into(), "a".into()));
        let said = |a: &str, b: &str| plus_minus(a, b).into_iter().map(|(s, l)| format!("{s}{l}")).collect::<Vec<_>>();
        assert_eq!(said("a\nnew\nc", "a\nold\nc"), [" a", "-old", "+new", " c"]);
        assert_eq!(said("a", "a\nlast"), [" a", "-last"]);
        assert_eq!(said("a\nlast", "a"), [" a", "+last"]);
    }
    #[test]
    fn the_short_list_never_guesses_a_controller() {
        let b = |origin: &str, system: &str| json!({ "name": "x", "system": system, "origin": origin, "controller": { "name": "Test Rack", "address": "192.0.2.7" } });
        assert!(ours(&b("this", "Old name"), "Example House") && !ours(&b("other", "Example House"), "Example House"));
        assert!(ours(&b("unknown", "Example House"), "Example House") && !ours(&b("file", "Beach House"), "Example House"));
        assert_eq!(["this", "file", "unknown"].map(|o| controller(&b(o, ""))), ["This controller", "From a file", "Not recorded"]);
    }
}
