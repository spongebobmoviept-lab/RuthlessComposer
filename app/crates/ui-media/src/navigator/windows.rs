//! Two windows a room opens: what plays in it and in the house (the entries Now Playing and Sessions of the Listen menu),
//! and the favorites, with how a customer sets one.
use super::Want;
use super::room::View;
use crate::live::{Live, Room};
use area::{Cx, Value, json};
use c4_area_agents::extra::FAVORITES as EXPERIENCES;
use egui::{Align, Layout, RichText, Ui};
use kit::controls::{self, Tone};
use kit::{Icon, colors, dialog, menu, states};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Which { /** What plays in this room. */ Playing(i64), /** Everything that plays in the house; the room it was opened from. */ Sessions(i64), Favorites(i64) }

#[derive(Default)]
pub struct Windows { open: Option<Which>, /** The groups that are ticked for "Put on every room". */ picked: BTreeSet<&'static str> }

fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map_or(&[], |a| a) }
fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("").trim() }
fn i(v: &Value, k: &str) -> i64 { v[k].as_i64().unwrap_or(0) }
/// The slider of a session among those of the rooms and lights: no item of a project has such a number.
fn slot(session: i64) -> i64 { -1_000_000_000 - session }
fn agents(op: &'static str, args: Value, said: String, title: String) -> Want { Want::Agents { op, args, said, title } }

impl Windows {
    pub fn show(&mut self, cx: &mut Cx, live: &Live, view: &mut View, busy: bool, wants: &mut Vec<Want>) {
        let Some(which) = self.open else { return };
        let (Which::Playing(id) | Which::Sessions(id) | Which::Favorites(id)) = which;
        let Some(room) = live.room(id) else { self.open = None; return };
        let title = match which { Which::Playing(_) => format!("Now Playing in {}", room.name), Which::Sessions(_) => "Sessions: what plays in the house".to_string(), Which::Favorites(_) => format!("Favorites of {}", room.name) };
        let (mut close, mut turn) = (false, None);
        let ctx = cx.ctx.clone();
        let open = dialog::show(&ctx, &title, 600.0, |ui| {
            let locked = crate::look_only(cx.ops);
            if locked { states::note(ui, Icon::Lock, crate::LOOK_ONLY) }
            let busy = busy || locked;
            match which {
            Which::Favorites(_) => self.favorites(ui, cx, room, busy, wants),
            _ => playing(ui, cx, live, view, room, which, busy, wants),
        } }, |ui| {
            close = controls::button(ui, Icon::None, "Close").clicked();
            match which {
                Which::Playing(r) => if controls::button(ui, Icon::Speaker, "All sessions").on_hover_text("Everything that plays in the house").clicked() { turn = Some(Which::Sessions(r)) },
                Which::Sessions(r) => if controls::button(ui, Icon::Music, &format!("Only {}", room.name)).clicked() { turn = Some(Which::Playing(r)) },
                Which::Favorites(_) => {}
            }
        });
        if let Some(t) = turn { self.open = Some(t) } else if !open || close { self.open = None }
    }
    pub fn open(&mut self, w: Which) { self.open = Some(w) }

    fn favorites(&mut self, ui: &mut Ui, cx: &mut Cx, room: &Room, busy: bool, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Value>("navigator", "favorites", json!({ "room": room.id }));
        controls::heading(ui, "What the screens show first in this room");
        match (&read.value, &read.error) {
            (Some(v), _) if v["known"] == false => states::note(ui, Icon::Warning, "The controller answered in a form this program does not know yet. Look at a touch screen for them."),
            (Some(v), _) => {
                let all = list(v, "favorites");
                if all.is_empty() { controls::hint(ui, "Nobody has picked anything here, so the screens show their standard icons."); }
                ui.horizontal_wrapped(|ui| for f in all { Icon::Star.show(ui); ui.label(s(f, "name")).on_hover_text(s(f, "path")); ui.add_space(8.0) });
                controls::hint(ui, "This is what the user all screens share has picked. Somebody who signed in to the app has favorites of their own.");
            }
            (None, Some(e)) if !read.busy => if super::trouble(ui, &e.message) { cx.ops.refresh("navigator/favorites") },
            _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the favorites...") }); }
        }
        controls::heading(ui, "Show the customer how");
        for (n, t) in HOW.iter().enumerate() { ui.add(egui::Label::new(format!("{}. {t}", n + 1)).wrap()); }
        // The usual reason why holding an icon does nothing.
        let access = cx.ops.read::<Value>("agents", "access", json!({})).value;
        let lock = access.as_ref().filter(|a| a["active"] == true).and_then(|a| list(a, "locks").iter().find(|l| l["key"] == "favorites")).map(|l| s(l, "value").to_string()).filter(|l| l != "Unlocked");
        if let Some(now) = lock {
            states::note(ui, Icon::Lock, &format!("Customers cannot change favorites in this house: Favorites/Widgets is {} in the Access agent.", now.to_lowercase()));
            if controls::button_with(ui, Icon::Unlock, "Let them change favorites...", Tone::Normal, !busy, "Something is still being saved").clicked() {
                wants.push(Want::Sure { title: "Let customers change favorites?".into(), text: "Favorites/Widgets becomes Unlocked in the Access agent, for every screen of the house. Undo locks it again.".into(), yes: "Unlock".into(), then: Box::new(agents("access_set", json!({ "key": "favorites", "value": "Unlocked" }), "Customers can change favorites now".into(), "Favorites/Widgets in the Access agent".into())) })
            }
        }
        controls::heading(ui, "Or do it for them, in every room");
        controls::hint(ui, "The controller only takes these whole groups, and puts them on every room that has them. A single light, scene or channel can only be picked on a screen.");
        ui.horizontal_wrapped(|ui| for (k, t) in EXPERIENCES { if controls::chip(ui, t, self.picked.contains(k)).clicked() && !self.picked.remove(k) { self.picked.insert(k); } });
        let names: Vec<&str> = EXPERIENCES.iter().filter(|x| self.picked.contains(x.0)).map(|x| x.1).collect();
        let why = if busy { "Something is still being sent" } else { "Pick a group first" };
        if controls::button_with(ui, Icon::Add, "Put on every room...", Tone::Normal, !names.is_empty() && !busy, why).clicked() {
            let keys: Vec<&str> = EXPERIENCES.iter().filter(|x| self.picked.contains(x.0)).map(|x| x.0).collect();
            wants.push(Want::Sure { title: "Add these favorites to every room?".into(), text: format!("{}. It cannot be undone here; people can take an icon away on their screen.", names.join(", ")), yes: "Add".into(), then: Box::new(agents("favorites", json!({ "add": keys }), String::new(), "favorites of every room".into())) })
        }
    }
}

/// How it is done on a touch screen and in the app (written down by dealers for OS 3).
const HOW: &[&str] = &[
    "Open the room, on a touch screen or in the Control4 app.",
    "Find the thing: a light, a scene, a station, or a whole menu like Lighting.",
    "Press and hold it for about 2 seconds, until a small menu comes.",
    "Choose \"Add to Favorites\". It now stands on the first page of the room.",
    "To change their order, press and hold a favorite and move it. In the app, tap the check mark at the top right, or it is not kept.",
];

/// The sessions of the controller, each with its volume and its rooms.
#[allow(clippy::too_many_arguments)]
fn playing(ui: &mut Ui, cx: &mut Cx, live: &Live, view: &mut View, room: &Room, which: Which, busy: bool, wants: &mut Vec<Want>) {
    let here = matches!(which, Which::Playing(_));
    let read = cx.ops.read::<Value>("agents", "media_sessions", json!({}));
    if read.value.is_none() && !read.busy && read.error.as_ref().is_some_and(|e| e.code == "not_found") {
        let text = "The Media Sessions agent tells what plays where, and lets a room join. This project does not have it.";
        if let Some(0) = states::offer(ui, Icon::Music, "Media Sessions is missing", text, &[(Icon::Add, "Add the agent")]) && !busy {
            wants.push(agents("agent_add", json!({ "name": "Media Sessions", "file": "control4_agent_media_sessions.c4i" }), "Media Sessions was added".into(), "adding the agent Media Sessions".into()))
        }
        return;
    }
    let Some(v) = read.show(ui, cx.ops, "Reading what plays...") else { return };
    if v["seen"] == false { return states::note(ui, Icon::Lock, "What plays cannot be read while this system is marked look only.") }
    let in_room = |x: &&Value| list(x, "rooms").iter().any(|r| i(r, "id") == room.id);
    let all: Vec<&Value> = list(&v, "sessions").iter().filter(|x| !here || in_room(x)).collect();
    if all.is_empty() {
        // The room can say it is on before the controller counts it as something that plays.
        let text = match (here, room.av.playing()) { (true, Some(d)) => format!("{} is on in {}, and gives the controller nothing to share with other rooms.", live.name(d), room.name), (true, None) => format!("Pick a source, a channel or a station in {}, then it stands here.", room.name), (false, _) => "Start something in a room, then it stands here with its rooms.".into() };
        states::empty(ui, Icon::Music, if here { "Nothing plays here" } else { "Nothing plays in the house" }, &text);
    }
    for x in all { session(ui, live, view, x, i(&v, "limit"), busy, cx, wants); ui.add_space(6.0) }
}

#[allow(clippy::too_many_arguments)]
fn session(ui: &mut Ui, live: &Live, view: &mut View, x: &Value, top: i64, busy: bool, cx: &mut Cx, wants: &mut Vec<Want>) {
    let (id, c, rooms) = (i(x, "id"), colors(), list(x, "rooms"));
    let title = [s(x, "title"), s(x, "device")].into_iter().find(|t| !t.is_empty()).unwrap_or("Something");
    let set = |mut a: Value, said: String, what: String| { a["session_id"] = json!(id); agents("session_set", a, said, what) };
    ui.push_id(id, |ui| controls::card(ui, "", |ui| {
        ui.horizontal(|ui| {
            Icon::Music.show(ui);
            ui.label(RichText::new(title).strong().color(c.strong));
            let from: Vec<&str> = [s(x, "artist"), s(x, "device")].into_iter().filter(|t| !t.is_empty() && *t != title).collect();
            controls::hint(ui, &from.join(", "));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if controls::button_with(ui, Icon::Power, "Turn off...", Tone::Quiet, !busy, "The last change is still on its way").clicked() {
                    let where_: Vec<&str> = rooms.iter().map(|r| s(r, "name")).collect();
                    wants.push(Want::Sure { title: format!("Turn {title} off?"), text: format!("It stops now in {}. Undo cannot start it again.", where_.join(", ")), yes: "Turn off".into(), then: Box::new(agents("sessions_off", json!({ "session_id": id }), format!("{title} is off"), format!("{title}, turned off"))) })
                }
                if busy { states::busy(ui) }
            });
        });
        if rooms.len() > 1 {
            controls::row(ui, "All rooms", |ui| sound(ui, view, x, slot(id), "all rooms", top, |a, said| wants.push(set(a, said, format!("the sound of {title}")))));
        }
        for r in rooms {
            let (room, name) = (i(r, "id"), s(r, "name"));
            controls::row(ui, name, |ui| {
                sound(ui, view, r, -room, name, 100, |a, _| wants.push(match (a.get("volume"), a.get("step"), a.get("muted")) {
                    (Some(v), ..) => Want::Do { op: "volume", args: json!({ "room": room, "level": v }), on: -room, done: String::new() },
                    (_, Some(d), _) => Want::Do { op: "volume", args: json!({ "room": room, "step": d }), on: -room, done: String::new() },
                    (.., on) => Want::Do { op: "mute", args: json!({ "room": room, "on": on }), on: -room, done: String::new() },
                }));
                let last = rooms.len() == 1;
                let b = ui.add_enabled_ui(!last && !busy, |ui| controls::icon_button(ui, Icon::Close, &format!("Take {name} away"))).inner;
                if last { b.on_disabled_hover_text("The last room. Turn it off instead"); } else if b.clicked() { wants.push(set(json!({ "room_id": room, "plays": false }), format!("{name} is off"), format!("{name} in what plays"))) }
            });
        }
        let more = list(x, "more");
        let join = |r: i64, name: &str| set(json!({ "room_id": r, "plays": true }), format!("{name} plays along"), format!("{name} in what plays"));
        ui.horizontal_wrapped(|ui| {
            if !more.is_empty() {
                ui.add_enabled_ui(!busy, |ui| menu::button(ui, Icon::Add, "Add a room", |ui| for r in more { if menu::item(ui, Icon::Room, s(r, "name"), "").clicked() { wants.push(join(i(r, "id"), s(r, "name"))) } }));
            }
            // OS 3 gives an empty list for a while after something starts: say so, and do not stop there.
            let rest: Vec<&Room> = live.now.rooms.iter().filter(|r| !rooms.iter().chain(more).any(|x| i(x, "id") == r.id)).collect();
            if more.is_empty() {
                controls::hint(ui, "The controller names no other room that can join. Just after the start it needs a moment for that.");
                if controls::button(ui, Icon::Refresh, "Ask again").clicked() { cx.ops.refresh("agents/media_sessions") }
            }
            if !rest.is_empty() {
                ui.add_enabled_ui(!busy, |ui| menu::button(ui, Icon::Room, "Try another room...", |ui| for r in rest { if menu::item(ui, Icon::Room, &r.name, "").clicked() {
                    wants.push(Want::Sure { title: format!("Let {} play along?", r.name), text: format!("The controller does not name {} as a room that can join. If it cannot, this says so and nothing changes.", r.name), yes: "Try it".into(), then: Box::new(join(r.id, &r.name)) })
                } }));
            }
        });
    }));
}

/// Mute and volume, as far as the devices can. `go` gets `{ volume }`, `{ step }` or `{ muted }` and what to say.
fn sound(ui: &mut Ui, view: &mut View, x: &Value, slot: i64, who: &str, top: i64, mut go: impl FnMut(Value, String)) {
    if let Some(on) = x["muted"].as_bool() && controls::icon_toggle(ui, if on { Icon::Mute } else { Icon::Speaker }, &format!("{} {who}", if on { "Unmute" } else { "Mute" }), on).clicked() { go(json!({ "muted": !on }), if on { "Sound is on" } else { "Muted" }.into()) }
    match (x["takes_number"] == true, x["volume"].as_i64()) {
        (true, Some(v)) => {
            if let Some(v) = view.slider(ui, slot, &format!("Volume of {who}"), v as f32, 180.0, top.max(1) as f32) { go(json!({ "volume": v }), "Volume set".into()) }
            controls::hint(ui, &kit::say::volume(view.at(slot, v as f32) as i64)).on_hover_text(if top < 100 { format!("This slider ends at {top}%: that is the limit in the Media Sessions agent") } else { String::new() });
        }
        (number, _) => {
            if controls::icon_button(ui, Icon::Remove, &format!("{who}: quieter")).clicked() { go(json!({ "step": "down" }), String::new()) }
            if controls::icon_button(ui, Icon::Add, &format!("{who}: louder")).clicked() { go(json!({ "step": "up" }), String::new()) }
            if number { controls::hint(ui, "No volume reported yet"); }
        }
    }
}
