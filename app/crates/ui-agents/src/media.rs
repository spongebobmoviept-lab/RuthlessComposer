//! Media Scenes: rooms that play the same, and what each of them shares with the others.
use crate::parts::{Side, Want, Words, copy, delete, helped, value_of, whole};
use crate::work::{Plan, Then, Work, b, i, list, s};
use area::{Cx, Value, json};
use egui::Ui;
use kit::pickers::{Item, pick};
use kit::props::Kind;
use kit::{Icon, Prop, controls, pane, say, states};

const LINKS: [(&str, &str); 4] = [("source", "Source Selection"), ("volume", "Volume"), ("mute", "Mute"), ("off", "Room Off")];
#[derive(Default)]
pub struct Media { side: Side }

impl Media {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { self.side.made = Some(i(&v, "id")) }
        let Some(all) = cx.ops.read::<Value>("agents", "media_scenes", json!({})).show(ui, cx.ops, "Reading the media scenes...") else { return };
        let rows = list(&all, "scenes");
        let [left, main] = Side::panes(ui, "agents.media_scenes");
        let w = Words { icon: Icon::Music, one: "media scene", second: "Now", copies: true, own: &[1000, 2000] };
        let mut want = pane(ui, left, |ui| self.side.left(ui, cx, &w, agent, rows, |x| if b(x, "on") { "On" } else { "Off" }.into(), |x| b(x, "on")));
        pane(ui, main, |ui| match self.side.one(rows) {
            None => states::empty(ui, Icon::Music, "No media scenes yet", "A media scene keeps rooms together: what is chosen in one of them plays in all."),
            Some(x) => { let t = self.side.title(ui, cx, agent, x); if t != Want::Nothing { want = t } self.form(ui, cx, work, &all, x) }
        });
        match want {
            Want::Add => work.name("Add a media scene", "", "Add", "name", Plan::new("media_scene_save", json!({}), "Added {}. Now choose its rooms").then(Then::ShowRow)),
            Want::Copy(id) => copy(work, rows, id, "media_scene_save", json!({}), 26),
            Want::Delete(id) => if let Some(x) = rows.iter().find(|x| i(x, "id") == id) { delete(work, agent, x, "The scene goes. Its rooms play on, each for itself.", "media_scene_remove", json!({ "id": id })) },
            Want::Nothing => {}
        }
    }
    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, x: &Value) {
        let (id, name, rooms) = (i(x, "id"), s(x, "name"), list(x, "rooms"));
        let save = |k: &str, v: Value| { let mut p = json!({ "id": id }); p[k] = v; Plan::new("media_scene_save", p, format!("{name} saved")) };
        let one = b(x, "one_volume");
        controls::toolbar(ui, |ui| {
            let on = b(x, "on");
            let run = |on: bool| Plan::new("media_scene_run", json!({ "id": id, "on": on }), format!("{name} is {}", if on { "on" } else { "off" }));
            if controls::button_with(ui, Icon::Play, "Activate", controls::Tone::Normal, !on && !rooms.is_empty(), if on { "It is on already" } else { "Choose its rooms first" }).on_hover_text("Starts it in the real rooms now").clicked() { work.go(cx, run(true)) }
            if controls::button_with(ui, Icon::Stop, "Deactivate", controls::Tone::Normal, on && !b(x, "always_on"), if on { "It is always on" } else { "It is off already" }).clicked() { work.go(cx, run(false)) }
            if one && on {
                ui.separator();
                controls::hint(ui, "Volume now");
                if let Some(t) = controls::typed(ui, "Volume now", &say::volume(i(x, "volume_now")), "", 54.0) { match t.trim().trim_end_matches('%').trim().parse::<i64>() { Ok(v) if (0..=100).contains(&v) => work.go(cx, Plan::new("media_scene_run", json!({ "id": id, "volume": v }), format!("{name} at {}", say::volume(v)))), _ => crate::parts::wrong(cx.ctx, "A volume goes from 0 to 100.") } }
            }
            if work.any() { states::busy(ui) }
        });
        let mut p = vec![Prop::new("name", "Name", name, Kind::Text), helped(Prop::new("always_on", "Scene Always Active", b(x, "always_on").to_string(), Kind::Bool), "The rooms stay together, nobody has to switch the scene on"), helped(Prop::new("one_volume", "Discrete Volume", one.to_string(), Kind::Bool), "The scene has a volume of its own. The rooms do not start at one of theirs then")];
        if one { p.push(Prop::new("volume", "Initial Volume", i(x, "volume").to_string(), whole(0, 100)).unit("%")) }
        // One room of the list changes, the others go along as they are.
        let with = |room: i64, k: &str, v: Value| rooms.iter().map(|r| { let mut r = r.clone(); if i(&r, "id") == room { r[k] = v.clone() } r }).collect::<Vec<_>>();
        kit::scroll(ui, "media scene", |ui| controls::padded(ui, |ui| {
            if let Some(c) = self.side.grid.show(ui, "media scene", &p) {
                if c.key == "name" && c.value.chars().count() > 26 { crate::parts::wrong(cx.ctx, "The name of a media scene has at most 26 letters.") } else { work.go(cx, save(&c.key, value_of(&p, &c))) }
            }
            ui.add_space(12.0);
            controls::heading(ui, "Rooms");
            kit::scroll::across(ui, "rooms across", |ui| egui::Grid::new("rooms").spacing([18.0, 4.0]).show(ui, |ui| {
                if !rooms.is_empty() { controls::hint(ui, "Room"); for (_, t) in LINKS { controls::hint(ui, t); } if !one { controls::hint(ui, "Initial Volume"); } ui.end_row(); }
                for r in rooms {
                    let (room, n) = (i(r, "id"), s(r, "name"));
                    ui.horizontal(|ui| { Icon::Speaker.show(ui); ui.label(n); });
                    for (k, t) in LINKS { let mut on = b(r, k); if controls::switch_named(ui, &mut on, "", &format!("{t} in {n}")).changed() { work.go(cx, save("rooms", json!(with(room, k, json!(on))))) } }
                    if !one {
                        let now = r["start_volume"].as_i64().map(say::volume).unwrap_or_default();
                        if let Some(t) = controls::typed(ui, &format!("Initial Volume in {n}"), &now, "As it is", 70.0) {
                            let v = t.trim().trim_end_matches('%').trim();
                            match v.parse::<i64>() { _ if v.is_empty() => work.go(cx, save("rooms", json!(with(room, "start_volume", Value::Null)))), Ok(v) if (0..=100).contains(&v) => work.go(cx, save("rooms", json!(with(room, "start_volume", json!(v))))), _ => crate::parts::wrong(cx.ctx, "A volume goes from 0 to 100. Leave it empty for as loud as the room is.") }
                        }
                    }
                    if controls::icon_button(ui, Icon::Close, &format!("Take {n} out")).clicked() { work.go(cx, save("rooms", json!(rooms.iter().filter(|r| i(r, "id") != room).collect::<Vec<_>>()))) }
                    ui.end_row();
                }
            }));
            let free: Vec<Item> = list(all, "rooms").iter().filter(|r| !rooms.iter().any(|x| x["id"] == r["id"])).map(|r| Item::new(i(r, "id"), s(r, "name"), "", Icon::Room)).collect();
            let mut new = None;
            if !free.is_empty() && pick(ui, "Add a room", &mut new, &free, "Add a room", 262.0) && let Some(n) = new { let mut all = rooms.to_vec(); all.push(json!({ "id": n })); work.go(cx, save("rooms", json!(all))) }
            self.side.does(ui, cx, x, &[(1000, "Scene Activated"), (2000, "Scene Deactivated")], "No script switches this scene yet.");
        }));
    }
}
