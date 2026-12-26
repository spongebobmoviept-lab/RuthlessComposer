//! The fields of the selected line: the right control for each value, saved when it is finished.
use crate::data::{Acts, Field};
use area::{Cx, Value, json};
use egui::Ui;
use kit::{Icon, controls, pickers};

fn name(f: &Field) -> &str { if f.label.is_empty() { &f.name } else { &f.label } }
fn text(v: &Value) -> String { v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()) }

/// Draw them. True when something changed. `start`: the keyboard goes to the first number, all of it marked.
pub fn show(ui: &mut Ui, cx: &Cx, key: &str, device: i64, fields: &[Field], values: &mut Value, vars: &[(pickers::Item, i64, i64)], start: &mut bool) -> bool {
    let mut changed = false;
    for f in fields {
        // Chosen in a window that asks the driver. It sets the value and, beside it, what the value is called.
        if f.kind == "browse" {
            let ways: Vec<(String, String)> = f.filters.iter().map(|c| (text(&c.value), c.label.clone())).collect();
            let b = crate::pick::Browsed { device, command: key.strip_prefix("dw:").unwrap_or(key), name: &f.name, label: name(f), search: f.search, filters: &ways };
            ui.push_id(&f.name, |ui| controls::row(ui, name(f), |ui| changed |= crate::pick::field(ui, cx.ops, &b, values)));
            continue;
        }
        ui.push_id(&f.name, |ui| controls::row(ui, if f.label.is_empty() { " " } else { &f.label }, |ui| {
            let Some(all) = values.as_object_mut() else { return };
            let v = all.entry(f.name.clone()).or_insert_with(|| if f.kind == "date" { json!(crate::date::today()) } else { f.default.clone() });
            if f.kind == "variable" && v.get("variable").is_none() { *v = json!({ "variable": null }) }
            if f.allow_variable {
                let on = v.get("variable").is_some();
                if controls::icon_toggle(ui, Icon::Variable, &format!("{} ({})", if on { "Type a value instead" } else { "Take the value from a variable" }, name(f)), on).clicked() { *v = if on { if f.default.is_null() { json!("") } else { f.default.clone() } } else { json!({ "variable": null }) }; changed = true }
            }
            if v.get("variable").is_some() {
                let w = &v["variable"];
                let mut now = vars.iter().find(|x| Some(x.1) == w["device"].as_i64() && Some(x.2) == w["id"].as_i64()).map(|x| x.0.id);
                let items: Vec<pickers::Item> = vars.iter().map(|x| x.0.clone()).collect();
                if pickers::pick(ui, &f.name, &mut now, &items, "Pick a variable", 260.0) && let Some(x) = vars.iter().find(|x| Some(x.0.id) == now) { *v = json!({ "variable": { "device": x.1, "id": x.2 } }); changed = true }
                return;
            }
            changed |= one(ui, cx, key, device, f, v, start);
        }));
    }
    changed
}
fn one(ui: &mut Ui, cx: &Cx, key: &str, device: i64, f: &Field, v: &mut Value, start: &mut bool) -> bool {
    match f.kind.as_str() {
        "int" | "float" => {
            let whole = f.kind == "int";
            let mut n = v.as_f64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0.0);
            let (lo, hi) = (f.min.unwrap_or(f64::MIN), f.max.unwrap_or(f64::MAX));
            let mut r = false;
            if hi - lo > 0.0 && hi - lo <= 360.0 {
                ui.spacing_mut().slider_width = 180.0;
                r |= controls::named(controls::slider(ui, egui::Slider::new(&mut n, lo..=hi).show_value(false).step_by(if whole { 1.0 } else { 0.0 })), &format!("{} slider", name(f))).changed();
            }
            // Wide enough to hit, also while it holds one digit.
            ui.spacing_mut().interact_size.x = 84.0;
            let mut d = egui::DragValue::new(&mut n).range(lo..=hi);
            if whole { d = d.fixed_decimals(0) }
            if !f.unit.is_empty() { d = d.suffix(if f.unit == "%" { "%".into() } else { format!(" {}", f.unit) }) }
            let d = crate::shared::number(ui, d, lo, hi, &f.unit);
            if std::mem::take(start) {
                d.request_focus();
                let mut st = egui::TextEdit::load_state(ui.ctx(), d.id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(format!("{n}").chars().count()))));
                st.store(ui.ctx(), d.id);
            }
            r |= controls::named(d, name(f)).changed();
            if r { *v = if whole { json!(n.round() as i64) } else { json!(n) } }
            r
        }
        "list" => list(ui, f, v, &f.options.iter().map(|o| (o.value.clone(), o.label.clone())).collect::<Vec<_>>()),
        "dynamic_list" => {
            let l = cx.ops.read::<Value>("programming", "param_list", json!({ "device": device, "command": key.strip_prefix("dw:").unwrap_or(key), "param": f.name }));
            let items: Vec<(Value, String)> = l.value.iter().flat_map(|v| v["items"].as_array().cloned().unwrap_or_default()).map(|i| (i.clone(), text(&i))).collect();
            if l.busy && l.value.is_none() { kit::states::busy(ui) }
            if items.is_empty() { typed(ui, f, v) } else { list(ui, f, v, &items) }
        }
        "time" => {
            let mut m = v.as_str().and_then(pickers::parse_time).unwrap_or(18 * 60);
            let r = pickers::time(ui, name(f), &mut m);
            if r { *v = json!(format!("{:02}:{:02}", m / 60, m % 60)) }
            r
        }
        _ if key == "email.write" && f.name == "to" => ui.vertical(|ui| {
            let r = typed(ui, f, v);
            let mut t = if v.is_null() { String::new() } else { text(v) };
            let add = crate::shared::known_address(ui, &crate::shared::addresses(cx.ops, &t).0, &mut t);
            if add { *v = json!(t) }
            r || add
        }).inner,
        "date" => { let mut t = text(v); let r = crate::date::date(ui, name(f), &mut t); if r { *v = json!(t) } r }
        "color" => {
            // Six letters, or red, green and blue as three numbers: it stays the way it came.
            let s = v.as_str().unwrap_or("0000ff");
            let three: Vec<u8> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let mut c = if let [r, g, b] = three[..] { egui::Color32::from_rgb(r, g, b) } else { egui::Color32::from_hex(&format!("#{}", s.trim_start_matches('#'))).unwrap_or(egui::Color32::BLUE) };
            let r = pickers::color(ui, name(f), &mut c);
            if r { *v = json!(if three.len() == 3 { format!("{},{},{}", c.r(), c.g(), c.b()) } else { format!("{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()) }) }
            r
        }
        "several" => several(ui, f, v),
        _ => typed(ui, f, v),
    }
}
/// How many lines a field takes.
pub fn rows(key: &str, f: &Field, v: &Value) -> usize { if key == "email.write" && f.name == "to" { 2 } else if f.kind == "several" { 1 + v.as_str().unwrap_or("").split(',').filter(|x| !x.is_empty()).count() } else { 1 } }
/// More than one of a list. In the value they stand one after the other, with commas.
fn several(ui: &mut Ui, f: &Field, v: &mut Value) -> bool {
    let before: Vec<String> = v.as_str().unwrap_or("").split(',').filter(|x| !x.is_empty()).map(str::to_string).collect();
    let mut now = before.clone();
    ui.vertical(|ui| {
        for o in f.options.iter().filter(|o| before.contains(&text(&o.value))) {
            ui.horizontal(|ui| {
                if controls::icon_button(ui, Icon::Close, &format!("Take out {}", o.label)).clicked() { now.retain(|x| *x != text(&o.value)) }
                ui.label(&o.label);
            });
        }
        let left: Vec<_> = f.options.iter().enumerate().filter(|(_, o)| !before.contains(&text(&o.value))).map(|(i, o)| pickers::Item::new(i as i64, o.label.clone(), "", Icon::None)).collect();
        let mut add = None;
        if pickers::pick(ui, &f.name, &mut add, &left, if before.is_empty() { "Pick one or more" } else { "Add another one" }, 280.0) && let Some(i) = add { now.push(text(&f.options[i as usize].value)) }
    });
    if now != before { *v = json!(now.join(",")) }
    now != before
}
fn typed(ui: &mut Ui, f: &Field, v: &mut Value) -> bool {
    let mut t = if v.is_null() { String::new() } else { text(v) };
    let r = controls::named(controls::field(ui, &mut t, "", 320.0), name(f)).changed();
    if r { *v = json!(t) }
    r
}
fn list(ui: &mut Ui, f: &Field, v: &mut Value, options: &[(Value, String)]) -> bool {
    // An id is a number in one place and text in the other.
    let at = options.iter().position(|(o, _)| o == v || text(o) == text(v));
    if options.len() <= 8 {
        let all: Vec<(usize, &str)> = options.iter().enumerate().map(|(i, (_, l))| (i, l.as_str())).collect();
        let mut now = at.unwrap_or(usize::MAX);
        if controls::choice(ui, name(f), &mut now, &all, 240.0) { *v = options[now].0.clone(); return true }
        return false;
    }
    let items: Vec<pickers::Item> = options.iter().enumerate().map(|(i, (_, l))| pickers::Item::new(i as i64, l.clone(), "", Icon::None)).collect();
    let mut now = at.map(|i| i as i64);
    let hint = if at.is_none() && !v.is_null() { text(v) } else { format!("Pick {}", name(f).to_lowercase()) };
    if pickers::pick(ui, &f.name, &mut now, &items, &hint, 280.0) && let Some(i) = now { *v = options[i as usize].0.clone(); return true }
    false
}

/// The fields of an action, once they are known.
/// `Err(None)`: still being read.
pub fn of(cx: &Cx, a: &Value) -> Result<Vec<Field>, Option<String>> {
    let Some(key) = a["key"].as_str() else { return Ok(vec![]) };
    let flow = key.starts_with("flow.");
    let mut args = json!({ "id": if flow { crate::data::VARIABLES } else { a["device"].as_i64().unwrap_or(0) } });
    if let Some(v) = a["variable"].as_i64() { args["variable"] = json!(v) }
    let l = cx.ops.read::<Acts>("programming", "actions", args);
    let Some(r) = l.value else { return Err(l.error.map(|e| e.message.clone())) };
    let list = if flow { &r.flow } else { &r.actions };
    list.iter().find(|x| x.key == key && (flow || x.device == a["device"].as_i64().unwrap_or(0))).map(|x| x.fields.clone()).ok_or(Some("This device no longer offers this action. The line can still be moved, copied and deleted.".into()))
}
