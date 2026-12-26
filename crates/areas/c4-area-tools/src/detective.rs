//! The Detective: every connection, every event with its script, and every variable of the
//! project in one searchable place, hidden items included.
//!
//! Three whole-project reads, all proven on the lab by the Python engine: `GetBindings`,
//! `GetAllCodeItems` and `GetVariables`. Names come from the shared project tree.

use crate::util::Names;
use c4_ctx::c4_core::{decode, item_type, redact, Element};
use c4_ctx::{json, AreaResult, Args, Ctx, Value};
use std::collections::{HashMap, HashSet};

/// `connections`: every binding of every device and what it is connected to.
pub async fn connections(ctx: &Ctx) -> AreaResult {
    let d = ctx.director().await?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let reply = d.get_bindings().await?.check()?;
    let all = decode::bindings(&reply.root);
    let mut rows = Vec::with_capacity(all.len());
    let mut bound = 0usize;
    for b in &all {
        let ends: Vec<Value> = b
            .bound
            .iter()
            .map(|e| {
                json!({
                    "device_id": e.device_id, "device": names.name(e.device_id), "room": names.room(e.device_id),
                    "binding_id": e.binding_id, "name": e.name, "classes": e.classes,
                })
            })
            .collect();
        if !ends.is_empty() {
            bound += 1;
        }
        rows.push(json!({
            "device_id": b.device_id,
            "device": names.name(b.device_id),
            "kind": names.kind(b.device_id),
            "in_tree": names.get(b.device_id).is_some(),
            "room_id": names.room_id(b.device_id),
            "room": names.room(b.device_id),
            "binding_id": b.binding_id,
            "name": b.name,
            "type": b.binding_type,
            "provider": b.provider,
            "is_bound": b.is_bound || !ends.is_empty(),
            "classes": b.classes.iter().map(|c| c.class.clone()).collect::<Vec<_>>(),
            "bound": ends,
        }));
    }
    Ok(json!({
        "count": rows.len(),
        "bound": bound,
        "devices": rows.iter().map(|r| r["device_id"].as_i64().unwrap_or(0)).collect::<std::collections::BTreeSet<_>>().len(),
        "bindings": rows,
        "bytes": reply.raw.len(),
    }))
}

/// The events every item declares: `(device id, event id) -> (name, description)`.
///
/// `root` is a full `GetItems` reply (no filter): the list Composer loads for the tree
/// leaves the driver data out, and with it every event name.
pub fn declared_events(root: &Element) -> HashMap<(i64, i64), (String, String)> {
    let mut out = HashMap::new();
    for item in root.iter("item") {
        let Some(id) = item.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
        let Some(dd) = item.child("devicedata") else { continue };
        for container in dd.iter("events") {
            for ev in container.children_named("event") {
                let Some(eid) = ev.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
                let name = ev.child_text("name").unwrap_or("").trim().to_string();
                let description = ev.child_text("description").unwrap_or("").trim().to_string();
                out.entry((id, eid)).or_insert((name, description));
            }
        }
    }
    out
}

/// Scheduler entries: `event id -> description`. The Scheduler agent keeps its entries as
/// XML text in its `entry_data` state value; this only reads it.
pub fn scheduler_entries(root: &Element) -> HashMap<i64, String> {
    let mut out = HashMap::new();
    let wanted = c4_ctx::c4_core::Director::SCHEDULER_AGENT.to_string();
    let Some(agent) = root.iter("item").find(|i| i.child_text("id").map(str::trim) == Some(wanted.as_str())) else { return out };
    let Some(values) = agent.child("state_values") else { return out };
    for v in values.children_named("value") {
        if v.attr("name") != Some("entry_data") {
            continue;
        }
        let Ok(tree) = Element::parse(v.text.trim()) else { continue };
        out.extend(entries_in(&tree));
    }
    out
}
/// The entries in an answer of the Scheduler, or in what it keeps.
fn entries_in(root: &Element) -> HashMap<i64, String> {
    root.iter("entry").filter_map(|e| Some((e.child_text("eventid")?.trim().parse().ok()?, e.child_text("description").unwrap_or("").trim().to_string()))).collect()
}

/// The sentence for an event, as close to Composer's as the data allows.
fn event_label(
    device_id: i64,
    event_id: i64,
    names: &Names,
    declared: &HashMap<(i64, i64), (String, String)>,
    schedules: &HashMap<i64, String>,
) -> (String, bool) {
    if device_id == c4_ctx::c4_core::Director::SCHEDULER_AGENT {
        if let Some(desc) = schedules.get(&event_id) {
            return (format!("When scheduled event '{desc}' executes"), true);
        }
    }
    if let Some((name, description)) = declared.get(&(device_id, event_id)) {
        let text = if description.is_empty() { name } else { description };
        if !text.is_empty() {
            // Driver event descriptions use NAME for the device.
            let label = names.label(device_id);
            return (replace_word(text, "NAME", &label), true);
        }
    }
    (format!("Event {event_id}"), false)
}

/// Replace `word` where it stands alone (not inside a longer word).
pub fn replace_word(text: &str, word: &str, with: &str) -> String {
    let mut out = String::with_capacity(text.len() + with.len());
    let mut rest = text;
    while let Some(pos) = rest.find(word) {
        let before_ok = rest[..pos].chars().next_back().map_or(true, |c| !c.is_alphanumeric() && c != '_');
        let after = &rest[pos + word.len()..];
        let after_ok = after.chars().next().map_or(true, |c| !c.is_alphanumeric() && c != '_');
        out.push_str(&rest[..pos]);
        out.push_str(if before_ok && after_ok { with } else { word });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// One step with what is inside it. `lines` are the sentences of the whole script from top to bottom.
fn step_json(step: &decode::CodeItem, names: &Names, uses: &mut Vec<i64>, lines: &mut std::vec::IntoIter<String>) -> Value {
    if step.device > 0 {
        uses.push(step.device);
    }
    let kind = match step.kind {
        1 => "command",
        2 => "if",
        3 => "while",
        4 => "else",
        5 => "note",
        _ => "other",
    };
    let display = if let Some(l) = lines.next().filter(|l| !l.is_empty()) {
        l
    } else if !step.display.trim().is_empty() {
        step.display.trim().to_string()
    } else if let Some(cmd) = &step.command {
        format!("{cmd} on {}", names.label(step.device))
    } else {
        kind.to_string()
    };
    let children: Vec<Value> = step.subitems.iter().map(|s| step_json(s, names, uses, lines)).collect();
    json!({
        "id": step.id,
        "kind": kind,
        "display": display,
        "enabled": step.enabled,
        "device_id": step.device,
        "device": if step.device > 0 { names.label(step.device) } else { String::new() },
        "command": step.command,
        "children": children,
    })
}

/// `programming`: every event that has a script, with the whole script, and (with
/// `all: true`) every event the project declares even when nothing is programmed on it.
/// `quick: true` answers at once with the texts the controller keeps: no names of events and none of the program's sentences,
/// which take one question to every device that has a script.
pub async fn programming(ctx: &Ctx, args: &Args) -> AreaResult {
    let quick = args.bool_or("quick", false)?;
    let include_empty = args.bool_or("all", false)? && !quick;
    let d = ctx.director().await?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let reply = d.get_code_items().await?.check()?;
    let events = decode::code_events(&reply.root);
    // Event names live only in the full item list. It is big, so it is kept for a while.
    let full = if quick { Err(c4_ctx::AreaError::not_found("not read yet")) } else { ctx
        .cached("tools:items_full", std::time::Duration::from_secs(180), || async {
            Ok(d.get_items(None).await?.check()?.root.clone())
        })
        .await };
    let (declared, mut schedules, names_error) = match &full {
        Ok(root) => (declared_events(root), scheduler_entries(root), None),
        Err(e) => (HashMap::new(), HashMap::new(), (!quick).then(|| e.to_string())),
    };
    // The item list keeps the schedules of the last restart; the Scheduler knows the ones of now.
    if !quick {
        if let Ok(r) = d.get_schedules().await.and_then(|r| r.check()) {
            let now = entries_in(&r.root);
            if !now.is_empty() { schedules = now }
        }
    }

    // The sentences of the Programming page. Without them the text the controller keeps has to do.
    let mut words = if quick { HashMap::new() } else { c4_area_find::words(ctx).await.unwrap_or_else(|e| { tracing::warn!("all programming: {}", e.message); HashMap::new() }) };

    let mut out = Vec::new();
    let mut steps_total = 0usize;
    let mut with_code = 0usize;
    let mut seen: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
    for ev in &events {
        seen.insert((ev.device_id, ev.event_id));
        let count = ev.count_steps();
        if count == 0 && !include_empty {
            continue;
        }
        let (mut label, mut named) = event_label(ev.device_id, ev.event_id, &names, &declared, &schedules);
        let (title, lines) = words.remove(&(ev.device_id, ev.event_id)).unwrap_or_default();
        if !title.is_empty() { (label, named) = (title, true) }
        let mut lines = if lines.len() == count { lines } else { vec![] }.into_iter();
        let mut uses = Vec::new();
        let steps: Vec<Value> = ev.steps.iter().map(|s| step_json(s, &names, &mut uses, &mut lines)).collect();
        uses.sort_unstable();
        uses.dedup();
        if count > 0 {
            with_code += 1;
        }
        steps_total += count;
        out.push(json!({
            "device_id": ev.device_id,
            "device": names.name(ev.device_id),
            "kind": names.kind(ev.device_id),
            "in_tree": names.get(ev.device_id).is_some(),
            "room_id": names.room_id(ev.device_id),
            "room": names.room(ev.device_id),
            "event_id": ev.event_id,
            "event": label,
            "named": named,
            "step_count": count,
            "steps": steps,
            "uses": uses,
        }));
    }
    if include_empty {
        let mut extra: Vec<(&(i64, i64), &(String, String))> =
            declared.iter().filter(|(k, _)| !seen.contains(k)).collect();
        extra.sort_by_key(|(k, _)| **k);
        for ((device_id, event_id), _) in extra {
            let (label, named) = event_label(*device_id, *event_id, &names, &declared, &schedules);
            out.push(json!({
                "device_id": device_id, "device": names.name(*device_id), "kind": names.kind(*device_id),
                "in_tree": names.get(*device_id).is_some(),
                "room_id": names.room_id(*device_id), "room": names.room(*device_id),
                "event_id": event_id, "event": label, "named": named,
                "step_count": 0, "steps": [], "uses": [],
            }));
        }
    }
    Ok(json!({
        "quick": quick,
        "events": out,
        "events_with_code": with_code,
        "events_total": events.len(),
        "events_declared": declared.len(),
        "names_error": names_error,
        "steps": steps_total,
        "bytes": reply.raw.len(),
    }))
}

/// `items`: every item of the project as a flat list (id, name, kind, room), for pickers.
pub async fn items_list(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let list: Vec<Value> = items
        .all()
        .into_iter()
        .map(|n| {
            json!({
                "id": n.id, "parent": n.parent, "name": n.name, "kind": names.kind(n.id), "room": names.room(n.id),
                "driver_file": n.driver_file, "proxy": n.proxy,
            })
        })
        .collect();
    Ok(json!({ "count": list.len(), "items": list }))
}

/// The plain name of a Director variable type number.
pub fn variable_type_name(t: i64) -> &'static str {
    match t {
        1 => "String",
        2 => "Number",
        3 => "Float",
        4 => "Boolean",
        5 => "Level",
        6 => "State",
        7 => "Date",
        8 => "Time",
        9 => "Room",
        10 => "Media",
        11 => "List",
        12 => "Number (large)",
        13 => "XML",
        14 => "Device",
        15 => "Color",
        _ => "Other",
    }
}

/// A value as it may be shown: a password or key never is.
fn shown(name: &str, value: &str) -> String {
    if redact::is_secret(name) && !value.is_empty() { redact::HIDDEN.to_string() } else { redact::text(value) }
}

/// `variables`: every variable of every device, hidden and read-only ones included, with
/// its value right now.
pub async fn variables(ctx: &Ctx, a: &Args) -> AreaResult {
    let low = |k: &str| -> AreaResult<Option<String>> { Ok(a.opt_str(k)?.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty())) };
    let (device, room, text) = (a.opt_i64("device")?, low("room")?, low("text")?);
    let d = ctx.director().await?;
    let items = ctx.items().await?;
    let names = Names::new(&items);
    // A device and its parts are one thing for a person: what is asked of the one is told of all.
    let family: Option<HashSet<i64>> = match device {
        None => None,
        Some(id) => {
            let way = items.path(id);
            let whole = way.iter().rev().find(|n| n.item_type != item_type::PROXY).ok_or_else(|| c4_ctx::AreaError::not_found(format!("There is no item {id} in this project.")))?;
            Some(if matches!(whole.item_type, item_type::DRIVER) { whole.walk().iter().map(|n| n.id).collect() } else { [id].into() })
        }
    };
    let reply = d.get_variables(false).await?.check()?;
    let mut vars = decode::variables(&reply.root);
    let all = vars.len();
    vars.retain(|v| {
        family.as_ref().is_none_or(|f| f.contains(&v.device_id))
            && room.as_ref().is_none_or(|r| names.room(v.device_id).to_lowercase() == *r)
            && text.as_ref().is_none_or(|t| v.name.to_lowercase().contains(t) || names.name(v.device_id).to_lowercase().contains(t))
    });
    crate::events::remember(vars.iter().map(|v| ((v.device_id, v.variable_id), shown(&v.name, &v.value))));
    let mut hidden = 0usize;
    let rows: Vec<Value> = vars
        .iter()
        .map(|v| {
            if v.hidden {
                hidden += 1;
            }
            json!({
                "device_id": v.device_id,
                "device": names.name(v.device_id),
                "kind": names.kind(v.device_id),
                "in_tree": names.get(v.device_id).is_some(),
                "room": names.room(v.device_id),
                "variable_id": v.variable_id,
                "name": v.name,
                "type": v.var_type,
                "type_name": variable_type_name(v.var_type),
                "readonly": v.readonly,
                "hidden": v.hidden,
                "description": v.description,
                "value": shown(&v.name, &v.value),
            })
        })
        .collect();
    Ok(json!({ "count": rows.len(), "of": all, "hidden": hidden, "variables": rows, "bytes": reply.raw.len() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_token_is_replaced_only_as_a_word() {
        assert_eq!(replace_word("When NAME is selected", "NAME", "Den->TV"), "When Den->TV is selected");
        assert_eq!(replace_word("RENAME NAMES NAME", "NAME", "x"), "RENAME NAMES x");
        assert_eq!(replace_word("NAME", "NAME", "x"), "x");
        assert_eq!(replace_word("nothing", "NAME", "x"), "nothing");
    }

    #[test]
    fn type_names() {
        assert_eq!(variable_type_name(2), "Number");
        assert_eq!(variable_type_name(4), "Boolean");
        assert_eq!(variable_type_name(99), "Other");
    }
}
