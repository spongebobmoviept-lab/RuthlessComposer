//! The answers of the `media` ops. Only what the page uses is named.
use area::Value;
use kit::Icon;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Item { pub id: i64, pub name: String, /** False: a number that is no item any more. */ pub known: bool, pub kind: Option<String>, pub proxy: Option<String>, pub group: Option<String>, pub room_id: Option<i64>, pub room: Option<String>, pub connection_label: String, pub audio_path: Option<bool>, pub binding: String, pub driver: Value, pub driver_file: Option<String>, /** The first part of the same driver, when this is another one. */ pub part_of: Option<i64>, /** The radio bands it has an input for. */ pub bands: Vec<String>, pub listen: bool, pub watch: bool }
impl Item {
    pub fn icon(&self) -> Icon { crate::live::icon("av", self.proxy.as_deref().unwrap_or("")) }
    pub fn at(&self) -> &str { self.room.as_deref().unwrap_or("") }
}
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Overview { pub rooms: Vec<RoomRow>, pub groups: Vec<Group>, pub devices: Vec<Item>, pub agents: Agents, pub playlists: Playlists }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct RoomRow { pub id: i64, pub name: String, pub location: String, pub listen: usize, pub watch: usize }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Group { pub key: String, pub label: String }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Agents { pub recently_played: Option<Item>, pub media_sessions: Option<Item> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Playlists { pub supported: bool, pub reason: Option<String> }

/// How many entries each device keeps, by kind.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Counts { pub devices: BTreeMap<String, BTreeMap<String, usize>> }
impl Counts {
    /// "1 station", "40 channels", "3 entries" when there are both. `None`: not known (yet).
    pub fn say(&self, id: i64) -> Option<String> {
        let c = self.devices.get(&id.to_string())?;
        let some: Vec<(&String, usize)> = c.iter().filter(|(_, n)| **n > 0).map(|(k, n)| (k, *n)).collect();
        Some(match some.as_slice() { [] => "empty".into(), [(k, 1)] => format!("1 {k}"), [(k, n)] => format!("{n} {k}s"), all => format!("{} entries", all.iter().map(|a| a.1).sum::<usize>()) })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Matrix { pub rooms: Vec<RoomRow>, pub sources: Vec<Source> }
impl Matrix {
    /// The same with one room.
    pub fn only(&self, room: i64) -> Matrix { Matrix { rooms: self.rooms.iter().filter(|r| r.id == room).cloned().collect(), sources: self.sources.clone() } }
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Source { #[serde(flatten)] pub item: Item, pub rooms: BTreeMap<String, Can> }
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(default)]
pub struct Can { pub listen: bool, pub watch: bool }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Room { pub id: i64, pub name: String, pub location: String, pub listen: Vec<Item>, pub watch: Vec<Item>, pub video_wall: Vec<Item>, pub endpoints: Vec<End>, pub now: Now, pub volumes: Option<Volumes> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct End { pub name: String, pub bound: Vec<Item> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Now { pub selected: Option<Item>, pub audio_path: Option<Vec<Item>>, pub video_path: Option<Vec<Item>>, pub audio_path_raw: Option<String>, pub video_path_raw: Option<String>, pub linked_rooms: Option<String>, pub media_info: Value }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Volumes { pub use_defaults: bool, pub audio: Option<i64>, pub video: Option<i64>, pub mute_when_paused: bool }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Device { #[serde(flatten)] pub item: Item, pub driver_info: BTreeMap<String, Value>, pub capabilities: Vec<NameValue>, /** Every connection it has, also the free ones. */ pub points: Vec<Wire>, pub used_by: Vec<Item> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NameValue { pub name: String, pub value: Option<String> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Wire { pub name: String, #[serde(rename = "type")] pub kind: String, pub direction: String, pub class: Option<String>, pub to: Vec<Item> }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Recent { pub installed: bool, pub reason: String, pub history_size: Option<i64>, pub settings: Vec<Setting>, pub entries: Vec<Played>, pub rooms: Vec<PlayedIn> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Setting { pub name: String, pub value: Option<String>, pub options: Vec<String> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Played { pub key: String, pub title: Option<String>, pub subtitle: Option<String>, pub item_type: Option<String>, pub driver: Option<Item>, pub played_at: Option<i64> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PlayedIn { pub id: i64, pub name: String, pub entries: Vec<Played> }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sessions { pub installed: bool, pub reason: String, pub info: Option<Limit>, pub groups: Vec<Value> }
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Limit { pub upper_volume_threshold: Option<i64>, pub min: Option<i64>, pub max: Option<i64> }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Scan { /** False: this controller has no media scanner. */ pub scanner: Option<bool>, pub schedule: Value, pub schedule_set: bool, pub storage: Vec<Item>, pub versions: Vec<Version> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Version { pub name: String, pub version: String }

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Library { pub lists: Vec<List> }
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct List { pub key: String, pub label: String, pub understood: bool, pub rows: Vec<Value> }

/// Any JSON as one line of words, for entries whose shape was never seen.
pub fn words(v: &Value) -> String {
    match v {
        Value::Null => String::new(), Value::String(s) => s.trim().to_string(), Value::Bool(_) | Value::Number(_) => v.to_string(),
        Value::Array(a) => a.iter().map(words).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        Value::Object(o) => o.iter().filter(|(k, _)| k.as_str() != "tag").map(|(k, v)| (k, words(v))).filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join(", "),
    }
}
/// When, as every page of the program writes it.
pub fn when(unix: i64) -> String { kit::when::secs(unix).full() }
