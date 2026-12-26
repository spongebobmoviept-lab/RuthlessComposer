//! The Daylight agent: programs that move the brightness and the white of lights through the day.
use crate::parts::{Edit, Refused, chosen, keys, options, small, value_of, whole};
use crate::gone::Of;
use crate::lists::waits;
use crate::work::{Plan, Then, Work, b, i, list, s};
use area::{Cx, Value, json};
use egui::Ui;
use kit::pickers::{Item, parse_time, show_time};
use kit::props::Kind;
use kit::{Column, Icon, Prop, Props, Size, Table, controls, menu, pane, split, states, theme::colors};

#[derive(Default)]
pub struct Daylight { table: Table, grid: Props, refused: Refused, /** The one just made, until the list has it. The first of a project has number 0. */ made: Option<i64>, /** The program whose values are typed. */ open: Option<i64> }
const PARTS: [(&str, &str); 3] = [("morning", "Morning"), ("midday", "Midday"), ("evening", "Evening")];
/// "19:30", as the agent keeps it, the way people write it.
fn clock(t: &str) -> String { parse_time(t).map_or(t.to_string(), show_time) }
fn plain(t: &str) -> Option<String> { parse_time(t).map(|m| format!("{:02}:{:02}", m / 60, m % 60)) }

impl Daylight {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work) {
        if let Some(v) = work.take(Then::ShowRow) { self.made = v["id"].as_i64() }
        let Some(all) = cx.ops.read::<Value>("agents", "daylight", json!({})).show(ui, cx.ops, "Asking the agent for its programs...") else { return };
        let rows = list(&all, "programs");
        let waits = waits(&mut self.made, &mut self.table, |id| rows.iter().any(|r| i(r, "id") == id));
        if !waits && self.table.one().is_none_or(|id| !rows.iter().any(|r| i(r, "id") == id)) && let Some(r) = rows.first() { self.table.select(i(r, "id")) }
        let one = self.table.one().filter(|_| !waits).and_then(|id| rows.iter().find(|r| i(r, "id") == id));
        if one.map(|r| i(r, "id")) != self.open { self.open = one.map(|r| i(r, "id")); self.grid.reset(); self.refused.clear() }
        let agent = crate::parts::agent(cx, "agent_daylight").unwrap_or(0);
        let delete = |work: &mut Work, r: &Value| work.gone(format!("Delete {}?", s(r, "name")), "The program is lost, its lights stay as they are. Buttons and scripts that start it do nothing any more. This cannot be undone.", "Delete", Of::Named(agent, Some(i(r, "id")), s(r, "name").into()), Plan::new("daylight_remove", json!({ "id": i(r, "id") }), format!("Deleted {}", s(r, "name"))));
        controls::toolbar(ui, |ui| {
            if controls::primary(ui, Icon::Add, "24 Hours - By Time").on_hover_text("A new program with a morning, a midday and an evening").clicked() { work.name("Add a program by time", "", "Add", "name", Plan::new("daylight_save", json!({}), "Added {}").then(Then::ShowRow).noted()) }
            if controls::button(ui, Icon::Add, "24 Hours - Custom").on_hover_text("A new program with steps at times of your own. Only here: the homeowner cannot make one").clicked() { work.name("Add a custom program", "", "Add", "name", Plan::new("daylight_save", json!({ "custom": true }), "Added {}").then(Then::ShowRow)) }
            if controls::button_with(ui, Icon::Delete, "Delete", controls::Tone::Quiet, one.is_some(), "Select a program first").clicked() && let Some(r) = one { delete(work, r) }
            if work.any() { states::busy(ui) }
        });
        crate::place::missing(ui, cx, all["placed"] == false);
        let [left, main] = split::columns(ui, "agents.daylight", [Size::Fixed(280.0, 200.0), Size::Rest(420.0)]);
        let mut gone = None;
        pane(ui, left, |ui| {
            const COLS: &[Column] = &[Column::new("name", "Program", 130.0).grow(), Column::new("on", "Status", 70.0)];
            let out = self.table.view(COLS, rows.len(), |r| i(&rows[r], "id")).single().empty("No programs yet.").icon(|r| (Icon::Light, if b(&rows[r], "active") { Some(colors().ok) } else { Some(colors().faint) }))
                .text(|r, c| if c == 0 { s(&rows[r], "name").into() } else if b(&rows[r], "active") { "Running" } else { "Off" }.into()).show(ui);
            if out.changed { self.made = None }
            if keys(ui, out.focused) && ui.input(|k| k.key_pressed(egui::Key::Delete)) { gone = self.table.one() }
            out.menu(|ui, id| if menu::danger(ui, Icon::Delete, "Delete...", "Del").clicked() { gone = Some(id) });
        });
        if let Some(r) = gone.and_then(|id| rows.iter().find(|r| i(r, "id") == id)) { delete(work, r) }
        pane(ui, main, |ui| {
            if waits { return states::loading(ui, "Reading the new program...") }
            let Some(x) = one else { states::empty(ui, Icon::Light, "No programs yet", "A program makes lights cold and bright at midday, warm and dim in the evening."); return };
            self.form(ui, cx, work, &all, x)
        });
    }

    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, x: &Value) {
        let (id, name, custom, on) = (i(x, "id"), s(x, "name"), b(x, "custom"), b(x, "active"));
        // The answer of the op takes a change back: it says what was there.
        let save = |k: &str, v: Value| { let mut a = json!({ "id": id }); a[k] = v; Plan::new("daylight_save", a, format!("{name} saved")) };
        let run = |a: &str, ok: &str| Plan::new("daylight_run", json!({ "id": id, "action": a }), format!("{name} {ok}"));
        controls::pane_title(ui, name, |_| {});
        controls::toolbar(ui, |ui| {
            if on { if controls::button(ui, Icon::Stop, "Stop Program").clicked() { work.go(cx, run("stop", "stopped")) } }
            else if controls::button(ui, Icon::Play, "Start Program").on_hover_text("Moves the real lights now, those that are on").clicked() { work.go(cx, run("start", "started")) }
            if controls::button_with(ui, Icon::Play, "Start Review", controls::Tone::Quiet, true, "").on_hover_text("The whole day in about a minute, on the real lights").clicked() { work.go(cx, run("review", "is shown in about a minute")) }
            if controls::button_with(ui, Icon::Stop, "Stop Review", controls::Tone::Quiet, true, "").clicked() { work.go(cx, run("review_stop", "is not shown any more")) }
        });
        kit::scroll(ui, "daylight", |ui| controls::padded(ui, |ui| {
            let sun = b(x, "follow_sun");
            if on && let Some(t) = now(x) { controls::hint(ui, &t); ui.add_space(4.0); }
            // It was made in another place, or before the house had its location: its sun is that of there.
            if let Some(km) = x["elsewhere_km"].as_f64() {
                states::note(ui, Icon::Warning, &format!("This program goes by the sun of another place, {} km from the house of the project{}.", km.round(), match s(x, "address") { "" => String::new(), a => format!(" ({a})") }));
                if controls::button_with(ui, Icon::Target, "Use the place of the project", controls::Tone::Primary, !work.any(), "Something is being saved").clicked() {
                    let at = |k: &str| crate::work::plain(&all["place"][k]);
                    work.go(cx, Plan::new("daylight_save", json!({ "id": id, "latitude": at("latitude"), "longitude": at("longitude"), "address": "" }), format!("{name} goes by the sun at the house now")));
                }
                ui.add_space(6.0);
            }
            let whites = whites(cx, x);
            let mut p = vec![Prop::new("name", "Name", name, Kind::Text)];
            if !custom {
                let g = "Sunrise and sunset";
                let times = Prop::new("follow_sun", "Times", sun.to_string(), options([("true".into(), "The sun at the house".into()), ("false".into(), "Specific times".into())])).group(g);
                p.push(if all["placed"] == false { times.says(format!("The project does not say where the house is. {}, then a program can follow the sun.", c4_area_agents::daylight::PLACE_FIRST)) } else { times });
                for (k, t) in [("sunrise", "Sunrise Time"), ("sunset", "Sunset Time")] { p.push(if sun { Prop::read(t, clock(s(x, k))).group(g) } else { Prop::new(k, t, clock(s(x, k)), Kind::Text).group(g) }) }
                for (k, t) in PARTS { p.push(Prop::new(format!("brightness.{k}"), t, i(&x["brightness"], k).to_string(), whole(1, 100)).unit("%").group("Brightness")) }
                for (k, t) in PARTS { p.push(Prop::new(format!("white.{k}"), t, i(&x["white"], k).to_string(), whole(whites.0.min(i(&x["white"], k)), whites.1.max(i(&x["white"], k)))).unit("K").group("Color temperature")) }
            }
            for (k, t) in [("led_on", "Active LED color"), ("led_off", "Inactive LED color")] { p.push(Prop::new(k, t, s(x, k).to_lowercase(), Kind::Color).group("Keypad buttons that are linked to it")) }
            self.refused.mark(&mut p);
            if let Some(c) = self.grid.show(ui, "daylight", &p) {
                self.refused.clear();
                match c.key.split_once('.') {
                    Some((group, part)) => work.go(cx, save(group, json!({ part: c.value.parse::<i64>().unwrap_or(0) }))),
                    None if ["sunrise", "sunset"].contains(&c.key.as_str()) => match plain(&c.value) { Some(t) => work.go(cx, save(&c.key, t.into())), None => self.refused.set(&c, "Write the time as 7:00 AM.") },
                    None if c.key == "follow_sun" => work.go(cx, save("follow_sun", json!(c.value == "true"))),
                    None => { let v = value_of(&p, &c); work.go(cx, save(&c.key, v)) }
                }
            }
            if whites != WHITES { small(ui, &format!("The lights of this program can show whites from {} K to {} K.", whites.0, whites.1)) }
            if custom { steps(ui, cx, work, list(x, "steps"), whites, &save) }
            ui.add_space(10.0);
            controls::heading(ui, "Lights");
            let lights = list(all, "lights");
            let now: Vec<Value> = list(x, "devices").iter().map(|d| lights.iter().find(|l| l["id"] == *d).cloned().unwrap_or_else(|| json!({ "id": d, "name": format!("Light {d}") }))).collect();
            let more: Vec<Item> = lights.iter().map(|l| Item::new(i(l, "id"), s(l, "name"), "", Icon::Light)).collect();
            if let Some(e) = chosen(ui, "In this program", Icon::Light, &now, false, &more, "Add a light", "No light of this project has a color temperature that can be changed.") {
                let mut d: Vec<i64> = list(x, "devices").iter().filter_map(Value::as_i64).collect();
                match e { Edit::Add(n) => d.push(n), Edit::Remove(n) => d.retain(|v| *v != n), Edit::Volume(..) => {} }
                work.go(cx, save("devices", json!(d)))
            }
            small(ui, "A light follows one program at a time. One that is switched or dimmed by hand stops following until it is turned off and on again.");
        }));
    }
}
/// The steps of a custom program, in the order of the day.
fn steps(ui: &mut Ui, cx: &mut Cx, work: &mut Work, now: &[Value], whites: (i64, i64), save: &dyn Fn(&str, Value) -> Plan) {
    ui.add_space(10.0);
    controls::heading(ui, "Steps");
    let mut new = None;
    let with = |n: usize, k: &str, v: Value| { let mut a = now.to_vec(); a[n][k] = v; a };
    egui::Grid::new("steps").spacing([18.0, 4.0]).show(ui, |ui| {
        for t in ["Time", "Brightness", "Color temperature"] { controls::hint(ui, t); }
        ui.end_row();
        for (n, e) in now.iter().enumerate() {
            if let Some(t) = controls::typed(ui, &format!("Time of step {}", n + 1), &clock(s(e, "time")), "", 90.0) { match plain(&t) { Some(t) => new = Some(with(n, "time", t.into())), None => crate::parts::wrong(cx.ctx, "Write the time as 7:00 AM.") } }
            for (k, t, unit, lo, hi) in [("brightness", "Brightness", "%", 1, 100), ("white", "Color temperature", "K", whites.0, whites.1)] {
                ui.horizontal(|ui| {
                    if let Some(v) = controls::typed(ui, &format!("{t} of step {}", n + 1), &i(e, k).to_string(), "", 64.0) { match v.trim().parse::<i64>() { Ok(v) if (lo..=hi).contains(&v) => new = Some(with(n, k, json!(v))), _ => crate::parts::wrong(cx.ctx, format!("{t} goes from {lo} to {hi}.")) } }
                    controls::hint(ui, unit);
                });
            }
            if now.len() > 2 && controls::icon_button(ui, Icon::Close, &format!("Take step {} out", n + 1)).clicked() { let mut a = now.to_vec(); a.remove(n); new = Some(a) }
            ui.end_row();
        }
    });
    // The new one stands in the middle of the longest time without a step, so it never has the time of another.
    if controls::button(ui, Icon::Add, "Add a step").clicked() { let mut a = now.to_vec(); a.push(between(now)); new = Some(a) }
    if let Some(a) = new { work.go(cx, save("steps", json!(a))) }
}
/// What the agent takes when no light says less.
const WHITES: (i64, i64) = (1000, 7000);
/// The whites that every light of the program can show, as far as they have said it.
fn whites(cx: &Cx, x: &Value) -> (i64, i64) {
    let known: Vec<Value> = list(x, "devices").iter().filter_map(|d| cx.ops.read::<Value>("navigator", "light_colors", json!({ "id": d })).value).map(|v| v["whites"].clone()).collect();
    shared(&known)
}
fn shared(known: &[Value]) -> (i64, i64) {
    let both = known.iter().filter_map(|w| w[0].as_i64().zip(w[1].as_i64())).fold(WHITES, |a, w| (a.0.max(w.0), a.1.min(w.1)));
    if both.0 < both.1 { both } else { WHITES }
}
/// What a running program does at this moment: "Now: 62%, 3400 K, 8 lights follow it".
fn now(x: &Value) -> Option<String> {
    let (level, white) = (x["brightness_now"].as_i64()?, x["white_now"].as_i64().filter(|k| *k > 0)?);
    let n = list(x, "following").len();
    Some(format!("Now: {}, {white} K, {}", kit::say::volume(level), match n { 0 => "no light follows it".to_string(), 1 => "1 light follows it".into(), n => format!("{n} lights follow it") }))
}
fn between(now: &[Value]) -> Value {
    let mut at: Vec<(i64, &Value)> = now.iter().filter_map(|e| Some((parse_time(s(e, "time"))? as i64, e))).collect();
    at.sort_by_key(|x| x.0);
    let gap = |n: usize| if n + 1 < at.len() { at[n + 1].0 - at[n].0 } else { at[0].0 + 1440 - at[n].0 };
    let n = (0..at.len()).max_by_key(|n| gap(*n)).unwrap_or(0);
    let m = (at[n].0 + gap(n) / 2) % 1440;
    json!({ "time": format!("{:02}:{:02}", m / 60, m % 60), "brightness": at[n].1["brightness"], "white": at[n].1["white"] })
}
#[cfg(test)]
mod tests {
    use area::json;
    #[test]
    fn a_program_says_what_it_does_now_and_which_whites_its_lights_have() {
        assert_eq!(super::now(&json!({ "brightness_now": 62, "white_now": 3400, "following": [31, 32] })).as_deref(), Some("Now: 62%, 3400 K, 2 lights follow it"));
        assert_eq!(super::now(&json!({ "white_now": 3400 })), None);
        assert_eq!(super::shared(&[json!([2200, 6500]), json!(null), json!([2700, 9000])]), (2700, 6500));
        assert_eq!(super::shared(&[json!([2000, 2500]), json!([3000, 4000])]), super::WHITES, "nothing they share says nothing");
    }
    #[test]
    fn a_new_step_stands_where_there_is_most_room() {
        let day = [json!({ "time": "07:00", "brightness": 80, "white": 2700 }), json!({ "time": "19:00", "brightness": 40, "white": 2400 })];
        // 7 PM to 7 AM is as long as the day; past midnight it goes on.
        let s = super::between(&[day[0].clone(), json!({ "time": "17:00", "brightness": 40, "white": 2400 })]);
        assert_eq!((s["time"].as_str(), s["white"].as_i64()), (Some("00:00"), Some(2400)));
        assert_eq!((super::clock("19:30"), super::plain("7 pm")), ("7:30 PM".into(), Some("19:00".into())));
    }
}
