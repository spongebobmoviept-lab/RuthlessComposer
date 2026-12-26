//! Wake/Sleep: one page per room, with the time, the days, and what comes up with it.
use crate::parts::{Choose, Side, Want, Words, days_line, days_text, delete, helped, options, value_of, whole};
use crate::work::{Plan, Then, Work, b, i, list, s};
use area::{Cx, Value, json};
use egui::Ui;
use kit::pickers::{Item, parse_time};
use kit::when::clock as show_time;
use kit::props::Kind;
use kit::{Icon, Prop, controls, pane, states};

#[derive(Default)]
pub struct Wake { side: Side, add: Option<Choose> }
fn days(w: &Value) -> Vec<&str> { list(w, "days").iter().filter_map(Value::as_str).collect() }
/// `7:00 AM, weekdays`.
fn when(w: &Value) -> String { format!("{}, {}", at(w), days_text(&days(w))) }
/// `7:00 AM`.
fn at(w: &Value) -> String { show_time((i(w, "hour") * 60 + i(w, "minute")) as u32) }

impl Wake {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64) {
        if let Some(v) = work.take(Then::ShowRow) { self.side.made = Some(i(&v, "id")) }
        let Some(all) = cx.ops.read::<Value>("agents", "wakes", json!({})).show(ui, cx.ops, "Reading the rooms...") else { return };
        let rows = list(&all, "wakes");
        let [left, main] = Side::panes(ui, "agents.wakes");
        let w = Words { icon: Icon::Moon, one: "room", second: "Time", copies: false, own: &[0, 10_000] };
        let mut want = pane(ui, left, |ui| self.side.left(ui, cx, &w, agent, rows, |w| if b(w, "on") { when(w).into() } else { "Off".into() }, |w| b(w, "on")));
        pane(ui, main, |ui| match self.side.one(rows) {
            None => states::empty(ui, Icon::Moon, "No room wakes yet", "A room can wake at a time with its lights, music or TV and shades, and fall asleep again. People switch it on and off on their touch screen."),
            Some(w) => { let t = self.side.title(ui, cx, agent, w); if t != Want::Nothing { want = t } self.form(ui, cx, work, &all, w) }
        });
        match want {
            Want::Add => {
                let items = list(&all, "rooms").iter().filter(|r| !rows.iter().any(|w| i(w, "room_id") == i(r, "id"))).map(|r| Item::new(i(r, "id"), s(r, "name"), "", Icon::Room)).collect();
                self.add = Some(Choose { title: "Add a room", hint: "Choose a room", about: "A new one starts at 7:00 AM on weekdays with the lights, and is off until you switch it on.".into(), items, one: None });
            }
            Want::Delete(id) => if let Some(w) = rows.iter().find(|w| i(w, "id") == id) { delete(work, agent, w, "Everything set up for this room is lost, and what people set on their touch screen.", "wake_remove", json!({ "id": id })) },
            _ => {}
        }
        if let Some(room) = Choose::show(&mut self.add, cx) { work.go(cx, Plan::new("wake_save", json!({ "room_id": room }), "Room added. It is off until you switch it on").then(Then::ShowRow)) }
    }

    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, w: &Value) {
        let (id, room) = (i(w, "id"), s(w, "room"));
        let save = |v: Value| { let mut p = v; p["id"] = json!(id); Plan::new("wake_save", p, format!("{room} saved")) };
        controls::toolbar(ui, |ui| {
            let mut on = b(w, "on");
            if controls::switch_named(ui, &mut on, "Enabled", "Enabled").changed() { work.go(cx, Plan::new("wake_switch", json!({ "id": id, "on": on }), format!("{room} {}", if on { "wakes" } else { "is off" })).back(json!({ "id": id, "on": !on }))) }
            for (what, t, icon) in [("wake", format!("Execute Wake in {room}"), Icon::Sun), ("sleep", format!("Execute Sleep in {room}"), Icon::Moon)] {
                if controls::button(ui, icon, &t).on_hover_text("With the real lights and speakers of the room, now").clicked() { work.go(cx, Plan::new("wake_run", json!({ "id": id, "what": what }), t)) }
            }
            if work.busy("wake_save") { states::busy(ui) }
        });
        let source = format!("{}:{}", s(w, "media_type"), i(w, "source_id"));
        let mut ask = json!({ "room_id": w["room_id"] });
        if i(w, "source_id") != 0 { ask["source_id"] = w["source_id"].clone(); ask["type"] = w["media_type"].clone() }
        let can = cx.ops.read::<Value>("agents", "wake_choices", ask).value;
        let can = can.as_deref().unwrap_or(&Value::Null);
        // What is set stays in the list, also when the room does not have it any more.
        let pick = |k: &str, now: i64, all: &str| {
            let mut o = vec![("0".to_string(), all.to_string())];
            o.extend(list(can, k).iter().map(|x| (i(x, "id").to_string(), s(x, "name").to_string())));
            if !can.is_null() && !o.iter().any(|x| x.0 == now.to_string()) { o.push((now.to_string(), "Not in this room any more".into())) }
            options(o)
        };
        let mut sources = vec![(format!("{}:0", s(w, "media_type")), "None chosen".to_string())];
        sources.extend(list(can, "sources").iter().filter(|x| !b(w, "tv_only") || s(x, "type") == "watch").map(|x| (format!("{}:{}", s(x, "type"), i(x, "id")), format!("{} ({})", s(x, "name"), if s(x, "type") == "watch" { "watch" } else { "listen" }))));
        if !can.is_null() && !sources.iter().any(|x| x.0 == source) { sources.push((source.clone(), "Not in this room any more".into())) }
        let yes = |k: &str, t: &str, group: &str| Prop::new(k, t, b(w, k).to_string(), Kind::Bool).group(group);
        const SHOWN: &str = "On: people can change it on the touch screen of the room";
        let (lights, media, shades) = ("Lights", "Media", "Shades");
        let mut p = vec![
            helped(Prop::new("time", "Wake Time", at(w), Kind::Text), "People can set their own time on the touch screen"),
            helped(Prop::new("sleep_minutes", "Sleep Timer", i(w, "sleep_minutes").to_string(), whole(1, 60)).unit("min"), "The lights dim down in this time"),
            yes("lights_on", "Enabled", lights), helped(yes("lights_shown", "Visible", lights), SHOWN),
            Prop::new("light_id", "Light Selection", i(w, "light_id").to_string(), pick("lights", i(w, "light_id"), "All lights of the room")).group(lights),
            Prop::new("ramp_s", "Ramp Rate", i(w, "ramp_s").to_string(), whole(0, 600)).unit("s").group(lights),
            yes("media_on", "Enabled", media), helped(yes("media_shown", "Visible", media), SHOWN), yes("tv_only", "Use TV as the only media source", media),
            Prop::new("source", "Source", source, options(sources)).group(media),
        ];
        if !list(can, "items").is_empty() { p.push(Prop::new("item_id", "Channel or station", i(w, "item_id").to_string(), pick("items", i(w, "item_id"), "None chosen")).group(media)) }
        p.extend([yes("shades_on", "Enabled", shades), helped(yes("shades_shown", "Visible", shades), SHOWN), Prop::new("shade_id", "Shade Selection", i(w, "shade_id").to_string(), pick("shades", i(w, "shade_id"), "All shades of the room")).group(shades)]);
        kit::scroll(ui, "wake", |ui| controls::padded(ui, |ui| {
            if b(all, "hotel") { states::note(ui, Icon::Info, "This project is a hotel: the guest chooses the days on the touch screen."); ui.add_space(6.0); } else {
                if let Some(new) = days_line(ui, "Active Days", &days(w), "One day has to stay. Switch the room off to stop it.") { work.go(cx, save(json!({ "days": new }))) }
            }
            let c = self.side.grid.show(ui, "wake", &p);
            let (wakes, sleeps) = (format!("Wake in {room}"), format!("Sleep in {room}"));
            self.side.does(ui, cx, w, &[(0, &wakes), (10_000, &sleeps)], "No script switches this yet.");
            let Some(c) = c else { return };
            match c.key.as_str() {
                "time" => match parse_time(&c.value) { Some(m) => work.go(cx, save(json!({ "hour": m / 60, "minute": m % 60 }))), None => crate::parts::wrong(cx.ctx, "Write the time as 6:45 AM.") },
                "source" => if let Some((kind, n)) = c.value.split_once(':') { work.go(cx, save(json!({ "media_type": kind, "source_id": n.parse::<i64>().unwrap_or(0), "item_id": 0 }))) },
                k if k.ends_with("_id") => work.go(cx, save(json!({ k: c.value.parse::<i64>().unwrap_or(0) }))),
                k => work.go(cx, save(json!({ k: value_of(&p, &c) }))),
            }
        }));
    }
}
