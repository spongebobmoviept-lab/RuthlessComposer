//! The papers of a house as they come out of the printer: for the people who put it in, or for the people who live there.
use area::{Cx, Value, json};
use egui::{Align, Layout, Ui};
use kit::split::{self, Size};
use kit::{Icon, controls, states};
use reader::{Paper, Reader};

#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
struct Made { file: String, pages: Vec<Chapter>, notes: Vec<String>, parts: Vec<Part> }
#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
struct Chapter { title: String, page: usize }
/// Something that can be in the guide. `there`: this house has something for it.
#[derive(Clone, Default, serde::Deserialize)]
#[serde(default)]
struct Part { part: String, title: String, about: String, there: bool }

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Whom { #[default] Installers, Client }

/// One kind of paper on the screen. `last`: what stays there while a new one is made, and of which plan it is.
#[derive(Default)]
struct Kind { reader: Reader, last: Option<(String, Made)> }
#[derive(Default)]
pub struct Papers { pub whom: Whom, kinds: [Kind; 2] }

/// Whom the house belongs to, on the first page of the installers: by plan, on this computer only.
const FOR: &str = "plan.papers.for";
const OWNER: [(&str, &str, &str); 3] = [("customer", "Customer", "Name of the customer"), ("address", "Address", "Address of the house"), ("phone", "Phone", "Phone of the customer")];
fn words(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").replace("{CR}{LF}", ", ").replace("{LF}", ", ").replace("{CR}", ", ").trim().to_string() }
/// Name and phone of the dealer and the owner, as the connected project has them under Information.
fn project(cx: &Cx, who: &str) -> Option<Value> { if !cx.ops.is_connected() || !cx.ops.has("system") { return None } cx.ops.read::<Value>("system", "project", json!({})).value.map(|p| p["information"][who].clone()).filter(Value::is_object) }
/// The customer and the address OvrC has for the house that is open.
fn ovrc(cx: &Cx) -> Option<Value> {
    if !cx.ops.is_connected() || !cx.ops.has("ovrc") { return None }
    let h = cx.ops.read::<Value>("ovrc", "house", json!({})).value?;
    let v = json!({ "customer": words(&h["customer"], "display"), "address": words(&h, "address"), "phone": words(&h["customer"], "phone") });
    (!words(&v, "customer").is_empty() || !words(&v, "address").is_empty()).then_some(v)
}

/// What the client gets when nobody has chosen yet. What happens by itself is closest to programming, so it has to be asked for.
const USUAL: [&str; 5] = ["plans", "keypads", "lights", "scenes", "rooms"];

impl Papers {
    /// They are made anew whenever something in the plan has changed.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str) {
        let client = self.whom == Whom::Client;
        let parts: Vec<String> = cx.settings.get("plan.guide.parts").and_then(Value::as_array).map_or_else(|| USUAL.map(String::from).to_vec(), |v| v.iter().filter_map(|p| p.as_str().map(String::from)).collect());
        let from = cx.settings.get("plan.guide.from").and_then(Value::as_str).unwrap_or("").to_string();
        let owner = cx.settings.get(FOR).map_or(Value::Null, |v| v[name].clone());
        let mut args = if client { json!({ "name": name, "for": "client", "parts": parts, "from": from }) } else { json!({ "name": name }) };
        if !client { for (k, ..) in OWNER { let t = words(&owner, k); if !t.is_empty() { args[k] = json!(t) } } }
        let made = cx.ops.read::<Made>("plan", "papers", args);
        let k = &mut self.kinds[client as usize];
        if let Some(m) = &made.value { k.last = Some((name.to_string(), (**m).clone())) }
        let now = k.last.as_ref().filter(|l| l.0 == name).map(|l| l.1.clone());
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.whom, &[(Whom::Installers, "For the installers"), (Whom::Client, "For the customer")]);
            ui.add_space(6.0);
            // The button keeps its place; the chapters take what is left.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let why = if client { "For the people who live there: send it to them, it opens on every phone" } else { "For the people who put the house in: print it, or send it to them" };
                if ui.add_enabled_ui(now.is_some(), |ui| controls::button(ui, Icon::Save, "Save as a PDF...").on_hover_text(why)).inner.clicked() { k.reader.save_copy() }
                if made.busy && now.is_some() { states::busy(ui) }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                    for c in now.iter().flat_map(|m| &m.pages) { if controls::chip(ui, c.title.strip_prefix("Floor plan: ").unwrap_or(&c.title), false).clicked() { k.reader.go_to(c.page) } }
                });
            });
        });
        let Some(m) = now else { made.show(ui, cx.ops, if client { "Making the guide..." } else { "Making the printouts..." }); return };
        if let Some(e) = made.error.as_ref().filter(|_| !made.busy) { controls::padded(ui, |ui| states::note(ui, Icon::Warning, &format!("This is how it was before: {e}"))) }
        let title = format!("{name} - {}", if client { "Home Guide" } else { "Printouts" });
        // Somebody may have gone back to what it was a while ago, and that file is gone.
        if k.reader.paper().is_none_or(|p| p.path.as_os_str() != m.file.as_str()) && !made.busy && !m.file.is_empty() && !std::path::Path::new(&m.file).exists() { cx.ops.refresh("plan/papers") }
        k.reader.open(ui.ctx(), &Paper { id: format!("{} of {name}", if client { "guide" } else { "papers" }), title, path: m.file.clone().into(), format: "pdf".into(), stamp: 0 });
        if !client {
            let mut new = None;
            let [left, main] = split::columns(ui, "plan.papers", [Size::Fixed(236.0, 200.0), Size::Rest(300.0)]);
            split::pane(ui, left, |ui| kit::scroll(ui, "papers", |ui| controls::padded(ui, |ui| {
                controls::heading(ui, "On the first page");
                for (key, title, hint) in OWNER { controls::hint(ui, title); if let Some(t) = controls::typed(ui, hint, &words(&owner, key), hint, 0.0) { let mut o = if owner.is_object() { owner.clone() } else { json!({}) }; o[key] = json!(t.trim()); new = Some(o) } ui.add_space(3.0) }
                let theirs = project(cx, "owner").map(|o| json!({ "customer": words(&o, "name"), "address": words(&o, "address"), "phone": words(&o, "phone") })).filter(|o| OWNER.iter().any(|(k, ..)| !words(o, k).is_empty()));
                for (from, v) in [("the project", theirs), ("OvrC", ovrc(cx))] {
                    let Some(v) = v else { continue };
                    let says = OWNER.iter().map(|(k, ..)| words(&v, k)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
                    let same = OWNER.iter().all(|(k, ..)| words(&v, k).is_empty() || words(&v, k) == words(&owner, k));
                    if controls::button_with(ui, Icon::Download, &format!("Take it from {from}"), controls::Tone::Normal, !same, "It stands there already").on_hover_text(&says).clicked() { new = Some(v) }
                    if !same { controls::hint(ui, &says); }
                }
                controls::hint(ui, "It goes on these papers only, never into the plan.");
            })));
            if let Some(o) = new { let mut all = cx.settings.get(FOR).filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({})); all[name] = o; cx.settings.set(FOR, all) }
            split::pane(ui, main, |ui| { k.reader.show(ui); });
            return;
        }

        let [left, main] = split::columns(ui, "plan.guide", [Size::Fixed(258.0, 210.0), Size::Rest(300.0)]);
        split::pane(ui, left, |ui| kit::scroll(ui, "guide", |ui| controls::padded(ui, |ui| {
            controls::heading(ui, "What goes in it");
            for p in &m.parts {
                let mut on = p.there && parts.contains(&p.part);
                let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
                let r = ui.add_enabled_ui(p.there, |ui| controls::switch(ui, &mut on, &p.title)).inner;
                egui::Frame::new().inner_margin(egui::Margin { left: 43, bottom: 8, ..Default::default() }).show(ui, |ui| { controls::hint(ui, if p.there { &p.about } else { "This house has nothing for it yet" }); });
                ui.spacing_mut().item_spacing.y = gap;
                if r.changed() {
                    let want: Vec<&str> = m.parts.iter().map(|x| x.part.as_str()).filter(|x| if *x == p.part { on } else { parts.iter().any(|y| y == x) }).collect();
                    cx.settings.set("plan.guide.parts", json!(want));
                }
            }
            controls::heading(ui, "Who can they ask?");
            if let Some(t) = controls::typed(ui, "Your name and phone", &from, "Your name and phone", 0.0) { cx.settings.set("plan.guide.from", json!(t.trim())) }
            controls::hint(ui, "It stands on the first page. Leave it empty to say nothing.");
            // The dealer the project names, one click away.
            if let Some(d) = project(cx, "dealer") {
                let says = [words(&d, "name"), words(&d, "phone")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
                if !says.is_empty() && says != from && controls::button(ui, Icon::Download, &format!("Use {says}")).on_hover_text("The dealer this project names under Information").clicked() { cx.settings.set("plan.guide.from", json!(says)) }
            }
            if !m.notes.is_empty() {
                controls::heading(ui, "Before you send it");
                for n in &m.notes { states::note(ui, Icon::Info, n); ui.add_space(4.0) }
            }
            ui.add_space(8.0);
            controls::hint(ui, "Everything in it can be tapped, here too: a keypad on the floor plan leads to its buttons, and back.");
        })));
        split::pane(ui, main, |ui| { k.reader.show(ui); });
    }
}
