//! The pane at the right: everything about the selected driver, and what can be done with it.
use crate::Want;
use crate::data::{self, By, Entry, Held, Project, Row, Version};
use crate::find::{self, Around, row_menu, used_of};
use area::{Cx, Value, json};
use c4_area_drivers::library::compare_versions;
use std::cmp::Ordering;
use egui::{FontId, RichText, Ui, vec2};
use kit::controls::Tone;
use kit::theme::{semibold, small};
use kit::{Icon, Prop, Props, colors, controls, menu, sizes, states, tabs};

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { #[default] Info, Versions, Inside, Docs }
#[derive(Default)]
pub struct Detail { tab: Tab, grid: Props, page: Option<(String, kit::Doc)>, /** Files that were fetched from the controller by themselves: once is enough. */ brought: std::collections::BTreeSet<String> }

pub fn from_where(s: &str) -> &str { match s { "online" => "Online database", "controller" => "Copied from a controller", "import" => "Added by hand", "ours" => "Workshop", _ => "" } }

impl Detail {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, r: &Row, project: Option<&Project>, held: Option<&Held>, busy: bool, manage: bool) -> Option<Want> {
        let (c, z) = (colors(), sizes());
        let mut want = None;
        let e = &r.e;
        egui::Frame::new().inner_margin(egui::Margin { left: z.pad as i8, right: z.pad as i8, top: 12, bottom: 8 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                let icon = data::icon_of(e);
                let (b, _) = ui.allocate_exact_size(vec2(42.0, 42.0), egui::Sense::hover());
                ui.painter().rect_filled(b, egui::CornerRadius::same(9), icon.hue().gamma_multiply(0.15));
                icon.paint(ui.painter(), b.center(), 23.0, icon.hue());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| { if controls::icon_button(ui, Icon::Close, "Close this side").clicked() { want = Some(Want::Close) } ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(RichText::new(r.name()).font(FontId::new(z.title, semibold())).color(c.strong)).wrap());
                    ui.add(egui::Label::new(RichText::new(&e.file).font(small()).color(c.muted)).selectable(true).truncate());
                }); });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                // The blue button follows the tab: on the list of the project it updates, where drivers are looked for it adds.
                let update = |ui: &mut Ui, tone| r.used.is_some() && controls::button_with(ui, Icon::Upload, "Update Driver...", tone, !busy && r.built_in().is_empty(), if busy { "Working on it" } else { r.built_in() }).clicked();
                let add = |ui: &mut Ui, tone| { let (text, why) = find::add_words(r); controls::button_with(ui, Icon::Add, text, tone, why.is_empty() && !busy, if why.is_empty() { "Working on it" } else { why }).clicked() };
                let (mut up, mut new) = (false, false);
                if manage && r.used.is_some() { up = update(ui, Tone::Primary); new = add(ui, Tone::Normal) } else { new |= add(ui, Tone::Primary); up |= update(ui, Tone::Normal) }
                if up { want = Some(Want::Update(e.file.clone())) }
                if new { want = Some(find::add(r)) }
                let newer = r.online.as_ref().is_some_and(|o| r.here.as_ref().is_none_or(|h| data::newer(o, h)));
                if newer && controls::button_with(ui, Icon::Download, "Download to this computer", Tone::Normal, !busy, "Working on it").on_hover_text("The controller is not changed.").clicked() { want = Some(Want::Download(e.file.clone())) }
                let around = Around { held, used: used_of(project, &e.file), manage, beside: if r.used.is_some() { &["Add to a room...", "Add to the project", "Update Driver..."] } else { &["Add to a room...", "Add to the project"] } };
                menu::button(ui, Icon::More, "More", |ui| if let Some(w) = row_menu(ui, r, &around) { want = Some(w) });
                if busy { states::busy(ui) }
            });
        });
        let list = [(Tab::Info, "Info"), (Tab::Versions, "Versions"), (Tab::Inside, "What is in it"), (Tab::Docs, "Documentation")];
        tabs(ui, "driver", &mut self.tab, &list);
        let w = kit::scroll(ui, &format!("driver {} {}", e.file, self.tab as u8), |ui| controls::padded(ui, |ui| match self.tab {
            Tab::Info => self.about(ui, r, project, held),
            Tab::Versions => versions(ui, e, r, held),
            Tab::Inside => {
                if r.here.is_none() { return self.bring(ui, r, held, busy) }
                let v = cx.ops.read::<Value>("drivers", "file", json!({ "name": e.file })).show(ui, cx.ops, "Opening the driver...")?;
                inside(ui, &v["driver"], &v["lua"]);
                None
            }
            Tab::Docs => self.manual(ui, cx, r, held, busy),
        }));
        want.or(w)
    }

    /// What is in a driver can only be seen in its file. The controller's copy comes here by itself, once; the online one
    /// with a click.
    fn bring(&mut self, ui: &mut Ui, r: &Row, held: Option<&Held>, busy: bool) -> Option<Want> {
        let file = &r.e.file;
        let there = !r.e.file.is_empty() && (r.used.is_some() && r.built_in().is_empty() || held.is_some_and(|h| h.of(file).is_some()));
        if there && !busy && self.brought.insert(file.to_lowercase()) { return Some(Want::SaveHere(vec![file.clone()])) }
        if busy { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "The driver file comes to this computer..."); }); return None }
        controls::hint(ui, "This needs the driver file on this computer.");
        if there { return controls::button(ui, Icon::Backup, "Copy it from the controller").on_hover_text("The controller is not changed.").clicked().then(|| Want::SaveHere(vec![file.clone()])) }
        controls::button_with(ui, Icon::Download, "Download to this computer", Tone::Normal, r.online.is_some(), "Neither the controller nor the online list has this file").clicked().then(|| Want::Download(file.clone()))
    }
    /// The manual in the driver, from this computer or the controller; and without one the maker's guides.
    fn manual(&mut self, ui: &mut Ui, cx: &mut Cx, r: &Row, held: Option<&Held>, busy: bool) -> Option<Want> {
        let e = &r.e;
        // The file here is read as it is. Else the controller is asked for its copy; nothing is kept.
        let doc = if r.here.is_some() {
            cx.ops.read::<Value>("drivers", "file", json!({ "name": e.file })).show(ui, cx.ops, "Opening the driver...")?["documentation"].clone()
        } else if r.used.is_some() || held.is_some_and(|h| h.of(&e.file).is_some()) {
            let v = cx.ops.read::<Value>("system", "driver_doc", json!({ "file": e.file })).show(ui, cx.ops, "Reading the documentation from the controller...")?;
            let (kind, text) = (v["kind"].as_str().unwrap_or(""), v["content"].as_str().unwrap_or(""));
            if kind == "html" { json!({ "html": text }) } else { json!({ "text": text, "source": if kind == "markdown" { ".md" } else { "" } }) }
        } else { return self.bring(ui, r, held, busy) };
        if docs(ui, &mut self.page, &format!("{} {:?}", e.file, r.here), &doc) { return None }
        controls::hint(ui, "This driver has no documentation in it.");
        if !cx.ops.has("docs") { return None }
        let about = json!({ "file": e.file, "maker": e.manufacturer, "model": e.model, "name": r.name() });
        let found = cx.ops.read::<Value>("docs", "for_model", about.clone());
        // The maker's site takes many seconds to say what its list does not have. What the list has is here before that.
        let first = if found.value.is_none() && found.busy { let mut a = about; a["look"] = json!(false); cx.ops.read::<Value>("docs", "for_model", a).value } else { None };
        let looking = |ui: &mut Ui| { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for guides of this model..."); }); };
        let some = |v: &Value| ["guides", "more"].iter().any(|k| v[*k].as_array().is_some_and(|l| !l.is_empty()));
        let early = first.filter(|v| some(v));
        if early.is_some() { looking(ui) }
        let mut want = None;
        match (found.value.as_ref().or(early.as_ref()), &found.error) {
            (Some(v), _) => {
                let l: Vec<&Value> = v["guides"].as_array().into_iter().flatten().chain(v["more"].as_array().into_iter().flatten()).collect();
                if !l.is_empty() { controls::heading(ui, "Guides for this model") }
                for g in l.iter().take(20) {
                    let t = |k: &str| g[k].as_str().unwrap_or("");
                    if controls::link(ui, t("title")).on_hover_text(t("why")).clicked() { want = Some(Want::Guide(json!({ "id": t("id"), "title": t("title"), "link": t("link") }))) }
                }
                if l.is_empty() { controls::hint(ui, v["problem"].as_str().unwrap_or("No guide of this model was found either.")); }
            }
            (None, Some(_)) if !found.busy => { controls::hint(ui, "The guides could not be looked up."); }
            _ => looking(ui),
        }
        ui.add_space(6.0);
        if controls::button(ui, Icon::Search, "Look in Documentation").clicked() { want = Some(Want::GuidesOf(json!({ "maker": e.manufacturer, "model": e.model, "name": r.name(), "file": e.file }))) }
        want
    }

    /// Show the first tab again, where "Used by" stands.
    pub fn info(&mut self) { self.tab = Tab::Info }

    fn about(&mut self, ui: &mut Ui, r: &Row, project: Option<&Project>, held: Option<&Held>) -> Option<Want> {
        let e = &r.e;
        let (there, unused) = on_controller(r, held);
        let mut p = vec![Prop::read("Controller Version", &there).group("Versions")];
        if unused { p.push(Prop::read("Used by", "No device").group("Versions")) }
        p.push(Prop::read("Local Version", r.here.as_deref().unwrap_or("none")).group("Versions"));
        if let Some(o) = &r.online { p.push(Prop::read("Online Version", o).group("Versions")) }
        for (l, v) in [("Manufacturer", e.manufacturer.as_str()), ("Model", &e.model), ("Device Type", &r.kinds), ("Category", &e.categories.join(", ")), ("Control Method", &data::method(e)), ("Driver Creator", &e.creator), ("Modified Date", &kit::when::written(&e.modified)), ("Needs OS", &e.min_os), ("Replaces", &e.replaces.join(", ")), ("Certified", if e.certified { "Yes" } else { "" }), ("Test version", if e.beta { "Yes" } else { "" }), ("Lua code", if e.encrypted { "Locked by its author" } else { "" })] {
            if !v.is_empty() { p.push(Prop::read(l, v).group("Driver")) }
        }
        self.grid.show(ui, "about", &p);
        for n in &e.notes { states::note(ui, Icon::Info, n) }
        let mut want = None;
        let used: Vec<&By> = used_of(project, &e.file).into_iter().flat_map(|u| &u.used_by).collect();
        if !used.is_empty() {
            controls::heading(ui, "Used by");
            for b in used.iter().take(60) { ui.horizontal(|ui| { if controls::link(ui, &b.name).clicked() { want = Some(Want::Item(b.id, b.kind == "agent")) } if !b.room.is_empty() { controls::hint(ui, &b.room); } }); }
            if used.len() > 60 { controls::hint(ui, &format!("and {} more", used.len() - 60)); }
        }
        want
    }
}

/// The version the controller has of this driver, and whether it is there without a device that uses it.
pub fn on_controller(r: &Row, held: Option<&Held>) -> (String, bool) {
    match (&r.used, held.map(|h| h.of(&r.e.file))) {
        (Some(u), f) => (match data::other_file(&u.0, f.flatten().map(|f| f.version.as_str())) { Some(t) => format!("{t}, the devices run {}", u.0), None if u.0.is_empty() => "built in".into(), None => u.0.clone() }, false),
        (None, Some(Some(f))) => (if f.version.is_empty() { "no number".into() } else { f.version.clone() }, f.used == 0),
        (None, Some(None)) => ("none".into(), false),
        // Its list of files could not be read: only the project is known.
        (None, None) => ("not known".into(), true),
    }
}

/// How a version of this computer stands to the one on the controller: `None` when that has no number.
/// The words of the button that puts it there, and of the badge. `there`: the version of the file on the controller.
pub fn against(v: &Version, have: &str, there: Option<&str>, all: &[Version]) -> (Option<String>, &'static str) {
    if have.is_empty() { return (None, "") }
    let same = all.iter().filter(|x| compare_versions(&x.version, have).is_eq()).count();
    // The devices run another version than the file that lies there: each of the two has its own words.
    let other = data::other_file(have, there);
    let badge = if other.is_some_and(|t| compare_versions(&v.version, t).is_eq()) { SAME } else { "" };
    match compare_versions(&v.version, have) {
        Ordering::Greater => (Some(format!("Update to {}...", v.version)), badge),
        Ordering::Less => (Some(format!("Go back to {}...", v.version)), badge),
        Ordering::Equal if other.is_some() => (Some("Put this file on the controller...".into()), "the devices run this version"),
        Ordering::Equal if same == 1 => (None, "on the controller"),
        // Only the number is known of the controller's file, so with several of that number nobody can say which it is.
        Ordering::Equal => (Some("Put this file on the controller...".into()), SAME),
    }
}
const SAME: &str = "same number as on the controller";

fn versions(ui: &mut Ui, e: &Entry, r: &Row, held: Option<&Held>) -> Option<Want> {
    let there = held.and_then(|h| h.of(&e.file)).map(|f| f.version.as_str());
    let mut want = None;
    controls::hint(ui, if e.versions.is_empty() { "No version is on this computer yet." } else { "Kept on this computer." });
    let used = r.used.as_ref().map(|u| u.0.as_str());
    for (i, v) in e.versions.iter().enumerate() {
        ui.push_id(i, |ui| controls::card(ui, "", |ui| {
            let (button, badge) = used.map_or((None, ""), |have| against(v, have, there, &e.versions));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Version {}", if v.version.is_empty() { "?" } else { &v.version })).font(kit::theme::body_medium()).color(colors().strong));
                if i == 0 { controls::badge(ui, "newest", colors().accent); }
                if !badge.is_empty() { controls::badge(ui, badge, if button.is_none() { colors().green } else { colors().amber }); }
                if badge == SAME && used.is_some_and(|have| data::other_file(have, there).is_none()) { controls::badge(ui, "different file", colors().amber); }
            });
            let day = if v.added.is_empty() { kit::when::secs(v.mtime).date() } else { kit::when::written(&v.added) };
            controls::hint(ui, &[from_where(&v.source).to_string(), day, kit::say::size(v.size), if v.places > 1 { format!("In {} folders", v.places) } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
            ui.horizontal_wrapped(|ui| {
                // The number stands on the card. In the spoken name it stands too, so that the cards can be told apart.
                let named = |r: egui::Response, s: &str| if e.versions.len() > 1 { controls::named(r, &format!("{s} {}", v.version)) } else { r };
                match (&button, used) {
                    (Some(t), _) => if controls::button(ui, Icon::Upload, t).clicked() { want = Some(Want::Install { file: e.file.clone(), sha: v.sha.clone() }) },
                    (None, None) => { let r = controls::button(ui, Icon::Upload, "Put on the controller..."); if named(r, "Put on the controller...").clicked() { want = Some(Want::Install { file: e.file.clone(), sha: v.sha.clone() }) } }
                    _ => {}
                }
                if e.versions.len() > 1 { let r = controls::button(ui, Icon::Compare, "Compare...").on_hover_text("Shows what changed between two versions. Both can be chosen there."); if named(r, "Compare...").clicked() { want = Some(compare_with(&e.versions, i)) } }
                menu::button(ui, Icon::More, "More", |ui| {
                    if menu::item(ui, Icon::Copy, "Export Driver...", "").on_hover_text("Copies the driver file to a folder.").clicked() { want = Some(Want::CopyOut(e.file.clone(), v.sha.clone())) }
                    if menu::item(ui, Icon::Edit, "Copy Existing Driver...", "").on_hover_text("Makes your own copy of it, to edit in the Workshop.").clicked() { want = Some(Want::EditCopy(e.file.clone(), Some(v.path.clone()))) }
                });
            });
        }));
        ui.add_space(6.0);
    }
    if !e.versions.is_empty() { controls::hint(ui, "Every version is kept. Nothing is ever thrown away."); }
    want
}
/// The one before it, or for the oldest the newest.
fn compare_with(v: &[Version], i: usize) -> Want { let j = if i + 1 < v.len() { i + 1 } else { 0 }; let (old, new) = if j > i { (j, i) } else { (i, j) }; Want::Compare { versions: v.iter().map(|v| (v.version.clone(), v.path.clone())).collect(), a: old, b: new } }

fn inside(ui: &mut Ui, d: &Value, lua: &Value) {
    let t = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut any = false;
    for (key, title) in [("properties", "Properties"), ("actions", "Actions"), ("commands", "Commands"), ("conditionals", "Conditionals"), ("events", "Events"), ("variables", "Variables"), ("connections", "Connections")] {
        let Some(l) = d[key].as_array().filter(|l| !l.is_empty()) else { continue };
        any = true;
        egui::CollapsingHeader::new(format!("{title} ({})", l.len())).id_salt(key).default_open(matches!(key, "commands" | "events")).show(ui, |ui| for x in l.iter().take(500) {
            let more = match key {
                "properties" => { let c = x["items"].as_array().map(|i| i.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default(); if c.is_empty() { t(x, "default") } else { c } }
                "commands" => x["params"].as_array().map(|p| p.iter().map(|p| t(p, "name")).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                "connections" => format!("{}{}", t(x, "type_name"), if x["consumer"] == true { ", input" } else { "" }),
                "variables" => t(x, "type"),
                "actions" => String::new(),
                _ => t(x, "description"),
            };
            let name = t(x, "name");
            ui.horizontal_wrapped(|ui| { controls::value(ui, if name.is_empty() { "(no name)" } else { &name }); if !more.is_empty() && more != name { controls::hint(ui, &more); } });
        });
    }
    if !any { controls::hint(ui, "This driver lists nothing of its own: its type brings its commands."); }
    if let Some(n) = lua["note"].as_str() { states::note(ui, Icon::Lock, n) }
}
/// The driver's own manual, laid out once and kept while it is looked at. False: it has none.
fn docs(ui: &mut Ui, page: &mut Option<(String, kit::Doc)>, file: &str, d: &Value) -> bool {
    if page.as_ref().is_none_or(|p| p.0 != file) {
        let (text, html) = (d["text"].as_str().unwrap_or("").trim(), d["html"].as_str().filter(|h| !h.is_empty()));
        let from = d["source"].as_str().unwrap_or("").to_lowercase();
        *page = Some((file.to_string(), match html { Some(h) => kit::Doc::html(h), None if from.ends_with(".md") => kit::Doc::markdown(text), None => kit::Doc::plain(text) }));
    }
    match page.as_mut().map(|p| &mut p.1).filter(|p| !p.is_empty()) { Some(p) => { p.show(ui); true } None => false }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_button_of_a_version_says_the_direction() {
        let v = |n: &str, sha: &str| Version { version: n.into(), sha: Some(sha.into()), ..Default::default() };
        let all = [v("9", "a"), v("8", "b"), v("7", "c")];
        assert_eq!(against(&all[0], "8", None, &all), (Some("Update to 9...".into()), ""));
        assert_eq!(against(&all[1], "8", None, &all), (None, "on the controller"));
        assert_eq!(against(&all[2], "8", None, &all), (Some("Go back to 7...".into()), ""));
        // Two files with the controller's number: nobody can say which one it has.
        let all = [v("8", "a"), v("8", "b")];
        assert_eq!(against(&all[1], "8", None, &all), (Some("Put this file on the controller...".into()), "same number as on the controller"));
        assert_eq!(against(&all[0], "", None, &all), (None, ""));
        // The devices run 7 while the file there is 8.
        let all = [v("8", "a"), v("7", "b")];
        assert_eq!(against(&all[0], "7", Some("8"), &all), (Some("Update to 8...".into()), "same number as on the controller"));
        assert_eq!(against(&all[1], "7", Some("8"), &all), (Some("Put this file on the controller...".into()), "the devices run this version"));
    }
}
