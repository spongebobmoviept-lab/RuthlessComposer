//! What the agents of a project keep, for Compare: timers, messages, announcements, wake times, media scenes, buttons,
//! macros, and the settings of an agent itself. Lighting scenes and schedules have their own kinds in `compare.rs`.
//!
//! Each thing with a name (a timer, a message) is one row with a line for each of its values, so a changed one shows
//! the line that differs and a new one is told once. A value the table below has no word for is never dropped in
//! silence: it goes to [`Kept::others`], because nobody can say whether a person set it.

use c4_ctx::c4_core::Element;
use std::collections::BTreeMap;

/// One thing an agent keeps, or one setting of the agent.
#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    /// "Hall Light Off", or for a setting "Volume limit".
    pub name: String,
    /// The number the agent gave it, where it has one: it stays when the name changes.
    pub id: Option<String>,
    pub shown: String,
}
#[derive(Debug, Default)]
pub struct Kept {
    pub things: Vec<Thing>,
    /// By the tag they are stored under.
    pub others: BTreeMap<String, String>,
}

/// How a value is said.
#[derive(Clone, Copy)]
enum Say { Plain, YesNo, Ms, Secs, Percent, Minutes, Item, Volume, Days }
use Say::*;

/// Tag or attribute, the tag it stands in ("" for any), its word, and how it is said.
const WORDS: &[(&str, &str, &str, Say)] = &[
    // Timer
    ("timer", "timeval", "Time", Ms), ("timer", "repeating", "Repeats", YesNo),
    // Push and Email Notification
    ("template", "category", "Category", Plain), ("template", "severity", "Severity", Plain), ("", "subject", "Subject", Plain), ("", "message", "Text", Plain), ("", "body", "Text", Plain), ("", "to", "To", Plain),
    ("template", "attachments", "Attachments", Plain),
    // Backup
    ("", "backups_enabled", "Automatic backup", YesNo), ("", "days", "Days", Days), ("backup_schedule", "hour", "Hour", Plain), ("backup_schedule", "minute", "Minute", Plain),
    ("", "INCLUDE_PROJECT_DATA", "Includes Project Data", YesNo), ("", "INCLUDE_PERSONAL_INFO", "Includes Personal Data", YesNo), ("", "INCLUDE_DRIVERS", "Includes Drivers", YesNo), ("", "INCLUDE_MEDIA", "Includes Media", YesNo),
    ("", "INCLUDE_COVER_ART", "Includes Cover Art", YesNo), ("", "INCLUDE_SCREEN_SAVER", "Includes Screen Saver", YesNo), ("", "INCLUDE_ANNOUNCEMENTS", "Includes Announcements", YesNo), ("", "INCLUDE_WALLPAPER", "Includes Wallpaper", YesNo),
    // Media Sessions
    ("", "upper_volume_threshold", "Volume limit", Percent),
    // History
    ("", "storage_days", "Days kept", Plain), ("", "storage_max_records", "Records kept at most", Plain), ("", "max_result_set_size", "Records in one answer at most", Plain), ("", "max_concurrent_queries", "Questions at the same time", Plain), ("", "record_system_events", "Record system events", YesNo),
    // UI Configuration, System Diagnostics, Driver Update
    ("", "display_logo", "Display logo", YesNo), ("", "show_history", "Show history", YesNo), ("touch_panel", "custom_wallpaper", "Wallpaper on touch screens", Plain), ("on_screen", "custom_wallpaper", "Wallpaper on TVs", Plain),
    ("", "is_trouble_reporting_enabled", "Trouble reports", YesNo), ("", "auto_update_enabled", "Automatic driver updates", YesNo), ("", "excluded_files", "Drivers left out of updates", Plain),
    // Custom Buttons
    ("screen", "roomid", "Room", Item),
    // Wake/Sleep: what is set up, and what the people in the house chose on their screen
    ("wakeuptime_default", "hour", "Wake, hour", Plain), ("wakeuptime_default", "min", "Wake, minute", Plain), ("wakeuptime_default", "days_default", "Days", Days), ("goodnighttime_default", "min", "Fall asleep after", Minutes),
    ("wakeuptime", "hour", "Wake, hour", Plain), ("wakeuptime", "min", "Wake, minute", Plain), ("wakeuptime", "days", "Days", Days), ("goodnighttime", "min", "Fall asleep after", Minutes), ("wakeup", "enabled", "Wake is on", YesNo), ("goodnight", "enabled", "Sleep is on", YesNo),
    ("lights", "visible", "Lights shown", YesNo), ("lights", "enabled_default", "Lights", YesNo), ("lights", "enabled", "Lights", YesNo), ("lights", "lightid_default", "Light", Item), ("lights", "lightid", "Light", Item), ("lights", "ramprate_default", "Lights reach full in", Secs), ("lights", "ramprate", "Lights reach full in", Secs),
    ("media", "visible", "Media shown", YesNo), ("media", "enabled_default", "Media", YesNo), ("media", "enabled", "Media", YesNo), ("media", "tvonly", "TV only", YesNo), ("media", "sourceid_default", "Source", Item), ("media", "sourceid", "Source", Item), ("media", "mediaid_default", "Channel or station", Plain), ("media", "mediaid", "Channel or station", Plain), ("media", "type_default", "Kind of media", Plain),
    ("blinds", "visible", "Shades shown", YesNo), ("blinds", "enabled_default", "Shades", YesNo), ("blinds", "enabled", "Shades", YesNo), ("blinds", "blindid_default", "Shade", Item), ("blinds", "blindid", "Shade", Item),
    ("temp", "visible", "Temperature shown", YesNo), ("temp", "enabled_default", "Temperature", YesNo), ("temp", "enabled", "Temperature", YesNo), ("temp", "mode_default", "Temperature mode", Plain), ("temp", "mode", "Temperature mode", Plain), ("temp", "setpoint_default", "Set to", Plain), ("temp", "setpoint", "Set to", Plain),
    // Media Scenes
    ("", "AlwaysActive", "Always active", YesNo), ("", "HasDiscreteVolume", "One volume for all rooms", YesNo), ("", "sceneInitialVolume", "Volume it starts at", Percent),
    ("room", "volumeLevel", "starts at", Percent), ("room", "setInitialVolume", "sets the volume at the start", YesNo), ("room", "selectionsLinked", "source follows", YesNo), ("room", "volumeLinked", "volume follows", YesNo), ("room", "muteLinked", "mute follows", YesNo), ("room", "roomOffLinked", "off follows", YesNo),
    // Announcements
    ("announcement", "priority", "Priority", Plain), ("announcement", "targettime", "Play within", Secs), ("announcement", "playafter", "Play anyway after", Secs), ("announcement", "killafter", "Not after", Secs),
    ("video", "text", "Text", Plain), ("video", "file", "Picture", Plain), ("video", "delay", "Picture after", Ms), ("video", "timeout", "Message stays for", Ms), ("video", "OKButton", "OK button", YesNo), ("video", "variableName", "Variable in the text", Plain),
    ("audio", "file", "Sound", Plain), ("audio", "isurl", "Sound from the internet", YesNo), ("audio", "delay", "Sound after", Ms), ("audio", "delayStop", "Pause after the sound", Ms),
    ("room", "volume", "volume", Volume), ("touchscreen", "volume", "volume", Volume), ("navigator", "onscreen", "on the TV", YesNo),
];
/// Numbers the agent keeps for itself, what it reports, and what is told by the name of the thing.
const NOT: &[&str] = &[
    "id", "name", "lastid", "last_event_id", "current_id", "templateid", "version", "status", "paused_remaining", "expired", "timestamp", "title", "sceneid", "deviceid", "second", "auto_update_set_by_dealer",
    "min_upper_volume_threshold", "max_upper_volume_threshold", "displayID", "variableID", "dynamic", "advanced", "room_id", "groups",
];
/// Things with a name of their own. The other tags only hold them together.
const THINGS: &[&str] = &["timer", "template", "macro", "announcement", "scene", "screen", "wakeup", "goodnight"];
/// Agents that hold an account or people: their names and keys are nobody's difference.
const PRIVATE: &[&str] = &["control4_agent_remoteaccess", "control4_agent_identity", "control4_agent_access"];

fn number(v: &str) -> Option<f64> { v.trim().parse().ok() }
fn time(seconds: f64) -> String {
    let (m, s) = ((seconds / 60.0).floor(), seconds % 60.0);
    match (m as i64, s) { (0, s) => format!("{s} s"), (m, s) if s == 0.0 => format!("{m} min"), (m, s) => format!("{m} min {s} s") }
}
fn said(say: Say, v: &str, name: &dyn Fn(i64) -> String) -> String {
    let v = v.trim();
    if v.is_empty() { return "none".into() }
    match say {
        Plain => v.replace('\n', " "),
        YesNo => if v == "1" || v.eq_ignore_ascii_case("true") { "Yes".into() } else { "No".into() },
        Ms => number(v).map_or_else(|| v.into(), |n| time(n / 1000.0)),
        Secs => number(v).map_or_else(|| v.into(), time),
        Minutes => format!("{v} min"),
        Percent => format!("{v}%"),
        // "mon,fri" is said "Mon, Fri".
        Days => v.split(',').map(|d| { let mut c = d.trim().chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect::<Vec<_>>().join(", "),
        Volume => if number(v).is_some_and(|n| n < 0.0) { "as it is".into() } else { format!("{v}%") },
        Item => match v.parse::<i64>() { Ok(0) => "all".into(), Ok(i) => name(i), Err(_) => v.into() },
    }
}

/// `${100001::109}` in a text as the name of the variable: the numbers of two projects differ.
fn with_names(t: &str, variable: &dyn Fn(i64, i64) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(a) = rest.find("${") {
        let Some(b) = rest[a..].find('}') else { break };
        let inside = &rest[a + 2..a + b];
        let known = inside.split_once("::").and_then(|(d, v)| variable(d.trim().parse().ok()?, v.trim().parse().ok()?));
        out.push_str(&rest[..a]);
        match known { Some(n) => out.push_str(&format!("[{n}]")), None => out.push_str(&rest[a..=a + b]) }
        rest = &rest[a + b + 1..];
    }
    out + rest
}

struct Reader<'a> { item: &'a dyn Fn(i64) -> String, variable: &'a dyn Fn(i64, i64) -> Option<String>, timer: &'a dyn Fn(&str) -> Option<String>, out: Kept, /** Wake/Sleep: the room of a record, by its number */ rooms: BTreeMap<String, String> }
impl Reader<'_> {
    fn leaf(&mut self, inside: &str, tag: &str, value: &str, before: &str, lines: &mut Vec<(String, String)>) {
        if NOT.contains(&tag) || tag.starts_with('@') { return }
        match WORDS.iter().find(|w| w.1 == tag && (w.0.is_empty() || w.0 == inside)) {
            Some(w) => lines.push((format!("{before}{}", w.2), with_names(&said(w.3, value, self.item), self.variable))),
            None if value.trim().is_empty() => {}
            None => { self.out.others.entry(tag.to_string()).and_modify(|v| *v += &format!("|{value}")).or_insert(value.to_string()); }
        }
    }
    /// The values of one element: its attributes and what is in it. Things with a name go to `out` by themselves.
    fn walk(&mut self, e: &Element, before: &str, lines: &mut Vec<(String, String)>) {
        // The room of a thing is in its name where it has no other.
        for (k, v) in &e.attrs { if !(k == "roomid" && e.name == "scene") { self.leaf(&e.name, k, v, before, lines) } }
        for c in &e.children {
            if THINGS.contains(&c.name.as_str()) { self.thing(c); continue }
            match c.name.as_str() {
                // One line for a room or a screen: "Kitchen: starts at 25%, source follows: Yes".
                "room" | "navigator" | "touchscreen" => {
                    let mut own = vec![];
                    self.walk(c, "", &mut own);
                    let id = c.child_text("deviceid").or_else(|| c.attr("id")).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
                    lines.push((format!("{before}{}", (self.item)(id)), if own.is_empty() { "in it".into() } else { own.into_iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ") }));
                }
                "button" => lines.push((format!("{before}Button {}", c.child_text("title").unwrap_or("").trim().trim_start_matches("button")), c.child_text("name").unwrap_or("").trim().to_string())),
                // A list of days or files is one value, whatever its parts are called.
                "days" | "excluded_files" | "attachments" => {
                    let all: Vec<String> = if c.children.is_empty() { vec![c.text.trim().to_string()] } else { c.children.iter().map(|x| { let t = x.text_content().trim().to_string(); if t.is_empty() || matches!(t.to_lowercase().as_str(), "true" | "1") { x.name.clone() } else { t } }).collect() };
                    self.leaf(&e.name, &c.name, &all.join(", "), before, lines);
                }
                _ if c.children.is_empty() && c.attrs.is_empty() => self.leaf(&e.name, &c.name, &c.text, before, lines),
                _ => self.walk(c, before, lines),
            }
        }
    }
    fn thing(&mut self, e: &Element) {
        let id = ["id", "sceneid"].iter().find_map(|k| e.attr(k)).or_else(|| ["id", "templateid", "sceneid"].iter().find_map(|k| e.child_text(k))).map(|t| t.trim().to_string());
        let name = e.attr("name").or_else(|| e.child_text("name")).map(|t| t.trim().to_string());
        let name = match (e.name.as_str(), name) {
            ("timer", n) => id.as_deref().and_then(self.timer).or(n).unwrap_or_default(),
            (_, Some(n)) => n,
            // A room wakes and sleeps: the record is told by the room.
            ("scene", None) => { let r = e.attr("roomid").and_then(|t| t.trim().parse().ok()).map(self.item).unwrap_or_default(); if let Some(i) = &id { self.rooms.insert(i.clone(), r.clone()); } r }
            (k, None) => format!("{}, {} as set on the screen", id.as_ref().and_then(|i| self.rooms.get(i)).cloned().unwrap_or_default(), if k == "wakeup" { "wake" } else { "sleep" }),
        };
        let mut lines = vec![];
        self.walk(e, "", &mut lines);
        let shown = if lines.is_empty() { "there".to_string() } else { lines.into_iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n") };
        // The number is only good beside others of the same kind.
        self.out.things.push(Thing { name, id: id.map(|i| format!("{} {i}", e.name)), shown });
    }
}

/// What one agent keeps. `file`: its driver file. `item`: what an item is called; `variable`, `timer`: by their numbers.
pub fn read(file: &str, state: &Element, item: &dyn Fn(i64) -> String, variable: &dyn Fn(i64, i64) -> Option<String>, timer: &dyn Fn(&str) -> Option<String>) -> Kept {
    if PRIVATE.iter().any(|p| file.to_lowercase().starts_with(p)) { return Kept::default() }
    let mut r = Reader { item, variable, timer, out: Kept::default(), rooms: BTreeMap::new() };
    let mut own = vec![];
    // The settings of a downloaded agent stand on its page of properties: those are compared like the ones of a device.
    if state.iter("property").next().is_none() { r.walk(state, "", &mut own) }
    r.out.things.extend(own.into_iter().map(|(name, shown)| Thing { name, id: None, shown }));
    r.out
}

/// The name of an event of an agent, in the words of the program: a button of a menu, a macro.
pub fn events(file: &str, state: &Element, item: &dyn Fn(i64) -> String) -> Vec<(i64, String)> {
    let id = |e: &Element| e.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
    let name = |e: &Element| e.child_text("name").unwrap_or("").trim().to_string();
    let f = file.to_lowercase();
    if f.contains("agent_macros") { return state.iter("macro").map(|m| (id(m), format!("When macro '{}' is executed", name(m)))).collect() }
    if f.contains("agent_custombuttons") {
        return state.iter("screen").flat_map(|s| {
            let room = s.attr("roomid").and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
            let room = if room == 0 { "All Rooms".to_string() } else { item(room) };
            s.iter("button").map(|b| (id(b), format!("When button '{}' of menu '{}' in {room} is pressed", name(b), name(s)))).collect::<Vec<_>>()
        }).collect();
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(file: &str, xml: &str) -> Kept {
        read(file, &Element::parse(xml).unwrap(), &|i| format!("item {i}"), &|d, v| (d == 100001).then(|| format!("variable {v}")), &|_| None)
    }
    fn rows(k: &Kept) -> Vec<String> { k.things.iter().map(|t| format!("{} | {}", t.name, t.shown.replace('\n', " / "))).collect() }

    #[test]
    fn a_timer_a_message_and_a_limit() {
        let t = |ms: &str, left: &str| of("control4_agent_timer.c4i", &format!("<timers><lastid>2</lastid><version>3</version><timer name=\"Hall Light Off\" id=\"1\" timeval=\"{ms}\" repeating=\"0\" status=\"{left}\" paused_remaining=\"{left}\" expired=\"0\"/></timers>"));
        assert_eq!(rows(&t("180000", "0")), ["Hall Light Off | Time: 3 min / Repeats: No"]);
        assert_eq!(rows(&t("90500", "7")), ["Hall Light Off | Time: 1 min 30.5 s / Repeats: No"], "a running timer is no difference");
        let p = of("control4_agent_notification.c4i", "<notification_data><categories/><current_id>3</current_id><templates><template><templateid>3</templateid><name>Too Many Doors</name><category>2</category><severity>4</severity><subject>Doors</subject><message>Opened ${100001::109} times, ${5::6} left</message><timestamp>1</timestamp><attachments/></template></templates></notification_data>");
        assert_eq!(rows(&p), ["Too Many Doors | Category: 2 / Severity: 4 / Subject: Doors / Text: Opened [variable 109] times, ${5::6} left / Attachments: none"]);
        assert_eq!(p.things[0].id.as_deref(), Some("template 3"));
        assert_eq!(rows(&of("control4_agent_media_sessions.c4i", "<a><i><upper_volume_threshold>75</upper_volume_threshold><min_upper_volume_threshold>10</min_upper_volume_threshold></i><groups/></a>")), ["Volume limit | 75%"]);
    }
    #[test]
    fn days_rooms_and_buttons_are_one_line_each() {
        let b = of("control4_agent_backup.c4i", "<backup_agent><backups_enabled>True</backups_enabled><backup_schedule><days><day>mon</day><day>fri</day></days><hour>2</hour><minute>0</minute><second>0</second></backup_schedule></backup_agent>");
        assert_eq!(rows(&b), ["Automatic backup | Yes", "Days | Mon, Fri", "Hour | 2", "Minute | 0"]);
        let m = of("control4_agent_audioscenes.c4i", "<audio_scenes><sceneid>1</sceneid><scenes><scene><sceneid>1</sceneid><name>Downstairs</name><AlwaysActive>False</AlwaysActive><rooms><room><deviceid>15</deviceid><volumeLevel>25</volumeLevel><volumeLinked>1</volumeLinked></room></rooms></scene></scenes></audio_scenes>");
        assert_eq!(rows(&m), ["Downstairs | Always active: No / item 15: starts at 25%, volume follows Yes"]);
        let c = "<screens><screen roomid=\"17\"><id>2</id><name>Film</name><buttons><button><id>17202</id><name>Film Time</name><title>button1</title></button></buttons></screen></screens>";
        assert_eq!(rows(&of("control4_agent_custombuttons.c4i", c)), ["Film | Room: item 17 / Button 1: Film Time"]);
        assert_eq!(events("control4_agent_custombuttons.c4i", &Element::parse(c).unwrap(), &|i| format!("item {i}")), [(17202, "When button 'Film Time' of menu 'Film' in item 17 is pressed".to_string())]);
    }
    #[test]
    fn a_wake_up_is_told_by_its_room() {
        let w = of("control4_agent_wakeup_goodnight.c4i", "<s><l><scene id=\"1\" roomid=\"23\"><wakeuptime_default hour=\"6\" min=\"45\" days_default=\"mon,tue\"/><lights visible=\"true\" lightid_default=\"52\" ramprate_default=\"600\"/></scene></l><n><wakeup sceneid=\"1\" enabled=\"0\"><wakeuptime hour=\"7\" min=\"0\" days=\"all\"/></wakeup></n></s>");
        assert_eq!(rows(&w), ["item 23 | Wake, hour: 6 / Wake, minute: 45 / Days: Mon, Tue / Lights shown: Yes / Light: item 52 / Lights reach full in: 10 min", "item 23, wake as set on the screen | Wake is on: No / Wake, hour: 7 / Wake, minute: 0 / Days: All"]);
    }
    #[test]
    fn what_nobody_here_knows_is_said_apart_and_accounts_are_left_out() {
        let k = of("some_agent.c4z", "<state><strange>7</strange><empty/></state>");
        assert!(k.things.is_empty());
        assert_eq!(k.others, BTreeMap::from([("strange".to_string(), "7".to_string())]));
        let r = of("control4_agent_remoteaccess.c4i", "<account_info><username>someone</username></account_info>");
        assert!(r.things.is_empty() && r.others.is_empty());
    }
}
