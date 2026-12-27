//! Variables: read them, add, change, rename and remove the user-made ones.

use super::{director, format_param, handler, name_arg, read_reply, tool, wants_xml, write_reply, Proof};
use crate::schema::{bool_, int, str_};
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{decode, variable_type, Director};
use c4_ctx::{json, AreaError, AreaResult, Args};

/// The Variables agent: the device that owns every user-made variable.
pub(crate) const VARIABLES_AGENT: i64 = 100001;

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool!(
            "get_variables",
            "variables",
            Read,
            "All variables (raw)",
            "Current device variables as the Director sends them. Large on a real project; list_variables is the lighter, filtered form.",
            [format_param().default("xml")],
            get_variables
        ),
        tool!(
            "list_variables",
            "variables",
            Read,
            "List variables",
            "Current variables as rows: device_id, variable_id, name, type, value, readonly, hidden, description. useronly=true returns only the user-made ones (the Variables agent, device 100001). Narrow with iddevice or name_contains.",
            [
                bool_("useronly", "Only the user-made variables").default(false),
                int("iddevice", "Only the variables of this device id"),
                str_("name_contains", "Only variables whose name contains this text (case ignored)"),
            ],
            list_variables
        ),
        tool!(
            "add_variable",
            "variables",
            Write,
            "Add a variable",
            "Create a project variable; returns its new id. vtype: 1 string, 2 number, 3 float, 4 boolean, 5 level, 6 state, 7 date, 8 time, 9 room, 10 media, 11 list, 12 ulong, 13 xml, 14 device, 15 color. The variable's change event for programming is (100001, the new id).",
            [
                str_("name", "Name of the variable").req(),
                str_("value", "Starting value").default("0"),
                int("vtype", "Variable type number").default(variable_type::NUMBER),
                bool_("readonly", "Read-only for the user").default(false),
                str_("description", "Description").default(""),
            ],
            add_variable
        ),
        tool!(
            "modify_variable",
            "variables",
            Write,
            "Change a variable",
            "Change an existing user variable. param is \"value\" (set the value) or \"description\" (set the description): the only two things the Director changes.",
            [
                int("variable_id", "Id of the user variable").req(),
                str_("param", "What to change").req().one_of(&["value", "description"]),
                str_("value", "The new value or description").req(),
            ],
            modify_variable
        )
        .idempotent(),
        tool!(
            "rename_variable",
            "variables",
            Write,
            "Rename a variable",
            "Rename a user variable. Programming that uses it keeps working: it refers to the id.",
            [int("variable_id", "Id of the user variable").req(), str_("name", "The new name").req()],
            rename_variable
        )
        .idempotent(),
        tool!(
            "remove_variable",
            "variables",
            Write,
            "Remove a variable",
            "Delete a user variable. Programming that uses it stops working. This cannot be undone.",
            [int("variable_id", "Id of the user variable").req()],
            remove_variable
        )
        .destructive()
        .preview(handler!(remove_variable_preview)),
    ]
}

async fn get_variables(s: &Server, a: &Args) -> ToolResult {
    let xml = match a.opt_str("format")? {
        None => true,
        Some(_) => wants_xml(a)?,
    };
    read_reply(director(s).await?.get_variables(false).await?, xml)
}

async fn list_variables(s: &Server, a: &Args) -> ToolResult {
    let useronly = a.bool_or("useronly", false)?;
    let device = a.opt_i64("iddevice")?;
    let needle = a.opt_str("name_contains")?.map(str::to_lowercase).filter(|n| !n.is_empty());
    let d = director(s).await?;
    let r = match device {
        Some(dev) if !useronly => d.get_variables_by_device(dev).await?,
        _ => d.get_variables(useronly).await?,
    }
    .check()?;
    let rows: Vec<decode::Variable> = decode::variables(&r.root)
        .into_iter()
        .filter(|v| device.is_none_or(|dev| v.device_id == dev))
        .filter(|v| needle.as_ref().is_none_or(|n| v.name.to_lowercase().contains(n)))
        .collect();
    Ok(Out::Json(json!({ "total": rows.len(), "variables": rows })))
}

/// The user-made variables, read now.
pub(crate) async fn user_variables(d: &Director) -> AreaResult<Vec<decode::Variable>> {
    Ok(decode::variables(&d.get_variables(true).await?.check()?.root))
}

async fn user_variable(d: &Director, id: i64) -> AreaResult<Option<decode::Variable>> {
    Ok(user_variables(d)
        .await?
        .into_iter()
        .find(|v| v.variable_id == id && (v.device_id == VARIABLES_AGENT || v.device_id == 0)))
}

async fn need_variable(d: &Director, id: i64) -> AreaResult<decode::Variable> {
    user_variable(d, id).await?.ok_or_else(|| {
        AreaError::not_found(format!(
            "There is no user variable with id {id}. list_variables with useronly=true shows them."
        ))
    })
}

async fn add_variable(s: &Server, a: &Args) -> ToolResult {
    let name = name_arg(a, "name")?;
    let value = match a.get("value") {
        None => "0".to_string(),
        Some(v) => v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()),
    };
    let vtype = a.i64_or("vtype", variable_type::NUMBER)?;
    if !(1..=15).contains(&vtype) {
        return Err(AreaError::bad_request("argument 'vtype' must be a variable type number, 1 to 15"));
    }
    let readonly = a.bool_or("readonly", false)?;
    let description = a.str_or("description", "")?;
    let d = director(s).await?;
    let before: Vec<i64> = user_variables(&d).await?.iter().map(|v| v.variable_id).collect();
    let (r, id) = d.add_variable(name, &value, vtype, readonly, description).await?;
    let r = r.check()?;
    let now = user_variables(&d).await?;
    let found = match id {
        Some(id) => now.iter().find(|v| v.variable_id == id),
        None => now.iter().find(|v| v.name == name && !before.contains(&v.variable_id)),
    };
    let proof = match found {
        Some(v) if v.name == name => Proof::yes(format!(
            "Variable {} reads back as '{}' with value '{}'.",
            v.variable_id, v.name, v.value
        )),
        Some(v) => Proof::unknown(format!("Variable {} exists but is named '{}'.", v.variable_id, v.name)),
        None => Proof::no("The Director accepted the call, but the new variable is not in the list of user variables."),
    };
    let new_id = found.map(|v| v.variable_id).or(id);
    write_reply(&r, new_id, proof, json!({ "change_event": new_id.map(|i| json!({ "id_device": VARIABLES_AGENT, "id_event": i })) }))
}

async fn modify_variable(s: &Server, a: &Args) -> ToolResult {
    let (id, param, value) = (a.i64("variable_id")?, a.str("param")?.trim().to_ascii_lowercase(), a.str("value")?);
    if param != "value" && param != "description" {
        return Err(AreaError::bad_request("argument 'param' must be \"value\" or \"description\""));
    }
    let d = director(s).await?;
    let before = need_variable(&d, id).await?;
    let r = if param == "value" {
        d.modify_variable(id, Some(value), None).await?
    } else {
        d.modify_variable(id, None, Some(value)).await?
    }
    .check()?;
    let after = need_variable(&d, id).await.ok();
    let pick = |v: &decode::Variable| if param == "value" { v.value.clone() } else { v.description.clone() };
    let proof = match &after {
        Some(v) => Proof::compare(&format!("The {param} of variable {id} '{}'", v.name), &pick(&before), &pick(v), value),
        None => Proof::no(format!("Variable {id} cannot be read back after the change.")),
    };
    write_reply(&r, None, proof, json!({ "before": pick(&before) }))
}

async fn rename_variable(s: &Server, a: &Args) -> ToolResult {
    let (id, name) = (a.i64("variable_id")?, name_arg(a, "name")?);
    let d = director(s).await?;
    let before = need_variable(&d, id).await?;
    let r = d.rename_variable(id, name).await?.check()?;
    let after = need_variable(&d, id).await.map(|v| v.name).unwrap_or_default();
    let proof = Proof::compare(&format!("The name of variable {id}"), &before.name, &after, name);
    write_reply(&r, None, proof, json!({ "old_name": before.name }))
}

async fn remove_variable_preview(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("variable_id")?;
    let v = need_variable(&director(s).await?, id).await?;
    Ok(Out::Text(format!(
        "This would delete the user variable '{}' (id {id}, value '{}') for good. Programming that uses it stops working.",
        v.name, v.value
    )))
}

async fn remove_variable(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("variable_id")?;
    let d = director(s).await?;
    let before = need_variable(&d, id).await?;
    if let Some(mut v) = super::back::through(s, "agents", "variable_remove", json!({ "variable_id": id })).await? {
        v["removed"] = json!({ "id": id, "name": before.name, "value": before.value });
        return Ok(Out::Json(v));
    }
    let r = d.remove_variable(id).await?.check()?;
    let proof = match user_variable(&d, id).await? {
        None => Proof::yes(format!("Variable {id} is gone.")),
        Some(_) => Proof::no(format!("The Director accepted the call, but variable {id} is still there.")),
    };
    write_reply(&r, None, proof, json!({ "removed": { "id": id, "name": before.name, "value": before.value } }))
}
