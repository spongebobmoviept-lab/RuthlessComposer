//! The question before something is deleted. The controller takes every script line about it out of all
//! scripts, so those lines are shown first, and each can be opened.
use crate::work::{Plan, count, i, list, s};
use area::script::EventRef;
use area::{Cx, Msg, Value, json};
use kit::controls::Tone;
use kit::{Icon, colors, controls, dialog, states};

#[derive(Clone, PartialEq, Debug)]
pub enum Of { /** Something of an agent: the agent, its number. */ Thing(i64, i64), /** The same with its name, for what a script knows by its name too; without a number, by its name only. */ Named(i64, Option<i64>, String), Variable(i64), /** A variable of a device: the device, its number. */ Theirs(i64, i64), /** A whole agent. */ Agent(i64) }
pub struct Gone { pub title: String, pub text: String, pub yes: &'static str, pub of: Of, pub plan: Plan }

#[derive(Default, PartialEq, Debug)]
pub struct Line { pub device: i64, pub event: i64, pub step: Option<i64>, pub title: String, pub text: String }
/// What goes along: lines in scripts, scripts of its own, wired buttons. `stay`: the lines are not taken out.
#[derive(Default, PartialEq, Debug)]
pub struct Along { pub lines: Vec<Line>, own: usize, pub wires: Vec<String>, /** Scenes that run this one on a second press. */ toggles: Vec<String>, /** Scenes whose lights follow this preset. */ scenes: Vec<String>, stay: bool, /** Nobody has seen whether the controller takes these lines out. */ unsure: bool }
/// `uses` is the answer of `agents/uses` (only for a [`Of::Thing`]), `found` that of `find/uses`, which has the sentences.
fn along(of: Of, uses: &Value, found: &Value) -> Along {
    let scripts = list(found, "scripts");
    let line = |r: &Value| Line { device: i(r, "device"), event: i(r, "event"), step: r["step"].as_i64(), title: s(r, "title").into(), text: s(r, "text").into() };
    match of {
        Of::Thing(..) | Of::Named(..) => Along {
            lines: list(uses, "lines").iter().map(|l| {
                let row = scripts.iter().find(|r| ["device", "event", "step"].iter().all(|k| r[*k] == l[*k]));
                row.map(line).unwrap_or_else(|| Line { title: s(l, "on").into(), ..line(l) })
            }).collect(),
            own: list(uses, "own_scripts").len(), stay: uses["lines_stay"] == true, unsure: uses["lines_unsure"] == true,
            scenes: list(uses, "scenes").iter().map(|x| s(x, "name").to_string()).collect(),
            wires: list(uses, "wires").iter().map(|w| format!("{}, {}", s(w, "name"), s(w, "button").trim_end_matches(" Button Link"))).collect(),
            toggles: list(uses, "toggle_of").iter().map(|x| s(x, "name").to_string()).collect(),
        },
        _ => {
            let mine = |r: &Value| match of { Of::Agent(a) => i(r, "device") == a, _ => s(r, "how") == "event" };
            Along { lines: scripts.iter().filter(|r| !r["step"].is_null() && !mine(r)).map(line).collect(), own: scripts.iter().filter(|r| mine(r) && s(r, "how") == "event").count(), ..Along::default() }
        }
    }
}

impl Along {
    /// `None` until everything is read. The error is that of the answer that cannot be missed.
    pub fn read(of: Of, cx: &mut Cx) -> Result<Option<Along>, String> {
        let uses = match &of { Of::Thing(agent, id) => Some(cx.ops.read::<Value>("agents", "uses", json!({ "agent": agent, "id": id }))), Of::Named(agent, id, name) => Some(cx.ops.read::<Value>("agents", "uses", match id { Some(id) => json!({ "agent": agent, "id": id, "name": name }), None => json!({ "agent": agent, "name": name }) })), _ => None };
        let found = cx.ops.read::<Value>("find", "uses", match &of { Of::Thing(agent, _) | Of::Named(agent, ..) | Of::Agent(agent) => json!({ "device": agent }), Of::Variable(id) => json!({ "variable": id }), Of::Theirs(d, id) => json!({ "device": d, "variable": id }) });
        if let Some(e) = uses.as_ref().and_then(|u| u.error.clone()).or(if uses.is_none() { found.error.clone() } else { None }) { return Err(e.message) }
        let ready = (found.value.is_some() || found.error.is_some()) && uses.as_ref().is_none_or(|u| u.value.is_some());
        Ok(ready.then(|| along(of, uses.as_ref().and_then(|u| u.value.as_deref()).unwrap_or(&Value::Null), found.value.as_deref().unwrap_or(&Value::Null))))
    }
}

impl Gone {
    /// The plan, when the answer is yes.
    pub fn show(slot: &mut Option<Gone>, cx: &mut Cx) -> Option<Plan> {
        let g = slot.as_ref()?;
        let (a, failed) = match Along::read(g.of.clone(), cx) { Ok(a) => (a, None), Err(e) => (None, Some(e)) };
        let (mut yes, mut no, mut go) = (false, false, None);
        let open = dialog::show(cx.ctx, &g.title, 520.0, |ui| {
            ui.label(&g.text);
            ui.add_space(8.0);
            let Some(a) = &a else {
                if let Some(e) = &failed { states::note(ui, Icon::Warning, &format!("What uses it could not be read: {e}")) } else { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for what uses it..."); }); }
                return;
            };
            if a.lines.is_empty() { controls::hint(ui, "No script uses it."); } else {
                let n = count(a.lines.len(), "script line", "script lines");
                controls::heading(ui, &if a.stay { format!("{n} keep a copy and go on sending it") } else if a.unsure { format!("{n} {} it", if a.lines.len() == 1 { "uses" } else { "use" }) } else if a.lines.len() == 1 { format!("{n} goes with it") } else { format!("{n} go with it") });
                for (k, l) in a.lines.iter().enumerate() {
                    ui.push_id(k, |ui| {
                        if controls::link(ui, &l.title).on_hover_text("Close this and open the script").clicked() { go = Some(Msg::OpenScript { event: EventRef { device: l.device, event: l.event, variable: None, title: l.title.clone() }, step: l.step }) }
                        egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 0, bottom: 6 }).show(ui, |ui| ui.add(egui::Label::new(egui::RichText::new(&l.text).color(colors().muted)).wrap()));
                    });
                }
                if a.unsure { controls::hint(ui, "They may stay and then do nothing. Open them and choose something else first."); }
                else if !a.stay { controls::hint(ui, "The controller takes them out by itself, an If with everything inside."); }
            }
            if a.own > 0 { ui.add_space(6.0); controls::hint(ui, &match g.of { Of::Agent(_) => format!("{} on its own events never run again.", count(a.own, "script", "scripts")), _ if a.own > 1 => format!("Its own {} scripts are lost too.", a.own), _ => "Its own script is lost too.".to_string() }); }
            if !a.toggles.is_empty() {
                ui.add_space(6.0);
                controls::heading(ui, if a.toggles.len() == 1 { "This scene loses its Toggle Scene" } else { "These scenes lose their Toggle Scene" });
                for t in &a.toggles { ui.horizontal(|ui| { Icon::Scene.show(ui); ui.label(t); }); }
                controls::hint(ui, "Deactivate and a second press do nothing there, until you choose another one.");
            }
            if !a.scenes.is_empty() {
                ui.add_space(6.0);
                controls::heading(ui, if a.scenes.len() == 1 { "A lighting scene follows it" } else { "Lighting scenes follow it" });
                for t in &a.scenes { ui.horizontal(|ui| { Icon::Scene.show(ui); ui.label(t); }); }
                controls::hint(ui, "Give their lights another color first.");
            }
            if !a.wires.is_empty() {
                ui.add_space(6.0);
                controls::heading(ui, "Buttons that do nothing any more");
                for w in &a.wires { ui.horizontal(|ui| { Icon::Keypad.show(ui); ui.label(w); }); }
            }
        }, |ui| {
            yes = controls::button_with(ui, Icon::None, g.yes, Tone::Danger, a.is_some() || failed.is_some(), "Wait until everything that uses it is found").clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if let Some(m) = go { *slot = None; cx.publish(m); return None }
        if yes { return slot.take().map(|g| g.plan) }
        if no || !open { *slot = None }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_get_the_sentence_of_the_script() {
        let uses = json!({ "lines": [{ "device": 30, "event": 5009, "step": 3, "on": "Kitchen > Pendants", "text": "Activate Lighting Scene \"SCENE_ID=2\"" }, { "device": 31, "event": 1, "step": 1, "on": "Hall", "text": "raw" }], "own_scripts": [{}], "wires": [{ "name": "Kitchen > Keypad", "button": "Dinner Button Link" }], "lines_stay": false });
        let found = json!({ "scripts": [{ "device": 30, "event": 5009, "step": 3, "title": "When Pendants is double tapped", "text": "Activate Lighting Scene \"Dinner\"" }, { "device": 30, "event": 5009, "step": 4, "title": "x", "text": "another scene" }] });
        let a = along(Of::Thing(3, 2), &uses, &found);
        assert_eq!(a.lines.iter().map(|l| (l.title.as_str(), l.text.as_str())).collect::<Vec<_>>(), [("When Pendants is double tapped", "Activate Lighting Scene \"Dinner\""), ("Hall", "raw")]);
        assert_eq!((a.own, a.wires[0].as_str(), a.stay), (1, "Kitchen > Keypad, Dinner", false));
    }
    #[test]
    fn a_variable_and_an_agent_count_their_own_scripts_apart() {
        let found = json!({ "scripts": [{ "device": 100001, "event": 108, "how": "event", "step": null }, { "device": 68, "event": 5401, "how": "uses it", "step": 1, "title": "t", "text": "Away = True" }, { "device": 5, "event": 1, "how": "event", "step": null }] });
        let a = along(Of::Variable(108), &Value::Null, &found);
        assert_eq!((a.lines.len(), a.own), (1, 2));
        assert_eq!(along(Of::Agent(5), &Value::Null, &found).own, 1);
    }
}
