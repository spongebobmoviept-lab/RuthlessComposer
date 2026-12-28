//! What happens at the events of one thing of an agent, and what uses the thing, read beside the thing itself.
//! Composer has this only on its programming page, one event at a time.
use crate::gone::{Along, Of};
use crate::work::{i, list, s};
use area::script::{EventRef, StepKind};
use area::{Cx, Msg, Value, json};
use egui::{Label, RichText, Ui};
use kit::controls::Tone;
use kit::{Icon, colors, controls, states};

/// One thing of an agent. `one` is what it is, for a script without lines: "This timer does nothing yet".
#[derive(Clone, Copy)]
pub struct Thing<'a> { pub agent: i64, pub id: i64, pub name: &'a str, pub one: &'static str }

/// The events of a timer: what is added to its number, and the words over the script.
pub const TIMER: [(i64, &str); 6] = [(100_000, "When it expires"), (200_000, "When it is started"), (300_000, "When it is stopped"), (400_000, "When it is reset"), (500_000, "When it is paused"), (600_000, "When it is resumed")];

/// The one name of the way to a script, on every page.
pub const OPEN: &str = "Open in Programming";
/// The heading over the lines and buttons that use a thing.
const USED: &str = "Used in Programming";
pub fn open(cx: &mut Cx, t: Thing, event: i64) { cx.publish(Msg::OpenScript { event: EventRef { device: t.agent, event, variable: None, title: t.name.into() }, step: None }) }

/// The scripts of the thing (`events`: number and heading; the first is always shown, the others when they hold
/// something), then every line that uses it, or `none` when there are none ("No script starts this timer yet."). A pane of its own.
pub fn show(ui: &mut Ui, cx: &mut Cx, t: Thing, events: &[(i64, &str)], none: &str) {
    let uses = cx.ops.read::<Value>("agents", "uses", json!({ "agent": t.agent, "id": t.id })).value;
    let own: Vec<i64> = uses.iter().flat_map(|u| list(u, "own_scripts")).map(|o| i(o, "event")).collect();
    let shown: Vec<(i64, &str)> = events.iter().enumerate().filter(|(n, e)| *n == 0 || own.contains(&e.0)).map(|x| *x.1).collect();
    ui.push_id((t.agent, t.id), |ui| kit::scroll(ui, "does", |ui| controls::padded(ui, |ui| below(ui, cx, t, &shown, none))));
}
/// The same at the end of a form, with every event of the list.
pub fn below(ui: &mut Ui, cx: &mut Cx, t: Thing, events: &[(i64, &str)], none: &str) {
    ui.push_id(("does", t.id), |ui| {
        for (event, when) in events { ui.push_id(event, |ui| script(ui, cx, t, *event, when)); ui.add_space(10.0); }
        if !none.is_empty() { by(ui, cx, t, none) }
    });
}

fn script(ui: &mut Ui, cx: &mut Cx, t: Thing, event: i64, when: &str) {
    ui.horizontal_wrapped(|ui| {
        controls::heading(ui, when);
        if controls::named(controls::button_with(ui, Icon::AreaProgramming, OPEN, Tone::Quiet, true, ""), &format!("{OPEN}: {when}")).clicked() { open(cx, t, event) }
    });
    let read = cx.ops.read::<Value>("programming", "script", json!({ "device": t.agent, "event": event }));
    if let Some(e) = &read.error { controls::hint(ui, &format!("The script could not be read: {}", e.message)); return }
    let Some(v) = read.value else { states::busy(ui); return };
    let mut rows = vec![];
    flat(list(&v, "steps"), 0, &mut rows);
    if rows.is_empty() { controls::hint(ui, &format!("This {} does nothing yet.", t.one)); }
    for (depth, icon, text, on) in rows {
        ui.horizontal_top(|ui| {
            ui.add_space(depth as f32 * 18.0);
            let ink = if on { colors().text } else { colors().faint };
            if on { icon.show(ui) } else { icon.show_with(ui, 16.0, colors().faint) };
            ui.add(Label::new(RichText::new(if on { text.to_string() } else { format!("{text} (off)") }).color(ink)).wrap());
        });
    }
}

type Row<'a> = (usize, Icon, &'a str, bool);
fn flat<'a>(steps: &'a [Value], depth: usize, out: &mut Vec<Row<'a>>) {
    for x in steps {
        let kind = match (i(x, "type"), s(&x["action"], "key")) { (2, _) => StepKind::If, (3, _) => StepKind::While, (4, _) => StepKind::Else, (5, _) => StepKind::Comment, (_, "flow.stop") => StepKind::Stop, (_, "flow.break") => StepKind::Break, (_, "flow.delay") => StepKind::Delay, _ => StepKind::Command };
        out.push((depth, kind.icon(), s(x, "text"), x["enabled"] != false));
        flat(list(x, "steps"), depth + 1, out);
    }
}
/// The script of one event in a few words: "Dinner, and 2 more". `None` while it is not read, and for one without lines.
pub fn brief(cx: &mut Cx, agent: i64, event: i64) -> Option<String> {
    let v = cx.ops.read::<Value>("programming", "script", json!({ "device": agent, "event": event })).value?;
    let mut rows = vec![];
    flat(list(&v, "steps"), 0, &mut rows);
    let first = rows.first()?.2;
    Some(match rows.len() - 1 { 0 => first.into(), n => format!("{first}, and {n} more") })
}

/// Every script line and wired button that uses the thing.
pub fn by(ui: &mut Ui, cx: &mut Cx, t: Thing, none: &str) {
    of(ui, cx, Of::Thing(t.agent, t.id), none)
}
/// The same for anything that has uses.
pub fn of(ui: &mut Ui, cx: &mut Cx, of: Of, none: &str) {
    controls::heading(ui, USED);
    let a = match Along::read(of, cx) {
        Err(e) => { controls::hint(ui, &format!("It could not be read: {e}")); return }
        Ok(None) => { states::busy(ui); return }
        Ok(Some(a)) => a,
    };
    if a.lines.is_empty() && a.wires.is_empty() { controls::hint(ui, none); }
    for (n, l) in a.lines.iter().enumerate() {
        ui.push_id(n, |ui| ui.horizontal(|ui| {
            Icon::Event.show(ui);
            let r = controls::link(ui, &l.title).on_hover_text(format!("{}\nClick to open the script", l.text));
            if r.clicked() { cx.publish(Msg::OpenScript { event: EventRef { device: l.device, event: l.event, variable: None, title: l.title.clone() }, step: l.step }) }
        }));
    }
    for w in &a.wires { ui.horizontal(|ui| { Icon::Keypad.show(ui); ui.label(w); }); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_script_becomes_rows() {
        let v = json!([{ "type": 2, "text": "If Away is True", "enabled": true, "steps": [{ "type": 1, "text": "Delay 5 seconds", "enabled": false, "action": { "key": "flow.delay" }, "steps": [] }] }, { "type": 4, "text": "Else", "steps": [] }]);
        let mut rows = vec![];
        flat(v.as_array().unwrap(), 0, &mut rows);
        assert_eq!(rows.iter().map(|r| (r.0, r.2, r.3)).collect::<Vec<_>>(), [(0, "If Away is True", true), (1, "Delay 5 seconds", false), (0, "Else", true)]);
        assert_eq!(rows[1].1, Icon::Delay);
    }
}
