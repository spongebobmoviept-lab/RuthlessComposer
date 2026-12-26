//! Programming: read the scripts, add, change, move, switch off and remove steps.

use super::{canon, director, format_param, handler, read_reply, tool, wants_xml, write_reply, Proof};
use crate::model::{self, Names};
use crate::schema::{bool_, int, str_};
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{decode, Director, Element, Response};
use c4_ctx::{json, AreaError, AreaResult, Args};

pub(super) fn tools() -> Vec<Tool> {
    let dev = int("id_device", "Device (or agent) that owns the event").req();
    let ev = int("id_event", "Event id on that device").req();
    let step = || int("id_codeitem", "Id of the step").req();
    vec![
        tool!(
            "get_programming",
            "programming",
            Read,
            "Programming as text",
            "The controller's programming as readable, nested text: every event that has a script, with its steps worded like Composer's programming view (device, variable and event names filled in). Narrow with id_device. format json gives the same as structured data.",
            [
                int("id_device", "Only the events of this device or agent id"),
                bool_("include_empty", "Also list events that have no steps").default(false),
                str_("format", "text (default) or json").default("text").one_of(&["text", "json"]),
            ],
            get_programming
        ),
        tool!(
            "get_code_items",
            "programming",
            Read,
            "All programming (raw)",
            "Every event's code items as the Director sends them (GetAllCodeItems). Large; get_programming is the readable form.",
            [format_param()],
            get_code_items
        ),
        tool!(
            "event_code_items",
            "programming",
            Read,
            "The steps of one event",
            "The programming steps of ONE event, for example to read back after a write. A user variable's change event is (100001, variable id).",
            [dev.clone(), ev.clone(), format_param()],
            event_code_items
        ),
        tool!(
            "add_code_item_command",
            "programming",
            Write,
            "Add a device command step",
            "On event (id_device, id_event), add a step that sends <command> to target_device (the device the command acts on; required, or the step has no target). params_xml holds the command's parameters, each as <param><name>LEVEL</name><value type=\"INTEGER\"><static>50</static></value></param>; read driver_info for the commands and parameters a driver has. id_parent nests the step under an IF. Returns the new step id.",
            [
                dev.clone(),
                ev.clone(),
                int("target_device", "Device the command is sent to").req(),
                str_("command", "Command name exactly as the driver spells it").req(),
                str_("params_xml", "The <param> elements of the command").default(""),
                str_("display", "Label shown in the script; empty = the command name").default(""),
                int("id_parent", "Step id of the IF to nest under; 0 = top level").default(0),
            ],
            add_code_item_command
        ),
        tool!(
            "add_code_item_scene",
            "programming",
            Write,
            "Add an activate-scene step",
            "Add a step that activates an Advanced Lighting scene. agent_item_id = the item id of the Advanced Lighting agent (list_scenes gives it). Returns the new step id.",
            [
                dev.clone(),
                ev.clone(),
                int("agent_item_id", "Item id of the Advanced Lighting agent").req(),
                int("scene_id", "Scene id").req(),
                str_("display", "Label shown in the script").default(""),
                int("id_parent", "Step id of the IF to nest under; 0 = top level").default(0),
            ],
            add_code_item_scene
        ),
        tool!(
            "add_code_item_setvar",
            "programming",
            Write,
            "Add a set-variable step",
            "Add a variable-assignment step ({var} op value). var_device is the variable's owning device id (100001 for user variables). Returns the new step id.",
            [
                dev.clone(),
                ev.clone(),
                int("variableid", "Variable id").req(),
                int("var_device", "Device that owns the variable").req(),
                str_("value", "The value to assign").req(),
                str_("op", "Operator").default("="),
                str_("vtype", "Value type word").default("int"),
                str_("display", "Label shown in the script").default(""),
                int("id_parent", "Step id of the IF to nest under; 0 = top level").default(0),
            ],
            add_code_item_setvar
        ),
        tool!(
            "add_code_item_if",
            "programming",
            Write,
            "Add an IF step",
            "Add an IF condition step (If {var} op value). var_device is the variable's owning device id. Nest child steps by passing the returned id as their id_parent. There is no AND / OR: nest IFs. Returns the new step id.",
            [
                dev.clone(),
                ev.clone(),
                int("variableid", "Variable id").req(),
                int("var_device", "Device that owns the variable").req(),
                str_("value", "The value to compare with").req(),
                str_("op", "Compare operator").default("=="),
                str_("vtype", "Value type word").default("int"),
                str_("display", "Label shown in the script").default(""),
                int("id_parent", "Step id of the IF to nest under; 0 = top level").default(0),
            ],
            add_code_item_if
        ),
        tool!(
            "update_code_item",
            "programming",
            Write,
            "Replace a step",
            "Replace the command AND the label of an existing step (always pass both: an empty display clears the label). xml_data is a whole <devicecommand> or <deviceconditional> element, as event_code_items (format xml) shows inside <cmdcond>.",
            [
                dev.clone(),
                ev.clone(),
                step(),
                str_("xml_data", "The <devicecommand> or <deviceconditional> element").req(),
                str_("display", "The label").default(""),
                int("id_codeitem_device", "Device the command or condition acts on").default(0),
            ],
            update_code_item
        )
        .destructive()
        .idempotent(),
        tool!(
            "move_code_item",
            "programming",
            Write,
            "Move a step",
            "Move a programming step inside its event. id_new_parent 0 = top level (or an IF step's id to nest it); id_before 0 = put it last, else before that step.",
            [
                dev.clone(),
                ev.clone(),
                step(),
                int("id_new_parent", "Step id of the new parent; 0 = top level").default(0),
                int("id_before", "Put it before this step; 0 = last").default(0),
            ],
            move_code_item
        )
        .idempotent(),
        tool!(
            "set_code_item_creator",
            "programming",
            Write,
            "Set who owns a step",
            "Set which agent or device owns a step (0 = made by the user).",
            [dev.clone(), ev.clone(), step(), int("id_creator", "Creator id; 0 = the user").req()],
            set_code_item_creator
        )
        .idempotent(),
        tool!(
            "enable_code_item",
            "programming",
            Write,
            "Enable or disable a step",
            "Enable or disable a programming step. A disabled step stays in the script and is skipped.",
            [dev.clone(), ev.clone(), step(), bool_("enable", "true = enabled").default(true)],
            enable_code_item
        )
        .idempotent(),
        tool!(
            "remove_code_item",
            "programming",
            Write,
            "Remove a step",
            "Delete a programming step and the steps nested under it.",
            [dev.clone(), ev.clone(), step()],
            remove_code_item
        )
        .destructive()
        .preview(handler!(remove_code_item_preview)),
        tool!(
            "execute_event",
            "programming",
            Write,
            "Run an event's script now",
            "Run an event's programming now on the controller (the Director call is ExecuteCommand). This fires real device commands: lights, locks, audio. Disabled steps are skipped. Nothing in the project is edited.",
            [dev.clone(), ev.clone()],
            execute_event
        )
        .destructive(),
    ]
}

async fn get_programming(s: &Server, a: &Args) -> ToolResult {
    let only = a.opt_i64("id_device")?.map(|d| d.to_string());
    let include_empty = a.bool_or("include_empty", false)?;
    let as_json = match a.str_or("format", "text")?.trim().to_ascii_lowercase().as_str() {
        "text" | "" => false,
        "json" => true,
        other => return Err(AreaError::bad_request(format!("argument 'format' must be text or json, not '{other}'"))),
    };
    let d = director(s).await?;
    let code = d.get_code_items().await?.check()?;
    let mut events = model::decode_events(&code.root, include_empty);
    if let Some(dev) = &only {
        events.retain(|e| e.deviceid.as_deref() == Some(dev.as_str()));
    }
    let steps: usize = events.iter().map(|e| e.step_count).sum();
    if as_json {
        return Ok(Out::Json(json!({
            "events": events.iter().map(model::EventScript::to_json).collect::<Vec<_>>(),
            "event_count": events.len(),
            "step_count": steps,
        })));
    }
    let items = s.ctx().items().await?;
    let mut names = Names {
        items: items
            .flat
            .iter()
            .filter(|i| !i.name.is_empty())
            .map(|i| (i.id.clone(), i.name.clone()))
            .collect(),
        variables: model::var_name_map(&d.get_variables(false).await?.check()?.root),
        // The Composer view of the items carries no events: they are in the full list.
        events: super::agents::full_view(s).await?.events.clone(),
    };
    // Two agents own events that no driver declares: a user variable's change event is
    // (Variables agent, variable id), a schedule's event is (Scheduler, eventid).
    let variables_agent = super::variables::VARIABLES_AGENT.to_string();
    let scheduler = Director::SCHEDULER_AGENT.to_string();
    names.items.entry(variables_agent.clone()).or_insert_with(|| "Variables".to_string());
    let user_vars: Vec<(String, String)> = names
        .variables
        .iter()
        .filter_map(|(k, name)| k.strip_prefix(&format!("{variables_agent},")).map(|id| (id.to_string(), name.clone())))
        .collect();
    for (id, name) in user_vars {
        names
            .events
            .entry((variables_agent.clone(), id))
            .or_insert_with(|| format!("When variable {name} changes"));
    }
    if events.iter().any(|e| e.deviceid.as_deref() == Some(scheduler.as_str())) {
        if let Ok(schedules) = super::agents::schedule_names(&d).await {
            for (id, description) in schedules {
                names
                    .events
                    .entry((scheduler.clone(), id))
                    .or_insert_with(|| format!("Schedule: {description}"));
            }
        }
    }
    let mut text = format!("# {} events with code \u{b7} {steps} steps total", events.len());
    text.push_str(&model::render(&events, &names));
    Ok(Out::Text(text))
}

async fn get_code_items(s: &Server, a: &Args) -> ToolResult {
    let xml = wants_xml(a)?;
    read_reply(director(s).await?.get_code_items().await?, xml)
}

async fn event_code_items(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, xml) = (a.i64("id_device")?, a.i64("id_event")?, wants_xml(a)?);
    read_reply(director(s).await?.get_event_code_items(dev, ev).await?, xml)
}

// ---------------------------------------------------------------------------------------
// read-back helpers

async fn steps_of(d: &Director, dev: i64, ev: i64) -> AreaResult<Vec<decode::CodeItem>> {
    Ok(decode::code_steps(&d.get_event_code_items(dev, ev).await?.check()?.root))
}

/// A step, the id of its parent (0 = top level) and the id of the step after it (0 = it
/// is the last one).
fn locate(steps: &[decode::CodeItem], id: i64, parent: i64) -> Option<(&decode::CodeItem, i64, i64)> {
    for (i, st) in steps.iter().enumerate() {
        if st.id == id {
            return Some((st, parent, steps.get(i + 1).map(|n| n.id).unwrap_or(0)));
        }
        if let Some(found) = locate(&st.subitems, id, st.id) {
            return Some(found);
        }
    }
    None
}

async fn need_step(d: &Director, dev: i64, ev: i64, id: i64) -> AreaResult<decode::CodeItem> {
    let steps = steps_of(d, dev, ev).await?;
    locate(&steps, id, 0).map(|(s, _, _)| s.clone()).ok_or_else(|| {
        AreaError::not_found(format!(
            "Event ({dev}, {ev}) has no step with id {id}. event_code_items shows its steps."
        ))
    })
}

async fn need_parent_step(d: &Director, dev: i64, ev: i64, parent: i64) -> AreaResult<()> {
    if parent != 0 {
        need_step(d, dev, ev, parent).await?;
    }
    Ok(())
}

async fn added(d: &Director, dev: i64, ev: i64, r: Response, id: Option<i64>) -> ToolResult {
    let r = r.check()?;
    let proof = match id {
        None => Proof::no("The Director gave no id for the new step, so nothing was added."),
        Some(id) => {
            let steps = steps_of(d, dev, ev).await?;
            match locate(&steps, id, 0) {
                Some((st, parent, _)) => Proof::yes(format!(
                    "Step {id} reads back in event ({dev}, {ev}){}: '{}'.",
                    if parent == 0 { String::new() } else { format!(" under step {parent}") },
                    st.display
                )),
                None => Proof::no(format!(
                    "The Director answered id {id}, but event ({dev}, {ev}) has no such step."
                )),
            }
        }
    };
    write_reply(&r, id, proof, json!({}))
}

async fn add_code_item_command(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, target) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("target_device")?);
    let command = super::name_arg(a, "command")?;
    let params = a.str_or("params_xml", "")?;
    if !params.trim().is_empty() {
        Element::parse(&format!("<params>{params}</params>"))
            .map_err(|e| AreaError::bad_request(format!("argument 'params_xml' is not valid XML: {e}")))?;
    }
    let (display, parent) = (a.str_or("display", "")?, a.i64_or("id_parent", 0)?);
    let d = director(s).await?;
    need_parent_step(&d, dev, ev, parent).await?;
    let (r, id) = d
        .program_command(dev, ev, target, command, params, display, parent, "", "-1")
        .await?;
    added(&d, dev, ev, r, id).await
}

async fn add_code_item_scene(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev) = (a.i64("id_device")?, a.i64("id_event")?);
    let (agent, scene) = (a.i64("agent_item_id")?, a.i64("scene_id")?);
    let (display, parent) = (a.str_or("display", "")?, a.i64_or("id_parent", 0)?);
    let d = director(s).await?;
    need_parent_step(&d, dev, ev, parent).await?;
    let (r, id) = d.program_scene(dev, ev, agent, scene, display, parent).await?;
    added(&d, dev, ev, r, id).await
}

fn value_text(a: &Args) -> AreaResult<String> {
    let v = a.value("value")?;
    Ok(v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
}

async fn add_code_item_setvar(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev) = (a.i64("id_device")?, a.i64("id_event")?);
    let (var, var_dev, value) = (a.i64("variableid")?, a.i64("var_device")?, value_text(a)?);
    let (op, vtype) = (a.str_or("op", "=")?, a.str_or("vtype", "int")?);
    let (display, parent) = (a.str_or("display", "")?, a.i64_or("id_parent", 0)?);
    let d = director(s).await?;
    need_parent_step(&d, dev, ev, parent).await?;
    let (r, id) = d
        .program_setvar(dev, ev, var, &value, var_dev, op, vtype, display, parent)
        .await?;
    added(&d, dev, ev, r, id).await
}

async fn add_code_item_if(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev) = (a.i64("id_device")?, a.i64("id_event")?);
    let (var, var_dev, value) = (a.i64("variableid")?, a.i64("var_device")?, value_text(a)?);
    let (op, vtype) = (a.str_or("op", "==")?, a.str_or("vtype", "int")?);
    let (display, parent) = (a.str_or("display", "")?, a.i64_or("id_parent", 0)?);
    let d = director(s).await?;
    need_parent_step(&d, dev, ev, parent).await?;
    let (r, id) = d
        .program_if(dev, ev, var, &value, var_dev, op, vtype, display, parent)
        .await?;
    added(&d, dev, ev, r, id).await
}

async fn update_code_item(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, id) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("id_codeitem")?);
    let xml = a.str("xml_data")?;
    let sent = Element::parse(xml)
        .map_err(|e| AreaError::bad_request(format!("argument 'xml_data' is not valid XML: {e}")))?;
    if sent.name != "devicecommand" && sent.name != "deviceconditional" {
        return Err(AreaError::bad_request(
            "argument 'xml_data' must be a whole <devicecommand> or <deviceconditional> element",
        ));
    }
    let (display, target) = (a.str_or("display", "")?, a.i64_or("id_codeitem_device", 0)?);
    let d = director(s).await?;
    let before = need_step(&d, dev, ev, id).await?;
    let r = d.update_code_item(dev, ev, id, xml, display, target).await?.check()?;
    let proof = match need_step(&d, dev, ev, id).await {
        Err(_) => Proof::no(format!("Step {id} cannot be read back after the change.")),
        Ok(now) => {
            let same_cmd = Element::parse(&now.cmdcond_xml).map(|e| canon(&e) == canon(&sent)).unwrap_or(false);
            if same_cmd && now.display == display {
                Proof::yes(format!("Step {id} reads back with the new command and the label '{display}'."))
            } else if now.cmdcond_xml == before.cmdcond_xml && now.display == before.display && !same_cmd {
                Proof::no(format!("The Director accepted the call, but step {id} did not change."))
            } else {
                Proof::unknown(format!(
                    "Step {id} changed; it now reads label '{}' and a command stored in the Director's own form. Compare it with event_code_items.",
                    now.display
                ))
            }
        }
    };
    write_reply(&r, None, proof, json!({ "before": { "display": before.display, "cmdcond": before.cmdcond_xml } }))
}

async fn move_code_item(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, id) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("id_codeitem")?);
    let (parent, before) = (a.i64_or("id_new_parent", 0)?, a.i64_or("id_before", 0)?);
    if parent == id || before == id {
        return Err(AreaError::bad_request("A step cannot be moved under or before itself."));
    }
    let d = director(s).await?;
    let me = need_step(&d, dev, ev, id).await?;
    need_parent_step(&d, dev, ev, parent).await?;
    if parent != 0 && locate(&me.subitems, parent, id).is_some() {
        return Err(AreaError::bad_request("A step cannot be moved under one of its own nested steps."));
    }
    if before != 0 {
        need_step(&d, dev, ev, before).await?;
    }
    let r = d.move_code_item(dev, ev, id, parent, before).await?.check()?;
    let steps = steps_of(&d, dev, ev).await?;
    let proof = match locate(&steps, id, 0) {
        None => Proof::no(format!("Step {id} cannot be read back after the move.")),
        Some((_, now_parent, now_next)) if now_parent == parent && now_next == before => Proof::yes(format!(
            "Step {id} now sits {} and {}.",
            if parent == 0 { "at the top level".to_string() } else { format!("under step {parent}") },
            if before == 0 { "is the last one there".to_string() } else { format!("comes before step {before}") }
        )),
        Some((_, now_parent, now_next)) => Proof::no(format!(
            "The Director accepted the call, but step {id} sits under {now_parent} before {now_next} (0 = top level / last), not under {parent} before {before}."
        )),
    };
    write_reply(&r, None, proof, json!({}))
}

async fn set_code_item_creator(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, id, creator) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("id_codeitem")?, a.i64("id_creator")?);
    let d = director(s).await?;
    let before = need_step(&d, dev, ev, id).await?;
    let r = d.update_code_item_creator(dev, ev, id, creator).await?.check()?;
    let after = need_step(&d, dev, ev, id).await.map(|s| s.creator.to_string()).unwrap_or_default();
    let proof = Proof::compare(&format!("The creator of step {id}"), &before.creator.to_string(), &after, &creator.to_string());
    write_reply(&r, None, proof, json!({}))
}

async fn enable_code_item(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, id, enable) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("id_codeitem")?, a.bool_or("enable", true)?);
    let d = director(s).await?;
    need_step(&d, dev, ev, id).await?;
    let r = d.enable_code_item(dev, ev, id, enable).await?.check()?;
    let word = |on: bool| if on { "enabled" } else { "disabled" };
    let proof = match need_step(&d, dev, ev, id).await {
        Ok(now) if now.enabled == enable => Proof::yes(format!("Step {id} reads back {}.", word(enable))),
        Ok(now) => Proof::no(format!(
            "The Director accepted the call, but step {id} is still {}.",
            word(now.enabled)
        )),
        Err(_) => Proof::no(format!("Step {id} cannot be read back after the change.")),
    };
    write_reply(&r, None, proof, json!({}))
}

async fn remove_code_item_preview(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, id) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("id_codeitem")?);
    let st = need_step(&director(s).await?, dev, ev, id).await?;
    let nested = st.count_nested();
    Ok(Out::Text(format!(
        "This would delete step {id} '{}' of event ({dev}, {ev}){} for good.",
        st.display,
        if nested > 0 { format!(" and the {nested} steps nested under it") } else { String::new() }
    )))
}

async fn remove_code_item(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev, id) = (a.i64("id_device")?, a.i64("id_event")?, a.i64("id_codeitem")?);
    let d = director(s).await?;
    let before = need_step(&d, dev, ev, id).await?;
    let r = d.remove_code_item(dev, ev, id).await?.check()?;
    let steps = steps_of(&d, dev, ev).await?;
    let proof = match locate(&steps, id, 0) {
        None => Proof::yes(format!("Step {id} is gone from event ({dev}, {ev}).")),
        Some(_) => Proof::no(format!("The Director accepted the call, but step {id} is still there.")),
    };
    write_reply(
        &r,
        None,
        proof,
        json!({ "removed": { "id": id, "display": before.display, "nested_steps": before.count_nested(), "cmdcond": before.cmdcond_xml } }),
    )
}

async fn execute_event(s: &Server, a: &Args) -> ToolResult {
    let (dev, ev) = (a.i64("id_device")?, a.i64("id_event")?);
    let d = director(s).await?;
    let steps = steps_of(&d, dev, ev).await?;
    if steps.is_empty() {
        return Err(AreaError::not_found(format!(
            "Event ({dev}, {ev}) has no steps, so there is nothing to run."
        )));
    }
    let r = d.execute_command(dev, ev).await?.check()?;
    let count: usize = steps.iter().map(|s| 1 + s.count_nested()).sum();
    write_reply(
        &r,
        None,
        Proof::unknown("The Director accepted the run. What the devices did cannot be read back from here; watch_events or the devices' variables show it."),
        json!({ "steps_in_script": count, "note": "The script ran on the controller. Nothing in the project was edited." }),
    )
}
