//! The panes of the Media page, except the grid.
use super::data::{Counts, Device, Item, Library, Overview, Played, Recent, Room, Scan, Sessions, when, words};
use super::Want;
use area::{Cx, Value, json};
use egui::Ui;
use kit::controls::{self, Tone};
use kit::props::Kind;
use kit::{About, Column, Icon, Prop, Props, Table, pane, split, states, tabs};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab { #[default] Sources, Volumes, Now, Library }

#[derive(Default)]
pub struct Panes { tab: Tab, grid: Props, tables: BTreeMap<&'static str, Table>, room: Option<i64> }

const SOURCES: &[Column] = &[Column::new("name", "Device", 180.0).grow(), Column::new("room", "Room", 130.0), Column::new("kind", "Device Type", 150.0), Column::new("how", "Connection", 180.0)];
const DEVICES: &[Column] = &[Column::new("name", "Device", 190.0).grow(), Column::new("room", "Room", 140.0), Column::new("kind", "Device Type", 160.0), Column::new("driver", "Driver", 180.0).grow()];
const KEEPERS: &[Column] = &[Column::new("name", "Device", 190.0).grow(), Column::new("entries", "Entries", 130.0), Column::new("room", "Room", 140.0), Column::new("kind", "Device Type", 160.0), Column::new("driver", "Driver", 180.0).grow()];
/// Composer's own columns of a device's connections.
const POINTS: &[Column] = &[Column::new("name", "Name", 170.0).grow(), Column::new("kind", "Type", 84.0), Column::new("class", "Connection", 150.0), Column::new("side", "Input/Output", 104.0), Column::new("to", "Connected To", 220.0).grow()];
const ENTRIES: &[Column] = &[Column::new("title", "Title", 200.0).grow(), Column::new("list", "List", 90.0), Column::new("more", "Details", 260.0).grow()];
const PLAYED: &[Column] = &[Column::new("title", "Title", 200.0).grow(), Column::new("by", "Details", 170.0).grow(), Column::new("kind", "Type", 90.0), Column::new("from", "Service", 130.0), Column::new("rooms", "Rooms", 150.0), Column::new("when", "Last played", 140.0).unsorted()];

/// A connection as its driver names it, in words: `MEDIA_PLAYER` is "Media player", "HDMI 1" stays.
fn plain(name: &str) -> String {
    if !name.contains('_') { return name.to_string() }
    let low = name.replace('_', " ").to_lowercase();
    let mut c = low.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// Both agents of this page are the controller's own: nobody adds them.
const OWN: &str = "It is part of the controller's own software. When the controller has it, it shows here.";
const SCANS: About = About { icon: Icon::Search, title: "Media Scanning Options", what: "Which file storage the controller searches for music and movies, and how often.", when: "When new albums on a network drive do not show up in the house.", example: "", get: "The schedule, the storage devices, and which scanner the controller has." };
const HISTORY: About = About { icon: Icon::Clock, title: "Recently Played Manager", what: "What was played in every room, as the homeowner finds it back under Recently Played.", when: "To see whether a service or a station works, or to empty the list before a house is handed over.", example: "Turn off \"Keep a history\" in a house where nobody should see what was played.", get: "Title, service, rooms and time of each entry." };
/// A room that can play nothing yet leads to where it is connected.
fn no_source(ui: &mut Ui, room: i64, what: &str, wants: &mut Vec<Want>) {
    if states::offer(ui, Icon::AreaConnections, &format!("This room has no {what} source"), "Connect a device to the room's end-points, then it stands here.", &[(Icon::AreaConnections, "Connect one...")]).is_some() { wants.push(Want::Go { area: "connections", id: room }) }
}
const OPENS_DRIVERS: &str = "The button opens the list of drivers. Nothing is added yet.";
const ONLY_READ: &str = "This page can only be read here: how the schedule is set and a scan is started is not known yet. For those two, use Composer Pro.";

pub fn go(ui: &mut Ui, id: i64, room: bool, wants: &mut Vec<Want>) {
    if room && controls::icon_button(ui, Icon::AreaNavigator, "Show in Navigator").clicked() { wants.push(Want::Go { area: "navigator", id }) }
    if controls::icon_button(ui, Icon::AreaConnections, "Show in Connections").clicked() { wants.push(Want::Go { area: "connections", id }) }
    if controls::icon_button(ui, Icon::AreaSystem, "Show in System Design").clicked() { wants.push(Want::Go { area: "system", id }) }
}

impl Panes {
    pub fn reset(&mut self) { self.grid.reset() }
    fn items(&mut self, ui: &mut Ui, id: &'static str, cols: &'static [Column], list: &[Item], empty: &str, counts: Option<&Counts>, wants: &mut Vec<Want>) {
        let t = self.tables.entry(id).or_default();
        let out = ui.push_id(id, |ui| t.view(cols, list.len(), |r| list[r].id).single().text(|r, c| { let d = &list[r]; match cols[c].key { "name" => d.name.as_str().into(), "entries" => counts.and_then(|c| c.say(d.id)).unwrap_or_default().into(), "room" => d.at().into(), "kind" => d.kind.as_deref().unwrap_or("").into(), "driver" => d.driver.as_str().unwrap_or("").into(), _ => d.connection_label.as_str().into() } }).icon(|r| (list[r].icon(), None)).empty(empty).show(ui)).inner;
        if let Some(id) = out.activated { wants.push(Want::Open(id)) }
        out.menu(|ui, id| {
            if kit::menu::item(ui, Icon::Open, "Open", "Enter").clicked() { wants.push(Want::Open(id)) }
            if kit::menu::item(ui, Icon::AreaConnections, "Show in Connections", "").clicked() { wants.push(Want::Go { area: "connections", id }) }
            if kit::menu::item(ui, Icon::AreaSystem, "Show in System Design", "").clicked() { wants.push(Want::Go { area: "system", id }) }
        });
    }

    pub fn room(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64, busy: bool, wants: &mut Vec<Want>) {
        if self.room != Some(id) { self.room = Some(id); self.grid.reset() }
        let read = cx.ops.read::<Room>("media", "room", json!({ "id": id }));
        let name = read.value.as_ref().map_or("Room".to_string(), |r| r.name.clone());
        controls::pane_title(ui, &name, |ui| { go(ui, id, true, wants); if read.busy { states::busy(ui) } if let Some(r) = &read.value { controls::hint(ui, &r.location); } });
        let Some(r) = read.show(ui, cx.ops, "Asking the room what it can play...") else { return };
        tabs(ui, "media.room", &mut self.tab, &[(Tab::Sources, "Audio Video Devices"), (Tab::Volumes, "Volume Control"), (Tab::Now, "Now Playing"), (Tab::Library, "Stored and Broadcast")]);
        match self.tab {
            Tab::Sources => {
                let [a, b, c] = split::rows(ui, "media.room", [kit::Size::Rest(120.0), kit::Size::Rest(120.0), kit::Size::Fixed(190.0, 90.0)]);
                pane(ui, a, |ui| { controls::pane_title(ui, &format!("Available Video Sources ({})", r.watch.len()), |_| {}); if r.watch.is_empty() { ui.push_id("no video", |ui| no_source(ui, id, "video", wants)); } else { self.items(ui, "watch", SOURCES, &r.watch, "", None, wants) } });
                pane(ui, b, |ui| { controls::pane_title(ui, &format!("Available Audio Sources ({})", r.listen.len()), |_| {}); if r.listen.is_empty() { ui.push_id("no audio", |ui| no_source(ui, id, "audio", wants)); } else { self.items(ui, "listen", SOURCES, &r.listen, "", None, wants) } });
                pane(ui, c, |ui| {
                    controls::pane_title(ui, "Room End-Points", |_| {});
                    let rows: Vec<Prop> = r.endpoints.iter().map(|e| Prop::read(e.name.clone(), if e.bound.is_empty() { "Not Connected".into() } else { e.bound.iter().map(|b| if b.binding.is_empty() { b.name.clone() } else { format!("{}->{}", b.name, b.binding) }).collect::<Vec<_>>().join("; ") })).collect();
                    kit::scroll(ui, "ends", |ui| controls::padded(ui, |ui| if rows.is_empty() { controls::hint(ui, "This room has no End-Points."); } else { self.grid.show(ui, "ends", &rows); }));
                });
            }
            Tab::Volumes => kit::scroll(ui, "volumes", |ui| controls::padded(ui, |ui| {
                let Some(v) = &r.volumes else { states::note(ui, Icon::Info, "The room did not answer with its start volumes."); return };
                controls::hint(ui, "How loud the room starts when it is turned on. Changes are saved as you make them.");
                let num = |k: &'static str, l: &'static str, n: Option<i64>| { let mut p = Prop::new(k, l, n.map(|n| n.to_string()).unwrap_or_default(), Kind::Number { min: Some(0.0), max: Some(100.0), whole: true }).unit("%"); p.busy = busy; p };
                let yes = |k: &'static str, l: &'static str, b: bool| { let mut p = Prop::new(k, l, b.to_string(), Kind::Bool); p.busy = busy; p };
                let rows = [yes("use_defaults", "Enable Default Volume", v.use_defaults), num("audio", "Audio Volume", v.audio), num("video", "Video Volume", v.video), yes("mute_when_paused", "Mute When Paused", v.mute_when_paused)];
                if let Some(ch) = self.grid.show(ui, "volumes", &rows) {
                    let (field, label, from) = match ch.key.as_str() { "use_defaults" => ("use_defaults", "Enable Default Volume", json!(v.use_defaults)), "audio" => ("audio", "Audio Volume", json!(v.audio)), "video" => ("video", "Video Volume", json!(v.video)), _ => ("mute_when_paused", "Mute When Paused", json!(v.mute_when_paused)) };
                    let to = if from.is_boolean() { json!(ch.value == "true") } else { ch.value.trim().parse::<i64>().map(Value::from).unwrap_or(Value::Null) };
                    if !to.is_null() && to != from { wants.push(Want::Volumes { room: id, field, label, from, to }) }
                }
            })),
            Tab::Now => kit::scroll(ui, "now", |ui| controls::padded(ui, |ui| {
                let n = &r.now;
                let mut rows = vec![Prop::read("Playing", n.selected.as_ref().map_or("Nothing".into(), |s| s.name.clone()))];
                let mut strange = None;
                for (l, path, raw) in [("Audio Path", &n.audio_path, &n.audio_path_raw), ("Video Path", &n.video_path, &n.video_path_raw)] {
                    match (path, raw) { (Some(p), _) if !p.is_empty() => rows.push(Prop::read(l, crate::live::path(p.iter().map(|d| (d.id, d.known.then_some(d.name.as_str()))), &r.name))), (None, Some(t)) => { rows.push(Prop::read(l, crate::live::NO_PATH)); strange = Some(t.clone()) } _ => {} }
                }
                if let Some(v) = &n.linked_rooms { rows.push(Prop::read("Linked rooms", v.clone())) }
                let info = words(&n.media_info);
                if !info.is_empty() { rows.push(Prop::read("What it says", info)) }
                self.grid.show(ui, "now", &rows);
                if let Some(text) = strange && controls::button(ui, Icon::Copy, "Copy it").clicked() { wants.push(Want::Copy { text, said: "Copied what the controller gave".into() }) }
                ui.add_space(6.0);
                if controls::button(ui, Icon::AreaNavigator, "Open in Navigator").clicked() { wants.push(Want::Go { area: "navigator", id }) }
            })),
            Tab::Library => self.library(ui, cx, id),
        }
    }

    /// Albums, movies, stations and channels as a room gets them.
    fn library(&mut self, ui: &mut Ui, cx: &mut Cx, room: i64) {
        let Some(l) = cx.ops.read::<Library>("media", "library", json!({ "room": room })).show(ui, cx.ops, "Reading the media lists...") else { return };
        let rows: Vec<(&str, &Value)> = l.lists.iter().flat_map(|x| x.rows.iter().map(move |r| (x.label.as_str(), r))).collect();
        if rows.is_empty() {
            let names: Vec<String> = l.lists.iter().map(|x| format!("{}: {}", x.label, if x.understood { "empty" } else { "this room has no list" })).collect();
            return states::empty(ui, Icon::Playlist, "No media here", &names.join(". "));
        }
        let title = |v: &Value| ["title", "name", "Title", "Name"].iter().find_map(|k| v.get(k).map(words)).filter(|s| !s.is_empty()).unwrap_or_else(|| words(v));
        self.tables.entry("library").or_default().view(ENTRIES, rows.len(), |r| r as i64).text(|r, c| match c { 0 => title(rows[r].1).into(), 1 => rows[r].0.to_string().into(), _ => words(rows[r].1).into() }).icon(|_| (Icon::Playlist, None)).show(ui);
    }

    /// `title`: with its own title bar (a device that keeps a media list has one above its tabs already).
    pub fn device(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64, title: bool, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Device>("media", "device", json!({ "id": id }));
        if title { controls::pane_title(ui, read.value.as_ref().map_or("Device", |d| d.item.name.as_str()), |ui| { go(ui, id, false, wants); if read.busy { states::busy(ui) } }); }
        let Some(d) = read.show(ui, cx.ops, "Reading the device...") else { return };
        kit::scroll(ui, "device", |ui| controls::padded(ui, |ui| {
            let mut rows = vec![Prop::read("Device Type", d.item.kind.clone().unwrap_or_default()).group("Device"), Prop::read("Room", d.item.at()).group("Device")];
            for (k, l) in [("name", "Driver"), ("manufacturer", "Manufacturer"), ("model", "Model"), ("version", "Version")] { let v = d.driver_info.get(k).map(words).unwrap_or_default(); if !v.is_empty() { rows.push(Prop::read(l, v).group("Driver")) } }
            // What the driver file says about itself ("media type 4", "audio provider count") is for driver writers: the
            // media/device op still answers it, the page leaves it out.
            controls::heading(ui, "Rooms that can use it");
            if d.used_by.is_empty() { ui.horizontal(|ui| { controls::hint(ui, "No room can watch or listen to it."); if controls::button(ui, Icon::AreaConnections, "Connect it...").clicked() { wants.push(Want::Go { area: "connections", id }) } }); }
            ui.horizontal_wrapped(|ui| for r in &d.used_by {
                let how = match (r.watch, r.listen) { (true, true) => "watch, listen", (true, _) => "watch", _ => "listen" };
                if controls::button_with(ui, Icon::Room, &format!("{}: {how}", r.name), Tone::Quiet, true, "").clicked() { wants.push(Want::Open(r.id)) }
            });
            ui.add_space(6.0);
            self.grid.show(ui, "device", &rows);
            controls::heading(ui, "Connections");
            if d.points.is_empty() { controls::hint(ui, "This device has no connections."); return }
            let z = kit::sizes();
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), z.row * (d.points.len() as f32 + 1.0) + 6.0), egui::Sense::hover());
            let t = self.tables.entry("points").or_default();
            kit::pane(ui, r, |ui| {
                let out = t.view(POINTS, d.points.len(), |i| i as i64).single().text(|i, c| {
                    let w = &d.points[i];
                    match POINTS[c].key {
                        "name" => plain(&w.name).into(), "kind" => w.kind.as_str().into(), "class" => w.class.as_deref().unwrap_or("").into(), "side" => w.direction.as_str().into(),
                        _ if w.to.is_empty() => "Not Connected".into(),
                        _ => w.to.iter().map(|t| format!("{}{}{}", t.name, if t.binding.is_empty() { String::new() } else { format!("->{}", t.binding) }, if t.at().is_empty() { String::new() } else { format!(" ({})", t.at()) })).collect::<Vec<_>>().join("; ").into(),
                    }
                }).tone(|i| d.points[i].to.is_empty().then(|| kit::colors().muted)).show(ui);
                if out.activated.is_some() { wants.push(Want::Go { area: "connections", id }) }
            });
        }));
    }

    pub fn group(&mut self, ui: &mut Ui, cx: &mut Cx, o: &Overview, key: &'static str, icon: Icon, wants: &mut Vec<Want>) {
        let name = o.groups.iter().find(|g| g.key == key).map_or(key, |g| g.label.as_str());
        let list: Vec<Item> = o.devices.iter().filter(|d| d.group.as_deref() == Some(key)).cloned().collect();
        let keeps = matches!(key, "stored" | "broadcast");
        controls::pane_title(ui, name, |ui| if keeps && !list.is_empty() { controls::hint(ui, if key == "stored" { "Double-click a device for its albums and movies" } else { "Double-click a device for its channels and stations" }); });
        if !list.is_empty() {
            let counts = if keeps { cx.ops.read::<Counts>("media", "media_counts", json!({})).value } else { None };
            return self.items(ui, "group", if keeps { KEEPERS } else { DEVICES }, &list, "", counts.as_deref(), wants);
        }
        let (text, way, find) = match key {
            "stored" => ("No storage or disc device in this project.", "Add a storage or disc device...", "disc"),
            "broadcast" => ("No tuner, cable box or satellite receiver in this project.", "Add a tuner or cable box...", "tuner"),
            "services" => ("No music or video service in this project.", "Add a service...", "music"),
            "players" => ("No media player in this project.", "Add a media player...", "media player"),
            "displays" => ("No TV or projector in this project.", "Add a TV or projector...", "tv"),
            _ => ("No receiver, amplifier or audio matrix in this project.", "Add a receiver or amplifier...", "receiver"),
        };
        if states::offer(ui, icon, text, OPENS_DRIVERS, &[(Icon::Add, way)]).is_some() { wants.push(Want::Driver(find)) }
    }

    pub fn scan(&mut self, ui: &mut Ui, cx: &mut Cx, wants: &mut Vec<Want>) {
        controls::pane_title(ui, "Media Scanning Options", |ui| { controls::button_with(ui, Icon::Search, "Scan...", Tone::Quiet, false, ONLY_READ); });
        controls::padded(ui, |ui| SCANS.line(ui));
        let Some(s) = cx.ops.read::<Scan>("media", "scan", json!({})).show(ui, cx.ops, "Reading the scan settings...") else { return };
        if s.scanner == Some(false) { return states::empty(ui, Icon::Search, "No media scanner", "This controller does not scan for media files. A virtual controller never does.") }
        kit::scroll(ui, "scan", |ui| controls::padded(ui, |ui| {
            states::note(ui, Icon::Info, ONLY_READ);
            ui.add_space(6.0);
            self.grid.show(ui, "schedule", &[Prop::read("Schedule", if s.schedule_set { words(&s.schedule) } else { "Never (no schedule is set)".into() }).group("Scanning Schedule")]);
            controls::heading(ui, "Files To Scan");
            controls::hint(ui, "Devices");
            if s.storage.is_empty() {
                controls::hint(ui, "This project has no file storage, so there is nothing to scan.");
                if controls::button(ui, Icon::Add, "Add network file storage...").on_hover_text(OPENS_DRIVERS).clicked() { wants.push(Want::Driver("storage")) }
            }
            ui.horizontal_wrapped(|ui| for d in &s.storage { if controls::button_with(ui, Icon::Database, &d.name, Tone::Quiet, true, "").clicked() { wants.push(Want::Open(d.id)) } });
            ui.add_space(6.0);
            let rows: Vec<Prop> = s.versions.iter().map(|v| Prop::read(match v.name.as_str() { "FileScanner" => "File scanner", "MediaManager" => "Media manager", n => n }, v.version.clone()).group("Versions on the controller")).collect();
            if !rows.is_empty() { self.grid.show(ui, "versions", &rows); }
        }));
    }

    pub fn recent(&mut self, ui: &mut Ui, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Recent>("media", "recent", json!({}));
        let n = read.value.as_ref().map_or(0, |r| r.entries.len());
        controls::pane_title(ui, "Recently Played Manager", |ui| {
            if controls::button_with(ui, Icon::Delete, "Empty the history...", Tone::Quiet, n > 0 && !busy, "The history is empty").clicked() { wants.push(Want::ClearRecent(n)) }
            if busy || read.busy { states::busy(ui) }
        });
        controls::padded(ui, |ui| HISTORY.line(ui));
        let Some(r) = read.show(ui, cx.ops, "Reading the history...") else { return };
        if !r.installed { if r.reason.is_empty() { states::empty(ui, Icon::Clock, "Not in this project", OWN) } else { states::empty(ui, Icon::Clock, &r.reason, OWN) } return }
        controls::toolbar(ui, |ui| {
            for s in &r.settings {
                let now = s.value.clone().unwrap_or_default();
                let mut on = now == "On";
                if s.options.is_empty() { continue }
                ui.add_enabled_ui(!busy, |ui| if controls::switch(ui, &mut on, if s.name == "Agent Enabled" { "Keep a history" } else { &s.name }).clicked() { wants.push(Want::Recent { name: s.name.clone(), from: now, to: if on { "On" } else { "Off" }.into() }) });
                ui.add_space(8.0);
            }
            if let Some(h) = r.history_size { controls::hint(ui, &format!("keeps up to {h}")); }
        });
        let rooms = |e: &Played| r.rooms.iter().filter(|x| x.entries.iter().any(|y| y.key == e.key)).map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
        self.tables.entry("recent").or_default().view(PLAYED, r.entries.len(), |i| i as i64).single().text(|i, c| {
            let e = &r.entries[i];
            match c { 0 => e.title.as_deref().unwrap_or("No title").into(), 1 => e.subtitle.as_deref().unwrap_or("").into(), 2 => e.item_type.as_deref().unwrap_or("").replace('_', " ").into(), 3 => e.driver.as_ref().map_or("", |d| d.name.as_str()).into(), 4 => rooms(e).into(), _ => e.played_at.map(when).unwrap_or_default().into() }
        }).icon(|_| (Icon::Music, None)).empty("Nothing has been played yet").show(ui);
    }

    pub fn sessions(&mut self, ui: &mut Ui, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Sessions>("media", "sessions", json!({}));
        controls::pane_title(ui, "Media Sessions", |ui| if busy || read.busy { states::busy(ui) });
        let Some(s) = read.show(ui, cx.ops, "Reading the agent...") else { return };
        if !s.installed { if s.reason.is_empty() { states::empty(ui, Icon::Music, "Not in this project", OWN) } else { states::empty(ui, Icon::Music, &s.reason, OWN) } return }
        kit::scroll(ui, "sessions", |ui| controls::padded(ui, |ui| {
            controls::hint(ui, "When several rooms play the same thing, the homeowner gets one volume slider for all of them. This is how high that slider may go.");
            match s.info.as_ref().and_then(|i| i.upper_volume_threshold.map(|v| (i, v))) {
                Some((i, now)) => {
                    let mut p = Prop::new("limit", "Session Master Volume Slider: upper threshold", now.to_string(), Kind::Number { min: i.min.map(|v| v as f64), max: i.max.map(|v| v as f64), whole: true }).unit("%");
                    p.busy = busy;
                    if let Some(c) = self.grid.show(ui, "sessions", &[p]) && let Ok(to) = c.value.trim().parse::<i64>() && to != now { wants.push(Want::Threshold { from: now, to }) }
                }
                None => states::note(ui, Icon::Warning, "The agent did not answer with its limit."),
            }
            controls::heading(ui, "Media Groups");
            if s.groups.is_empty() { controls::hint(ui, "No groups. The homeowner makes them in the app."); }
            for g in &s.groups { controls::value(ui, &words(g)); }
        }));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_connection_is_named_in_words() {
        assert_eq!(super::plain("MEDIA_PLAYER"), "Media player");
        assert_eq!(super::plain("HDMI 1"), "HDMI 1");
        assert_eq!(super::plain(""), "");
    }
}
