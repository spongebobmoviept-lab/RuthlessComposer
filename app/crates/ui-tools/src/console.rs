//! Every call the controller knows, by hand. Reads are sent at once; anything else is asked first.
use crate::{Made, Page, Saves, text, title};
use area::{Cx, Job, Value, json};
use egui::{Context, Ui};
use kit::{Ask, Column, Icon, Size, Table, code, controls, pane, pickers, split, states, theme};

#[derive(Clone, Copy, PartialEq, Default)]
enum List { #[default] Calls, Device }
#[derive(Clone, Copy, PartialEq, Default)]
enum Shape { #[default] Xml, Json, Sent }

#[derive(Default)]
pub struct Console {
    list: List,
    tables: [Table; 2],
    calls: [Made<Value, Vec<Known>>; 2],
    /// What is filled in now, for this call.
    of: String,
    fields: Vec<(String, String, String, bool)>,
    device: Option<i64>,
    items: Made<Value, Vec<kit::Item>>,
    job: Option<Job>,
    ask: Option<Ask<(&'static str, Value)>>,
    reply: Option<Value>,
    shape: Shape,
    shown: String,
    shown_as: Option<Shape>,
}
#[derive(Default, Clone)]
struct Known { name: String, params: Vec<(String, String, bool)>, risk: String, reason: String, proven: bool, about: String, group: String, /// It goes to the controller itself: there is no device to choose.
    direct: bool }

impl Console {
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, saves: &mut Saves) {
        if let Some(r) = self.job.as_mut().and_then(Job::take) { self.job = None; match r { Ok(v) => { self.reply = Some(v); self.shown_as = None } Err(e) => crate::oops::error(cx, &e) } }
        title(ui, Page::Console, |_| {});
        let [left, right] = split::columns(ui, "console", [Size::Fixed(300.0, 200.0), Size::Rest(320.0)]);
        let n = self.list as usize;
        let answer = cx.read("tools", ["methods", "device_commands"][n], json!({}));
        pane(ui, left, |ui| {
            controls::toolbar(ui, |ui| { controls::segments(ui, &mut self.list, &[(List::Calls, "Director"), (List::Device, "Devices and agents")]); });
            controls::toolbar(ui, |ui| { controls::search(ui, &mut self.tables[n].filter, "Search", 0.0); });
            let Some(v) = crate::oops::Tell::tell(answer, ui, cx.ops, ["tools/methods", "tools/device_commands"][n], "Reading the list...") else { return };
            let known = self.calls[n].get(&v, |v| if n == 0 { calls(v) } else { commands(v) });
            let c = theme::colors();
            let cols = [Column::new("name", "Name", 200.0).grow(), Column::new("group", if n == 0 { "What it does" } else { "For" }, 120.0)];
            ui.push_id(n, |ui| self.tables[n].view(&cols, known.len(), |r| r as i64).single().empty("Nothing has this name")
                .text(|r, k| if k == 0 { known[r].name.as_str().into() } else { known[r].group.as_str().into() })
                .icon(|r| match known[r].risk.as_str() { "read" => (Icon::Eye, Some(c.ok)), "danger" => (Icon::Warning, Some(c.danger)), _ => (Icon::Edit, Some(c.warn)) }).show(ui));
        });
        pane(ui, right, |ui| {
            let Some(k) = self.tables[n].one().and_then(|r| self.calls[n].made.get(r as usize)).cloned() else { return states::empty(ui, Icon::Command, "Nothing selected", "Select a call at the left. The green ones only read.") };
            let tag = format!("{n}{}", k.name);
            if self.of != tag { self.fields = k.params.iter().map(|(a, t, need)| (a.clone(), t.clone(), String::new(), *need)).collect(); self.of = tag; self.reply = None; self.shown_as = None }
            controls::pane_title(ui, &k.name, |ui| {
                let c = theme::colors();
                controls::badge(ui, match k.risk.as_str() { "read" => "Only reads", "danger" => "Dangerous", _ => "Changes something" }, match k.risk.as_str() { "read" => c.ok, "danger" => c.danger, _ => c.warn });
                if !k.proven { controls::badge(ui, "Not tried yet", c.muted).on_hover_text("Its name and fields are known, but it has not been run and checked by this program's makers"); }
            });
            controls::padded(ui, |ui| {
                if !k.about.is_empty() { controls::hint(ui, &k.about); }
                if n == 1 && !k.direct {
                    if let Some(v) = cx.read("tools", "items", json!({})).value {
                        let items = self.items.get(&v, |v| v["items"].as_array().into_iter().flatten().map(|i| kit::Item::new(i["id"].as_i64().unwrap_or(0), text(&i["name"]), text(&i["room"]), Icon::Device)).collect());
                        if self.device.is_none() { self.device = cx.shared.items.first().copied() }
                        controls::row(ui, "Send to", |ui| pickers::pick(ui, "console-device", &mut self.device, items, "Choose a device or agent", 0.0));
                    }
                }
                for (name, ty, value, need) in &mut self.fields {
                    let label = if *need { format!("{name} (needed)") } else { name.clone() };
                    controls::row(ui, &label, |ui| controls::named(controls::field(ui, value, hint_of(ty), 0.0), name));
                }
                if self.fields.is_empty() { controls::hint(ui, "This call has no fields."); }
                let missing = self.fields.iter().find(|f| f.3 && f.2.trim().is_empty()).map(|f| format!("{} is needed", f.0));
                let off = if self.job.is_some() { "Waiting for the reply".to_string() } else if n == 1 && !k.direct && self.device.is_none() { "Choose where to send it first".into() } else { missing.unwrap_or_default() };
                ui.add_space(theme::sizes().pad);
                if controls::button_with(ui, Icon::Play, if k.risk == "read" { "Send" } else { "Send..." }, controls::Tone::Primary, off.is_empty(), &off).clicked() { self.send(&k, cx) }
            });
            let Some(r) = &self.reply else { return if self.job.is_some() { states::loading(ui, "Waiting for the controller...") } };
            controls::toolbar(ui, |ui| {
                controls::segments(ui, &mut self.shape, &[(Shape::Xml, "Reply"), (Shape::Json, "As JSON"), (Shape::Sent, "What was sent")]);
                controls::hint(ui, &format!("{} ms, {}", r["ms"], crate::size(r["bytes"].as_f64().unwrap_or(0.0))));
                if controls::icon_button(ui, Icon::Copy, "Copy").clicked() { ui.ctx().copy_text(self.shown.clone()) }
                if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { saves.start(cx, &format!("{}.txt", k.name), self.shown.clone()) }
            });
            if let Some(f) = r["fault"].as_str() { states::note(ui, Icon::Error, &format!("The controller refused it: {f}")) }
            else if r["empty"] == true { states::note(ui, Icon::Info, "The reply is empty. Director answers like this too when it does not know a field, so it is no proof that something happened.") }
            for w in r["warnings"].as_array().into_iter().flatten() { states::note(ui, Icon::Warning, &text(w)) }
            if self.shown_as != Some(self.shape) {
                self.shown_as = Some(self.shape);
                self.shown = match self.shape { Shape::Xml => text(&r["raw"]).replace("><", ">\n<"), Shape::Json => serde_json::to_string_pretty(&r["json"]).unwrap_or_default(), Shape::Sent => text(&r["request"]) };
            }
            code::editor(ui, "reply", &mut self.shown, if self.shape == Shape::Json { code::Lang::Json } else { code::Lang::Xml }, false);
        });
    }

    fn send(&mut self, k: &Known, cx: &mut Cx) {
        let params: Vec<Value> = self.fields.iter().filter(|f| f.3 || !f.2.is_empty()).map(|(n, t, v, _)| json!({ "name": n, "type": t, "value": v })).collect();
        let (op, mut args) = if self.list == List::Calls { (if k.risk == "read" { "query" } else { "call" }, json!({ "method": k.name, "params": params })) } else { ("device_command", json!({ "device_id": if k.direct { Some(0) } else { self.device }, "command": k.name, "params": params })) };
        self.reply = None;
        if k.risk == "read" { self.job = Some(cx.run("tools", op, args)); return }
        args["confirm"] = json!(true);
        if k.risk == "danger" { args["confirm_danger"] = json!(true) }
        let ask = format!("{} It goes to the controller as it is, without the checks the other screens do, and Undo cannot take it back.", k.reason);
        self.ask = Some(Ask::danger(format!("Send {}?", k.name), ask, "Send", (op, args)));
    }
    pub fn dialogs(&mut self, ctx: &Context, cx: &mut Cx) { if let Some(((op, args), _)) = Ask::show(&mut self.ask, ctx) { self.job = Some(cx.run("tools", op, args)) } }
}

/// What to type for a parameter of this type.
fn hint_of(ty: &str) -> &'static str { match ty.to_lowercase().as_str() { "ulong" | "long" | "int" | "uint" | "integer" | "number" => "A number", "bool" | "boolean" => "True or False", "xml" | "xmltree" => "XML", _ => "Text" } }
fn calls(v: &Value) -> Vec<Known> {
    v["methods"].as_array().into_iter().flatten().map(|m| Known {
        name: text(&m["name"]), params: m["params"].as_array().into_iter().flatten().map(|p| (text(&p["name"]), text(&p["type"]), p["required"] == true)).collect(),
        risk: text(&m["risk"]), reason: text(&m["risk_reason"]), proven: m["status"].as_str().is_some_and(|s| s.contains("verified") || s.contains("proven") || s.contains("confirmed")), about: text(&m["note"]), group: match m["risk"].as_str() { Some("read") => "Reads", Some("danger") => "Dangerous", _ => "Changes" }.into(), direct: false,
    }).collect()
}
/// What is worth knowing about a command of a device or agent: where it really goes, and how it was tried.
fn said_about(via: &str, tried: &str) -> String {
    let mut out = Vec::new();
    if !via.is_empty() && via != "SendToDevice" { out.push(format!("This one goes to the controller itself ({via}), the way Composer sends it. No device or agent takes it.")) }
    if !tried.is_empty() { out.push(format!("Tried: {tried}.")) }
    out.join(" ")
}
fn commands(v: &Value) -> Vec<Known> {
    v["commands"].as_array().into_iter().flatten().map(|m| {
        let risk = text(&m["risk"]);
        Known {
            name: text(&m["name"]), params: m["params"].as_object().into_iter().flatten().map(|(k, t)| (k.clone(), text(t), false)).collect(),
            reason: if risk == "danger" { "This can break or remove something on the controller.".into() } else { "This changes something on the controller.".into() }, risk,
            proven: m["verified"] == true, about: said_about(&text(&m["via"]), &text(&m["how_verified"])), group: text(&m["for"]), direct: m["via"].as_str().is_some_and(|v| v != "SendToDevice"),
        }
    }).collect()
}
