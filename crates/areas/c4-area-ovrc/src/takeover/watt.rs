//! The rest of a WattBox (`native/OVRC-FULL.md`, slice 7): it restarts outlets by itself, switches them by the clock, runs on a
//! battery, has buttons, sensors and alarms. The fields are the ones of OvrC's own page (`index-Ck7gTyar.js`,
//! `index-DcOan5YS.js`, December 2026); nobody on our side has ever sent one of the changes.
//!
//! Almost everything here ends in an outlet that goes off with nobody there. So each question names the outlets, what hangs on
//! them and when it happens, and what can switch something is for a person only. The whole pieces go the way of `router.rs`.

use super::change::What;
use super::gear::for_a_person;
use super::router::{at_of, body_of, key, list, new, take, Piece};
use super::seen::{carries, On};
use super::{is, layer, told, Todo as Any};
use crate::house::{kind, name, number, rows, text, Place};
use crate::way::Tries;
use crate::wire::{Call, Id, Part, Switch};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::time::Duration;
use tokio::time::{sleep, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    SelfRestart { device: Id, on: bool },
    /// An address it pings, by its name.
    Host { device: Id, name: String, host: String, protocol: &'static str },
    HostGone { device: Id, name: String },
    /// When an outlet is restarted by itself. No names: never.
    Rule { device: Id, outlet: i64, all: bool, hosts: Vec<String> },
    Times { device: Id, wait: Option<i64>, misses: Option<i64>, every: Option<i64>, tries: Option<i64> },
    /// `at`: the place in the list, from 1. None: a new one.
    Timer { device: Id, at: Option<usize>, to: Box<Timer> },
    TimerGone { device: Id, at: usize },
    Battery { device: Id, outlet: Option<(i64, &'static str)>, test: Option<bool> },
    BatteryAlarm { device: Id, on: Option<bool>, muted: Option<bool> },
    Voltage { device: Id, range: &'static str },
    Local { device: Id, on: bool },
    WebPage { device: Id, on: bool },
    Sensor { device: Id, sensor: Option<i64>, name: Option<String>, units: Option<&'static str> },
    Alarm { device: Id, at: usize, on: Option<bool>, degrees: Option<f64>, gone: bool },
    ButtonName { device: Id, button: String, name: String },
    ButtonClear { device: Id, button: String },
    Press { device: Id, button: String },
    /// One after the other.
    Restarts { device: Id, outlets: Vec<u32> },
}

/// What was given for a timer. In a change the rest stays as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timer {
    name: Option<String>,
    action: Option<&'static str>,
    outlets: Option<Vec<i64>>,
    time: Option<String>,
    /// 1 is Sunday.
    days: Option<Vec<i64>>,
    /// `2026/01/31`: once.
    date: Option<String>,
    on: Option<bool>,
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
/// The word of an op, OvrC's word, and what it does.
const ACTIONS: [(&str, &str, &str); 3] = [("on", "TURN_ON", "switches on"), ("off", "TURN_OFF", "switches off"), ("restart", "RESET", "restarts")];
const RANGES: [(&str, &str); 3] = [("normal", "N"), ("wide", "W"), ("generator", "G")];
/// When an outlet goes off on battery.
const BATTERY: [(&str, &str); 5] = [("never", "NEVER"), ("25", "25%"), ("50", "50%"), ("75", "75%"), ("none", "DISABLED")];
/// OvrC's page takes no more.
const TIMERS: usize = 16;

impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::SelfRestart { .. } => "self_restart",
            Todo::Host { .. } | Todo::HostGone { .. } => "self_restart_host",
            Todo::Rule { .. } => "self_restart_rule",
            Todo::Times { .. } => "self_restart_times",
            Todo::Timer { .. } | Todo::TimerGone { .. } => "timer_set",
            Todo::Battery { .. } => "battery_change",
            Todo::BatteryAlarm { .. } => "battery_alarm",
            Todo::Voltage { .. } => "voltage_range",
            Todo::Local { .. } | Todo::WebPage { .. } => "local_control",
            Todo::Sensor { .. } => "sensor_change",
            Todo::Alarm { .. } => "alarm_change",
            Todo::ButtonName { .. } => "button_name",
            Todo::ButtonClear { .. } => "button_empty",
            Todo::Press { .. } => "button_press",
            Todo::Restarts { .. } => "outlets_restart",
        }
    }
    fn device(&self) -> &Id {
        match self {
            Todo::SelfRestart { device, .. } | Todo::Host { device, .. } | Todo::HostGone { device, .. } | Todo::Rule { device, .. } | Todo::Times { device, .. } | Todo::Timer { device, .. } | Todo::TimerGone { device, .. } | Todo::Battery { device, .. } | Todo::BatteryAlarm { device, .. } => device,
            Todo::Voltage { device, .. } | Todo::Local { device, .. } | Todo::WebPage { device, .. } | Todo::Sensor { device, .. } | Todo::Alarm { device, .. } | Todo::ButtonName { device, .. } | Todo::ButtonClear { device, .. } | Todo::Press { device, .. } | Todo::Restarts { device, .. } => device,
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![("device", self.device().to_string())];
        match self {
            Todo::Rule { outlet, .. } => out.push(("outlet", outlet.to_string())),
            Todo::ButtonName { button, .. } | Todo::ButtonClear { button, .. } | Todo::Press { button, .. } => out.push(("button", button.clone())),
            _ => {}
        }
        out
    }
}

// ------------------------------------------------------------------- what came with the op

fn bad(m: impl Into<String>) -> AreaError {
    AreaError::bad_request(m)
}
fn label(s: &str, most: usize) -> AreaResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > most || s.chars().any(char::is_control) { Err(bad(format!("A name has 1 to {most} characters."))) } else { Ok(s.to_string()) }
}
fn between(a: &Args, k: &str, from: i64, to: i64) -> AreaResult<Option<i64>> {
    let n = a.opt_i64(k)?;
    if n.is_some_and(|n| !(from..=to).contains(&n)) { Err(bad(format!("\"{k}\" is a number from {from} to {to}."))) } else { Ok(n) }
}
fn yes_no(a: &Args, k: &str) -> AreaResult<Option<bool>> {
    if a.get(k).is_some_and(|v| !v.is_null()) { a.bool(k).map(Some) } else { Ok(None) }
}
fn given(a: &Args, k: &str) -> AreaResult<Option<String>> {
    Ok(a.opt_str(k)?.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
}
/// A list of whole numbers, each once and in order.
fn numbers(a: &Args, k: &str, from: i64, to: i64) -> AreaResult<Option<Vec<i64>>> {
    let Some(v) = a.get(k).filter(|v| !v.is_null()) else { return Ok(None) };
    let mut all: Vec<i64> = v.as_array().and_then(|l| l.iter().map(Value::as_i64).collect()).ok_or_else(|| bad(format!("\"{k}\" is a list of numbers.")))?;
    if all.iter().any(|n| !(from..=to).contains(n)) {
        return Err(bad(format!("\"{k}\" has numbers from {from} to {to}.")));
    }
    all.sort_unstable();
    all.dedup();
    Ok(Some(all))
}
fn one_of(word: &str, all: &[(&str, &'static str)], k: &str) -> AreaResult<&'static str> {
    all.iter().find(|x| x.0 == word).map(|x| x.1).ok_or_else(|| bad(format!("\"{k}\" is one of {}.", all.iter().map(|x| x.0).collect::<Vec<_>>().join(", "))))
}
/// `05:30`, as the WattBox has it.
fn a_time(s: &str) -> AreaResult<String> {
    let two = s.trim().split_once(':').and_then(|(h, m)| Some((h.parse::<u8>().ok()?, m.parse::<u8>().ok()?)));
    match two {
        Some((h, m)) if h < 24 && m < 60 => Ok(format!("{h:02}:{m:02}")),
        _ => Err(bad("The time is written like 05:30 or 21:00.")),
    }
}
/// `2026-01-31` or `2026/01/31`, as OvrC writes it: `2026/01/31`.
fn a_date(s: &str) -> AreaResult<String> {
    let p: Vec<Option<u32>> = s.trim().split(['-', '/']).map(|x| x.parse().ok()).collect();
    match p[..] {
        [Some(y), Some(m), Some(d)] if (2020..2100).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month(y, m) => Ok(format!("{y:04}/{m:02}/{d:02}")),
        _ => Err(bad("The date is written like 2026-01-31.")),
    }
}
fn month(y: u32, m: u32) -> u32 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let device = || Id::new(a.str("device")?);
    let at = |k: &str| usize::try_from(a.i64(k)?).ok().filter(|n| *n > 0).ok_or_else(|| bad(format!("\"{k}\" counts from 1.")));
    let button = || label(a.str("button")?, 40);
    Ok(Some(match op {
        "self_restart" => Todo::SelfRestart { device: device()?, on: a.bool("on")? },
        "self_restart_host" => {
            let (device, name) = (device()?, label(a.str("name")?, 23)?);
            if a.bool_or("remove", false)? {
                return Ok(Some(Todo::HostGone { device, name }));
            }
            let host = a.str("host")?.trim().to_string();
            if host.is_empty() || host.len() > 255 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:_".contains(&b)) {
                return Err(bad("\"host\" is an address like 192.168.1.1 or a name like example.com, without http:// and without a path."));
            }
            Todo::Host { device, name, host, protocol: one_of(&a.str_or("protocol", "TCP")?.trim().to_ascii_uppercase(), &[("TCP", "TCP"), ("UDP", "UDP")], "protocol")? }
        }
        "self_restart_rule" => {
            let hosts: Vec<String> = match a.get("hosts").filter(|v| !v.is_null()) {
                None => Vec::new(),
                Some(v) => v.as_array().and_then(|l| l.iter().map(|x| x.as_str().map(|s| s.trim().to_string())).collect()).ok_or_else(|| bad("\"hosts\" is a list of names."))?,
            };
            let all = match a.str("when")? {
                "all" => true,
                "any" => false,
                "never" if hosts.is_empty() => true,
                "never" => return Err(bad("With \"never\" there are no hosts.")),
                _ => return Err(bad("\"when\" is all, any or never.")),
            };
            if hosts.is_empty() && a.str("when")? != "never" {
                return Err(bad("Choose at least one address that it pings for this outlet."));
            }
            Todo::Rule { device: device()?, outlet: a.i64("outlet")?, all, hosts }
        }
        "self_restart_times" => {
            let t = Todo::Times { device: device()?, wait: between(a, "wait", 1, 60)?, misses: between(a, "misses", 1, 10)?, every: between(a, "every", 1, 30)?, tries: between(a, "tries", 0, 10)? };
            if matches!(t, Todo::Times { wait: None, misses: None, every: None, tries: None, .. }) {
                return Err(bad("Give wait, misses, every or tries."));
            }
            t
        }
        "timer_set" => {
            let which = if a.get("timer").is_some_and(|v| !v.is_null()) { Some(at("timer")?) } else { None };
            if a.bool_or("remove", false)? {
                return Ok(Some(Todo::TimerGone { device: device()?, at: which.ok_or_else(|| bad("Give the timer: its number in the list, from 1."))? }));
            }
            let to = Timer {
                name: a.opt_str("name")?.map(|n| label(n, 23)).transpose()?,
                action: a.opt_str("do")?.map(|d| one_of(d, &ACTIONS.map(|x| (x.0, x.1)), "do")).transpose()?,
                outlets: numbers(a, "outlets", 1, 64)?,
                time: a.opt_str("time")?.map(a_time).transpose()?,
                days: numbers(a, "days", 1, 7)?.filter(|d| !d.is_empty()),
                date: given(a, "date")?.map(|d| a_date(&d)).transpose()?,
                on: yes_no(a, "on")?,
            };
            if to.outlets.as_ref().is_some_and(Vec::is_empty) {
                return Err(bad("Choose at least one outlet."));
            }
            if to.days.is_some() && to.date.is_some() {
                return Err(bad("Give the days of the week, or one date. Not both."));
            }
            if which.is_none() && (to.name.is_none() || to.action.is_none() || to.outlets.is_none() || to.time.is_none() || (to.days.is_none() && to.date.is_none())) {
                return Err(bad("A new timer needs a name, what it does, its outlets, a time, and the days or one date."));
            }
            if to == Timer::default() {
                return Err(bad("Give what changes."));
            }
            Todo::Timer { device: device()?, at: which, to: Box::new(to) }
        }
        "battery_change" => {
            let outlet = if a.get("outlet").is_some_and(|v| !v.is_null()) { Some((a.i64("outlet")?, one_of(a.str("at")?.trim_end_matches('%'), &BATTERY, "at")?)) } else { None };
            let test = yes_no(a, "test")?;
            if outlet.is_some() == test.is_some() {
                return Err(bad("Give an outlet with \"at\", or \"test\"."));
            }
            Todo::Battery { device: device()?, outlet, test }
        }
        "battery_alarm" => {
            let (on, muted) = (yes_no(a, "on")?, yes_no(a, "muted")?);
            if on.is_none() && muted.is_none() {
                return Err(bad("Give on, or muted."));
            }
            Todo::BatteryAlarm { device: device()?, on, muted }
        }
        "voltage_range" => Todo::Voltage { device: device()?, range: one_of(a.str("range")?, &RANGES, "range")? },
        "local_control" => match a.str("what")? {
            "telnet" => Todo::Local { device: device()?, on: a.bool("on")? },
            "page" => Todo::WebPage { device: device()?, on: a.bool("on")? },
            _ => return Err(bad("\"what\" is telnet or page.")),
        },
        "sensor_change" => {
            let name = match a.opt_str("name")? {
                None => None,
                Some(n) if n.contains(['_', '(', ')', '\'', '"', '/', ';', '`']) => return Err(bad("OvrC takes no _ ( ) ' \" / ; or ` in the name of a sensor.")),
                Some(n) => Some(label(n, 32)?),
            };
            let (sensor, units) = (between(a, "sensor", 1, 2)?, a.opt_str("units")?.map(|u| one_of(u, &[("C", "C"), ("F", "F")], "units")).transpose()?);
            if (sensor.is_none() || name.is_none()) && units.is_none() || sensor.is_some() != name.is_some() {
                return Err(bad("Give a sensor (1 or 2) with its name, or the units (C or F)."));
            }
            Todo::Sensor { device: device()?, sensor, name, units }
        }
        "alarm_change" => {
            let degrees = match a.get("degrees").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => Some(v.as_f64().filter(|d| (-40.0..=100.0).contains(d)).ok_or_else(|| bad("\"degrees\" is a number in degrees Celsius, from -40 to 100."))?),
            };
            let (on, gone) = (yes_no(a, "on")?, a.bool_or("remove", false)?);
            if usize::from(on.is_some()) + usize::from(degrees.is_some()) + usize::from(gone) != 1 {
                return Err(bad("Give one of on, degrees or remove."));
            }
            Todo::Alarm { device: device()?, at: at("alarm")?, on, degrees, gone }
        }
        "button_name" => Todo::ButtonName { device: device()?, button: button()?, name: label(a.str("name")?, 31)? },
        "button_empty" => Todo::ButtonClear { device: device()?, button: button()? },
        "button_press" => Todo::Press { device: device()?, button: button()? },
        "outlets_restart" => {
            let all = numbers(a, "outlets", 1, 64)?.filter(|l| !l.is_empty()).ok_or_else(|| bad("Give the outlets, a list of their numbers."))?;
            if all.len() > 12 {
                return Err(bad("At most 12 outlets at a time."));
            }
            Todo::Restarts { device: device()?, outlets: all.into_iter().filter_map(|n| u32::try_from(n).ok()).collect() }
        }
        _ => return Ok(None),
    }))
}

// ------------------------------------------------------------------- the pieces

/// The pieces of a WattBox. Put back they go through `power_back`.
pub(super) fn of_watt(p: Part) -> bool {
    matches!(p, Part::Hosts | Part::HostTimes | Part::Timers | Part::Battery | Part::BatteryAlarm | Part::Voltage | Part::Local | Part::Buttons | Part::Sensors | Part::Alarms)
}

fn whole(v: &Value, k: &str) -> AreaResult<i64> {
    number(v, k).ok_or_else(new)
}
fn sorted(v: &Value) -> AreaResult<Vec<i64>> {
    let mut all: Vec<i64> = v.as_array().ok_or_else(new)?.iter().map(|n| n.as_i64().or_else(|| n.as_str()?.trim().parse().ok())).collect::<Option<_>>().ok_or_else(new)?;
    all.sort_unstable();
    Ok(all)
}

/// What was read, as OvrC's page sends it back when nothing is different.
pub(super) fn body_of_watt(part: Part, v: &Value) -> AreaResult<Value> {
    Ok(match part {
        Part::Hosts => {
            let most = usize::try_from(whole(v, "maxSupportedHosts")?).map_err(|_| new())?;
            let how = list(v, "operators")?;
            if how.iter().any(|o| !matches!(o.as_str(), Some("AND" | "OR"))) {
                return Err(new());
            }
            let mut all: Vec<Value> = Vec::new();
            for s in list(v, "sites")?.iter().filter(|s| text(s, "name").is_some()) {
                let mut s = take(s, &["name", "host", "protocol", "outlets"])?;
                s["outlets"] = json!(sorted(&s["outlets"])?);
                all.push(s);
            }
            if all.len() > most || most > 64 {
                return Err(new());
            }
            hosts_body(json!(how), all, most)
        }
        Part::HostTimes => {
            let mut b = json!({});
            for k in ["timeoutBeforeReset", "continuousTimeouts", "pingDelay", "rebootAttempts"] {
                b[k] = json!(whole(v, k)?);
            }
            b
        }
        // The rows go back as they came.
        Part::Timers => {
            let all = list(v, "schedules")?;
            for t in all {
                take(t, &["name", "action", "targets", "recurring", "time", "enabled"])?;
            }
            json!({ "schedules": all })
        }
        Part::Battery => {
            let mut b = json!({ "batteryHealthTest": is(v, "batteryHealthTest").ok_or_else(new)?, "outlets": list(v, "outlets")?.iter().map(|o| take(o, &["number", "disconnectOption"])).collect::<AreaResult<Vec<_>>>()? });
            if let Some(r) = text(v, "voltageRange").filter(|r| RANGES.iter().any(|x| x.1 == r)) {
                b["voltageRange"] = json!(r);
            }
            b
        }
        Part::BatteryAlarm => take(v, &["enabled", "muted"])?,
        Part::Voltage => take(v, &["voltageRange"])?,
        Part::Local => take(v, &["unencryptedApi"])?,
        Part::Buttons => {
            let mut all = list(v, "buttons")?.clone();
            for b in &mut all {
                let custom = text(b, "actionType").ok_or_else(new)? == "custom";
                if text(b, "button").is_none() || custom && b.get("outletsPerAction").is_none_or(|o| !o.is_array()) {
                    return Err(new());
                }
                if !custom {
                    b["outletsPerAction"] = json!([]);
                }
            }
            json!({ "buttons": all, "attachedDevices": list(v, "attachedDevices")? })
        }
        Part::Sensors => {
            let mut b = take(v, &["displayUnits"])?;
            for k in ["nameSensor1", "nameSensor2"] {
                b[k] = json!(v.get(k).ok_or_else(new)?.as_str().unwrap_or_default());
            }
            b
        }
        Part::Alarms => json!({ "alarms": list(v, "alarms")?, "uuid": v.get("uuid").cloned().ok_or_else(new)? }),
        _ => return Err(new()),
    })
}
/// By name, and filled up with empty places to as many as the WattBox takes, as the page does it.
fn hosts_body(how: Value, mut all: Vec<Value>, most: usize) -> Value {
    all.sort_by_key(|s| text(s, "name").unwrap_or_default().to_uppercase());
    all.resize_with(most.max(all.len()), || json!({ "name": "", "host": "", "protocol": "UDP", "outlets": [] }));
    json!({ "operators": how, "sites": all })
}
/// The addresses in a body, without the empty places.
fn hosts_in(body: &Value) -> Vec<Value> {
    body["sites"].as_array().into_iter().flatten().filter(|s| text(s, "name").is_some()).cloned().collect()
}
fn numbers_in(v: &Value) -> Vec<i64> {
    v.as_array().into_iter().flatten().filter_map(Value::as_i64).collect()
}

/// The outlets of one WattBox, with what hangs on them.
struct Sockets(Vec<(i64, Option<String>, bool, Vec<On>)>);
impl Sockets {
    fn has(&self, n: i64) -> bool {
        self.0.iter().any(|o| o.0 == n)
    }
    /// `outlet 3, "Modem"`, with what hangs on it when that says more.
    fn words(&self, all: &[i64]) -> String {
        let one = |n: &i64| match self.0.iter().find(|o| o.0 == *n) {
            Some((n, Some(name), _, on)) => {
                let more: Vec<String> = on.iter().filter(|o| !o.name.eq_ignore_ascii_case(name)).map(|o| format!("\"{}\"", o.name)).collect();
                if more.is_empty() { format!("outlet {n}, \"{name}\"") } else { format!("outlet {n}, \"{name}\" (with {})", more.join(" and ")) }
            }
            _ => format!("outlet {n} without a name"),
        };
        if all.is_empty() { "no outlet".into() } else { all.iter().map(one).collect::<Vec<_>>().join("; ") }
    }
    /// These are the way to the house, by their name or by what hangs on them.
    fn network(&self, all: &[i64]) -> Vec<i64> {
        self.0.iter().filter(|o| all.contains(&o.0) && o.2).map(|o| o.0).collect()
    }
}
fn needs(s: &Sockets, all: &[i64]) -> Option<String> {
    let n = s.network(all);
    (!n.is_empty()).then(|| format!("The house needs {} to stay online. If it does not come back by itself, nobody can switch it on again from here.", s.words(&n)))
}

/// A row of the list of timers in words: "every Monday and Friday at 05:30".
fn when(t: &Value) -> String {
    let time = text(t, "time").unwrap_or_default();
    if is(t, "recurring") == Some(true) {
        let days: Vec<&str> = numbers_in(&t["days"]).iter().filter_map(|d| DAYS.get(usize::try_from(d - 1).ok()?).copied()).collect();
        match days.len() {
            7 => format!("every day at {time}"),
            0 => format!("on no day, at {time}"),
            n => format!("every {}{} at {time}", days[..n - 1].join(", ") + if n > 1 { " and " } else { "" }, days[n - 1]),
        }
    } else {
        format!("once, on {} at {time}", text(t, "date").unwrap_or_default().replace('/', "-"))
    }
}
fn does(action: &str) -> &str {
    ACTIONS.iter().find(|a| a.1 == action).map_or(action, |a| a.2)
}
/// Two timers that can meet.
fn meets(a: &Value, b: &Value) -> bool {
    let days = |t: &Value| if is(t, "recurring") == Some(true) { numbers_in(&t["days"]) } else { Vec::new() };
    text(a, "time") == text(b, "time") && ((is(a, "recurring") != Some(true) && is(b, "recurring") != Some(true) && a["date"] == b["date"]) || days(a).iter().any(|d| days(b).contains(d)))
}

/// What a button does, in words and with its outlets. `None`: the program cannot tell.
fn button_does(b: &Value) -> Option<(String, Vec<i64>)> {
    match text(b, "actionType")?.as_str() {
        "none" => Some(("nothing".into(), Vec::new())),
        "custom" => {
            let (mut words, mut all) = (Vec::new(), Vec::new());
            for a in b["outletsPerAction"].as_array()? {
                let on: Vec<(i64, String)> = a["outlets"].as_array()?.iter().map(|o| Some((number(o, "number")?, text(o, "name").unwrap_or_default()))).collect::<Option<_>>()?;
                let what = text(a, "outletAction")?;
                words.push(format!("{}: {}", action_words(&what), if on.is_empty() { "no outlet it names".into() } else { on.iter().map(|(n, name)| if name.is_empty() { format!("outlet {n}") } else { format!("outlet {n}, \"{name}\"") }).collect::<Vec<_>>().join("; ") }));
                // An action without an outlet that can be read may mean all of them.
                if on.is_empty() || is(b, "allOutlets") == Some(true) {
                    return None;
                }
                all.extend(on.into_iter().map(|x| x.0));
            }
            Some((words.join(". "), all))
        }
        _ => None,
    }
}
fn action_words(a: &str) -> String {
    match a.to_ascii_uppercase().as_str() {
        "RESET" | "OUTLET_RESET" => "Restart".into(),
        "TURN_ON" | "ON" => "Switch on".into(),
        "TURN_OFF" | "OFF" => "Switch off".into(),
        _ => a.to_string(),
    }
}
/// What an alarm does, in words, and the outlets it touches.
fn alarm_does(a: &Value) -> (String, Vec<i64>) {
    let (mut words, mut all) = (Vec::new(), Vec::new());
    for (k, when) in [("activeActionConfig", "when it begins"), ("inactiveActionConfig", "when it is over")] {
        let c = &a[k];
        let how = text(c, "actionType").unwrap_or_else(|| "none".into());
        if how.eq_ignore_ascii_case("none") {
            continue;
        }
        let on: Vec<String> = c["outlets"].as_array().into_iter().flatten().filter_map(|o| { let n = number(o, "number")?; all.push(n); Some(format!("{} outlet {n}", action_words(&text(o, "outletAction").unwrap_or(how.clone())).to_lowercase())) }).collect();
        words.push(format!("{when}: {}", if on.is_empty() { text(c, "name").or_else(|| text(c, "button")).unwrap_or(how) } else { on.join(", ") }));
    }
    (if words.is_empty() { "It only tells.".into() } else { words.join("; ") }, all)
}
/// Tenths of a degree Celsius. -200 stands for "nothing is plugged in".
fn degrees(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64).filter(|t| *t != -200.0).map(|t| t / 10.0)
}

const NOT_A_WATTBOX: &str = "Only a WattBox has these settings.";
/// All pieces of the page, with the word for what OvrC does not show.
const ALL: [(Part, &str); 10] = [
    (Part::Hosts, "what it pings"),
    (Part::HostTimes, "how often it pings"),
    (Part::Timers, "its timers"),
    (Part::Battery, "its battery"),
    (Part::BatteryAlarm, "the sound of the battery"),
    (Part::Voltage, "its voltage range"),
    (Part::Local, "its open door in the house"),
    (Part::Sensors, "its sensors"),
    (Part::Alarms, "its alarms"),
    (Part::Buttons, "its buttons"),
];

impl Desk {
    pub(super) async fn watt_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        if let Todo::Restarts { device, outlets } = t {
            return self.outlets_restart(t, device, outlets, said).await;
        }
        let id = t.device();
        let (v, place) = self.his_device(id, said.is_some()).await?;
        if kind(&v).0 != "WATTBOX" {
            return Err(bad(NOT_A_WATTBOX));
        }
        self.it_answers(&v)?;
        let (n, s) = (name(&v), self.sockets(id, &place, true).await?);
        match t {
            Todo::SelfRestart { on, .. } => self.self_restart(t, id, n, place, &s, *on, said).await,
            Todo::Host { .. } | Todo::HostGone { .. } => self.host(t, id, n, place, &s, said).await,
            Todo::Rule { outlet, all, hosts, .. } => self.rule(t, id, n, place, &s, (*outlet, *all, hosts), said).await,
            Todo::Times { .. } => self.host_times(t, id, n, place, said).await,
            Todo::Timer { at, to, .. } => self.timer(t, id, n, place, &s, *at, to, said).await,
            Todo::TimerGone { at, .. } => self.timer_gone(t, id, n, place, &s, *at, said).await,
            Todo::Battery { outlet, test, .. } => self.battery(t, id, n, place, &s, *outlet, *test, said).await,
            Todo::BatteryAlarm { on, muted, .. } => {
                let mut set = json!({});
                let mut words = Vec::new();
                for (k, x, what) in [("enabled", on, "the alarm of the battery"), ("muted", muted, "the silence of that alarm")] {
                    if let Some(x) = x {
                        set[k] = json!(x);
                        words.push(format!("{what} {}", if *x { "on" } else { "off" }));
                    }
                }
                self.simple(t, id, n, place, Part::BatteryAlarm, set, format!("Switch {}", words.join(" and ")), Vec::new(), said).await
            }
            Todo::Voltage { range, .. } => {
                let word = RANGES.iter().find(|r| r.1 == *range).map_or(*range, |r| r.0);
                let warnings = vec!["Outside of its range a WattBox can take the power off its outlets. \"Wide\" and \"generator\" let more through before that.".into()];
                self.simple(t, id, n, place, Part::Voltage, json!({ "voltageRange": range }), format!("Set the voltage range to \"{word}\""), warnings, said).await
            }
            Todo::Local { on, .. } => {
                let what = if *on { "Open telnet in the house (without encryption)" } else { "Close telnet in the house" };
                let mut warnings = vec!["The WattBox starts anew for this, up to 3 minutes. Its outlets keep their power.".to_string()];
                warnings.push(if *on { "Everybody on the house's network can then talk with the WattBox without encryption.".into() } else { DRIVER.into() });
                self.simple(t, id, n, place, Part::Local, json!({ "unencryptedApi": on }), what.into(), warnings, said).await
            }
            Todo::WebPage { on, .. } => self.web_page(t, id, n, place, *on, said).await,
            Todo::Sensor { sensor, name, units, .. } => {
                let mut set = json!({});
                let mut words = Vec::new();
                if let (Some(s), Some(new)) = (sensor, name) {
                    set[format!("nameSensor{s}")] = json!(new);
                    words.push(format!("Name sensor {s} \"{new}\""));
                }
                if let Some(u) = units {
                    set["displayUnits"] = json!(u);
                    words.push(format!("Show degrees in {}", if *u == "C" { "Celsius" } else { "Fahrenheit" }));
                }
                self.simple(t, id, n, place, Part::Sensors, set, words.join(" and "), Vec::new(), said).await
            }
            Todo::Alarm { at, on, degrees, gone, .. } => self.alarm(t, id, n, place, &s, (*at, *on, *degrees, *gone), said).await,
            Todo::ButtonName { button, name, .. } => self.button(t, id, n, place, button, Some(name), said).await,
            Todo::ButtonClear { button, .. } => self.button(t, id, n, place, button, None, said).await,
            Todo::Press { button, .. } => self.press(t, id, n, place, &s, button, said).await,
            Todo::Restarts { .. } => unreachable!(),
        }
    }
    fn ask_watt(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        self.asked(&Any::Power(Box::new(t.clone())), said, name, says, warnings, typed)
    }
    async fn sockets(&self, id: &Id, place: &Place, fresh: bool) -> AreaResult<Sockets> {
        let map = self.wiring(&place.id, fresh).await;
        let (_, all) = self.read_outlets(id, fresh).await?;
        let all = all.ok_or_else(|| AreaError::unsupported("OvrC did not show the outlets of this WattBox in a way the program knows, so nothing can be changed here."))?;
        Ok(Sockets(all.into_iter().map(|o| { let on = map.on_outlet(id.as_str(), o.number); (i64::from(o.number), o.name.clone(), o.network() || on.iter().any(|x| carries(&x.kind)), on) }).collect()))
    }
    async fn piece(&self, p: Part, id: &Id) -> AreaResult<(Value, Value)> {
        let raw = self.part(p, id, true).await?;
        let body = body_of(p, &raw)?;
        Ok((raw, body))
    }
    fn whole_piece(&self, t: &Todo) -> Any {
        Any::Power(Box::new(t.clone()))
    }
    /// A piece of its own with a few plain fields.
    #[allow(clippy::too_many_arguments)]
    async fn simple(&self, t: &Todo, id: &Id, n: String, place: Place, part: Part, set: Value, what: String, warnings: Vec<String>, said: Option<String>) -> AreaResult {
        let (raw, mut body) = self.piece(part, id).await?;
        let before = body.clone();
        for (k, v) in set.as_object().into_iter().flatten() {
            body[k.as_str()] = v.clone();
        }
        if body == before {
            return same_already();
        }
        let says = format!("{what} on \"{n}\" at {place}?");
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part, raw, body, says, warnings, typed: None, done: "It is set.".into() }, said).await
    }

    // --------------------------------------------------------------- restarting by itself

    #[allow(clippy::too_many_arguments)]
    async fn self_restart(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, on: bool, said: Option<String>) -> AreaResult {
        let read = |fresh| async move { let g = self.got(&format!("outlets:{id}"), 30, fresh, Call::OutletStatus(id.clone()), Tries::Patient).await?; Ok::<_, AreaError>(is(layer(&g.v), "autoReboot")) };
        let was = read(true).await?.ok_or_else(|| AreaError::unsupported("OvrC does not say whether this WattBox restarts outlets by itself, so the program does not change it."))?;
        if was == on {
            return same_already();
        }
        let (_, hosts) = self.piece(Part::Hosts, id).await?;
        let rules = rules_in(&hosts);
        let mut warnings = Vec::new();
        let says = if on {
            let what: Vec<String> = rules.iter().map(|(o, all, names)| format!("{}, when {} not answer", s.words(&[*o]), who(*all, names))).collect();
            let touched: Vec<i64> = rules.iter().map(|r| r.0).collect();
            warnings.extend(needs(s, &touched));
            if what.is_empty() {
                warnings.push("No outlet has a rule yet, so nothing happens until one is set.".into());
            }
            format!("Let \"{n}\" at {place} restart outlets by itself? {} Type \"{n}\" to go on.", if what.is_empty() { "No outlet is set to it yet.".into() } else { format!("Then it restarts {}.", what.join("; and ")) })
        } else {
            format!("Let \"{n}\" at {place} not restart outlets by itself any more? A modem or a router that hangs then stays that way until somebody comes. Type \"{n}\" to go on.")
        };
        self.ask_watt(t, &said, &n, &says, warnings, Some(n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::SelfRestart { device: id.clone(), on })?).await?;
        let after = read(true).await.ok().flatten().map(|x| x == on);
        let says = match after {
            Some(true) if on => "It restarts outlets by itself now.",
            Some(true) => "It does not restart outlets by itself any more.",
            Some(false) => "OvrC took it, and does not show it yet. Look again before you repeat it.",
            None => "It was sent, and OvrC does not show it. Look again in a minute.",
        };
        Ok(told(&went, after, says, json!({ "device": id.as_str() })))
    }

    /// The addresses it pings: a new one, another one, or one less.
    async fn host(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, said: Option<String>) -> AreaResult {
        let (raw, body) = self.piece(Part::Hosts, id).await?;
        let most = body["sites"].as_array().map_or(0, Vec::len);
        let mut all = hosts_in(&body);
        let is_it = |s: &Value, name: &str| text(s, "name").is_some_and(|x| x.eq_ignore_ascii_case(name));
        let mut warnings = Vec::new();
        let (says, done) = match t {
            Todo::Host { name, host, protocol, .. } => {
                let old = all.iter().position(|s| is_it(s, name));
                let on = old.map(|i| numbers_in(&all[i]["outlets"])).unwrap_or_default();
                let new = json!({ "name": name, "host": host, "protocol": protocol, "outlets": on });
                if old.is_some_and(|i| all[i] == new) {
                    return same_already();
                }
                // The page lets nobody save an address that was not tried. Not again after the yes.
                if said.is_none() {
                    warnings.push(match self.pings(id, &[(host.clone(), protocol.to_string())]).await?.first().copied().flatten() {
                        Some(ms) if ms <= 10_000.0 => format!("It was tried just now: {host} answers the WattBox after {ms:.0} ms."),
                        Some(_) => format!("Careful: {host} did not answer the WattBox just now. With an address that never answers it restarts the outlets again and again."),
                        None => format!("Careful: OvrC did not say whether {host} answers the WattBox."),
                    });
                }
                let says = match old {
                    Some(i) => {
                        let was = text(&all[i], "host").unwrap_or_default();
                        warnings.extend(needs(s, &on));
                        all[i] = new;
                        format!("Let \"{n}\" at {place} ping {host} ({protocol}) as \"{name}\", and not {was} any more? It decides about {}.", s.words(&on))
                    }
                    None if all.len() >= most => return Err(AreaError::conflict(format!("This WattBox pings at most {most} addresses. Take one away first."))),
                    None => {
                        all.push(new);
                        format!("Let \"{n}\" at {place} ping {host} ({protocol}) too, as \"{name}\"? It restarts nothing until an outlet is set to it.")
                    }
                };
                (says, format!("It pings {host} now."))
            }
            Todo::HostGone { name, .. } => {
                let i = all.iter().position(|s| is_it(s, name)).ok_or_else(|| AreaError::not_found("This WattBox does not ping such an address any more."))?;
                let gone = all.remove(i);
                let on = numbers_in(&gone["outlets"]);
                if !on.is_empty() {
                    warnings.push(format!("It is one of the addresses for {}. An outlet without any address left is not restarted by itself.", s.words(&on)));
                }
                (format!("Let \"{n}\" at {place} not ping \"{}\" ({}) any more?", text(&gone, "name").unwrap_or_default(), text(&gone, "host").unwrap_or_default()), "It is off the list.".to_string())
            }
            _ => return Err(new()),
        };
        let body = hosts_body(body["operators"].clone(), all, most);
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Hosts, raw, body, says, warnings, typed: None, done }, said).await
    }

    /// When an outlet is restarted by itself.
    #[allow(clippy::too_many_arguments)]
    async fn rule(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, (outlet, all_of, names): (i64, bool, &[String]), said: Option<String>) -> AreaResult {
        if !s.has(outlet) {
            return Err(AreaError::not_found("This WattBox has no such outlet."));
        }
        let (raw, mut body) = self.piece(Part::Hosts, id).await?;
        let before = body.clone();
        let at = usize::try_from(outlet - 1).map_err(|_| new())?;
        for name in names {
            if !hosts_in(&body).iter().any(|h| text(h, "name").is_some_and(|x| x.eq_ignore_ascii_case(name))) {
                return Err(AreaError::not_found(format!("This WattBox pings nothing with the name \"{name}\". Add the address first.")));
            }
        }
        *body["operators"].get_mut(at).ok_or_else(new)? = json!(if all_of { "AND" } else { "OR" });
        for h in body["sites"].as_array_mut().ok_or_else(new)? {
            let mut on = numbers_in(&h["outlets"]);
            on.retain(|o| *o != outlet);
            if text(h, "name").is_some_and(|x| names.iter().any(|n| n.eq_ignore_ascii_case(&x))) {
                on.push(outlet);
                on.sort_unstable();
            }
            h["outlets"] = json!(on);
        }
        if body == before {
            return same_already();
        }
        let what = s.words(&[outlet]);
        let mut warnings: Vec<String> = needs(s, &[outlet]).into_iter().collect();
        let says = if names.is_empty() {
            format!("Let \"{n}\" at {place} never restart {what} by itself? Type \"{n}\" to go on.")
        } else {
            warnings.push("Never use the address of something that hangs on the same outlet as the only one: while it starts again it does not answer either.".into());
            format!("Let \"{n}\" at {place} restart {what} by itself, when {} not answer? Type \"{n}\" to go on.", who(all_of, names))
        };
        if soft(self.got(&format!("outlets:{id}"), 30, false, Call::OutletStatus(id.clone()), Tries::Once).await)?.and_then(|g| is(layer(&g.v), "autoReboot")) == Some(false) {
            warnings.push("Restarting by itself is switched off for the whole WattBox now. The rule waits until it is switched on.".into());
        }
        let typed = Some(n.clone());
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Hosts, raw, body, says, warnings, typed, done: "The rule is set.".into() }, said).await
    }

    async fn host_times(&self, t: &Todo, id: &Id, n: String, place: Place, said: Option<String>) -> AreaResult {
        let Todo::Times { wait, misses, every, tries, .. } = t else { return Err(new()) };
        let (raw, mut body) = self.piece(Part::HostTimes, id).await?;
        let before = body.clone();
        for (k, x) in [("timeoutBeforeReset", wait), ("continuousTimeouts", misses), ("pingDelay", every), ("rebootAttempts", tries)] {
            if let Some(x) = x {
                body[k] = json!(x);
            }
        }
        if body == before {
            return same_already();
        }
        let warnings = if body["rebootAttempts"] == 0 { vec!["It then tries without end: when the internet is down for a day, the outlets are restarted all day long.".into()] } else { Vec::new() };
        let says = format!("Set how \"{n}\" at {place} looks after its outlets: {}? Until now: {}. Type \"{n}\" to go on.", times_words(&body), times_words(&before));
        let typed = Some(n.clone());
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::HostTimes, raw, body, says, warnings, typed, done: "It is set.".into() }, said).await
    }

    /// How long each address takes to answer the WattBox, in milliseconds; more than 10000: it did not. `None`: OvrC did not say.
    async fn pings(&self, id: &Id, hosts: &[(String, String)]) -> AreaResult<Vec<Option<f64>>> {
        let v = soft(self.ask(Call::PingHosts { device: id.clone(), hosts: hosts.to_vec() }, Tries::Once).await.map_err(AreaError::from))?;
        let all = v.as_ref().and_then(|v| layer(v).get("responses")).and_then(Value::as_array);
        Ok((0..hosts.len()).map(|i| all.filter(|a| a.len() == hosts.len()).and_then(|a| a[i].get("responseTime")).and_then(|t| t.as_f64().or_else(|| t.as_str()?.trim().parse().ok()))).collect())
    }

    /// Do the addresses answer? Works in the house, so only when somebody asks for it.
    pub(super) async fn hosts_try(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let d = self.details(&id, false).await?;
        if kind(&d.v).0 != "WATTBOX" {
            return Err(bad(NOT_A_WATTBOX));
        }
        let (_, body) = self.piece(Part::Hosts, &id).await?;
        let all = hosts_in(&body);
        if all.is_empty() {
            return Ok(json!({ "at": now(), "hosts": [], "says": "It pings nothing yet." }));
        }
        let asked: Vec<(String, String)> = all.iter().map(|h| (text(h, "host").unwrap_or_default(), text(h, "protocol").unwrap_or_default())).collect();
        let got = self.pings(&id, &asked).await?;
        let rows: Vec<Value> = all.iter().zip(&got).map(|(h, ms)| json!({ "name": text(h, "name"), "host": text(h, "host"), "answers": ms.map(|m| m <= 10_000.0), "ms": ms.filter(|m| *m <= 10_000.0) })).collect();
        let dead = got.iter().filter(|m| m.is_some_and(|m| m > 10_000.0)).count();
        let says = if got.iter().any(Option::is_none) { "OvrC did not say for all of them whether they answer.".to_string() } else if dead == 0 { "All of them answer.".into() } else { format!("{dead} of {} did not answer.", got.len()) };
        Ok(json!({ "at": now(), "hosts": rows, "says": says }))
    }

    // --------------------------------------------------------------- by the clock

    /// The date where the WattBox is, `2026/01/31`.
    async fn its_day(&self, id: &Id) -> AreaResult<Option<String>> {
        let g = soft(self.got(&format!("clock:{id}"), 60, false, Call::Clock(id.clone()), Tries::Once).await)?;
        Ok(g.and_then(|g| { let c = layer(&g.v); [text(c, "dateTime"), text(c, "currentTime")].into_iter().flatten().find_map(|s| a_date(s.get(..10)?).ok()) }))
    }

    #[allow(clippy::too_many_arguments)]
    async fn timer(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, at: Option<usize>, to: &Timer, said: Option<String>) -> AreaResult {
        let (raw, mut body) = self.piece(Part::Timers, id).await?;
        let all = body["schedules"].as_array_mut().ok_or_else(new)?;
        let old = match at {
            Some(i) => Some(all.get(i - 1).cloned().ok_or_else(|| AreaError::not_found("This WattBox has no such timer any more. Look again."))?),
            None if all.len() >= TIMERS => return Err(AreaError::conflict(format!("A WattBox has at most {TIMERS} timers. Take one away first."))),
            None => None,
        };
        let mut r = old.clone().unwrap_or_else(|| json!({ "enabled": true }));
        let day = self.its_day(id).await?;
        for (k, v) in [("name", to.name.as_ref().map(|x| json!(x))), ("action", to.action.map(|x| json!(x))), ("targets", to.outlets.as_ref().map(|x| json!(x))), ("time", to.time.as_ref().map(|x| json!(x))), ("enabled", to.on.map(|x| json!(x)))] {
            if let Some(v) = v {
                r[k] = v;
            }
        }
        if let Some(d) = &to.days {
            (r["recurring"], r["days"]) = (json!(true), json!(d));
            // The page sends the day it was made along.
            if text(&r, "date").is_none() {
                r["date"] = json!(day.clone().ok_or_else(|| AreaError::conflict("OvrC does not say what day it is for this WattBox. Set its time zone first."))?);
            }
        }
        if let Some(d) = &to.date {
            (r["recurring"], r["days"], r["date"]) = (json!(false), json!([]), json!(d));
        }
        if let (false, Some(d), Some(today)) = (is(&r, "recurring") == Some(true), text(&r, "date"), &day) {
            if d < *today && r["enabled"] == true {
                return Err(bad(format!("That day is over: for the WattBox it is {} now.", today.replace('/', "-"))));
            }
        }
        if old.as_ref() == Some(&r) {
            return same_already();
        }
        let on = numbers_in(&r["targets"]);
        if let Some(o) = on.iter().find(|o| !s.has(**o)) {
            return Err(AreaError::not_found(format!("This WattBox has no outlet {o}.")));
        }
        let (label, action) = (text(&r, "name").unwrap_or_default(), text(&r, "action").unwrap_or_default());
        let words = format!("{} it {} {}", when(&r), does(&action), s.words(&on));
        let mut warnings = Vec::new();
        for (i, other) in all.iter().enumerate() {
            if at != Some(i + 1) && r["enabled"] == true && is(other, "enabled") == Some(true) && meets(&r, other) {
                warnings.push(format!("\"{}\" runs at the same time. OvrC may say no to that.", text(other, "name").unwrap_or_default()));
            }
        }
        warnings.push("The time is the clock of the WattBox. A timer also runs when somebody switched the outlet by hand before.".into());
        if action != "TURN_ON" {
            warnings.extend(needs(s, &on));
        }
        if action == "TURN_OFF" && !all.iter().any(|x| text(x, "action").as_deref() == Some("TURN_ON") && on.iter().all(|o| numbers_in(&x["targets"]).contains(o))) {
            warnings.push("No timer switches them on again.".into());
        }
        let says = match (&old, to) {
            (None, _) => format!("Make the timer \"{label}\" on \"{n}\" at {place}: {words}? Type \"{n}\" to go on."),
            (Some(o), Timer { name: None, action: None, outlets: None, time: None, days: None, date: None, on: Some(x) }) => format!("Switch the timer \"{}\" on \"{n}\" at {place} {}? {words}. Type \"{n}\" to go on.", text(o, "name").unwrap_or_default(), if *x { "on" } else { "off" }),
            (Some(o), _) => format!("Change the timer \"{}\" on \"{n}\" at {place}? From now on \"{label}\": {words}. Until now: {} it {} {}. Type \"{n}\" to go on.", text(o, "name").unwrap_or_default(), when(o), does(&text(o, "action").unwrap_or_default()), s.words(&numbers_in(&o["targets"]))),
        };
        match at {
            Some(i) => all[i - 1] = r,
            None => all.push(r),
        }
        let typed = Some(n.clone());
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Timers, raw, body, says, warnings, typed, done: "The timer is set.".into() }, said).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn timer_gone(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, at: usize, said: Option<String>) -> AreaResult {
        let (raw, mut body) = self.piece(Part::Timers, id).await?;
        let all = body["schedules"].as_array_mut().ok_or_else(new)?;
        if at > all.len() {
            return Err(AreaError::not_found("This WattBox has no such timer any more. Look again."));
        }
        let r = all.remove(at - 1);
        let says = format!("Take the timer \"{}\" off \"{n}\" at {place}? Until now: {} it {} {}. Type \"{n}\" to go on.", text(&r, "name").unwrap_or_default(), when(&r), does(&text(&r, "action").unwrap_or_default()), s.words(&numbers_in(&r["targets"])));
        let typed = Some(n.clone());
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Timers, raw, body, says, warnings: Vec::new(), typed, done: "The timer is gone.".into() }, said).await
    }

    // --------------------------------------------------------------- battery, alarms, buttons

    #[allow(clippy::too_many_arguments)]
    async fn battery(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, outlet: Option<(i64, &'static str)>, test: Option<bool>, said: Option<String>) -> AreaResult {
        let (raw, mut body) = self.piece(Part::Battery, id).await?;
        let before = body.clone();
        let mut warnings = Vec::new();
        let says = if let Some((o, at)) = outlet {
            let row = body["outlets"].as_array_mut().ok_or_else(new)?.iter_mut().find(|r| number(r, "number") == Some(o)).ok_or_else(|| AreaError::not_found("The battery of this WattBox knows no such outlet."))?;
            row["disconnectOption"] = json!(at);
            if at.ends_with('%') {
                warnings.extend(needs(s, &[o]));
            }
            match at {
                "NEVER" => format!("Keep {} of \"{n}\" at {place} on until the battery is empty?", s.words(&[o])),
                "DISABLED" => format!("Give {} of \"{n}\" at {place} no rule for the battery (OvrC calls it \"None\")?", s.words(&[o])),
                at => format!("Switch {} of \"{n}\" at {place} off by itself when the battery is down to {at}? What stays on lasts longer that way.", s.words(&[o])),
            }
        } else {
            let on = test == Some(true);
            body["batteryHealthTest"] = json!(on);
            format!("Let \"{n}\" at {place} {} its battery by itself?", if on { "test" } else { "not test" })
        };
        if body == before {
            return same_already();
        }
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Battery, raw, body, says, warnings, typed: None, done: "It is set.".into() }, said).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn alarm(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, (at, on, warm, gone): (usize, Option<bool>, Option<f64>, bool), said: Option<String>) -> AreaResult {
        let (raw, mut body) = self.piece(Part::Alarms, id).await?;
        let all = body["alarms"].as_array_mut().ok_or_else(new)?;
        let old = all.get(at - 1).cloned().ok_or_else(|| AreaError::not_found("This WattBox has no such alarm any more. Look again."))?;
        let (does, touched) = alarm_does(&old);
        let label = text(&old, "name").unwrap_or_else(|| format!("alarm {at}"));
        let what = if gone {
            all.remove(at - 1);
            format!("Take the alarm \"{label}\" off \"{n}\" at {place}?")
        } else if let Some(d) = warm {
            let was = degrees(&old, "threshold").ok_or_else(new)?;
            all[at - 1]["threshold"] = json!((d * 10.0).round() as i64);
            format!("Let the alarm \"{label}\" of \"{n}\" at {place} go off at {d:.1} °C, and not at {was:.1} °C?")
        } else {
            let on = on.ok_or_else(new)?;
            is(&old, "enabled").ok_or_else(new)?;
            all[at - 1]["enabled"] = json!(on);
            format!("Switch the alarm \"{label}\" of \"{n}\" at {place} {}?", if on { "on" } else { "off" })
        };
        if all.get(at - 1) == Some(&old) && !gone {
            return same_already();
        }
        let warnings = needs(s, &touched).into_iter().collect();
        let says = format!("{what} What it does: {does}. Type \"{n}\" to go on.").replace("..", ".");
        let typed = Some(n.clone());
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Alarms, raw, body, says, warnings, typed, done: "The alarm is changed.".into() }, said).await
    }

    /// Another name for a button, or without one: it does nothing any more.
    #[allow(clippy::too_many_arguments)]
    async fn button(&self, t: &Todo, id: &Id, n: String, place: Place, button: &str, to: Option<&String>, said: Option<String>) -> AreaResult {
        let (raw, mut body) = self.piece(Part::Buttons, id).await?;
        let others = body["attachedDevices"].as_array().into_iter().flatten().filter(|d| text(d, "deviceId").as_deref() != Some(id.as_str())).count();
        let b = body["buttons"].as_array_mut().ok_or_else(new)?.iter_mut().find(|b| text(b, "button").as_deref() == Some(button)).ok_or_else(|| AreaError::not_found("This WattBox has no such button."))?;
        let was = text(b, "name").or_else(|| text(b, "defaultName")).unwrap_or_else(|| button.into());
        let does = button_does(b).map_or("something the program cannot read".into(), |d| d.0);
        let (says, typed, done) = match to {
            Some(new) if text(b, "name").as_ref() == Some(new) => return same_already(),
            Some(new) => {
                b["name"] = json!(new);
                (format!("Name the button \"{was}\" of \"{n}\" at {place} \"{new}\"? What it does stays: {does}."), None, format!("The button is \"{new}\" now."))
            }
            None => {
                *b = json!({ "button": button, "name": "", "actionType": "none", "outletsPerAction": [], "image": "none", "enabled": false, "defaultName": b.get("defaultName").cloned().unwrap_or(Value::Null) });
                (format!("Let the button \"{was}\" of \"{n}\" at {place} do nothing any more? Until now: {does}. Type \"{n}\" to go on."), Some(n.clone()), "The button does nothing any more.".into())
            }
        };
        let warnings = if others > 0 { vec![format!("The buttons go to {others} more WattBox{} that OvrC joined with this one.", if others == 1 { "" } else { "es" })] } else { Vec::new() };
        self.send_whole(&self.whole_piece(t), at_of(id, n, place), Piece { part: Part::Buttons, raw, body, says, warnings, typed, done }, said).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn press(&self, t: &Todo, id: &Id, n: String, place: Place, s: &Sockets, button: &str, said: Option<String>) -> AreaResult {
        let (_, body) = self.piece(Part::Buttons, id).await?;
        let b = body["buttons"].as_array().into_iter().flatten().find(|b| text(b, "button").as_deref() == Some(button)).cloned().ok_or_else(|| AreaError::not_found("This WattBox has no such button."))?;
        if text(&b, "actionType").as_deref() == Some("none") {
            return Err(AreaError::conflict("Nothing is set for this button, so there is nothing to press."));
        }
        let label = text(&b, "name").or_else(|| text(&b, "defaultName")).unwrap_or_else(|| button.into());
        let (what, warnings) = match button_does(&b) {
            Some((w, on)) => (format!("It does this now: {w}."), needs(s, &on).into_iter().collect()),
            None => ("The program cannot read what it does. It may take the power off the network of the house.".to_string(), Vec::new()),
        };
        let says = format!("Press the button \"{label}\" of \"{n}\" at {place}? {what} Type \"{label}\" to go on.");
        self.ask_watt(t, &said, &label, &says, warnings, Some(label.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Press { device: id.clone(), button: button.into() })?).await?;
        self.stale(&[&format!("outlets:{id}"), &format!("detail:{id}")]);
        let no = went.answer().get("devicesResponse").and_then(Value::as_array).into_iter().flatten().any(|d| text(d, "error").is_some());
        let says = if no { "OvrC says it did not work on every WattBox. Look at the outlets." } else { "It is pressed. Look at the outlets: only they show what happened." };
        Ok(told(&went, no.then_some(false), says, json!({ "device": id.as_str() })))
    }

    async fn web_page(&self, t: &Todo, id: &Id, n: String, place: Place, on: bool, said: Option<String>) -> AreaResult {
        let says = if on { format!("Switch the own web page of \"{n}\" at {place} on, for everybody on the house's network who knows its password?") } else { format!("Switch the own web page of \"{n}\" at {place} off? Then it is only reached through OvrC.") };
        let warnings = if on { Vec::new() } else { vec![DRIVER.into()] };
        self.ask_watt(t, &said, &n, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::WebPage { device: id.clone(), on })?).await?;
        self.stale(&[&format!("detail:{id}")]);
        Ok(told(&went, None, "It was sent. OvrC has no answer that shows whether the page is on: open it in the house to see.", json!({ "device": id.as_str() })))
    }

    // --------------------------------------------------------------- several outlets, one after the other

    /// "Restart all" of OvrC cuts the whole rack at once. This one goes outlet by outlet, and never the way to the house.
    async fn outlets_restart(&self, t: &Todo, id: &Id, all: &[u32], said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        if kind(&v).0 != "WATTBOX" {
            return Err(bad("Only a WattBox has outlets."));
        }
        self.it_answers(&v)?;
        let (n, s) = (name(&v), self.sockets(id, &place, true).await?);
        let (_, list) = self.read_outlets(id, true).await?;
        let list = list.ok_or_else(new)?;
        let nums: Vec<i64> = all.iter().map(|n| i64::from(*n)).collect();
        if let Some(o) = nums.iter().find(|o| !s.has(**o)) {
            return Err(AreaError::not_found(format!("This WattBox has no outlet {o}.")));
        }
        let way = s.network(&nums);
        if !way.is_empty() {
            return Err(for_a_person(format!("{} looks like the way to this house. Leave it out, and restart it alone.", s.words(&way))));
        }
        if let Some((o, why)) = list.iter().filter(|o| all.contains(&o.number)).find_map(|o| Some((o.number, o.why_not_restart(&v)?))) {
            return Err(AreaError::conflict(format!("Outlet {o} cannot be restarted: {why}")));
        }
        let says = format!("Restart these outlets of \"{n}\" at {place}, one after the other? {}. Each loses its power for a moment and comes on again.", s.words(&nums));
        self.ask_watt(t, &said, &n, &says, Vec::new(), None)?;
        let _busy = self.begin(id.as_str())?;
        let (mut sent, mut trouble) = (Vec::new(), None);
        for o in all {
            let call = Call::Outlet { device: id.clone(), outlet: *o, to: Switch::Restart };
            self.ctx.before_change(&format!("OvrC {}", call.line().target), &format!("deviceId={id} outlet={o}"))?;
            if let Err(e) = self.ask(call, Tries::Once).await {
                trouble = Some((*o, crate::power::unclear(e)));
                break;
            }
            sent.push(*o);
            sleep(Duration::from_secs(3)).await;
        }
        self.stale(&[&format!("outlets:{id}"), &format!("outlet-names:{id}")]);
        // Done: all that were sent are on again.
        let started = Instant::now();
        let back = loop {
            let l = self.read_outlets(id, true).await.ok().and_then(|x| x.1);
            let on = l.map(|l| sent.iter().all(|o| l.iter().any(|x| x.number == *o && x.on)));
            if on == Some(true) || started.elapsed() >= Duration::from_secs(20) {
                break on;
            }
            sleep(Duration::from_secs(2)).await;
        };
        let says = match (&trouble, back) {
            (Some((o, e)), _) => format!("It stopped at outlet {o}: {} {} of {} were restarted. The rest was not touched.", e.message, sent.len(), all.len()),
            (None, Some(true)) => "They were restarted, and all of them are on again.".into(),
            (None, _) => "They were sent. Not all of them show as on yet: look again.".into(),
        };
        Ok(json!({ "sent": !sent.is_empty() || trouble.is_some(), "done": if trouble.is_some() { Some(false) } else { back }, "outlets": sent, "says": says }))
    }

    // --------------------------------------------------------------- the reads

    /// Everything of a WattBox beside its outlets, on one page. What OvrC does not show for this model stands in `missing`.
    pub(super) async fn watt_care(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let again = a.bool_or("again", false)?;
        let d = self.details(&id, again).await?;
        if kind(&d.v).0 != "WATTBOX" {
            return Err(bad(NOT_A_WATTBOX));
        }
        let place = self.place_of(&d.v).await?;
        let ups = is(&d.v, "hasUps");
        let status = soft(self.got(&format!("outlets:{id}"), 30, again, Call::OutletStatus(id.clone()), Tries::Patient).await)?;
        let s = soft(self.sockets(&id, &place, false).await)?.unwrap_or_else(|| Sockets(Vec::new()));
        let (mut read, mut missing): (Vec<(Part, Value, Value)>, Vec<&str>) = (Vec::new(), Vec::new());
        for (p, word) in ALL {
            if matches!(p, Part::Battery | Part::BatteryAlarm) && ups != Some(true) {
                continue;
            }
            match soft(self.part(p, &id, again).await)? {
                Some(raw) => match body_of(p, &raw) {
                    Ok(b) => read.push((p, b, layer(&raw).clone())),
                    Err(_) => missing.push(word),
                },
                None => missing.push(word),
            }
        }
        let body = |p: Part| read.iter().find(|r| r.0 == p).map(|r| &r.1);
        let hosts = body(Part::Hosts);
        let rules = hosts.map(rules_in).unwrap_or_default();
        let battery = body(Part::Battery);
        let outlets: Vec<Value> = s.0.iter().map(|(n, name, net, on)| {
            let rule = rules.iter().find(|r| r.0 == *n);
            let at = battery.and_then(|b| b["outlets"].as_array()?.iter().find(|o| number(o, "number") == Some(*n)).and_then(|o| text(o, "disconnectOption"))).map(|o| BATTERY.iter().find(|x| x.1 == o).map_or(o.clone(), |x| x.0.into()));
            json!({ "outlet": n, "name": name, "network": net, "plugged": On::told(on), "when": rule.map_or("never", |r| if r.1 { "all" } else { "any" }), "hosts": rule.map(|r| r.2.clone()).unwrap_or_default(), "battery": at,
                "rule": rule.map_or_else(|| "Never by itself.".into(), |r| format!("When {} not answer.", who(r.1, &r.2))) })
        }).collect();
        let timers: Option<Vec<Value>> = body(Part::Timers).map(|b| b["schedules"].as_array().into_iter().flatten().enumerate().map(|(i, t)| {
            let (on, action) = (numbers_in(&t["targets"]), text(t, "action").unwrap_or_default());
            json!({ "timer": i + 1, "name": text(t, "name"), "do": ACTIONS.iter().find(|x| x.1 == action).map(|x| x.0), "outlets": on, "time": text(t, "time"), "days": if is(t, "recurring") == Some(true) { numbers_in(&t["days"]) } else { Vec::new() }, "date": if is(t, "recurring") == Some(true) { None } else { text(t, "date").map(|d| d.replace('/', "-")) }, "on": is(t, "enabled"), "says": format!("{} it {} {}", when(t), does(&action), s.words(&on)), "network": action != "TURN_ON" && !s.network(&on).is_empty() })
        }).collect());
        let sensors = read.iter().find(|r| r.0 == Part::Sensors).map(|r| json!({ "units": text(&r.2, "displayUnits"), "list": (1..=2).map(|i| json!({ "sensor": i, "name": text(&r.2, &format!("nameSensor{i}")), "celsius": degrees(&r.2, &format!("sensor{i}")) })).collect::<Vec<_>>() }));
        let alarms: Option<Vec<Value>> = body(Part::Alarms).map(|b| b["alarms"].as_array().into_iter().flatten().enumerate().map(|(i, x)| {
            let (does, on) = alarm_does(x);
            json!({ "alarm": i + 1, "name": text(x, "name"), "sensor": text(x, "sensor"), "type": text(x, "type"), "celsius": degrees(x, "threshold"), "on": is(x, "enabled"), "does": does, "network": !s.network(&on).is_empty() })
        }).collect());
        let buttons: Option<Vec<Value>> = body(Part::Buttons).map(|b| b["buttons"].as_array().into_iter().flatten().map(|x| {
            let d = button_does(x);
            json!({ "button": text(x, "button"), "name": text(x, "name").or_else(|| text(x, "defaultName")), "does": d.as_ref().map(|d| d.0.clone()), "set": text(x, "actionType").as_deref() != Some("none"), "network": d.is_none_or(|d| !s.network(&d.1).is_empty()) })
        }).collect());
        let kept: Vec<&str> = ALL.iter().map(|p| key(p.0)).filter(|k| self.has_kept(k, &id)).collect();
        let clock = self.its_day(&id).await?;
        let says = if read.is_empty() { "OvrC shows none of these settings for this WattBox. Its own web page may have them.".to_string() } else if missing.is_empty() { "What this WattBox does by itself, as OvrC reads it from it.".into() } else { format!("OvrC does not show {} for this WattBox.", missing.join(", ")) };
        Ok(json!({
            "at": now(), "device": { "id": id.as_str(), "name": name(&d.v), "place": place.to_string(), "location": place.id }, "known": !read.is_empty(), "missing": missing, "says": says,
            "outlets": outlets, "self_restart": status.as_ref().and_then(|g| is(layer(&g.v), "autoReboot")),
            "hosts": hosts.map(|b| hosts_in(b).iter().map(|h| json!({ "name": text(h, "name"), "host": text(h, "host"), "protocol": text(h, "protocol"), "outlets": h["outlets"] })).collect::<Vec<_>>()),
            "hosts_most": hosts.and_then(|b| b["sites"].as_array().map(Vec::len)),
            "times": body(Part::HostTimes).map(|b| json!({ "wait": b["timeoutBeforeReset"], "misses": b["continuousTimeouts"], "every": b["pingDelay"], "tries": b["rebootAttempts"], "says": times_words(b) })),
            "timers": timers, "timers_most": TIMERS, "today": clock.map(|d| d.replace('/', "-")),
            "battery": battery.map(|b| json!({ "test": b["batteryHealthTest"], "alarm": body(Part::BatteryAlarm).map(|x| json!({ "on": x["enabled"], "muted": x["muted"] })) })), "has_battery": ups,
            "voltage": body(Part::Voltage).and_then(|b| text(b, "voltageRange")).map(|v| RANGES.iter().find(|r| r.1 == v).map_or(v.clone(), |r| r.0.into())),
            "telnet": body(Part::Local).map(|b| b["unencryptedApi"].clone()),
            "sensors": sensors, "alarms": alarms, "buttons": buttons, "can_go_back": kept,
        }))
    }

    /// Everything in a house that gives power and can be switched through OvrC: the outlets of its WattBoxes and the ports of its
    /// switches and routers. One list, whatever the box is.
    pub(super) async fn sockets_of_house(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let again = a.bool_or("again", false)?;
        let place = self.place(&l).await?;
        let gear = self.device_rows(&l, again).await?;
        let (mut out, mut silent) = (Vec::new(), Vec::new());
        for d in rows(&gear.v, &["items"])?.iter().filter(|d| crate::house::mine(d)) {
            let (k, n) = (kind(d).0, name(d));
            let Some(id) = text(d, "deviceId") else { continue };
            let args = Args::new(json!({ "device": id, "again": again }));
            let got = match k.as_str() {
                "WATTBOX" => soft(self.outlets(&args).await)?.filter(|v| v["known"] == true).map(|v| v["outlets"].as_array().into_iter().flatten().map(|o| {
                    let net = o["network"] == true;
                    json!({ "device": id, "device_name": n, "kind": "outlet", "at": o["outlet"], "name": o["name"].as_str().map_or_else(|| format!("Outlet {}", o["outlet"]), str::to_string), "named": o["name"].is_string(), "on": o["on"], "watts": o["watts"], "plugged": o["plugged"], "network": net, "why_network": net.then_some("the house needs it to stay online"), "can_switch": o["can_switch"], "why_not": o["why_not"], "can_restart": o["can_restart"], "why_not_restart": o["why_not_restart"], "by_name": net })
                }).collect::<Vec<_>>()),
                "SWITCH" | "ROUTER_HUB" | "ROUTER" => soft(self.ports(&args).await)?.filter(|v| v["known"] == true).map(|v| v["ports"].as_array().into_iter().flatten().filter(|p| p["can_restart"] == true || p["can_power"] == true).map(|p| {
                    json!({ "device": id, "device_name": n, "kind": "port", "at": p["port"], "name": p["label"], "named": p["name"].is_string(), "on": p["powered"], "watts": p["watts"], "plugged": p["on"], "network": p["network"], "why_network": p["why_network"], "can_switch": p["can_power"], "why_not": if p["can_power"] == true { Value::Null } else { json!("OvrC does not show how this port gives its power.") }, "can_restart": p["can_restart"], "why_not_restart": if p["can_restart"] == true { Value::Null } else { json!("Its power is off, so there is nothing to restart.") }, "by_name": p["restart_by_name"] })
                }).collect::<Vec<_>>()),
                _ => continue,
            };
            match got {
                Some(l) => out.extend(l),
                None => silent.push(json!({ "device": id, "name": n, "why": "OvrC did not show its outlets or ports now." })),
            }
        }
        let boxes = out.iter().filter(|s| s["kind"] == "outlet").count();
        let says = if out.is_empty() { "OvrC has nothing in this house that gives power and can be switched: no WattBox, and no switch of its own with powered ports. Outlets of other makes are under Network > Tools > Power outlets.".to_string() } else { format!("{boxes} outlets and {} powered ports. Outlets of other makes are under Network > Tools > Power outlets.", out.len() - boxes) };
        Ok(json!({ "at": now(), "location": { "id": place.id, "name": place.name }, "sockets": out, "silent": silent, "says": says }))
    }
}

const DRIVER: &str = "A driver in the Control4 project that talks with the WattBox directly can stop working. Look in the project first how it is connected.";

fn same_already() -> AreaResult {
    Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }))
}
/// "all of these do: A, B" for a sentence that goes on with "not answer".
fn who(all: bool, names: &[String]) -> String {
    match names {
        [one] => format!("\"{one}\" does"),
        more => format!("{} {} do", if all { "all of" } else { "any of" }, more.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ")),
    }
}
/// Outlet, all or any, and the names of the addresses. Only outlets that have one.
fn rules_in(body: &Value) -> Vec<(i64, bool, Vec<String>)> {
    let hosts = hosts_in(body);
    body["operators"].as_array().into_iter().flatten().enumerate().filter_map(|(i, o)| {
        let n = i as i64 + 1;
        let names: Vec<String> = hosts.iter().filter(|h| numbers_in(&h["outlets"]).contains(&n)).filter_map(|h| text(h, "name")).collect();
        (!names.is_empty()).then(|| (n, o == "AND", names))
    }).collect()
}
fn times_words(b: &Value) -> String {
    let n = |k: &str| number(b, k).unwrap_or(0);
    let many = |n: i64, w: &str| if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") };
    format!("it pings every {}, waits {} for the answer, and restarts after {} without one, {}", many(n("pingDelay"), "minute"), many(n("timeoutBeforeReset"), "second"), many(n("continuousTimeouts"), "time"), if n("rebootAttempts") == 0 { "without end".into() } else { format!("at most {}", many(n("rebootAttempts"), "time")) })
}
