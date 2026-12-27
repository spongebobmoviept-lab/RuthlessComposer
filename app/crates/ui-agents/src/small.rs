//! The smaller agents. Each function draws one screen from one or two reads.
use crate::schedule::{date, day_start};
use crate::gone::Of;
use crate::parts::{choice, small, days_line, helped, options, value_of, whole};
use crate::work::{Plan, Then, Work, b, count, i, list, s, sections};
use area::{Cx, Msg, Value, json};
use egui::Ui;
use kit::props::Kind;
use kit::{Column, Icon, Prop, Props, Table, colors, controls, menu, states, tabs};
use std::collections::{BTreeMap, BTreeSet};

/// The state of all of them: only one is on screen, so they share it. `reset` when another opens.
#[derive(Default)]
pub struct Small { grid: Props, /** The devices of Communication V2. */ doorbells: crate::doorbells::Doorbells, /** The programs of the Daylight agent. */ daylight: crate::daylight::Daylight, /** A file of Color presets that is asked for; true to write one. */ file: Option<kit::Files<bool>>, /** What was typed and not taken stays in its field. */ refused: crate::parts::Refused, /** The photos of the Screen Saver. */ photos: crate::photos::Photos, table: Table, tab: usize, user: Option<User>, look: Look, favorites: BTreeSet<&'static str>, /** The action whose values are being asked. */ act: Option<Act>, /** The last action and what the agent printed for it. */ said: Option<(String, String)>, /** Lua that is typed for an agent, and what it printed. */ code: String, printed: Option<String>, /** The agent's own manual, laid out once. */ doc: Option<(String, kit::Doc)> }
struct User { name: String, password: String, again: String, change: bool }
/// An action of a downloaded agent and the values typed for it, by the name the driver gives each.
/// `title` and `yes` are the words of the button that opened it, `known` are values that are filled in already and not
/// asked, `back` takes it back.
struct Act { action: Value, typed: BTreeMap<String, String>, title: String, yes: &'static str, known: Vec<&'static str>, back: Option<Value>, ok: String }
impl Act {
    /// The window starts with what the driver gives as the usual value.
    fn new(action: &Value) -> Act { Act { title: s(action, "name").into(), yes: "Send", known: vec![], back: None, ok: format!("{} sent", s(action, "name")), action: action.clone(), typed: list(action, "params").iter().map(|p| (s(p, "name").to_string(), s(p, "default").to_string())).collect() } }
    fn given(&self) -> Value { Value::Object(self.typed.iter().map(|(k, v)| (k.clone(), json!(v.trim()))).collect()) }
    /// Why it cannot be sent yet, in the words of the op that would refuse it.
    fn why(&self) -> String { c4_area_agents::generic::action_values(&self.action, Some(&self.given())).err().unwrap_or_default() }
}
struct Look { span: i64, from: String, to: String, severity: String, category: String, sub: String, /** Only this device, picked from an event. */ device: Option<(i64, String)>, found: Option<Vec<Value>>, more: bool, next: i64, args: Value }
impl Default for Look { fn default() -> Self { let d = crate::schedule::typed_day(kit::when::today()); Look { span: 86_400, from: d.clone(), to: d, severity: String::new(), category: String::new(), sub: String::new(), device: None, found: None, more: false, next: 0, args: Value::Null } } }
/// Under the time of the backup: what the controller makes of it. "Next run" is only on the page when there is one.
fn when_it_runs(on: bool, no_day: bool, next: bool) -> &'static str {
    match (on, no_day, next) {
        (true, true, _) => "Choose a day above first: without one no backup runs. The controller then picks the minute itself, up to an hour before this time.",
        (_, _, true) => "The controller picks the minute itself, up to an hour before this time. Next run says when.",
        _ => "The controller picks the minute itself, up to an hour before this time.",
    }
}
/// In the time of the house, as everything here.
fn when(t: i64) -> String { kit::when::secs(t).house().exact() }

/// What is left out on the page of an agent, said in plain words. By the key of one of its settings.
fn not_here(of: &str) -> Option<&'static str> {
    if of.starts_with("driver_update.") { Some("This switch is for the controller, which looks for newer drivers by itself. To see which drivers are old and update them now, use Manage Drivers and Agents.") }
    else { None }
}

/// What the controller keeps for an agent, as it is.
fn stored(ui: &mut Ui, v: &Value) {
    controls::hint(ui, "What the controller keeps for this agent. Passwords and codes are left out.");
    ui.add_space(4.0);
    let mut parts: BTreeMap<String, String> = BTreeMap::new();
    for x in list(v, "stored") { parts.insert(s(x, "name").into(), if x["value"].is_null() { s(x, "text").into() } else { serde_json::to_string_pretty(&x["value"]).unwrap_or_default() }); }
    let raw = crate::work::plain(&v["raw_state"]);
    if raw.is_empty() && parts.is_empty() { controls::hint(ui, "Nothing is stored."); }
    if !raw.is_empty() { controls::code(ui, &raw); }
    for (k, x) in parts { controls::heading(ui, &k); controls::code(ui, &x); }
}

/// How the controller is registered with Control4, as Account Services tells it.
pub fn account(cx: &Cx) -> Option<std::sync::Arc<Value>> { cx.ops.read::<Value>("tools", "account_state", json!({})).value }
pub fn to_account(ui: &mut Ui, cx: &mut Cx) { if controls::button(ui, Icon::Account, "Open Account Services").clicked() { cx.publish(Msg::Run("tools.account_services".into())) } }

impl Small {
    pub fn reset(&mut self) { *self = Small::default() }
    pub fn page(ui: &mut Ui, add: impl FnOnce(&mut Ui)) { kit::scroll(ui, "agent page", |ui| controls::padded(ui, add)) }

    // ------------------------------------------------------------ Backup
    pub fn backup(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(v) = cx.ops.read::<Value>("agents", "backup", json!({})).show(ui, cx.ops, "Reading the backup settings...") else { return };
        let v = &*v;
        controls::toolbar(ui, |ui| {
            controls::button_with(ui, Icon::Backup, "Save and Back Up Now", controls::Tone::Normal, false, "Cloud backups need 4Sight. Use Backup in Tools for a backup on this computer");
            controls::button_with(ui, Icon::Restore, "Restore from Backup", controls::Tone::Quiet, false, "Cloud backups need 4Sight. Use Backup in Tools for a backup on this computer");
            ui.separator();
            if controls::button(ui, Icon::Backup, "Back up to this computer...").on_hover_text("Saves the project of this controller in a file here").clicked() { cx.publish(Msg::Run("shell.backup".into())) }
            if controls::button(ui, Icon::Folder, "Open a backup...").on_hover_text("Shows the backups on this computer. Nothing changes before you have chosen one and said yes").clicked() { cx.publish(Msg::Run("shell.load".into())) }
        });
        if let Some(t) = kit::when::apart() { controls::padded(ui, |ui| small(ui, &format!("{t}. All times here are those of the house."))) }
        Self::page(ui, |ui| {
            let days: Vec<&str> = list(v, "days").iter().filter_map(Value::as_str).collect();
            let time = kit::pickers::show_time((i(v, "hour") * 60 + i(v, "minute")) as u32);
            let mut p = vec![Prop::new("enabled", "Scheduled Backups", b(v, "enabled").to_string(), Kind::Bool), Prop::new("time", "Time", time, Kind::Text).says(when_it_runs(b(v, "enabled"), days.is_empty(), !v["next_time"].is_null()))];
            for o in list(v, "options") { p.push(Prop::new(s(o, "key"), s(o, "label"), b(o, "on").to_string(), Kind::Bool).group("Included in the backup")) }
            let state = |t: &str| Prop::read(t, "").group("Now");
            let set = |mut p: Prop, x: String| { p.value = x; p };
            p.push(set(state("Status"), if s(v, "now") == "Idle" { "Idle".into() } else { format!("{} {}%", s(v, "now"), s(v, "progress")) }));
            if let Some(t) = v["last_time"].as_i64() { p.push(set(state("Last run"), format!("{}{}", when(t), if b(v, "last_ok") { "" } else { ", failed" }))) }
            if !s(v, "last_message").is_empty() { p.push(set(state("It said"), s(v, "last_message").into())) }
            if let Some(t) = v["next_time"].as_i64() { p.push(set(state("Next run"), when(t))) }
            p.push(set(state("Cloud license"), match s(v, "license") { "license_unknown" => "Unknown: the controller has not asked Control4".into(), x => x.into() }));
            p.push(set(state("Cloud backups"), i(v, "backups").to_string()));
            if let Some(new) = days_line(ui, "Days", &days, "One day has to stay. Switch the backups off to stop them.") { work.go(cx, Plan::new("backup_set", json!({ "days": new }), "Backup settings saved").back(json!({ "days": days }))) }
            let Some(c) = self.grid.show(ui, "backup", &p) else { sections(ui, list(v, "backup_sections")); return };
            let (new, old) = match c.key.as_str() {
                "enabled" => (json!({ "enabled": c.value == "true" }), json!({ "enabled": v["enabled"] })),
                "time" => match kit::pickers::parse_time(&c.value) { Some(m) => (json!({ "hour": m / 60, "minute": m % 60 }), json!({ "hour": v["hour"], "minute": v["minute"] })), None => { crate::parts::wrong(cx.ctx, "Write the time as 2:30 AM."); return } },
                k => (json!({ "options": { k: c.value == "true" } }), json!({ "options": { k: c.value != "true" } })),
            };
            work.go(cx, Plan::new("backup_set", new, "Backup settings saved").back(old));
        });
    }

    // ------------------------------------------------------------ History
    pub fn history(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(v) = cx.ops.read::<Value>("agents", "history", json!({})).show(ui, cx.ops, "Reading the history settings...") else { return };
        tabs(ui, "history", &mut self.tab, &[(0, "History Data"), (1, "Configuration")]);
        if self.tab == 1 {
            Self::page(ui, |ui| {
                let n = |k: &str, t: &str, unit: &str, max: f64| Prop::new(k, t, v[k].as_i64().map(|n| n.to_string()).unwrap_or_default(), Kind::Number { min: Some(1.0), max: Some(max), whole: true }).unit(unit);
                let p = [n("storage_days", "History Storage Window", "days", 365.0), n("storage_max_records", "History Storage Size", "events", 1e7), n("max_result_set_size", "Max Result Set Size", "events", 1e5), n("max_concurrent_queries", "Max Concurrent Queries", "", 100.0), Prop::new("record_system_events", "Record System Events", b(&v, "record_system_events").to_string(), Kind::Bool)];
                if let Some(c) = self.grid.show(ui, "history", &p) {
                    let val = |t: &str| if c.key == "record_system_events" { json!(t == "true") } else { json!(t.parse::<i64>().unwrap_or(1)) };
                    let old = p.iter().find(|x| x.key == c.key).map(|x| x.value.clone()).unwrap_or_default();
                    let plan = Plan::new("history_set", json!({ "field": c.key, "value": val(&c.value) }), "History settings saved").back(json!({ "field": c.key, "value": val(&old) }));
                    // Keeping less throws recorded events away.
                    if c.key.starts_with("storage") && c.value.parse::<i64>().unwrap_or(0) < old.parse().unwrap_or(0) { work.sure("Keep less history?", "Events that do not fit any more are deleted and cannot come back.", "Keep less", plan) } else { work.go(cx, plan) }
                }
            });
            return;
        }
        let l = &mut self.look;
        for t in [Then::Events, Then::MoreEvents] {
            let Some(a) = work.take(t) else { continue };
            let new = list(&a, "events").to_vec();
            if t == Then::Events { l.found = Some(new) } else { l.found.get_or_insert_default().extend(new) }
            l.more = b(&a, "more"); l.next = i(&a, "next_offset");
        }
        let names = |none: &str, l: &[Value]| -> Vec<(String, String)> { std::iter::once((String::new(), none.to_string())).chain(l.iter().map(|c| (s(c, "name").to_string(), s(c, "name").to_string()))).collect() };
        let cats = names("All experiences", list(&v, "categories"));
        let subs = names("All device types", list(&v, "categories").iter().find(|c| s(c, "name") == l.category).map(|c| list(c, "sub")).unwrap_or(&[]));
        let busy = work.busy("history_query");
        controls::toolbar(ui, |ui| {
            controls::choice(ui, "Time span", &mut l.span, &[(3600, "Last hour"), (86_400, "Last 24 hours"), (604_800, "Last 7 days"), (2_592_000, "Last 30 days"), (0, "Between days")], 122.0);
            if l.span == 0 { date(ui, "From day", &mut l.from); controls::hint(ui, "to"); date(ui, "To day", &mut l.to); }
            controls::choice(ui, "Severity", &mut l.severity, &[(String::new(), "Any severity"), ("Critical".into(), "Critical"), ("Critical:Warning".into(), "Critical and warning"), ("Warning".into(), "Warning"), ("Info".into(), "Info")], 122.0);
            let o = |all: &[(String, String)]| all.iter().map(|(a, t)| (a.clone(), t.clone())).collect::<Vec<_>>();
            for (name, w, all, to) in [("Experience", 128.0, o(&cats), 0), ("Device Type", 128.0, o(&subs), 1)] {
                if all.len() < 2 { continue }
                let shown: Vec<(String, &str)> = all.iter().map(|(a, t)| (a.clone(), t.as_str())).collect();
                if to == 0 { if controls::choice(ui, name, &mut l.category, &shown, w) { l.sub.clear() } } else { controls::choice(ui, name, &mut l.sub, &shown, w); }
            }
            let now = chrono::Utc::now().timestamp();
            let range = if l.span > 0 { Some((now - l.span, now)) } else { day_start(&l.from).zip(day_start(&l.to).map(|t| t + 86_399)).filter(|(a, z)| z > a) };
            if controls::button_with(ui, Icon::Search, "Query History", controls::Tone::Primary, range.is_some() && !busy, if busy { "Searching now" } else { "Check the two days" }).clicked() && let Some((from, to)) = range {
                l.args = json!({ "from": from, "to": to, "severity": l.severity, "category": l.category, "subcategory": l.sub, "device_id": l.device.as_ref().map(|d| d.0), "limit": 200 });
                work.go(cx, Plan::new("history_query", l.args.clone(), "").then(Then::Events));
            }
            if busy { states::busy(ui) }
        });
        if let Some((_, n)) = l.device.clone() { controls::toolbar(ui, |ui| { controls::hint(ui, "Only this device:"); ui.label(&n); if controls::icon_button(ui, Icon::Close, "Every device again").clicked() { l.device = None } }); }
        let Some(found) = &l.found else { if busy { states::loading(ui, "Searching. With a long history this can take a minute.") } else { states::empty(ui, Icon::History, "Look back", "Choose a time and press Query History. A long history makes the controller work hard, so narrow it by experience when you can.") } return };
        controls::toolbar(ui, |ui| {
            controls::search(ui, &mut self.table.filter, "Find in these events", 220.0);
            controls::hint(ui, &count(found.len(), "event", "events"));
            if controls::button_with(ui, Icon::Down, "Get Next", controls::Tone::Quiet, l.more && !busy, if busy { "Searching now" } else { "There are no more in this time" }).clicked() { let mut a = l.args.clone(); a["offset"] = json!(l.next); work.go(cx, Plan::new("history_query", a, "").then(Then::MoreEvents)) }
        });
        const COLS: &[Column] = &[Column::new("time", "Time", 212.0), Column::new("severity", "Severity", 80.0), Column::new("name", "Device", 190.0).grow(), Column::new("category", "Experience", 110.0), Column::new("subcategory", "Device Type", 110.0), Column::new("event", "Event", 150.0), Column::new("about", "Description", 220.0)];
        let wide = ui.available_width() > 900.0;
        let cols: Vec<Column> = COLS.iter().filter(|c| wide || !["severity", "category", "subcategory"].contains(&c.key)).copied().collect();
        let out = self.table.view(&cols, found.len(), |r| r as i64).empty("Nothing was recorded in this time.")
            .icon(|r| match s(&found[r], "severity") { "Critical" => (Icon::Error, None), "Warning" => (Icon::Warning, None), _ => (Icon::Info, Some(colors().faint)) })
            .text(|r, c| match cols[c].key { "time" => when(i(&found[r], "time")).into(), "name" if found[r]["device"].is_string() => s(&found[r], "device").into(), k => s(&found[r], k).into() }).show(ui);
        let mut only = None;
        out.menu(|ui, r| if let Some(e) = found.get(r as usize) {
            let why = if e["device"].is_string() { "" } else { "It is not in the project any more" };
            if menu::item_with(ui, Icon::AreaSystem, "Show the device", "", None, why).clicked() { cx.publish(Msg::OpenItem { area: "system", id: i(e, "device_id") }) }
            if menu::item(ui, Icon::Search, "Search only this device", "").clicked() { only = Some((i(e, "device_id"), if e["device"].is_string() { s(e, "device") } else { s(e, "name") }.to_string())) }
        });
        if only.is_some() { l.device = only; let mut a = l.args.clone(); a["device_id"] = json!(l.device.as_ref().map(|d| d.0)); l.args = a.clone(); work.go(cx, Plan::new("history_query", a, "").then(Then::Events)) }
    }

    // ------------------------------------------------------------ Identity
    pub fn identity(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(v) = cx.ops.read::<Value>("agents", "users", json!({})).show(ui, cx.ops, "Reading the users...") else { return };
        let rows = list(&v, "users");
        let one = self.table.one().and_then(|r| rows.get(r as usize));
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::Add, "Add User").clicked() { self.user = Some(User { name: String::new(), password: String::new(), again: String::new(), change: false }) }
            controls::search(ui, &mut self.table.filter, "Find a user", 200.0);
            if controls::button_with(ui, Icon::Key, "Change Password...", controls::Tone::Quiet, one.is_some(), "Select a user first").clicked() && let Some(u) = one { self.user = Some(User { name: s(u, "username").into(), password: String::new(), again: String::new(), change: true }) }
            if controls::button_with(ui, Icon::Delete, "Delete User", controls::Tone::Quiet, one.is_some(), "Select a user first").clicked() && let Some(u) = one {
                let name = s(u, "username");
                let screens = cx.ops.read::<Value>("agents", "touch_screens", json!({})).value;
                let on: Vec<String> = screens.iter().flat_map(|v| list(v, "screens")).filter(|x| s(&x["now"], "user").eq_ignore_ascii_case(name)).map(|x| if s(x, "room").is_empty() { s(x, "name").to_string() } else { format!("{} in {}", s(x, "name"), s(x, "room")) }).collect();
                let on = if on.is_empty() { String::new() } else { format!(" {} set to this user and {} another one: {}.", if on.len() == 1 { "One touch screen is" } else { "These touch screens are" }, if on.len() == 1 { "needs" } else { "need" }, on.join(", ")) };
                work.sure(format!("Delete {name}?"), format!("{}{on}", if s(u, "email").ends_with("@user.control4.com") { "This user belongs to the controller. Screens, apps or services that sign in with it may stop working. This cannot be undone." } else { "Their sign-in, favorites and preferences are lost. This cannot be undone." }), "Delete", Plan::new("user_remove", json!({ "username": name }), format!("Deleted {name}")));
            }
        });
        // Read while the page is open, so that the question about a user can name their screens at once.
        cx.ops.read::<Value>("agents", "touch_screens", json!({}));
        if account(cx).is_some_and(|a| s(&a, "registered") == "no") { controls::padded(ui, |ui| {
            states::note(ui, Icon::Warning, "This controller is not registered to a customer account, so it keeps no users. Adding one ends in a message.");
            to_account(ui, cx);
        }) }
        const COLS: &[Column] = &[Column::new("name", "Name", 170.0).grow(), Column::new("username", "Username", 150.0), Column::new("email", "Email", 220.0), Column::new("active", "Active", 70.0), Column::new("superuser", "Administrator", 125.0), Column::new("pin_required", "Needs a PIN", 90.0)];
        self.table.view(COLS, rows.len(), |r| r as i64).single().empty("No users.").icon(|_| (Icon::Account, None))
            .text(|r, c| match COLS[c].key { k @ ("active" | "superuser" | "pin_required") => if b(&rows[r], k) { "Yes" } else { "No" }.into(), k => s(&rows[r], k).into() }).show(ui);
        let Some(mut u) = self.user.take() else { return };
        let why = if u.name.trim().is_empty() { "Give a name" } else if u.password.is_empty() { "Type a password" } else if u.again != u.password { "Type the same password twice" } else { "" };
        let (mut go, mut close) = (false, false);
        let open = crate::parts::window(cx.ctx, if u.change { "Change Password" } else { "Add User" }, 420.0, |ui| {
            controls::row(ui, "Username", |ui| if u.change { controls::value(ui, &u.name); } else { let r = controls::field(ui, &mut u.name, "", 220.0); controls::start_here(controls::named(r, "Username")); });
            controls::row(ui, "Password", |ui| { let r = controls::named(controls::password(ui, &mut u.password, "", 220.0), "Password"); if u.change { controls::start_here(r) } else { r } });
            controls::row(ui, "Password again", |ui| { let r = controls::password(ui, &mut u.again, "", 220.0); controls::named(r, "Password again") });
        }, |ui, enter| {
            go = controls::button_with(ui, Icon::Check, if u.change { "Change" } else { "Add" }, controls::Tone::Primary, why.is_empty(), why).clicked() || enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            crate::parts::why(ui, why);
        });
        if go { work.go(cx, Plan::new(if u.change { "user_password" } else { "user_add" }, json!({ "username": u.name.trim(), "password": u.password }), if u.change { "Password sent. Try it once: it cannot be read back".to_string() } else { format!("Added {}", u.name.trim()) })) }
        else if open && !close { self.user = Some(u) }
    }

    // ------------------------------------------------------------ on/off and number settings
    pub fn settings(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, id: i64, only: &[&str]) {
        const TEXT: &[(&str, &str, &str, &str)] = &[
            ("ui.display_logo", "Show the Control4 logo", "", "On the start screen of touch screens and on-screen menus."), ("ui.show_history", "Show History Experience", "", ""),
            ("driver_update.enabled", "Auto update drivers and agents", "", ""), ("diagnostics.trouble_reports", "Send trouble reports to Control4", "", ""),
        ];
        let Some(v) = cx.ops.read::<Value>("agents", "settings", json!({ "id": id })).show(ui, cx.ops, "Reading the settings...") else { return };
        let props: Vec<Prop> = list(&v, "settings").iter().filter(|x| only.is_empty() || only.contains(&s(x, "key"))).map(|x| {
            let t = TEXT.iter().find(|t| t.0 == s(x, "key")).copied().unwrap_or(("", "Setting", "", ""));
            let mut p = Prop::new(s(x, "key"), t.1, x["value"].to_string(), if b(x, "bool") { Kind::Bool } else { Kind::Number { min: Some(1.0), max: Some(86400.0), whole: true } }).unit(t.2);
            p.help = t.3.into(); p
        }).collect();
        if let Some(c) = self.grid.show(ui, "agent settings", &props) {
            let of = |t: &str| if matches!(t, "true" | "false") { json!(t == "true") } else { json!(t.parse::<i64>().ok()) };
            let old = props.iter().find(|p| p.key == c.key).map(|p| p.value.clone()).unwrap_or_default();
            work.go(cx, Plan::new("setting_set", json!({ "key": c.key, "value": of(&c.value) }), "Setting saved").back(json!({ "key": c.key, "value": of(&old) })));
        }
        // What Composer has on this page and this program does not, with the reason.
        if let Some(text) = list(&v, "settings").iter().find_map(|x| not_here(s(x, "key"))) {
            ui.add_space(10.0);
            states::note(ui, Icon::Info, text);
            ui.add_space(4.0);
            if controls::button(ui, Icon::Table, "Manage Drivers and Agents").clicked() { cx.publish(Msg::Show("drivers")); cx.publish(Msg::Run("drivers.manage".into())) }
        }
    }

    // ------------------------------------------------------------ Screen Saver
    pub fn screensaver(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(v) = cx.ops.read::<Value>("agents", "screensaver", json!({})).show(ui, cx.ops, "Reading the screen saver...") else { return };
        let now = i(&v, "device_id");
        let mut stores: Vec<(String, String)> = list(&v, "stores").iter().map(|x| (i(x, "id").to_string(), s(x, "name").to_string())).collect();
        if !stores.iter().any(|x| x.0 == now.to_string()) { stores.insert(0, (now.to_string(), if now == 0 { "Nothing chosen".into() } else { s(&v, "device").to_string() })) }
        let mut times: Vec<(String, String)> = [("15", "15 seconds"), ("20", "20 seconds"), ("30", "30 seconds"), ("45", "45 seconds"), ("60", "1 minute"), ("120", "2 minutes")].map(|(a, t)| (a.to_string(), t.to_string())).into();
        let secs = i(&v, "seconds").to_string();
        if !times.iter().any(|t| t.0 == secs) { times.insert(0, (secs.clone(), format!("{secs} seconds"))) }
        Self::page(ui, |ui| {
            controls::hint(ui, "Screens that are not used show these photos.");
            if list(&v, "stores").is_empty() {
                states::note(ui, Icon::Warning, c4_area_agents::extra::STORE_FIRST);
                if controls::button(ui, Icon::AreaSystem, "Open System Design").clicked() { cx.publish(Msg::Show("system")) }
                ui.add_space(6.0);
            }
            // One place and none chosen: that one is meant.
            if let ([only], 0) = (list(&v, "stores"), now) {
                ui.horizontal_wrapped(|ui| {
                    controls::hint(ui, &format!("No storage is chosen. The project has one: {}.", s(only, "name")));
                    if controls::button_with(ui, Icon::Check, &format!("Use {}", s(only, "name")), controls::Tone::Primary, !work.any(), "Something is being saved").clicked() {
                        let mut args = json!({ "device_id": only["id"] });
                        if s(&v, "folder").is_empty() { args["folder"] = json!("control4_pictures") }
                        work.go(cx, Plan::new("screensaver_set", args, "Screen saver saved").back(json!({ "device_id": 0 })).noted());
                    }
                });
                ui.add_space(4.0);
            }
            let p = [
                helped(Prop::new("device_id", "File Storage Location", now.to_string(), options(stores)), "A controller, or a disk or USB stick that the project knows"),
                helped(Prop::new("folder", "Folder", s(&v, "folder"), Kind::Text), "Composer uses control4_pictures. Every photo is in there once for each size of screen"),
                Prop::new("seconds", "Photo interval", secs, options(times)),
                helped(Prop::new("gray", "Gray border around small photos", b(&v, "gray").to_string(), Kind::Bool), "Off: black"),
            ];
            if let Some(c) = self.grid.show(ui, "screensaver", &p) {
                let of = |t: &str| match c.key.as_str() { "gray" => json!(t == "true"), "folder" => json!(t), _ => json!(t.parse::<i64>().unwrap_or(0)) };
                let old = p.iter().find(|x| x.key == c.key).map(|x| x.value.clone()).unwrap_or_default();
                let mut args = json!({ &c.key: of(&c.value) });
                // The folder Composer uses, when none was ever named.
                if c.key == "device_id" && s(&v, "folder").is_empty() { args["folder"] = json!("control4_pictures") }
                work.go(cx, Plan::new("screensaver_set", args, "Screen saver saved").back(json!({ &c.key: of(&old) })).noted());
            }
            // With no storage device at all, the note above already says to add one: no photo list yet.
            if !list(&v, "stores").is_empty() { self.photos.show(ui, cx, work); }
        });
    }

    // ------------------------------------------------------------ Access
    pub fn access(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(v) = cx.ops.read::<Value>("agents", "access", json!({})).show(ui, cx.ops, "Reading the locks...") else { return };
        Self::page(ui, |ui| {
            states::note(ui, Icon::Info, "After a change, look at a touch screen too.");
            const FREE: &[(&str, &str)] = &[("Unlocked", "Open to everyone"), ("Locked", "Needs the code"), ("Hidden", "Not shown")];
            let (code, screen, what) = ("Code", "The whole screen", "What is locked");
            let mut p = vec![
                Prop::new("active", "Access Code On", b(&v, "active").to_string(), Kind::Bool).group(code),
                helped(Prop::new("code", "Access Code", "", Kind::Password(b(&v, "has_code"))).group(code), "Four digits. People type them to open what is locked"),
                Prop::new("hide_digits", "Hide Digits", b(&v, "hide_digits").to_string(), Kind::Bool).group(code),
            ];
            if !v["lock_screen"].is_null() { p.push(Prop::new("lock_screen", "Lock Screen", s(&v, "lock_screen"), choice(&[("Unlocked", "Never"), ("Locked", "By itself, after a time"), ("Hidden", "By hand")])).group(screen)) }
            if !v["lock_minutes"].is_null() { p.push(Prop::new("lock_minutes", "Screen Lock Timeout", i(&v, "lock_minutes").to_string(), whole(1, 60)).unit("min").group(screen)) }
            for l in list(&v, "locks") { p.push(Prop::new(s(l, "key"), s(l, "label"), s(l, "value"), choice(if b(l, "can_hide") { FREE } else { &FREE[..2] })).group(what)) }
            self.refused.mark(&mut p);
            let Some(c) = self.grid.show(ui, "access", &p) else { return };
            self.refused.clear();
            if c.key == "code" {
                if c.value.len() == 4 && c.value.bytes().all(|x| x.is_ascii_digit()) { work.go(cx, Plan::new("access_code_set", json!({ "code": c.value }), "Code saved")) } else { self.refused.set(&c, "The code has four digits.") }
            } else { work.go(cx, Plan::new("access_set", json!({ "key": c.key, "value": value_of(&p, &c) }), "Access saved")) }
        });
    }

    // ------------------------------------------------------------ UI Configuration
    /// What people see at first: the icons of every room.
    pub fn favorites(&mut self, ui: &mut Ui, work: &mut Work) {
        use c4_area_agents::extra::FAVORITES as ALL;
        ui.add_space(12.0);
        controls::heading(ui, "Experience Favorites");
        controls::hint(ui, "Puts an icon for these on the first page of every room that has them. The controller does not say what is there already.");
        ui.add_space(4.0);
        ui.scope(|ui| { ui.set_max_width(ui.available_width().min(720.0)); ui.horizontal_wrapped(|ui| for (k, t) in ALL { if controls::chip(ui, t, self.favorites.contains(k)).clicked() && !self.favorites.remove(k) { self.favorites.insert(k); } }) });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let names: Vec<&str> = ALL.iter().filter(|x| self.favorites.contains(x.0)).map(|x| x.1).collect();
            if controls::button_with(ui, Icon::Add, "Add Experience Favorites", controls::Tone::Normal, !names.is_empty(), "Choose something first").clicked() {
                work.really("Add these favorites to every room?", format!("{}. It cannot be undone here; people can take an icon away on their screen.", names.join(", ")), "Add", Plan::new("favorites", json!({ "add": self.favorites }), "Favorites sent to every room").noted());
            }
            if controls::button(ui, Icon::Delete, "Clear All User Favorites").clicked() { work.sure("Clear the favorites of every room?", "Every icon that people chose themselves is lost, and all screens show the standard ones again. This cannot be undone.", "Clear", Plan::new("favorites", json!({ "clear": true }), "Favorites cleared").noted()) }
        });
    }

    /// The same, as a tab of an agent with a page of its own.
    pub fn raw(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64) { if let Some(v) = cx.ops.read::<Value>("agents", "agent", json!({ "id": id })).show(ui, cx.ops, "Reading the agent...") { Self::page(ui, |ui| stored(ui, &v)) } }

    // ------------------------------------------------------------ everything else
    /// Settings, properties, actions, the manual and the stored text of any agent. `own`: its settings can be changed here.
    pub fn any(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, id: i64, own: bool) {
        let Some(v) = cx.ops.read::<Value>("agents", "agent", json!({ "id": id })).show(ui, cx.ops, "Reading the agent...") else { return };
        let (props, actions) = (list(&v, "properties"), list(&v, "actions"));
        // Only a downloaded agent (a .c4z file) has Lua and a manual.
        let lua = s(&v, "driver").to_lowercase().ends_with(".c4z");
        let mut t = vec![(0, "Settings")];
        if !props.is_empty() { t.push((1, "Properties")) }
        if !actions.is_empty() { t.push((2, "Actions")) }
        if lua { t.extend([(5, "Lua"), (4, "Documentation")]) }
        t.push((3, "Raw Data"));
        if !t.iter().any(|x| x.0 == self.tab) { self.tab = 0 }
        tabs(ui, "agent", &mut self.tab, &t);
        if let Some(a) = work.take(Then::Said) {
            let (name, out) = (s(&a, "name").to_string(), s(&a, "output").to_string());
            self.said = Some((name, out));
        }
        if let Some(a) = work.take(Then::Lua) { self.printed = Some(s(&a, "output").into()) }
        if self.tab == 5 {
            // The controller answers this for the driver; its maker decides.
            if v["lua_allowed"] == false { return Self::page(ui, |ui| states::note(ui, Icon::Lock, "The maker of this agent locked its Lua. No code can be run in it, not from Composer either.")) }
            return self.lua(ui, cx, work, id)
        }
        if self.tab == 4 { return self.manual(ui, cx, s(&v, "driver")) }
        if self.tab == 0 && s(&v, "driver").contains("communication_agent_v2") { return self.doorbells.show(ui, cx, work) }
        if self.tab == 0 && s(&v, "driver").contains("agent_daylight") { return self.daylight.show(ui, cx, work) }
        if self.tab == 0 && s(&v, "driver").contains("agent_color") { return self.presets(ui, cx, work, id, actions) }
        Self::page(ui, |ui| match self.tab {
            0 => {
                if own {
                    self.settings(ui, cx, work, id, &[]);
                    ui.add_space(8.0);
                } else if list(&v, "sections").is_empty() { states::note(ui, Icon::Info, "This agent has no settings of its own. It works by itself."); } else { sections(ui, list(&v, "sections")) }
                let mut p = vec![];
                for (k, l) in [("driver", "Driver file"), ("version", "Version"), ("id", "ID")] { let x = crate::work::plain(&v[k]); if !x.is_empty() { p.push(Prop::read(l, x).group("About")) } }
                self.grid.show(ui, "about", &p);
            }
            1 => {
                let rows = property_rows(props);
                if let Some(c) = self.grid.show(ui, "properties", &rows) {
                    let old = rows.iter().find(|p| p.key == c.key);
                    let kind = props.iter().find(|p| s(p, "name") == c.key).map_or("", |p| s(p, "type"));
                    let args = |x: &str| json!({ "id": id, "name": c.key, "value": sent_as(kind, x) });
                    let plan = Plan::new("property_set", args(&c.value), format!("{} saved", c.key));
                    work.go(cx, match old { Some(o) if !matches!(o.kind, Kind::Password(_)) => plan.back(args(&o.value)), _ => plan });
                }
            }
            2 => {
                controls::hint(ui, "These buttons are made by the agent. One with three dots asks for its values first. What the agent prints is shown below.");
                ui.add_space(4.0);
                let busy = work.busy("agent_action");
                ui.horizontal_wrapped(|ui| for a in actions {
                    let asks = !list(a, "params").is_empty();
                    let r = controls::button_with(ui, Icon::Play, &if asks { format!("{}...", s(a, "name")) } else { s(a, "name").to_string() }, controls::Tone::Normal, !busy, "Waiting for the agent");
                    if r.clicked() { if asks { self.act = Some(Act::new(a)) } else { work.go(cx, action(id, a, json!({}), format!("{} sent", s(a, "name")))) } }
                });
                if busy { ui.add_space(6.0); ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Sent. Waiting a moment for what the agent prints."); }); }
                if let Some((name, out)) = &self.said {
                    ui.add_space(10.0);
                    controls::card(ui, &format!("{name}: what the agent answered"), |ui| if out.is_empty() { controls::hint(ui, "Nothing. Many actions print only when Log Mode on the Properties tab is Print or Print and Log."); } else { printed(ui, out) });
                }
            }
            _ => {
                stored(ui, &v);
            }
        });
        self.act_window(cx, work, id);
    }
    /// The Color agent: its presets as the agent's own list tells them, and its actions on plain buttons. The number
    /// and the category of the selected preset are filled in, so nobody has to know them.
    fn presets(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, id: i64, actions: &[Value]) {
        let Some(v) = cx.ops.read::<Value>("agents", "color_presets", json!({})).show(ui, cx.ops, "Asking the agent for its presets...") else { return };
        let rows = list(&v, "presets");
        let one = self.table.one().and_then(|n| rows.iter().find(|r| i(r, "id") == n));
        let mut start = None;
        controls::toolbar(ui, |ui| {
            let why = if one.is_some() { "" } else { "Select a preset first" };
            for (cmd, text, icon, needs) in [("ADD_PRESET_CCT", "Add a white", Icon::Add, false), ("ADD_PRESET_RGB", "Add a color", Icon::Add, false), ("EDIT_PRESET_NAME", "Rename", Icon::Rename, true), ("EDIT_PRESET_CCT", "Make it a white", Icon::Light, true), ("EDIT_PRESET_RGB", "Make it a color", Icon::Color, true), ("DELETE_PRESET", "Delete", Icon::Delete, true)] {
                let Some(a) = actions.iter().find(|a| s(a, "command") == cmd) else { continue };
                if controls::button_with(ui, icon, text, if needs { controls::Tone::Quiet } else { controls::Tone::Normal }, !needs || one.is_some(), why).clicked() { start = Some((a, cmd, text, one.filter(|_| needs))) }
            }
            if work.any() { states::busy(ui) }
        });
        // The order is the one people see in the app, and in the choice of a lighting scene.
        let mut step = 0i64;
        controls::toolbar(ui, |ui| {
            let why = if one.is_some() { "" } else { "Select a preset first" };
            if controls::button_with(ui, Icon::Up, "Up", controls::Tone::Quiet, one.is_some(), why).on_hover_text(kit::keys::named("Alt+Up")).clicked() { step = -1 }
            if controls::button_with(ui, Icon::Down, "Down", controls::Tone::Quiet, one.is_some(), why).on_hover_text(kit::keys::named("Alt+Down")).clicked() { step = 1 }
            ui.separator();
            if controls::button(ui, Icon::File, "Import Presets").clicked() { self.file = Some(kit::Files::open("Import Presets", "Import", false).kind("Color presets", &["xml"])) }
            if controls::button_with(ui, Icon::Export, "Export Presets", controls::Tone::Normal, !rows.is_empty(), "There are none").clicked() { self.file = Some(kit::Files::save("Export Presets", "presets_data.xml", true).kind("Color presets", &["xml"])) }
        });
        if ui.input(|k| k.modifiers.alt && k.key_pressed(egui::Key::ArrowUp)) { step = -1 }
        if ui.input(|k| k.modifiers.alt && k.key_pressed(egui::Key::ArrowDown)) { step = 1 }
        if let Some(n) = one.and_then(|o| rows.iter().position(|r| r["id"] == o["id"])) && step != 0 && (0..rows.len() as i64).contains(&(n as i64 + step)) && !work.busy("color_order") {
            let old: Vec<i64> = rows.iter().map(|r| i(r, "id")).collect();
            let mut new = old.clone();
            new.swap(n, (n as i64 + step) as usize);
            work.go(cx, Plan::new("color_order", json!({ "ids": new }), "Order saved").back(json!({ "ids": old })));
        }
        if let Some((write, paths)) = kit::Files::show(&mut self.file, cx.ctx) {
            let path = paths[0].to_string_lossy().into_owned();
            if write { work.go(cx, Plan::new("color_export", json!({ "path": path }), format!("The presets are in {path}")).noted()) }
            else { work.sure("Import these presets?", "They take the place of the presets that are here now; those are lost. They come in as presets of the dealer. Export the present ones first to keep them. This cannot be undone.", "Import", Plan::new("color_import", json!({ "path": path }), "Presets imported")) }
        }
        if let Some((a, cmd, text, of)) = start {
            let mut w = Act::new(a);
            w.title = text.into();
            w.yes = "Add";
            w.ok = "Preset added".into();
            if let Some(r) = of {
                let name = if b(r, "cut") { format!("{}...", s(r, "name")) } else { s(r, "name").to_string() };
                w.typed.insert("ID".into(), i(r, "id").to_string());
                // The agent goes by the number and takes any category here (tried on 4.3.0, also for its own presets, which have none of the two).
                let all: Vec<&str> = list(a, "params").iter().find(|p| s(p, "name") == "CATEGORY").iter().flat_map(|p| list(p, "options")).filter_map(Value::as_str).collect();
                if let Some(c) = all.iter().find(|o| o.ends_with(s(r, "category"))).or(all.last()) { w.typed.insert("CATEGORY".into(), c.to_string()); }
                w.known = vec!["ID", "CATEGORY"];
                w.yes = "Save";
                w.ok = format!("{name} saved");
                let back = |cmd: &str, k: &str, v: String| { let mut p = json!({ "ID": w.typed["ID"], "CATEGORY": w.typed.get("CATEGORY") }); p[k] = v.into(); json!({ "id": id, "command": cmd, "params": p }) };
                match cmd {
                    // A name the agent's list has cut is not known in full: it is typed again, and cannot be put back.
                    "EDIT_PRESET_NAME" => { w.title = format!("Rename {name}"); if !b(r, "cut") { w.back = Some(back(cmd, "NEW_NAME", name.clone())); w.typed.insert("NEW_NAME".into(), name); } }
                    "DELETE_PRESET" => return work.gone(format!("Delete {name}?"), "The preset is lost, and what uses it does not find it any more. This cannot be undone.", "Delete", Of::Named(id, Some(i(r, "id")), s(r, "name").into()), action(id, a, w.given(), format!("Deleted {name}"))),
                    _ => {
                        w.title = format!("Make {name} {}", if cmd == "EDIT_PRESET_CCT" { "a white" } else { "a color" });
                        w.back = match r["kelvin"].as_i64() { Some(k) => Some(back("EDIT_PRESET_CCT", "COLOR_CORRELATED_TEMPERATURE", k.to_string())), None => Some(s(r, "rgb")).filter(|c| !c.is_empty()).map(|c| back("EDIT_PRESET_RGB", "RGB", c.into())) };
                        if let Some(k) = r["kelvin"].as_i64().filter(|_| cmd == "EDIT_PRESET_CCT") { w.typed.insert("COLOR_CORRELATED_TEMPERATURE".into(), k.to_string()); }
                        if cmd == "EDIT_PRESET_RGB" && !s(r, "rgb").is_empty() { w.typed.insert("RGB".into(), s(r, "rgb").into()); }
                    }
                }
            }
            // A white to start with that lights have, not the lowest number the agent takes.
            if cmd == "ADD_PRESET_CCT" { w.typed.insert("COLOR_CORRELATED_TEMPERATURE".into(), "2700".into()); }
            self.act = Some(w);
        }
        controls::toolbar(ui, |ui| { controls::hint(ui, if rows.iter().any(|r| b(r, "cut")) { "Named colors and whites for lights and lighting scenes. A name that ends in ... may be longer: the agent tells only its first 11 letters." } else { "Named colors and whites for lights and lighting scenes, in the order people see them." }); });
        const COLS: &[Column] = &[Column::new("name", "Preset", 200.0).grow(), Column::new("what", "White or color", 190.0), Column::new("category", "Made by", 120.0), Column::new("id", "ID", 56.0).right()];
        let wide = crate::color::wide(s(&cx.ops.status()["director"], "version"));
        let ink = |r: &Value| rgb(s(r, "rgb")).or_else(|| kit::theme::parse_hex(&crate::color::hex(r["x"].as_f64()?, r["y"].as_f64()?, wide)));
        self.table.view(COLS, rows.len(), |r| i(&rows[r], "id")).single().empty("The agent has no presets yet.").icon(|_| (Icon::Color, None))
            .text(|r, c| { let x = &rows[r]; match COLS[c].key { "name" => if b(x, "cut") { format!("{}...", s(x, "name")).into() } else { s(x, "name").into() }, "what" => match x["kelvin"].as_i64() { Some(k) => format!("White, {k} K").into(), None => format!("Color {}", s(x, "rgb")).into() }, "category" => s(x, "category").into(), _ => i(x, "id").to_string().into() } })
            .cell(|ui, r, c| {
                if COLS[c].key != "what" { return false }
                let (at, _) = ui.allocate_exact_size(egui::vec2(26.0, 14.0), egui::Sense::hover());
                if let Some(k) = ink(&rows[r]) { ui.painter().rect(at, 4.0, k, egui::Stroke::new(1.0, colors().line), egui::StrokeKind::Inside); }
                controls::hint(ui, &match rows[r]["kelvin"].as_i64() { Some(k) => format!("White, {k} K"), None => format!("Color {}", s(&rows[r], "rgb")) });
                true
            }).show(ui);
        self.act_window(cx, work, id);
    }
    /// Asks for the values of an action, each in the kind of field its driver names, then sends it.
    fn act_window(&mut self, cx: &mut Cx, work: &mut Work, id: i64) {
        let Some(mut a) = self.act.take() else { return };
        let why = a.why();
        let (mut go, mut close) = (false, false);
        let (title, yes) = (a.title.clone(), a.yes);
        let open = crate::parts::window(cx.ctx, &title, 480.0, |ui| {
            let mut first = true;
            for p in list(&a.action, "params") {
                let (key, kind) = (s(p, "name"), s(p, "type"));
                if a.known.contains(&key) { continue }
                // The driver's own name for it is too long for the line, and says less.
                let label = match key { "COLOR_CORRELATED_TEMPERATURE" => "Color temperature", "RGB" => "Color", _ => s(p, "label") };
                let Some(now) = a.typed.get_mut(key) else { continue };
                controls::row(ui, label, |ui| match kind {
                    "LIST" => { let o: Vec<(String, &str)> = std::iter::once((String::new(), "Choose one")).filter(|_| now.is_empty()).chain(list(p, "options").iter().filter_map(Value::as_str).map(|x| (x.to_string(), x))).collect(); controls::choice(ui, label, now, &o, 240.0); }
                    "COLOR_SELECTOR" => {
                        let mut c = rgb(now).or_else(|| rgb("255,0,0")).unwrap_or_default();
                        if kit::pickers::color(ui, label, &mut c) || rgb(now).is_none() { *now = format!("{},{},{}", c.r(), c.g(), c.b()) }
                        controls::hint(ui, now);
                    }
                    _ => {
                        let ranged = kind.starts_with("RANGED");
                        let r = controls::field(ui, now, "", if ranged { 110.0 } else { 240.0 });
                        let r = controls::named(r, label);
                        if std::mem::take(&mut first) { controls::start_here(r); }
                        if ranged && let (Some(a), Some(b)) = (p["min"].as_f64(), p["max"].as_f64()) { controls::hint(ui, &format!("{a} to {b}{}", if key.ends_with("TEMPERATURE") { " K" } else { "" })); }
                    }
                });
            }
        }, |ui, enter| {
            go = controls::button_with(ui, Icon::None, yes, controls::Tone::Primary, why.is_empty(), &why).clicked() || enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            crate::parts::why(ui, &why);
        });
        if go { let p = action(id, &a.action, a.given(), a.ok.clone()); work.go(cx, match a.back.take() { Some(b) => p.back(b), None => p }) } else if open && !close { self.act = Some(a) }
    }
    /// Lua that runs inside the agent, as on the Lua tab of a device in System Design.
    fn lua(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, id: i64) {
        let busy = work.busy("run_lua");
        let [top, bottom] = kit::split::rows(ui, "agents.lua", [kit::Size::Rest(120.0), kit::Size::Fixed(240.0, 80.0)]);
        kit::pane(ui, top, |ui| {
            controls::toolbar(ui, |ui| {
                let ready = !busy && !self.code.trim().is_empty();
                let go = controls::button_with(ui, Icon::Play, "Execute", controls::Tone::Primary, ready, if busy { "It is running" } else { "Type some Lua first" }).on_hover_text(kit::keys::named("Ctrl+Enter")).clicked() || ready && ui.input(|k| k.modifiers.command && k.key_pressed(egui::Key::Enter));
                if go { self.printed = None; work.go(cx, Plan::new("run_lua", json!({ "id": id, "code": self.code }), "").of("system").then(Then::Lua)) }
                if controls::button_with(ui, Icon::Delete, "Clear", controls::Tone::Quiet, !self.code.is_empty(), "There is nothing to clear").clicked() { self.code.clear() }
                controls::hint(ui, "Runs inside this agent, on the controller.");
            });
            controls::named(kit::code::editor(ui, "agent lua", &mut self.code, kit::code::Lang::Lua, true), "Lua code");
        });
        kit::pane(ui, bottom, |ui| {
            controls::pane_title(ui, "Lua Output", |ui| if busy { states::busy(ui) });
            kit::scroll(ui, "agent lua output", |ui| controls::padded(ui, |ui| match &self.printed {
                Some(t) if !t.trim().is_empty() => printed(ui, t),
                Some(_) => { controls::hint(ui, "It ran and printed nothing. An agent prints only while Log Mode on the Properties tab is Print or Print and Log."); }
                None => { controls::hint(ui, "What the code prints in the first moment shows here."); }
            }));
        });
    }
    /// The agent's own manual, out of its driver file.
    fn manual(&mut self, ui: &mut Ui, cx: &mut Cx, file: &str) {
        let Some(d) = cx.ops.read::<Value>("system", "driver_doc", json!({ "file": file })).show(ui, cx.ops, "Reading the documentation...") else { return };
        if !b(&d, "available") { return Self::page(ui, |ui| states::note(ui, Icon::Info, match s(&d, "reason") { "" => "This agent brings no documentation.", r => r })) }
        if self.doc.as_ref().is_none_or(|p| p.0 != file) {
            let text = s(&d, "content");
            self.doc = Some((file.to_string(), match s(&d, "kind") { "html" => kit::Doc::html(text), "markdown" => kit::Doc::markdown(text), _ => kit::Doc::plain(text) }));
        }
        Self::page(ui, |ui| match self.doc.as_mut().map(|p| &mut p.1).filter(|p| !p.is_empty()) { Some(p) => p.show(ui), None => { controls::hint(ui, "The documentation of this agent is empty."); } });
    }
}
/// The change that presses one action button; its answer carries what the agent printed.
fn action(id: i64, a: &Value, params: Value, ok: String) -> Plan {
    let mut args = json!({ "id": id, "command": s(a, "command") });
    // An action that asks for nothing is sent as it always was.
    if params.as_object().is_some_and(|p| !p.is_empty()) { args["params"] = params }
    Plan::new("agent_action", args, ok).then(Then::Said)
}
/// What an agent printed, in its own line breaks: a table stays a table, and a long line is scrolled sideways.
fn printed(ui: &mut Ui, out: &str) { egui::ScrollArea::horizontal().id_salt("printed").show(ui, |ui| { ui.add(egui::Label::new(egui::RichText::new(out).font(kit::theme::mono())).selectable(true).extend()); }); }
/// `255,0,0` as a color.
fn rgb(t: &str) -> Option<egui::Color32> { let p: Vec<u8> = t.split(',').filter_map(|x| x.trim().parse().ok()).collect(); if p.len() != 3 || t.split(',').count() != 3 { return None } kit::theme::parse_hex(&format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2])) }
/// A value of the grid as the agent keeps it: a color is "255,160,0" there.
fn sent_as(kind: &str, v: &str) -> String { if kind.eq_ignore_ascii_case("color_selector") { kit::theme::parse_hex(v).map(|c| format!("{},{},{}", c.r(), c.g(), c.b())).unwrap_or_else(|| v.into()) } else { v.into() } }
/// The property grid of a downloaded agent. A heading of the driver (`LABEL_...`) becomes the heading over the
/// properties that follow it, not a field of its own.
fn property_rows(props: &[Value]) -> Vec<Prop> {
    let mut group = String::new();
    props.iter().filter_map(|p| {
        let (mut value, kind) = (crate::work::plain(&p["value"]), s(p, "type").to_ascii_lowercase());
        if kind == "label" { group = value; return None }
        let kind = if b(p, "readonly") { Kind::Read } else { match kind.as_str() {
            "password" => Kind::Password(!value.is_empty()),
            "ranged_integer" => Kind::Number { min: p["min"].as_f64(), max: p["max"].as_f64(), whole: true }, "ranged_float" => Kind::Number { min: p["min"].as_f64(), max: p["max"].as_f64(), whole: false },
            // The number of a device, picked by its name. One that is gone stays in the list with its number.
            "device_selector" => {
                let mut o: Vec<(String, String)> = list(p, "choices").iter().map(|c| (i(c, "id").to_string(), if s(c, "room").is_empty() { s(c, "name").to_string() } else { format!("{}, {}", s(c, "name"), s(c, "room")) })).collect();
                if !o.iter().any(|x| x.0 == value) { o.insert(0, (value.clone(), if matches!(value.as_str(), "" | "0") { "None".into() } else { format!("Device {value}, not in the project any more") })) }
                Kind::Choice(o)
            }
            "color_selector" => { value = rgb(&value).map(|c| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())).unwrap_or(value); Kind::Color }
            _ if !list(p, "options").is_empty() => Kind::List(list(p, "options").iter().map(crate::work::plain).collect()), _ => Kind::Text } };
        Some(Prop::new(s(p, "name"), s(p, "name"), value, kind).group(group.clone()))
    }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_device_and_a_color_have_their_pickers() {
        use kit::props::Kind;
        let p = super::property_rows(&[
            area::json!({ "name": "Light", "type": "DEVICE_SELECTOR", "value": "31", "choices": [{ "id": 31, "name": "Cans", "room": "Den" }] }),
            area::json!({ "name": "Gone", "type": "DEVICE_SELECTOR", "value": "99", "choices": [{ "id": 31, "name": "Cans", "room": "Den" }] }),
            area::json!({ "name": "Tint", "type": "COLOR_SELECTOR", "value": "255,160,0" })]);
        let Kind::Choice(o) = &p[0].kind else { panic!("a device is chosen by its name") };
        assert_eq!(o, &[("31".to_string(), "Cans, Den".to_string())]);
        let Kind::Choice(o) = &p[1].kind else { panic!() };
        assert_eq!(o[0].1, "Device 99, not in the project any more");
        assert!(matches!(p[2].kind, Kind::Color) && p[2].value == "#ffa000");
        assert_eq!(super::sent_as("COLOR_SELECTOR", "#ffa000"), "255,160,0");
    }
    #[test]
    fn next_run_is_only_named_when_it_is_on_the_page() {
        assert!(super::when_it_runs(true, true, false).starts_with("Choose a day"));
        assert!(super::when_it_runs(true, false, true).ends_with("Next run says when."));
        assert!([(true, true, false), (true, false, false), (false, false, false), (false, true, false)].iter().all(|(a, b, c)| !super::when_it_runs(*a, *b, *c).contains("Next run")));
    }
}
