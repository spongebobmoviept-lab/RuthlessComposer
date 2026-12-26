//! Composer's Auto Update window: the controller looks for newer drivers by itself. A switch, when it looks, and a tick
//! for each driver. Every click is a change on the controller at once, and Undo takes it back.
use area::{Call, Cx, Jobs, Msg, Value, json};
use egui::Context;
use kit::{Icon, controls, dialog, states};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Setup { enabled: bool }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Drivers { drivers: Vec<Line> }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Line { file: String, name: String, manufacturer: String, version: String, agent: bool, include: bool }

#[derive(Default)]
pub struct Auto { find: String, /** Execute was pressed: the question stands in the window. */ sure: bool, run: Jobs<()>, /** What the last run did. */ said: String, /** The agent is on its way into the project. */ adding: Jobs<()>, jobs: Jobs<(String, &'static str, Value, Value)> }

/// When the controller looks: the Scheduler entries that the Driver Update agent made.
/// Switched off, the entries stay in the Scheduler and do nothing: a day would be wrong.
fn times(schedule: &Value, agent: i64, on: bool) -> Vec<String> {
    let list = schedule["entries"].as_array();
    list.into_iter().flatten().filter(|e| e["creator_id"].as_i64() == Some(agent)).map(|e| {
        let n = &e["next"];
        let next = if !on { "nothing happens while this is off".into() } else { match (n["year"].as_i64(), n["month"].as_i64(), n["day"].as_i64()) { (Some(y), Some(m), Some(d)) => format!("next on {} at {}", kit::when::written(&format!("{y}-{m:02}-{d:02}")), kit::when::clock((n["hour"].as_i64().unwrap_or(0) * 60 + n["min"].as_i64().unwrap_or(0)) as u32)), _ => "not planned".into() } };
        format!("{}: {next}", e["name"].as_str().unwrap_or("Driver Update"))
    }).collect()
}

fn add_args() -> Value { json!({ "name": "Driver Update", "file": crate::UPDATER }) }
/// What a run did, in words.
fn did(v: &Value) -> String {
    let l: Vec<String> = v["changed"].as_array().into_iter().flatten().map(|c| { let t = |k: &str| c[k].as_str().unwrap_or("").to_string(); format!("{} ({} to {})", t("file"), t("from"), t("to")) }).collect();
    match l.len() { 0 => "No driver has a newer version, or the controller is still working on it: look at Manage Drivers in a few minutes.".into(), 1 => format!("1 driver was updated: {}.", l[0]), n => format!("{n} drivers were updated: {}.", l.join(", ")) }
}

impl Auto {
    /// False when it should close.
    pub fn show(&mut self, ctx: &Context, cx: &mut Cx, agent: Option<i64>) -> bool {
        for ((title, op, back, again), r) in self.jobs.done() {
            match r {
                Ok(v) => if v["was"] != v["enabled"] || v["changed"].as_array().is_some_and(|c| !c.is_empty()) { cx.did(title, Call::new("drivers", op, back), Call::new("drivers", op, again)) },
                Err(e) => cx.error(&e),
            }
        }
        for ((), r) in self.run.done() {
            cx.ops.refresh("drivers");
            self.said = match r { Ok(v) => did(&v), Err(e) => e.message.clone() };
        }
        for ((), r) in self.adding.done() {
            match r {
                Ok(v) => {
                    cx.ok("The Driver Update agent is in the project.");
                    crate::back_to(cx, "adding the Driver Update agent", &v, vec![Call::new("agents", "agent_add", add_args())]);
                }
                Err(e) => cx.error(&e),
            }
        }
        let (mut close, mut scheduler, mut pick, mut add) = (false, false, None, false);
        let adds = self.adding.running(|_| true);
        let mut go = false;
        // The question stood there before this key: the Enter that pressed Execute does not answer it as well.
        let asking = self.sure;
        let enter = asking && ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let mut turn = None;
        let busy = self.jobs.running(|_| true) || self.run.running(|_| true) || cx.undo.busy();
        let open = dialog::show(ctx, "Auto Update", 560.0, |ui| {
            let Some(agent) = agent else {
                ui.label("The controller can look for newer drivers by itself. The Driver Update agent does that, and it is not in this project yet.");
                ui.horizontal(|ui| { if adds { states::busy(ui); controls::hint(ui, "Adding the agent..."); } else if controls::primary(ui, Icon::Add, "Add it now").on_hover_text("Undo takes it out again. Nothing is updated before you switch it on here.").clicked() { add = true } });
                return
            };
            let got = cx.ops.read::<Setup>("drivers", "auto_update", json!({}));
            let Some(s) = &got.value else {
                match &got.error { Some(e) if !got.busy => { states::note(ui, Icon::Warning, &e.message); if controls::button(ui, Icon::Refresh, "Try again").clicked() { cx.ops.refresh("drivers/auto_update") } } _ => { controls::hint(ui, "Asking the controller..."); } }
                return
            };
            let mut on = s.enabled;
            ui.add_enabled_ui(!busy, |ui| if controls::switch(ui, &mut on, "Auto update drivers and agents").changed() { turn = Some(on) });
            controls::hint(ui, "The controller looks for newer versions in the online database by itself, and updates the drivers that are ticked.");
            let plan = cx.ops.read::<Value>("agents", "schedule", json!({}));
            if let Some(v) = &plan.value {
                let t = times(v, agent, s.enabled);
                if t.is_empty() { controls::hint(ui, "The Scheduler has no entry for it."); }
                for l in &t { controls::hint(ui, l); }
                if controls::link(ui, "Change the time in the Scheduler").clicked() { scheduler = true }
                if !t.is_empty() { controls::hint(ui, "There, switch on \"Show events made by other agents\" to see them."); }
            }
            ui.add_space(6.0);
            // Composer's button. It works with the switch off as well.
            if self.run.running(|_| true) { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "The controller looks for newer drivers and updates them. This can take a minute or two..."); }); }
            else if self.sure {
                ui.label("Update all drivers that are ticked now? Their devices may stop for a moment. The versions they have now are copied to this computer first, and Undo does not take this back: use Update Driver with the older version.");
                ui.horizontal(|ui| { if controls::primary(ui, Icon::None, "Update now").clicked() || enter && !busy { self.sure = false; self.said.clear(); go = true } if controls::button(ui, Icon::None, "Not now").clicked() { self.sure = false } });
            } else if controls::button_with(ui, Icon::Play, "Execute", controls::Tone::Normal, !busy, "Working on it").on_hover_text("Look for newer drivers now, and update the ones that are ticked").clicked() { self.sure = true }
            if !self.said.is_empty() { ui.label(&self.said); }
            ui.add_space(6.0);
            let all = cx.ops.read::<Drivers>("drivers", "auto_update_list", json!({}));
            let Some(s) = &all.value else {
                match &all.error {
                    Some(e) if !all.busy => { states::note(ui, Icon::Warning, &e.message); if controls::button(ui, Icon::Refresh, "Try again").clicked() { cx.ops.refresh("drivers/auto_update_list") } }
                    _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "The controller is asking the online database which drivers it can update..."); }); }
                }
                return
            };
            let find = self.find.to_lowercase();
            let shown: Vec<&Line> = s.drivers.iter().filter(|d| find.is_empty() || format!("{} {} {}", d.name, d.manufacturer, d.file).to_lowercase().contains(&find)).collect();
            ui.horizontal(|ui| {
                controls::search(ui, &mut self.find, "Find a driver", 240.0);
                let files = |to: bool| shown.iter().filter(|d| d.include != to).map(|d| d.file.clone()).collect::<Vec<_>>();
                for (say, to) in [("Tick all", true), ("Tick none", false)] { let f = files(to); if controls::button_with(ui, Icon::None, say, controls::Tone::Quiet, !busy && !f.is_empty(), if busy { "Working on it" } else { "They are like that already" }).clicked() { pick = Some((f, to)) } }
            });
            egui::ScrollArea::vertical().id_salt("auto").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                for d in &shown {
                    let mut on = d.include;
                    let name = if d.name.is_empty() { &d.file } else { &d.name };
                    ui.push_id(&d.file, |ui| if ui.add_enabled(!busy, egui::Checkbox::new(&mut on, format!("{name}{}{}", if d.agent { " (agent)" } else { "" }, if d.version.is_empty() { String::new() } else { format!(", version {}", d.version) }))).on_hover_text(&d.file).changed() { pick = Some((vec![d.file.clone()], on)) });
                }
                if shown.is_empty() { controls::hint(ui, "No driver has that name."); }
            });
        }, |ui| { close = controls::button_with(ui, Icon::None, "Done", if asking { controls::Tone::Normal } else { controls::Tone::Primary }, true, "").clicked(); if busy { states::busy(ui) } });
        if add { self.adding.start((), cx.run("agents", "agent_add", add_args())) }
        if go { self.run.start((), cx.run("drivers", "auto_update_run", json!({ "confirm": true }))) }
        if let Some(on) = turn { let a = json!({ "enabled": on }); self.jobs.start((if on { "switching Auto Update on" } else { "switching Auto Update off" }.into(), "auto_update_set", json!({ "enabled": !on }), a.clone()), cx.run("drivers", "auto_update_set", a)) }
        if let Some((files, on)) = pick {
            let title = match (&files[..], on) { ([f], true) => format!("updating {f} automatically"), ([f], false) => format!("leaving {f} out of Auto Update"), (l, true) => format!("updating {} drivers automatically", l.len()), (l, false) => format!("leaving {} drivers out of Auto Update", l.len()) };
            let a = json!({ "files": files, "include": on });
            self.jobs.start((title, "auto_update_choose", json!({ "files": files, "include": !on }), a.clone()), cx.run("drivers", "auto_update_choose", a))
        }
        if scheduler { cx.publish(Msg::OpenItem { area: "agents", id: 100100 }); return false }
        open && !close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_entries_of_the_agent_are_told() {
        let v = json!({ "entries": [{ "name": "Evening", "creator_id": 0, "next": { "year": 2027 } }, { "name": "Driver Update", "creator_id": 7, "next": { "year": 2027, "month": 1, "day": 3, "hour": 2, "min": 5 } }, { "name": "Later", "creator_id": 7, "next": null }] });
        assert_eq!(times(&v, 7, true), ["Driver Update: next on Jan 3, 2027 at 2:05 AM", "Later: not planned"]);
        assert_eq!(times(&v, 7, false)[0], "Driver Update: nothing happens while this is off");
    }
    #[test]
    fn a_run_says_what_it_did() {
        assert_eq!(did(&json!({ "changed": [{ "file": "a.c4z", "from": "1", "to": "3" }] })), "1 driver was updated: a.c4z (1 to 3).");
        assert!(did(&json!({ "changed": [] })).starts_with("No driver has a newer version"));
    }
}
