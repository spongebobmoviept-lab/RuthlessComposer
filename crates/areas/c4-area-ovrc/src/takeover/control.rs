//! Control of a house (`native/OVRC-FULL.md`, slice 8): routines, the programs of a controller, its cloud backups, the rooms.
//! The fields are the ones of OvrC's own page (`index-C5P1lKgh.js`, `index-Ck7gTyar.js`, December 2026).
//!
//! * A routine is only ever deleted by its number: the call without one may delete all of them, and has no line in `wire.rs`.
//! * A backup is brought back over the running project. So today's project has to lie on this computer first, and the program
//!   looks itself whether it does.
//! * A command for the controller comes out of [`COMMANDS`], with one checked word behind it. There is no free line: `dman` can
//!   clear a project and `dpkg` can put software on, and both are commands of OvrC's page.
//! * What OvrC's page never sends is not guessed: deleting a cloud backup, `v1/control4/backup`, `syncagent` and `v1/drivers`.

use super::change::What;
use super::gear::for_a_person;
use super::{is, layer, told, Todo as Any};
use crate::house::{is_controller, name, number, rows, text, Place};
use crate::way::Tries;
use crate::wire::{Call, Ext, Id};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    RoutineAdd { device: Id, file: String },
    Routine { device: Id, routine: Ext, name: Option<String>, on: Option<bool> },
    RoutineSet { device: Id, routine: Ext, object: String, value: Option<Value> },
    RoutineGone { device: Id, routine: Ext },
    Cec { device: Id, on: bool },
    Program { device: Id, program: String, on: bool, person: bool },
    LogLevel { device: Id, program: String, level: &'static str },
    CheckIn(Id),
    Sync(Id),
    Logs(Id),
    Command { device: Id, command: &'static str, about: String },
    BackupNow { location: Id, with: Vec<&'static str> },
    BackupClock { location: Id, on: Option<bool>, days: Option<Vec<usize>>, hour: Option<i64>, with: Option<Vec<&'static str>> },
    BackupBack { location: Id, backup: String },
    RoomNew { location: Id, name: String },
    RoomName { location: Id, room: String, name: String },
    RoomGone { location: Id, room: String },
    RoomsTake { location: Id, rooms: Option<Vec<String>> },
}
impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::RoutineAdd { .. } => "routine_add",
            Todo::Routine { .. } => "routine_change",
            Todo::RoutineSet { .. } => "routine_set",
            Todo::RoutineGone { .. } => "routine_delete",
            Todo::Cec { .. } => "cec_set",
            Todo::Program { person: true, .. } => "director_stop",
            Todo::Program { .. } => "program_set",
            Todo::LogLevel { .. } => "program_log_level",
            Todo::CheckIn(_) => "controller_check_in",
            Todo::Sync(_) => "controller_sync",
            Todo::Logs(_) => "controller_logs",
            Todo::Command { .. } => "controller_command",
            Todo::BackupNow { .. } => "cloud_backup_now",
            Todo::BackupClock { .. } => "cloud_backup_clock",
            Todo::BackupBack { .. } => "cloud_backup_restore",
            Todo::RoomNew { .. } => "room_add",
            Todo::RoomName { .. } => "room_rename",
            Todo::RoomGone { .. } => "room_delete",
            Todo::RoomsTake { .. } => "rooms_take",
        }
    }
    /// A location is looked at before anything else, a device together with itself.
    pub(super) fn whose(&self) -> Option<Id> {
        match self {
            Todo::BackupNow { location, .. } | Todo::BackupClock { location, .. } | Todo::BackupBack { location, .. } | Todo::RoomNew { location, .. } | Todo::RoomName { location, .. } | Todo::RoomGone { location, .. } | Todo::RoomsTake { location, .. } => Some(location.clone()),
            _ => None,
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = self.whose().map(|l| ("location", l.to_string())).into_iter().collect();
        match self {
            Todo::RoutineAdd { device, .. } | Todo::Cec { device, .. } | Todo::CheckIn(device) | Todo::Sync(device) | Todo::Logs(device) | Todo::Command { device, .. } => out.push(("device", device.to_string())),
            Todo::Routine { device, routine, .. } | Todo::RoutineSet { device, routine, .. } | Todo::RoutineGone { device, routine } => out.extend([("device", device.to_string()), ("routine", routine.to_string())]),
            Todo::Program { device, program, .. } | Todo::LogLevel { device, program, .. } => out.extend([("device", device.to_string()), ("program", program.clone())]),
            Todo::BackupBack { backup, .. } => out.push(("backup", backup.clone())),
            Todo::RoomName { room, .. } | Todo::RoomGone { room, .. } => out.push(("room", room.clone())),
            _ => {}
        }
        out
    }
}

/// What a command needs behind it.
#[derive(Clone, Copy, PartialEq)]
enum About {
    /// Nothing from the person: this goes along.
    Fixed(&'static str),
    Address(&'static str),
    /// A folder or a file of the controller.
    Path(&'static str),
    /// A file under `/var/log`, and no other: elsewhere there are keys and passwords.
    Log(&'static str),
    Word,
}
/// Command, what it shows, what goes along, and whether it goes on until it is stopped. All of them only look.
const COMMANDS: [(&str, &str, About, bool); 21] = [
    ("uptime", "How long it has been running, and how busy it is", About::Fixed(""), false),
    ("df", "How full its disks are", About::Fixed("-h"), false),
    ("free", "Its memory", About::Fixed("-m"), false),
    ("top", "What runs now, the busiest first", About::Fixed("-b -n 1"), false),
    ("psreal", "Every program that runs", About::Fixed(""), false),
    ("vmstat", "Memory and processor in numbers", About::Fixed(""), false),
    ("iostat", "How busy its disks are", About::Fixed(""), false),
    ("mpstat", "How busy each processor is", About::Fixed(""), false),
    ("mount", "Its disks and where they hang", About::Fixed(""), false),
    ("netstat", "Its open connections", About::Fixed("-an"), false),
    ("dmesg", "What the system itself wrote down since the start", About::Fixed(""), false),
    ("dpkg", "The software on it, with versions", About::Fixed("-l"), false),
    ("ping", "Does an address answer the controller", About::Address("-c 4 "), false),
    ("nslookup", "Does the controller find a name on the internet", About::Address(""), false),
    ("traceroute", "The way from the controller to an address", About::Address(""), true),
    ("pgrep", "Does a program of this name run", About::Word, false),
    ("ls", "What is in a folder", About::Path("-l "), false),
    ("du", "How big a folder is", About::Path("-sh "), false),
    ("cat", "A log, all of it", About::Log(""), false),
    ("zcat", "An older log that was packed", About::Log(""), false),
    ("tail", "A log as it grows, for 20 seconds", About::Log("-f "), true),
];
/// How often something that goes on is asked, and how long at most.
const EVERY: Duration = Duration::from_secs(2);
const TAIL: usize = 10;
const TRACE: usize = 45;

const LEVELS: [&str; 7] = ["default", "trace", "debug", "info", "warning", "error", "fatal"];
const DAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
/// What can go into a cloud backup: our word, the field of the house's way, the field of the older way, in words.
const WITH: [(&str, &str, &str, &str); 6] = [
    ("personal", "hasPersonalInfo", "personalInfo", "personal details"),
    ("media", "hasMediainfo", "media", "the lists of music and films"),
    ("announcements", "hasAnnouncements", "announcements", "announcements"),
    ("wallpaper", "hasWallpaper", "wallpaper", "wallpapers"),
    ("screensaver", "hasScreensaver", "", "screen savers"),
    ("cover_art", "hasCoverArt", "", "cover pictures"),
];
/// The longest name of a room that OvrC's page takes.
const ROOM: usize = 31;
const NEW: &str = "OvrC did not show this in the way the program knows, so nothing is changed here.";

fn bad(m: impl Into<String>) -> AreaError {
    AreaError::bad_request(m)
}
fn new() -> AreaError {
    AreaError::unsupported(NEW)
}
fn already(says: &str) -> AreaResult {
    Ok(json!({ "sent": false, "done": true, "says": says }))
}
/// A number or a text as a text: OvrC has both for its ids.
pub(super) fn plain(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
pub(super) fn label(s: &str, most: usize) -> AreaResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > most || s.chars().any(char::is_control) {
        return Err(bad(format!("A name has 1 to {most} characters.")));
    }
    Ok(s.to_string())
}
fn flag(a: &Args, k: &str) -> AreaResult<Option<bool>> {
    if a.get(k).is_some_and(|v| !v.is_null()) { a.bool(k).map(Some) } else { Ok(None) }
}
fn texts(a: &Args, k: &str) -> AreaResult<Option<Vec<String>>> {
    let Some(v) = a.get(k).filter(|v| !v.is_null()) else { return Ok(None) };
    v.as_array().and_then(|l| l.iter().map(|x| x.as_str().map(|s| s.trim().to_string())).collect()).map(Some).ok_or_else(|| bad(format!("\"{k}\" is a list of texts.")))
}
fn with_of(a: &Args) -> AreaResult<Option<Vec<&'static str>>> {
    let Some(l) = texts(a, "with")? else { return Ok(None) };
    let one = |w: &String| WITH.iter().find(|x| x.0 == w).map(|x| x.0).ok_or_else(|| bad(format!("Into a backup can go: {}.", WITH.map(|x| x.0).join(", "))));
    l.iter().map(one).collect::<AreaResult<_>>().map(Some)
}
/// Letters, digits and a few signs. Nothing that a shell reads as more than one word.
fn one_word(s: &str, more: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && !s.starts_with('-') && s.bytes().all(|b| b.is_ascii_alphanumeric() || more.as_bytes().contains(&b))
}
/// The command as it goes out: its name, and what stands behind it.
fn command_of(command: &str, about: &str) -> AreaResult<(&'static str, String)> {
    let c = COMMANDS.iter().find(|c| c.0 == command.trim()).ok_or_else(|| bad(format!("This program runs only commands that look: {}.", COMMANDS.map(|c| c.0).join(", "))))?;
    let s = about.trim();
    let path = |s: &str| s.starts_with('/') && one_word(s, "._-/") && !s.split('/').any(|p| p == "..");
    let out = match c.2 {
        About::Fixed(_) if !s.is_empty() => return Err(bad(format!("\"{}\" takes nothing behind it here.", c.0))),
        About::Fixed(f) => f.to_string(),
        About::Address(f) if one_word(s, ".-:_") => format!("{f}{s}"),
        About::Address(_) => return Err(bad("Give an address or a name, like 192.168.1.1 or example.com.")),
        About::Path(f) if path(s) => format!("{f}{s}"),
        About::Path(_) => return Err(bad("Give a folder of the controller, beginning with /. Letters, digits, dots, dashes and lines only.")),
        About::Log(f) if path(s) && s.starts_with("/var/log/") && s.len() > 9 => format!("{f}{s}"),
        About::Log(_) => return Err(bad("Give a file under /var/log/. Other files can hold passwords, so the program does not open them.")),
        About::Word if one_word(s, "._-") => s.to_string(),
        About::Word => return Err(bad("Give the name of a program: letters, digits, dots, dashes and lines only.")),
    };
    Ok((c.0, out))
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let id = |k: &str| Id::new(a.str(k)?);
    let routine = || Ext::new(&a.get("routine").and_then(plain).unwrap_or_default()).map_err(|_| bad("This is not the number of a routine."));
    let program = || label(a.str("program")?, 80);
    let room = || a.get("room").and_then(plain).ok_or_else(|| bad("Give the room by its number in OvrC."));
    Ok(Some(match op {
        "routine_add" => Todo::RoutineAdd { device: id("device")?, file: label(a.str("file")?, 200)? },
        "routine_change" => {
            let t = Todo::Routine { device: id("device")?, routine: routine()?, name: a.opt_str("name")?.map(|n| label(n, 100)).transpose()?, on: flag(a, "on")? };
            if matches!(t, Todo::Routine { name: None, on: None, .. }) {
                return Err(bad("Give a name, or on."));
            }
            t
        }
        "routine_set" => Todo::RoutineSet { device: id("device")?, routine: routine()?, object: a.get("object").and_then(plain).ok_or_else(|| bad("Say which setting (object)."))?, value: a.get("value").filter(|v| !v.is_null()).cloned() },
        "routine_delete" => Todo::RoutineGone { device: id("device")?, routine: routine()? },
        "cec_set" => Todo::Cec { device: id("device")?, on: a.bool("on")? },
        "program_set" => Todo::Program { device: id("device")?, program: program()?, on: a.bool("on")?, person: false },
        "director_stop" => Todo::Program { device: id("device")?, program: program()?, on: false, person: true },
        "program_log_level" => {
            let (p, w) = (program()?, a.str("level")?.trim());
            let level = LEVELS.into_iter().find(|l| *l == w).or((w == "alert" && p == "alerts").then_some("alert")).ok_or_else(|| bad(format!("How much it writes down is one of: {}.", LEVELS.join(", "))))?;
            Todo::LogLevel { device: id("device")?, program: p, level }
        }
        "controller_check_in" => Todo::CheckIn(id("device")?),
        "controller_sync" => Todo::Sync(id("device")?),
        "controller_logs" => Todo::Logs(id("device")?),
        "controller_command" => {
            let (command, about) = command_of(a.str("command")?, a.str_or("about", "")?)?;
            Todo::Command { device: id("device")?, command, about }
        }
        "cloud_backup_now" => Todo::BackupNow { location: id("location")?, with: with_of(a)?.unwrap_or_default() },
        "cloud_backup_clock" => {
            let days = match a.get("days").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => {
                    let l: Option<Vec<usize>> = v.as_array().and_then(|l| l.iter().map(|d| d.as_str().and_then(|d| DAYS.iter().position(|x| *x == d))).collect());
                    let mut l = l.ok_or_else(|| bad(format!("The days are out of: {}.", DAYS.join(", "))))?;
                    l.sort_unstable();
                    l.dedup();
                    Some(l)
                }
            };
            let hour = a.opt_i64("hour")?;
            if hour.is_some_and(|h| !(0..24).contains(&h)) {
                return Err(bad("The hour is 0 to 23."));
            }
            let t = Todo::BackupClock { location: id("location")?, on: flag(a, "on")?, days, hour, with: with_of(a)? };
            if matches!(t, Todo::BackupClock { on: None, days: None, hour: None, with: None, .. }) {
                return Err(bad("Give what changes: on, days, hour or with."));
            }
            t
        }
        "cloud_backup_restore" => Todo::BackupBack { location: id("location")?, backup: label(a.str("backup")?, 200)? },
        "room_add" => Todo::RoomNew { location: id("location")?, name: label(a.str("name")?, ROOM)? },
        "room_rename" => Todo::RoomName { location: id("location")?, room: room()?, name: label(a.str("name")?, ROOM)? },
        "room_delete" => Todo::RoomGone { location: id("location")?, room: room()? },
        "rooms_take" => Todo::RoomsTake { location: id("location")?, rooms: texts(a, "rooms")? },
        _ => return Ok(None),
    }))
}

// ------------------------------------------------------------------- what OvrC shows

/// `true` from version 4 on: the backups belong to the house then, and OvrC's page has more on them.
fn from_four(v: &Value) -> Option<bool> {
    text(v, "firmware")?.split('.').next()?.trim().parse::<u32>().ok().map(|n| n >= 4)
}
fn is_secret(o: &Value) -> bool {
    text(o, "mode").as_deref() == Some("password")
}
/// Every setting of a routine, in the order of its sections.
fn objects(r: &Value) -> Vec<(Option<String>, &Value)> {
    let all = r["configuration"]["sections"].as_array().into_iter().flatten();
    all.filter(|s| is(s, "hidden") != Some(true)).flat_map(|s| { let l = text(s, "label"); s["objects"].as_array().into_iter().flatten().map(move |o| (l.clone(), o)) }).collect()
}
fn choices(o: &Value) -> Vec<(String, String)> {
    o["list"]["items"].as_array().into_iter().flatten().filter_map(|i| { let v = plain(i.get("value")?)?; Some((v.clone(), text(i, "text").unwrap_or(v))) }).collect()
}
const KINDS: [&str; 13] = ["button", "checkbox", "switch", "date", "datetime", "time", "list", "number", "slider", "text", "textfield", "url", "icon"];
/// One setting for the screen. What is secret in it stays out.
fn object_told((section, o): &(Option<String>, &Value)) -> Option<Value> {
    if is(o, "hidden") == Some(true) {
        return None;
    }
    let kind = text(o, "type").unwrap_or_default();
    let fixed = is(o, "readonly") == Some(true) || matches!(kind.as_str(), "text" | "url" | "icon") || !KINDS.contains(&kind.as_str());
    Some(json!({
        "section": section, "object": o.get("id").and_then(plain), "kind": kind, "label": text(o, "label"), "value": if is_secret(o) { Value::Null } else { o["value"].clone() }, "secret": is_secret(o),
        "missing": is(o, "incomplete") == Some(true), "from": number(o, "min"), "to": number(o, "max"), "step": o.get("resolution").and_then(Value::as_f64),
        "choices": choices(o).into_iter().map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>(), "least": number(&o["list"], "minSelections"), "most": number(&o["list"], "maxSelections"), "can_change": !fixed && o.get("id").and_then(plain).is_some(),
    }))
}
/// The new value in the shape the old one has, or what is wrong with it.
fn fits(o: &Value, v: &Value) -> AreaResult<Value> {
    let kind = text(o, "type").unwrap_or_default();
    let old = &o["value"];
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let s = match v {
        Value::Array(l) => l.iter().map(plain).collect::<Option<Vec<_>>>().ok_or_else(|| bad("These are not choices."))?.join(","),
        Value::Bool(b) => b.to_string(),
        v => plain(v).unwrap_or_default(),
    };
    match kind.as_str() {
        "checkbox" | "switch" => {
            let on = match s.as_str() { "true" | "1" => true, "false" | "0" => false, _ => return Err(bad("This one is on or off: true or false.")) };
            return Ok(match old { Value::String(o) if ["0", "1"].contains(&o.trim()) => json!(if on { "1" } else { "0" }), Value::String(_) => json!(on.to_string()), Value::Number(_) => json!(i32::from(on)), _ => json!(on) });
        }
        "number" | "slider" => {
            let n: f64 = s.parse().map_err(|_| bad("This one is a number."))?;
            if number(o, "min").is_some_and(|m| n < m as f64) || number(o, "max").is_some_and(|m| n > m as f64) {
                return Err(bad(format!("This number is {} to {}.", number(o, "min").unwrap_or(0), number(o, "max").unwrap_or(0))));
            }
            return Ok(if old.is_string() { json!(s) } else if n.fract() == 0.0 { json!(n as i64) } else { json!(n) });
        }
        "list" => {
            let all = choices(o);
            let picked: Vec<&str> = s.split(',').filter(|x| !x.is_empty()).collect();
            if let Some(no) = picked.iter().find(|p| !all.iter().any(|c| c.0 == **p)) {
                return Err(bad(format!("\"{no}\" is not one of the choices of this setting.")));
            }
            let (least, most) = (number(&o["list"], "minSelections").unwrap_or(1), number(&o["list"], "maxSelections").unwrap_or(1).max(1));
            if (picked.len() as i64) < least || picked.len() as i64 > most {
                return Err(bad(if least == most { format!("Choose {least} here.") } else { format!("Choose {least} to {most} here.") }));
            }
        }
        "date" if !digits(&s, 8) => return Err(bad("A date is written like 20261224.")),
        "datetime" if !digits(&s, 12) => return Err(bad("A date with a time is written like 202612241830.")),
        "time" if !(digits(&s, 4) && s[..2].parse::<u32>().is_ok_and(|h| h < 24) && s[2..].parse::<u32>().is_ok_and(|m| m < 60)) => return Err(bad("A time is written like 1830.")),
        "textfield" if text(o, "mode").as_deref() == Some("numeric") && !s.bytes().all(|b| b.is_ascii_digit()) => return Err(bad("Only digits go here.")),
        "date" | "datetime" | "time" | "textfield" => {}
        _ => return Err(AreaError::unsupported("The program cannot change this kind of setting. Change it on OvrC's own page.")),
    }
    Ok(match old { Value::Number(_) if s.parse::<i64>().is_ok() && !s.starts_with('0') => json!(s.parse::<i64>().unwrap_or_default()), _ => json!(s) })
}
/// The value for the question.
fn in_words(o: &Value, v: &Value) -> String {
    if is_secret(o) {
        return "another password".into();
    }
    let s = match v { Value::Bool(b) => b.to_string(), v => plain(v).unwrap_or_default() };
    if matches!(text(o, "type").as_deref(), Some("checkbox" | "switch")) {
        return if ["true", "1"].contains(&s.as_str()) { "on" } else { "off" }.into();
    }
    let all = choices(o);
    let names: Vec<&str> = s.split(',').filter_map(|x| all.iter().find(|c| c.0 == x).map(|c| c.1.as_str())).collect();
    if names.is_empty() { if s.is_empty() { "nothing".into() } else { format!("\"{s}\"") } } else { format!("\"{}\"", names.join(", ")) }
}
fn runs_words(p: &Value) -> Option<bool> {
    match text(p, "status").as_deref() { Some("enabled") => Some(true), Some("disabled") => Some(false), _ => None }
}
/// Without this one the house stands still.
fn is_director(program: &str) -> bool {
    program.to_ascii_lowercase().contains("director")
}
/// The clock of the backups, from the house's way or from the older one.
struct Clock {
    on: bool,
    days: Vec<usize>,
    hour: i64,
    with: Vec<&'static str>,
}
impl Clock {
    fn house(v: &Value) -> Option<Clock> {
        let s = v.get("backupSettings").filter(|s| s.is_object())?;
        let d = s.get("backupDays")?;
        Some(Clock { on: is(s, "backupEnabled")?, days: (0..7).filter(|i| is(d, DAYS[*i]) == Some(true)).collect(), hour: text(s, "backupTime")?.split(':').next()?.trim().parse().ok()?, with: WITH.iter().filter(|w| is(&s["backupOptions"], w.1) == Some(true)).map(|w| w.0).collect() })
    }
    fn old(v: &Value) -> Option<Clock> {
        let days = text(&v["schedule"], "days").unwrap_or_default().to_lowercase();
        Some(Clock { on: is(v, "enabled")?, days: (0..7).filter(|i| days.split(',').any(|d| d.trim() == &DAYS[*i][..3])).collect(), hour: number(&v["schedule"], "hour")?, with: WITH.iter().filter(|w| !w.2.is_empty() && is(&v["includeOptions"], w.2) == Some(true)).map(|w| w.0).collect() })
    }
    fn body(&self, old: bool) -> Value {
        let has = |w: &str| self.with.contains(&w);
        if old {
            let mut o = json!({});
            WITH.iter().filter(|w| !w.2.is_empty()).for_each(|w| o[w.2] = json!(has(w.0)));
            return json!({ "enabled": self.on, "schedule": { "days": self.days.iter().map(|d| &DAYS[*d][..3]).collect::<Vec<_>>().join(","), "hour": self.hour, "minute": 0, "second": 0 }, "includeOptions": o });
        }
        let mut days = json!({});
        (0..7).for_each(|i| days[DAYS[i]] = json!(self.days.contains(&i)));
        json!({ "backupSettings": { "backupOptions": options(&self.with), "backupDays": days, "backupTime": format!("{}:00:00", self.hour), "backupEnabled": self.on } })
    }
    fn words(&self) -> String {
        if !self.on {
            return "off".into();
        }
        let days = if self.days.len() == 7 { "every day".into() } else { self.days.iter().map(|d| { let d = DAYS[*d]; d[..1].to_uppercase() + &d[1..] }).collect::<Vec<_>>().join(", ") };
        let (h, half) = (if self.hour % 12 == 0 { 12 } else { self.hour % 12 }, if self.hour < 12 { "AM" } else { "PM" });
        format!("{days} at {h}:00 {half}{}", and_with(&self.with))
    }
    fn told(&self) -> Value {
        json!({ "on": self.on, "days": self.days.iter().map(|d| DAYS[*d]).collect::<Vec<_>>(), "hour": self.hour, "with": self.with, "says": self.words() })
    }
}
/// The page always takes the drivers along.
fn options(with: &[&str]) -> Value {
    let mut o = json!({ "hasDrivers": true });
    WITH.iter().for_each(|w| o[w.1] = json!(with.contains(&w.0)));
    o
}
fn and_with(with: &[&str]) -> String {
    let l: Vec<&str> = WITH.iter().filter(|w| with.contains(&w.0)).map(|w| w.3).collect();
    if l.is_empty() { String::new() } else { format!(", with {}", l.join(", ")) }
}
/// What a command said: lines, or lists of lines written as JSON.
fn lines(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Array(l) => l.iter().for_each(|x| lines(x, out)),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(x @ (Value::Array(_) | Value::Object(_))) => lines(&x, out),
            _ => out.push(s.trim_end().to_string()),
        },
        Value::Object(m) => match ["result", "output", "data", "line", "text"].iter().find_map(|k| m.get(*k)) {
            Some(x) => lines(x, out),
            None => out.push(v.to_string()),
        },
        Value::Null => {}
        v => out.push(v.to_string()),
    }
}

impl Desk {
    pub(super) async fn control_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        match t {
            Todo::RoutineAdd { device, file } => self.routine_add(t, device, file, said).await,
            Todo::Routine { device, routine, name, on } => self.routine_change(t, device, routine, name.as_ref(), *on, said).await,
            Todo::RoutineSet { device, routine, object, value } => self.routine_set(t, device, routine, object, value.as_ref(), said).await,
            Todo::RoutineGone { device, routine } => self.routine_gone(t, device, routine, said).await,
            Todo::Cec { device, on } => self.cec(t, device, *on, said).await,
            Todo::Program { device, program, on, person } => self.program_set(t, device, program, *on, *person, said).await,
            Todo::LogLevel { device, program, level } => self.log_level(t, device, program, level, said).await,
            Todo::CheckIn(d) | Todo::Sync(d) | Todo::Logs(d) => self.nudge(t, d, said).await,
            Todo::Command { device, command, about } => self.command(t, device, command, about, said).await,
            Todo::BackupNow { location, with } => self.backup_now(t, location, with, said).await,
            Todo::BackupClock { .. } => self.backup_clock(t, said).await,
            Todo::BackupBack { location, backup } => self.backup_back(t, location, backup, said).await,
            Todo::RoomNew { location, name } => self.rooms_new(t, location, vec![name.clone()], said).await,
            Todo::RoomName { location, room, name } => self.room_name(t, location, room, name, said).await,
            Todo::RoomGone { location, room } => self.room_gone(t, location, room, said).await,
            Todo::RoomsTake { location, rooms } => self.rooms_take(t, location, rooms.as_deref(), said).await,
        }
    }
    fn ask_control(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        self.asked(&Any::Control(Box::new(t.clone())), said, name, says, warnings, typed)
    }
    /// A Control4 controller in a house that is his.
    async fn his_controller(&self, id: &Id, fresh: bool) -> AreaResult<(Value, Place)> {
        let (v, place) = self.his_device(id, fresh).await?;
        if !is_controller(&v) {
            return Err(bad("This is not a Control4 controller."));
        }
        Ok((v, place))
    }
    /// The same, and it answers.
    async fn controller_to_change(&self, id: &Id, said: bool) -> AreaResult<(String, Value, Place)> {
        let (v, place) = self.his_controller(id, said).await?;
        self.it_answers(&v)?;
        Ok((name(&v), v, place))
    }
    /// The main controller of a house: the backups and the rooms of the project are its.
    async fn main_controller(&self, l: &Id, fresh: bool) -> AreaResult<Option<(Id, Value)>> {
        let g = self.device_rows(l, fresh).await?;
        let all: Vec<&Value> = rows(&g.v, &["items"])?.iter().filter(|d| is_controller(d)).collect();
        let main = |d: &&&Value| text(d, "c4ControllerRole").is_some_and(|r| r.eq_ignore_ascii_case("PRIMARY"));
        let d = match all.iter().find(main) { Some(d) => Some(*d), None if all.len() == 1 => all.first().copied(), None => None };
        d.map(|d| Ok((Id::new(&text(d, "deviceId").unwrap_or_default())?, d.clone()))).transpose()
    }

    // --------------------------------------------------------------- the controller itself

    pub(super) async fn control(&self, a: &Args) -> AreaResult {
        let (id, again) = (Id::new(a.str("device")?)?, a.bool_or("again", false)?);
        let (v, place) = self.his_controller(&id, false).await?;
        let status = soft(self.got(&format!("director:{id}"), 30, again, Call::Director(id.clone()), Tries::Once).await)?;
        let s = status.as_ref().map(|g| g.v["statusInfo"].clone()).unwrap_or_default();
        let info = soft(self.got(&format!("control-info:{id}"), 60, again, Call::ControlInfo(id.clone()), Tries::Once).await)?.map(|g| g.v.clone()).unwrap_or_default();
        let info = layer(&info);
        let director = soft(self.got(&format!("director-info:{id}"), 60, again, Call::DirectorInfo(id.clone()), Tries::Once).await)?;
        let count = |k: &str| info.get(k).and_then(Value::as_array).map(Vec::len);
        let cec = &s["cecDriverState"];
        let answers = self.it_answers(&v).err().map(|e| e.message);
        let here = self.look_at(&Id::new(&place.id)?, &id, false).await?.this_one;
        let says = match (&answers, info["general"].is_object() || director.is_some()) {
            (Some(why), _) => why.clone(),
            (None, true) => "This is what OvrC knows about the controller.".to_string(),
            (None, false) => "OvrC gets nothing out of this controller. That is so while it is not registered, or while its Director is off.".into(),
        };
        Ok(json!({
            "at": now(), "device": id.as_str(), "name": name(&v), "location": { "id": place.id, "name": place.name }, "version": text(&v, "firmware"), "connected": here, "says": says, "why_not": answers,
            "director": { "state": text(&info["general"], "directorState").or_else(|| text(&s, "director")), "role": text(&info["general"], "role").or_else(|| text(&s, "role")), "version": director.as_ref().and_then(|g| text(&g.v["directorInfo"], "osVersion")) },
            "zigbee": count("zigbeeDevices"), "zwave": count("zWaveDevices"), "cec": { "supported": is(cec, "supported"), "on": is(cec, "enabled") },
            "waits_for_sync": number(&s, "automationChangeCounter").map(|n| n > 0),
            "commands": COMMANDS.map(|c| json!({ "command": c.0, "says": c.1, "needs": match c.2 { About::Fixed(_) => Value::Null, About::Address(_) => json!("address"), About::Path(_) => json!("folder"), About::Log(_) => json!("log"), About::Word => json!("program") } })),
        }))
    }
    async fn cec(&self, t: &Todo, id: &Id, on: bool, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let state = |v: &Value| (is(&v["statusInfo"]["cecDriverState"], "supported"), is(&v["statusInfo"]["cecDriverState"], "enabled"));
        let s = state(&self.got(&format!("director:{id}"), 30, true, Call::Director(id.clone()), Tries::Once).await?.v);
        match s {
            (Some(true), Some(now)) if now == on => return already("It is like this already."),
            (Some(true), _) => {}
            _ => return Err(AreaError::unsupported("OvrC does not say that this controller can do HDMI control (CEC).")),
        }
        let says = if on { format!("Switch HDMI control (CEC) on, on \"{n}\" at {place}? A television and the controller can then switch each other over the HDMI cable.") } else { format!("Switch HDMI control (CEC) off, on \"{n}\" at {place}? A television that is switched over the HDMI cable then does not answer any more.") };
        self.ask_control(t, &said, &n, &says, Vec::new(), None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Cec { device: id.clone(), on })?).await?;
        let after = self.got(&format!("director:{id}"), 30, true, Call::Director(id.clone()), Tries::Once).await.ok().and_then(|g| state(&g.v).1).map(|x| x == on);
        Ok(told(&went, after, match after { Some(true) if on => "HDMI control is on.", Some(true) => "HDMI control is off.", _ => "It was sent, and OvrC does not show it like this yet. Look again in a minute." }, json!({ "device": id.as_str() })))
    }
    /// Three calls that make the controller work and change no setting.
    async fn nudge(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let (what, says, warnings, typed, after) = match t {
            Todo::CheckIn(_) => (What::CheckIn(id.clone()), format!("Let \"{n}\" at {place} report to OvrC now? Nothing in the house changes."), Vec::new(), None, "It was asked to report. Press Refresh in a minute."),
            Todo::Sync(_) => (What::Sync(id.clone()), format!("Let OvrC read the project of \"{n}\" at {place} again? OvrC's rooms and names then follow the project."), vec!["Rooms that are tied to the project can get other names in OvrC.".into()], None, "OvrC reads it now. Press Refresh in a minute."),
            _ => (What::Logs(id.clone()), format!("Collect the logs of \"{n}\" at {place}? OvrC packs them and mails a link to them."), vec!["The mail goes to the address of your OvrC sign-in, as OvrC's page says it. It takes some minutes.".into(), "In these logs stand names of people and rooms, and what was switched when. Do not hand the link on.".into(), super::first_time("take single logs under Programs.")], Some(n.clone()), "Asked for. Look into your mail for the link."),
        };
        self.ask_control(t, &said, &n, &says, warnings, typed)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(what)?).await?;
        self.stale(&[&format!("detail:{id}"), &format!("director:{id}"), &format!("rooms:{}", place.id)]);
        Ok(told(&went, None, after, json!({ "device": id.as_str() })))
    }

    // --------------------------------------------------------------- routines

    pub(super) async fn routines(&self, a: &Args) -> AreaResult {
        let (id, again) = (Id::new(a.str("device")?)?, a.bool_or("again", false)?);
        let (v, _) = self.his_controller(&id, false).await?;
        let none = |says: &str| Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "known": false, "routines": [], "gallery": [], "history": [], "says": says }));
        let g = match self.got(&format!("routines:{id}"), 60, again, Call::Routines(id.clone()), Tries::Once).await {
            Ok(g) => g,
            Err(e) if matches!(e.code.as_str(), "not_signed_in" | "no_answer") => return Err(e),
            Err(e) => {
                // The two answers OvrC's page has a sentence for.
                return match e.detail.as_ref().and_then(|d| d["http"].as_i64()) {
                    Some(405) => none("The Control4 OS of this controller is too old for routines. Update it first."),
                    Some(404) => none("There is no Routines agent in the project. Add it in Agents, then press Refresh."),
                    _ => none("OvrC gets no routines out of this controller. That is so while it is not registered, or while its Director is off."),
                };
            }
        };
        let list = |v: &Value| v.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        let gallery = soft(self.got(&format!("routine-gallery:{id}"), 600, again, Call::RoutineGallery(id.clone()), Tries::Once).await)?;
        let history = soft(self.got(&format!("routine-history:{id}"), 60, again, Call::RoutineHistory(id.clone()), Tries::Once).await)?;
        let all: Vec<Value> = list(&g.v).iter().filter_map(|r| Some(json!({ "routine": r.get("id").and_then(plain)?, "name": text(r, "name").or_else(|| text(r, "routineName")), "of": text(r, "routineName"), "on": is(r, "enabled"), "category": text(r, "category"), "starts": text(r, "eventTrigger"), "devices": text(r, "devices"), "complete": is(r, "configComplete") }))).collect();
        let ready: Vec<Value> = gallery.iter().flat_map(|g| list(&g.v)).filter_map(|r| Some(json!({ "file": text(&r, "fileName")?, "name": text(&r, "displayName"), "says": text(&r, "description"), "category": text(&r, "category") }))).collect();
        let past: Vec<Value> = history.iter().flat_map(|g| g.v["items"].as_array().cloned().unwrap_or_default()).map(|r| json!({ "at": crate::house::time(r.get("eventTime")), "what": text(&r, "subcategory"), "says": text(&r, "description") })).collect();
        let says = match all.len() { 0 => "There is no routine yet. Take one out of the gallery.".to_string(), 1 => "1 routine.".into(), n => format!("{n} routines.") };
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "known": true, "routines": all, "gallery": ready, "history": past, "says": says }))
    }
    async fn routine_now(&self, id: &Id, r: &Ext) -> AreaResult<Value> {
        let v = self.ask(Call::Routine { device: id.clone(), routine: r.clone() }, Tries::Patient).await.map_err(AreaError::from)?;
        let v = layer(&v).clone();
        if v["configuration"]["sections"].is_array() { Ok(v) } else { Err(new()) }
    }
    pub(super) async fn routine(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let r = Ext::new(&a.get("routine").and_then(plain).unwrap_or_default()).map_err(|_| bad("This is not the number of a routine."))?;
        self.his_controller(&id, false).await?;
        let v = self.routine_now(&id, &r).await?;
        let all: Vec<Value> = objects(&v).iter().filter_map(object_told).collect();
        let missing = all.iter().filter(|o| o["missing"] == true).count();
        let says = if missing > 0 { "Something is still missing in it, so it does not run yet." } else { "It has all it needs." };
        Ok(json!({ "at": now(), "device": id.as_str(), "routine": r.to_string(), "name": text(&v, "name"), "of": text(&v, "routineName"), "about": text(&v, "description"), "on": is(&v, "enabled"), "settings": all, "says": says }))
    }
    fn routine_changed(&self, id: &Id) {
        self.stale(&[&format!("routines:{id}"), &format!("routine-history:{id}")]);
    }
    async fn routine_add(&self, t: &Todo, id: &Id, file: &str, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let g = self.got(&format!("routine-gallery:{id}"), 600, true, Call::RoutineGallery(id.clone()), Tries::Once).await?;
        let ready = rows(&g.v, &["data"])?.iter().find(|r| text(r, "fileName").as_deref() == Some(file)).cloned().ok_or_else(|| AreaError::not_found("OvrC's gallery does not have this routine any more. Press Refresh."))?;
        let title = text(&ready, "displayName").unwrap_or_else(|| file.into());
        let says = format!("Put the routine \"{title}\" out of OvrC's gallery on \"{n}\" at {place}? It does nothing until its settings are filled in and it is on.");
        self.ask_control(t, &said, &title, &says, vec![super::first_time("add it on OvrC's own page.")], None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::RoutineAdd { device: id.clone(), file: file.into() })?).await?;
        self.routine_changed(id);
        let made = went.answer()["installed"].get(0).and_then(|i| i.get("routineId")).and_then(plain);
        let there = self.ask(Call::Routines(id.clone()), Tries::Patient).await.ok().and_then(|v| v["data"].as_array().map(|l| made.is_some() && l.iter().any(|r| r.get("id").and_then(plain) == made)));
        Ok(told(&went, there.filter(|t| *t), if there == Some(true) { "It is there. Open it and fill in its settings." } else { "It was sent. Press Refresh to see it." }, json!({ "device": id.as_str(), "routine": made })))
    }
    async fn routine_change(&self, t: &Todo, id: &Id, r: &Ext, name: Option<&String>, on: Option<bool>, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let old = self.routine_now(id, r).await?;
        let title = text(&old, "name").or_else(|| text(&old, "routineName")).unwrap_or_else(|| format!("Routine {r}"));
        let (name, on) = (name.filter(|x| **x != title), on.filter(|x| is(&old, "enabled") != Some(*x)));
        let mut words = Vec::new();
        if let Some(x) = name {
            words.push(format!("call it \"{x}\""));
        }
        if let Some(x) = on {
            words.push(format!("switch it {}", if x { "on" } else { "off" }));
        }
        if words.is_empty() {
            return already("It is like this already.");
        }
        let missing = objects(&old).iter().filter(|o| is(o.1, "incomplete") == Some(true)).count();
        if on == Some(true) && missing > 0 {
            return Err(AreaError::conflict("Something is still missing in this routine. Fill in its settings first."));
        }
        let says = format!("The routine \"{title}\" of \"{n}\" at {place}: {}?", words.join(" and "));
        let warnings = if on == Some(true) { vec!["From then on it switches things in the house by itself.".into()] } else { Vec::new() };
        self.ask_control(t, &said, &title, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::RoutineChange { device: id.clone(), routine: r.clone(), name: name.cloned(), on })?).await?;
        self.routine_changed(id);
        let after = self.routine_now(id, r).await.ok().map(|v| name.is_none_or(|x| text(&v, "name").as_deref() == Some(x)) && on.is_none_or(|x| is(&v, "enabled") == Some(x)));
        Ok(told(&went, after, if after == Some(true) { "It is so now." } else { "It was sent, and OvrC does not show it like this yet. Look again in a moment." }, json!({ "device": id.as_str(), "routine": r.to_string() })))
    }
    async fn routine_set(&self, t: &Todo, id: &Id, r: &Ext, object: &str, value: Option<&Value>, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let old = self.routine_now(id, r).await?;
        let title = text(&old, "name").or_else(|| text(&old, "routineName")).unwrap_or_else(|| format!("Routine {r}"));
        let all = objects(&old);
        let find = |k: &str| all.iter().find(|o| o.1.get("id").and_then(plain).as_deref() == Some(k)).map(|o| o.1);
        let o = find(object).filter(|o| is(o, "hidden") != Some(true)).ok_or_else(|| AreaError::not_found("This routine has no such setting any more. Press Refresh."))?;
        if is(o, "readonly") == Some(true) {
            return Err(AreaError::conflict("This one is only shown. It cannot be changed."));
        }
        let what = text(o, "label").unwrap_or_else(|| "this setting".into());
        let press = text(o, "type").as_deref() == Some("button");
        let new = match value {
            None if press => o["value"].clone(),
            None => return Err(bad("Give the new value.")),
            Some(_) if press => return Err(bad("This is a button. It takes no value.")),
            Some(v) => fits(o, v)?,
        };
        if !press && !is_secret(o) && new == o["value"] {
            return already("It is like this already.");
        }
        let says = if press { format!("Press \"{what}\" of the routine \"{title}\" on \"{n}\" at {place}? It does at once what the routine is set to do.") } else { format!("In the routine \"{title}\" of \"{n}\" at {place}: set \"{what}\" to {} instead of {}?", in_words(o, &new), if is_secret(o) { "the old one".into() } else { in_words(o, &o["value"]) }) };
        let warnings = if !press && is(&old, "enabled") == Some(true) { vec!["The routine is on: it goes by the new setting at once.".into()] } else { Vec::new() };
        self.ask_control(t, &said, &title, &says, warnings, None)?;
        // What the setting names beside itself, with the value the other setting has now.
        let extra: Vec<Value> = o["extraParameters"].as_array().into_iter().flatten().map(|p| json!({ "name": p["name"], "value": p.get("objectLinkId").and_then(plain).and_then(|k| find(&k)).map(|x| x["value"].clone()) })).collect();
        let body = json!({ "id": o["id"], "command": o["command"], "value": new, "extraParameters": extra });
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::RoutineSet { device: id.clone(), routine: r.clone(), body })?).await?;
        self.routine_changed(id);
        let after = if press || is_secret(o) { None } else { self.routine_now(id, r).await.ok().map(|v| objects(&v).iter().any(|x| x.1.get("id").and_then(plain).as_deref() == Some(object) && x.1["value"] == new)) };
        let says = match (after, press) { (Some(true), _) => "It is set.", (_, true) => "It was pressed. Whether the house did it, the house shows.", _ => "It was sent, and OvrC does not show it. Look again in a moment." };
        Ok(told(&went, after, says, json!({ "device": id.as_str(), "routine": r.to_string() })))
    }
    async fn routine_gone(&self, t: &Todo, id: &Id, r: &Ext, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let mut old = self.routine_now(id, r).await?;
        let title = text(&old, "name").or_else(|| text(&old, "routineName")).unwrap_or_else(|| format!("Routine {r}"));
        let says = format!("Delete the routine \"{title}\" from \"{n}\" at {place}? Its settings go with it.");
        self.ask_control(t, &said, &title, &says, vec!["A new one can be taken out of the gallery, but its settings have to be filled in again. The program keeps a copy of them on this computer, to read them off.".into()], Some(title.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let ready = self.prepared(What::RoutineGone { device: id.clone(), routine: r.clone() })?;
        for s in old["configuration"]["sections"].as_array_mut().into_iter().flatten() {
            s["objects"].as_array_mut().into_iter().flatten().filter(|o| is_secret(o)).for_each(|o| o["value"] = Value::Null);
        }
        self.keep_record("routine", id, old)?;
        let went = self.send(ready).await?;
        self.routine_changed(id);
        let gone = self.ask(Call::Routines(id.clone()), Tries::Patient).await.ok().and_then(|v| Some(!v["data"].as_array()?.iter().any(|x| x.get("id").and_then(plain) == Some(r.to_string()))));
        Ok(told(&went, gone, if gone == Some(true) { "It is gone." } else { "It was sent, and OvrC still shows it. Look again in a moment." }, json!({ "device": id.as_str() })))
    }

    // --------------------------------------------------------------- the programs of the controller

    async fn programs_now(&self, id: &Id, again: bool) -> AreaResult<Vec<Value>> {
        let g = self.got(&format!("programs:{id}"), 30, again, Call::Programs(id.clone()), Tries::Once).await?;
        // OvrC lists the number of the device among them.
        Ok(rows(&g.v, &["services"])?.iter().filter(|p| text(p, "name").is_some_and(|n| n != "deviceId")).cloned().collect())
    }
    pub(super) async fn programs(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, _) = self.his_controller(&id, false).await?;
        let Some(all) = soft(self.programs_now(&id, a.bool_or("again", false)?).await)? else {
            return Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "known": false, "programs": [], "levels": LEVELS, "says": "OvrC gets no programs out of this controller. That is so while it is not registered." }));
        };
        let all: Vec<Value> = all.iter().map(|p| {
            let n = text(p, "name").unwrap_or_default();
            json!({ "program": n, "on": runs_words(p), "level": text(&p["logger"], "level"), "has_log": text(&p["logger"], "destination").is_some(), "director": is_director(&n) })
        }).collect();
        let off = all.iter().filter(|p| p["on"] == false).count();
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "known": true, "programs": all, "levels": LEVELS, "says": if off == 0 { format!("{} programs.", all.len()) } else { format!("{} programs, {off} of them off.", all.len()) } }))
    }
    async fn one_program(&self, id: &Id, program: &str) -> AreaResult<Value> {
        self.programs_now(id, true).await?.into_iter().find(|p| text(p, "name").as_deref() == Some(program)).ok_or_else(|| AreaError::not_found("This controller has no such program. Press Refresh."))
    }
    pub(super) async fn program_log(&self, a: &Args) -> AreaResult {
        let (id, program) = (Id::new(a.str("device")?)?, label(a.str("program")?, 80)?);
        self.his_controller(&id, false).await?;
        let p = self.one_program(&id, &program).await?;
        if text(&p["logger"], "destination").is_none() {
            return Err(AreaError::conflict("This program writes no log that OvrC can show."));
        }
        let v = self.ask(Call::ProgramLog { device: id.clone(), program: program.clone() }, Tries::Once).await.map_err(AreaError::from)?;
        let mut out = Vec::new();
        lines(&v["log"], &mut out);
        Ok(json!({ "at": now(), "device": id.as_str(), "program": program, "level": text(&p["logger"], "level"), "log": out.join("\n") }))
    }
    async fn program_set(&self, t: &Todo, id: &Id, program: &str, on: bool, person: bool, said: Option<String>) -> AreaResult {
        if !on && !person && is_director(program) {
            return Err(for_a_person("Without Director the whole house stands still.".into()));
        }
        if person && !is_director(program) {
            return Err(bad("This is not the Director. Take program_set for it."));
        }
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let p = self.one_program(id, program).await?;
        match runs_words(&p) {
            None => return Err(AreaError::conflict("OvrC does not say whether this program is on, so it is not switched.")),
            Some(x) if x == on => return already("It is like this already."),
            _ => {}
        }
        let director = is_director(program);
        let says = format!("{} the program \"{program}\" on \"{n}\" at {place}?", if on { "Start" } else { "Stop" });
        let mut warnings = Vec::new();
        if director && !on {
            warnings.push("Without Director the whole house stands still: no keypad, no touch screen, no app and no schedule works, until it is started again.".into());
        } else if !on {
            warnings.push("What this program does in the house stops until it is started again.".into());
        }
        warnings.push(super::first_time("use Tools > System Manager on the house's own network."));
        self.ask_control(t, &said, program, &says, warnings, (director && !on).then(|| program.to_string()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Program { device: id.clone(), program: program.into(), on })?).await?;
        self.stale(&[&format!("director:{id}")]);
        let after = self.one_program(id, program).await.ok().and_then(|p| runs_words(&p)).map(|x| x == on);
        Ok(told(&went, after, match after { Some(true) if on => "It runs.", Some(true) => "It is stopped.", _ => "It was sent, and OvrC does not show it like this yet. Look again in a minute." }, json!({ "device": id.as_str(), "program": program })))
    }
    async fn log_level(&self, t: &Todo, id: &Id, program: &str, level: &str, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let p = self.one_program(id, program).await?;
        let old = text(&p["logger"], "level").ok_or_else(|| AreaError::conflict("OvrC does not say how much this program writes down, so it is not changed."))?;
        if old == level {
            return already("It is like this already.");
        }
        let says = format!("Let \"{program}\" on \"{n}\" at {place} write down \"{level}\" and more serious, instead of \"{old}\"?");
        let warnings = if ["trace", "debug"].contains(&level) { vec!["This writes very much and makes the controller slower. Put it back when you are done.".into()] } else { Vec::new() };
        self.ask_control(t, &said, program, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::LogLevel { device: id.clone(), program: program.into(), level: level.into() })?).await?;
        let after = self.one_program(id, program).await.ok().and_then(|p| text(&p["logger"], "level")).map(|x| x == level);
        Ok(told(&went, after, if after == Some(true) { "It is set." } else { "It was sent, and OvrC does not show it like this yet. Look again in a minute." }, json!({ "device": id.as_str(), "program": program, "old": old })))
    }
    async fn command(&self, t: &Todo, id: &Id, command: &'static str, about: &str, said: Option<String>) -> AreaResult {
        let (n, _, place) = self.controller_to_change(id, said.is_some()).await?;
        let c = COMMANDS.iter().find(|c| c.0 == command).ok_or_else(new)?;
        let line = format!("{command} {about}").trim_end().to_string();
        let mut says = format!("Run \"{line}\" on \"{n}\" at {place}? It only looks: {}.", c.1.to_lowercase());
        if c.3 {
            says.push_str(" It is stopped again by the program.");
        }
        self.ask_control(t, &said, &line, &says, vec![super::first_time("nothing on the controller is changed by it.")], None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Command { device: id.clone(), command: command.into(), about: about.into(), goes_on: c.3 })?).await?;
        let mut out = Vec::new();
        if !c.3 {
            lines(&went.answer()["result"], &mut out);
            let clear = went.clear();
            return Ok(told(&went, clear.then_some(true), if out.is_empty() { "It said nothing." } else { "This is what the controller said." }, json!({ "device": id.as_str(), "line": line, "output": out.join("\n") })));
        }
        let Some(run) = went.answer().get("subscriptionId").and_then(plain).and_then(|r| Ext::new(&r).ok()) else {
            return Ok(told(&went, None, "OvrC did not say under which number it runs, so nothing can be shown.", json!({ "device": id.as_str(), "line": line, "output": "" })));
        };
        let mut over = false;
        for _ in 0..if command == "tail" { TAIL } else { TRACE } {
            tokio::time::sleep(EVERY).await;
            let Ok(v) = self.ask(Call::CommandSays { device: id.clone(), run: run.clone() }, Tries::Once).await else { break };
            lines(&v["data"], &mut out);
            if matches!(text(&v, "status").as_deref(), Some("completed" | "cancelled" | "error")) {
                over = true;
                break;
            }
        }
        // Whatever happened above: nothing goes on running there.
        let stopped = over || match self.send(self.prepared(What::CommandStop { device: id.clone(), run })?).await { Ok(w) => w.clear(), Err(_) => false };
        let says = if !stopped { "OvrC did not say that the command was stopped. It ends by itself when the controller loses its line to OvrC." } else if out.is_empty() { "It said nothing." } else { "This is what the controller said." };
        Ok(told(&went, Some(stopped), says, json!({ "device": id.as_str(), "line": line, "output": out.join("\n") })))
    }

    // --------------------------------------------------------------- cloud backups

    pub(super) async fn cloud_backups(&self, a: &Args) -> AreaResult {
        let (l, again) = (Id::new(a.str("location")?)?, a.bool_or("again", false)?);
        self.refuse_shared(Some(&l), None, false).await?;
        let place = self.place(&l).await?;
        let Some((id, v)) = self.main_controller(&l, again).await? else {
            return Ok(json!({ "at": now(), "location": l.as_str(), "known": false, "backups": [], "clock": null, "with": [], "says": "OvrC shows no main Control4 controller in this house, so there are no cloud backups." }));
        };
        let new_way = from_four(&v) == Some(true);
        let last = soft(self.got(&format!("backup-last:{id}"), 60, again, Call::BackupLast(id.clone()), Tries::Once).await)?.map(|g| g.v["backupInfo"].clone()).unwrap_or_default();
        let room = soft(self.got(&format!("backup-room:{id}"), 60, again, Call::CloudRoom(id.clone()), Tries::Once).await)?.map(|g| layer(&g.v).clone());
        let (list, clock) = if new_way {
            let all = soft(self.got(&format!("house-backups:{l}"), 60, again, Call::HouseBackups(l.clone()), Tries::Once).await)?;
            let clock = soft(self.got(&format!("house-clock:{l}"), 60, again, Call::HouseBackupClock(l.clone()), Tries::Once).await)?;
            (all.map(|g| g.v["backups"].as_array().cloned().unwrap_or_default()), clock.and_then(|g| Clock::house(&g.v)))
        } else {
            (None, soft(self.got(&format!("old-clock:{id}"), 60, again, Call::BackupClock(id.clone()), Tries::Once).await)?.and_then(|g| Clock::old(&g.v)))
        };
        let backups: Vec<Value> = list.iter().flatten().filter_map(|b| Some(json!({ "backup": b.get("backupId").and_then(plain)?, "at": crate::house::time(b.get("createdAt")), "made": text(b, "createdAt"), "kind": text(&b["metadata"], "Backuptype") }))).collect();
        let why_now = if !new_way { Some("Needs Control4 OS 4 or newer. Until then make backups in Agents > Backup, or in Tools > Backup and Restore.") } else { None };
        let says = match (&list, backups.len()) {
            _ if !new_way => "With this Control4 OS, OvrC only says when the last one was made. It lists them from OS 4 on.".to_string(),
            (None, _) => "OvrC shows no cloud backups of this house. That is so while the controller is not registered.".into(),
            (_, 0) => "There is no cloud backup of this house yet.".into(),
            (_, 1) => "1 cloud backup.".into(),
            (_, n) => format!("{n} cloud backups."),
        };
        Ok(json!({
            "at": now(), "location": l.as_str(), "house": place.name, "device": id.as_str(), "name": name(&v), "version": text(&v, "firmware"), "known": list.is_some() || clock.is_some() || last.is_object(), "backups": backups, "can_now": why_now.is_none(), "why_not": why_now,
            "last": { "at": crate::house::time(last.get("lastBackupTime")), "good": text(&last, "lastBackupStatus").map(|s| s == "success") }, "room": room.as_ref().and_then(|r| is(r, "backupAvailable").or_else(|| is(r, "available"))),
            "clock": clock.map(|c| c.told()), "with": WITH.iter().filter(|w| new_way || !w.2.is_empty()).map(|w| json!({ "with": w.0, "says": w.3 })).collect::<Vec<_>>(), "says": says,
        }))
    }
    async fn backup_house(&self, l: &Id) -> AreaResult<(Place, Id, Value)> {
        let place = self.place(l).await?;
        let (id, v) = self.main_controller(l, true).await?.ok_or_else(|| AreaError::conflict("OvrC shows no main Control4 controller in this house."))?;
        self.it_answers(&v)?;
        Ok((place, id, v))
    }
    fn needs_four(v: &Value) -> AreaResult<()> {
        if from_four(v) == Some(true) { Ok(()) } else { Err(AreaError::conflict("This needs Control4 OS 4 or newer on the controller. Update it first, or make a backup with Agents > Backup or Tools > Backup and Restore.")) }
    }
    async fn backup_now(&self, t: &Todo, l: &Id, with: &[&'static str], said: Option<String>) -> AreaResult {
        let (place, id, v) = self.backup_house(l).await?;
        Self::needs_four(&v)?;
        let before = self.backup_ids(l).await;
        let says = format!("Make a cloud backup of \"{}\" at {place} now{}? The project and its drivers are always in it.", name(&v), and_with(with));
        self.ask_control(t, &said, &place.name, &says, vec!["The controller works on it for some minutes and can be slow. OvrC may throw the oldest backup away when there are too many.".into(), super::first_time("make one in Agents > Backup, or in Tools > Backup and Restore.")], None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::BackupNow { location: l.clone(), with: options(with) })?).await?;
        self.stale(&[&format!("house-backups:{l}"), &format!("backup-last:{id}")]);
        let there = match (before, self.backup_ids(l).await) { (Some(a), Some(b)) => b.iter().any(|x| !a.contains(x)), _ => false };
        Ok(told(&went, there.then_some(true), if there { "The new backup is in the list." } else { "OvrC makes it now. That takes some minutes: press Refresh until it stands in the list." }, json!({ "location": l.as_str() })))
    }
    async fn backup_ids(&self, l: &Id) -> Option<Vec<String>> {
        let v = self.ask(Call::HouseBackups(l.clone()), Tries::Patient).await.ok()?;
        Some(v["backups"].as_array()?.iter().filter_map(|b| b.get("backupId").and_then(plain)).collect())
    }
    async fn backup_clock(&self, t: &Todo, said: Option<String>) -> AreaResult {
        let Todo::BackupClock { location: l, on, days, hour, with } = t else { return Err(new()) };
        let (place, id, v) = self.backup_house(l).await?;
        let old_way = match from_four(&v) { Some(x) => !x, None => return Err(new()) };
        let read = |v: Value| if old_way { Clock::old(&v) } else { Clock::house(&v) };
        let call = || if old_way { Call::BackupClock(id.clone()) } else { Call::HouseBackupClock(l.clone()) };
        let was = read(self.ask(call(), Tries::Patient).await.map_err(AreaError::from)?).ok_or_else(new)?;
        let will = Clock { on: on.unwrap_or(was.on), days: days.clone().unwrap_or_else(|| was.days.clone()), hour: hour.unwrap_or(was.hour), with: with.clone().unwrap_or_else(|| was.with.clone()) };
        if old_way && with.as_ref().is_some_and(|w| w.iter().any(|w| WITH.iter().any(|x| x.0 == *w && x.2.is_empty()))) {
            return Err(bad("With this Control4 OS, screen savers and cover pictures cannot go into a cloud backup."));
        }
        if will.on && will.days.is_empty() {
            return Err(bad("Choose at least one day."));
        }
        let (a, b) = (was.body(old_way), will.body(old_way));
        // The order of what goes in does not matter, and `body` has none.
        if a == b {
            return already("It is like this already.");
        }
        let says = format!("Cloud backups of {place} by the clock: {}. Now it is: {}. Change it?", will.words(), was.words());
        let warnings = if !will.on { vec!["Then nobody makes a cloud backup of this house any more, unless you do it by hand.".into()] } else { vec!["The hour goes by the clock of the house.".into()] };
        self.ask_control(t, &said, &place.name, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let of = if old_way { id.clone() } else { l.clone() };
        let went = self.send(self.prepared(What::BackupClock { of, body: b.clone(), old: old_way })?).await?;
        self.stale(&[&format!("house-clock:{l}"), &format!("old-clock:{id}")]);
        let after = self.ask(call(), Tries::Patient).await.ok().and_then(read).map(|c| c.body(old_way) == b);
        Ok(told(&went, after, if after == Some(true) { "It is set." } else { "It was sent, and OvrC does not show it like this yet. Look again in a minute." }, json!({ "location": l.as_str() })))
    }
    async fn backup_back(&self, t: &Todo, l: &Id, backup: &str, said: Option<String>) -> AreaResult {
        let (place, id, v) = self.backup_house(l).await?;
        Self::needs_four(&v)?;
        let all = self.ask(Call::HouseBackups(l.clone()), Tries::Patient).await.map_err(AreaError::from)?;
        let b = rows(&all, &["backups"])?.iter().find(|b| b.get("backupId").and_then(plain).as_deref() == Some(backup)).cloned().ok_or_else(|| AreaError::not_found("OvrC does not have this backup any more. Press Refresh."))?;
        let made = text(&b, "createdAt").ok_or_else(|| AreaError::conflict("OvrC does not say when this backup was made, so it is not brought back."))?;
        // Today's project first: the program looks itself, on this computer.
        let c = self.look_at(l, &id, true).await?;
        if !c.this_one {
            return Err(AreaError::new(409, "not_connected", "Connect to this controller in the program first. Before an old project comes back, today's has to be saved, and the program has to see that. Nothing was sent."));
        }
        let fresh = self.fresh_backup().await?.ok_or_else(|| AreaError::new(409, "needs_backup", "Make a backup of today's project first: Tools > Backup and Restore. It has to be complete, of this controller, and not older than an hour. Nothing was sent."))?;
        let when = made.get(..16).unwrap_or(&made).replace('T', " ");
        let says = format!("Bring the cloud backup from {when} back over the project that runs now on \"{}\" at {place}? Everything that was changed since then is gone from the controller.", name(&v));
        let warnings = vec![
            "It cannot be undone in OvrC. The way back is your own backup from this hour, with Tools > Backup and Restore.".into(),
            format!("Your backup of today's project: {}.", text(&fresh, "name").or_else(|| text(&fresh, "made")).unwrap_or_else(|| "on this computer".into())),
            "The house stands still while it runs. Leave the controller its power and its network.".into(),
            super::first_time("restore your own backup from this hour with Tools > Backup and Restore."),
        ];
        self.ask_control(t, &said, &place.name, &says, warnings, Some(place.name.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::BackupBack { location: l.clone(), backup: backup.into() })?).await?;
        self.stale(&[&format!("director:{id}"), &format!("detail:{id}"), &format!("rooms:{l}"), &format!("house-backups:{l}")]);
        Ok(told(&went, None, "OvrC brings it back now. Wait some minutes, then connect again and look at the project.", json!({ "location": l.as_str(), "device": id.as_str() })))
    }

    // --------------------------------------------------------------- the rooms OvrC has

    /// Every room as OvrC gives it: whole, because a whole one goes back.
    pub(super) async fn house_rooms(&self, l: &Id, again: bool) -> AreaResult<Vec<Value>> {
        let g = self.got(&format!("rooms:{l}"), 60, again, Call::Rooms(l.clone()), Tries::Patient).await?;
        Ok(rows(&g.v, &["items", "rooms"])?.clone())
    }
    /// The rooms of the project, when the program is connected to the main controller of this house. `None`: it is not.
    async fn project_rooms(&self, l: &Id, fresh: bool) -> AreaResult<Option<Vec<String>>> {
        let Some((id, _)) = self.main_controller(l, false).await? else { return Ok(None) };
        if !self.look_at(l, &id, fresh).await?.this_one {
            return Ok(None);
        }
        #[cfg(any(test, feature = "testing"))]
        if self.engine.pretend.lock().unwrap().here.is_some() {
            return Ok(self.engine.pretend.lock().unwrap().rooms.clone());
        }
        let items = self.ctx.items().await?;
        let mut all: Vec<String> = Vec::new();
        for r in items.of_type(c4_ctx::c4_core::item_type::ROOM) {
            let n = r.name.trim().to_string();
            if !n.is_empty() && !all.contains(&n) {
                all.push(n);
            }
        }
        Ok(Some(all))
    }
    pub(super) async fn room_setup(&self, a: &Args) -> AreaResult {
        let (l, again) = (Id::new(a.str("location")?)?, a.bool_or("again", false)?);
        self.refuse_shared(Some(&l), None, false).await?;
        let all = self.house_rooms(&l, again).await?;
        let gear = self.device_rows(&l, again).await?;
        let gear = rows(&gear.v, &["items"])?;
        let project = soft(self.project_rooms(&l, again).await)?.flatten();
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let names: Vec<String> = all.iter().filter_map(|r| text(r, "name")).collect();
        let told: Vec<Value> = all.iter().filter_map(|r| {
            let id = r.get("id").or_else(|| r.get("roomId")).and_then(plain)?;
            let n = text(r, "name")?;
            let inside: Vec<String> = gear.iter().filter(|d| text(d, "roomId").as_ref() == Some(&id)).map(name).collect();
            let first = is(r, "isDefault") == Some(true);
            Some(json!({ "room": id, "name": n, "devices": inside, "default": first, "tied": is(r, "syncToProject") == Some(true), "in_project": project.as_ref().map(|p| p.iter().any(|x| same(x, &n))), "can_change": !first, "why_not": first.then_some("This is OvrC's own first room. It can neither be renamed nor deleted.") }))
        }).collect();
        let missing: Option<Vec<&String>> = project.as_ref().map(|p| p.iter().filter(|x| !names.iter().any(|n| same(n, x))).collect());
        let says = match (&missing, told.len()) {
            (Some(m), _) if m.len() == 1 => "1 room of the project is not in OvrC yet.".to_string(),
            (Some(m), _) if !m.is_empty() => format!("{} rooms of the project are not in OvrC yet.", m.len()),
            (Some(_), _) => "OvrC has every room of the project.".into(),
            (None, 1) => "1 room in OvrC. Connect to the controller of this house to compare it with the project.".into(),
            (None, n) => format!("{n} rooms in OvrC. Connect to the controller of this house to compare them with the project."),
        };
        Ok(json!({ "at": now(), "location": l.as_str(), "rooms": told, "project": project, "missing": missing, "says": says }))
    }
    async fn rooms_new(&self, t: &Todo, l: &Id, names: Vec<String>, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let all = self.house_rooms(l, true).await?;
        let has = |all: &[Value], n: &str| all.iter().any(|r| text(r, "name").is_some_and(|x| x.trim().eq_ignore_ascii_case(n)));
        let names: Vec<String> = names.into_iter().filter(|n| !has(&all, n)).collect();
        if names.is_empty() {
            return already("OvrC has it already.");
        }
        let list = names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
        let says = if names.len() == 1 { format!("Make the room {list} at {place} in OvrC?") } else { format!("Make these {} rooms at {place} in OvrC: {list}?", names.len()) };
        self.ask_control(t, &said, &place.name, &says, vec!["The Control4 project is not changed by it.".into()], None)?;
        let _busy = self.begin(l.as_str())?;
        let (mut order, mut last) = (all.len(), None);
        for n in &names {
            order += 1;
            let went = self.send(self.prepared(What::HouseRoomNew { location: l.clone(), room: json!({ "name": n, "order": order, "isDefault": false }) })?).await;
            self.stale(&[&format!("rooms:{l}")]);
            let went = match went {
                Ok(w) => w,
                // The ones before it are there, so it is no plain no.
                Err(e) if last.is_some() => return Ok(json!({ "sent": true, "clear": true, "done": false, "says": format!("OvrC refused \"{n}\", so the program stopped there. The rooms before it are made. {}", e.message), "location": l.as_str() })),
                Err(e) => return Err(e),
            };
            let clear = went.clear();
            last = Some(went);
            if !clear {
                break;
            }
        }
        let after = self.house_rooms(l, true).await.ok().map(|a| names.iter().all(|n| has(&a, n)));
        let went = last.ok_or_else(new)?;
        let says = match (after, names.len()) { (Some(true), 1) => "The room is in OvrC now.".to_string(), (Some(true), n) => format!("The {n} rooms are in OvrC now."), _ => "It was sent, and OvrC does not show all of it yet. Press Refresh before you repeat it.".into() };
        Ok(told(&went, after, says, json!({ "location": l.as_str() })))
    }
    async fn rooms_take(&self, t: &Todo, l: &Id, only: Option<&[String]>, said: Option<String>) -> AreaResult {
        let all = self.project_rooms(l, true).await?.ok_or_else(|| AreaError::new(409, "not_connected", "Connect to the controller of this house first. Only then does the program see the rooms of its project."))?;
        let names: Vec<String> = match only {
            None => all,
            Some(l) => match l.iter().find(|x| !all.contains(x)) {
                Some(no) => return Err(AreaError::not_found(format!("The project has no room \"{no}\"."))),
                None => l.to_vec(),
            },
        };
        if let Some(long) = names.iter().find(|n| n.chars().count() > ROOM) {
            return Err(bad(format!("OvrC takes at most {ROOM} characters for a room. \"{long}\" is longer: leave it out, and make it by hand with a shorter name.")));
        }
        self.rooms_new(t, l, names, said).await
    }
    async fn one_room(&self, l: &Id, room: &str) -> AreaResult<(Value, String, Vec<Value>)> {
        let all = self.house_rooms(l, true).await?;
        let r = all.iter().find(|r| r.get("id").or_else(|| r.get("roomId")).and_then(plain).as_deref() == Some(room)).cloned().ok_or_else(|| AreaError::not_found("OvrC has no such room in this house. Press Refresh."))?;
        if is(&r, "isDefault") == Some(true) {
            return Err(AreaError::conflict("This is OvrC's own first room. It can neither be renamed nor deleted."));
        }
        let n = text(&r, "name").ok_or_else(new)?;
        Ok((r, n, all))
    }
    async fn room_name(&self, t: &Todo, l: &Id, room: &str, name: &str, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let (mut r, old, all) = self.one_room(l, room).await?;
        if old == name {
            return already("It has this name already.");
        }
        if all.iter().any(|x| *x != r && text(x, "name").is_some_and(|n| n.trim().eq_ignore_ascii_case(name))) {
            return Err(AreaError::conflict(format!("There is a room \"{name}\" in this house already.")));
        }
        let says = format!("Rename the room \"{old}\" at {place} to \"{name}\" in OvrC?");
        let tied = is(&r, "syncToProject") == Some(true);
        let warnings = vec![if tied { "This room is tied to the Control4 project, so its name there can change too." } else { "The Control4 project is not changed by it." }.to_string()];
        self.ask_control(t, &said, &old, &says, warnings, None)?;
        let _busy = self.begin(l.as_str())?;
        r["name"] = json!(name);
        let went = self.send(self.prepared(What::HouseRoom { location: l.clone(), room: r })?).await?;
        self.stale(&[&format!("rooms:{l}")]);
        let after = self.one_room(l, room).await.ok().map(|x| x.1 == name);
        Ok(told(&went, after, if after == Some(true) { format!("It is \"{name}\" in OvrC now.") } else { "It was sent, and OvrC does not show it yet. Press Refresh.".into() }, json!({ "location": l.as_str(), "room": room, "old": old })))
    }
    async fn room_gone(&self, t: &Todo, l: &Id, room: &str, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let (r, n, _) = self.one_room(l, room).await?;
        let gear = self.device_rows(l, true).await?;
        let inside: Vec<String> = rows(&gear.v, &["items"])?.iter().filter(|d| text(d, "roomId").as_deref() == Some(room)).map(name).collect();
        let says = format!("Delete the room \"{n}\" at {place} in OvrC?{}", match inside.len() { 0 => " There is no device in it.".to_string(), _ => format!(" In it: {}.", inside.join(", ")) });
        let mut warnings = Vec::new();
        if !inside.is_empty() {
            warnings.push("The devices stay in OvrC, but nobody knows yet which room they are in afterwards. Better put them into another room first.".into());
        }
        if is(&r, "syncToProject") == Some(true) {
            warnings.push("This room is tied to the Control4 project. Whether it goes there too is not known.".into());
        }
        self.ask_control(t, &said, &n, &says, warnings, Some(n.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let ready = self.prepared(What::HouseRoomGone { location: l.clone(), room: room.into() })?;
        self.keep_record("room", l, r)?;
        let went = self.send(ready).await?;
        self.stale(&[&format!("rooms:{l}"), &format!("devices:{l}")]);
        let gone = self.house_rooms(l, true).await.ok().map(|a| !a.iter().any(|r| r.get("id").or_else(|| r.get("roomId")).and_then(plain).as_deref() == Some(room)));
        Ok(told(&went, gone, if gone == Some(true) { "The room is gone." } else { "It was sent, and OvrC still shows it. Press Refresh." }, json!({ "location": l.as_str() })))
    }
}

/// The commands that would do harm, and lines that hold more than one.
#[cfg(test)]
pub fn command_line(command: &str, about: &str) -> Result<String, String> {
    command_of(command, about).map(|(c, a)| format!("{c} {a}").trim_end().to_string()).map_err(|e| e.message)
}
