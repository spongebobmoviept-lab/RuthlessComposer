//! A value its driver lets one browse for (stations, playlists, favorites): what is chosen now, and the
//! window to choose another one. The driver is asked for one level at a time (op `custom_list`); a double
//! click opens a folder, Back goes up, and where the driver can search there is a field for words.
use area::{Ops, Value, json};
use egui::{Key, Sense, Ui, vec2};
use kit::controls::{self, Tone};
use kit::{Icon, Node, Tree, dialog};

/// What a browsed field needs to know of its action. `filters`: the ways the driver can search, `(key, label)`.
pub struct Browsed<'a> { pub device: i64, pub command: &'a str, pub name: &'a str, pub label: &'a str, pub search: bool, pub filters: &'a [(String, String)] }

/// The window while it is open.
#[derive(Clone, Default)]
struct Open { tree: Tree, /** The folder that is shown. At first it is the value chosen now. */ at: String, typed: String, search: String, filter: String, /** The answer the rows were made for. */ made: usize }

fn text(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() } }
/// The key under which the text of a chosen value stands beside it.
pub fn said_key(name: &str) -> String { format!("{name}:text") }

/// What is chosen, and "Choose...". True when another one was chosen: `values[name]` has its value and
/// `values["name:text"]` what it is called.
pub fn field(ui: &mut Ui, ops: &Ops, b: &Browsed, values: &mut Value) -> bool {
    let id = ui.scope_id().with(("browse", b.device, b.command, b.name));
    let now = text(&values[b.name]);
    let said = Some(text(&values[said_key(b.name).as_str()])).filter(|t| !t.is_empty()).unwrap_or_else(|| now.clone());
    if controls::named(controls::button(ui, Icon::Search, "Choose..."), &format!("Choose {}", b.label)).on_hover_text("Shows the list of the driver").clicked() {
        ui.data_mut(|d| d.insert_temp(id, Open { at: now.clone(), ..Default::default() }));
    }
    ui.add(egui::Label::new(if said.is_empty() { "Nothing chosen yet" } else { said.as_str() }).truncate());
    let Some(mut o) = ui.data(|d| d.get_temp::<Open>(id)) else { return false };

    let mut args = json!({ "device": b.device, "command": b.command, "param": b.name, "value": o.at });
    if !o.search.is_empty() { (args["search"], args["filter"]) = (json!(o.search), json!(o.filter)) }
    let answer = ops.read::<Value>("programming", "custom_list", args);
    let list = answer.value.clone();
    let items: Vec<Value> = list.as_ref().and_then(|l| l["items"].as_array().cloned()).unwrap_or_default();
    // Another answer: the rows start at the top, with what is chosen now selected.
    let stamp = list.as_ref().map_or(0, |l| std::sync::Arc::as_ptr(l) as usize);
    if o.made != stamp {
        (o.made, o.tree) = (stamp, Tree::default());
        if let Some(i) = items.iter().position(|x| x["current"] == true) { o.tree.select(i as i64) }
    }
    let nodes: Vec<Node> = items.iter().enumerate().map(|(i, x)| Node::new(i as i64, 0, text(&x["text"]), if x["folder"] == true { Icon::Folder } else { Icon::Music }).detail(if x["folder"] == true { "open with a double click" } else { "" })).collect();
    let picked = o.tree.one().and_then(|i| items.get(i as usize)).cloned();
    let can = picked.as_ref().is_some_and(|x| x["selectable"] == true);
    let back = list.as_ref().and_then(|l| l["back"].as_str().map(str::to_string));
    let searchable = b.search && list.as_ref().is_none_or(|l| l["searchable"] != false);

    let (mut go, mut choose, mut cancel, mut act) = (None::<String>, false, false, None::<i64>);
    let open = dialog::show(ui.ctx(), &format!("Choose {}", b.label), 480.0, |ui| {
        ui.horizontal(|ui| {
            if controls::button_with(ui, Icon::Left, "Back", Tone::Normal, back.is_some(), "This is the top of the list").clicked() { go = back.clone() }
            if controls::icon_button(ui, Icon::Refresh, "Ask the driver again").clicked() { ops.refresh("programming/custom_list") }
            if searchable {
                if b.filters.len() > 1 {
                    if o.filter.is_empty() { o.filter = b.filters[0].0.clone() }
                    let all: Vec<(String, &str)> = b.filters.iter().map(|(k, l)| (k.clone(), l.as_str())).collect();
                    if controls::choice(ui, "Search", &mut o.filter, &all, 150.0) { o.search = o.typed.trim().to_string() }
                }
                let r = controls::search(ui, &mut o.typed, &kit::keys::named("Words to look for, then Enter"), 0.0);
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) || o.typed.trim().is_empty() && !o.search.is_empty() { o.search = o.typed.trim().to_string() }
            }
        });
        ui.add_space(4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), Sense::hover());
        kit::pane(ui, rect, |ui| {
            if answer.show(ui, ops, "Asking the driver...").is_none() { return }
            let out = o.tree.view(&nodes).single().empty(if o.search.is_empty() { "The driver has nothing here" } else { "Nothing fits these words" }).show(ui);
            act = out.activated;
        });
        controls::hint(ui, match &picked { Some(x) if x["selectable"] == true => "Choose takes it.", Some(_) => "This is a folder: a double click opens it.", None => "Click one, then Choose. A double click opens a folder." });
    }, |ui| {
        if controls::button_with(ui, Icon::Check, "Choose", Tone::Primary, can, "Select one of the list first").clicked() { choose = true }
        if controls::button(ui, Icon::None, "Cancel").clicked() { cancel = true }
    });
    // A double click or Enter: into a folder, or take what is no folder.
    let mut take = if choose { picked.filter(|x| x["selectable"] == true) } else { None };
    if let Some(x) = act.and_then(|i| items.get(i as usize)) {
        if x["folder"] == true { if !text(&x["value"]).is_empty() { go = Some(text(&x["value"])) } } else if x["selectable"] == true { take = Some(x.clone()) }
    }
    if let Some(to) = go { (o.at, o.typed, o.search) = (to, String::new(), String::new()) }
    if let Some(x) = take {
        let Some(all) = values.as_object_mut() else { return false };
        all.insert(b.name.to_string(), json!(text(&x["value"])));
        all.insert(said_key(b.name), json!(text(&x["text"])));
        ui.data_mut(|d| d.remove::<Open>(id));
        return true;
    }
    if cancel || !open { ui.data_mut(|d| d.remove::<Open>(id)); } else { ui.data_mut(|d| d.insert_temp(id, o)); }
    false
}
