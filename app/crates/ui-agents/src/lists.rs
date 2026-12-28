//! Timers, variables and macros: a list, and the selected one below it.
use crate::does::{self, Thing};
use crate::gone::Of;
use crate::parts::{self, keys, small};
use crate::work::{Plan, Then, Work, b, i, list, s};
use area::script::EventRef;
use area::{Cx, LiveEvent, Msg, Value, json};
use egui::Ui;
use kit::props::Kind;
use kit::{Column, Icon, Prop, Props, Size, Table, colors, controls, menu, pane, split, states};
use std::borrow::Cow;
use std::collections::HashMap;

// ---------------------------------------------------------------- timers
#[derive(Default)]
pub struct Timers { table: Table, grid: Props, made: Option<i64>, /** When the running ones were started here and when they come to an end, in the clock of the window. */ ends: HashMap<i64, (f64, f64)>, /** The states are read again then. */ next: f64, /** Name and interval of the timer that is being added. */ add: Option<(String, String)> }
const TIMERS: &[Column] = &[Column::new("name", "Name", 220.0).grow(), Column::new("time", "Interval", 100.0).right(), Column::new("repeat", "Repeating", 86.0), Column::new("state", "Status", 150.0)];
/// `1:30:00`, `5:00`, `90` (seconds), `10 min` or `1h 30m` as milliseconds.
pub fn interval(t: &str) -> Option<i64> {
    let mut all = 0i64;
    if t.contains(|c: char| c.is_ascii_alphabetic()) {
        let (mut rest, mut last) = (t.trim(), i64::MAX);
        while !rest.is_empty() {
            let word = rest.find(|c: char| !c.is_ascii_digit())?;
            let n: i64 = rest[..word].parse().ok()?;
            let tail = rest[word..].trim_start();
            let end = tail.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(tail.len());
            let one = match tail[..end].to_ascii_lowercase().as_str() { "h" | "hr" | "hrs" | "hour" | "hours" => 3600, "m" | "min" | "mins" | "minute" | "minutes" => 60, "s" | "sec" | "secs" | "second" | "seconds" => 1, _ => return None };
            // The largest first and each once, so that nothing odd is guessed at.
            if one >= last { return None }
            (last, all, rest) = (one, n.checked_mul(one).and_then(|x| all.checked_add(x))?, tail[end..].trim_start());
        }
        return (1..=359_999).contains(&all).then_some(all * 1000)
    }
    let parts: Vec<&str> = t.trim().split(':').collect();
    if parts.len() > 3 { return None }
    for p in &parts { all = all * 60 + p.trim().parse::<i64>().ok().filter(|n| *n >= 0)? }
    (1..=359_999).contains(&all).then_some(all * 1000)
}
pub fn show_interval(ms: i64) -> String { let t = ms / 1000; format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) }

const WRITE: &str = "Write the interval as hours:minutes:seconds, from 0:00:01 to 99:59:59";
/// What was just made is selected as soon as the list has it; true while it has not. Until then no button may work on
/// another row.
pub fn waits(made: &mut Option<i64>, table: &mut Table, has: impl Fn(i64) -> bool) -> bool {
    let Some(id) = *made else { return false };
    if !has(id) { return true }
    *made = None;
    table.filter.clear();
    table.select(id);
    false
}
/// "Hall Light copy", or "Hall Light copy 2" when that is there.
fn copied(name: &str, all: &[Value]) -> String { crate::parts::free_name(name, all.iter().map(|x| s(x, "name")), 0) }

impl Timers {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { self.made = Some(v["timer"]["id"].as_i64().unwrap_or_else(|| i(&v, "id"))).filter(|n| *n > 0); self.grid.reset() }
        let Some(all) = cx.ops.read::<Value>("agents", "timers", json!({})).show(ui, cx.ops, "Reading the timers...") else { return };
        let rows = list(&all, "timers");
        // Scripts start and stop timers too, and the controller tells nobody: it is asked while the page is open.
        let clock = cx.ctx.input(|k| k.time);
        if clock >= self.next && !work.any() { self.next = clock + if rows.iter().any(|t| s(t, "state") == "running") { 1.0 } else { 3.0 }; cx.ops.refresh("agents/timers ") }
        cx.ctx.request_repaint_after(std::time::Duration::from_millis(500));
        // The list says so a moment after the start.
        self.ends.retain(|id, (from, end)| *end > clock && (clock - *from < 4.0 || rows.iter().any(|t| i(t, "id") == *id && s(t, "state") == "running")));
        let waits = waits(&mut self.made, &mut self.table, |id| rows.iter().any(|t| i(t, "id") == id));
        if !waits && self.table.one().is_none_or(|id| !rows.iter().any(|t| i(t, "id") == id)) && let Some(t) = rows.first() { self.table.select(i(t, "id")); self.grid.reset() }
        let one = self.table.one().filter(|_| !waits).and_then(|id| rows.iter().find(|t| i(t, "id") == id));
        let copy = |work: &mut Work, t: &Value| work.name(format!("Copy {}", s(t, "name")), &copied(s(t, "name"), rows), "Copy", "name", Plan::new("timer_add", json!({ "name": copied(s(t, "name"), rows), "interval_ms": t["interval_ms"], "repeating": t["repeating"] }), "Added {}").then(Then::ShowRow));
        let delete = |work: &mut Work, t: &Value| { let (id, n) = (i(t, "id"), s(t, "name")); work.gone(format!("Delete {n}?"), format!("The timer goes, with the script lines that start or stop it. {}", parts::BACK), "Delete", Of::Thing(agent, id), Plan::new("timer_delete", json!({ "id": id }), format!("Deleted {n}"))) };
        let wide = ui.available_width() > 1000.0;
        let mut runs = |ui: &mut Ui, work: &mut Work| {
            let state = one.map(|t| s(t, "state")).unwrap_or("");
            let on = matches!(state, "running" | "paused");
            for (a, t, icon, on, why, done, tip) in [
                ("start", "Start", Icon::Play, matches!(state, "stopped" | "expired"), "It is running already", "started", "Starts the real countdown. Its script runs when it expires"), ("stop", "Stop", Icon::Stop, on, "It is not running", "stopped", ""),
                ("restart", "Restart", Icon::Restart, one.is_some(), "", "started over", "Runs, from the full time"), ("reset", "Reset", Icon::Refresh, on, "It is not running", "is back at the full time", "Back to the full time. It goes on as it was, running or paused"),
                ("pause", "Pause", Icon::Pause, state == "running", "It is not running", "is paused", ""), ("resume", "Resume", Icon::Play, state == "paused", "It is not paused", "goes on", ""),
            ] {
                let mut r = controls::button_with(ui, icon, t, controls::Tone::Quiet, on, if one.is_none() { "Select a timer first" } else { why });
                if on && !tip.is_empty() { r = r.on_hover_text(tip) }
                if r.clicked() && let Some(x) = one {
                    // The controller does not say how much is left, so it is counted from here.
                    let left = match a { "start" | "restart" => i(x, "interval_ms"), "reset" if state == "running" => i(x, "interval_ms"), "resume" => i(x, "paused_remaining_ms"), _ => 0 };
                    if left > 0 { self.ends.insert(i(x, "id"), (clock, clock + left as f64 / 1000.0)); } else { self.ends.remove(&i(x, "id")); }
                    work.go(cx, Plan::new("timer_run", json!({ "id": i(x, "id"), "action": a }), format!("{} {done}", s(x, "name")))) }
            }
        };
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::Add, "Add timer").clicked() { self.add = Some((String::new(), "0:05:00".into())) }
            // As in Composer: Add, Copy, Delete stand together.
            if controls::button_with(ui, Icon::Duplicate, "Copy", controls::Tone::Quiet, one.is_some(), "Select a timer first").on_hover_text("A new timer with the same interval").clicked() && let Some(t) = one { copy(work, t) }
            if controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, one.is_some(), "Select a timer first").clicked() && let Some(t) = one { delete(work, t) }
            if wide { ui.separator(); runs(ui, &mut *work) }
        });
        // On a narrow window they get a line of their own: a button that is cut off cannot be pressed.
        if !wide { controls::toolbar(ui, |ui| runs(ui, &mut *work)) }
        self.dialog(cx, work);
        let [top, bottom] = split::rows(ui, "agents.timers", [Size::Rest(120.0), Size::Fixed(270.0, 110.0)]);
        pane(ui, top, |ui| {
            controls::toolbar(ui, |ui| { controls::search(ui, &mut self.table.filter, "Find a timer", 220.0); });
            let mut gone = None;
            let out = self.table.view(TIMERS, rows.len(), |r| i(&rows[r], "id")).single().empty("No timers yet.")
                .icon(|r| (Icon::Timer, if s(&rows[r], "state") == "running" { Some(colors().ok) } else { None }))
                .text(|r, c| { let t = &rows[r]; match c { 0 => s(t, "name").into(), 1 => show_interval(i(t, "interval_ms")).into(), 2 => if b(t, "repeating") { "Yes" } else { "No" }.into(), _ => match s(t, "state") { "running" => match self.ends.get(&i(t, "id")) { Some((_, end)) => format!("Running, {} left", show_interval(((end - clock).max(0.0).ceil() * 1000.0) as i64)).into(), None => "Running".into() }, "paused" => format!("Paused, {} left", show_interval(i(t, "paused_remaining_ms"))).into(), "expired" => "Expired".into(), _ => Cow::from("Stopped") } } }).show(ui);
            if out.changed { self.grid.reset(); self.made = None }
            out.menu(|ui, id| {
                let Some(t) = rows.iter().find(|t| i(t, "id") == id) else { return };
                if menu::item(ui, Icon::Duplicate, "Copy...", "").clicked() { copy(work, t) }
                if menu::item(ui, Icon::AreaProgramming, does::OPEN, "").clicked() { does::open(cx, Thing { agent, id, name: s(t, "name"), one: "timer" }, 100_000 + id) }
                menu::separator(ui);
                if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { gone = Some(id) }
            });
            if keys(ui, out.focused) && ui.input(|k| k.key_pressed(egui::Key::Delete)) { gone = self.table.one() }
            if let Some(t) = gone.and_then(|id| rows.iter().find(|t| i(t, "id") == id)) { delete(work, t) }
        });
        pane(ui, bottom, |ui| {
            if waits { return states::loading(ui, "Reading the new timer...") }
            let Some(t) = one else { states::empty(ui, Icon::Timer, "No timers yet", "A timer counts down, then runs a script. Use Add timer."); return };
            controls::pane_title(ui, s(t, "name"), |_| {});
            // Too narrow for both beside each other: one over the other.
            let [form, script] = if ui.available_width() < 521.0 { split::rows(ui, "agents.timer.low", [Size::Fixed(120.0, 60.0), Size::Rest(90.0)]) } else { split::columns(ui, "agents.timer", [Size::Fixed(380.0, 260.0), Size::Rest(260.0)]) };
            pane(ui, script, |ui| { let id = i(t, "id"); does::show(ui, cx, Thing { agent, id, name: s(t, "name"), one: "timer" }, &does::TIMER.map(|(n, w)| (n + id, w)), "No script starts this timer yet.") });
            pane(ui, form, |ui| controls::padded(ui, |ui| {
                let props = [Prop::new("name", "Name", s(t, "name"), Kind::Text), { let mut p = Prop::new("interval_ms", "Interval", show_interval(i(t, "interval_ms")), Kind::Text); p.help = "Hours:minutes:seconds, for example 0:05:00".into(); p }, Prop::new("repeating", "Repeating", b(t, "repeating").to_string(), Kind::Bool)];
                let Some(c) = self.grid.show(ui, "timer", &props) else { return };
                let v = match c.key.as_str() { "name" => json!(c.value), "repeating" => json!(c.value == "true"), _ => match interval(&c.value) { Some(ms) => json!(ms), None => { parts::wrong(cx.ctx, format!("{WRITE}.")); return } } };
                let args = |v: Value| { let mut a = json!({ "id": i(t, "id") }); a[&c.key] = v; a };
                work.go(cx, Plan::new("timer_modify", args(v), "Timer saved").back(args(t[&c.key].clone())));
            }));
        });
    }
    fn dialog(&mut self, cx: &Cx, work: &mut Work) {
        let Some((mut name, mut time)) = self.add.take() else { return };
        let ms = interval(&time);
        let why = if name.trim().is_empty() { "Give it a name" } else if ms.is_none() { WRITE } else { "" };
        let (mut add, mut close) = (false, false);
        let open = crate::parts::window(cx.ctx, "Add a timer", 440.0, |ui| {
            controls::row(ui, "Name", |ui| { let r = controls::field(ui, &mut name, "", 240.0); controls::start_here(controls::named(r, "Name")) });
            controls::row(ui, "Interval", |ui| { let r = controls::field(ui, &mut time, "", 92.0); controls::named(parts::tabbed(r, time.chars().count()), "Interval"); controls::hint(ui, "Hours:minutes:seconds") });
        }, |ui, enter| {
            add = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, why.is_empty(), why).clicked() || enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            crate::parts::why(ui, why);
        });
        if add { work.go(cx, Plan::new("timer_add", json!({ "name": name.trim(), "interval_ms": ms, "repeating": false }), format!("Added {}", name.trim())).then(Then::ShowRow)) } else if open && !close { self.add = Some((name, time)) }
    }
}

// ---------------------------------------------------------------- variables
struct NewVar { name: String, kind: i64, value: String, about: String }
#[derive(Default, Clone, Copy, PartialEq)]
enum Which { #[default] All, Own, Fixed }
#[derive(Default)]
pub struct Variables { table: Table, grid: Props, system: bool, /** With the system variables: all, only the project's own, only those of devices. */ which: Which, /** The selected one is the project's own, so it can be deleted. */ own: bool, add: Option<NewVar>, /** Values that moved while the program was looking, and when. */ live: HashMap<(i64, i64), (String, String)> }
const VARS: &[Column] = &[Column::new("name", "Name", 220.0).grow(), Column::new("value", "Value", 200.0), Column::new("type", "Type", 90.0), Column::new("when", "Last Updated", 112.0), Column::new("about", "Description", 220.0), Column::new("owner", "Belongs to", 170.0)];
/// The words of the list and of Composer, each with what it holds.
const TYPES: &[(i64, &str)] = &[(4, "Boolean: true or false"), (2, "Number: a whole number"), (3, "Float: a number with decimals"), (1, "String: text"), (14, "Device: one device of the project")];
fn vid(v: &Value) -> i64 { i(v, "device_id") * 1_000_000 + i(v, "variable_id") }

/// When it changed last: seen here, or by the log of the program; empty for not since it is connected.
fn self_time(live: &HashMap<(i64, i64), String>, log: &HashMap<(i64, i64), String>, at: (i64, i64)) -> String { live.get(&at).or_else(|| log.get(&at)).cloned().unwrap_or_default() }

impl Variables {
    pub fn on_event(&mut self, e: &LiveEvent) {
        let int = |ks: &[&str]| ks.iter().find_map(|k| e.data[*k].as_i64().or_else(|| e.data[*k].as_str()?.parse().ok()));
        if let (Some(d), Some(v), Some(x)) = (int(&["device_id", "iddevice", "device"]), int(&["variable_id", "idvariable", "variable"]), e.data.get("value")) { if self.live.len() > 5000 { self.live.clear() } self.live.insert((d, v), (crate::work::plain(x), kit::when::now().house().time())); }
    }
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        if let Some(v) = work.take(Then::ShowRow) { self.table.select(100_001 * 1_000_000 + v["variable"]["variable_id"].as_i64().unwrap_or_else(|| i(&v, "variable_id"))); self.grid.reset() }
        let mut gone = None;
        // Which one Delete would take is known from the last frame's list.
        let (picked, own) = (self.table.one(), self.own);
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::Add, "Add variable").clicked() { self.add = Some(NewVar { name: String::new(), kind: 0, value: String::new(), about: String::new() }) }
            // As in Composer: Add and Delete stand together.
            if controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, picked.is_some() && own, if picked.is_none() { "Select a variable first" } else { "It belongs to a device" }).clicked() { gone = picked }
            controls::search(ui, &mut self.table.filter, "Find a variable", 220.0);
            if controls::switch(ui, &mut self.system, "Display System Variables").changed() { self.table.selected.clear() }
            if self.system && controls::segments(ui, &mut self.which, &[(Which::All, "All"), (Which::Own, "Made here"), (Which::Fixed, "Of devices, cannot be removed")]) { self.table.selected.clear() }
        });
        self.dialog(cx, work);
        let args = if self.system { json!({ "system": true }) } else { json!({}) };
        let Some(all) = cx.ops.read::<Value>("agents", "variables", args).show(ui, cx.ops, "Reading the variables...") else { return };
        let which = if self.system { self.which } else { Which::All };
        let rows: Vec<&Value> = list(&all, "variables").iter().filter(|v| match which { Which::All => true, Which::Own => b(v, "custom"), Which::Fixed => !b(v, "custom") }).collect();
        // What changed since the program is connected, also before this page was open.
        let log = if cx.ops.has("tools") { cx.ops.read::<Value>("tools", "variable_log", json!({ "limit": 2000 })).value } else { None };
        let logged: HashMap<(i64, i64), String> = log.iter().flat_map(|l| list(l, "changes")).map(|c| ((i(c, "device_id"), i(c, "variable_id")), kit::when::ms(i(c, "ts")).house().time())).collect();
        let live_times: HashMap<(i64, i64), String> = self.live.iter().map(|(k, l)| (*k, l.1.clone())).collect();
        let changed = |v: &Value| { let at = (i(v, "device_id"), i(v, "variable_id")); self_time(&live_times, &logged, at) };
        let live = self.live.clone();
        let now = |v: &'_ Value| live.get(&(i(v, "device_id"), i(v, "variable_id"))).map(|l| l.0.clone()).unwrap_or_else(|| s(v, "value").into());
        let named = |v: &Value| { let n = now(v); if n == s(v, "value") { s(v, "value_name").to_string() } else { list(&all, "devices").iter().find(|d| i(d, "id").to_string() == n).map_or(String::new(), |d| s(d, "name").into()) } };
        let shown = |v: &Value| if i(v, "type") == 14 { let n = named(v); if n.is_empty() { "None".into() } else { n } } else if i(v, "type") == 4 { if matches!(now(v).to_lowercase().as_str(), "1" | "true") { "True".to_string() } else { "False".into() } } else { now(v) };
        let rename = |work: &mut Work, v: &Value| work.name("Rename the variable", s(v, "name"), "Rename", "name", Plan::new("variable_rename", json!({ "variable_id": i(v, "variable_id") }), "Renamed to {}"));
        let [top, bottom] = split::rows(ui, "agents.variables", [Size::Rest(120.0), Size::Fixed(300.0, 110.0)]);
        self.own = self.table.one().is_some_and(|id| rows.iter().any(|v| vid(v) == id && b(v, "custom")));
        pane(ui, top, |ui| {
            let roomy = ui.available_width() > 900.0;
            let cols: Vec<Column> = VARS.iter().filter(|c| match c.key { "owner" => self.system, "about" | "when" => roomy || !self.system, _ => true }).copied().collect();
            let out = self.table.view(&cols, rows.len(), |r| vid(rows[r])).single().empty("No variables yet.").icon(|_| (Icon::Variable, None))
                .text(|r, c| { let v = &rows[r]; match cols[c].key { "name" => s(v, "name").into(), "value" => shown(v).into(), "type" => s(v, "type_name").into(), "about" => s(v, "description").into(), "when" => changed(v).into(), _ => Cow::from(s(v, "owner")) } }).show(ui);
            if out.changed { self.grid.reset() }
            out.menu(|ui, id| {
                let Some(v) = rows.iter().find(|v| vid(v) == id) else { return };
                let why = if b(v, "custom") { "" } else { "It belongs to a device" };
                if menu::item_with(ui, Icon::Rename, "Rename...", "F2", None, why).clicked() { rename(work, v) }
                if menu::item(ui, Icon::AreaProgramming, does::OPEN, "").on_hover_text("The script that runs when it changes").clicked() { cx.publish(Msg::OpenScript { event: EventRef { device: i(v, "device_id"), event: 0, variable: Some(i(v, "variable_id")), title: s(v, "name").into() }, step: None }) }
                menu::separator(ui);
                if !why.is_empty() { menu::item_with(ui, Icon::Delete, "Delete...", "", None, why); }
                else if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { gone = Some(id) }
            });
            let own = |id: i64| rows.iter().find(|v| vid(v) == id && b(v, "custom"));
            if keys(ui, out.focused) {
                if ui.input(|k| k.key_pressed(egui::Key::Delete)) { gone = self.table.one() }
                if ui.input(|k| k.key_pressed(egui::Key::F2)) && let Some(v) = self.table.one().and_then(own) { rename(work, v) }
            }
            if let Some(v) = gone.and_then(own) {
                let (n, name) = (i(v, "variable_id"), s(v, "name"));
                work.gone(format!("Delete {name}?"), "The variable and its value are lost. The controller also takes out every line that sets it, every If or While that starts with it, with all lines inside, and every further condition on it, so that If runs more often. A line that only copies it stays, and copies nothing. This cannot be undone.", "Delete", Of::Variable(n), Plan::new("variable_remove", json!({ "variable_id": n }), format!("Deleted {name}")));
            }
        });
        pane(ui, bottom, |ui| {
            let Some(v) = self.table.one().and_then(|id| rows.iter().find(|v| vid(v) == id)) else { states::empty(ui, Icon::Variable, "No variable selected", "Select a variable to change it."); return };
            controls::pane_title(ui, s(v, "name"), |_| {});
            kit::scroll(ui, "variable values", |ui| controls::padded(ui, |ui| {
                let custom = b(v, "custom");
                let kind = match i(v, "type") { _ if !custom || b(v, "truncated") => Kind::Read, 4 => Kind::Choice(vec![("0".into(), "False".into()), ("1".into(), "True".into())]), 2 => Kind::Number { min: Some(-2_147_483_648.0), max: Some(2_147_483_647.0), whole: true }, 3 => Kind::Number { min: None, max: None, whole: false },
                    14 => Kind::Choice(std::iter::once(("0".to_string(), "None".to_string())).chain(list(&all, "devices").iter().map(|d| (i(d, "id").to_string(), s(d, "name").to_string()))).collect()), _ => Kind::Text };
                let value = if i(v, "type") == 14 && custom { now(v) } else if matches!(kind, Kind::Choice(_)) { if shown(v) == "True" { "1".to_string() } else { "0".into() } } else { shown(v) };
                let mut props = vec![Prop::new("value", "Value", value.clone(), kind)];
                if custom { props.insert(0, Prop::new("name", "Name", s(v, "name"), Kind::Text)); props.push(Prop::new("description", "Description", s(v, "description"), Kind::Text)) } else { props.extend([Prop::read("Belongs to", s(v, "owner")), Prop::read("Description", s(v, "description"))]) }
                props.push(Prop::read("Type", TYPES.iter().find(|t| t.0 == i(v, "type")).map_or(s(v, "type_name"), |t| t.1)));
                props.push(Prop::read("Last Updated", match changed(v) { t if t.is_empty() => "Not since this program is connected".to_string(), t => t }));
                let c = self.grid.show(ui, "variable", &props);
                ui.add_space(8.0);
                does::of(ui, cx, if custom { Of::Variable(i(v, "variable_id")) } else { Of::Theirs(i(v, "device_id"), i(v, "variable_id")) }, "No script uses it.");
                let Some(c) = c else { return };
                let args = |x: &str| { let mut a = json!({ "variable_id": i(v, "variable_id") }); a[&c.key] = json!(x); a };
                let old = if c.key == "value" { value.as_str() } else { s(v, &c.key) };
                self.live.remove(&(i(v, "device_id"), i(v, "variable_id")));
                work.go(cx, Plan::new(if c.key == "name" { "variable_rename" } else { "variable_set" }, args(&c.value), "Variable saved").back(args(old)));
            }));
        });
    }
    fn dialog(&mut self, cx: &Cx, work: &mut Work) {
        let Some(mut n) = self.add.take() else { return };
        let why = if n.kind == 0 { "Pick its type: it stays what it is" } else if n.name.trim().is_empty() { "Give it a name" } else if n.kind == 2 && !n.value.trim().is_empty() && n.value.trim().parse::<i32>().is_err() { "The value of a Number is a whole number from -2147483648 to 2147483647" } else if n.kind == 3 && !n.value.trim().is_empty() && n.value.trim().parse::<f64>().is_err() { "The value of a Float is a number, like 21.5" } else { "" };
        let (mut add, mut close) = (false, false);
        let open = crate::parts::window(cx.ctx, "Add a variable", 440.0, |ui| {
            controls::row(ui, "Name", |ui| { let r = controls::field(ui, &mut n.name, "", 240.0); controls::start_here(controls::named(r, "Variable name")) });
            controls::row(ui, "Type", |ui| ui.horizontal_wrapped(|ui| for (k, t) in TYPES { let (t, what) = t.split_once(": ").unwrap_or((t, "")); if controls::chip(ui, t, n.kind == *k).on_hover_text(what).clicked() && n.kind != *k { n.kind = *k; n.value.clear() } }));
            if !matches!(n.kind, 0 | 14) { controls::row(ui, "Value", |ui| if n.kind == 4 { let mut on = n.value == "1"; let t = if on { "True" } else { "False" }; controls::switch_named(ui, &mut on, t, "Value"); n.value = if on { "1".into() } else { "0".into() } } else { let r = controls::field(ui, &mut n.value, if n.kind == 1 { "" } else { "0" }, 240.0); controls::named(r, "Value"); }); }
            controls::row(ui, "Description", |ui| { let r = controls::field(ui, &mut n.about, "", 240.0); controls::named(r, "Description") });
        }, |ui, enter| {
            add = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, why.is_empty(), why).clicked() || enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            crate::parts::why(ui, why);
        });
        if add { work.go(cx, Plan::new("variable_add", json!({ "name": n.name.trim(), "type": n.kind, "value": if n.value.trim().is_empty() && matches!(n.kind, 2 | 3 | 14) { "0" } else { n.value.trim() }, "description": n.about.trim() }), format!("Added {}", n.name.trim())).then(Then::ShowRow)) }
        else if open && !close { self.add = Some(n) }
    }
}

// ---------------------------------------------------------------- macros
#[derive(Default)]
pub struct Macros { table: Table, made: Option<i64> }
impl Macros {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { self.made = Some(i(&v, "id")).filter(|n| *n > 0) }
        let Some(all) = cx.ops.read::<Value>("agents", "macros", json!({})).show(ui, cx.ops, "Reading the macros...") else { return };
        let rows = list(&all, "macros");
        let waits = waits(&mut self.made, &mut self.table, |id| rows.iter().any(|m| i(m, "id") == id));
        if !waits && self.table.one().is_none_or(|id| !rows.iter().any(|m| i(m, "id") == id)) && let Some(m) = rows.first() { self.table.select(i(m, "id")) }
        let one = self.table.one().filter(|_| !waits).and_then(|id| rows.iter().find(|m| i(m, "id") == id));
        let run = |m: &Value| Plan::new("macro_run", json!({ "id": i(m, "id") }), format!("{} started", s(m, "name")));
        let del = |work: &mut Work, m: &Value| work.gone(format!("Delete {}?", s(m, "name")), &kit::keys::named("Its script and every line that runs it go with it. Ctrl+Z brings them back."), "Delete", Of::Thing(agent, i(m, "id")), Plan::new("macro_delete", json!({ "id": i(m, "id"), "confirm": true }), format!("Deleted {}", s(m, "name"))).of("find"));
        let rename = |work: &mut Work, m: &Value| work.name("Rename the macro", s(m, "name"), "Rename", "to", Plan::new("macro_rename", json!({ "id": i(m, "id") }), "Renamed to {}").of("find").then(Then::ShowRow).noted());
        let script = |cx: &mut Cx, m: &Value| does::open(cx, Thing { agent, id: i(m, "id"), name: s(m, "name"), one: "macro" }, i(m, "id"));
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::Add, "Add macro").clicked() { work.name("Add a macro", "", "Add", "name", Plan::new("macro_add", json!({}), "Added {}").of("find").then(Then::ShowRow)) }
            controls::search(ui, &mut self.table.filter, "Find a macro", 220.0);
            let on = one.is_some();
            if controls::button_with(ui, Icon::Play, "Run", controls::Tone::Quiet, on, "Select a macro first").on_hover_text("Runs its script in the real house now").clicked() && let Some(m) = one { work.go(cx, run(m)) }
            if controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, on, "Select a macro first").clicked() && let Some(m) = one { del(work, m) }
        });
        if rows.is_empty() && !waits { states::empty(ui, Icon::Macro, "No macros yet", "A macro is a script with a name that many buttons and events can run."); return }
        let [left, main] = split::columns(ui, "agents.macros", [Size::Fixed(380.0, 220.0), Size::Rest(300.0)]);
        let out = pane(ui, left, |ui| self.table.view(&[Column::new("name", "Name", 200.0).grow(), Column::new("id", "ID", 60.0).right()], rows.len(), |r| i(&rows[r], "id")).single().empty("No macro fits.").icon(|_| (Icon::Macro, None))
            .text(|r, c| if c == 0 { s(&rows[r], "name").into() } else { i(&rows[r], "id").to_string().into() }).show(ui));
        if out.changed { self.made = None }
        if let Some(m) = out.activated.and_then(|id| rows.iter().find(|m| i(m, "id") == id)) { script(cx, m) }
        out.menu(|ui, id| {
            let Some(m) = rows.iter().find(|m| i(m, "id") == id) else { return };
            if menu::item(ui, Icon::AreaProgramming, does::OPEN, "Enter").clicked() { script(cx, m) }
            if menu::item(ui, Icon::Play, "Run", "").clicked() { work.go(cx, run(m)) }
            if menu::item(ui, Icon::Rename, "Rename...", "F2").clicked() { rename(work, m) }
            menu::separator(ui);
            if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { del(work, m) }
        });
        if keys(ui, out.focused) && let Some(m) = one {
            if ui.input(|k| k.key_pressed(egui::Key::F2)) { rename(work, m) }
            if ui.input(|k| k.key_pressed(egui::Key::Delete)) { del(work, m) }
        }
        pane(ui, main, |ui| {
            if waits { return states::loading(ui, "Reading the new macro...") }
            let Some(m) = one else { return };
            controls::pane_title(ui, s(m, "name"), |_| {});
            does::show(ui, cx, Thing { agent, id: i(m, "id"), name: s(m, "name"), one: "macro" }, &[(i(m, "id"), "Script")], "Nothing runs this macro yet. In Programming, pick an event, then add the macro as an action.");
        });
    }
}

// ---------------------------------------------------------------- custom buttons
#[derive(Default)]
pub struct Buttons { table: Table, /** The menu in the form. It follows the list one frame later, so what was typed goes to the menu it was typed for. */ open: Option<i64>, made: Option<i64>, /** A menu that is being added: its room, its name and the names of its buttons. */ new: Option<(i64, String, Vec<String>)>, /** A menu that goes to another room. */ moving: Option<Moving> }
/// The menu that was made in the other room, and the old one, whose scripts still have to go there.
struct Moving { old: Value, new: Value }
/// The names of the six places of a menu, empty for one that is not used.
fn places(x: &Value) -> Vec<String> {
    let mut names = vec![String::new(); 6];
    for k in list(x, "buttons") { if let Some(n) = names.get_mut((i(k, "slot") - 1).max(0) as usize) { *n = s(k, "name").into() } }
    names
}
/// Why a menu cannot be stored like this.
fn lacks(name: &str, buttons: &[String]) -> &'static str { if name.trim().is_empty() { "Give the menu a name" } else if buttons.iter().all(|n| n.trim().is_empty()) { "Give at least one button a name" } else { "" } }
impl Buttons {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        let Some(all) = cx.ops.read::<Value>("agents", "button_screens", json!({})).show(ui, cx.ops, "Reading the menus...") else { return };
        let rows = list(&all, "screens");
        let key = |x: &Value| i(x, "room_id") * 1000 + i(x, "id");
        let find = |id: Option<i64>| id.and_then(|id| rows.iter().find(|x| key(x) == id));
        if let Some(v) = work.take(Then::Moved) { self.moving = Some(Moving { old: v["old"].clone(), new: v }) }
        self.take_along(cx, work, agent);
        if let Some(v) = work.take(Then::ShowRow) { self.new = None; self.made = Some(key(&v)).filter(|n| *n > 0) }
        let waits = waits(&mut self.made, &mut self.table, |id| rows.iter().any(|x| key(x) == id));
        if self.new.is_none() && !waits && find(self.table.one()).is_none() && let Some(r) = rows.first() { self.table.select(key(r)) }
        if find(self.open).is_none() { self.open = self.table.one() }
        let rooms: Vec<(i64, &str)> = std::iter::once((0, "Every room")).chain(list(&all, "rooms").iter().map(|r| (i(r, "id"), s(r, "name")))).collect();
        let [left, main] = split::columns(ui, "agents.buttons", [Size::Fixed(300.0, 200.0), Size::Rest(420.0)]);
        pane(ui, left, |ui| {
            controls::toolbar(ui, |ui| {
                if controls::primary(ui, Icon::Add, "Add Menu").clicked() { self.table.selected.clear(); self.new = Some((0, String::new(), vec![String::new(); 6])) }
                let one = find(self.table.one());
                if controls::button_with(ui, Icon::Delete, "Remove", controls::Tone::Quiet, one.is_some(), "Select a menu first").clicked() && let Some(x) = one { remove(work, agent, x) }
            });
            controls::toolbar(ui, |ui| { controls::search(ui, &mut self.table.filter, "Find a menu or a room", 0.0); });
            let out = self.table.view(&[Column::new("name", "Menu Name", 140.0).grow(), Column::new("room", "Room", 120.0)], rows.len(), |r| key(&rows[r])).single().empty("No menus yet.").icon(|_| (Icon::Keypad, None))
                .text(|r, c| s(&rows[r], if c == 0 { "name" } else { "room" }).into()).show(ui);
            if out.changed && self.table.one().is_some() { self.new = None }
            out.menu(|ui, id| if let Some(x) = find(Some(id)) && menu::danger(ui, Icon::Delete, "Remove...", "Del").clicked() { remove(work, agent, x) });
            if keys(ui, out.focused) && ui.input(|k| k.key_pressed(egui::Key::Delete)) && let Some(x) = find(self.table.one()) { remove(work, agent, x) }
        });
        pane(ui, main, |ui| {
            if waits { return states::loading(ui, "Reading the new menu...") }
            if self.new.is_some() { return self.add(ui, cx, work, &rooms) }
            let Some(x) = find(self.open) else { states::empty(ui, Icon::Keypad, "No menus yet", "A menu shows up to six buttons of your own in a room, in the app and on touch screens."); return };
            controls::pane_title(ui, s(x, "name"), |ui| if work.busy("button_screen_set") { states::busy(ui) });
            let names = places(x);
            let mut to = None;
            kit::scroll(ui, "menu", |ui| controls::padded(ui, |ui| {
                controls::row(ui, "Menu Name", |ui| if let Some(t) = controls::typed(ui, "Menu Name", s(x, "name"), "", 260.0) { to = Some((t, names.clone())) });
                controls::row(ui, "Room", |ui| {
                    let mut room = i(x, "room_id");
                    if controls::choice(ui, "Room", &mut room, &rooms, 260.0) && room != i(x, "room_id") {
                        let to = rooms.iter().find(|r| r.0 == room).map_or("", |r| r.1);
                        let names: Vec<&str> = names.iter().map(|n| n.trim()).collect();
                        work.really(format!("Move {} to {to}?", s(x, "name")), "The menu is made again in the other room, with what its buttons do. When all of it is there, it is taken out of this one.", "Move", Plan::new("button_screen_add", json!({ "room_id": room, "name": s(x, "name"), "buttons": names }), "").then(Then::Moved).with(json!({ "old": x })));
                    }
                });
                ui.add_space(8.0);
                controls::heading(ui, "Buttons");
                for (n, name) in names.iter().enumerate() {
                    let button = format!("Button {}", n + 1);
                    controls::row(ui, &button, |ui| {
                        if let Some(t) = controls::typed(ui, &button, name, "Not Defined", 220.0) { let mut all = names.clone(); all[n] = t; to = Some((s(x, "name").into(), all)) }
                        let Some(k) = list(x, "buttons").iter().find(|k| i(k, "slot") == n as i64 + 1) else { return };
                        let r = controls::button_with(ui, Icon::AreaProgramming, does::OPEN, controls::Tone::Quiet, true, "");
                        if controls::named(r, &format!("{}: button {}", does::OPEN, n + 1)).clicked() { does::open(cx, Thing { agent, id: i(k, "id"), name: s(k, "name"), one: "button" }, i(k, "id")) }
                        crate::parts::aside(ui, &does::brief(cx, agent, i(k, "id")).unwrap_or_else(|| "Does nothing yet".into()));
                    });
                }
                ui.add_space(6.0);
                small(ui, "A button with an empty name is taken away. Its script is kept: a new button in the same place does it again.");
            }));
            let Some((name, buttons)) = to else { return };
            let why = lacks(&name, &buttons);
            if !why.is_empty() { return kit::toast::error(cx.ctx, format!("{why}. Nothing was changed.")) }
            let args = |name: &str, b: &[String]| json!({ "id": i(x, "id"), "room_id": i(x, "room_id"), "name": name.trim(), "buttons": b.iter().map(|n| n.trim()).collect::<Vec<_>>() });
            work.go(cx, Plan::new("button_screen_set", args(&name, &buttons), format!("{} saved", name.trim())).back(args(s(x, "name"), &names)).noted());
        });
        self.open = self.table.one();
    }
    /// What the buttons of a moved menu do goes to the new ones, script by script; the old menu goes when all of it is there.
    fn take_along(&mut self, cx: &mut Cx, work: &mut Work, agent: i64) {
        let Some(m) = &self.moving else { return };
        let read = cx.ops.read::<Value>("agents", "uses", json!({ "agent": agent, "id": i(&m.old, "room_id") * 10 + i(&m.old, "id") }));
        let failed = |cx: &Cx, e: &str| kit::toast::error(cx.ctx, format!("The menu is in the new room, but what its buttons do could not be read: {e} The old one is still there."));
        if let Some(e) = &read.error { failed(cx, &e.message); self.moving = None; return }
        let Some(uses) = read.value else { cx.ctx.request_repaint(); return };
        let mut scripts = vec![];
        for from in list(&uses, "own_scripts").iter().map(|o| i(o, "event")) {
            let Some(to) = same_event(&m.old, &m.new, from) else { continue };
            let r = cx.ops.read::<Value>("programming", "script", json!({ "device": agent, "event": from }));
            if let Some(e) = &r.error { failed(cx, &e.message); self.moving = None; return }
            let Some(v) = r.value else { cx.ctx.request_repaint(); return };
            let steps: Vec<Value> = list(&v, "steps").iter().map(|x| x["id"].clone()).collect();
            if !steps.is_empty() { scripts.push((from, to, steps)) }
        }
        let name = s(&m.new, "name").to_string();
        let mut plan = Plan::new("button_screen_remove", json!({ "room_id": i(&m.old, "room_id"), "id": i(&m.old, "id") }), format!("{name} is in {} now", s(&m.new, "room")));
        for (from, to, steps) in scripts.into_iter().rev() { plan = Plan::new("copy_steps", json!({ "from_device": agent, "from_event": from, "steps": steps, "device": agent, "event": to }), "").of("programming").silent().and_then(plan) }
        work.go(cx, plan);
        self.made = Some(i(&m.new, "room_id") * 1000 + i(&m.new, "id"));
        self.moving = None;
    }
    /// A new menu is stored when it has a name and a button: the controller keeps none without.
    fn add(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, rooms: &[(i64, &str)]) {
        let Some((room, name, buttons)) = &mut self.new else { return };
        controls::pane_title(ui, "New menu", |_| {});
        let (mut add, mut close) = (false, false);
        kit::scroll(ui, "new menu", |ui| controls::padded(ui, |ui| {
            controls::row(ui, "Menu Name", |ui| { let r = controls::field(ui, name, "", 260.0); controls::start_here(controls::named(r, "Menu Name")) });
            controls::row(ui, "Room", |ui| controls::choice(ui, "Room", room, rooms, 260.0));
            ui.add_space(8.0);
            controls::heading(ui, "Buttons");
            for (n, t) in buttons.iter_mut().enumerate() { let button = format!("Button {}", n + 1); controls::row(ui, &button, |ui| { let r = controls::field(ui, t, "Not Defined", 260.0); controls::named(r, &button) }); }
            ui.add_space(8.0);
            let why = if work.busy("button_screen_add") { "Adding it" } else { lacks(name, buttons) };
            ui.horizontal(|ui| {
                add = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, why.is_empty(), why).clicked();
                close = controls::button(ui, Icon::Close, "Cancel").clicked();
                if !why.is_empty() { small(ui, why) }
            });
        }));
        if add { work.go(cx, Plan::new("button_screen_add", json!({ "room_id": *room, "name": name.trim(), "buttons": buttons.iter().map(|n| n.trim()).collect::<Vec<_>>() }), format!("Added {}", name.trim())).then(Then::ShowRow).noted()) }
        if close { self.new = None }
    }
}
/// The event of the new menu that is the same press as `event` of the old one: a button has two events, its number and the next.
fn same_event(old: &Value, new: &Value, event: i64) -> Option<i64> {
    let k = list(old, "buttons").iter().find(|k| (0..2).contains(&(event - i(k, "id"))))?;
    let to = list(new, "buttons").iter().find(|n| n["slot"] == k["slot"])?;
    Some(i(to, "id") + event - i(k, "id"))
}
fn remove(work: &mut Work, agent: i64, x: &Value) { work.gone(format!("Remove {}?", s(x, "name")), format!("The menu, its buttons and their scripts go. {}", parts::BACK), "Remove", Of::Thing(agent, i(x, "room_id") * 10 + i(x, "id")), Plan::new("button_screen_remove", json!({ "room_id": i(x, "room_id"), "id": i(x, "id") }), format!("Removed {}", s(x, "name")))) }

#[cfg(test)]
mod tests {
    #[test]
    fn the_scripts_of_a_moved_menu_go_to_the_same_places() {
        let (old, new) = (area::json!({ "buttons": [{ "id": 15102, "slot": 1 }, { "id": 15108, "slot": 4 }] }), area::json!({ "buttons": [{ "id": 17202, "slot": 1 }, { "id": 17208, "slot": 4 }] }));
        assert_eq!([15102, 15103, 15109, 15104].map(|e| super::same_event(&old, &new, e)), [Some(17202), Some(17203), Some(17209), None]);
    }
    #[test]
    fn a_menu_has_six_places_and_needs_a_name_and_a_button() {
        let names = super::places(&area::json!({ "buttons": [{ "id": 15202, "slot": 1, "name": "Start" }, { "id": 15208, "slot": 4, "name": "Pause" }] }));
        assert_eq!(names, ["Start", "", "", "Pause", "", ""]);
        assert_eq!((super::lacks("Film", &names), super::lacks(" ", &names)), ("", "Give the menu a name"));
        assert_eq!(super::lacks("Film", &[String::new(), " ".into()]), "Give at least one button a name");
    }
    #[test]
    fn a_copy_gets_a_name_that_is_free() {
        let all = [area::json!({ "name": "Hall" }), area::json!({ "name": "hall copy" })];
        assert_eq!((super::copied("Hall", &all[..1]), super::copied("Hall", &all)), ("Hall copy".into(), "Hall copy 2".into()));
    }
    #[test]
    fn intervals_are_read_the_way_people_write_them() {
        assert_eq!([super::interval("1:30:00"), super::interval("5:00"), super::interval("90"), super::interval("0"), super::interval("a:3")], [Some(5_400_000), Some(300_000), Some(90_000), None, None]);
        assert_eq!(super::show_interval(5_400_000), "1:30:00");
        assert_eq!(["10m", "10 min", "1h 30m", "90 sec", "1 hour"].map(super::interval), [Some(600_000), Some(600_000), Some(5_400_000), Some(90_000), Some(3_600_000)]);
        assert_eq!(["10 x", "min", "m 10", "5m 1h", "1h 30", "5m 5m", "0 min", "99999999999999999h"].map(super::interval), [None; 8]);
    }
}
