//! The fields of one action.
use crate::data::{Act, Field, Rows, Target};
use area::{Ops, Value, json};
use kit::{Icon, controls, pickers};
use egui::Ui;

/// Draws them, changes `values`. Answers true when something was changed. `open`: open the list where an entry is still
/// to be picked.
pub fn show(ui: &mut Ui, ops: &Ops, act: &Act, values: &mut Value, rows: &Rows, open: bool) -> bool {
    if !values.is_object() { *values = act.defaults() }
    let mut changed = false;
    for f in &act.fields {
        let label = if f.label.is_empty() { " " } else { &f.label };
        // Chosen in a window that asks the driver. It sets the value and, beside it, what the value is called.
        if f.kind == "browse" {
            let ways: Vec<(String, String)> = f.filters.iter().map(|c| (text(&c.value), c.label.clone())).collect();
            let b = ui_script::pick::Browsed { device: act.device, command: act.key.strip_prefix("dw:").unwrap_or(&act.key), name: &f.name, label: name(f), search: f.search, filters: &ways };
            ui.push_id(&f.name, |ui| controls::row(ui, label, |ui| changed |= ui_script::pick::field(ui, ops, &b, values)));
            continue;
        }
        ui.push_id(&f.name, |ui| controls::row(ui, label, |ui| {
            let v = values.as_object_mut().expect("made above").entry(f.name.clone()).or_insert(Value::Null);
            let by_var = v.get("variable").is_some();
            if f.allow_variable {
                let tip = if by_var { "Type a value instead" } else { "Take the value from a variable" };
                if controls::icon_toggle(ui, Icon::Variable, &format!("{tip} ({})", name(f)), by_var).clicked() { *v = if by_var { act.defaults()[&f.name].clone() } else { json!({ "variable": null }) }; changed = true }
            }
            if v.get("variable").is_some() { changed |= variable(ui, f, v, rows) } else { changed |= one(ui, ops, act, f, v, open) }
        }));
    }
    // What day and night are, at this house today.
    if let Some(t) = ui_script::shared::sun_hint(ops, &act.key) { controls::hint(ui, &t); }
    changed
}
fn name(f: &Field) -> &str { if f.label.is_empty() { &f.name } else { &f.label } }

fn variable(ui: &mut Ui, f: &Field, v: &mut Value, rows: &Rows) -> bool {
    let w = &v["variable"];
    let mut now = w["device"].as_i64().zip(w["id"].as_i64()).map(|(d, i)| crate::data::var_row(d, i));
    if !pickers::pick(ui, &f.name, &mut now, &rows.vars, "Pick a variable", 0.0) { return false }
    let Some(Target { device, variable: Some(id) }) = now.and_then(|n| rows.target.get(&n)) else { return false };
    *v = json!({ "variable": { "device": device, "id": id } });
    true
}

fn one(ui: &mut Ui, ops: &Ops, act: &Act, f: &Field, v: &mut Value, open: bool) -> bool {
    match f.kind.as_str() {
        "int" | "float" => {
            let whole = f.kind == "int";
            let mut n = v.as_f64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0.0);
            let (lo, hi) = (f.min.unwrap_or(f64::MIN), f.max.unwrap_or(f64::MAX));
            let mut r = false;
            // A slider only where every value on it can be hit.
            if hi - lo > 0.0 && hi - lo <= 360.0 {
                ui.spacing_mut().slider_width = (ui.available_width() - 110.0).clamp(60.0, 260.0);
                let s = controls::slider(ui, egui::Slider::new(&mut n, lo..=hi).show_value(false).step_by(if whole { 1.0 } else { 0.0 }));
                r |= controls::named(s, &format!("{} slider", name(f))).changed();
            }
            // Wide enough to hit, also while it holds one digit.
            ui.spacing_mut().interact_size.x = 84.0;
            let mut d = egui::DragValue::new(&mut n).range(lo..=hi);
            if whole { d = d.fixed_decimals(0) }
            if !f.unit.is_empty() { d = d.suffix(if f.unit == "%" { "%".into() } else { format!(" {}", f.unit) }) }
            r |= controls::named(ui_script::shared::number(ui, d, lo, hi, &f.unit), name(f)).changed();
            if r || v.is_null() { *v = if whole { json!(n.round() as i64) } else { json!(n) } }
            r
        }
        "list" if !f.pick.is_empty() => {
            let items: Vec<_> = f.options.iter().enumerate().map(|(i, o)| pickers::Item::new(i as i64, o.label.clone(), "", Icon::None)).collect();
            let mut now = f.options.iter().position(|o| o.value == *v || !v.is_null() && text(&o.value) == text(v)).map(|i| i as i64);
            let me = ui.scope_id().with(("pick", f.name.as_str()));
            let hit = pickers::pick(ui, &f.name, &mut now, &items, &crate::data::ask(&f.pick), 0.0);
            if open && now.is_none() && let Some(r) = ui.ctx().read_response(me) { egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r)) }
            if hit && let Some(i) = now { *v = f.options[i as usize].value.clone() }
            hit
        }
        "list" => list(ui, f, v, &f.options.iter().map(|o| (o.value.clone(), if o.label.is_empty() { text(&o.value) } else { o.label.clone() })).collect::<Vec<_>>()),
        "dynamic_list" => {
            // The driver says what there is to pick, when it is asked.
            let command = act.key.strip_prefix("dw:").unwrap_or(&act.key);
            let l = ops.read::<Value>("programming", "param_list", json!({ "device": act.device, "command": command, "param": f.name }));
            if l.value.is_none() && l.error.is_none() { kit::states::busy(ui); controls::hint(ui, "Asking the driver..."); return false }
            let items: Vec<(Value, String)> = l.value.iter().flat_map(|v| v["items"].as_array().cloned().unwrap_or_default()).map(|i| (i.clone(), text(&i))).collect();
            if items.is_empty() { let r = typed(ui, f, v, "The driver gave no list. Type it."); if let Some(e) = l.error { controls::hint(ui, &e.message); } return r }
            list(ui, f, v, &items)
        }
        "time" => {
            let mut m = v.as_str().and_then(pickers::parse_time).unwrap_or(18 * 60);
            let r = pickers::time(ui, name(f), &mut m);
            if r || v.is_null() { *v = json!(format!("{:02}:{:02}", m / 60, m % 60)) }
            r
        }
        _ if act.key == "email.write" && f.name == "to" => ui.vertical(|ui| {
            let r = typed(ui, f, v, "name@example.com");
            let mut t = text(v);
            let add = ui_script::shared::known_address(ui, &ui_script::shared::addresses(ops, &t).0, &mut t);
            if add { *v = json!(t) }
            r || add
        }).inner,
        "date" => { let mut t = if v.is_null() { String::new() } else { text(v) }; let r = ui_script::date::date(ui, name(f), &mut t); if r { *v = json!(t) } r }
        "color" => {
            // Six letters, or red, green and blue as three numbers: it stays the way it came.
            let s = v.as_str().unwrap_or("0000ff");
            let three: Vec<u8> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let mut c = if let [r, g, b] = three[..] { egui::Color32::from_rgb(r, g, b) } else { egui::Color32::from_hex(&format!("#{}", s.trim_start_matches('#'))).unwrap_or(egui::Color32::BLUE) };
            let r = pickers::color(ui, name(f), &mut c);
            if r || v.is_null() { *v = json!(if three.len() == 3 { format!("{},{},{}", c.r(), c.g(), c.b()) } else { format!("{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()) }) }
            r
        }
        "several" => several(ui, f, v),
        "variable" => { *v = json!({ "variable": null }); false }
        _ => typed(ui, f, v, ""),
    }
}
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
        if pickers::pick(ui, &f.name, &mut add, &left, if before.is_empty() { "Pick one or more" } else { "Add another one" }, 0.0) && let Some(i) = add { now.push(text(&f.options[i as usize].value)) }
    });
    if v.is_null() || now != before { *v = json!(now.join(",")) }
    now != before
}
pub fn text(v: &Value) -> String { v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()) }

fn typed(ui: &mut Ui, f: &Field, v: &mut Value, hint: &str) -> bool {
    let mut t = if v.is_null() { String::new() } else { text(v) };
    let r = controls::named(controls::field(ui, &mut t, hint, 0.0), name(f)).changed();
    if r || v.is_null() { *v = json!(t) }
    r
}
fn list(ui: &mut Ui, f: &Field, v: &mut Value, options: &[(Value, String)]) -> bool {
    if options.len() <= 8 {
        let all: Vec<(Value, &str)> = options.iter().map(|(v, l)| (v.clone(), l.as_str())).collect();
        return controls::choice(ui, name(f), v, &all, 0.0);
    }
    let items: Vec<_> = options.iter().enumerate().map(|(i, (_, l))| pickers::Item::new(i as i64, l.clone(), "", Icon::None)).collect();
    let mut now = options.iter().position(|(o, _)| o == v).map(|i| i as i64);
    let hint = if v.is_null() { format!("Pick {}", name(f).to_lowercase()) } else { text(v) };
    if pickers::pick(ui, &f.name, &mut now, &items, &hint, 0.0) { if let Some(i) = now { *v = options[i as usize].0.clone(); return true } }
    false
}
