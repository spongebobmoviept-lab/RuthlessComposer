//! The way back of the older tools (`add_room`, `move_code_item`, ..), so that `c4_undo` takes back what they did, or says
//! that it cannot be taken back.
//!
//! A tool that an op of an area can do for it runs that op ([`through`]), and the program keeps the step. For the others
//! [`before`] looks how things are, and [`after`] keeps the step, once in [`Server::call_tool`](crate::Server::call_tool).

use crate::{Out, Server};
use c4_ctx::c4_core::decode;
use c4_ctx::{json, AreaResult, Args, Call, Step, Value};

/// What Undo can say about a tool that writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// It can be taken back.
    Back,
    /// It cannot, and why.
    Never(&'static str),
    /// It changes nothing that was there.
    Nothing,
}

/// `None`: nobody wrote it down yet.
pub(crate) fn way(tool: &str) -> Option<Way> {
    Some(match tool {
        "add_site" | "add_building" | "add_floor" | "add_room" | "add_device" | "add_device_smart" | "edit_item_name" | "remove_item" | "move_item"
        | "add_variable" | "modify_variable" | "rename_variable"
        | "add_code_item_command" | "add_code_item_scene" | "add_code_item_setvar" | "add_code_item_if" | "update_code_item" | "move_code_item" | "set_code_item_creator"
        | "enable_code_item" | "remove_code_item"
        | "add_binding" | "remove_binding" | "add_schedule" | "modify_schedule" | "delete_schedule" | "set_project_setting" => Way::Back,
        "edit_item_data" => Way::Never("the program has no way to write the data that was there back"),
        "edit_scene" => Way::Never("controllers do not take a whole scene back; its lights and buttons can be set again one by one"),
        "remove_variable" => Way::Never("the lines and conditions that used the variable went with it"),
        "save_project" | "execute_event" => Way::Nothing,
        _ => return None,
    })
}

/// Runs the op that does the same as a tool, when this build has it. Its step is in the undo list then, or its mark.
pub(super) async fn through(s: &Server, area: &'static str, op: &'static str, args: Value) -> AreaResult<Option<Value>> {
    if s.program().find(area, op).is_err() {
        return Ok(None);
    }
    let mut v = s.program().run(area, op, args, s.op_run()).await?;
    super::items_changed(s);
    let undo = v["undo"].as_array().is_some_and(|u| !u.is_empty());
    if let Some(o) = v.as_object_mut() {
        o.remove("undo");
        o.remove("undo_title");
    }
    Ok(Some(json!({ "ok": true, "verified": true, "by": format!("{area}/{op}"), "new_id": v["id"], "result": v, "undo": if undo { json!(ONE_STEP) } else { Value::Null } })))
}
/// These run an op, which counts as a change itself.
pub(crate) fn by_an_op(tool: &str) -> bool {
    matches!(tool, "add_site" | "add_building" | "add_floor" | "add_room" | "add_device" | "add_device_smart" | "remove_item" | "remove_variable" | "delete_schedule")
}
const ONE_STEP: &str = "one step (c4_undo)";

/// How things are before a tool changes them.
#[derive(Default)]
pub(crate) struct Was(Option<Value>);

async fn read(s: &Server, area: &str, op: &str, args: Value) -> Option<Value> {
    s.program().run(area, op, args, s.op_run()).await.ok()
}
async fn script(s: &Server, a: &Args) -> Option<Value> {
    s.ctx().invalidate("programming:");
    read(s, "programming", "script", json!({ "device": a.i64("id_device").ok()?, "event": a.i64("id_event").ok()? })).await
}
async fn entry(s: &Server, id: i64) -> Option<Value> {
    read(s, "agents", "schedule", json!({})).await?["entries"].as_array()?.iter().find(|e| e["event_id"] == json!(id)).cloned()
}
/// The connections of these devices as calls that make them: output, input, class.
async fn joined(s: &Server, devices: &[i64]) -> Option<Vec<Value>> {
    let d = s.ctx().director().await.ok()?;
    let mut out: Vec<Value> = Vec::new();
    for id in devices {
        for b in decode::bindings(&d.get_bindings_by_device(*id).await.ok()?.check().ok()?.root) {
            for e in &b.bound {
                let (here, there) = ((b.device_id, b.binding_id), (e.device_id, e.binding_id));
                let (o, i) = if b.provider { (here, there) } else { (there, here) };
                let call = json!({ "device": o.0, "binding": o.1, "to_device": i.0, "to_binding": i.1, "class": e.classes.first() });
                if !out.iter().any(|c| ends(c) == ends(&call)) {
                    out.push(call);
                }
            }
        }
    }
    Some(out)
}
fn ends(c: &Value) -> [Option<i64>; 4] {
    ["device", "binding", "to_device", "to_binding"].map(|k| c[k].as_i64())
}
fn devices(tool: &str, a: &Args) -> Vec<i64> {
    let keys: &[&str] = if tool == "add_binding" { &["prov_dev", "cons_dev"] } else { &["id_device"] };
    keys.iter().filter_map(|k| a.i64(k).ok()).collect()
}
/// `set_project` for a setting as it is now.
async fn setting(s: &Server, a: &Args) -> Option<Value> {
    let d = s.ctx().director().await.ok()?;
    let of = |r: &c4_ctx::c4_core::Response, tag: &str| r.root.iter(tag).next().map(|e| e.text.trim().to_string());
    let name = a.str("setting").ok()?.trim().to_ascii_lowercase();
    Some(match name.as_str() {
        "country" => {
            let r = d.get_country().await.ok()?.check().ok()?;
            json!({ "field": name, "value": of(&r, "country_code")?, "value2": of(&r, "country_name")? })
        }
        "locale" => {
            let r = d.get_locale().await.ok()?.check().ok()?;
            json!({ "field": name, "value": of(&r, "locale")?, "value2": of(&r, "secondary_locale")?, "value3": of(&r, "encoding")? })
        }
        _ => json!({ "field": name }),
    })
}

/// Looks how things are. What cannot be read makes a change that cannot be taken back, never an error.
pub(crate) async fn before(s: &Server, tool: &str, a: &Args) -> Was {
    if way(tool) != Some(Way::Back) {
        return Was::default();
    }
    Was(match tool {
        t if t.contains("code_item") => script(s, a).await,
        "add_binding" | "remove_binding" => joined(s, &devices(tool, a)).await.map(Value::Array),
        "modify_schedule" => {
            let id = a.str("entry_xml").ok().and_then(|x| c4_ctx::c4_core::Element::parse(x).ok()).and_then(|e| e.child_text("eventid")?.trim().parse().ok());
            match id {
                Some(id) => entry(s, id).await,
                None => None,
            }
        }
        "set_project_setting" => setting(s, a).await,
        "move_item" => s.ctx().items_fresh().await.ok().and_then(|items| {
            let id = a.i64("id_item").ok()?;
            let n = items.by_id(id)?;
            let sibs = &items.by_id(n.parent)?.children;
            let at = sibs.iter().position(|c| c.id == id)?;
            // Agents stand among the places of a project and are in no place themselves.
            let next = sibs[at + 1..].iter().find(|c| c.item_type != c4_ctx::c4_core::item_type::AGENT).map(|c| c.id);
            Some(json!({ "id": id, "parent": n.parent, "before": next }))
        }),
        _ => None,
    })
}

/// The calls that take it back, or why there are none. `None`: nothing was changed.
async fn calls(s: &Server, tool: &str, a: &Args, was: Was, out: &Value) -> Option<Result<Vec<Call>, &'static str>> {
    const UNKNOWN: &str = "the program could not note how it was before";
    let one = |area: &str, op: &str, args: Value| Some(Ok(vec![Call::new(area, op, args)]));
    let id = |k: &str| a.i64(k).unwrap_or(0);
    let new = out["new_id"].as_i64();
    match (tool, was.0) {
        ("add_site" | "add_building" | "add_floor" | "add_room" | "add_device" | "add_device_smart", _) => match new {
            Some(n) => {
                let all: Vec<i64> = s.ctx().items_fresh().await.ok().and_then(|i| Some(i.by_id(n)?.walk().iter().map(|x| x.id).collect())).unwrap_or_else(|| vec![n]);
                one("system", "remove", json!({ "ids": [n], "added": all }))
            }
            None => Some(Err(UNKNOWN)),
        },
        ("edit_item_name", _) if out["old_name"].as_str() == a.str("name").ok() => None,
        ("edit_item_name", _) => one("system", "rename", json!({ "id": id("id_item"), "name": out["old_name"] })),
        ("move_item", Some(w)) => {
            let now = before(s, tool, a).await.0;
            if now.as_ref() == Some(&w) { None } else { one("system", "move", w) }
        }
        ("add_variable", _) => match new {
            Some(n) => one("agents", "variable_remove", json!({ "variable_id": n })),
            None => Some(Err(UNKNOWN)),
        },
        ("rename_variable", _) if out["old_name"].as_str() == a.str("name").ok() => None,
        ("rename_variable", _) => one("agents", "variable_rename", json!({ "variable_id": id("variable_id"), "name": out["old_name"] })),
        ("modify_variable", _) => {
            let what = a.str("param").unwrap_or("").trim().to_ascii_lowercase();
            let old = out["before"].as_str()?;
            if Some(old) == a.str("value").ok() {
                None
            } else if what == "description" && old.trim().is_empty() {
                Some(Err("the controller never empties a description again"))
            } else {
                one("agents", "variable_set", json!({ "variable_id": id("variable_id"), what: old }))
            }
        }
        (t, Some(old)) if t.contains("code_item") => match script(s, a).await {
            Some(now) if now["mark"] == old["mark"] => None,
            Some(now) => one("programming", "restore", json!({ "device": id("id_device"), "event": id("id_event"), "script": old["lines"], "expect": now["mark"] })),
            None => Some(Err("the program could not read the script again")),
        },
        ("add_binding" | "remove_binding", Some(Value::Array(old))) => {
            let Some(now) = joined(s, &devices(tool, a)).await else { return Some(Err(UNKNOWN)) };
            let not_in = |l: &[Value], c: &Value| !l.iter().any(|x| ends(x) == ends(c));
            let mut back: Vec<Call> = now.iter().filter(|c| not_in(&old, c)).map(|c| {
                // Named from its input, as the connections area does.
                Call::new("connections", "disconnect", json!({ "device": c["to_device"], "binding": c["to_binding"], "from_device": c["device"], "from_binding": c["binding"] }))
            }).collect();
            back.extend(old.iter().filter(|c| not_in(&now, c)).map(|c| Call::new("connections", "connect", c.clone())));
            (!back.is_empty()).then_some(Ok(back))
        }
        ("add_schedule", _) => match new {
            Some(n) => one("agents", "schedule_delete", json!({ "event_id": n })),
            None => Some(Err(UNKNOWN)),
        },
        ("modify_schedule", Some(old)) => {
            let now = entry(s, old["event_id"].as_i64().unwrap_or(0)).await;
            let mut args = json!({});
            for k in ["event_id", "name", "enabled", "offset", "offset_minutes", "randomize", "start_date", "start_period", "start_weekday", "frequency", "rate", "daymask", "end_date"] {
                args[k] = old[k].clone();
            }
            let same = now.is_some_and(|n| args.as_object().unwrap().iter().all(|(k, v)| n[k] == *v));
            if same { None } else { one("agents", "schedule_save", args) }
        }
        ("set_project_setting", Some(mut w)) => {
            if out["before"] == out["now"] {
                return None;
            }
            match w["field"].as_str().unwrap_or("") {
                "timezone" => return Some(Err("the controller would restart once more")),
                "ssl_only" => return Some(Err("the program has no call that sets it back")),
                "country" | "locale" => {}
                _ => w["value"] = out["before"].clone(),
            }
            one("system", "set_project", w)
        }
        _ => Some(Err(UNKNOWN)),
    }
}

/// Keeps the step of a tool that worked, and says in its answer whether it can be taken back.
pub(crate) async fn after(s: &Server, tool: &str, title: &str, a: &Args, was: Was, out: &mut Out, project: u64) {
    let Out::Json(v) = out else { return };
    // An op did it, and its step is there already.
    if v["by"].is_string() {
        return;
    }
    let done = match way(tool) {
        Some(Way::Nothing) => return,
        Some(Way::Never(why)) => Some(Err(why)),
        Some(Way::Back) => calls(s, tool, a, was, v).await,
        None => Some(Err("this tool does not say how")),
    };
    let named = ["name", "description", "command"].iter().find_map(|k| a.str(k).ok()).map(str::trim).filter(|n| !n.is_empty());
    let title = named.map_or_else(|| title.to_string(), |n| format!("{title}: {n}"));
    let step = match done {
        None => return,
        Some(Ok(back)) => {
            v["undo"] = json!(ONE_STEP);
            // Nothing to do it again with: these tools are not ops.
            Step { title, back, again: vec![], by_ai: true, stays: vec![] }
        }
        Some(Err(why)) => {
            v["no_undo"] = json!(why);
            Step::mark(title, why.into(), true)
        }
    };
    s.program().keep(step, project).await;
}
