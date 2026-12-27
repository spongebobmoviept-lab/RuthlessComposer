//! What a device keeps (the channels and stations of a cable box, the albums and movies of a storage device or disc
//! changer) and the playlists: the part of Composer's Media view that edits. New, Edit and Delete are one click each,
//! every change is read back by its op and can be undone. Drawing only returns what the user wants ([`Want`]).
use super::Want;
use super::data::{Counts, Item, Matrix, Overview};
use area::{Cx, Value, json};
use egui::{Event, Key, Modifiers, Ui};
use super::art::{Art, Pictures};
use kit::controls::{self, Tone};
use kit::{Column, Icon, Table, dialog, menu, pane, split, states};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Listing { pub name: String, pub kinds: Vec<KindInfo>, pub entries: Vec<Value> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct KindInfo { pub key: String, pub label: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Lists { pub supported: bool, pub reason: Option<String>, pub playlists: Vec<Playlist>, pub songs: Vec<Song> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Playlist { pub id: i64, pub name: String, pub songs: Vec<Song> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Song { pub id: Option<i64>, pub name: String, pub artist: String, pub album: String, pub genre: String }

/// What the scripts play (`media/media_played`): each entry or playlist, and the scripts that play it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Played { pub played: Vec<Line> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Line { pub kind: String, pub id: i64, pub scripts: Vec<String> }
impl Played {
    /// What a question says when these go: which scripts play them. Empty when none does.
    fn says(&self, gone: &[(&str, i64)]) -> String {
        const FEW: usize = 4;
        let mut names: Vec<&str> = Vec::new();
        for n in self.played.iter().filter(|p| gone.contains(&(p.kind.as_str(), p.id))).flat_map(|p| &p.scripts) { if !names.contains(&n.as_str()) { names.push(n) } }
        let what = if gone.len() == 1 { "it" } else { "some of them" };
        let more = names.len().saturating_sub(FEW);
        let list = names.iter().take(FEW).map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
        match names.len() { 0 => String::new(), 1 => format!(" A script plays {what} and will not any more: {list}."), n => format!(" {n} scripts play {what} and will not any more: {list}{}.", if more > 0 { format!(" and {more} more") } else { String::new() }) }
    }
}
/// The end of a question about deleting: what Undo brings back, the scripts too when some play it.
fn back(one: bool, scripts: &str) -> String { format!("{scripts} Undo brings {} back{}.", if one { "it" } else { "them" }, if scripts.is_empty() { "" } else { ", and the scripts play again" }) }

const COPY: &str = "Copy from another device...";
pub const NO_LISTS: &str = "Playlists need the My Music driver in the project.";

/// Asked from the Media menu, done by the pane that has the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish { Clear, Export, Import, Dvd, NewPlaylist, RenamePlaylist, DeletePlaylist, ExportPlaylists, ImportPlaylists }

// The name comes first: a row is called by its first column (tests, the pilot, screen readers).
const CHANNELS: &[Column] = &[Column::new("name", "Name", 190.0).grow(), Column::new("location", "Channel #", 90.0), Column::new("description", "Description", 220.0).grow(), Column::new("genre", "Genre", 120.0), Column::new("kind", "Audio Only", 90.0), Column::new("art", "Art", 50.0)];
/// The same on a radio.
const STATIONS: &[Column] = &[Column::new("name", "Name", 190.0).grow(), Column::new("location", "Frequency", 90.0), Column::new("description", "Description", 220.0).grow(), Column::new("genre", "Genre", 120.0), Column::new("kind", "Audio Only", 90.0), Column::new("art", "Art", 50.0)];
const STORED: &[Column] = &[Column::new("name", "Title", 210.0).grow(), Column::new("kind", "Type", 80.0), Column::new("by", "Artist or cast", 180.0).grow(), Column::new("genre", "Genre", 110.0), Column::new("tracks", "Tracks", 70.0), Column::new("location", "Location", 150.0), Column::new("art", "Art", 50.0)];
const LISTS: &[Column] = &[Column::new("name", "Playlist", 180.0).grow(), Column::new("songs", "Songs", 70.0)];
const SONGS: &[Column] = &[Column::new("name", "Name", 200.0).grow(), Column::new("album", "Album Title", 170.0).grow(), Column::new("artist", "Artist", 150.0), Column::new("genre", "Genre", 100.0)];

/// The fields of the form, by Composer's names.
fn fields(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "channel" | "station" => &[("name", "Name"), ("description", "Description"), ("location", "Channel"), ("genre", "Genre")],
        "album" => &[("name", "Name"), ("artist", "Artist"), ("genre", "Genre"), ("year", "Year"), ("label", "Label"), ("location", "Location"), ("notes", "Notes")],
        _ => &[("name", "Title"), ("location", "Location"), ("rating", "Rating"), ("run_time", "Run Time"), ("genre", "Genre"), ("released", "Released"), ("studio", "Studio"), ("director", "Director"), ("cast", "Cast"), ("synopsis", "Synopsis")],
    }
}
fn word(kind: &str) -> &'static str { match kind { "channel" => "channel", "station" => "station", "album" => "album", _ => "movie" } }
fn broadcast(kind: &str) -> bool { matches!(kind, "channel" | "station") }
/// What the place of an entry is called: a radio has a frequency, a box a channel.
fn place(kind: &str, radio: bool) -> &'static str { match (broadcast(kind), radio) { (true, true) => "frequency", (true, false) => "channel", _ => "location" } }
/// The band a number belongs to on an AM/FM tuner. Only a hint: nothing is refused for it.
fn band(at: &str) -> &'static str { match at.trim().parse::<f64>() { Ok(n) if (87.5..=108.0).contains(&n) => "FM", Ok(n) if (520.0..=1710.0).contains(&n) => "AM", _ => "" } }
/// One or more lines of "101.1 Jazz FM": the number first, the rest is the name. Several stand on lines of their own or
/// between bars, which is how a paste of several lines is shown in the one-line field.
fn typed_lines(text: &str) -> Vec<Result<(String, String), String>> {
    text.split(['\n', '\r', '|']).map(str::trim).filter(|l| !l.is_empty()).map(|l| {
        let (at, name) = l.split_once([' ', '\t', ';']).unwrap_or((l, ""));
        let (at, name) = (at.trim_end_matches(','), name.trim_matches([' ', '\t', ',', ';', '-']));
        let number = at.starts_with(|c: char| c.is_ascii_digit()) && at.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-'));
        if number && !name.is_empty() { Ok((at.to_string(), name.to_string())) } else { Err(l.to_string()) }
    }).collect()
}
/// The rooms that can hear or see a device.
fn rooms_for(m: &Matrix, device: i64, listen: bool) -> Vec<(i64, String)> {
    m.sources.iter().find(|x| x.item.id == device).into_iter().flat_map(|x| m.rooms.iter().filter(|r| x.rooms.get(&r.id.to_string()).is_some_and(|c| if listen { c.listen } else { c.watch }))).map(|r| (r.id, r.name.clone())).collect()
}
fn s<'a>(e: &'a Value, key: &str) -> &'a str { e[key].as_str().unwrap_or("") }
/// Albums and movies are numbered apart, so a row is its kind and its number.
fn row(e: &Value) -> i64 { e["id"].as_i64().unwrap_or(0) * 2 + i64::from(s(e, "kind") == "movie") }
fn same(a: &str, b: &str) -> bool { a.trim().eq_ignore_ascii_case(b.trim()) }
fn was(e: &Value) -> Value { json!({ "name": s(e, "name"), "location": s(e, "location") }) }
/// The tracks of an album as they are typed: one on each line.
fn track_lines(e: &Value) -> String { e["tracks"].as_array().into_iter().flatten().map(|t| s(t, "name")).collect::<Vec<_>>().join("\n") }
/// The typed lines as the new track list. A line that was there is that track, whatever its place; of the rest, a line
/// that stands where a track is gone is that track with another name. Anything else is new.
fn retracked(before: &Value, typed: &str, artist: &str) -> Vec<Value> {
    let had = before["tracks"].as_array().cloned().unwrap_or_default();
    let lines: Vec<&str> = typed.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut free: Vec<bool> = vec![true; had.len()];
    let mut from: Vec<Option<usize>> = lines.iter().map(|l| { let at = (0..had.len()).find(|&h| free[h] && s(&had[h], "name") == *l)?; free[at] = false; Some(at) }).collect();
    if lines.len() == had.len() { for i in 0..lines.len() { if from[i].is_none() && free[i] { free[i] = false; from[i] = Some(i) } } }
    lines.iter().zip(from).map(|(l, f)| match f { Some(h) => json!({ "id": had[h]["id"], "name": l }), None => json!({ "name": l, "artist": artist }) }).collect()
}
/// What names an entry to the controller.
fn entry(e: &Value) -> Value { json!({ "kind": s(e, "kind"), "name": s(e, "name"), "location": s(e, "location") }) }
/// "Dinner Party, Evening Mix": the playlists that hold a song of these entries.
fn holding(lists: &[Playlist], gone: &[&Value]) -> String {
    let songs: Vec<i64> = gone.iter().filter_map(|e| e["tracks"].as_array()).flatten().filter_map(|t| t["id"].as_i64()).collect();
    lists.iter().filter(|l| l.songs.iter().any(|x| x.id.is_some_and(|i| songs.contains(&i)))).map(|l| format!("\"{}\"", l.name)).collect::<Vec<_>>().join(", ")
}

/// What is dragged onto a playlist: songs, or albums with all their songs. The data are the numbers of the songs.
pub const SONGS_HELD: &str = "songs";
fn songs_of(rows: &[Value], ids: &[i64]) -> Vec<i64> { rows.iter().filter(|e| ids.contains(&row(e))).filter_map(|e| e["tracks"].as_array()).flatten().filter_map(|t| t["id"].as_i64()).collect() }
fn added(n: usize, list: &str) -> String { area::said("add", &if n == 1 { "a song".to_string() } else { format!("{n} songs") }, "", list) }
/// Songs put into a playlist. The ones that are in it already are not put in twice.
pub fn into(l: &Playlist, songs: &[i64]) -> Want {
    let new: Vec<i64> = songs.iter().copied().filter(|s| !l.songs.iter().any(|x| x.id == Some(*s))).collect();
    let n = new.len();
    if n == 0 { return Want::Say(format!("{} has {} already", l.name, if songs.len() == 1 { "this song" } else { "these songs" })) }
    Want::Run { op: "playlist_songs", args: json!({ "was": l.name, "add": new }), said: format!("{n} {} added to {}", if n == 1 { "song" } else { "songs" }, l.name), undo: added(n, &l.name) }
}
/// Why something held cannot go into a playlist; `Ok`: it can.
pub fn may(h: &kit::Held) -> Result<(), String> {
    if h.kind == "broadcast" { return Err("A playlist holds songs, not channels or stations".into()) }
    if h.kind != SONGS_HELD { return Err("This does not go into a playlist".into()) }
    if h.data::<Vec<i64>>().is_some_and(Vec::is_empty) { return Err("It has no songs".into()) }
    Ok(())
}

/// The discs in a list from a file: one on each line, its place in the changer and its title, divided by commas,
/// semicolons or tabs. Which column has the places is seen from the numbers in it. Also says which lines were not used.
pub fn discs(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let text = text.trim_start_matches('\u{feff}');
    let by = [',', ';', '\t'].into_iter().max_by_key(|d| text.matches(*d).count()).unwrap_or(',');
    let rows: Vec<Vec<String>> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| cells(l, by)).collect();
    let number = |r: &[String], c: usize| r.get(c).is_some_and(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()));
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    // The first of the columns with the most numbers: a film may be called "300".
    let place = (0..wide).rev().max_by_key(|&c| rows.iter().filter(|r| number(r, c)).count()).unwrap_or(0);
    let title = (0..wide).filter(|&c| c != place).max_by_key(|&c| (rows.iter().filter(|r| r.get(c).is_some_and(|x| !x.is_empty()) && !number(r, c)).count(), usize::MAX - c)).unwrap_or(1);
    let (mut out, mut left) = (Vec::new(), Vec::new());
    for (n, r) in rows.iter().enumerate() {
        // The names of the columns.
        if n == 0 && rows.len() > 1 && !(0..wide).any(|c| number(r, c)) { continue }
        match r.get(title).filter(|t| number(r, place) && !t.is_empty()) { Some(t) => out.push((r[place].clone(), t.clone())), None => left.push(r.join(", ")) }
    }
    (out, left)
}
/// The cells of one line. A cell in quotes may have the divider in it, and "" is a quote.
fn cells(line: &str, by: char) -> Vec<String> {
    let (mut out, mut cell, mut quoted, mut c) = (Vec::new(), String::new(), false, line.trim_end_matches('\r').chars().peekable());
    while let Some(x) = c.next() {
        match x {
            '"' if quoted && c.peek() == Some(&'"') => { cell.push('"'); c.next(); }
            '"' if quoted || cell.trim().is_empty() => quoted = !quoted,
            x if x == by && !quoted => out.push(std::mem::take(&mut cell).trim().to_string()),
            x => cell.push(x),
        }
    }
    out.push(cell.trim().to_string());
    out
}

/// The form of one entry: a new one, or one that is changed.
pub struct Form { device: i64, device_name: String, radio: bool, kind: String, before: Option<Value>, text: BTreeMap<&'static str, String>, tracks: String, art: Art, error: String, fresh: bool, sent: bool }
impl Form {
    fn new(device: i64, device_name: &str, radio: bool, kind: &str, before: Option<&Value>) -> Form {
        let text = fields(kind).iter().map(|(k, _)| (*k, before.map_or(String::new(), |e| s(e, k).to_string()))).collect();
        Form { device, device_name: device_name.into(), radio, kind: kind.into(), before: before.cloned(), text, tracks: before.map_or(String::new(), track_lines), art: Art::Same, error: String::new(), fresh: true, sent: false }
    }
    fn get(&self, key: &str) -> &str { self.text.get(key).map_or("", |t| t.trim()) }
    /// What to send, or what is wrong with the form. `Ok(None)`: nothing was changed.
    pub fn submit(&self, have: &[Value]) -> Result<Option<Want>, String> {
        let (name, at) = (self.get("name"), self.get("location"));
        if name.is_empty() { return Err(if self.kind == "movie" { "Type a title.".into() } else { "Type a name.".into() }) }
        if at.is_empty() && self.kind != "album" { return Err(format!("Type the {}.", place(&self.kind, self.radio))) }
        // A channel and a station share one count, an album and a movie do not: `row` tells them apart either way.
        let me = self.before.as_ref().map(row);
        let both = |k: &str| matches!((k, self.kind.as_str()), ("channel" | "station", "channel" | "station")) || k == self.kind;
        if have.iter().any(|e| Some(row(e)) != me && both(s(e, "kind")) && same(s(e, "name"), name) && same(s(e, "location"), at)) {
            let at_what = place(&self.kind, self.radio);
            return Err(format!("{} already has \"{name}\" at {at_what} {at}. Change the name or the {at_what}.", self.device_name));
        }
        let Some(before) = &self.before else {
            let mut args = json!({ "device": self.device, "kind": self.kind });
            for (k, _) in fields(&self.kind) { if !self.get(k).is_empty() || matches!(*k, "name" | "location") { args[*k] = json!(self.get(k)) } }
            let tracks: Vec<Value> = self.tracks.lines().map(str::trim).filter(|t| !t.is_empty()).map(|t| json!({ "name": t, "artist": self.get("artist") })).collect();
            if self.kind == "album" && !tracks.is_empty() { args["tracks"] = json!(tracks) }
            if let Art::New(p) = &self.art { args["picture"] = json!(p.data) }
            return Ok(Some(Want::Run { op: "media_add", args, said: format!("\"{name}\" added"), undo: format!("add the {} {name}", word(&self.kind)) }));
        };
        let turned = s(before, "kind") != self.kind;
        let changed: Vec<&'static str> = fields(&self.kind).iter().map(|f| f.0).filter(|k| self.get(k) != s(before, k)).collect();
        let lines = |t: &str| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect::<Vec<_>>();
        let tracks = self.kind == "album" && lines(&self.tracks) != lines(&track_lines(before));
        let art = match &self.art { Art::Same => false, Art::Off => before["art"].is_string(), Art::New(_) => true };
        if changed.is_empty() && !tracks && !art && !turned { return Ok(None) }
        let mut to = json!({ "device": self.device, "kind": s(before, "kind"), "was": was(before) });
        if turned { to["to_kind"] = json!(self.kind) }
        for k in changed { to[k] = json!(self.get(k)) }
        if art { if let Art::New(p) = &self.art { to["picture"] = json!(p.data) } else { to["art"] = json!("") } }
        if tracks { to["tracks"] = json!(retracked(before, &self.tracks, self.get("artist"))) }
        Ok(Some(Want::Run { op: "media_edit", args: to, said: format!("\"{name}\" saved"), undo: format!("change {}", s(before, "name")) }))
    }
}

#[derive(Default)]
pub struct Store { table: Table, /** The list had the keyboard last. */ keys: bool, /** Name and place of the selected entries. */ marked: Vec<(String, String)>, /** Select this entry as soon as the list has it: its number and kind. */ pick: Option<i64>, form: Option<Form>, /** "Copy from another device": the device this list gets them on, and the one that was picked. */ copy: Option<(i64, Option<i64>)>, /** The line to type into, and its field. */ quick: String, quick_id: Option<egui::Id>, quick_again: bool, /** What was added last: the device, and whether it is for listening. Said until the page is left. */ added: Option<(i64, bool)>, pub lists: Table, songs: Table, adding: Option<Table>, /** Delete was pressed: the question comes as soon as it is known which scripts play it. */ asked: bool, /** Put the cursor into the find box of "Add songs". */ find: bool, /** The playlist that was just made. */ made: Option<i64>, pub wish: Option<Wish>, /** A file that was opened for the playlists. */ pub incoming: Option<String>, pictures: Pictures }

impl Store {
    /// A change came back: close the form, or leave it open with the reason. A new playlist is opened for its songs.
    pub fn answered(&mut self, op: &str, again: &Value, r: Result<&Value, &str>) {
        if let (Ok(v), Some(Form { art: Art::New(p), sent: true, .. })) = (&r, &self.form) && let Some(name) = v["entry"]["art"].as_str() { self.pictures.know(name, p) }
        match (r, &mut self.form) { (Ok(_), Some(f)) if f.sent => self.form = None, (Err(e), Some(f)) if f.sent => { f.sent = false; f.error = e.to_string() } _ => {} }
        let Ok(v) = r else { return };
        if matches!(op, "media_add" | "media_edit") && v["entry"]["id"].is_i64() { self.pick = Some(row(&v["entry"])); if op == "media_edit" { self.keys = true } }
        match op {
            "media_add" if broadcast(s(again, "kind")) => self.added = again["device"].as_i64().map(|d| (d, s(again, "kind") == "station")),
            "media_import" if v["added"].as_i64().is_some_and(|n| n > 0) && let Some(first) = again["entries"].get(0).filter(|e| broadcast(s(e, "kind"))) => self.added = again["device"].as_i64().map(|d| (d, s(first, "kind") == "station")),
            "playlist_add" if again["songs"].is_null() => self.made = v["id"].as_i64(),
            _ => {}
        }
    }
    /// Another row of the tree was chosen.
    pub fn left(&mut self) { self.added = None; self.keys = false; self.pick = None; self.marked.clear(); self.quick.clear(); self.form = None; self.copy = None; self.adding = None; self.asked = false }

    /// The channels and stations, or the albums and movies, of one device.
    pub fn list(&mut self, ui: &mut Ui, cx: &mut Cx, of: &Item, broadcast: bool, busy: bool, wants: &mut Vec<Want>) {
        let (device, proxy) = (of.id, of.proxy.as_deref().unwrap_or(""));
        let radio = proxy == "tuner";
        // What an entry is by itself: a radio has stations, a box has channels.
        let own = if radio || proxy == "tunerxm" { "station" } else { "channel" };
        let Some(l) = cx.ops.read::<Listing>("media", "media_list", json!({ "device": device })).show(ui, cx.ops, "Reading the media list...") else { return };
        let cols = match (broadcast, radio) { (true, true) => STATIONS, (true, false) => CHANNELS, _ => STORED };
        // An entry that went and came back (Undo) has another number: it stays selected, by its name and place.
        if !self.marked.is_empty() && !self.table.selected.is_empty() && !l.entries.iter().any(|e| self.table.selected.contains(&row(e))) {
            let back: Vec<i64> = l.entries.iter().filter(|e| self.marked.iter().any(|(n, at)| n == s(e, "name") && at == s(e, "location"))).map(row).collect();
            if let Some(first) = back.first() { self.table.select(*first); self.table.selected.extend(back) }
        }
        if let Some(p) = self.pick && l.entries.iter().any(|e| row(e) == p) { self.pick = None; self.table.select(p) }
        let picked: Vec<&Value> = l.entries.iter().filter(|e| self.table.selected.contains(&row(e))).collect();
        let locked = crate::look_only(cx.ops);
        let or_locked = |why: &'static str| if locked { crate::LOOK_ONLY } else { why };
        if !picked.is_empty() { self.marked = picked.iter().map(|e| (s(e, "name").to_string(), s(e, "location").to_string())).collect() } else if self.table.selected.is_empty() { self.marked.clear() }
        let (mut edit, mut delete, mut wish) = (false, false, self.wish.take_if(|w| matches!(w, Wish::Clear | Wish::Export | Wish::Import | Wish::Dvd)));
        controls::toolbar(ui, |ui| {
            if broadcast { if controls::button_with(ui, Icon::Add, "New...", Tone::Normal, !locked, or_locked("")).clicked() { self.form = Some(Form::new(device, &l.name, radio, own, None)) } }
            else { for k in &l.kinds { if controls::button_with(ui, Icon::Add, &format!("New {}...", k.label.to_lowercase()), Tone::Normal, !locked, or_locked("")).clicked() { self.form = Some(Form::new(device, &l.name, false, &k.key, None)) } } }
            edit = controls::button_with(ui, Icon::Edit, "Edit...", Tone::Normal, picked.len() == 1, "Select one row first").clicked();
            delete = controls::button_with(ui, Icon::Delete, "Delete...", Tone::Normal, !picked.is_empty() && !busy && !locked, or_locked("Select a row first")).clicked();
            menu::button(ui, Icon::More, "Media list", |ui| {
                let none = if l.entries.is_empty() { "The list is empty" } else { "" };
                if menu::item_with(ui, Icon::Delete, "Clear Media List...", "", None, or_locked(none)).clicked() { wish = Some(Wish::Clear) }
                if menu::item_with(ui, Icon::Export, "Export Media List...", "", None, none).clicked() { wish = Some(Wish::Export) }
                if menu::item_with(ui, Icon::Open, "Import Media List...", "", None, or_locked("")).clicked() { wish = Some(Wish::Import) }
                if menu::item_with(ui, Icon::Copy, COPY, "", None, or_locked("")).clicked() { self.copy = Some((device, None)) }
                if !broadcast && menu::item_with(ui, Icon::Disc, "Import DVD List from File...", "", None, or_locked("")).clicked() { wish = Some(Wish::Dvd) }
            });
            if busy { states::busy(ui) }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| controls::search(ui, &mut self.table.filter, if radio { "Find a station" } else if broadcast { "Find a channel" } else { "Find an album or movie" }, 200.0));
        });
        if broadcast { if locked { controls::padded(ui, |ui| states::note(ui, Icon::Lock, crate::LOOK_ONLY)); } else { self.quick(ui, &l, device, own, radio, busy, wants) } self.good_for(ui, cx, &l.name, device, wants) }
        let rows = &l.entries;
        let text = |r: usize, c: usize| -> std::borrow::Cow<str> {
            let e = &rows[r];
            match cols[c].key {
                "kind" => match s(e, "kind") { "channel" => "", "station" => "Yes", "album" => "Album", _ => "Movie" }.into(),
                "by" => if s(e, "kind") == "album" { s(e, "artist") } else { s(e, "cast") }.into(),
                "art" => if e["art"].is_string() { "Yes" } else { "" }.into(),
                "tracks" => e["tracks"].as_array().map_or(String::new(), |t| t.len().to_string()).into(),
                k => s(e, k).into(),
            }
        };
        if rows.is_empty() {
            let ways: &[(Icon, &str)] = if broadcast { &[(Icon::Add, "New Broadcast..."), (Icon::Copy, COPY), (Icon::Open, "Import Media List...")] } else { &[(Icon::Album, "New album..."), (Icon::Film, "New movie..."), (Icon::Copy, COPY), (Icon::Open, "Import Media List...")] };
            let text = if broadcast { "Type the first one into the line above, take the list of another device of this project, or bring one from another job." } else { "Add the first one, take the list of another device of this project, or bring one from another job." };
            if let Some(n) = states::offer(ui, if broadcast { Icon::Tuner } else { Icon::Album }, "Nothing here yet.", text, ways) {
                if n + 1 == ways.len() { wish = Some(Wish::Import) } else if n + 2 == ways.len() { self.copy = Some((device, None)) } else { self.form = Some(Form::new(device, &l.name, radio, if broadcast { own } else if n == 0 { "album" } else { "movie" }, None)) }
            }
            match wish { Some(Wish::Import) => wants.push(Want::Load { device: Some(device), kind: broadcast.then_some(own) }), Some(Wish::Dvd) => wants.push(Want::Discs(device)), Some(_) => kit::toast::info(ui.ctx(), "The list is empty"), None => {} }
            self.copying(ui, cx, &l, broadcast, busy || locked, wants);
            return self.form(ui, cx, &l.entries, busy, wants);
        }
        // After a form, a question or an Undo the keys are the list's again: nobody else has them.
        if self.keys && self.form.is_none() && ui.memory(|m| m.focused().is_none()) { self.table.focus() }
        let out = self.table.view(cols, rows.len(), |r| row(&rows[r])).text(text).icon(|r| (match s(&rows[r], "kind") { "channel" => Icon::Satellite, "station" => Icon::Tuner, "album" => Icon::Album, _ => Icon::Film }, None)).drag(if broadcast { "broadcast" } else { SONGS_HELD }).show(ui);
        // What is dragged from here carries its songs, for the playlists of the tree.
        if !broadcast && let Some(h) = kit::drag::held(ui.ctx()) && h.kind == SONGS_HELD && h.data.is_none() { kit::drag::lift(ui.ctx(), (*h).clone().with(songs_of(rows, &h.ids))) }
        if out.focused { self.keys = true } else if self.form.is_none() && ui.memory(|m| m.focused().is_some()) { self.keys = false }
        let one = |id: i64| rows.iter().find(|e| row(e) == id);
        if let Some(e) = out.activated.and_then(one) { self.form = Some(Form::new(device, &l.name, radio, s(e, "kind"), Some(e))) }
        if edit && let Some(e) = picked.first() { self.form = Some(Form::new(device, &l.name, radio, s(e, "kind"), Some(e))) }
        if out.focused && self.form.is_none() && !picked.is_empty() && ui.input(|i| i.key_pressed(Key::Delete)) { if locked { kit::toast::info(ui.ctx(), crate::LOOK_ONLY) } else { delete = true } }
        out.menu(|ui, id| {
            let Some(e) = one(id) else { return };
            if menu::item(ui, Icon::Edit, "Edit...", "Enter").clicked() { self.form = Some(Form::new(device, &l.name, radio, s(e, "kind"), Some(e))) }
            if menu::item_with(ui, Icon::Delete, "Delete...", "Del", None, or_locked("")).clicked() { delete = true }
            if broadcast {
                menu::separator(ui);
                let listen = s(e, "kind") == "station";
                let rooms = cx.ops.read::<Matrix>("media", "matrix", json!({})).value.map(|m| rooms_for(&m, device, listen)).unwrap_or_default();
                if rooms.is_empty() || locked { menu::item_with(ui, Icon::Play, "Play in", "", None, if locked { crate::LOOK_ONLY } else if listen { "No room can listen to this device yet" } else { "No room can watch this device yet" }); }
                else { menu::sub(ui, "Play in", |ui| for (id, name) in &rooms { if menu::item(ui, Icon::Room, name, "").clicked() { wants.push(Want::Play { room: *id, room_name: name.clone(), kind: s(e, "kind").into(), id: e["id"].as_i64().unwrap_or(0), name: s(e, "name").into() }) } }); }
                if menu::item(ui, Icon::AreaProgramming, "Show in Programming", "").on_hover_text("For a button or an event that starts it").clicked() { wants.push(Want::Go { area: "script", id: device }) }
                return
            }
            // The same as dragging it onto a playlist of the tree.
            let songs = songs_of(rows, &if self.table.selected.contains(&id) { self.table.selected.iter().copied().collect::<Vec<_>>() } else { vec![id] });
            let Some(p) = cx.ops.read::<Lists>("media", "playlists", json!({})).value.filter(|p| p.supported) else { return };
            menu::separator(ui);
            if songs.is_empty() || p.playlists.is_empty() { menu::item_with(ui, Icon::Playlist, "Add to playlist", "", None, if songs.is_empty() { "It has no songs" } else { "There are no playlists yet" }); return }
            menu::sub(ui, "Add to playlist", |ui| for l in &p.playlists { if menu::item(ui, Icon::Playlist, &l.name, "").clicked() { wants.push(into(l, &songs)) } });
        });
        // A song that goes from its device goes from its playlists too: the question says from which.
        let lists = if broadcast { None } else { cx.ops.read::<Lists>("media", "playlists", json!({})).value };
        let also = |gone: &[&Value]| match lists.as_ref().map(|p| holding(&p.playlists, gone)).filter(|n| !n.is_empty()) { Some(n) => format!(" Its songs also leave {}.", if n.contains("\", \"") { format!("the playlists {n}") } else { format!("the playlist {n}") }), None => String::new() };
        self.asked = (self.asked || delete) && !picked.is_empty();
        let scripts = scripts(cx, !picked.is_empty() || wish == Some(Wish::Clear));
        let numbers = |of: &[&Value]| -> String { let of: Vec<(&str, i64)> = of.iter().map(|e| (s(e, "kind"), e["id"].as_i64().unwrap_or(0))).collect(); scripts.as_ref().and_then(|p| p.as_ref()).map_or(String::new(), |p| p.says(&of)) };
        if self.asked && scripts.is_some() {
            self.asked = false;
            let text = match picked.as_slice() { [e] => format!("Delete the {} \"{}\" from {}? The homeowner no longer finds it there.{}{}", word(s(e, "kind")), s(e, "name"), l.name, also(&picked), back(true, &numbers(&picked))), all => format!("Delete these {} entries from {}? The homeowner no longer finds them there.{}{}", all.len(), l.name, also(&picked), back(false, &numbers(&picked))) };
            let (title, said, undo) = match picked.as_slice() { [e] => (format!("Delete {}", word(s(e, "kind"))), format!("\"{}\" deleted", s(e, "name")), format!("delete {}", s(e, "name"))), all => ("Delete entries".into(), format!("{} entries deleted", all.len()), format!("delete {} entries", all.len())) };
            let args = json!({ "device": device, "entries": picked.iter().map(|e| entry(e)).collect::<Vec<_>>() });
            wants.push(Want::Sure { title, text, yes: "Delete".into(), grave: false, then: vec![Want::Run { op: "media_remove", args, said, undo }] });
        }
        match wish {
            // The question waits for what the scripts play.
            Some(Wish::Clear) if !l.entries.is_empty() && scripts.is_none() => self.wish = Some(Wish::Clear),
            Some(Wish::Clear) if !l.entries.is_empty() => {
                let played = numbers(&l.entries.iter().collect::<Vec<_>>());
                let all: Vec<&Value> = l.entries.iter().collect();
                wants.push(Want::Sure { title: "Clear Media List".into(), text: format!("Remove {} that {} keeps?{}{played} Undo brings everything back{}.", match all.len() { 1 => "the one entry".to_string(), n => format!("all {n} entries") }, l.name, also(&all), if played.is_empty() { "" } else { ", and the scripts play again" }), yes: "Clear".into(), grave: true, then: vec![Want::Run { op: "media_clear", args: json!({ "device": device }), said: "Media list cleared".into(), undo: format!("clear the media list of {}", l.name) }] });
            }
            // Composer's media list is XML; ours is now the same, so a list carries both ways.
            Some(Wish::Export) if !l.entries.is_empty() => {
                wants.push(Want::Save { name: format!("{} media list.xml", l.name), text: c4_area_media::list_to_xml(&l.entries) });
            }
            Some(Wish::Import) => wants.push(Want::Load { device: Some(device), kind: broadcast.then_some(own) }),
            Some(Wish::Dvd) => wants.push(Want::Discs(device)),
            Some(_) => kit::toast::info(ui.ctx(), "The list is empty"),
            None => {}
        }
        self.copying(ui, cx, &l, broadcast, busy || locked, wants);
        self.form(ui, cx, &l.entries, busy, wants);
    }

    /// The channels of a second cable box are the ones of the first: they are taken over in one go.
    fn copying(&mut self, ui: &mut Ui, cx: &mut Cx, l: &Listing, broadcast: bool, busy: bool, wants: &mut Vec<Want>) {
        let Some((to, mut from)) = self.copy else { return };
        let group = if broadcast { "broadcast" } else { "stored" };
        let all = cx.ops.read::<Overview>("media", "overview", json!({})).value;
        let others: Vec<&Item> = all.iter().flat_map(|o| &o.devices).filter(|d| d.id != to && d.group.as_deref() == Some(group)).collect();
        let counts = cx.ops.read::<Counts>("media", "media_counts", json!({})).value;
        // One other device: nothing to pick.
        if from.is_none() && let [only] = others.as_slice() { from = Some(only.id) }
        let read = from.map(|id| cx.ops.read::<Listing>("media", "media_list", json!({ "device": id })));
        let (mut go, mut cancel) = (false, false);
        let there = |e: &Value| l.entries.iter().any(|h| (broadcast || s(h, "kind") == s(e, "kind")) && same(s(h, "name"), s(e, "name")) && same(s(h, "location"), s(e, "location")));
        let fits = |e: &&Value| l.kinds.is_empty() || l.kinds.iter().any(|k| k.key == s(e, "kind"));
        let new: Vec<Value> = read.as_ref().and_then(|r| r.value.as_ref()).map(|v| v.entries.iter().filter(fits).filter(|e| !there(e)).cloned().collect()).unwrap_or_default();
        let name = read.as_ref().and_then(|r| r.value.as_ref()).map(|v| v.name.clone()).unwrap_or_default();
        let open = dialog::show(ui.ctx(), &format!("Copy to {}", l.name), 480.0, |ui| {
            if others.is_empty() { return states::empty(ui, Icon::Copy, "No other device", if broadcast { "This project has no other cable box, satellite receiver or tuner." } else { "This project has no other storage device or disc changer." }) }
            controls::hint(ui, "Takes over what the other device keeps, with descriptions and logos. What is here stays.");
            ui.add_space(4.0);
            for d in &others {
                ui.horizontal(|ui| {
                    if controls::chip(ui, &d.name, from == Some(d.id)).clicked() { from = Some(d.id) }
                    let n = counts.as_ref().and_then(|c| c.say(d.id)).unwrap_or_default();
                    controls::hint(ui, &[n.as_str(), d.at()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", "));
                });
            }
            ui.add_space(4.0);
            let Some(r) = read else { controls::hint(ui, "Pick the device that has them."); return };
            let Some(v) = r.show(ui, cx.ops, "Reading its media list...") else { return };
            let has = v.entries.len();
            ui.label(match (has, new.len()) { (0, _) => format!("{} has nothing in its list.", v.name), (h, 0) => format!("All {h} are here already."), (h, n) if h == n => format!("{n} to copy from {}.", v.name), (h, n) => format!("{n} to copy from {}. The other {} are here already.", v.name, h - n) });
        }, |ui| {
            go = controls::button_with(ui, Icon::Copy, "Copy", Tone::Primary, !new.is_empty() && !busy, if busy { "The last change is still on its way" } else { "Nothing to copy" }).clicked();
            cancel = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        self.copy = (open && !cancel && !go).then_some((to, from));
        if go {
            wants.push(Want::Run { op: "media_import", args: json!({ "device": to, "entries": new }), said: String::new(), undo: format!("copy the media list of {name} to {}", l.name) })
        }
    }

    /// The line to type channels or stations into: "101.1 Jazz FM", Enter, the next one. Pasted lines go in together.
    #[allow(clippy::too_many_arguments)]
    fn quick(&mut self, ui: &mut Ui, l: &Listing, device: i64, own: &str, radio: bool, busy: bool, wants: &mut Vec<Want>) {
        // A field of one line would make one word of the lines that are pasted: they are taken apart here.
        if self.quick_id.is_some_and(|id| ui.memory(|m| m.has_focus(id))) {
            ui.input_mut(|i| for e in &mut i.events { if let Event::Paste(t) = e && t.trim().contains(['\n', '\r']) { *t = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ") } });
        }
        // Nothing is typed: Ctrl+Z means what was added last, not the letters that stood here before.
        if self.quick.is_empty() && self.quick_id.is_some_and(|id| ui.memory(|m| m.has_focus(id))) {
            let ctrl = Modifiers::COMMAND;
            for (m, k, id) in [(ctrl | Modifiers::SHIFT, Key::Z, "app.redo"), (ctrl, Key::Z, "app.undo"), (ctrl, Key::Y, "app.redo")] { if ui.input_mut(|i| i.consume_key(m, k)) { wants.push(Want::Command(id)) } }
        }
        controls::toolbar(ui, |ui| {
            let w = (ui.available_width() * 0.45).clamp(200.0, 420.0);
            let r = controls::field(ui, &mut self.quick, &kit::keys::named(if radio { "Type 101.1 Jazz FM and press Enter" } else { "Type 505 News Five and press Enter" }), w);
            self.quick_id = Some(r.id);
            if std::mem::take(&mut self.quick_again) { r.request_focus() }
            // A line that is not right yet: the cursor stays in it, so it can be put right.
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if entered { self.quick_again = true }
            let all = typed_lines(&self.quick);
            if all.is_empty() { controls::hint(ui, "Several lines can be pasted at once"); return }
            let place = place(own, radio);
            if let Some(Err(bad)) = all.iter().find(|x| x.is_err()) { controls::hint(ui, &if all.len() == 1 { format!("Start with the {place}, then the name.") } else { format!("Start with the {place}, then the name. Not so here: {bad}") }); return }
            let mut new: Vec<(String, String)> = Vec::new();
            let mut there = 0;
            for (at, name) in all.into_iter().flatten() {
                let is = |a: &str, n: &str| same(a, &at) && same(n, &name);
                if l.entries.iter().any(|e| is(s(e, "location"), s(e, "name"))) || new.iter().any(|(a, n)| is(a, n)) { there += 1 } else { new.push((at, name)) }
            }
            let say = match (new.as_slice(), there) {
                ([], 1) => format!("{} has this one already.", l.name), ([], n) => format!("All {n} are there already."),
                ([(at, name)], 0) => format!("Adds the {own} \"{name}\" at {at}{}", match band(at) { b if radio && !b.is_empty() => format!(" {b}"), _ => String::new() }),
                (v, n) => format!("Adds {} {own}{}.{}", v.len(), if v.len() == 1 { "" } else { "s" }, match n { 0 => String::new(), 1 => " 1 is there already.".into(), n => format!(" {n} are there already.") }),
            };
            controls::hint(ui, &say);
            if !entered { return }
            if new.is_empty() || busy { return }
            let entry = |(at, name): &(String, String)| json!({ "kind": own, "name": name, "location": at });
            wants.push(match new.as_slice() {
                [(at, name)] => Want::Run { op: "media_add", args: json!({ "device": device, "kind": own, "name": name, "location": at }), said: format!("\"{name}\" added"), undo: format!("add the {own} {name}") },
                v => Want::Run { op: "media_import", args: json!({ "device": device, "entries": v.iter().map(entry).collect::<Vec<_>>() }), said: format!("{} {own}s added", v.len()), undo: format!("add {} {own}s", v.len()) },
            });
            self.quick.clear();
        });
    }

    /// What the new entry is good for: who can hear or see it, or where that is made possible.
    fn good_for(&mut self, ui: &mut Ui, cx: &mut Cx, name: &str, device: i64, wants: &mut Vec<Want>) {
        let Some((_, listen)) = self.added.filter(|a| a.0 == device) else { return };
        let Some(m) = cx.ops.read::<Matrix>("media", "matrix", json!({})).value else { return };
        let does = if listen { "listen to" } else { "watch" };
        let rooms: Vec<String> = rooms_for(&m, device, listen).into_iter().map(|r| r.1).collect();
        controls::toolbar(ui, |ui| if rooms.is_empty() {
            controls::hint(ui, &format!("No room can {does} {name} yet."));
            if controls::button_with(ui, Icon::AreaConnections, "Connect...", Tone::Quiet, true, "").on_hover_text(format!("Opens Connections on {name}")).clicked() { wants.push(Want::Go { area: "connections", id: device }) }
        } else { controls::hint(ui, &format!("Rooms that can {does} {name}: {}.", rooms.join(", "))); });
    }

    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, have: &[Value], busy: bool, wants: &mut Vec<Want>) {
        let Some(f) = &mut self.form else { return };
        let (new, mut go, mut cancel, mut long) = (f.before.is_none(), false, false, false);
        // The Enter that opened it does not save it: a form that opens and closes in one pass is never seen.
        let opened = f.fresh;
        let asking = self.pictures.busy();
        let title = match &f.before { Some(e) => format!("Edit \"{}\"", s(e, "name")), None if broadcast(&f.kind) => "New Broadcast".into(), None => format!("New {}", word(&f.kind)) };
        let (wait, locked) = (busy || f.sent, crate::look_only(cx.ops));
        let open = dialog::show(ui.ctx(), &title, 520.0, |ui| {
            for (i, (key, label)) in fields(&f.kind).iter().enumerate() {
                let (at, radio) = (broadcast(&f.kind) && *key == "location", f.radio);
                let label = if at && radio { "Frequency" } else { label };
                let t = f.text.entry(key).or_default();
                controls::row(ui, label, |ui| if matches!(*key, "notes" | "synopsis" | "cast") { long |= controls::lines(ui, t, label, "", 3).has_focus() } else {
                    let r = controls::named(controls::field(ui, t, if !at { "" } else if radio { "101.1 for FM, 1010 for AM" } else { "Such as 505" }, if at { 220.0 } else { 0.0 }), label);
                    if i == 0 && f.fresh { r.request_focus() }
                    if at && radio { controls::hint(ui, band(t)); }
                });
                if at {
                    controls::row(ui, "", |ui| {
                        let mut on = f.kind == "station";
                        if controls::switch(ui, &mut on, "Audio Only").clicked() { f.kind = if on { "station" } else { "channel" }.into() }
                    });
                    controls::row(ui, "", |ui| { controls::hint(ui, if f.before.as_ref().is_some_and(|e| s(e, "kind") != f.kind) { if f.kind == "station" { "It gets under Listen. Scripts that play it listen to it from now on." } else { "It gets under Watch. Scripts that play it watch it from now on." } } else { "On: a station, under Listen. Off: a channel, under Watch." });
                    });
                }
            }
            if f.kind == "album" {
                controls::row(ui, "Tracks", |ui| long |= controls::lines(ui, &mut f.tracks, "Tracks", "One track on each line", 6).has_focus());
                if !new { controls::row(ui, "", |ui| { controls::hint(ui, "One track on each line. A track that keeps its name stays in its playlists."); }); }
            }
            controls::row(ui, if broadcast(&f.kind) { "Logo" } else { "Art" }, |ui| self.pictures.row(ui, cx, &mut f.art, f.before.as_ref(), &f.kind));
            f.fresh = false;
            if !f.error.is_empty() { ui.add_space(4.0); states::note(ui, Icon::Warning, &f.error) }
        }, |ui| {
            go = controls::button_with(ui, Icon::None, if new { "Add" } else { "Save" }, Tone::Primary, !wait && !locked, if locked { crate::LOOK_ONLY } else { "Saving..." }).clicked();
            cancel = controls::button(ui, Icon::None, "Cancel").clicked();
            if wait { states::busy(ui) }
        });
        if !wait && !locked && !long && !opened && !asking && ui.input(|i| i.key_pressed(Key::Enter)) { go = true }
        if cancel || !open { self.form = None; return }
        if go { match f.submit(have) { Ok(Some(w)) => { f.sent = true; f.error.clear(); wants.push(w) } Ok(None) => self.form = None, Err(e) => f.error = e } }
    }

    pub fn playlists(&mut self, ui: &mut Ui, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        let read = cx.ops.read::<Lists>("media", "playlists", json!({}));
        if let Some(p) = &read.value {
            // The first one is open from the start, and a new one with the window for its songs.
            if let Some(id) = self.made && p.playlists.iter().any(|x| x.id == id) {
                self.made = None;
                self.lists.select(id);
                if p.songs.is_empty() { kit::toast::info(ui.ctx(), "No stored device has songs yet. Add an album under Stored, then come back for the songs.") } else { (self.adding, self.find) = (Some(Table::default()), true) }
            }
            if self.lists.one().is_none_or(|id| !p.playlists.iter().any(|x| x.id == id)) && !read.busy && let Some(first) = p.playlists.first() { self.lists.select(first.id) }
        }
        let on = read.value.as_ref().is_some_and(|p| p.supported);
        let now = read.value.as_ref().and_then(|p| self.lists.one().and_then(|id| p.playlists.iter().find(|x| x.id == id).cloned()));
        let mut wish = self.wish.take_if(|w| matches!(w, Wish::NewPlaylist | Wish::RenamePlaylist | Wish::DeletePlaylist | Wish::ExportPlaylists | Wish::ImportPlaylists));
        let locked = crate::look_only(cx.ops);
        // A look only system: every button waits, as while a change is saved, and says why.
        let (saving, busy) = (busy, busy || locked);
        controls::pane_title(ui, "Playlists", |ui| {
            let why = if locked { crate::LOOK_ONLY } else if on { "Select a playlist first" } else { NO_LISTS };
            if controls::button_with(ui, Icon::Delete, "Delete", Tone::Quiet, on && now.is_some() && !busy, why).clicked() { wish = Some(Wish::DeletePlaylist) }
            if controls::button_with(ui, Icon::Rename, "Rename", Tone::Quiet, on && now.is_some() && !busy, why).clicked() { wish = Some(Wish::RenamePlaylist) }
            if controls::button_with(ui, Icon::Add, "New", Tone::Quiet, on && !busy, why).clicked() { wish = Some(Wish::NewPlaylist) }
            if saving || read.busy { states::busy(ui) }
        });
        if locked { controls::padded(ui, |ui| states::note(ui, Icon::Lock, crate::LOOK_ONLY)); }
        let Some(p) = read.show(ui, cx.ops, "Reading the playlists...") else { return };
        let or_locked = if locked { crate::LOOK_ONLY } else { "" };
        if !p.supported {
            if states::offer(ui, Icon::Playlist, NO_LISTS, "", &[(Icon::Add, "Add the My Music driver...")]).is_some() { wants.push(Want::Driver("My Music")) }
            return;
        }
        let run = |op: &'static str, args: Value, said: String, undo: String| Want::Run { op, args, said, undo };
        let ids = |l: &Playlist| l.songs.iter().filter_map(|s| s.id).collect::<Vec<_>>();
        let [left, right] = split::columns(ui, "media.playlists", [kit::Size::Fixed(280.0, 180.0), kit::Size::Rest(300.0)]);
        pane(ui, left, |ui| {
            let out = ui.push_id("lists", |ui| self.lists.view(LISTS, p.playlists.len(), |r| p.playlists[r].id).single().text(|r, c| if c == 0 { p.playlists[r].name.as_str().into() } else { p.playlists[r].songs.len().to_string().into() }).icon(|_| (Icon::Playlist, None)).empty("No playlists yet. \"New\" makes the first one.").accept(|h, on| { may(h)?; if locked { Err(crate::LOOK_ONLY.into()) } else if on.is_some() { Ok(()) } else { Err("Drop it on a playlist".into()) } }).show(ui)).inner;
            if let Some((h, Some(on))) = out.dropped() && !busy && let (Some(l), Some(songs)) = (p.playlists.iter().find(|l| l.id == on), h.data::<Vec<i64>>()) { wants.push(into(l, songs)) }
            if out.focused && now.is_some() { ui.input(|i| { if i.key_pressed(Key::Delete) { wish = Some(Wish::DeletePlaylist) } if i.key_pressed(Key::F2) { wish = Some(Wish::RenamePlaylist) } }) }
            if out.focused && ui.input(|i| i.key_pressed(Key::Insert)) { wish = Some(Wish::NewPlaylist) }
            out.menu(|ui, _| {
                if menu::item_with(ui, Icon::Add, "New Playlist", "Ins", None, or_locked).clicked() { wish = Some(Wish::NewPlaylist) }
                if menu::item_with(ui, Icon::Rename, "Rename Playlist", "F2", None, or_locked).clicked() { wish = Some(Wish::RenamePlaylist) }
                if menu::item_with(ui, Icon::Delete, "Delete Playlist", "Del", None, or_locked).clicked() { wish = Some(Wish::DeletePlaylist) }
            });
        });
        pane(ui, right, |ui| {
            let Some(l) = &now else { return states::empty(ui, Icon::Playlist, "Select a playlist", "Its songs show here.") };
            let picked: Vec<i64> = ids(l).into_iter().filter(|i| self.songs.selected.contains(i)).collect();
            let mut out_of = false;
            controls::pane_title(ui, &format!("Playlist: {}", l.name), |ui| {
                out_of = controls::button_with(ui, Icon::Remove, "Remove from playlist", Tone::Quiet, !picked.is_empty() && !busy, if locked { crate::LOOK_ONLY } else { "Select a song first" }).clicked();
                if controls::button_with(ui, Icon::Add, "Add songs...", Tone::Quiet, !p.songs.is_empty() && !busy, if locked { crate::LOOK_ONLY } else { "No stored device has songs yet. Add an album under Stored first" }).clicked() { (self.adding, self.find) = (Some(Table::default()), true) }
            });
            let out = ui.push_id("songs", |ui| self.songs.view(SONGS, l.songs.len(), |r| l.songs[r].id.unwrap_or(-(r as i64) - 1)).text(|r, c| { let x = &l.songs[r]; match c { 0 => x.name.as_str(), 1 => x.album.as_str(), 2 => x.artist.as_str(), _ => x.genre.as_str() }.into() }).icon(|_| (Icon::Music, None)).empty("No songs in this playlist. \"Add songs...\" puts some in.")
                .drag(SONGS_HELD).accept(|h, on| { may(h)?; if locked { Err(crate::LOOK_ONLY.into()) } else if on.is_some_and(|o| h.ids.contains(&o)) { Err("It is here already".into()) } else { Ok(()) } }).show(ui)).inner;
            if let Some(h) = kit::drag::held(ui.ctx()) && h.kind == SONGS_HELD && h.data.is_none() { kit::drag::lift(ui.ctx(), (*h).clone().with(h.ids.iter().copied().filter(|i| *i > 0).collect::<Vec<_>>())) }
            // Dropped on a song: before it, and in this order it plays.
            if let Some((h, on)) = out.dropped() && let Some(held) = h.data::<Vec<i64>>() && !busy && let Some(set) = moved(&ids(l), held, on) {
                let new = held.iter().filter(|s| !ids(l).contains(s)).count();
                wants.push(run("playlist_songs", json!({ "was": l.name, "set": set }), if new > 0 { format!("{new} {} added to {}", if new == 1 { "song" } else { "songs" }, l.name) } else { format!("Order of {} changed", l.name) }, if new > 0 { added(new, &l.name) } else { format!("change the order of {}", l.name) }));
            }
            out.menu(|ui, id| {
                let many = picked.len() > 1;
                if menu::item_with(ui, Icon::Remove, if many { "Remove these songs from the playlist" } else { "Remove from playlist" }, "Del", None, or_locked).clicked() { out_of = true }
                let others: Vec<&Playlist> = p.playlists.iter().filter(|x| x.id != l.id).collect();
                let songs = if many { picked.clone() } else { vec![id] };
                if others.is_empty() || locked { menu::item_with(ui, Icon::Playlist, "Add to playlist", "", None, if locked { crate::LOOK_ONLY } else { "There is no other playlist" }); } else { menu::sub(ui, "Add to playlist", |ui| for o in others { if menu::item(ui, Icon::Playlist, &o.name, "").clicked() { wants.push(into(o, &songs)) } }); }
            });
            if out.focused && !picked.is_empty() && ui.input(|i| i.key_pressed(Key::Delete)) { if locked { kit::toast::info(ui.ctx(), crate::LOOK_ONLY) } else { out_of = true } }
            if out_of && !picked.is_empty() {
                let n = picked.len();
                wants.push(run("playlist_songs", json!({ "was": l.name, "remove": picked }), format!("{n} {} taken out of {}", if n == 1 { "song" } else { "songs" }, l.name), area::said("remove", &if n == 1 { "a song".to_string() } else { format!("{n} songs") }, &l.name, "")));
            }
        });
        if let (Some(mut t), Some(l)) = (self.adding.take(), &now) {
            let free: Vec<&Song> = p.songs.iter().filter(|x| x.id.is_some() && !ids(l).contains(&x.id.unwrap())).collect();
            let (mut add, mut cancel, n) = (false, false, t.selected.len());
            let mut twice = None;
            let open = dialog::show(ui.ctx(), &format!("Add songs to {}", l.name), 640.0, |ui| {
                let r = controls::search(ui, &mut t.filter, "Find a song", 0.0);
                if std::mem::take(&mut self.find) { r.request_focus() }
                let r = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 320.0));
                ui.allocate_rect(r, egui::Sense::hover());
                pane(ui, r, |ui| { twice = t.view(SONGS, free.len(), |r| free[r].id.unwrap_or(0)).text(|r, c| { let x = free[r]; match c { 0 => x.name.as_str(), 1 => x.album.as_str(), 2 => x.artist.as_str(), _ => x.genre.as_str() }.into() }).icon(|_| (Icon::Music, None)).empty("Every song is in this playlist already.").show(ui).activated; });
                controls::hint(ui, "Double-click a song to add it and go on.");
            }, |ui| {
                add = controls::button_with(ui, Icon::None, &if n < 2 { "Add".to_string() } else { format!("Add {n} songs") }, Tone::Primary, n > 0 && !locked, if locked { crate::LOOK_ONLY } else { "Select one or more songs first" }).clicked();
                cancel = controls::button(ui, Icon::None, "Close").clicked();
            });
            if let Some(id) = twice && !busy {
                let name = free.iter().find(|x| x.id == Some(id)).map_or("", |x| x.name.as_str());
                wants.push(run("playlist_songs", json!({ "was": l.name, "add": [id] }), format!("\"{name}\" added to {}", l.name), area::said("add", name, "", &l.name)));
                t.selected.clear();
            }
            if add {
                let picked: Vec<i64> = free.iter().filter_map(|x| x.id).filter(|i| t.selected.contains(i)).collect();
                let n = picked.len();
                wants.push(run("playlist_songs", json!({ "was": l.name, "add": picked }), format!("{n} {} added to {}", if n == 1 { "song" } else { "songs" }, l.name), added(n, &l.name)));
            } else if open && !cancel { self.adding = Some(t) }
        }
        if locked && wish.is_some_and(|w| w != Wish::ExportPlaylists) { wish = None; kit::toast::info(ui.ctx(), crate::LOOK_ONLY) }
        let scripts = scripts(cx, now.is_some());
        match (wish, &now) {
            // The question waits for what the scripts play.
            (Some(Wish::DeletePlaylist), Some(_)) if scripts.is_none() => self.wish = wish,
            (Some(Wish::NewPlaylist), _) => wants.push(Want::Type { title: "New Playlist".into(), label: "Name of the playlist".into(), start: String::new(), yes: "Create".into(), rename: None }),
            (Some(Wish::RenamePlaylist), Some(l)) => wants.push(Want::Type { title: "Rename Playlist".into(), label: "New name".into(), start: l.name.clone(), yes: "Rename".into(), rename: Some(l.name.clone()) }),
            (Some(Wish::DeletePlaylist), Some(l)) => {
                let played = scripts.flatten().map_or(String::new(), |p| p.says(&[("playlist", l.id)]));
                wants.push(Want::Sure { title: "Delete Playlist".into(), text: format!("Delete the playlist \"{}\"{}{played} Undo brings the playlist back{}.", l.name, match l.songs.len() { 0 => "?".to_string(), 1 => " with its one song? The songs stay in their albums.".into(), n => format!(" with its {n} songs? The songs stay in their albums.") }, if played.is_empty() { "" } else { ", and the scripts play it again" }), yes: "Delete".into(), grave: false, then: vec![run("playlist_remove", json!({ "was": l.name }), format!("\"{}\" deleted", l.name), format!("delete the playlist {}", l.name))] });
            }
            (Some(Wish::ExportPlaylists), _) if !p.playlists.is_empty() => {
                let lists: Vec<Value> = p.playlists.iter().map(|l| json!({ "name": l.name, "songs": l.songs.iter().map(|x| json!({ "name": x.name, "album": x.album, "artist": x.artist })).collect::<Vec<_>>() })).collect();
                wants.push(Want::Save { name: "Playlists.json".into(), text: serde_json::to_string_pretty(&json!({ "what": "playlists", "playlists": lists })).unwrap_or_default() });
            }
            (Some(Wish::ExportPlaylists), _) => kit::toast::info(ui.ctx(), "There are no playlists to export"),
            (Some(Wish::ImportPlaylists), _) => wants.push(Want::Load { device: None, kind: None }),
            (Some(_), None) => kit::toast::info(ui.ctx(), "Select a playlist first"),
            _ => {}
        }
        if let Some(text) = self.incoming.take() { wants.extend(incoming(&text, &p)) }
    }
}

/// What the scripts play. `None`: it is being read. `Some(None)`: it could not be read, and nothing is said about it.
fn scripts(cx: &mut Cx, wanted: bool) -> Option<Option<std::sync::Arc<Played>>> {
    if !wanted { return Some(None) }
    let r = cx.ops.read::<Played>("media", "media_played", json!({}));
    if r.busy || r.value.is_none() && r.error.is_none() { None } else { Some(r.value) }
}

/// The order of a playlist when these songs are dropped before one of its songs, or at its end. `None`: nothing changes.
fn moved(now: &[i64], held: &[i64], before: Option<i64>) -> Option<Vec<i64>> {
    let mut out: Vec<i64> = now.iter().copied().filter(|s| !held.contains(s)).collect();
    let at = before.and_then(|b| out.iter().position(|s| *s == b)).unwrap_or(out.len());
    let mut new: Vec<i64> = Vec::new();
    for s in held { if !new.contains(s) { new.push(*s) } }
    out.splice(at..at, new);
    (out != now).then_some(out)
}

/// The playlists of a file that are not here yet, each with the songs this controller knows by name and album.
fn incoming(text: &str, p: &Lists) -> Vec<Want> {
    let file: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let Some(lists) = file["playlists"].as_array() else { return vec![Want::Say("This file has no playlists in it. Export Playlists makes such a file.".into())] };
    let mut out = Vec::new();
    let (mut there, mut lost) = (0, 0);
    for l in lists {
        let name = s(l, "name").trim().to_string();
        if name.is_empty() { continue }
        if p.playlists.iter().any(|x| same(&x.name, &name)) { there += 1; continue }
        let wanted = l["songs"].as_array().cloned().unwrap_or_default();
        let songs: Vec<i64> = wanted.iter().filter_map(|w| p.songs.iter().find(|x| same(&x.name, s(w, "name")) && same(&x.album, s(w, "album"))).and_then(|x| x.id)).collect();
        lost += wanted.len() - songs.len();
        let args = json!({ "name": name, "songs": songs });
        out.push(Want::Run { op: "playlist_add", args, said: format!("Playlist \"{name}\" added"), undo: format!("import the playlist {name}") });
    }
    if there > 0 || lost > 0 || out.is_empty() { out.push(Want::Say(format!("{} to add. {there} were here already{}.", out.len(), if lost > 0 { format!("; {lost} songs are not on this controller and were left out") } else { String::new() }))) }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_list_of_discs_is_read_by_what_stands_in_it() {
        let d = |t: &str| super::discs(t).0;
        let two = vec![("1".to_string(), "Casablanca".to_string()), ("2".to_string(), "Me, Myself & Irene".to_string())];
        assert_eq!(d("Location,Title\r\n1,Casablanca\r\n2,\"Me, Myself & Irene\"\r\n"), two);
        assert_eq!(d("\u{feff}Casablanca;1\nMe, Myself & Irene;2"), two, "the other way round, with semicolons");
        assert_eq!(d("3,300\n4,Heat"), [("3".to_string(), "300".to_string()), ("4".to_string(), "Heat".to_string())], "a title of numbers");
        assert_eq!(super::discs("1,Casablanca\n2,\nno place").1, ["2, ", "no place"]);
        assert!(d("Casablanca\nHeat").is_empty());
        assert_eq!(super::cells("a,\"say \"\"hi\"\"\",", ','), ["a", "say \"hi\"", ""]);
    }

    use super::*;

    fn form(kind: &str, before: Option<&Value>, set: &[(&'static str, &str)]) -> Form {
        let mut f = Form::new(223, "Cable Box", false, kind, before);
        for (k, v) in set { f.text.insert(k, v.to_string()); }
        f
    }

    #[test]
    fn a_new_channel_is_checked_before_it_is_sent() {
        let have = [json!({ "id": 4, "kind": "channel", "location": "5", "name": "News Five", "genre": "News", "description": "" })];
        assert_eq!(form("channel", None, &[("location", "9")]).submit(&have).err().unwrap(), "Type a name.");
        assert_eq!(form("channel", None, &[("name", "Nine")]).submit(&have).err().unwrap(), "Type the channel.");
        // A station on the same channel with the same name is the same entry for the controller.
        assert!(form("station", None, &[("name", "news five"), ("location", "5")]).submit(&have).err().unwrap().contains("already has"));
        let Ok(Some(Want::Run { op, args, .. })) = form("channel", None, &[("name", " Nine "), ("location", "9"), ("genre", "Kids")]).submit(&have) else { panic!("it is sent") };
        assert_eq!((op, &args), ("media_add", &json!({ "device": 223, "kind": "channel", "location": "9", "name": "Nine", "genre": "Kids" })));
    }

    #[test]
    fn lines_are_a_number_and_a_name() {
        let ok = |a: &str, n: &str| Ok((a.to_string(), n.to_string()));
        assert_eq!(typed_lines("101.1 Jazz FM"), [ok("101.1", "Jazz FM")]);
        assert_eq!(typed_lines("101.1\tJazz FM\r\n\n1010, News Ten | 7-1 Seven"), [ok("101.1", "Jazz FM"), ok("1010", "News Ten"), ok("7-1", "Seven")]);
        assert_eq!(typed_lines("Jazz FM 101.1"), [Err("Jazz FM 101.1".to_string())]);
        assert!(typed_lines("505")[0].is_err() && typed_lines("  ").is_empty());
        assert_eq!((band("101.1"), band("1010"), band("505"), band("x")), ("FM", "AM", "", ""));
    }

    #[test]
    fn a_change_sends_only_what_changed() {
        let have = [json!({ "id": 4, "kind": "channel", "location": "5", "name": "News Five", "genre": "News", "description": "Local" })];
        assert!(matches!(form("channel", Some(&have[0]), &[]).submit(&have), Ok(None)), "nothing changed, nothing sent");
        let Ok(Some(Want::Run { op, args, .. })) = form("channel", Some(&have[0]), &[("location", "505"), ("description", "")]).submit(&have) else { panic!("it is sent") };
        assert_eq!((op, &args), ("media_edit", &json!({ "device": 223, "kind": "channel", "was": { "name": "News Five", "location": "5" }, "location": "505", "description": "" })));
    }

    #[test]
    fn the_tracks_of_an_album_are_edited_as_lines() {
        let kept = json!({ "id": 1, "kind": "album", "location": "", "name": "Blue Train", "artist": "The Example Band", "tracks": [{ "id": 7, "name": "First Song" }, { "id": 8, "name": "Second Song" }] });
        let mut f = form("album", Some(&kept), &[]);
        assert_eq!(f.tracks, "First Song\nSecond Song");
        assert!(matches!(f.submit(std::slice::from_ref(&kept)), Ok(None)), "nothing changed");
        f.tracks = "Second Song\nFirst Song\nThird Song\n".into();
        let Ok(Some(Want::Run { op, args, .. })) = f.submit(std::slice::from_ref(&kept)) else { panic!("it is sent") };
        assert_eq!((op, &args), ("media_edit", &json!({ "device": 223, "kind": "album", "was": { "name": "Blue Train", "location": "" }, "tracks": [{ "id": 8, "name": "Second Song" }, { "id": 7, "name": "First Song" }, { "name": "Third Song", "artist": "The Example Band" }] })));
        // The same number of lines and one that reads differently: that track has another name now.
        assert_eq!(retracked(&kept, "First Song\nSecond Song (live)", ""), [json!({ "id": 7, "name": "First Song" }), json!({ "id": 8, "name": "Second Song (live)" })]);
        assert_eq!(retracked(&kept, "Second Song", ""), [json!({ "id": 8, "name": "Second Song" })]);
    }

    #[test]
    fn songs_are_dropped_where_the_hand_is() {
        assert_eq!(moved(&[1, 2, 3], &[3], Some(1)), Some(vec![3, 1, 2]));
        assert_eq!(moved(&[1, 2, 3], &[1], None), Some(vec![2, 3, 1]));
        assert_eq!(moved(&[1, 2], &[7, 8], Some(2)), Some(vec![1, 7, 8, 2]), "an album from another place");
        assert_eq!(moved(&[1, 2, 3], &[3], None), None, "it is there");
        let l = Playlist { id: 1, name: "Party".into(), songs: vec![Song { id: Some(2), ..Song::default() }] };
        let Want::Run { args, .. } = into(&l, &[2, 5]) else { panic!() };
        assert_eq!(args, json!({ "was": "Party", "add": [5] }));
        assert!(matches!(into(&l, &[2]), Want::Say(_)));
        let rows = [json!({ "id": 3, "kind": "album", "tracks": [{ "id": 7 }, { "id": 8 }] }), json!({ "id": 3, "kind": "movie" })];
        assert_eq!(songs_of(&rows, &[row(&rows[0]), row(&rows[1])]), [7, 8]);
        assert!(songs_of(&rows, &[row(&rows[1])]).is_empty(), "a movie has none");
    }

    #[test]
    fn a_picture_is_changed_and_taken_off() {
        let have = [json!({ "id": 4, "kind": "channel", "location": "5", "name": "News Five", "genre": "", "description": "", "art": "d8/d826" })];
        let mut f = form("channel", Some(&have[0]), &[]);
        f.art = Art::Off;
        let Ok(Some(Want::Run { args, .. })) = f.submit(&have) else { panic!("it is sent") };
        assert_eq!(args, json!({ "device": 223, "kind": "channel", "was": { "name": "News Five", "location": "5" }, "art": "" }));
        let bare = [json!({ "id": 4, "kind": "channel", "location": "5", "name": "News Five", "genre": "", "description": "" })];
        let mut f = form("channel", Some(&bare[0]), &[]);
        f.art = Art::Off;
        assert!(matches!(f.submit(&bare), Ok(None)), "there was none");
    }

    #[test]
    fn an_album_takes_its_tracks() {
        let mut f = form("album", None, &[("name", "Blue Train"), ("artist", "The Example Band")]);
        f.tracks = "First Song\n\n Second Song \n".into();
        let Ok(Some(Want::Run { args, .. })) = f.submit(&[]) else { panic!("an album needs no location") };
        assert_eq!(args["tracks"], json!([{ "name": "First Song", "artist": "The Example Band" }, { "name": "Second Song", "artist": "The Example Band" }]));
        // An album and a movie may carry the same number.
        assert_ne!(row(&json!({ "id": 1, "kind": "album" })), row(&json!({ "id": 1, "kind": "movie" })));
    }

    #[test]
    fn playlists_of_a_file_take_the_songs_this_controller_has() {
        let p = Lists { supported: true, reason: None, playlists: vec![Playlist { id: 1, name: "Party".into(), songs: vec![] }], songs: vec![Song { id: Some(2), name: "Second Song".into(), album: "Blue Train".into(), ..Song::default() }] };
        let file = json!({ "playlists": [{ "name": "party", "songs": [] }, { "name": "Dinner", "songs": [{ "name": "second song", "album": "Blue Train" }, { "name": "Gone", "album": "Lost" }] }] }).to_string();
        let w = incoming(&file, &p);
        let Want::Run { op, args, .. } = &w[0] else { panic!() };
        assert_eq!((*op, args), ("playlist_add", &json!({ "name": "Dinner", "songs": [2] })));
        let Want::Say(said) = &w[1] else { panic!() };
        assert_eq!(said, "1 to add. 1 were here already; 1 songs are not on this controller and were left out.");
        assert!(matches!(incoming("{}", &p).as_slice(), [Want::Say(_)]));
    }
}
