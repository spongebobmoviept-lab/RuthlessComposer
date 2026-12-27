//! What moves: live events, variables, driver Lua. The recorder of the area keeps all three, so
//! these pages are full when they are opened.
use crate::oops::{self, Tell};
use crate::{Made, Page, Saves, clock, text, title};
use area::{Call, Cx, Jobs, Msg, Value, json};
use egui::Ui;
use kit::{Column, Icon, Size, Table, code, controls, menu, pane, split, states, theme};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Watch {
    /// Something happened since the last reading: events, variables, Lua.
    fresh: [bool; 3],
    read_at: Option<Instant>,
    paused: bool,
    alive: bool,
    kind: String,
    events: Table,
    detail: String,
    detail_of: Option<i64>,
    vars: Table,
    var_rows: Made<Value, Vec<Var>>,
    names: Made<Value, HashMap<(i64, i64), String>>,
    only: Only,
    pinned: Option<HashSet<(i64, i64)>>,
    log: Table,
    set: Option<Setting>,
    jobs: Jobs<Todo>,
    drivers: Table,
    code: String,
    stay: bool,
    since: u64,
    /// Messages of the device that is selected in the program only.
    just: bool,
}
/// The window that gives a variable another value. It stays open, with what was typed, until the controller took it.
struct Setting { key: (i64, i64), name: String, kind: String, typed: String, wrong: String, fresh: bool }
enum Todo { Set { name: String, id: i64, was: String, to: String }, Lua, Clear }
#[derive(Clone, Copy, PartialEq, Default)]
enum Only { #[default] All, /** Made by a person: they can be changed and removed. */ Mine, /** They come with a device or with the controller. */ System, Changed, Pinned }
#[derive(Default)]
struct Var { device_id: i64, id: i64, name: String, device: String, room: String, kind: String, value: String, readonly: bool, about: String }
/// Variables made by hand belong to this item of Director.
const CUSTOM: i64 = 100001;
const CLEARS: &str = "Empties this list only. The controller is not touched.";

impl Watch {
    pub fn on_event(&mut self, name: &str) { self.fresh = [true, self.fresh[1] || name.starts_with("OnVariable"), self.fresh[2] || name == "OnDataToUI"] }
    /// Something may have changed while nobody was looking.
    pub fn missed(&mut self) { self.fresh = [true; 3] }
    /// Read again what changed, at most twice a second and not while paused.
    fn catch_up(&mut self, ui: &Ui, cx: &Cx, n: usize, op: &str) {
        if self.paused || !self.fresh[n] { return }
        if self.read_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) { return ui.ctx().request_repaint_after(Duration::from_millis(500)) }
        (self.fresh[n], self.read_at) = (false, Some(Instant::now()));
        cx.ops.refresh(op);
    }
    fn finish(&mut self, cx: &mut Cx) {
        for (t, r) in self.jobs.done() {
            match (t, r) {
                (Todo::Set { .. }, Err(e)) if self.set.is_some() => if let Some(s) = &mut self.set { s.wrong = oops::plain(&e).0 },
                (_, Err(e)) => oops::error(cx, &e),
                (Todo::Set { name, id, was, to }, Ok(_)) => {
                    self.set = None;
                    cx.ok(format!("{name} set to {}", if to.is_empty() { "nothing" } else { &to }));
                    let call = |value: String| Call::new("agents", "variable_set", json!({ "variable_id": id, "value": value }));
                    cx.did(format!("set {name}"), call(was), call(to));
                }
                (Todo::Lua, Ok(v)) => { cx.ops.refresh("tools/lua_output"); if v["printed"] == false { kit::toast::info(cx.ctx, text(&v["note"])) } }
                (Todo::Clear, Ok(_)) => { cx.ops.refresh("tools/events_recent"); cx.ops.refresh("tools/lua_output"); cx.ops.refresh("tools/variable_log") }
            }
        }
    }

    pub fn events(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        self.finish(cx);
        self.catch_up(ui, cx, 0, "tools/events_recent");
        let answer = cx.read("tools", "events_recent", json!({ "limit": 4000, "skip_alive": !self.alive }));
        // The names of the variables; the list is there without them.
        let whole = cx.read("tools", "variables", json!({})).value;
        let empty = HashMap::new();
        let names = match &whole { Some(v) => self.names.get(v, |v| v["variables"].as_array().into_iter().flatten().map(|x| ((x["device_id"].as_i64().unwrap_or(0), x["variable_id"].as_i64().unwrap_or(0)), text(&x["name"]))).collect()), None => &empty };
        // It starts with the whole house. One press limits it to the device that is selected in the program.
        let there = cx.shared.items.first().copied();
        let items = there.and_then(|_| cx.read("tools", "items", json!({})).value);
        let near = there.zip(items.as_ref()).and_then(|(id, v)| family(v, id));
        let family = near.as_ref().filter(|_| self.just);
        let what = |e: &Value| {
            let p = &e["data"]["params"];
            let name = e["device_id"].as_i64().zip(p["idvariable"].as_str().and_then(|v| v.parse().ok())).and_then(|k| names.get(&k));
            match name { Some(n) => format!("{n} is now {}", text(&p["value"])), None => short(p) }
        };
        let none = vec![];
        let v = answer.value.clone();
        let list = v.as_ref().and_then(|v| v["events"].as_array()).unwrap_or(&none);
        title(ui, Page::Events, |ui| {
            if controls::icon_toggle(ui, if self.paused { Icon::Play } else { Icon::Pause }, "Pause Scrolling", self.paused).clicked() { self.paused = !self.paused; self.fresh = [true; 3] }
            if controls::icon_button(ui, Icon::Delete, "Clear").on_hover_text(CLEARS).clicked() { self.jobs.start(Todo::Clear, cx.run("tools", "events_clear", json!({ "what": "messages" }))) }
            if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { saves.start(cx, "Device Logs.txt", list.iter().map(|e| format!("{}  {}  {}  {}\n", clock(e["ts"].as_u64().unwrap_or(0)), text(&e["name"]), device(e), what(e))).collect::<String>()) }
        });
        controls::toolbar(ui, |ui| {
            let mut kinds: Vec<(String, String)> = v.as_ref().and_then(|v| v["counts"].as_object()).into_iter().flatten().map(|(k, n)| (k.clone(), format!("{} ({n})", plain(k)))).collect();
            kinds.insert(0, (String::new(), "All types".into()));
            let kinds: Vec<(String, &str)> = kinds.iter().map(|(k, t)| (k.clone(), t.as_str())).collect();
            controls::choice(ui, "Type", &mut self.kind, &kinds, 210.0);
            controls::switch(ui, &mut self.alive, "Director status").on_hover_text("Also show Idle, Getting Items and the like, which Composer shows in its status bar. They come every few seconds.");
            if let Some((name, _)) = &near && controls::chip(ui, &format!("Show Only {name}"), self.just).on_hover_text(if self.just { "Show every device again" } else { "This is the device you selected before. Everything else in the list is left out while this is on." }).clicked() { self.just = !self.just }
            // One place for the Lua of all drivers, and one click to one of them.
            if controls::link(ui, "Lua of a Device").on_hover_text("Composer: Tools > Device Logs, and the Lua tab of a device").clicked() { cx.publish(Msg::Other { to: "tools", what: "open", data: json!("tools.lua") }) }
            controls::search(ui, &mut self.events.filter, "Search", 0.0);
        });
        let shown: Vec<&Value> = list.iter().rev().filter(|e| self.kind.is_empty() || e["name"] == self.kind.as_str()).filter(|e| family.is_none_or(|(_, ids)| e["device_id"].as_i64().is_some_and(|d| ids.contains(&d)))).collect();
        if answer.value.is_none() { answer.tell(ui, cx.ops, "tools/events_recent", "Reading what was recorded..."); return }
        if shown.is_empty() { return states::empty(ui, Icon::Event, &family.map_or("Nothing reported yet".to_string(), |(n, _)| format!("Nothing reported by {n} yet")), &format!("{}Press a button in the house or turn on a light, and it appears here.", listening(answer.value.as_deref()))) }
        const COLS: &[Column] = &[Column::new("time", "Time", 140.0), Column::new("event", "Type", 140.0).grow(), Column::new("device", "Device", 140.0).grow(), Column::new("what", "Message", 195.0).grow()];
        let [top, bottom] = split::rows(ui, "events", [Size::Rest(120.0), Size::Fixed(190.0, 80.0)]);
        pane(ui, top, |ui| {
            let out = self.events.view(COLS, shown.len(), |r| shown[r]["seq"].as_i64().unwrap_or(0)).single()
                .text(|r, k| { let e = shown[r]; match k { 0 => clock(e["ts"].as_u64().unwrap_or(0)).into(), 1 => plain(e["name"].as_str().unwrap_or("")).into(), 2 => device(e).into(), _ => what(e).into() } })
                .icon(|r| (match shown[r]["name"].as_str().unwrap_or("") { "OnVariableChanged" => Icon::Variable, "OnAlive" => Icon::Online, n if n.contains("Binding") => Icon::Bind, n if n.contains("Item") => Icon::Device, _ => Icon::Event }, None)).show(ui);
            out.menu(|ui, id| {
                let Some(e) = shown.iter().find(|e| e["seq"] == id) else { return };
                if let Some(d) = e["device_id"].as_i64() && menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id: d }) }
                if menu::item(ui, Icon::Filter, "Only this type", "").clicked() { self.kind = text(&e["name"]) }
                if menu::item(ui, Icon::Copy, "Copy", "").clicked() { ui.ctx().copy_text(serde_json::to_string_pretty(&e["data"]).unwrap_or_default()) }
            });
        });
        pane(ui, bottom, |ui| {
            let now = self.events.one();
            match now.and_then(|id| shown.iter().find(|e| e["seq"] == id)) {
                None if self.detail_of.is_none() || now.is_none() => { self.detail_of = None; states::empty(ui, Icon::Event, "", "Select a line to read all of it.") }
                e => {
                    if let Some(e) = e && self.detail_of != now { self.detail = serde_json::to_string_pretty(&e["data"]).unwrap_or_default(); self.detail_of = now }
                    code::editor(ui, "event", &mut self.detail, code::Lang::Json, false);
                }
            }
        });
    }

    pub fn variables(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.finish(cx);
        self.catch_up(ui, cx, 1, "tools/variable_log");
        let answer = cx.read("tools", "variables", json!({}));
        let log = cx.read("tools", "variable_log", json!({ "limit": 2000 }));
        title(ui, Page::Variables, |ui| {
            if controls::icon_toggle(ui, if self.paused { Icon::Play } else { Icon::Pause }, "Pause Scrolling", self.paused).clicked() { self.paused = !self.paused; self.fresh = [true; 3] }
            if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { cx.ops.refresh("tools/variables") }
            answer.mark(ui, cx.ops);
        });
        let pinned = self.pinned.get_or_insert_with(|| cx.settings.get("tools.watch").and_then(|v| serde_json::from_value::<Vec<(i64, i64)>>(v.clone()).ok()).unwrap_or_default().into_iter().collect());
        let Some(v) = answer.tell(ui, cx.ops, "tools/variables", "Reading every variable. A big house has thousands: this can take half a minute...") else { return };
        const COLS: &[Column] = &[Column::new("name", "Variable", 145.0).grow(), Column::new("device", "Device", 95.0).grow(), Column::new("room", "Room", 75.0).grow(), Column::new("value", "Value", 80.0).grow(), Column::new("changed", "Last Updated", 140.0), Column::new("kind", "Type", 80.0)];
        let rows = self.var_rows.get(&v, |v| v["variables"].as_array().into_iter().flatten().map(|x| Var {
            device_id: x["device_id"].as_i64().unwrap_or(0), id: x["variable_id"].as_i64().unwrap_or(0), name: text(&x["name"]), device: text(&x["device"]), room: text(&x["room"]), kind: text(&x["type_name"]), value: text(&x["value"]), readonly: x["readonly"] == true, about: text(&x["description"]),
        }).collect());
        let none = vec![];
        let changes = log.value.as_ref().and_then(|v| v["changes"].as_array()).unwrap_or(&none);
        let key = |c: &Value| (c["device_id"].as_i64().unwrap_or(0), c["variable_id"].as_i64().unwrap_or(0));
        let now: HashMap<(i64, i64), &Value> = changes.iter().map(|c| (key(c), c)).collect();
        let by_key: HashMap<(i64, i64), &Var> = rows.iter().map(|r| ((r.device_id, r.id), r)).collect();
        let mut only = self.only;
        let row_id = |v: (i64, i64)| kit::tree::key(&v);
        let listed = |r: &Var, only: Only| match only { Only::All => true, Only::Mine => r.device_id == CUSTOM, Only::System => r.device_id != CUSTOM, Only::Changed => now.contains_key(&(r.device_id, r.id)), Only::Pinned => pinned.contains(&(r.device_id, r.id)) };
        // A row the search or the choice above has taken off the screen is not selected any more: a button never
        // acts on something nobody sees.
        let seen: HashSet<i64> = rows.iter().filter(|r| listed(r, only) && on_screen(&self.vars.filter, (0..COLS.len()).map(|k| var_cell(r, now.get(&(r.device_id, r.id)).copied(), k)))).map(|r| row_id((r.device_id, r.id))).collect();
        self.vars.selected.retain(|id| seen.contains(id));
        let picked: Vec<&Var> = rows.iter().filter(|r| self.vars.selected.contains(&row_id((r.device_id, r.id)))).collect();
        let (mut toggle, mut set) = (vec![], None);
        // The search needs room to type in: in a small window it has a line of its own.
        let narrow = ui.available_width() < 800.0;
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut only, &[(Only::All, "All"), (Only::Mine, "Made by Me"), (Only::System, "System"), (Only::Changed, "Changed"), (Only::Pinned, "Watched")]);
            let all_in = !picked.is_empty() && picked.iter().all(|r| pinned.contains(&(r.device_id, r.id)));
            if controls::button_with(ui, if all_in { Icon::Hidden } else { Icon::Eye }, if all_in { "Stop watching" } else { "Watch" }, controls::Tone::Normal, !picked.is_empty(), "Select one or more variables first").clicked() { toggle = picked.iter().map(|r| (r.device_id, r.id)).collect() }
            let off = match picked[..] { [r] if r.device_id != CUSTOM => "This value belongs to a device: use the device to change it", [r] if r.readonly => "This variable can only be read", [_] => "", _ => "Select one variable first" };
            if controls::button_with(ui, Icon::Edit, "Set value...", controls::Tone::Normal, off.is_empty(), off).clicked() { set = picked.first().map(|r| (r.device_id, r.id)) }
            if !narrow { controls::search(ui, &mut self.vars.filter, "Search a name, device or room", 0.0); }
        });
        if narrow { controls::toolbar(ui, |ui| { controls::search(ui, &mut self.vars.filter, "Search a name, device or room", 0.0); }) }
        self.only = only;
        match only {
            Only::Mine => controls::padded(ui, |ui| ui.horizontal(|ui| { controls::hint(ui, "Made in this project, by hand. You can change and remove them:"); if controls::link(ui, "Open in Agents").clicked() { cx.publish(Msg::OpenItem { area: "agents", id: CUSTOM }) } })).inner,
            Only::System => controls::padded(ui, |ui| { controls::hint(ui, "They come with a device or with the controller. They cannot be removed; one goes when its device goes."); }),
            _ => {}
        }
        let shown: Vec<&Var> = rows.iter().filter(|r| listed(r, only)).collect();
        let [top, bottom] = split::rows(ui, "variables", [Size::Rest(140.0), Size::Fixed(200.0, 80.0)]);
        let c = theme::colors();
        pane(ui, top, |ui| {
            let out = self.vars.view(COLS, shown.len(), |r| row_id((shown[r].device_id, shown[r].id)))
                .empty(match only { Only::All | Only::System => "No variables", Only::Mine => "Nobody made a variable in this project yet. Agents > Variables makes one", Only::Changed => "Nothing has changed since the program started", Only::Pinned => "Select variables under All and press Watch" })
                .text(|r, k| var_cell(shown[r], now.get(&(shown[r].device_id, shown[r].id)).copied(), k))
                .icon(|r| if pinned.contains(&(shown[r].device_id, shown[r].id)) { (Icon::Eye, Some(c.accent)) } else { (Icon::Variable, None) }).show(ui);
            out.menu(|ui, id| {
                let Some(v) = shown.iter().find(|v| row_id((v.device_id, v.id)) == id) else { return };
                let on = pinned.contains(&(v.device_id, v.id));
                if menu::item(ui, Icon::Eye, if on { "Stop watching" } else { "Watch" }, "").clicked() { toggle = vec![(v.device_id, v.id)] }
                if menu::item(ui, Icon::Jump, "Show in System Design", "").clicked() { cx.publish(Msg::OpenItem { area: "system", id: v.device_id }) }
                if menu::item(ui, Icon::Copy, "Copy the value", "").clicked() { ui.ctx().copy_text(v.value.clone()) }
                if !v.about.is_empty() { menu::separator(ui); controls::hint(ui, &v.about); }
            });
        });
        pane(ui, bottom, |ui| {
            const LOG: &[Column] = &[Column::new("time", "Time", 140.0), Column::new("name", "Variable", 165.0).grow(), Column::new("device", "Device", 110.0).grow(), Column::new("old", "Before", 100.0).grow(), Column::new("new", "After", 100.0).grow()];
            let sel: HashSet<(i64, i64)> = picked.iter().map(|r| (r.device_id, r.id)).collect();
            let list: Vec<&Value> = changes.iter().rev().filter(|c| if sel.is_empty() { only != Only::Pinned || pinned.contains(&key(c)) } else { sel.contains(&key(c)) }).collect();
            ui.push_id("log", |ui| self.log.view(LOG, list.len(), |r| list[r]["seq"].as_i64().unwrap_or(0)).single().empty(if sel.is_empty() { "Changes appear here as they happen" } else { "The selected variables have not changed yet" })
                .text(|r, k| { let c = list[r]; let v = by_key.get(&key(c)); match k { 0 => clock(c["ts"].as_u64().unwrap_or(0)).into(), 1 => v.map(|v| Cow::from(v.name.as_str())).unwrap_or_else(|| format!("Variable {}", key(c).1).into()), 2 => v.map(|v| if v.room.is_empty() { v.device.clone() } else { format!("{}->{}", v.room, v.device) }).unwrap_or_default().into(), 3 => c["old"].as_str().map_or("Not known".into(), |o| said(v.map_or("", |v| v.kind.as_str()), o).into_owned().into()), _ => said(v.map_or("", |v| v.kind.as_str()), c["value"].as_str().unwrap_or("")).into_owned().into() } })
                .icon(|_| (Icon::Variable, None)).show(ui));
        });
        if !toggle.is_empty() {
            let off = toggle.iter().all(|k| pinned.contains(k));
            for k in toggle { if off { pinned.remove(&k); } else { pinned.insert(k); } }
            let mut all: Vec<_> = pinned.iter().copied().collect();
            all.sort();
            cx.settings.set("tools.watch", json!(all));
        }
        let value_now = |k: &(i64, i64), v: &Var| now.get(k).map(|n| text(&n["value"])).unwrap_or_else(|| v.value.clone());
        if let Some(k) = set && let Some(v) = by_key.get(&k) {
            self.set = Some(Setting { key: k, name: v.name.clone(), kind: v.kind.clone(), typed: said(&v.kind, &value_now(&k, v)).into_owned(), wrong: String::new(), fresh: true })
        }
        let busy = self.jobs.running(|t| matches!(t, Todo::Set { .. }));
        if let Some(s) = &mut self.set {
            let (mut enter, mut go, mut stop) = (false, false, false);
            let open = kit::dialog::show(ui.ctx(), &format!("Set {}", s.name), 420.0, |ui| {
                if yes_no(&s.kind) {
                    // Two buttons: nothing to type, and nothing that could be typed wrong.
                    let mut on = said(&s.kind, &s.typed) == "True";
                    ui.horizontal(|ui| { ui.label("New value"); if controls::segments(ui, &mut on, &[(true, "True"), (false, "False")]) { s.wrong.clear() } });
                    s.typed = if on { "True" } else { "False" }.into();
                    if !s.wrong.is_empty() { states::note(ui, Icon::Error, &s.wrong) }
                    return;
                }
                ui.label("Type the new value");
                let r = controls::named(controls::field(ui, &mut s.typed, "", 0.0), "New value");
                // The old value is selected: typing replaces it.
                if std::mem::take(&mut s.fresh) {
                    r.request_focus();
                    let mut st = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(s.typed.chars().count()))));
                    st.store(ui.ctx(), r.id);
                }
                if r.changed() { s.wrong.clear() }
                enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                // The window stays: the cursor too.
                if enter { r.request_focus() }
                if !s.wrong.is_empty() { states::note(ui, Icon::Error, &s.wrong) }
            }, |ui| {
                go = controls::button_with(ui, Icon::None, "Set value", controls::Tone::Primary, !busy, "It is being set").clicked();
                stop = controls::button(ui, Icon::None, "Cancel").clicked();
            });
            if (go || enter) && !busy && let Some(v) = by_key.get(&s.key) {
                let to = s.typed.trim().to_string();
                self.jobs.start(Todo::Set { name: v.name.clone(), id: s.key.1, was: value_now(&s.key, v), to: to.clone() }, cx.run("agents", "variable_set", json!({ "variable_id": s.key.1, "value": to })));
            }
            if stop || !open { self.set = None }
        }
    }

    pub fn lua(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        self.finish(cx);
        self.catch_up(ui, cx, 2, "tools/lua_output");
        let answer = cx.read("tools", "lua_drivers", json!({}));
        title(ui, Page::Lua, |_| {});
        let Some(v) = answer.tell(ui, cx.ops, "tools/lua_drivers", "Reading which drivers have Lua in them...") else { return };
        let none = vec![];
        let drivers = v["drivers"].as_array().unwrap_or(&none);
        // Coming from another page with a driver selected: start with that one.
        if self.drivers.selected.is_empty() && let Some(id) = cx.shared.items.first() && drivers.iter().any(|d| d["id"] == *id) { self.drivers.select(*id) }
        let [left, right] = split::columns(ui, "lua", [Size::Fixed(270.0, 180.0), Size::Rest(300.0)]);
        pane(ui, left, |ui| {
            controls::toolbar(ui, |ui| { controls::search(ui, &mut self.drivers.filter, "Search", 0.0); });
            const COLS: &[Column] = &[Column::new("name", "Device", 150.0).grow(), Column::new("room", "Room", 100.0)];
            let out = self.drivers.view(COLS, drivers.len(), |r| drivers[r]["id"].as_i64().unwrap_or(0)).single().empty("No device of this project has a driver with Lua in it")
                .text(|r, k| text(&drivers[r][if k == 0 { "name" } else { "room" }]).into()).icon(|_| (Icon::Lua, None)).show(ui);
            if out.changed { cx.shared.items = self.drivers.one().into_iter().collect(); self.since = 0 }
        });
        let one = self.drivers.one().and_then(|id| drivers.iter().find(|d| d["id"] == id));
        let mut args = json!({ "limit": 2000 });
        if let Some(d) = one { args["device_id"] = d["id"].clone() }
        let out = cx.read("tools", "lua_output", args);
        let [top, bottom] = { let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(right)); split::rows(&mut ui, "lua-out", [Size::Rest(120.0), Size::Fixed(190.0, 110.0)]) };
        pane(ui, top, |ui| {
            let lines: Vec<&Value> = out.value.as_ref().and_then(|v| v["lines"].as_array()).unwrap_or(&none).iter().filter(|l| l["seq"].as_u64() > Some(self.since)).collect();
            controls::toolbar(ui, |ui| {
                controls::hint(ui, &one.map(|d| format!("Lua Output of {}", device(&json!({ "device": d["name"], "room": d["room"] })))).unwrap_or_else(|| "Lua Output of all devices".into()));
                if one.is_some() && controls::link(ui, "Show all devices").clicked() { self.drivers.selected.clear() }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if controls::icon_button(ui, Icon::Delete, "Clear").on_hover_text(CLEARS).clicked() { self.since = lines.last().and_then(|l| l["seq"].as_u64()).unwrap_or(self.since) }
                    let all = || lines.iter().map(|l| format!("{}  {}  {}\n", clock(l["ts"].as_u64().unwrap_or(0)), device(l), text(&l["text"]))).collect::<String>();
                    if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { saves.start(cx, "Lua output.txt", all()) }
                    if controls::icon_button(ui, Icon::Copy, "Copy").clicked() { ui.ctx().copy_text(all()) }
                    if controls::icon_toggle(ui, Icon::Pause, "Pause Scrolling", self.stay).clicked() { self.stay = !self.stay }
                });
            });
            if lines.is_empty() { return states::empty(ui, Icon::Lua, "Nothing printed yet", "What a driver prints appears here. Many drivers only print when their debug property is on.") }
            let h = theme::mono().size + 5.0;
            egui::ScrollArea::both().id_salt("lua-lines").auto_shrink(false).stick_to_bottom(!self.stay).show_rows(ui, h, lines.len(), |ui, rows| {
                for l in rows.map(|r| lines[r]) {
                    ui.horizontal(|ui| {
                        ui.add_space(theme::sizes().pad);
                        controls::hint(ui, &clock(l["ts"].as_u64().unwrap_or(0)));
                        if one.is_none() { controls::hint(ui, &device(l)); }
                        ui.add(egui::Label::new(egui::RichText::new(text(&l["text"]).replace('\n', "  ")).font(theme::mono())).selectable(true).extend());
                    });
                }
            });
        });
        pane(ui, bottom, |ui| {
            let busy = self.jobs.running(|t| matches!(t, Todo::Lua));
            let off = if one.is_none() { "Select a device first" } else if busy { "It is running" } else if self.code.trim().is_empty() { "Type some Lua first" } else { "" };
            let keys = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) && off.is_empty();
            controls::toolbar(ui, |ui| {
                controls::hint(ui, &kit::keys::named("Lua command. It runs inside the driver, on the controller. Ctrl+Enter executes it."));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if (controls::button_with(ui, Icon::Play, "Execute", controls::Tone::Primary, off.is_empty(), off).clicked() || keys) && let Some(d) = one { self.jobs.start(Todo::Lua, cx.run("tools", "lua_run", json!({ "device_id": d["id"], "code": self.code }))) }
                    if controls::icon_button(ui, Icon::Close, "Clear the Lua command").clicked() { self.code.clear() }
                });
            });
            controls::named(code::editor(ui, "lua", &mut self.code, code::Lang::Lua, true), "Lua command");
        });
    }
}

/// "Listening since 8:18 PM. ": what happened before that was not heard.
fn listening(v: Option<&Value>) -> String {
    v.and_then(|v| v["listening_since"].as_i64()).filter(|t| *t > 0).map(|t| format!("Listening since {}. ", kit::when::ms(t).time())).unwrap_or_default()
}

/// The name of a device with its room, and it with its parts: a light and the driver it belongs to are one thing to a
/// person. `None` for a room or anything else that is no device.
fn family(items: &Value, id: i64) -> Option<(String, HashSet<i64>)> {
    let all = items["items"].as_array()?;
    let is_part = |i: &Value| matches!(i["kind"].as_str(), Some("proxy" | "device" | "driver"));
    let me = all.iter().find(|i| i["id"] == id).filter(|i| is_part(i))?;
    let top = me["parent"].as_i64().filter(|p| all.iter().any(|i| i["id"] == *p && is_part(i))).unwrap_or(id);
    let ids = all.iter().filter(|i| i["id"] == top || i["parent"] == top).filter_map(|i| i["id"].as_i64()).collect();
    Some((device(&json!({ "device": me["name"], "room": me["room"] })), ids))
}

/// One cell of the list of variables: what it shows, and what the search reads. `change`: its newest change, if it had one.
fn var_cell<'a>(v: &'a Var, change: Option<&Value>, k: usize) -> Cow<'a, str> {
    match k {
        0 => v.name.as_str().into(),
        1 => v.device.as_str().into(),
        2 => v.room.as_str().into(),
        3 => match change { Some(n) => said(&v.kind, &text(&n["value"])).into_owned().into(), None => said(&v.kind, &v.value) },
        4 => change.map(|n| clock(n["ts"].as_u64().unwrap_or(0))).unwrap_or_default().into(),
        _ => v.kind.as_str().into(),
    }
}
/// Is a row with these cells on screen while this is in the search field? The same rule as the list: every word, in any cell.
fn on_screen<'a>(search: &str, cells: impl Iterator<Item = Cow<'a, str>>) -> bool {
    let want = search.trim().to_lowercase();
    if want.is_empty() { return true }
    let all = cells.map(|c| c.to_lowercase()).collect::<Vec<_>>().join(" ");
    want.split_whitespace().all(|w| all.contains(w))
}
/// A value as a person reads it: a yes or no is True or False, as in Composer and in Find, not 1 or 0.
fn said<'a>(kind: &str, value: &'a str) -> Cow<'a, str> {
    if !yes_no(kind) { return value.into() }
    match value.trim().to_lowercase().as_str() { "1" | "true" => "True".into(), "0" | "false" => "False".into(), _ => value.into() }
}
fn yes_no(kind: &str) -> bool { kind.eq_ignore_ascii_case("boolean") }
/// "Living Room->Cans": there are seven Cans in the house.
fn device(e: &Value) -> String { match (e["device"].as_str(), e["device_id"].as_i64()) { (Some(n), _) => match e["room"].as_str() { Some(r) if !r.is_empty() && r != n => format!("{r}->{n}"), _ => n.into() }, (_, Some(id)) if id >= 100000 => "Director".into(), (_, Some(id)) => format!("Item {id}"), _ => String::new() } }
/// `OnVariableChanged` as words: "Variable changed".
fn plain(name: &str) -> String {
    match name { "OnAlive" => return "Director status".into(), "OnDataToUI" => return "Message from a device".into(), _ => {} }
    let mut out = String::new();
    for ch in name.strip_prefix("On").unwrap_or(name).chars() { if ch.is_uppercase() && !out.is_empty() { out.push(' '); out.extend(ch.to_lowercase()) } else { out.push(ch) } }
    out
}
/// One line out of the parameters of an event.
fn short(p: &Value) -> String {
    fn walk(v: &Value, name: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => { if let (Some(n), Some(s)) = (m.get("name").and_then(Value::as_str), m.get("value").and_then(|v| v.get("static"))) { return out.push(format!("{n}: {}", text(s))) } for (k, v) in m { if !matches!(k.as_str(), "iddevice" | "time") && !k.starts_with('@') { walk(v, k, out) } } }
            Value::Array(l) => for v in l { walk(v, name, out) },
            v if !text(v).trim().is_empty() => out.push(if matches!(name, "command" | "value" | "status" | "data") { text(v) } else { format!("{name}: {}", text(v)) }),
            _ => {}
        }
    }
    let cmd = &p["data"]["devicecommand"];
    if cmd["command"] == "LUA_OUTPUT" { return format!("Printed: {}", { let p = &cmd["params"]["param"]; text(&(if p.is_array() { &p[0] } else { p })["value"]["static"]) }) }
    let mut out = vec![];
    // UPDATE_STATUS reads as "Update status".
    if let Some(c) = cmd["command"].as_str() { let c = c.replace('_', " ").to_lowercase(); let mut c = c.chars(); out.extend(c.next().map(|f| f.to_uppercase().chain(c).collect::<String>())); walk(&cmd["params"], "", &mut out) } else { walk(p, "", &mut out) }
    out.join(", ").replace('\n', " ").chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_search_decides_what_is_on_screen_and_yes_no_reads_as_words() {
        let row = || ["Doors Opened", "Variables", "", "0"].into_iter().map(Cow::from);
        assert!(on_screen("", row()) && on_screen("doors", row()) && on_screen("opened VARIABLES", row()) && !on_screen("Away", row()) && !on_screen("doors away", row()));
        assert_eq!((said("Boolean", "0"), said("boolean", "1"), said("Boolean", "True"), said("Number", "0"), said("Boolean", "maybe")), ("False".into(), "True".into(), "True".into(), "0".into(), "maybe".into()));
    }

    #[test]
    fn events_read_as_words() {
        assert_eq!((plain("OnVariableChanged"), plain("OnBindingEntryAdded")), ("Variable changed".into(), "Binding entry added".into()));
        assert_eq!(short(&json!({ "iddevice": "3", "data": { "devicecommand": { "command": "UPDATE_STATUS", "params": { "param": [{ "name": "Speed", "value": { "@type": "STRING", "static": "fast" } }] } } } })), "Update status, Speed: fast");
        assert_eq!(short(&json!({ "data": { "devicecommand": { "command": "LUA_OUTPUT", "params": { "param": { "name": "Text", "value": { "static": "hello" } } } } } })), "Printed: hello");
    }
}
