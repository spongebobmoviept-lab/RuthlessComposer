//! The event recorder behind the live event monitor.
//!
//! The program gets Director events as they come. This recorder keeps the last few thousand
//! in memory as well, so the monitor is not empty when it is opened, and so an AI can read
//! what happened. It starts on the first call to any op of this area and only listens: it
//! never sends anything to the Director.
//!
//! Two kinds are also kept apart, because people look for them: what drivers print
//! ([`Line`]) and variables that changed, with the value before ([`Change`]).

use c4_ctx::c4_core::{redact, Event};
use c4_ctx::{AreaError, json, AreaResult, Args, Ctx, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

const KEEP: usize = 4000;
/// The JSON of one event is cut to this many characters in the buffer.
const DATA_LIMIT: usize = 16 * 1024;

#[derive(Debug, Clone)]
struct Recorded {
    seq: u64,
    ts: u64,
    name: String,
    device_id: Option<i64>,
    data: Value,
    bytes: usize,
}

#[derive(Default)]
struct Buffer {
    /// When the recorder started.
    began: u64,
    next_seq: u64,
    events: VecDeque<Recorded>,
    counts: std::collections::BTreeMap<String, u64>,
    dropped: u64,
    lines: VecDeque<Line>,
    refused: VecDeque<(u64, i64)>,
    changes: VecDeque<Change>,
    values: HashMap<(i64, i64), String>,
}

/// One line a driver printed.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Line {
    pub seq: u64,
    pub ts: u64,
    pub device_id: i64,
    pub text: String,
}

/// One variable that changed.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Change {
    pub seq: u64,
    pub ts: u64,
    pub device_id: i64,
    pub variable_id: i64,
    /// Unknown the first time a variable changes, unless the values were read before.
    pub old: Option<String>,
    pub value: String,
}

/// What a driver printed, when this event is that. A driver's output comes as `OnDataToUI` with
/// `<devicecommand><command>LUA_OUTPUT</command>` and one parameter `Text` (seen on the wire in
/// `protocol/captures/lab-local-connect-2026-12-22.tlslog`).
pub fn printed(ev: &Event) -> Option<String> {
    if ev.name != "OnDataToUI" {
        return None;
    }
    let cmd = ev.param("data")?.child("devicecommand")?;
    if cmd.child_text("command").map(str::trim) != Some("LUA_OUTPUT") {
        return None;
    }
    let p = cmd.iter("param").find(|p| p.child_text("name").map(str::trim) == Some("Text"))?;
    Some(redact::text(p.child("value")?.text_content().trim_end()))
}

/// True when a driver just said that Lua may not be run in it. It answers `LUA_COMMANDS` with
/// `UPDATE_STATUS { Name: "Allow Execute", Value: "false" }` then (seen on the lab, 2026-12-23).
pub fn refuses_lua(ev: &Event) -> bool {
    let Some(cmd) = ev.param("data").and_then(|d| d.child("devicecommand")) else { return false };
    let get = |n: &str| cmd.iter("param").find(|p| p.child_text("name").map(str::trim) == Some(n)).and_then(|p| p.child("value")).map(|v| v.text_content().trim().to_string());
    cmd.child_text("command").map(str::trim) == Some("UPDATE_STATUS") && get("Name").as_deref() == Some("Allow Execute") && get("Value").is_some_and(|v| v.eq_ignore_ascii_case("false"))
}

/// True when this device refused Lua after `since`.
pub fn refused_after(since: u64, device: i64) -> bool {
    buffer().lock().unwrap().refused.iter().any(|(s, d)| *s > since && *d == device)
}

/// The number of the newest event.
pub fn last_seq() -> u64 {
    buffer().lock().unwrap().next_seq.saturating_sub(1)
}

/// Lines a device printed after `since`.
pub fn lines_after(since: u64, device: Option<i64>) -> Vec<Line> {
    let b = buffer().lock().unwrap();
    b.lines.iter().filter(|l| l.seq > since && device.is_none_or(|d| d == l.device_id)).cloned().collect()
}

/// Remember values that were just read, so the next change can say what was there before.
pub fn remember(values: impl Iterator<Item = ((i64, i64), String)>) {
    buffer().lock().unwrap().values.extend(values);
}

/// `variable_log`: variables that changed since the program started listening, newest last.
pub fn changes(args: &Args) -> AreaResult {
    let since = args.i64_or("since", 0)?.max(0) as u64;
    let limit = args.i64_or("limit", 500)?.clamp(1, KEEP as i64) as usize;
    let (device, variable) = (args.opt_i64("device_id")?, args.opt_i64("variable_id")?);
    let b = buffer().lock().unwrap();
    let mut out: Vec<&Change> = b
        .changes
        .iter()
        .filter(|c| c.seq > since && device.is_none_or(|d| d == c.device_id) && variable.is_none_or(|v| v == c.variable_id))
        .collect();
    out.drain(..out.len().saturating_sub(limit));
    Ok(json!({ "changes": out, "last_seq": b.next_seq.saturating_sub(1) }))
}

fn buffer() -> &'static Mutex<Buffer> {
    static CELL: OnceLock<Mutex<Buffer>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(Buffer { next_seq: 1, ..Buffer::default() }))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Who is signed in is nobody's business in a list that is shown, saved and pictured. The controller names every
/// connection "<program>_<the account's mail address>_<the computer>" (`OnConnectionAuthorized`, seen on OS 4.3.0):
/// the program stays, the person and the computer go. Mail addresses anywhere else in an event go too.
fn without_people(event: &str, v: &mut Value) {
    fn walk(v: &mut Value, key: &str, sign_in: bool) {
        match v {
            Value::String(s) => {
                // Only where a connection is told: a device may be called "Pool @ back".
                if sign_in && key == "name" && s.contains('@') {
                    // The whole name says who it is, also where the program is another one than Composer.
                    let program = s.split('_').next().filter(|p| !p.contains('@') && p.len() < s.len()).unwrap_or("");
                    *s = if program.is_empty() { redact::HIDDEN.to_string() } else { format!("{program}, signed in as {}", redact::HIDDEN) };
                } else if s.contains('@') {
                    *s = redact::people(s);
                }
            }
            Value::Array(l) => l.iter_mut().for_each(|x| walk(x, key, sign_in)),
            Value::Object(o) => o.iter_mut().for_each(|(k, x)| walk(x, k, sign_in)),
            _ => {}
        }
    }
    walk(v, "", event.contains("Connection"));
}

fn record(ev: &Event) {
    let bytes = ev.raw.len();
    let line = printed(ev).map(|l| redact::people(&l));
    let refused = refuses_lua(ev);
    // Drivers send their settings to the screen too, passwords among them.
    let mut data = if bytes > DATA_LIMIT { Value::Null } else { redact::json(&ev.to_json()) };
    if bytes > DATA_LIMIT {
        data = json!({ "truncated": true, "bytes": bytes, "start": redact::text(&ev.raw.chars().take(2000).collect::<String>()) });
    }
    without_people(&ev.name, &mut data);
    crate::account::without_code(&mut data);
    let mut b = buffer().lock().unwrap();
    *b.counts.entry(ev.name.clone()).or_insert(0) += 1;
    let seq = b.next_seq;
    b.next_seq += 1;
    let ts = now_ms();
    if let Some(text) = line {
        b.lines.push_back(Line { seq, ts, device_id: ev.device_id().unwrap_or(0), text });
        if b.lines.len() > KEEP {
            b.lines.pop_front();
        }
    }
    if refused {
        b.refused.push_back((seq, ev.device_id().unwrap_or(0)));
        if b.refused.len() > 100 {
            b.refused.pop_front();
        }
    }
    if ev.name == "OnVariableChanged" {
        if let (Some(device_id), Some(variable_id)) = (ev.device_id(), ev.param_i64("idvariable")) {
            let value = redact::text(ev.param("value").map(|v| v.text_content()).unwrap_or_default().trim());
            let old = b.values.insert((device_id, variable_id), value.clone());
            b.changes.push_back(Change { seq, ts, device_id, variable_id, old, value });
            if b.changes.len() > KEEP {
                b.changes.pop_front();
            }
        }
    }
    b.events.push_back(Recorded {
        seq,
        ts,
        name: ev.name.clone(),
        device_id: ev.device_id(),
        data,
        bytes,
    });
    while b.events.len() > KEEP {
        b.events.pop_front();
        b.dropped += 1;
    }
}

/// Start the recorder once. Safe to call on every op.
pub fn ensure_started(ctx: &Ctx) {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let mut rx = ctx.events();
    buffer().lock().unwrap().began = now_ms();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => record(&ev),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    buffer().lock().unwrap().dropped += n;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// `events_recent`: what the recorder holds, newest last.
///
/// `since`: only events with a sequence number above this (the reply's `last_seq` is the
/// value to pass next time). `name`: only this event name (a `*` at the end matches a
/// prefix, `OnZigbee*`). `device_id`: only events about this device. `limit`: at most this
/// many, the newest (default 500).
pub fn recent(args: &Args) -> AreaResult {
    let since = args.i64_or("since", 0)?.max(0) as u64;
    let limit = args.i64_or("limit", 500)?.clamp(1, KEEP as i64) as usize;
    let name = args.opt_str("name")?.map(str::to_string);
    let device = args.opt_i64("device_id")?;
    let skip_alive = args.bool_or("skip_alive", false)?;
    let b = buffer().lock().unwrap();
    let matches = |r: &Recorded| {
        if r.seq <= since {
            return false;
        }
        if skip_alive && r.name == "OnAlive" {
            return false;
        }
        if let Some(n) = &name {
            let ok = match n.strip_suffix('*') {
                Some(prefix) => r.name.starts_with(prefix),
                None => r.name == *n,
            };
            if !ok {
                return false;
            }
        }
        if let Some(d) = device {
            if r.device_id != Some(d) {
                return false;
            }
        }
        true
    };
    let mut picked: Vec<&Recorded> = b.events.iter().filter(|r| matches(r)).collect();
    let total = picked.len();
    if picked.len() > limit {
        picked.drain(..picked.len() - limit);
    }
    let events: Vec<Value> = picked
        .iter()
        .map(|r| json!({ "seq": r.seq, "ts": r.ts, "name": r.name, "device_id": r.device_id, "data": r.data, "bytes": r.bytes }))
        .collect();
    Ok(json!({
        "events": events,
        "listening_since": b.began,
        "matched": total,
        "held": b.events.len(),
        "capacity": KEEP,
        "dropped": b.dropped,
        "last_seq": b.next_seq.saturating_sub(1),
        "counts": b.counts,
    }))
}

/// Put the names of the devices with the events, when the project is known.
pub async fn named(ctx: &Ctx, mut v: Value) -> AreaResult {
    if ctx.is_connected() {
        if let Ok(items) = ctx.items().await {
            let names = crate::util::Names::new(&items);
            for e in v["events"].as_array_mut().into_iter().flatten() {
                if let Some(n) = e["device_id"].as_i64().and_then(|id| items.by_id(id)) {
                    e["device"] = json!(names.name(n.id));
                    // Seven Cans in one house: the room is part of the name.
                    e["room"] = json!(names.room(n.id));
                }
            }
        }
    }
    Ok(v)
}

/// `events_clear`: empty the recorder (nothing on the controller changes). `what`: only one of its lists,
/// `messages`, `lua` or `variables`.
pub fn clear(what: Option<&str>) -> AreaResult {
    let mut b = buffer().lock().unwrap();
    let all = what.is_none();
    if !all && !matches!(what, Some("messages" | "lua" | "variables")) {
        return Err(AreaError::bad_request("what is messages, lua or variables."));
    }
    let mut removed = 0;
    if all || what == Some("messages") {
        removed += b.events.len();
        b.events.clear();
        b.counts.clear();
        b.dropped = 0;
    }
    if all || what == Some("lua") {
        removed += b.lines.len();
        b.lines.clear();
    }
    if all || what == Some("variables") {
        removed += b.changes.len();
        b.changes.clear();
    }
    Ok(json!({ "removed": removed }))
}

/// `event_names`: every event name the Director can send, per Director version, as read
/// out of the Director's own event table (`coverage/events.json`).
pub fn names() -> AreaResult {
    static CELL: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let v = CELL.get_or_init(|| {
        let all: Value = serde_json::from_str(include_str!("../data/events.json")).unwrap_or(Value::Null);
        let mut versions = serde_json::Map::new();
        if let Some(map) = all.as_object() {
            for (k, list) in map {
                if list.is_array() {
                    versions.insert(k.clone(), list.clone());
                }
            }
        }
        json!({ "versions": versions })
    });
    Ok(v.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorder is one for the program, so its tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn printed_lines_and_changed_values_are_kept_apart() {
        let _turn = TURN.lock().unwrap();
        clear(None).unwrap();
        let before = last_seq();
        // The shape is the one of the capture; the text is made up.
        record(&Event::parse(r#"<c4soap async="1" name="OnDataToUI" result="0"><param name="iddevice" type="ulong">207</param><param name="data" type="xml"><devicecommand><command>LUA_OUTPUT</command><params><param><name>Text</name><value type="XML"><static>hello password=abc123</static></value></param></params></devicecommand></param><param name="time" type="ulong">1</param></c4soap>"#.into()).unwrap());
        record(&Event::parse(r#"<c4soap async="1" name="OnDataToUI" result="0"><param name="iddevice" type="ulong">244</param><param name="data" type="xml"><devicecommand><command>UPDATE_STATUS</command><params><param><name>Name</name><value type="STRING"><static>Allow Execute</static></value></param><param><name>Value</name><value type="STRING"><static>false</static></value></param></params></devicecommand></param></c4soap>"#.into()).unwrap());
        assert!(refused_after(before, 244) && !refused_after(before, 207) && !refused_after(last_seq(), 244));
        let change = |v: &str| Event::parse(format!(r#"<c4soap async="1" name="OnVariableChanged" result="0"><param name="iddevice" type="ulong">50</param><param name="idvariable" type="ulong">1001</param><param name="value" type="int">{v}</param></c4soap>"#)).unwrap();
        record(&change("5"));
        record(&change("8"));
        let lines = lines_after(before, Some(207));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "hello password=[hidden]");
        assert!(lines_after(before, Some(1)).is_empty());
        let c = changes(&Args::new(json!({ "device_id": 50 }))).unwrap();
        assert_eq!((&c["changes"][1]["old"], &c["changes"][1]["value"]), (&json!("5"), &json!("8")));
    }

    /// The sign-in name of a connection holds the mail address of the account and the name of the computer.
    #[test]
    fn who_is_signed_in_is_not_kept() {
        let _turn = TURN.lock().unwrap();
        clear(None).unwrap();
        record(&Event::parse(r#"<c4soap async="1" name="OnConnectionAuthorized" result="0"><param name="ipaddress" type="string">127.0.0.1</param><param name="name" type="string">Composer_pat.doe+c4@example.com_FRONTDESK</param><param name="port" type="ulong">39918</param></c4soap>"#.into()).unwrap());
        record(&Event::parse(r#"<c4soap async="1" name="OnDataToUI" result="0"><param name="iddevice" type="ulong">207</param><param name="data" type="xml"><devicecommand><command>LUA_OUTPUT</command><params><param><name>Text</name><value type="XML"><static>mail sent to pat.doe@example.com, 2 left @ 5 pm</static></value></param></params></devicecommand></param></c4soap>"#.into()).unwrap());
        let all = recent(&Args::new(json!({}))).unwrap();
        let said = all.to_string();
        assert!(!said.contains("example.com") && !said.contains("pat.doe") && !said.contains("FRONTDESK"), "{said}");
        let p = &all["events"][0]["data"]["params"];
        assert_eq!((&p["name"], &p["ipaddress"], &p["port"]), (&json!("Composer, signed in as [hidden]"), &json!("127.0.0.1"), &json!("39918")));
        assert_eq!(lines_after(0, Some(207)).last().unwrap().text, "mail sent to [hidden], 2 left @ 5 pm");
        // What only looks a little like one stays.
        assert_eq!((redact::people("volume @ 40"), redact::people("a@b"), redact::people("x@y.zz and q@r.st")), ("volume @ 40".into(), "a@b".into(), "[hidden] and [hidden]".into()));
        // And so does the name of a thing in any other event.
        let mut other = json!({ "params": { "name": "Pool @ back", "note": "ask pat@example.com" } });
        without_people("OnItemNameChanged", &mut other);
        assert_eq!(other, json!({ "params": { "name": "Pool @ back", "note": "ask [hidden]" } }));
        clear(None).unwrap();
    }

    #[test]
    fn records_filters_and_clears() {
        let _turn = TURN.lock().unwrap();
        clear(None).unwrap();
        for i in 0..5 {
            let raw = format!(
                r#"<c4soap async="1" name="{}" result="0"><param name="iddevice" type="ulong">{}</param></c4soap>"#,
                if i % 2 == 0 { "OnVariableChanged" } else { "OnZigbeeNodeOnline" },
                30 + i
            );
            record(&Event::parse(raw).unwrap());
        }
        let all = recent(&Args::new(json!({}))).unwrap();
        assert_eq!(all["events"].as_array().unwrap().len(), 5);
        assert_eq!(all["counts"]["OnVariableChanged"], 3);
        let last = all["last_seq"].as_u64().unwrap();

        let zig = recent(&Args::new(json!({ "name": "OnZigbee*" }))).unwrap();
        assert_eq!(zig["events"].as_array().unwrap().len(), 2);

        let dev = recent(&Args::new(json!({ "device_id": 32 }))).unwrap();
        assert_eq!(dev["events"].as_array().unwrap().len(), 1);
        assert_eq!(dev["events"][0]["name"], "OnVariableChanged");

        let newer = recent(&Args::new(json!({ "since": last - 1 }))).unwrap();
        assert_eq!(newer["events"].as_array().unwrap().len(), 1);

        let limited = recent(&Args::new(json!({ "limit": 2 }))).unwrap();
        assert_eq!(limited["events"].as_array().unwrap().len(), 2);
        assert_eq!(limited["matched"], 5);

        clear(None).unwrap();
        assert_eq!(recent(&Args::new(json!({}))).unwrap()["held"], 0);
    }
}
