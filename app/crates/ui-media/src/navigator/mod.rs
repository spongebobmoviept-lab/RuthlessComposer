//! Navigator: the house as the homeowner sees it. Rooms at the left, the room in the middle (live, or
//! what its menus show), the remote at the right.
//!
//! * `room.rs`: a room as it is now, and the table of the whole house.
//! * `things.rs`: shades, doors and locks, sensors, the alarm.
//! * `camera.rs`: the picture of a camera.
//! * `menus.rs`: which devices each menu of a room shows, and in which order.
//! * `touch.rs`: a touch screen of the wall in place of the remotes.
//! * `remote.rs`: the remotes. Drawing only returns what the user wants ([`Want`]); this file does it.
mod camera;
mod control;
mod hue;
mod menus;
mod panel;
mod reach;
mod remote;
mod room;
mod things;
mod touch;
mod windows;

pub use control::Control;
use crate::live::{Live, Rooms};
use area::{Area, Call, Command, Cx, Jobs, LiveEvent, Msg, Step, Value, json};
use egui::{Key, Modifiers, Ui};
use kit::{About, Ask, Icon, Node, Size, Tree, colors, controls, menu, pane, split, states, tabs};
use serde::Deserialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Which;

const REMOTE_KEY: &str = "Shows the remote again (F8)";
/// From this width on the touch screen stands beside the room.
const TOUCH_BESIDE: f32 = 1420.0;
/// The row above all rooms.
const HOUSE: i64 = -1;

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Sources { pub watch: Vec<Source>, pub listen: Vec<Source>, /** The own entries of the two menus, with the number the room gives them. */ pub watch_own: Vec<Own>, pub listen_own: Vec<Own>, /** What else the two menus show: their own entries, and what needs no connection. */ pub watch_also: Vec<String>, pub listen_also: Vec<String>, /** False: the room did not give its menus, so nothing is known to be hidden. */ pub menus_read: Option<bool>, /** Devices a menu has and none shows. */ pub hidden: Vec<i64> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Source { pub id: i64, pub name: String, pub kind: String, pub proxy: String, pub room: Option<i64>, pub room_name: Option<String>, pub hidden: bool, pub in_menu: Option<bool> }

/// An entry a menu has of its own: Now Playing, Sessions, Stations.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Own { pub id: i64, pub name: String }
pub const SESSIONS: i64 = 4_294_966_298;
pub const NOW_PLAYING: i64 = 4_294_966_299;

const ABOUT: About = About { icon: Icon::AreaNavigator, title: "Navigator", what: "The house as the homeowner sees it: every room with its lights, music, doors and heating, live, and the remote beside it.", when: "To try a room after a change, and to see what a customer sees when he calls.", example: "Open the Theater, press Watch on the remote and look which way the sound takes.", get: "What you click here happens in the real house. Undo takes back what can be taken back." };

/// What the user wants done.
#[derive(Clone, Debug)]
pub enum Want {
    /// Run a navigator op. `on` is the row that shows it is busy; `done` what to say when it worked (empty: nothing, the screen shows it).
    Do { op: &'static str, args: Value, on: i64, done: String },
    /// The same, asked first.
    Sure { title: String, text: String, yes: String, then: Box<Want> },
    /// Show or hide a source in the Watch or Listen menu of a room.
    ShowIn { room: i64, id: i64, name: String, menu: &'static str, hidden: bool },
    /// The menus of the room that is open, at this one.
    Menu(&'static str),
    Key(remote::Press),
    MenuSet(menus::Edit),
    /// Let the room make a menu it has not made yet.
    MenuMake { room: i64, menu: String, label: String },
    Setting { room: i64, field: &'static str, label: &'static str, value: bool },
    Apply(menus::Apply),
    Open(i64),
    /// The room with its lights, heating, shades and doors, whatever this page shows now.
    Controls(i64),
    System(i64),
    Connections(i64),
    /// The source kept its name and place in the remote and the lists; this row of the house is what the remote works.
    Aim(i64),
    Copy(String),
    /// Another page of the program.
    Page(&'static str),
    /// Run an op of the agents: what plays, the favorites. `said`: what to say when it worked; `title`: the step in the undo list.
    Agents { op: &'static str, args: Value, said: String, title: String },
    /// What plays, or the favorites of a room.
    Window(Which),
    /// This camera answers at this address: the project gets it.
    CameraAt { id: i64, name: String, address: String },
    /// A command for one device, past every room. Only its panel sends it.
    Send(panel::Send),
    /// A button of the home screen: the commands it takes, one after the other (pressed, then let go).
    Press { id: i64, name: String, calls: Vec<Value> },
    /// The picture of a camera: its number and name.
    Camera(i64, String),
}
enum Todo { Pressed { id: i64, name: String, calls: Vec<Value> }, ShowIn { again: Call, said: String, title: String }, /** The equalizer setting that goes with the menus, one room after the other. */ Eq { left: Vec<i64>, value: bool, step: Step }, Do { on: i64, done: String, /** How it is taken back, worked out before it was sent. */ back: Option<Step> }, /** Keys that went together, and what the room said about its sound before them. */ Keys(Vec<remote::Press>, Sound), Agents { said: String, title: String, again: Call }, Camera { id: i64, name: String, address: String }, Menu(menus::Edit), Make(String), Setting { room: i64, field: &'static str, label: &'static str, value: bool }, Apply(menus::Apply) }
/// The sound of a room before a key of the remote: its level and whether it is muted, as far as it says so.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Sound { level: Option<i64>, muted: Option<bool>, playing: bool }
enum Question { Apply(menus::Apply), Do(Box<Want>) }

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { #[default] Now, Menus }

#[derive(Default)]
pub struct Navigator { live: Live, camera: Option<camera::Look>, windows: windows::Windows, tree: Tree, rows: (u64, Vec<Node>), /** How wide a hint beside a room may be, and how wide a text is. */ fit: f32, tab: Tab, jobs: Jobs<Todo>, ask: Option<Ask<Question>>, view: room::View, menus: menus::Menus, remote: remote::Remote, touch: touch::Touch, /** Something changed that needs a new read; since when. */ stale: Option<Instant>, /** The room the remote works while the whole house is on screen. */ aimed: Option<i64>, /** The undo list as it was in the last frame: how long, how many were ever added, and the newest step if Undo leaves it alone. */ kept: (usize, u64, Option<String>), /** Things Undo does not move, by the title of their step. */ stays: Vec<String>, /** A volume key that is held: its room, and the sound before it. */ held: Option<(i64, Sound)>, /** What was playing when the path was read. */ path: Option<(i64, [Option<i64>; 3])>, /** The room that is open, and its variable that tells the station. */ tells: Option<(i64, i64)>, /** The last pass this page was drawn in. */ drawn: u64, /** It was left, and the touch screen knows. */ away: bool }

impl Navigator {
    fn room(&self) -> Option<i64> { self.tree.one().filter(|&id| self.live.room(id).is_some()) }
    /// The room the remote and the Edit menu work: the open one, else the one that is selected in the table.
    fn worked(&self) -> Option<i64> { self.room().or(self.aimed.filter(|&id| self.live.room(id).is_some())) }
    fn name(&self, id: i64) -> String { self.live.room(id).map(|r| r.name.clone()).unwrap_or_default() }

    fn make_rows(&mut self, fit: f32, wide: &dyn Fn(&str) -> f32) {
        if self.rows.0 == self.live.version && !self.rows.1.is_empty() && (self.fit - fit).abs() < 6.0 { return }
        self.fit = fit;
        let mut out = vec![Node::new(HOUSE, 0, "Whole house", Icon::Building).detail(match self.live.now.rooms.iter().map(|r| r.lights_on()).sum::<usize>() { 0 => String::new(), 1 => "1 light on".into(), n => format!("{n} lights on") })];
        // Rooms of one floor together, also when the controller does not give them that way.
        let mut floors: Vec<(String, Vec<&crate::live::Room>)> = Vec::new();
        for r in &self.live.now.rooms {
            let place = r.place.join(" / ");
            match floors.iter_mut().find(|f| f.0 == place) { Some(f) => f.1.push(r), None => floors.push((place, vec![r])) }
        }
        for (place, rooms) in floors {
            let id = kit::tree::key(&("floor", &place));
            // Floors start open.
            if self.rows.1.iter().all(|n| n.id != id) { self.tree.open.insert(id); }
            out.push(Node::new(id, 0, rooms[0].floor.clone().unwrap_or_else(|| "Rooms".into()), Icon::Floor));
            for r in rooms {
                let mut n = Node::new(r.id, 1, r.name.clone(), Icon::Room).detail(fitting(hints(r, r.av.playing().map(|d| self.live.name(d))), fit, wide)).muted(r.hidden);
                if r.lights_on() == 0 && r.av.playing().is_none() { n.tint = Some(colors().grey) }
                out.push(n);
            }
        }
        self.rows = (self.live.version, out);
    }

    fn left(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::pane_title(ui, "Navigator", |ui| {
            if controls::icon_button(ui, Icon::Refresh, "Refresh this page").clicked() { cx.ops.refresh("navigator") }
            ABOUT.tip(controls::icon_button(ui, Icon::Help, "What this page is for"));
        });
        // Who comes from Composer looks for it on the page of this name.
        controls::toolbar(ui, |ui| {
            if controls::button(ui, Icon::Touchscreen, "Refresh Navigators").on_hover_text("Tells every touch screen and app of the house to read the project again (Shift+F5)").clicked() { cx.publish(Msg::Run("shell.refresh_navigators".into())) }
        });
        controls::toolbar(ui, |ui| { controls::search(ui, &mut self.tree.filter, "Find a room", 0.0); });
        // What a row has left for its hint: the tree keeps 90 for the name and leaves a hint out that is wider.
        let z = kit::sizes();
        let fit = ui.available_width() - 14.0 - (14.0 + z.icon + 1.0 + 11.0 + z.icon + 9.0) - 90.0 - 14.0;
        let painter = ui.painter().clone();
        self.make_rows(fit, &|s: &str| painter.layout_no_wrap(s.to_string(), kit::theme::small(), colors().faint).size().x);
        if self.tree.selected.is_empty() { self.tree.select(cx.shared.items.iter().copied().find(|&i| self.live.room(i).is_some()).unwrap_or(HOUSE)) }
        let before = self.room();
        let out = self.tree.view(&self.rows.1).show(ui);
        if out.changed && let Some(r) = self.room() && before != Some(r) { self.aimed = None; cx.shared.items = vec![r] }
        let mut wants = Vec::new();
        out.menu(|ui, id| {
            let Some(r) = self.live.room(id) else { controls::hint(ui, "Right-click a room for its actions"); return };
            room::actions(ui, r, &mut wants);
            menu::separator(ui);
            if menu::item(ui, Icon::List, "Menus of this room", "").clicked() { self.tab = Tab::Menus }
            if menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { wants.push(Want::System(id)) }
        });
        for w in wants { self.act(w, cx) }
    }

    fn act(&mut self, w: Want, cx: &mut Cx) {
        match w {
            Want::Do { op, args, on, done } => { let back = self.way_back(op, &args); self.jobs.start(Todo::Do { on, done, back }, cx.run("navigator", op, args)) }
            Want::Sure { title, text, yes, then } => self.ask = Some(Ask::new(title, text, yes, Question::Do(then))),
            Want::ShowIn { room, id, name, menu, hidden } => {
                let args = json!({ "id": id, "rooms": [room], "hidden": hidden, "menu": menu });
                let (verb, how) = if hidden { ("hide", "is hidden from") } else { ("show", "is shown in") };
                self.jobs.start(Todo::ShowIn { again: Call::new("system", "show_in", args.clone()), said: format!("{name} {how} {menu} in {}", self.name(room)), title: format!("{verb} {name} in {menu} of {}", self.name(room)) }, cx.run("system", "show_in", args))
            }
            Want::Menu(key) => { self.tab = Tab::Menus; self.menus.open(key) }
            // With a room open, the page follows the remote to the other one.
            Want::Aim(id) if self.room().is_some_and(|now| now != id) => self.act(Want::Open(id), cx),
            Want::Aim(id) => { self.aimed = Some(id); cx.shared.items = vec![id] }
            Want::Camera(id, name) => self.camera = Some(camera::Look::new(id, name)),
            Want::Agents { op, args, said, title } => { let again = Call::new("agents", op, args.clone()); self.jobs.start(Todo::Agents { said, title, again }, cx.run("agents", op, args)) }
            Want::Send(_) => {}
            Want::Press { id, name, mut calls } => if !calls.is_empty() { let job = cx.run("tools", "device_command", calls.remove(0)); self.jobs.start(Todo::Pressed { id, name, calls }, job) },
            Want::Page(p) => cx.publish(Msg::Show(p)),
            Want::Window(w) => self.windows.open(w),
            Want::CameraAt { id, name, address } => { let args = json!({ "id": id, "key": "camera.address", "value": address }); self.jobs.start(Todo::Camera { id, name, address }, cx.run("system", "set_setup", args)) }
            Want::Copy(text) => { cx.ctx.copy_text(text); cx.ok("Copied what the controller gave") }
            Want::Connections(id) => { cx.publish(Msg::OpenItem { area: "connections", id }); cx.publish(Msg::Show("connections")) }
            Want::Key(p) => self.remote.queue.push_back(p),
            Want::MenuSet(e) => { let job = cx.run("navigator", "menu_set", e.args(&e.to)); self.jobs.start(Todo::Menu(e), job) }
            Want::MenuMake { room, menu, label } => { let job = cx.run("navigator", "menu_make", json!({ "room": room, "menu": menu })); self.jobs.start(Todo::Make(label), job) }
            Want::Setting { room, field, label, value } => self.jobs.start(Todo::Setting { room, field, label, value }, cx.run("system", "set_room", json!({ "id": room, "field": field, "value": value }))),
            Want::Apply(a) => {
                let names: Vec<String> = a.to.iter().map(|&r| self.name(r)).collect();
                let text = format!("Set {} of {} to the order and visibility \"{}\" has? Undo brings the old menus back.", a.words, names.join(", "), self.name(a.from));
                self.ask = Some(Ask::new("Apply these settings", text, "Apply", Question::Apply(a)))
            }
            Want::Open(id) => { self.aimed = None; self.tree.select(id); cx.shared.items = vec![id] }
            Want::Controls(id) => { self.tab = Tab::Now; self.act(Want::Open(id), cx) }
            Want::System(id) => { cx.publish(Msg::OpenItem { area: "system", id }); cx.publish(Msg::Show("system")) }
        }
    }

    /// How a room action is taken back, from what the house showed before it: every light gets the level it had, a
    /// shade its place, the room what it watched and what it listened to (the controller's answer knows that better, and
    /// also the station: see `finish`). Locks, doors, the alarm and the heating are never moved by Undo.
    fn way_back(&self, op: &str, args: &Value) -> Option<Step> {
        let call = |op: &str, args: Value| Call::new("navigator", op, args);
        let light = |l: &crate::live::Light| Some(call("light", match (l.on?, l.level) { (true, Some(v)) if l.dimmable => json!({ "id": l.id, "level": v.round() as i64 }), (on, _) => json!({ "id": l.id, "on": on }) }));
        let again = vec![call(op, args.clone())];
        // It cannot be put back exactly. The step stands in the list all the same, or Undo would take back what was done before it.
        let stays = |what: &str| Some(stays(what));
        let rooms = &self.live.now.rooms;
        match op {
            "light" => { let l = rooms.iter().flat_map(|r| &r.lights).find(|l| Some(l.id) == args["id"].as_i64())?; Some(Step { title: format!("change {}", l.name), back: vec![light(l)?], again }) }
            "light_color" => { let l = rooms.iter().flat_map(|r| &r.lights).find(|l| Some(l.id) == args["id"].as_i64())?; Some(Step { title: format!("change the color of {}", l.name), back: vec![call("light_color", hue::args_now(l)?)], again }) }
            "lights_all" => { let r = self.live.room(args["room"].as_i64()?)?; let back: Vec<Call> = r.lights.iter().filter_map(light).collect(); (!back.is_empty()).then(|| Step { title: format!("change all lights in {}", r.name), back, again }) }
            "shade" => { let o = rooms.iter().flat_map(|r| &r.others).find(|o| Some(o.id) == args["id"].as_i64())?; if args["move"] == "stop" { return None } let Some(b) = shade_back(o) else { return stays(&o.name) }; Some(Step { title: format!("move {}", o.name), back: vec![call("shade", b)], again }) }
            "fan" => {
                let f = rooms.iter().flat_map(|r| &r.fans).find(|f| Some(f.id) == args["id"].as_i64())?;
                // The speed it had, never the step the other way: past the last speed a fan starts over.
                let Some(was) = f.runs() else { return stays(&f.name) };
                Some(Step { title: format!("change {}", f.name), back: vec![call("fan", json!({ "id": f.id, "speed": was }))], again })
            }
            "keypad" => {
                let o = rooms.iter().flat_map(|r| &r.others).find(|o| Some(o.id) == args["id"].as_i64())?;
                let b = o.buttons.iter().find(|b| Some(b.id) == args["button"].as_i64())?;
                stays(&format!("what {} on {} started", b.name, o.name))
            }
            "shades_all" => {
                let r = self.live.room(args["room"].as_i64()?)?;
                let back: Vec<Call> = r.others.iter().filter(|o| o.kind == "shade").filter_map(|o| shade_back(o).map(|a| call("shade", a))).collect();
                (args["move"] != "stop" && !back.is_empty()).then(|| Step { title: format!("all shades in {}", r.name), back, again })
            }
            "mute" => { let r = self.live.room(args["room"].as_i64()?)?; let Some(was) = r.av.muted else { return stays(&format!("the mute of {}", r.name)) }; Some(Step { title: format!("mute of {}", r.name), back: vec![call("mute", json!({ "room": r.id, "on": was }))], again }) }
            // Only where the room takes a level: a step down is not the same as the level before.
            "volume" => {
                let r = self.live.room(args["room"].as_i64()?)?;
                let Some(was) = r.av.level().filter(|_| r.av.discrete_volume == Some(true)) else { return stays(&format!("the volume of {}", r.name)) };
                Some(Step { title: format!("volume of {}", r.name), back: vec![call("volume", json!({ "room": r.id, "level": was }))], again })
            }
            // Heating is set back to the setpoint or mode it had. The op's own answer carries the value from
            // before the change and replaces this; what it touched is read from the args so the step reads "change X".
            "climate" => {
                let t = rooms.iter().flat_map(|r| &r.climate).find(|t| Some(t.id) == args["id"].as_i64())?;
                match climate_back(t, args) {
                    Some(back) => Some(Step { title: format!("change {}", t.name), back: vec![back], again }),
                    None => stays(&t.name),
                }
            }
            // Never moved by Undo.
            "relay" | "lock" | "alarm" => {
                let id = args["id"].as_i64()?;
                let name = rooms.iter().find_map(|r| r.others.iter().find(|o| o.id == id).map(|o| &o.name))?;
                stays(name)
            }
            "select" | "room_off" | "play" => {
                let r = self.live.room(args["room"].as_i64()?)?;
                // The room was off: Room Off starts what is programmed on it, and there is nothing to bring back.
                if op == "room_off" && r.av.playing().is_none() { return None }
                let on = |d: Option<i64>| d.filter(|d| *d > 0).unwrap_or(0);
                let back = call("restore", json!({ "room": r.id, "watch": on(r.av.video), "listen": on(r.av.audio) }));
                let title = match (args["device"].as_i64(), op) { (Some(d), _) => format!("{} in {}", self.live.name(d), r.name), (_, "play") => format!("{} in {}", self.view.title(args), r.name), _ => format!("turning {} off", r.name) };
                Some(Step { title, back: vec![back], again })
            }
            _ => None,
        }
    }

    /// Finished changes. The state on screen follows from the controller's events and the new read.
    fn finish(&mut self, cx: &mut Cx) {
        for (todo, r) in self.jobs.done() {
            if let Todo::Keys(all, was) = &todo {
                if let Some(p) = all.last() { self.remote.answered(p, all.len(), &r); if let Err(e) = &r { self.touch.failed(p.room, &e.message) } }
                match &r { Err(e) => cx.error(e), Ok(_) => for p in all { if let Some(step) = self.key_back(p, *was) { self.keep(step, cx) } } }
                continue
            }
            let v = match r {
                Ok(v) => v,
                Err(e) => {
                    let said = matches!(&todo, Todo::Do { on, .. } if self.tab == Tab::Now && self.view.refused(self.room().and_then(|r| self.live.room(r)), *on, &e.message));
                    if !said { cx.error(&e) }
                    match &todo { Todo::Do { on, .. } => self.touch.failed(*on, &e.message), Todo::Agents { again, .. } => self.touch.agents(cx.ctx, &self.live, &again.op, &again.args, Some(&e.message)), Todo::Pressed { id, .. } => self.touch.failed(*id, &e.message), _ => {} }
                    self.view.failed(if let Todo::Do { on, .. } = &todo { Some(*on) } else { None });
                    // The menus and the rooms before this one were changed all the same.
                    if let Todo::Eq { step, .. } = todo { cx.undo.push(step) }
                    continue
                }
            };
            // What a room says about itself in the answer is on screen at once, not only when its events come.
            if v["state"]["room"].is_i64() { self.live.answered(&v["state"]) }
            match todo {
                Todo::Do { on, done, back } => {
                    self.view.went(on);
                    match (v["note"].as_str(), v["unconfirmed"].as_array().filter(|u| !u.is_empty())) {
                        (_, Some(u)) => kit::toast::warn(cx.ctx, format!("{} of {} answered. Not confirmed: {}", v["confirmed"], v["count"], u.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))),
                        (Some(n), _) => kit::toast::info(cx.ctx, n),
                        _ => if !done.is_empty() { cx.ok(done) },
                    }
                    if let Some(mut step) = back {
                        let said = way_back_in(&v, "navigator");
                        if !said.is_empty() { step.back = said } else if let Some(c) = other_level(&step, &v) { step.back = vec![c] }
                        // Another station of the same device: the path stays, its name does not.
                        self.path = None;
                        self.keep(step, cx)
                    }
                }
                Todo::Make(label) => { cx.ok(format!("{label} menu made")); cx.ops.refresh("navigator/settings") }
                Todo::Menu(e) => {
                    cx.ok(format!("{} menu saved", e.label));
                    let call = |w| Call::new("navigator", "menu_set", e.args(w));
                    cx.did(area::said("change", &format!("the {} menu", e.label), "", ""), call(&e.from), call(&e.to));
                }
                Todo::Setting { room, field, label, value } => {
                    cx.ok(menus::said(field, &self.name(room), value));
                    let call = |v: bool| Call::new("system", "set_room", json!({ "id": room, "field": field, "value": v }));
                    cx.did(format!("turn {label} {} for {}", if value { "on" } else { "off" }, self.name(room)), call(!value), call(value));
                }
                Todo::ShowIn { again, said, title } => {
                    let back = way_back_in(&v, "system");
                    if !back.is_empty() { cx.undo.push(Step { title, back, again: vec![again] }) }
                    cx.ok(said);
                    cx.ops.refresh("navigator");
                }
                Todo::Eq { mut left, value, mut step } => {
                    step.back.extend(way_back_in(&v, "system"));
                    if left.is_empty() { cx.undo.push(step) } else { self.eq(left.remove(0), left, value, step, cx) }
                }
                Todo::Apply(a) => {
                    let mut again = json!({ "from": a.from, "to": a.to });
                    if let Some(m) = &a.menus { again["menus"] = json!(m) }
                    let step = Step { title: format!("Apply To... from {}", self.name(a.from)), back: way_back_in(&v, "navigator"), again: vec![Call::new("navigator", "menu_apply", again)] };
                    let rooms = v["rooms"].as_array().cloned().unwrap_or_default();
                    let bad: Vec<&str> = rooms.iter().filter(|r| r["failed"].as_array().is_some_and(|f| !f.is_empty())).filter_map(|r| r["name"].as_str()).collect();
                    // What a room does not have cannot be shown there: say so, or "applied" would promise too much.
                    let few: Vec<String> = rooms.iter().filter_map(|r| { let n: u64 = r["not_in_this_room"].as_array()?.iter().filter_map(|m| m["devices"].as_u64()).sum(); (n > 0).then(|| format!("{} lacks {n} of these devices", r["name"].as_str().unwrap_or(""))) }).collect();
                    if !bad.is_empty() { kit::toast::error(cx.ctx, format!("Some menus were not confirmed in {}. Look there before you repeat it.", bad.join(", "))) }
                    else if !few.is_empty() { kit::toast::warn(cx.ctx, format!("Applied, but {}.", few.join(", "))) }
                    else { cx.ok(format!("Applied to {} {}", rooms.len(), if rooms.len() == 1 { "room" } else { "rooms" })) }
                    let mut to = a.to;
                    if let Some(value) = a.eq && !to.is_empty() { self.eq(to.remove(0), to, value, step, cx) } else if !step.back.is_empty() { cx.undo.push(step) }
                }
                Todo::Agents { said, title, again } => {
                    self.touch.agents(cx.ctx, &self.live, &again.op, &again.args, None);
                    if let Some(n) = v["note"].as_str() { kit::toast::info(cx.ctx, n) } else if !said.is_empty() { cx.ok(said) }
                    let back = way_back_in(&v, "agents");
                    if back.is_empty() { self.keep(stays(&title), cx) } else { cx.undo.push(Step { title, back, again: vec![again] }) }
                }
                Todo::Camera { id, name, address } => {
                    if let Some(n) = v["note"].as_str() { kit::toast::warn(cx.ctx, n) } else { cx.ok(format!("{name} is at {address} in the project now")) }
                    let back = way_back_in(&v, "system");
                    if !back.is_empty() { cx.undo.push(Step { title: format!("address of {name}"), back, again: vec![Call::new("system", "set_setup", json!({ "id": id, "key": "camera.address", "value": address }))] }) }
                    if let Some(c) = self.camera.as_mut().filter(|c| c.id() == id) { c.again() }
                }
                Todo::Pressed { id, name, calls } => if calls.is_empty() { self.keep(stays(&name), cx); cx.ok(format!("{name} is pressed")) } else { self.act(Want::Press { id, name, calls }, cx) },
                Todo::Keys(..) => {}
            }
        }
        // One call at a time, so they arrive in the order they were pressed. What was pressed meanwhile goes together:
        // after every call the page is read again, and a fast finger waited behind all of that for each single key.
        if !self.jobs.running(|t| matches!(t, Todo::Keys(..))) && let Some(all) = self.remote.next() {
            let p = &all[0];
            let args = if all.len() == 1 { json!({ "room": p.room, "key": p.key, "action": p.action, "check": false }) } else { json!({ "room": p.room, "keys": all.iter().map(|p| &p.key).collect::<Vec<_>>() }) };
            let job = cx.run("navigator", "key", args);
            let was = self.live.room(p.room).map(|r| Sound { level: r.av.level().filter(|_| r.av.discrete_volume == Some(true)), muted: r.av.muted, playing: r.av.playing().is_some() }).unwrap_or_default();
            self.jobs.start(Todo::Keys(all, was), job);
        }
    }
}

impl Navigator {
    /// A step for Undo. One without a way back is remembered: Undo then says that it leaves the thing alone.
    fn keep(&mut self, step: Step, cx: &mut Cx) {
        if step.back.is_empty() && !self.stays.contains(&step.title) { self.stays.push(step.title.clone()) }
        cx.undo.push(step)
    }
    /// How a volume or mute key of the remote is taken back, as the same buttons on the room page are. A press is one step
    /// the other way: the level the room showed may not be the one its volume device had (see `other_level`), and the
    /// answer to a key does not tell. Held, it is the level from before.
    fn key_back(&mut self, p: &remote::Press, was: Sound) -> Option<Step> {
        let up = match p.key.as_str() { "vol_up" => Some(true), "vol_down" => Some(false), "mute" | "mute_on" | "mute_off" => None, _ => return None };
        let name = self.name(p.room);
        let call = |op: &str, mut a: Value| { a["room"] = json!(p.room); Call::new("navigator", op, a) };
        if p.action == "start" { self.held = Some((p.room, was)); return None }
        let held = self.held.take_if(|h| h.0 == p.room).filter(|_| p.action == "stop").map(|h| h.1);
        if p.action == "stop" && held.is_none() { return None }
        let was = held.unwrap_or(was);
        if !was.playing { return None }
        let again = vec![call("key", json!({ "key": p.key, "action": "pulse", "check": false }))];
        let Some(up) = up else {
            let Some(m) = was.muted else { return Some(stays(&format!("the mute of {name}"))) };
            return Some(Step { title: format!("mute of {name}"), back: vec![call("mute", json!({ "on": m }))], again });
        };
        let Some(level) = was.level else { return Some(stays(&format!("the volume of {name}"))) };
        let title = format!("volume of {name}");
        if held.is_none() {
            // At its end nothing moved, and a step back would.
            if level == if up { 100 } else { 0 } { return None }
            return Some(Step { title, back: vec![call("volume", json!({ "step": if up { "down" } else { "up" } }))], again });
        }
        match self.live.room(p.room).and_then(|r| r.av.level()) {
            Some(now) if now == level => None,
            Some(now) if (now > level) == up => Some(Step { title, back: vec![call("volume", json!({ "level": level }))], again: vec![call("volume", json!({ "level": now }))] }),
            _ => Some(stays(&format!("the volume of {name}"))),
        }
    }
    /// The equalizer setting of one more room. All of them, and the menus, are one step of Undo.
    fn eq(&mut self, room: i64, left: Vec<i64>, value: bool, mut step: Step, cx: &mut Cx) {
        let call = Call::new("system", "set_room", json!({ "id": room, "field": "eq_hidden", "value": value }));
        let job = cx.run("system", "set_room", call.args.clone());
        step.again.push(call);
        self.jobs.start(Todo::Eq { left, value, step }, job)
    }
    /// Changes come in bursts: wait for a quiet moment, then read once.
    fn fresh(&mut self, cx: &mut Cx) {
        const QUIET: Duration = Duration::from_millis(400);
        if let Some(at) = self.stale { if at.elapsed() >= QUIET { self.stale = None; cx.ops.refresh("navigator") } else { cx.ctx.request_repaint_after(QUIET) } }
    }
    /// Undo was pressed on something it does not move: say that, or it looks like nothing happened.
    fn left_alone(&mut self, cx: &mut Cx) {
        let (n, pushed) = { let l = cx.undo.titles().0; (l.len(), cx.undo.pushed()) };
        if let Some(t) = &self.kept.2 && self.kept.1 == pushed && n < self.kept.0 && !cx.undo.busy() {
            let name = t.trim_end_matches(" (it stays as it is)");
            kit::toast::info(cx.ctx, format!("Undo leaves {name} as it is. Change it in its room. Undo again takes back what was done before it."));
        }
        let top = cx.undo.next_undo().filter(|t| self.stays.iter().any(|s| s == t)).map(str::to_string);
        self.kept = (n, pushed, top);
    }
}
/// It cannot be put back exactly. The step stands in the list all the same, or Undo would take back what was done before it.
fn stays(what: &str) -> Step { Step { title: format!("{what} (it stays as it is)"), back: vec![], again: vec![] } }
/// After "one step up" the room says a lower number (or a higher one after "down"): the level it showed before was not the
/// one its volume device had. To set it now could make the room much louder than it was, so Undo goes one step back.
fn other_level(step: &Step, v: &Value) -> Option<Call> {
    let (did, back) = (step.again.first()?, step.back.first()?);
    if did.op != "volume" || back.op != "volume" { return None }
    let up = match did.args["step"].as_str()? { "up" => true, "down" => false, _ => return None };
    let (was, now) = (back.args["level"].as_i64()?, v["state"]["volume"].as_i64().filter(|n| *n >= 0)?);
    (now != was && (now < was) == up).then(|| Call::new("navigator", "volume", json!({ "room": did.args["room"], "step": if up { "down" } else { "up" } })))
}
/// The way back an op names in its answer: `"undo": [{ area?, op, args }]`.
fn way_back_in(v: &Value, area: &str) -> Vec<Call> { v["undo"].as_array().into_iter().flatten().filter_map(|u| Some(Call::new(u["area"].as_str().unwrap_or(area), u["op"].as_str()?, u["args"].clone()))).collect() }
/// The call that sets the thermostat field a `climate` op touched back to what the room shows now. `None` when the
/// value is unknown; the op's own answer (which read the thermostat before it moved) replaces this when it comes.
fn climate_back(t: &crate::live::Climate, args: &Value) -> Option<Call> {
    let call = |field: &str, v: Value| { let mut a = json!({ "id": t.id }); a[field] = v; Call::new("navigator", "climate", a) };
    if let Some(nudge) = args["nudge"].as_str() {
        return match nudge {
            "heat_up" | "heat_down" => Some(call("heat_setpoint", json!(t.heat_setpoint?))),
            "cool_up" | "cool_down" => Some(call("cool_setpoint", json!(t.cool_setpoint?))),
            _ => None,
        };
    }
    if args["heat_setpoint"].is_number() { return Some(call("heat_setpoint", json!(t.heat_setpoint?))) }
    if args["cool_setpoint"].is_number() { return Some(call("cool_setpoint", json!(t.cool_setpoint?))) }
    if args["single_setpoint"].is_number() { return Some(call("single_setpoint", json!(t.single_setpoint?))) }
    for (key, now) in [("hvac_mode", &t.hvac_mode), ("fan_mode", &t.fan_mode), ("hold_mode", &t.hold_mode)] {
        if args[key].is_string() { return (!now.is_empty()).then(|| call(key, json!(now))) }
    }
    None
}
/// How a shade gets back to its place: the level it had, or the end it stood at.
fn shade_back(o: &crate::live::Other) -> Option<Value> {
    let v = o.level?;
    if o.can.level { return Some(json!({ "id": o.id, "level": v.round() as i64 })) }
    let to = if v <= o.can.low { "close" } else if v >= o.can.high.max(1.0) { "open" } else { return None };
    Some(json!({ "id": o.id, "move": to }))
}

impl Area for Navigator {
    fn key(&self) -> &'static str { "navigator" }
    fn name(&self) -> &'static str { "Navigator" }
    fn icon(&self) -> Icon { Icon::AreaNavigator }
    fn order(&self) -> i32 { 35 }

    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.finish(cx);
        self.left_alone(cx);
        // Back from another page: a source may be connected or a menu changed there.
        let pass = ui.ctx().cumulative_pass_nr();
        if self.drawn != 0 && pass > self.drawn + 1 { cx.ops.refresh("navigator/sources"); cx.ops.refresh("navigator/settings") }
        (self.drawn, self.away) = (pass, false);
        self.fresh(cx);
        let read = cx.ops.read::<Rooms>("navigator", "rooms", json!({}));
        let Some(rooms) = read.show(ui, cx.ops, "Reading the rooms...") else { return };
        self.live.take(&rooms);
        let mut wants = Vec::new();
        if let Some(mut look) = self.camera.take() { let busy = self.jobs.running(|t| matches!(t, Todo::Camera { .. })); if look.show(ui.ctx(), cx, busy, &mut wants) { self.camera = Some(look) } }
        let busy = self.jobs.running(|t| matches!(t, Todo::Agents { .. }));
        self.windows.show(cx, &self.live, &mut self.view, busy, &mut wants);
        let hide = cx.settings.flag("navigator.no_remote");
        let all = ui.available_rect_before_wrap();
        let (left, main, right) = if !hide && self.touch.large() && touch::picked(cx) { (egui::Rect::NOTHING, egui::Rect::NOTHING, Some(all)) }
            else if hide { let [l, m] = split::columns(ui, "navigator", [Size::Fixed(270.0, 180.0), Size::Rest(380.0)]); (l, m, None) }
            else if touch::picked(cx) {
                // Large enough to read: beside the room where the window is wide, else in its place.
                if ui.available_width() >= TOUCH_BESIDE { let [l, m, r] = split::columns(ui, "navigator touch", [Size::Fixed(270.0, 180.0), Size::Rest(380.0), Size::Fixed(780.0, 560.0)]); (l, m, Some(r)) }
                else { let [l, r] = split::columns(ui, "navigator", [Size::Fixed(270.0, 180.0), Size::Rest(380.0)]); (l, egui::Rect::NOTHING, Some(r)) }
            }
            else { let [l, m, r] = split::columns(ui, "navigator3", [Size::Fixed(270.0, 180.0), Size::Rest(380.0), Size::Fixed(330.0, 300.0)]); (l, m, Some(r)) };
        if left.is_positive() { pane(ui, left, |ui| self.left(ui, cx)) }
        let id = self.room();
        if main.is_positive() { pane(ui, main, |ui| {
            let Some(id) = id else {
                let aimed = self.aimed.and_then(|a| self.live.room(a));
                controls::pane_title(ui, "Whole house", |ui| {
                    if hide && controls::button(ui, Icon::Remote, "Remote").on_hover_text(REMOTE_KEY).clicked() { cx.settings.set("navigator.no_remote", false) }
                if hide { ui.add_space(8.0) }
                    match aimed {
                        Some(r) => if controls::button(ui, Icon::Open, &format!("Open {}", r.name)).clicked() { wants.push(Want::Open(r.id)) },
                        None => { controls::hint(ui, "Click a room to aim the remote, double-click to open it"); }
                    }
                });
                self.view.house(ui, &self.live, &mut wants);
                return;
            };
            let r = self.live.room(id).unwrap();
            let busy = |on: i64| self.jobs.running(|t| matches!(t, Todo::Do { on: o, .. } if *o == on));
            controls::pane_title(ui, &r.name, |ui| {
                if hide && controls::button(ui, Icon::Remote, "Remote").on_hover_text(REMOTE_KEY).clicked() { cx.settings.set("navigator.no_remote", false) }
                if hide { ui.add_space(8.0) }
                if controls::icon_button(ui, Icon::AreaSystem, "Show in System Design").clicked() { wants.push(Want::System(id)) }
                if controls::icon_button(ui, Icon::Star, "Favorites of this room, and how a customer sets one").clicked() { wants.push(Want::Window(Which::Favorites(id))) }
                controls::hint(ui, &r.place.join(" / "));
            });
            tabs(ui, "navigator", &mut self.tab, &[(Tab::Now, "Control"), (Tab::Menus, "Menus")]);
            match self.tab {
                Tab::Now => {
                    let s = cx.ops.read::<Sources>("navigator", "sources", json!({ "room": id }));
                    // The way sound and picture take, read once for what plays now.
                    let on = r.av.playing().map(|_| (id, [r.av.selected, r.av.video, r.av.audio]));
                    if on.is_some() && self.path != on { self.path = on; cx.ops.refresh("media/now") }
                    let path = on.and_then(|_| cx.ops.read::<room::Path>("media", "now", json!({ "id": id })).value);
                    // The room says itself when it goes to another station.
                    self.tells = path.as_ref().and_then(|p| p.media_variable).map(|v| (id, v));
                    let library = s.value.as_ref().filter(|s| !(s.watch.is_empty() && s.listen.is_empty())).and_then(|_| cx.ops.read::<room::Library>("media", "library", json!({ "room": id })).value);
                    let net = if r.others.iter().any(|o| o.silent()) { reach::Reach::read(cx.ops) } else { reach::Reach::default() };
                    self.view.room(ui, &self.live, r, room::Around { sources: &s, path: path.as_deref(), library: library.as_deref(), net: &net, ops: cx.ops, busy: &busy }, &mut wants);
                }
                Tab::Menus => {
                    let busy = self.jobs.running(|t| matches!(t, Todo::Menu(_) | Todo::Make(_) | Todo::Setting { .. } | Todo::Apply(_) | Todo::Eq { .. }));
                    self.menus.show(ui, id, &self.live, cx.ops, busy, &mut wants)
                }
            }
        }) }
        if let Some(rect) = right {
            pane(ui, rect, |ui| {
                let id = id.or(self.worked());
                let sources = id.and_then(|id| cx.ops.read::<Sources>("navigator", "sources", json!({ "room": id })).value);
                let was = touch::picked(cx);
                if touch::choice(ui, cx) && was { self.touch.leave(cx, &mut wants) }
                if touch::picked(cx) { let busy = self.jobs.running(|t| matches!(t, Todo::Agents { .. })); return self.touch.show(ui, &self.live, id, sources.as_ref(), cx, busy, &mut wants) }
                let keys = cx.ops.read::<remote::Keys>("navigator", "keys", json!({}));
                self.remote.show(ui, &self.live, id, sources.as_ref(), keys, cx, &mut wants);
            });
        }
        for w in wants { self.act(w, cx) }
        if let Some((q, _)) = Ask::show(&mut self.ask, ui.ctx()) {
            match q {
                Question::Do(w) => self.act(*w, cx),
                Question::Apply(a) => {
                    let mut args = json!({ "from": a.from, "to": a.to });
                    if let Some(m) = &a.menus { args["menus"] = json!(m) }
                    let job = cx.run("navigator", "menu_apply", args);
                    self.jobs.start(Todo::Apply(a), job);
                }
            }
        }
    }

    /// The page was left: the touch screen lets go of what it holds, and what it reads ends.
    fn over(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if self.drawn == 0 || self.away || ctx.cumulative_pass_nr() == self.drawn || !touch::picked(cx) { return }
        self.away = true;
        let mut wants = Vec::new();
        self.touch.leave(cx, &mut wants);
        for w in wants { self.act(w, cx) }
    }

    fn commands(&self, cx: &Cx) -> Vec<Command> {
        let playing = self.worked().and_then(|r| self.live.room(r)).is_some_and(|r| r.av.playing().is_some());
        vec![
            Command::new("navigator.remote", "Remote", Icon::Remote).menu("View").key(Modifiers::NONE, Key::F8).checked(!cx.settings.flag("navigator.no_remote")),
            Command::new("navigator.touchscreen", "Touchscreen", Icon::Touchscreen).menu("View").checked(!cx.settings.flag("navigator.no_remote") && touch::picked(cx)),
            Command::new("navigator.room_off", "Turn the Room Off", Icon::Power).menu("Edit").only_if(playing, "Select a room that plays something first"),
        ]
    }
    fn run(&mut self, id: &str, cx: &mut Cx) {
        match id {
            "navigator.remote" => { let now = cx.settings.flag("navigator.no_remote"); cx.settings.set("navigator.no_remote", !now) }
            "navigator.touchscreen" => { cx.settings.set("navigator.no_remote", false); touch::pick(cx) }
            "navigator.room_off" => if let Some(w) = self.worked().and_then(|r| self.live.room(r)).map(room::turn_off) { self.act(w, cx) },
            _ => {}
        }
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::OpenItem { area: "navigator", .. }) }
    fn receive(&mut self, m: Msg, cx: &mut Cx) {
        let Msg::OpenItem { id, .. } = m else { return };
        // A device opens its room.
        let room = self.live.now.rooms.iter().find(|r| r.id == id || r.lights.iter().any(|d| d.id == id) || r.climate.iter().any(|d| d.id == id) || r.fans.iter().any(|d| d.id == id) || r.others.iter().any(|d| d.id == id)).map(|r| r.id);
        match room { Some(r) => { self.aimed = None; self.tree.select(r) } None if !self.live.ready() => self.tree.select(id), None => kit::toast::info(cx.ctx, "That is not in a room") }
    }
    fn events(&self) -> &'static [&'static str] { &["OnVariableChanged", "OnItem", "OnBindingAdded", "OnBindingRemoved", "OnDeviceDataChanged", "OnMediaSession"] }
    fn on_event(&mut self, e: &LiveEvent, cx: &mut Cx) {
        if e.name.starts_with("OnMediaSession") { return cx.ops.refresh("agents/media_sessions") }
        let number = |k: &str| e.data[k].as_i64().or_else(|| e.data[k].as_str()?.trim().parse().ok());
        if e.name == "OnVariableChanged" && self.tells.is_some_and(|(r, v)| number("iddevice") == Some(r) && number("idvariable") == Some(v)) { self.path = None }
        if self.live.event(e) { self.stale = Some(Instant::now()) }
    }
}

/// What to say beside a room in the list, from the most telling to the shortest: what plays (by name, then only that
/// something plays), how many lights are on, and what is open (by name, then only how many).
fn hints(r: &crate::live::Room, plays: Option<String>) -> Vec<String> {
    let open: Vec<String> = r.others.iter().filter(|o| o.open_now()).map(|o| format!("{} {}", o.name, o.says().0.to_lowercase())).collect();
    let plain = r.others.iter().filter(|o| o.open_now()).all(|o| matches!(o.says().0.as_str(), "Open" | "Unlocked"));
    let many = match open.len() { 0 => None, 1 => Some(open[0].clone()), n => Some(format!("{n} {}", if plain { "open" } else { "to check" })) };
    let few = match open.len() { 0 => None, n => Some(format!("{n} {}", if plain { "open" } else { "to check" })) };
    let lights = match r.lights_on() { 0 => None, n => Some(format!("{n} on")) };
    let hidden = r.hidden.then(|| "hidden".to_string());
    let on = plays.as_ref().map(|_| "playing".to_string());
    let say = |parts: [&Option<String>; 4]| parts.into_iter().flatten().cloned().collect::<Vec<_>>().join(", ");
    let all = (!open.is_empty()).then(|| open.join(", "));
    let mut out = vec![say([&hidden, &plays, &lights, &all]), say([&hidden, &plays, &lights, &many]), say([&hidden, &plays, &lights, &few]), say([&hidden, &on, &lights, &few]), say([&None, &on, &lights, &few]), say([&None, &on, &lights, &None])];
    out.retain(|s| !s.is_empty());
    out.dedup();
    out
}
/// The first of them that is not wider than `fit`, else the shortest: a hint that does not fit is not drawn at all.
fn fitting(hints: Vec<String>, fit: f32, wide: &dyn Fn(&str) -> f32) -> String {
    let last = hints.last().cloned().unwrap_or_default();
    hints.into_iter().find(|h| wide(h) <= fit).unwrap_or(last)
}

/// A read that failed inside a card: one line and a button.
fn trouble(ui: &mut Ui, text: &str) -> bool { states::note(ui, Icon::Warning, text); controls::button(ui, Icon::Refresh, "Try again").clicked() }
type Said<'a> = &'a Arc<Sources>;

#[cfg(test)]
mod tests {
    use super::{fitting, hints};
    use crate::live::{Light, Other, Room, Words};

    #[test]
    fn a_busy_room_keeps_a_hint_that_fits() {
        let relay = |name: &str| Other { name: name.into(), kind: "relay".into(), closed: Some(false), words: Words { open: "Open".into(), closed: "Closed".into(), tells: "open".into(), way_in: true, ..Words::default() }, ..Other::default() };
        let lights = (0..3).map(|i| Light { id: i, on: Some(true), ..Light::default() }).collect();
        let r = Room { name: "Living Room".into(), lights, others: vec![relay("Garage Door"), relay("Side Gate")], ..Room::default() };
        let all = hints(&r, Some("Movie Player".into()));
        assert_eq!(all.first().unwrap(), "Movie Player, 3 on, Garage Door open, Side Gate open");
        assert_eq!(all.last().unwrap(), "playing, 3 on");
        // Six a letter: the long one does not fit beside the name, a shorter one does. Before, the row said nothing.
        let wide = |s: &str| s.len() as f32 * 6.0;
        assert_eq!(fitting(all.clone(), 400.0, &wide), "Movie Player, 3 on, Garage Door open, Side Gate open");
        assert_eq!(fitting(all.clone(), 170.0, &wide), "Movie Player, 3 on, 2 open");
        assert_eq!(fitting(all.clone(), 130.0, &wide), "playing, 3 on, 2 open");
        assert_eq!(fitting(all, 20.0, &wide), "playing, 3 on", "never nothing");
        // A quiet room says nothing, and one thing is said by its name.
        assert!(hints(&Room::default(), None).is_empty());
        let one = Room { others: vec![relay("Garage Door")], ..Room::default() };
        assert_eq!(hints(&one, None), ["Garage Door open", "1 open"]);
    }
}
