//! Communication V2: doorbells and door stations that ring in Surveillance, and the touch panels that ring for each.
use crate::parts::{Edit, chosen, small};
use crate::work::{Plan, Work, b, count, i, list, s};
use area::{Cx, Msg, Value, json};
use egui::Ui;
use kit::pickers::Item;
use kit::{Column, Icon, Size, Table, controls, pane, split, states};

#[derive(Default)]
pub struct Doorbells { table: Table }
const COLS: &[Column] = &[Column::new("name", "Name", 200.0).grow(), Column::new("on", "Communication Agent Enabled", 210.0), Column::new("available", "Available Status", 130.0), Column::new("call", "Call Status", 110.0), Column::new("panels", "Touch Panels", 110.0), Column::new("id", "ID", 60.0).right()];
const AFTER: &str = "The device may restart. Refresh Navigators afterwards, so that the screens and phones know.";

impl Doorbells {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        let Some(all) = cx.ops.read::<Value>("agents", "doorbells", json!({})).show(ui, cx.ops, "Asking the agent for its devices...") else { return };
        let (rows, panels) = (list(&all, "devices"), list(&all, "panels"));
        controls::toolbar(ui, |ui| {
            let mut on = b(&all, "all");
            if controls::switch(ui, &mut on, "Enable Communication Agent").changed() {
                let (title, text) = if on { ("Enable it for all devices?", "Every registered doorbell rings in Surveillance and no longer as an intercom call, except those that were switched off by themselves. A DS2 or DS3 has only four video streams, and this takes one of them.") } else { ("Disable it for all devices?", "The doorbells ring as an intercom call again, through the agent Communication.") };
                work.really(title, format!("{text} {AFTER}"), if on { "Enable" } else { "Disable" }, Plan::new("doorbells_set", json!({ "on": on }), if on { "Enabled for all devices" } else { "Disabled for all devices" }));
            }
            // Every change here needs it, and so does a person who comes back later.
            if controls::button(ui, Icon::Refresh, "Refresh Navigators").on_hover_text("The screens and the app then load the new doorbell settings").clicked() { cx.publish(Msg::Run("shell.refresh_navigators".into())) }
            if work.any() { states::busy(ui) }
        });
        let agents = cx.ops.read::<Value>("agents", "list", json!({})).value;
        let known = cx.ops.read::<Value>("agents", "known", json!({})).value;
        let has = |v: &Option<std::sync::Arc<Value>>, k: &str| v.iter().flat_map(|v| list(v, "agents")).find(|a| s(a, k).contains("agent_videointercom")).map(|a| i(a, "id"));
        controls::padded(ui, |ui| match (has(&agents, "driver"), has(&known, "file")) {
            (Some(id), _) => if controls::link(ui, "Intercom groups and the time to answer: open Communication").clicked() { cx.publish(Msg::OpenItem { area: "agents", id }) },
            (_, Some(_)) => small(ui, "Intercom groups and the time to answer are in the agent Communication. Add it with Add..."),
            _ => if agents.is_some() && known.is_some() { small(ui, "This controller does not offer the agent Communication, where intercom groups and the time to answer are set.") },
        });
        if rows.is_empty() { states::empty(ui, Icon::Phone, "No registered devices", "Doorbells and door stations that can do this register themselves when they are in the project: the Chime, the DS2 and the DS3."); return }
        if self.table.one().is_none_or(|id| !rows.iter().any(|r| i(r, "id") == id)) && let Some(r) = rows.first() { self.table.select(i(r, "id")) }
        let [top, bottom] = split::rows(ui, "agents.doorbells", [Size::Rest(120.0), Size::Fixed(270.0, 120.0)]);
        pane(ui, top, |ui| {
            self.table.view(COLS, rows.len(), |r| i(&rows[r], "id")).single().icon(|_| (Icon::Phone, None)).text(|r, c| { let x = &rows[r]; match COLS[c].key { "on" => if b(x, "on") { "Yes" } else { "No" }.into(), "panels" => format!("{} of {}", list(x, "panels").len(), panels.len()).into(), "id" => i(x, "id").to_string().into(), "name" => s(x, "name").into(), k => s(x, k).to_lowercase().replace('_', " ").chars().enumerate().map(|(n, c)| if n == 0 { c.to_ascii_uppercase() } else { c }).collect::<String>().into() } }).show(ui);
        });
        pane(ui, bottom, |ui| {
            let Some(x) = self.table.one().and_then(|id| rows.iter().find(|r| i(r, "id") == id)) else { return };
            let (id, name) = (i(x, "id"), s(x, "name"));
            let save = |k: &str, v: Value| { let mut a = json!({ "device_id": id }); a[k] = v; Plan::new("doorbells_set", a, format!("{name} saved")) };
            controls::pane_title(ui, name, |_| {});
            controls::toolbar(ui, |ui| {
                let mut on = b(x, "on");
                let stays = if on && b(x, "always_on") { "This device only works with Communication V2" } else if on && !b(&all, "first_agent") { "Add the agent Communication first: the device rings through it when it is off here" } else { "" };
                ui.add_enabled_ui(stays.is_empty(), |ui| if controls::switch(ui, &mut on, "Communication Agent Enabled").on_disabled_hover_text(stays).changed() {
                    work.really(if on { format!("Enable it for {name}?") } else { format!("Disable it for {name}?") }, format!("{} {AFTER}", if on { "It rings in Surveillance and no longer as an intercom call." } else { "It rings as an intercom call again." }), if on { "Enable" } else { "Disable" }, save("on", json!(on)));
                });
                if controls::button_with(ui, Icon::Play, "Test Doorbell Press", controls::Tone::Quiet, b(x, "button"), "It has no button").on_hover_text("Rings in the real house now").clicked() { work.go(cx, Plan::new("doorbell_test", json!({ "device_id": id }), format!("{name} rings")).noted()) }
                if !stays.is_empty() { controls::hint(ui, stays); }
            });
            kit::scroll(ui, "doorbell", |ui| controls::padded(ui, |ui| {
                let now: Vec<Value> = list(x, "panels").iter().filter_map(|p| panels.iter().find(|a| a["id"] == *p).cloned()).collect();
                let more: Vec<Item> = panels.iter().map(|p| Item::new(i(p, "id"), s(p, "name"), "", Icon::Touchscreen)).collect();
                if let Some(e) = chosen(ui, "Touch Panels", Icon::Touchscreen, &now, false, &more, "Add a touch panel", "This project has no touch panels.") {
                    let mut p: Vec<i64> = now.iter().map(|p| i(p, "id")).collect();
                    match e { Edit::Add(n) => p.push(n), Edit::Remove(n) => p.retain(|v| *v != n), Edit::Volume(..) => {} }
                    work.go(cx, save("panels", json!(p)))
                }
                small(ui, &if now.is_empty() && !panels.is_empty() { "Nobody in the house hears this doorbell. Phones are still told.".to_string() } else { format!("{} when the doorbell is pressed. A panel that is added to the project later rings too, until it is taken out here.", if now.len() == 1 { "1 panel rings".into() } else { format!("{} ring", count(now.len(), "panel", "panels")) }) });
            }));
        });
    }
}
