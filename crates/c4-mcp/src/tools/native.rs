//! The native program's own tools: every area op, the log, undo, what changed, and live events.

use super::{director, tool};
use crate::schema::{bool_, int, num, object_, str_, P};
use crate::{look_only, Class, Out, Server, Tool, ToolResult};
use c4_ctx::log::{log, Entry, Filter, Level, Source};
use c4_ctx::{json, AiAccess, AreaError, AreaResult, Args, BatchStep, OpInfo, Value};
use std::time::{Duration, Instant};

const LEVELS: &[&str] = &["debug", "info", "warn", "error"];
const SOURCES: &[&str] = &["ui", "op", "director", "mcp", "app"];

fn log_filter() -> Vec<P> {
    vec![
        int("since", "Only entries after this number (`last` of the answer before)"),
        str_("level", "This bad or worse").one_of(LEVELS),
        str_(
            "source",
            "ui: clicks, op: what the program did, director: calls and events, mcp: AI, app: the program itself",
        )
        .one_of(SOURCES),
        str_("area", "Only this area"),
        str_("text", "Only with these words"),
        int("limit", "At most this many"),
    ]
}
fn with(mut a: Vec<P>, b: P) -> Vec<P> {
    a.push(b);
    a
}

pub(super) fn tools() -> Vec<Tool> {
    let mut t = vec![
        tool!(
            "c4_areas",
            "native",
            Local,
            "Find an op",
            "Find what this program can do by words (\"rename room\", \"scene\"). Without words: the areas. Each hit has its arguments and whether it reads, writes or destroys. Run a hit with c4_call; a hit with `tool` is called by that name.",
            [
                str_("find", "Words to look for"),
                str_("area", "Only this area"),
                int("limit", "At most this many").default(25),
            ],
            c4_areas
        ),
        tool!(
            "c4_call",
            "native",
            Read,
            "Run an op",
            "Run one op of one area: everything the program's own screens can do. A write answers with what reads back. dry_run checks a change against the controller without making it. An op that destroys needs confirm: true: tell the person what is lost first.",
            [
                str_("area", "Area key").req(),
                str_("op", "Op name").req(),
                object_("args", "The op's arguments"),
                bool_("confirm", "Yes to an op that removes or overwrites").default(false),
                bool_("dry_run", "Change nothing, say what would happen").default(false),
                str_("fields", "Only these fields of the entries in lists, comma separated"),
                str_("filter", "Only entries of lists with this text in them"),
                int("limit", "At most this many entries of each list"),
            ],
            c4_call
        ),
        tool!(
            "c4_batch",
            "native",
            Read,
            "Run many ops",
            "Run ops in order; stops at the first error and says what is done. Every step is checked before the first one runs. A step can use an earlier result: \"$1.id\" is the id of step 1, or {\"$from\": \"den.id\"} for the step with as: \"den\". Undone as one step.",
            [
                P {
                    name: "steps",
                    ty: "array",
                    items: Some("object"),
                    desc: "[{ area, op, args?, as? }]",
                    required: true,
                    ..object_("steps", "")
                },
                bool_("confirm", "Yes to the steps that remove or overwrite").default(false),
                bool_("dry_run", "Change nothing, say what would happen").default(false),
            ],
            c4_batch
        ),
        tool!(
            "c4_changes",
            "native",
            Local,
            "What changed",
            "What changed since a marker, by anyone. Call it once without since to get a marker, later with it. read_again: true means the marker is too old: read what you need again.",
            [
                str_("since", "The marker of the answer before"),
                bool_("values", "Also changes of variable values").default(false),
                int("limit", "At most this many").default(200),
            ],
            c4_changes
        ),
        tool!(
            "c4_undo",
            "native",
            Read,
            "Undo, redo",
            "Take the last change back, or do it again. list: true only shows what is there. Taking back a change the person made needs confirm: true. When the last change cannot be undone nothing is done and the answer says so: older: true then takes back the one before it, and is only for when the person wants that.",
            [
                bool_("redo", "Do the last undone change again").default(false),
                bool_("list", "Only show the list").default(false),
                bool_("confirm", "Yes to taking back a change the person made").default(false),
                bool_("older", "Go behind changes that cannot be undone, and take back the one before them").default(false),
            ],
            c4_undo
        ),
        tool!(
            "log_read",
            "log",
            Local,
            "Read the log",
            "The live log of the program: clicks, ops, every call to the controller, events, errors. Newest last. Without passwords.",
            [],
            log_read
        ),
        tool!(
            "log_follow",
            "log",
            Local,
            "Wait for log entries",
            "Wait until something new is in the log, at most `seconds`.",
            [],
            log_follow
        ),
        tool!(
            "log_errors",
            "log",
            Local,
            "Errors, grouped",
            "Warnings and errors, the same ones counted together, each with the click or AI call that led there.",
            [],
            log_errors
        ),
        tool!(
            "log_mark",
            "log",
            Local,
            "Mark the log",
            "Write a marker into the log and get its number, to read from there later.",
            [str_("text", "What the marker says").req()],
            log_mark
        ),
        tool!(
            "watch_events",
            "native",
            Read,
            "Watch live events",
            "Listen to what the controller reports for a few seconds and return the events: variable changes, device answers (OnDataToUI, for example after send_device_command with wait_async), items added or removed. The keep-alive event is left out unless asked for by name.",
            [
                num("seconds", "How long to listen, 1 to 60").default(5),
                str_("names", "Only these event names, comma separated (for example OnVariableChanged,OnDataToUI)"),
                int("iddevice", "Only events of this device id"),
                int("limit", "Stop after this many events").default(200),
            ],
            watch_events
        ),
    ];
    for tool in &mut t {
        match tool.name {
            "log_read" | "log_errors" => tool.params = log_filter(),
            "log_follow" => {
                tool.params = with(
                    log_filter(),
                    num("seconds", "Wait at most this long, 0 to 60").default(20),
                )
            }
            // They can run what changes the project, so they are not announced as harmless.
            "c4_call" | "c4_batch" | "c4_undo" => {
                debug_assert_eq!(tool.class, Class::Read);
                tool.idempotent = false;
            }
            _ => {}
        }
    }
    t
}

async fn c4_areas(s: &Server, a: &Args) -> ToolResult {
    let (words, only) = (a.opt_str("find")?.unwrap_or("").to_lowercase(), a.opt_str("area")?);
    let limit = a.i64_or("limit", 25)?.clamp(1, 1000) as usize;
    let sets = s.program().sets();
    if let Some(k) = only.filter(|k| !sets.iter().any(|x| x.key == *k)) {
        // Says which there are.
        s.program().find(k, "")?;
    }
    let words: Vec<&str> = words.split_whitespace().collect();
    if words.is_empty() && only.is_none() {
        let list: Vec<Value> = sets
            .iter()
            .map(|x| json!({ "area": x.key, "ops": x.ops.len() }))
            .collect();
        return Ok(Out::Json(
            json!({ "areas": list, "next": "find: words, or area: a key" }),
        ));
    }
    // Half of the words are enough; a word in the name counts more.
    let rate = |name: &str, all: &str| {
        let (name, all) = (name.replace('_', " "), all.to_lowercase().replace('_', " "));
        let hits = words.iter().filter(|w| all.contains(**w)).count();
        (hits >= words.len().div_ceil(2)).then(|| hits * 3 + words.iter().filter(|w| name.contains(**w)).count())
    };
    let mut hits: Vec<(usize, Value)> = Vec::new();
    for set in sets.iter().filter(|x| only.is_none_or(|k| k == x.key)) {
        for o in set.ops {
            if let Some(n) = rate(o.name, &format!("{} {} {}", set.key, o.name, o.summary)) {
                let mut v = json!({ "area": set.key, "op": o.name, "does": o.summary, "kind": o.effect() });
                for (k, t) in [("args", o.args), ("loses", o.destroys), ("example", o.example)] {
                    if !t.is_empty() {
                        v[k] = json!(t);
                    }
                }
                if o.person {
                    v["only_a_person"] = json!(true);
                }
                hits.push((n, v));
            }
        }
    }
    if only.is_none() {
        for t in s.offered_tools() {
            if let Some(n) = rate(t.name, &format!("{} {} {}", t.name, t.title, t.description)) {
                let args: Vec<String> = t
                    .params
                    .iter()
                    .map(|p| format!("{}{}: {}", p.name, if p.required { "" } else { "?" }, p.ty))
                    .collect();
                hits.push((
                    n,
                    json!({ "tool": t.name, "does": t.title, "kind": t.class.word(), "args": args.join(", ") }),
                ));
            }
        }
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    let more = hits.len().saturating_sub(limit);
    let list: Vec<Value> = hits.into_iter().take(limit).map(|h| h.1).collect();
    Ok(Out::Json(json!({ "ops": list, "more": more })))
}

/// What this AI may run. `true`: only as a practice run.
fn may(s: &Server, area: &str, info: &OpInfo, confirm: bool, dry: bool) -> AreaResult<()> {
    let name = format!("{area}/{}", info.name);
    if info.write && !dry && s.access() != AiAccess::Change {
        return Err(look_only(&format!("{name} changes something, and that")));
    }
    if info.effect() == "destroys" && s.options().confirm_writes && !confirm && !dry {
        let lost = if info.destroys.is_empty() {
            info.summary
        } else {
            info.destroys
        };
        return Err(AreaError::new(
            409,
            "needs_confirmation",
            format!("Nothing was changed. {name} cannot simply be taken back. It is about: {lost}. Tell the person what is lost; if they want it, call again with confirm: true."),
        ));
    }
    Ok(())
}

/// The area whose changes a person answers in the window, with a word for each question.
const ASKS: &str = "ovrc";

/// The one-time word of a question (`ask`, and `yes` before a registration) is never part of what an AI gets, in a good
/// answer or in an error. It would open nothing for an AI, because the ops that take it are for a person only: this is the
/// second lock.
fn no_words(done: AreaResult) -> AreaResult {
    fn take_out(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.remove("ask");
                m.remove("yes");
                m.values_mut().for_each(take_out);
            }
            Value::Array(a) => a.iter_mut().for_each(take_out),
            _ => {}
        }
    }
    match done {
        Ok(mut v) => {
            take_out(&mut v);
            Ok(v)
        }
        Err(mut e) => {
            if let Some(d) = &mut e.detail {
                take_out(d);
            }
            Err(e)
        }
    }
}

/// Ops with a confirmation of their own get the yes that was given here.
fn pass_confirm(info: &OpInfo, args: &mut Value, confirm: bool) {
    if confirm && ["confirm:", "confirm?:"].iter().any(|w| info.args.contains(w)) && args.get("confirm").is_none() {
        if args.is_null() {
            *args = json!({});
        }
        args["confirm"] = json!(true);
    }
}

pub(super) async fn c4_call(s: &Server, a: &Args) -> ToolResult {
    let (area, op) = (a.str("area")?, a.str("op")?);
    let (_, info) = s.program().find(area, op)?;
    let confirm = a.bool_or("confirm", false)? || a.bool_or("confirm_write", false)?;
    let dry = a.bool_or("dry_run", false)?;
    may(s, area, &info, confirm, dry)?;
    let mut args = match a.get("args") {
        None => json!({}),
        Some(v) if v.is_object() => v.clone(),
        Some(_) => return Err(AreaError::bad_request("argument 'args' must be a JSON object")),
    };
    pass_confirm(&info, &mut args, confirm);
    // Text with commas, or a list: joined to an open window the same tool takes a list.
    let fields: Vec<&str> = match a.get("fields") {
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => a.opt_str("fields")?.unwrap_or("").split(',').collect(),
    };
    let fields: Vec<&str> = fields.into_iter().map(str::trim).filter(|f| !f.is_empty()).collect();
    let filter = a.opt_str("filter")?.unwrap_or("").to_lowercase();
    let limit = a.opt_i64("limit")?.map(|n| n.max(0) as usize);
    let done = s.program().run(area, op, args, s.op_run().practice(dry)).await;
    let v = if area == ASKS { no_words(done)? } else { done? };
    Ok(Out::Json(shorten(v, &fields, &filter, limit)))
}

async fn c4_batch(s: &Server, a: &Args) -> ToolResult {
    let mut steps: Vec<BatchStep> = a.parse_key("steps")?;
    let confirm = a.bool_or("confirm", false)? || a.bool_or("confirm_write", false)?;
    let dry = a.bool_or("dry_run", false)?;
    for (i, st) in steps.iter_mut().enumerate() {
        let (_, info) = s.program().find(&st.area, &st.op)?;
        may(s, &st.area, &info, confirm, dry).map_err(|mut e| {
            e.message = format!("Step {}: {}", i + 1, e.message);
            e
        })?;
        pass_confirm(&info, &mut st.args, confirm);
    }
    let asks = steps.iter().any(|st| st.area == ASKS);
    let done = s.program().batch(steps, s.op_run().practice(dry)).await;
    Ok(Out::Json(if asks { no_words(done)? } else { done? }))
}

async fn c4_changes(s: &Server, a: &Args) -> ToolResult {
    let limit = a.i64_or("limit", 200)?.clamp(1, 5000) as usize;
    Ok(Out::Json(s.ctx().changes().since(
        a.opt_str("since")?,
        a.bool_or("values", false)?,
        limit,
    )))
}

async fn c4_undo(s: &Server, a: &Args) -> ToolResult {
    let h = s.ctx().undo();
    if a.bool_or("list", false)? {
        let (undo, redo) = h.titles(50);
        return Ok(Out::Json(json!({ "undo": undo, "redo": redo })));
    }
    if s.access() != AiAccess::Change {
        return Err(look_only("Undo changes something, and that"));
    }
    let (redo, older) = (a.bool_or("redo", false)?, a.bool_or("older", false)?);
    let (marks, below) = h.marks();
    if !redo && !older && !marks.is_empty() {
        // Says why, and changes nothing.
        return Ok(Out::Json(s.program().undo(true, s.op_run()).await?));
    }
    if let Some(step) = if redo { h.next_redo() } else { below } {
        if !step.by_ai && !a.bool_or("confirm", false)? {
            return Err(AreaError::new(
                409,
                "needs_confirmation",
                format!("Nothing was changed. The person made the last change (\"{}\"). Ask them, then call again with confirm: true.", step.title),
            ));
        }
    }
    let p = s.program();
    Ok(Out::Json(if older && !redo { p.undo_older(s.op_run()).await? } else { p.undo(!redo, s.op_run()).await? }))
}

/// Lists with only the wanted fields, the entries that match, and not more than asked for. The
/// number that is left out is in `<list>_more`.
fn shorten(v: Value, fields: &[&str], filter: &str, limit: Option<usize>) -> Value {
    fn list(a: Vec<Value>, fields: &[&str], filter: &str, limit: Option<usize>) -> (Vec<Value>, usize) {
        let mut out: Vec<Value> = a
            .into_iter()
            .filter(|v| filter.is_empty() || v.to_string().to_lowercase().contains(filter))
            .map(|v| match v {
                Value::Object(o) if !fields.is_empty() => {
                    Value::Object(o.into_iter().filter(|(k, _)| fields.contains(&k.as_str())).collect())
                }
                v => v,
            })
            .collect();
        let more = limit.map_or(0, |l| out.len().saturating_sub(l));
        out.truncate(out.len() - more);
        (out, more)
    }
    if fields.is_empty() && filter.is_empty() && limit.is_none() {
        return v;
    }
    match v {
        Value::Array(a) => {
            let (l, more) = list(a, fields, filter, limit);
            if more > 0 {
                json!({ "list": l, "list_more": more })
            } else {
                Value::Array(l)
            }
        }
        Value::Object(o) => {
            let mut out = serde_json::Map::new();
            for (k, v) in o {
                match v {
                    Value::Array(a) => {
                        let (l, more) = list(a, fields, filter, limit);
                        if more > 0 {
                            out.insert(format!("{k}_more"), json!(more));
                        }
                        out.insert(k, Value::Array(l));
                    }
                    v => {
                        out.insert(k, v);
                    }
                }
            }
            Value::Object(out)
        }
        v => v,
    }
}

fn filter_of(a: &Args) -> AreaResult<Filter> {
    let wrong = |k: &str, v: &str, all: &[&str]| {
        AreaError::bad_request(format!("argument '{k}' is one of {}, not '{v}'", all.join(", ")))
    };
    Ok(Filter {
        since: a.i64_or("since", 0)?.max(0) as u64,
        level: match a.opt_str("level")? {
            Some(v) => Some(Level::parse(v).ok_or_else(|| wrong("level", v, LEVELS))?),
            None => None,
        },
        source: match a.opt_str("source")? {
            Some(v) => Some(Source::parse(v).ok_or_else(|| wrong("source", v, SOURCES))?),
            None => None,
        },
        area: a.opt_str("area")?.unwrap_or("").to_string(),
        text: a.opt_str("text")?.unwrap_or("").to_string(),
    })
}

/// `last` is read before the entries, so nothing between two calls is missed.
fn entries(list: Vec<Entry>, last: u64) -> ToolResult {
    let last = list.last().map_or(last, |e| e.seq.max(last));
    Ok(Out::Json(json!({ "entries": list, "last": last })))
}

async fn log_read(_s: &Server, a: &Args) -> ToolResult {
    let (f, last) = (filter_of(a)?, log().last());
    entries(log().find(&f, a.i64_or("limit", 100)?.clamp(1, 5000) as usize), last)
}

async fn log_follow(s: &Server, a: &Args) -> ToolResult {
    let mut f = filter_of(a)?;
    let last = log().last();
    if !a.has("since") {
        f.since = last;
    }
    let most = s.options().call_timeout.as_secs_f64() - 2.0;
    let seconds = if a.has("seconds") { a.f64("seconds")? } else { 20.0 }.clamp(0.0, most.clamp(0.0, 60.0));
    let limit = a.i64_or("limit", 100)?.clamp(1, 5000) as usize;
    entries(log().follow(&f, limit, Duration::from_secs_f64(seconds)).await, last)
}

async fn log_errors(_s: &Server, a: &Args) -> ToolResult {
    let (f, last) = (filter_of(a)?, log().last());
    let list = log().errors(&f, a.i64_or("limit", 20)?.clamp(1, 500) as usize);
    Ok(Out::Json(json!({ "errors": list, "last": last })))
}

async fn log_mark(_s: &Server, a: &Args) -> ToolResult {
    let seq = log().push(Entry::new(Level::Info, Source::Mcp, "mark", a.str("text")?));
    Ok(Out::Json(
        json!({ "mark": seq, "next": "log_read or log_errors with since: this number" }),
    ))
}

async fn watch_events(s: &Server, a: &Args) -> ToolResult {
    let seconds = match a.get("seconds") {
        None => 5.0,
        Some(_) => a.f64("seconds")?,
    }
    .clamp(1.0, 60.0);
    let names: Vec<String> = a
        .opt_str("names")?
        .unwrap_or("")
        .split(',')
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    let device = a.opt_i64("iddevice")?;
    let limit = a.i64_or("limit", 200)?.clamp(1, 5000) as usize;
    // Subscribe first, then make sure the session (and with it the event push) is up.
    let mut rx = s.ctx().events();
    director(s).await?;
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    let (mut out, mut missed, mut alive) = (Vec::new(), 0u64, 0u64);
    while out.len() < limit {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, rx.recv()).await {
            Err(_) => break,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(n))) => missed += n,
            Ok(Err(_)) => break,
            Ok(Ok(ev)) => {
                let wanted = if names.is_empty() {
                    ev.name != "OnAlive"
                } else {
                    names.iter().any(|n| n.eq_ignore_ascii_case(&ev.name))
                };
                if ev.name == "OnAlive" {
                    alive += 1;
                }
                if wanted && device.is_none_or(|d| ev.device_id() == Some(d)) {
                    out.push(json!({ "name": ev.name, "data": ev.to_json() }));
                }
            }
        }
    }
    Ok(Out::Json(json!({
        "seconds": seconds,
        "total": out.len(),
        "events": out,
        "keep_alive_seen": alive,
        "missed": missed,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_get_short() {
        let v = json!({ "n": 3, "items": [{ "id": 1, "name": "Lamp", "file": "x" }, { "id": 2, "name": "Shade", "file": "y" }, { "id": 3, "name": "Lamp 2", "file": "z" }] });
        assert_eq!(
            shorten(v.clone(), &["id"], "lamp", None),
            json!({ "n": 3, "items": [{ "id": 1 }, { "id": 3 }] })
        );
        assert_eq!(
            shorten(v.clone(), &["id"], "", Some(1)),
            json!({ "n": 3, "items": [{ "id": 1 }], "items_more": 2 })
        );
        assert_eq!(shorten(v.clone(), &[], "", None), v);
    }
}
