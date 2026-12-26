//! Importing lighting scenes from a file: which scenes, under which names, and which light here stands
//! for which light there.
use crate::parts::cell;
use crate::work::{Plan, Then, Work, count, i, list, s};
use area::{Cx, Value, json};
use kit::controls::Tone;
use kit::pickers::{Item, pick};
use kit::{Icon, colors, controls, states};
use std::collections::{BTreeMap, BTreeSet};

/// A light of the file that stays out of the scenes.
const OUT: i64 = -1;
#[derive(Default)]
pub struct Bring { path: String, read: bool, take: BTreeSet<String>, names: BTreeMap<String, String>, lights: BTreeMap<String, Option<i64>> }
impl Bring {
    pub fn new(path: String) -> Bring { Bring { path, ..Bring::default() } }
    /// What the file and the project agree on is filled in; a scene whose name is taken gets another one.
    fn start(&mut self, f: &Value) {
        self.read = true;
        for x in list(f, "scenes") {
            let name = s(x, "name");
            self.take.insert(name.into());
            self.names.insert(name.into(), if x["taken"] == true { format!("{name} 2") } else { name.into() });
        }
        self.lights = list(f, "lights").iter().map(|l| (s(l, "key").to_string(), if s(l, "none").is_empty() { l["id"].as_i64() } else { Some(OUT) })).collect();
    }
    /// The lights the chosen scenes need.
    fn needed<'a>(&self, f: &'a Value) -> Vec<&'a Value> {
        let keys: BTreeSet<&str> = list(f, "scenes").iter().filter(|x| self.take.contains(s(x, "name"))).flat_map(|x| list(x, "lights")).filter_map(Value::as_str).collect();
        list(f, "lights").iter().filter(|l| keys.contains(s(l, "key"))).collect()
    }
    fn args(&self, f: &Value) -> Value {
        let needed = self.needed(f);
        let lights: BTreeMap<&str, Value> = needed.iter().filter_map(|l| self.lights.get(s(l, "key")).copied().flatten().map(|id| (s(l, "key"), if id == OUT { Value::Null } else { id.into() }))).collect();
        let names: BTreeMap<&String, &str> = self.names.iter().filter(|(a, b)| self.take.contains(*a) && a.as_str() != b.trim()).map(|(a, b)| (a, b.trim())).collect();
        json!({ "path": self.path, "scenes": self.take, "lights": lights, "names": names })
    }
    /// What still has to be filled in; empty when it can go.
    fn why(&self, f: &Value) -> String {
        if self.take.is_empty() { return "Choose a scene first".into() }
        if self.take.iter().any(|n| self.names.get(n).is_none_or(|t| t.trim().is_empty())) { return "Every scene needs a name".into() }
        let open = self.needed(f).iter().filter(|l| self.lights.get(s(l, "key")).copied().flatten().is_none()).count();
        if open > 0 { return format!("Choose what stands for {}, or leave it out", count(open, "load", "loads")) }
        String::new()
    }
    pub fn show(&mut self, cx: &mut Cx, work: &mut Work) -> bool {
        let r = cx.ops.read::<Value>("agents", "scene_file", json!({ "path": self.path }));
        if let Some(f) = r.value.as_deref().filter(|_| !self.read) { self.start(f) }
        let (mut yes, mut no) = (false, false);
        let f = r.value.clone().unwrap_or_default();
        let why = if r.value.is_none() { "The file is not read yet".to_string() } else { self.why(&f) };
        let open = crate::parts::window(cx.ctx, "Choose the scenes to import", 640.0, |ui| {
            if let Some(e) = &r.error { return states::note(ui, Icon::Warning, &e.message) }
            if r.value.is_none() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Reading the file..."); }); return }
            controls::hint(ui, &format!("From the project {}", if s(&f, "project").is_empty() { "without a name" } else { s(&f, "project") }));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(440.0).auto_shrink([false, true]).show(ui, |ui| {
                controls::heading(ui, "Scenes");
                for x in list(&f, "scenes") {
                    let name = s(x, "name");
                    ui.push_id(name, |ui| ui.horizontal(|ui| {
                        let mut on = self.take.contains(name);
                        if controls::switch_named(ui, &mut on, "", name).changed() { if on { self.take.insert(name.into()); } else { self.take.remove(name); } }
                        let to = self.names.entry(name.into()).or_default();
                        ui.add_enabled_ui(on, |ui| { let r = controls::field(ui, to, "Name", 260.0); controls::named(r, &format!("Name for {name}")) });
                        controls::hint(ui, &count(list(x, "lights").len(), "load", "loads"));
                        if x["taken"] == true { ui.label(egui::RichText::new("The project has one with this name").font(kit::theme::small()).color(colors().warn)); }
                    }));
                }
                let needed = self.needed(&f);
                let (same, ask): (Vec<&Value>, Vec<&Value>) = needed.into_iter().partition(|l| l["id"].is_i64());
                ui.add_space(12.0);
                controls::heading(ui, "Loads");
                if !same.is_empty() { controls::hint(ui, &format!("{} found here with the same name in the same room.", if ask.is_empty() { "All of them were".to_string() } else { count(same.len(), "was", "were") })); }
                for l in ask {
                    let key = s(l, "key");
                    ui.push_id(key, |ui| ui.horizontal(|ui| {
                        cell(ui, key, 230.0);
                        if !s(l, "none").is_empty() { controls::hint(ui, &format!("Stays out. {}", s(l, "none"))); return }
                        // The likely ones first.
                        let near = list(l, "near");
                        let mut items = vec![Item::new(OUT, "Leave it out", "", Icon::Close)];
                        items.extend(near.iter().chain(list(&f, "here").iter().filter(|h| (s(h, "kind") == "fan") == (s(l, "kind") == "fan") && !near.iter().any(|n| n["id"] == h["id"]))).map(|h| Item::new(i(h, "id"), s(h, "name"), s(h, "room"), if s(h, "kind") == "fan" { Icon::Fan } else { Icon::Light })));
                        pick(ui, &format!("Load for {key}"), self.lights.entry(key.into()).or_default(), &items, "Choose a load", 300.0);
                    }));
                }
            });
        }, |ui, enter| {
            yes = controls::button_with(ui, Icon::Download, "Import", Tone::Primary, why.is_empty(), &why).clicked() || enter && why.is_empty();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        if yes { work.go(cx, Plan::new("scene_import", self.args(&f), format!("Imported {}", count(self.take.len(), "scene", "scenes"))).then(Then::ShowScene).noted()) }
        open && !yes && !no
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file() -> Value {
        json!({ "project": "Beach House", "scenes": [{ "name": "Dinner", "lights": ["Kitchen > Pendants", "Den > Lamp"], "taken": true }, { "name": "Movie", "lights": ["Den > Lamp"], "taken": false }],
            "lights": [{ "key": "Kitchen > Pendants", "id": 30, "near": [] }, { "key": "Den > Lamp", "id": null, "near": [] }], "here": [] })
    }
    #[test]
    fn what_does_not_match_has_to_be_chosen() {
        let (f, mut b) = (file(), Bring::new("/x.scenes".into()));
        b.start(&f);
        assert_eq!(b.why(&f), "Choose what stands for 1 load, or leave it out");
        let mut fan = f.clone();
        fan["lights"][1]["none"] = json!("OS 3 takes no fans in scenes.");
        let mut other = Bring::new("/x.scenes".into());
        other.start(&fan);
        assert_eq!((other.why(&fan).as_str(), &other.args(&fan)["lights"]["Den > Lamp"]), ("", &Value::Null), "it stays out by itself");
        b.lights.insert("Den > Lamp".into(), Some(OUT));
        assert_eq!(b.why(&f), "");
        assert_eq!(b.args(&f), json!({ "path": "/x.scenes", "scenes": ["Dinner", "Movie"], "lights": { "Kitchen > Pendants": 30, "Den > Lamp": null }, "names": { "Dinner": "Dinner 2" } }));
        b.take.remove("Dinner");
        assert_eq!(b.args(&f), json!({ "path": "/x.scenes", "scenes": ["Movie"], "lights": { "Den > Lamp": null }, "names": {} }));
        b.take.clear();
        assert_eq!(b.why(&f), "Choose a scene first");
    }
}
