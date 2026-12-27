//! The Scheduler agent: timed events.
//!
//! Agent-request channel to the Scheduler (`SendToDevice`, see
//! `protocol/WRITE-PROTOCOL.md`): `GET_ALL_ENTRIES`, `ADD_ENTRY` / `MODIFY_ENTRY` with
//! `ENTRY_XML`, `DELETE_ENTRY` with `EVENT_ID`. Reads that Composer also makes and that are
//! listed in `coverage/wire-dictionary.json`: `GET_SUNRISE_SUNSET` (`day`, `month`, `year`)
//! and `GET_ENTRY_OCCURRENCES` (`FROM_*`, `TO_*`).
//!
//! What the agent refuses and what it silently cuts is measured (F9 of
//! `FACTS-TESTED-AGENTS.md`). A refusal comes as a notice that does not say why, so the name and
//! the limits are checked before anything is sent, with the limits of Composer's own dialog.
//!
//! The entry XML is the one of `engine/c4director.py::build_schedule_entry`. A modify
//! starts from the entry as the controller holds it and changes only the fields the caller
//! sent, so anything this code does not know about survives.

use crate::extra::{ask, send};
use crate::state::{child_i64, find_agent, truthy, Names};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use serde::Deserialize;

/// Sends a change and listens for what the Scheduler says about it.
async fn tell(ctx: &Ctx, agent: i64, command: &str, params: &[(&str, &str)], done: &str) -> AreaResult<()> {
    match ask(ctx, agent, command, params, &[done, "command_failed"]).await?.1 {
        Some(n) if n.name == "command_failed" => Err(AreaError::fault(command, "The Scheduler refused the event. It does not say why.")),
        _ => Ok(()),
    }
}

fn changed(ctx: &Ctx) {
    ctx.invalidate("agents:item:");
    ctx.invalidate("programming:agents");
    ctx.emit(crate::KEY, "schedule_changed", json!({}));
}

fn date_json(e: Option<&Element>, day: &str, month: &str, year: &str) -> Value {
    let Some(e) = e else { return Value::Null };
    match (child_i64(e, day), child_i64(e, month), child_i64(e, year)) {
        (Some(d), Some(m), Some(y)) if d > 0 && m > 0 && y > 0 => json!({ "day": d, "month": m, "year": y }),
        _ => Value::Null,
    }
}

fn moment_json(e: Option<&Element>) -> Value {
    let Some(e) = e else { return Value::Null };
    match (child_i64(e, "year"), child_i64(e, "month"), child_i64(e, "day")) {
        (Some(y), Some(m), Some(d)) if y > 0 => json!({
            "year": y, "month": m, "day": d,
            "hour": child_i64(e, "hour").unwrap_or(0),
            "min": child_i64(e, "min").unwrap_or(0),
            "timezone": e.child_text("timezone").unwrap_or("").trim(),
        }),
        _ => Value::Null,
    }
}

/// Decode one `<entry>`.
pub fn entry_json(e: &Element, names: &Names) -> Value {
    let start = e.child("start");
    let sd = start.and_then(|s| s.child("start_date"));
    let repeat = e.child("repeat");
    let creator = child_i64(e, "creatorid").unwrap_or(0);
    let geti = |p: Option<&Element>, n: &str| p.and_then(|p| child_i64(p, n)).unwrap_or(0);
    json!({
        "event_id": child_i64(e, "eventid").unwrap_or(-1),
        "name": e.child_text("description").unwrap_or("").trim(),
        "category": e.child_text("category").unwrap_or("").trim(),
        "enabled": truthy(e.child_text("enabled").unwrap_or("True")),
        "locked": truthy(e.child_text("locked").unwrap_or("")),
        "hidden": truthy(e.child_text("hidden").unwrap_or("")),
        "user_hidden": truthy(e.child_text("user_hidden").unwrap_or("")),
        "creator_id": creator,
        "creator": if creator > 0 { json!(names.name(creator).map(str::to_string).unwrap_or_else(|| format!("Item {creator}"))) } else { Value::Null },
        "offset": geti(start, "offset"),
        "offset_minutes": geti(start, "offset_minutes"),
        "randomize": geti(start, "randomize"),
        "start_date": date_json(sd, "start_day", "start_month", "start_year"),
        "start_period": geti(sd, "start_period"),
        "start_weekday": geti(sd, "start_weekday"),
        "frequency": geti(repeat, "frequency"),
        "rate": geti(repeat, "rate").max(1),
        "daymask": geti(repeat, "daymask"),
        "end_date": date_json(repeat.and_then(|r| r.child("end_date")), "end_day", "end_month", "end_year"),
        "next": moment_json(e.child("next_occurrence")),
        // On, and the controller has worked out no day for it: its days are over, or its rule never comes true.
        "never": truthy(e.child_text("enabled").unwrap_or("True")) && moment_json(e.child("next_occurrence")).is_null(),
    })
}

/// `schedule`: every entry, in the controller's order.
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = find_agent(ctx, "scheduler").await?;
    let names = Names::load(ctx).await?;
    let entries: Vec<Value> = entries(ctx, agent).await?.iter().map(|e| entry_json(e, &names)).collect();
    Ok(json!({ "agent_id": agent, "entries": entries }))
}

fn ymd(args: &Args, prefix: &str) -> AreaResult<(i64, i64, i64)> {
    let k = |n: &str| if prefix.is_empty() { n.to_string() } else { format!("{prefix}_{n}") };
    let (y, m, d) = (args.i64(&k("year"))?, args.i64(&k("month"))?, args.i64(&k("day"))?);
    if !(1970..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(AreaError::bad_request("That is not a date."));
    }
    Ok((y, m, d))
}

/// `sun`: sunrise and sunset for a day, as the controller computes them from the project's
/// location. `GET_SUNRISE_SUNSET` with `day`, `month`, `year`.
pub async fn sun(ctx: &Ctx, args: &Args) -> AreaResult {
    let (y, m, d) = ymd(args, "")?;
    let agent = find_agent(ctx, "scheduler").await?;
    let r = send(
        ctx,
        agent,
        "GET_SUNRISE_SUNSET",
        &[("day", &d.to_string()), ("month", &m.to_string()), ("year", &y.to_string())],
    )
    .await?;
    let Some(ss) = r.iter("sunrise_sunset").next() else {
        return Err(AreaError::new(
            502,
            "bad_reply",
            "The Scheduler did not answer with sunrise and sunset times.",
        ));
    };
    let hm = |name: &str| {
        ss.child(name)
            .and_then(|e| Some(json!({ "hour": child_i64(e, "hour")?, "min": child_i64(e, "min")? })))
            .unwrap_or(Value::Null)
    };
    Ok(json!({
        "year": y, "month": m, "day": d,
        "sunrise": hm("sunrise"),
        "sunset": hm("sunset"),
        "timezone": ss.child_text("timezone").unwrap_or("").trim(),
    }))
}

/// `schedule_occurrences`: when entries fire between two days (for the day, week and month
/// views). `GET_ENTRY_OCCURRENCES` with `FROM_YEAR/MONTH/DAY` and `TO_YEAR/MONTH/DAY`.
pub async fn occurrences(ctx: &Ctx, args: &Args) -> AreaResult {
    let (fy, fm, fd) = ymd(args, "from")?;
    let (ty, tm, td) = ymd(args, "to")?;
    let agent = find_agent(ctx, "scheduler").await?;
    let r = send(
        ctx,
        agent,
        "GET_ENTRY_OCCURRENCES",
        &[
            ("FROM_YEAR", &fy.to_string()),
            ("FROM_MONTH", &fm.to_string()),
            ("FROM_DAY", &fd.to_string()),
            ("TO_YEAR", &ty.to_string()),
            ("TO_MONTH", &tm.to_string()),
            ("TO_DAY", &td.to_string()),
        ],
    )
    .await?;
    let list: Vec<Value> = r
        .iter("entry")
        .filter_map(|e| {
            let t = e.child("entry_time")?;
            Some(json!({
                "event_id": child_i64(e, "eventid")?,
                "name": e.child_text("description").unwrap_or("").trim(),
                "year": child_i64(t, "year")?, "month": child_i64(t, "month")?, "day": child_i64(t, "day")?,
                "hour": child_i64(t, "hour").unwrap_or(0), "min": child_i64(t, "min").unwrap_or(0),
            }))
        })
        .collect();
    Ok(json!({ "occurrences": list }))
}

/// A date as the UI sends it.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub struct Ymd {
    /// 1-31.
    pub day: i64,
    /// 1-12.
    pub month: i64,
    /// Four digits.
    pub year: i64,
}

/// The fields of an entry a caller may send. Everything is optional on a modify.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EntryPatch {
    /// 0 or missing: create.
    #[serde(default)]
    pub event_id: Option<i64>,
    /// Shown name.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether it fires.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// 0 clock time, 1 sunrise, 2 sunset.
    #[serde(default)]
    pub offset: Option<i64>,
    /// Minutes after midnight, or minutes after (+) / before (-) the sun event.
    #[serde(default)]
    pub offset_minutes: Option<i64>,
    /// Random window in minutes (0: none).
    #[serde(default)]
    pub randomize: Option<i64>,
    /// First day.
    #[serde(default)]
    pub start_date: Option<Ymd>,
    /// 0 a plain date; 1 first .. 4 fourth, 5 last weekday of the start month.
    #[serde(default)]
    pub start_period: Option<i64>,
    /// With a period: 1 Sunday .. 7 Saturday, 0 "day".
    #[serde(default)]
    pub start_weekday: Option<i64>,
    /// 0 once, 1 daily, 2 weekly, 3 monthly, 4 yearly.
    #[serde(default)]
    pub frequency: Option<i64>,
    /// Every N periods.
    #[serde(default)]
    pub rate: Option<i64>,
    /// Weekly: Sun 1, Mon 2, Tue 4, Wed 8, Thu 16, Fri 32, Sat 64.
    #[serde(default)]
    pub daymask: Option<i64>,
    /// Last day. JSON `null` removes it; leave the key out to keep what is there.
    #[serde(default, deserialize_with = "double_option")]
    pub end_date: Option<Option<Ymd>>,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn valid_date(d: &Ymd) -> bool {
    let dim = match d.month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (d.year % 4 == 0 && d.year % 100 != 0) || d.year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    (1970..=2200).contains(&d.year) && d.day >= 1 && d.day <= dim
}

fn set_child(parent: &mut Element, name: &str, text: impl Into<String>) {
    let text = text.into();
    match parent.children.iter_mut().find(|c| c.name == name) {
        Some(c) => {
            c.text = text;
            c.children.clear();
        }
        None => {
            let mut c = Element::new(name);
            c.text = text;
            parent.children.push(c);
        }
    }
}

fn child_mut<'a>(parent: &'a mut Element, name: &str) -> &'a mut Element {
    if let Some(i) = parent.children.iter().position(|c| c.name == name) {
        return &mut parent.children[i];
    }
    parent.children.push(Element::new(name));
    parent.children.last_mut().expect("just pushed")
}

/// A new entry with the defaults of `build_schedule_entry`, starting on `start`.
pub fn blank_entry(start: Ymd) -> Element {
    let xml = format!(
        "<entry><eventid>0</eventid><description></description><category/><enabled>True</enabled><locked>False</locked>\
         <creatorid>0</creatorid><creatorstate/><hidden>False</hidden><user_hidden>False</user_hidden>\
         <start><offset>0</offset><offset_minutes>720</offset_minutes>\
         <start_date><start_day>{}</start_day><start_month>{}</start_month><start_year>{}</start_year>\
         <start_period>0</start_period><start_weekday>0</start_weekday></start_date><randomize>0</randomize></start>\
         <repeat><frequency>1</frequency><rate>1</rate><daymask>0</daymask></repeat></entry>",
        start.day, start.month, start.year
    );
    Element::parse(&xml).expect("static entry template")
}

/// Apply the caller's fields to an entry element, with checks.
pub fn apply_patch(entry: &mut Element, p: &EntryPatch) -> AreaResult<()> {
    if let Some(name) = &p.name {
        let name = name.trim();
        if name.is_empty() {
            return Err(AreaError::bad_request("A scheduled event needs a name."));
        }
        set_child(entry, "description", name);
    }
    if let Some(on) = p.enabled {
        set_child(entry, "enabled", if on { "True" } else { "False" });
    }
    {
        let start = child_mut(entry, "start");
        if let Some(o) = p.offset {
            if !(0..=2).contains(&o) {
                return Err(AreaError::bad_request("The time is a clock time, sunrise or sunset."));
            }
            set_child(start, "offset", o.to_string());
        }
        if let Some(m) = p.offset_minutes {
            let offset = child_i64(start, "offset").unwrap_or(0);
            let ok = if offset == 0 { (0..1440).contains(&m) } else { (-360..=360).contains(&m) || p.offset.is_none() && child_i64(start, "offset_minutes") == Some(m) };
            if !ok {
                return Err(AreaError::bad_request(if offset == 0 {
                    "The time of day must be between 12:00 AM and 11:59 PM."
                } else {
                    "The time from sunrise or sunset goes up to 6 hours (360 minutes)."
                }));
            }
            set_child(start, "offset_minutes", m.to_string());
        }
        if let Some(r) = p.randomize {
            if !(0..=60).contains(&r) {
                return Err(AreaError::bad_request("The random time goes from 0 to 60 minutes."));
            }
            set_child(start, "randomize", r.to_string());
        }
        let sd = child_mut(start, "start_date");
        if let Some(d) = &p.start_date {
            if !valid_date(d) {
                return Err(AreaError::bad_request("The start date is not a real date."));
            }
            set_child(sd, "start_day", d.day.to_string());
            set_child(sd, "start_month", d.month.to_string());
            set_child(sd, "start_year", d.year.to_string());
        }
        if let Some(period) = p.start_period {
            if !(0..=5).contains(&period) {
                return Err(AreaError::bad_request("The start is a date, or the first to fourth or last weekday of a month."));
            }
            set_child(sd, "start_period", period.to_string());
            let weekday = if period == 0 { 0 } else { p.start_weekday.unwrap_or(1) };
            if !(0..=7).contains(&weekday) || (weekday == 0 && period != 0 && period != 5) {
                return Err(AreaError::bad_request("Pick a weekday for the start."));
            }
            set_child(sd, "start_weekday", weekday.to_string());
            if period != 0 {
                // Composer stores the first of the month next to a period.
                set_child(sd, "start_day", "1");
            }
        }
    }
    let on = |e: &Element, path: &str| e.find_text(path).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
    let (first, last_day) = (["year", "month", "day"].map(|k| on(entry, &format!("start/start_date/start_{k}"))), (on(entry, "start/start_date/start_period"), on(entry, "start/start_date/start_weekday")) == (5, 0));
    {
        let repeat = child_mut(entry, "repeat");
        if let Some(f) = p.frequency {
            if !(0..=4).contains(&f) {
                return Err(AreaError::bad_request("Repeat is once, daily, weekly, monthly or yearly."));
            }
            set_child(repeat, "frequency", f.to_string());
        }
        if let Some(r) = p.rate {
            if !(1..=100).contains(&r) {
                return Err(AreaError::bad_request("It repeats every 1 to 100 days, weeks, months or years."));
            }
            set_child(repeat, "rate", r.to_string());
        }
        if let Some(mask) = p.daymask {
            if !(0..=127).contains(&mask) {
                return Err(AreaError::bad_request("The weekdays are not valid."));
            }
            set_child(repeat, "daymask", mask.to_string());
        }
        let freq = child_i64(repeat, "frequency").unwrap_or(0);
        if freq == 2 && child_i64(repeat, "daymask").unwrap_or(0) == 0 {
            return Err(AreaError::bad_request("A weekly event needs at least one weekday."));
        }
        if last_day && freq != 3 && freq != 0 {
            return Err(AreaError::bad_request("An event on the last day of the month repeats monthly or not at all."));
        }
        if freq != 2 && p.frequency.is_some() {
            // Composer only stores weekdays for a weekly event.
            set_child(repeat, "daymask", "0");
        }
        match &p.end_date {
            Some(Some(d)) => {
                if !valid_date(d) {
                    return Err(AreaError::bad_request("The stop date is not a real date."));
                }
                if freq == 0 {
                    return Err(AreaError::bad_request("An event that does not repeat has no stop date."));
                }
                if [d.year, d.month, d.day] < first {
                    return Err(AreaError::bad_request("The stop date is before the start date."));
                }
                let end = child_mut(repeat, "end_date");
                set_child(end, "end_day", d.day.to_string());
                set_child(end, "end_month", d.month.to_string());
                set_child(end, "end_year", d.year.to_string());
            }
            Some(None) => repeat.children.retain(|c| c.name != "end_date"),
            None => {
                if freq == 0 {
                    repeat.children.retain(|c| c.name != "end_date");
                }
            }
        }
    }
    Ok(())
}

/// The entry XML to send: the stored fields only (a reply's `next_occurrence` is left out).
pub fn entry_xml(entry: &Element) -> String {
    let mut e = entry.clone();
    e.children.retain(|c| c.name != "next_occurrence");
    e.to_xml()
}

/// The fields a read-back must show, as comparable text.
///
/// Seen on the lab: the controller leaves `<frequency>` out of an event that does not
/// repeat, and for a "last Friday of the month" start it replaces `start_day` with the day
/// it worked out. Neither is a failed write, so both are compared loosely.
fn fingerprint(e: &Element) -> Vec<(&'static str, String)> {
    const NUMBERS: &[&str] = &[
        "start/offset",
        "start/offset_minutes",
        "start/randomize",
        "start/start_date/start_day",
        "start/start_date/start_month",
        "start/start_date/start_year",
        "start/start_date/start_period",
        "start/start_date/start_weekday",
        "repeat/frequency",
        "repeat/rate",
        "repeat/daymask",
    ];
    const END: &[&str] = &["repeat/end_date/end_day", "repeat/end_date/end_month", "repeat/end_date/end_year"];
    let mut out = vec![
        ("description", e.child_text("description").unwrap_or("").trim().to_string()),
        ("enabled", truthy(e.child_text("enabled").unwrap_or("True")).to_string()),
    ];
    for p in NUMBERS {
        let t = e.find_text(p).unwrap_or("").trim();
        out.push((p, if t.is_empty() { "0".to_string() } else { t.to_string() }));
    }
    for p in END {
        out.push((p, e.find_text(p).unwrap_or("").trim().to_string()));
    }
    out
}

fn first_difference(want: &Element, got: &Element) -> Option<String> {
    let (a, b) = (fingerprint(want), fingerprint(got));
    let value = |list: &[(&str, String)], key: &str| list.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or_default();
    let once = value(&a, "repeat/frequency") == "0";
    let period = value(&a, "start/start_date/start_period") != "0";
    a.iter()
        .zip(b.iter())
        .filter(|(x, _)| {
            let skip = (once && (x.0 == "repeat/rate" || x.0 == "repeat/daymask")) || (period && x.0 == "start/start_date/start_day");
            !skip
        })
        .find(|(x, y)| x.1 != y.1)
        .map(|(x, y)| format!("{} is \"{}\" instead of \"{}\"", x.0.rsplit('/').next().unwrap_or(x.0), y.1, x.1))
}

async fn entries(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Element>> {
    Ok(send(ctx, agent, "GET_ALL_ENTRIES", &[]).await?.iter("entry").cloned().collect())
}
fn name_of(e: &Element) -> &str { e.child_text("description").unwrap_or("").trim() }
/// The arguments that make an event what it was.
fn back(e: &Element) -> Value {
    let v = entry_json(e, &Names::default());
    let mut out = json!({});
    for k in ["event_id", "name", "enabled", "offset", "offset_minutes", "randomize", "start_date", "start_period", "start_weekday", "frequency", "rate", "daymask", "end_date"] { out[k] = v[k].clone(); }
    out
}

/// `schedule_save`: create (no `event_id`) or change an entry. `ADD_ENTRY` / `MODIFY_ENTRY`
/// with `ENTRY_XML`. A new event starts today when no day is given.
///
/// A stop date is written as `<repeat><end_date><end_day/><end_month/><end_year/>`, the
/// element Composer's own Scheduler editor writes; the read-back proves it took.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let patch: EntryPatch = args.parse()?;
    let agent = find_agent(ctx, "scheduler").await?;
    let names = Names::load(ctx).await?;
    let before = entries(ctx, agent).await?;
    let id = patch.event_id.filter(|i| *i > 0);
    let current = match id {
        Some(i) => Some(before.iter().find(|e| child_i64(e, "eventid") == Some(i)).ok_or_else(|| AreaError::not_found(format!("There is no scheduled event {i}.")))?),
        None => None,
    };
    if current.is_some_and(|c| truthy(c.child_text("locked").unwrap_or(""))) {
        return Err(AreaError::conflict("This event is locked by the agent that made it and cannot be changed."));
    }
    let mut entry = current.cloned().unwrap_or_else(|| {
        use chrono::Datelike;
        let t = chrono::Local::now().date_naive();
        blank_entry(patch.start_date.unwrap_or(Ymd { day: t.day() as i64, month: t.month() as i64, year: t.year() as i64 }))
    });
    apply_patch(&mut entry, &patch)?;
    let name = name_of(&entry).to_string();
    if name.is_empty() { return Err(AreaError::bad_request("A scheduled event needs a name.")) }
    // The agent refuses a new event with a name that is taken, and lets an old one be renamed to it.
    if current.is_none_or(|c| name_of(c) != name) && before.iter().any(|e| child_i64(e, "eventid") != id && name_of(e).eq_ignore_ascii_case(&name)) {
        return Err(AreaError::conflict(format!("There is already a scheduled event called \"{name}\".")));
    }
    let (command, done) = if id.is_some() { ("MODIFY_ENTRY", "entry_modified") } else { ("ADD_ENTRY", "entry_added") };
    tell(ctx, agent, command, &[("ENTRY_XML", &entry_xml(&entry))], done).await?;
    changed(ctx);
    let old: Vec<Option<i64>> = before.iter().map(|e| child_i64(e, "eventid")).collect();
    let after = entries(ctx, agent).await?;
    let kept = after.iter().find(|e| match id { Some(_) => child_i64(e, "eventid") == id, None => name_of(e) == name && !old.contains(&child_i64(e, "eventid")) })
        .ok_or_else(|| AreaError::not_confirmed("The controller accepted it, but the event is not in the Scheduler's list."))?;
    let mut v = entry_json(kept, &names);
    if let Some(diff) = first_difference(&entry, kept) {
        return Err(AreaError::not_confirmed(format!("The controller stored the event differently: {diff}.")).with_detail(json!({ "entry": v })));
    }
    if v["never"] == true { v["note"] = json!("The controller has no next time for this event, so it never runs. Look at its dates."); }
    let undo = match current { None => json!({ "op": "schedule_delete", "args": { "event_id": v["event_id"] } }), Some(c) => json!({ "op": "schedule_save", "args": back(c) }) };
    Ok(json!({ "created": id.is_none(), "note": v["note"], "entry": v, "undo": [undo] }))
}

/// `schedule_delete`: `DELETE_ENTRY` with `EVENT_ID`. Events made by another agent (the
/// update events, for example) are only deleted with `force`.
pub async fn delete(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("event_id")?;
    let force = args.bool_or("force", false)?;
    let agent = find_agent(ctx, "scheduler").await?;
    let before = entries(ctx, agent).await?;
    let Some(current) = before.iter().find(|e| child_i64(e, "eventid") == Some(id)) else {
        return Err(AreaError::not_found(format!("There is no scheduled event {id}.")));
    };
    let creator = child_i64(current, "creatorid").unwrap_or(0);
    if creator != 0 && !force {
        return Err(AreaError::conflict(
            "This event belongs to another agent, which will miss it. Delete it only if you are sure.",
        )
        .with_detail(json!({ "creator_id": creator, "needs": "force" })));
    }
    let mut make = back(current);
    make.as_object_mut().unwrap().remove("event_id");
    let kept = if creator == 0 { Some(crate::back::keep(ctx, "schedule", agent, id, name_of(current), make, vec![]).await) } else { None };
    tell(ctx, agent, "DELETE_ENTRY", &[("EVENT_ID", &id.to_string())], "entry_deleted").await?;
    changed(ctx);
    let after = entries(ctx, agent).await?;
    if after.iter().any(|e| child_i64(e, "eventid") == Some(id)) {
        return Err(AreaError::not_confirmed(
            "The Director accepted the delete but the event is still in the Scheduler's list.",
        ));
    }
    let out = json!({ "event_id": id, "deleted": true });
    Ok(match kept {
        Some(k) => k.answer(ctx, out).await,
        // A new one would be the person's, and that agent would not know it.
        None => { let mut v = out; v["no_undo"] = json!("another agent or a device made this event, and a new one would not belong to it"); v }
    })
}
/// Every event: number and name.
pub(crate) async fn names(ctx: &Ctx) -> AreaResult<Vec<(i64, String)>> {
    Ok(entries(ctx, find_agent(ctx, "scheduler").await?).await?.iter().filter_map(|e| Some((child_i64(e, "eventid")?, name_of(e).to_string()))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "<entry><eventid>6</eventid><description>Porch lights on</description><category></category>\
        <enabled>True</enabled><locked>False</locked><creatorid>0</creatorid><creatorstate></creatorstate>\
        <hidden>False</hidden><user_hidden>False</user_hidden><start><offset>2</offset><offset_minutes>-20</offset_minutes>\
        <start_date><start_day>30</start_day><start_month>10</start_month><start_year>2026</start_year>\
        <start_period>0</start_period><start_weekday>0</start_weekday></start_date><randomize>0</randomize></start>\
        <repeat><frequency>1</frequency><rate>1</rate><daymask>0</daymask></repeat>\
        <next_occurrence><year>2026</year><month>12</month><day>23</day><hour>17</hour><min>20</min><timezone>EST</timezone></next_occurrence></entry>";

    #[test]
    fn decodes_an_entry() {
        let v = entry_json(&Element::parse(ENTRY).unwrap(), &Names::default());
        assert_eq!(v["event_id"], 6);
        assert_eq!(v["name"], "Porch lights on");
        assert_eq!((v["offset"].as_i64(), v["offset_minutes"].as_i64()), (Some(2), Some(-20)));
        assert_eq!(v["start_date"], json!({ "day": 30, "month": 10, "year": 2026 }));
        assert_eq!(v["frequency"], 1);
        assert_eq!(v["end_date"], Value::Null);
        assert_eq!(v["next"]["hour"], 17);
        assert_eq!(v["creator"], Value::Null);
    }

    #[test]
    fn patch_keeps_what_it_does_not_know() {
        let mut e = Element::parse(ENTRY).unwrap();
        e.children.push(Element::parse("<future_field>keep me</future_field>").unwrap());
        let p: EntryPatch = serde_json::from_value(json!({ "event_id": 6, "enabled": false, "offset": 0, "offset_minutes": 390,
            "frequency": 2, "daymask": 62, "end_date": { "day": 1, "month": 3, "year": 2027 } }))
        .unwrap();
        apply_patch(&mut e, &p).unwrap();
        let xml = entry_xml(&e);
        assert!(xml.contains("<future_field>keep me</future_field>"));
        assert!(!xml.contains("next_occurrence"));
        assert!(xml.contains("<enabled>False</enabled>"));
        assert!(xml.contains("<offset>0</offset><offset_minutes>390</offset_minutes>"));
        assert!(xml.contains("<frequency>2</frequency><rate>1</rate><daymask>62</daymask><end_date><end_day>1</end_day><end_month>3</end_month><end_year>2027</end_year></end_date>"));
        assert!(xml.contains("<description>Porch lights on</description>"));

        // null removes the stop date; a missing key keeps it
        let p: EntryPatch = serde_json::from_value(json!({ "name": "A & B" })).unwrap();
        apply_patch(&mut e, &p).unwrap();
        assert!(entry_xml(&e).contains("end_date"));
        assert!(entry_xml(&e).contains("<description>A &amp; B</description>"));
        let p: EntryPatch = serde_json::from_value(json!({ "end_date": null })).unwrap();
        apply_patch(&mut e, &p).unwrap();
        assert!(!entry_xml(&e).contains("end_date"));
    }

    #[test]
    fn patch_refuses_nonsense() {
        let bad = [
            json!({ "name": "  " }),
            json!({ "offset": 3 }),
            json!({ "offset": 0, "offset_minutes": 1440 }),
            json!({ "frequency": 2, "daymask": 0 }),
            json!({ "start_date": { "day": 31, "month": 2, "year": 2027 } }),
            json!({ "frequency": 0, "end_date": { "day": 1, "month": 3, "year": 2027 } }),
            json!({ "start_period": 2, "start_weekday": 0 }),
            json!({ "offset_minutes": 361 }),
            json!({ "offset": 1, "offset_minutes": -361 }),
            json!({ "randomize": 61 }),
            json!({ "rate": 101 }),
            json!({ "end_date": { "day": 29, "month": 10, "year": 2026 } }),
            json!({ "start_period": 5, "start_weekday": 0, "frequency": 1 }),
        ];
        for b in bad {
            let mut e = Element::parse(ENTRY).unwrap();
            let p: EntryPatch = serde_json::from_value(b.clone()).unwrap();
            assert!(apply_patch(&mut e, &p).is_err(), "{b}");
        }
    }

    #[test]
    fn new_entry_matches_the_python_shape() {
        let mut e = blank_entry(Ymd { day: 1, month: 1, year: 2030 });
        let p: EntryPatch = serde_json::from_value(json!({ "name": "Morning", "offset_minutes": 420, "frequency": 1 })).unwrap();
        apply_patch(&mut e, &p).unwrap();
        let mut want = c4_ctx::c4_core::ScheduleEntry::new("Morning");
        want.offset_minutes = 420;
        want.daymask = 0;
        assert_eq!(entry_xml(&e), want.to_xml());
    }

    #[test]
    fn an_event_can_be_put_back_and_says_when_it_never_runs() {
        let e = Element::parse(ENTRY).unwrap();
        let p: EntryPatch = serde_json::from_value(back(&e)).unwrap();
        let mut other = blank_entry(Ymd { day: 2, month: 2, year: 2027 });
        apply_patch(&mut other, &p).unwrap();
        assert_eq!(first_difference(&e, &other), None);
        let never = |e: &Element| entry_json(e, &Names::default())["never"].as_bool().unwrap();
        assert!(!never(&e));
        let mut gone = e.clone();
        gone.children.retain(|c| c.name != "next_occurrence");
        assert!(never(&gone));
        set_child(&mut gone, "enabled", "False");
        assert!(!never(&gone));
    }

    #[test]
    fn period_start() {
        let mut e = blank_entry(Ymd { day: 14, month: 5, year: 2027 });
        let p: EntryPatch = serde_json::from_value(json!({ "name": "x", "start_period": 5, "start_weekday": 6 })).unwrap();
        apply_patch(&mut e, &p).unwrap();
        let v = entry_json(&e, &Names::default());
        assert_eq!((v["start_period"].as_i64(), v["start_weekday"].as_i64()), (Some(5), Some(6)));
        assert_eq!(v["start_date"]["day"], 1);
    }

    #[test]
    fn differences_are_found() {
        let a = Element::parse(ENTRY).unwrap();
        let mut b = a.clone();
        assert_eq!(first_difference(&a, &b), None);
        set_child(child_mut(&mut b, "repeat"), "rate", "2");
        assert!(first_difference(&a, &b).unwrap().contains("rate"));

        // What the controller does to an event that does not repeat, and to a period start.
        let mut want = a.clone();
        let p: EntryPatch = serde_json::from_value(json!({ "frequency": 0, "start_period": 5, "start_weekday": 6 })).unwrap();
        apply_patch(&mut want, &p).unwrap();
        let mut got = want.clone();
        child_mut(&mut got, "repeat").children.clear();
        set_child(child_mut(child_mut(&mut got, "start"), "start_date"), "start_day", "29");
        assert_eq!(first_difference(&want, &got), None);
        set_child(child_mut(child_mut(&mut got, "start"), "start_date"), "start_month", "9");
        assert!(first_difference(&want, &got).unwrap().contains("start_month"));
    }
}
