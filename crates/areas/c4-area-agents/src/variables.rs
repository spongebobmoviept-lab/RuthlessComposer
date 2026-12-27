//! The Variables agent: the project's custom variables.
//!
//! Custom variables belong to device 100001. They are read with `GetVariables` and changed
//! with `AddVariable`, `ModifyVariable`, `RenameVariable` and `RemoveVariable` through the
//! typed helpers of `c4-core` (each confirmed live by read-back there).

use crate::state::Names;
use c4_ctx::c4_core::{decode, item_type, variable_type};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// The device that owns custom variables.
pub const VARIABLES_DEVICE: i64 = 100001;

/// The types a custom variable can have (the ones Composer's Add dialog offers).
pub const ADD_TYPES: &[(i64, &str, &str)] = &[
    (variable_type::BOOLEAN, "Boolean", "0"),
    (variable_type::NUMBER, "Number", "0"),
    (variable_type::STRING, "String", ""),
    (variable_type::FLOAT, "Float", "0"),
    (DEVICE, "Device", "0"),
];
/// The value is the number of a device, 0 for none.
const DEVICE: i64 = variable_type::DEVICE;

/// The plain name of a variable type number.
pub fn type_name(t: i64) -> &'static str {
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
        12 => "Unsigned number",
        13 => "XML",
        14 => "Device",
        15 => "Color",
        _ => "Unknown",
    }
}

fn var_json(v: &decode::Variable, names: &Names) -> Value {
    let custom = v.device_id == VARIABLES_DEVICE;
    let long = v.value.len() > 400;
    json!({
        "key": format!("{}:{}", v.device_id, v.variable_id),
        "device_id": v.device_id,
        "variable_id": v.variable_id,
        "name": v.name,
        "type": v.var_type,
        "type_name": type_name(v.var_type),
        "value": if long { format!("{}...", v.value.chars().take(400).collect::<String>()) } else { v.value.clone() },
        "truncated": long,
        "description": v.description,
        "readonly": v.readonly,
        "hidden": v.hidden,
        "custom": custom,
        "value_name": (v.var_type == DEVICE).then(|| v.value.trim().parse::<i64>().ok().filter(|id| *id > 0 && names.name(*id).is_some()).map_or(String::new(), |id| names.label(id))),
        "owner": if custom { "Variables".to_string() } else if v.device_id == 1 { "Project".to_string() } else { names.label(v.device_id) },
    })
}

/// `variables`: the custom variables, or with `system: true` every variable of the project.
pub async fn list(ctx: &Ctx, args: &Args) -> AreaResult {
    let system = args.bool_or("system", false)?;
    let names = Names::load(ctx).await?;
    let d = ctx.director().await?;
    let r = d.get_variables(false).await?.check()?;
    let all = decode::variables(&r.root);
    let total = all.len();
    let vars: Vec<Value> = all
        .iter()
        .filter(|v| system || v.device_id == VARIABLES_DEVICE)
        .map(|v| var_json(v, &names))
        .collect();
    let types: Vec<Value> = ADD_TYPES
        .iter()
        .map(|(t, label, default)| json!({ "value": t, "label": label, "default": default }))
        .collect();
    // To choose from, only when there is a variable that holds one.
    let devices: Vec<Value> = if all.iter().any(|v| v.device_id == VARIABLES_DEVICE && v.var_type == DEVICE) {
        ctx.items().await?.of_type(item_type::PROXY).iter().map(|d| json!({ "id": d.id, "name": names.label(d.id) })).collect()
    } else { vec![] };
    Ok(json!({ "devices": devices, "variables": vars, "total": total, "system": system, "add_types": types, "variables_device": VARIABLES_DEVICE }))
}

async fn customs(ctx: &Ctx) -> AreaResult<Vec<decode::Variable>> {
    let d = ctx.director().await?;
    let r = d.get_variables(false).await?.check()?;
    Ok(decode::variables(&r.root)
        .into_iter()
        .filter(|v| v.device_id == VARIABLES_DEVICE)
        .collect())
}

fn check_value(vtype: i64, value: &str) -> AreaResult<String> {
    let v = value.trim();
    match vtype {
        variable_type::BOOLEAN => match v.to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => Ok("1".into()),
            "0" | "false" | "off" | "no" | "" => Ok("0".into()),
            _ => Err(AreaError::bad_request("A Boolean variable is true or false.")),
        },
        // The controller keeps 32 bits and cuts a larger number to something else (F14).
        variable_type::NUMBER => v
            .parse::<i32>()
            .map(|n| n.to_string())
            .map_err(|_| AreaError::bad_request("A Number variable needs a whole number between -2147483648 and 2147483647.")),
        variable_type::FLOAT => v
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|_| v.to_string())
            .ok_or_else(|| AreaError::bad_request("A Float variable needs a number.")),
        DEVICE => v.parse::<i64>().ok().filter(|n| *n >= 0).map(|n| n.to_string()).ok_or_else(|| AreaError::bad_request("A Device variable needs the number of a device, or 0 for none.")),
        _ => Ok(value.to_string()),
    }
}

fn check_name(name: &str) -> AreaResult<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AreaError::bad_request("A variable needs a name."));
    }
    if name.len() > 128 {
        return Err(AreaError::bad_request("That name is too long."));
    }
    Ok(name)
}

fn changed(ctx: &Ctx) {
    ctx.emit(crate::KEY, "variables_changed", json!({}));
}

/// `variable_add`: a new custom variable.
pub async fn add(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = check_name(args.str("name")?)?;
    let vtype = args.i64_or("type", variable_type::NUMBER)?;
    if !ADD_TYPES.iter().any(|(t, _, _)| *t == vtype) {
        return Err(AreaError::bad_request("A custom variable is a Boolean, a Number, a String, a Float or a Device."));
    }
    let default = ADD_TYPES.iter().find(|(t, _, _)| *t == vtype).map(|t| t.2).unwrap_or("");
    let value = check_value(vtype, args.str_or("value", default)?)?;
    let description = args.str_or("description", "")?;
    let before = customs(ctx).await?;
    if before.iter().any(|v| v.name.eq_ignore_ascii_case(name)) {
        return Err(AreaError::conflict(format!("There is already a variable called \"{name}\".")));
    }
    let d = ctx.director().await?;
    let (r, id) = d.add_variable(name, &value, vtype, false, description).await?;
    r.check()?;
    changed(ctx);
    let after = customs(ctx).await?;
    let new = after
        .iter()
        .find(|v| v.name == name && !before.iter().any(|b| b.variable_id == v.variable_id));
    match new {
        Some(v) if v.var_type == vtype => Ok(json!({ "variable_id": v.variable_id, "reported_id": id, "name": v.name, "type": v.var_type, "value": v.value, "undo": [{ "op": "variable_remove", "args": { "variable_id": v.variable_id } }] })),
        Some(v) => Err(AreaError::not_confirmed(format!(
            "The variable was created, but as a {} instead of a {}.",
            type_name(v.var_type),
            type_name(vtype)
        ))
        .with_detail(json!({ "variable_id": v.variable_id }))),
        None => Err(AreaError::not_confirmed("The Director accepted the new variable but it is not in the list.")),
    }
}

pub(crate) async fn custom(ctx: &Ctx, id: i64) -> AreaResult<decode::Variable> {
    customs(ctx)
        .await?
        .into_iter()
        .find(|v| v.variable_id == id)
        .ok_or_else(|| AreaError::not_found(format!("There is no custom variable {id}.")))
}

/// `variable_set`: the value and/or the description of a custom variable.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("variable_id")?;
    let current = custom(ctx, id).await?;
    let value = match args.opt_str("value")? {
        Some(v) => Some(check_value(current.var_type, v)?),
        None => match args.get("value") {
            Some(Value::Bool(b)) => Some(check_value(current.var_type, if *b { "1" } else { "0" })?),
            Some(Value::Number(n)) => Some(check_value(current.var_type, &n.to_string())?),
            _ => None,
        },
    };
    let description = args.opt_str("description")?;
    if value.is_none() && description.is_none() {
        return Err(AreaError::bad_request("Nothing to change: send a value or a description."));
    }
    if current.readonly && value.is_some() {
        return Err(AreaError::conflict("This variable is read-only."));
    }
    let d = ctx.director().await?;
    d.modify_variable(id, value.as_deref(), description).await?.check()?;
    changed(ctx);
    let after = custom(ctx, id).await?;
    if let Some(v) = &value {
        let same = after.value == *v
            || matches!((after.value.trim().parse::<f64>(), v.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 1e-9);
        if !same {
            return Err(AreaError::not_confirmed(format!(
                "The Director accepted the value but the variable still holds \"{}\".",
                after.value
            )));
        }
    }
    if let Some(desc) = description {
        if after.description != desc {
            return Err(AreaError::not_confirmed(if desc.trim().is_empty() {
                "This controller does not take an empty description. Write another one."
            } else {
                "The Director accepted the description but it did not change."
            }));
        }
    }
    let mut back = json!({ "variable_id": id });
    if value.is_some() { back["value"] = json!(current.value) }
    // A 3.4.2 controller never empties a description (4.3.0 was not tried), so the first one stays.
    if description.is_some() && !current.description.trim().is_empty() { back["description"] = json!(current.description) }
    let undo = if back.as_object().is_some_and(|b| b.len() > 1) { json!([{ "op": "variable_set", "args": back }]) } else { json!([]) };
    Ok(json!({ "variable_id": id, "value": after.value, "description": after.description, "unchanged": after.value == current.value && after.description == current.description, "undo": undo, "no_undo": "the controller never empties a description again" }))
}

/// `variable_rename`.
pub async fn rename(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("variable_id")?;
    let name = check_name(args.str("name")?)?;
    let all = customs(ctx).await?;
    let Some(was) = all.iter().find(|v| v.variable_id == id).map(|v| v.name.clone()) else {
        return Err(AreaError::not_found(format!("There is no custom variable {id}.")));
    };
    if was == name {
        return Ok(json!({ "variable_id": id, "name": name, "unchanged": true }));
    }
    if all.iter().any(|v| v.variable_id != id && v.name.eq_ignore_ascii_case(name)) {
        return Err(AreaError::conflict(format!("There is already a variable called \"{name}\".")));
    }
    let d = ctx.director().await?;
    d.rename_variable(id, name).await?.check()?;
    changed(ctx);
    let after = custom(ctx, id).await?;
    if after.name != name {
        return Err(AreaError::not_confirmed("The Director accepted the rename but the variable still has its old name."));
    }
    Ok(json!({ "variable_id": id, "name": after.name, "undo": [{ "op": "variable_rename", "args": { "variable_id": id, "name": was } }] }))
}

/// `variable_remove`: delete a custom variable, and with it the lines and conditions the controller takes along (F14).
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("variable_id")?;
    custom(ctx, id).await?;
    let d = ctx.director().await?;
    d.remove_variable(id).await?.check()?;
    changed(ctx);
    if customs(ctx).await?.iter().any(|v| v.variable_id == id) {
        return Err(AreaError::not_confirmed("The Director accepted the delete but the variable is still there."));
    }
    Ok(json!({ "variable_id": id, "deleted": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_checked() {
        assert_eq!(check_value(variable_type::BOOLEAN, "true").unwrap(), "1");
        assert_eq!(check_value(variable_type::BOOLEAN, "").unwrap(), "0");
        assert!(check_value(variable_type::BOOLEAN, "maybe").is_err());
        assert_eq!(check_value(variable_type::NUMBER, " 42 ").unwrap(), "42");
        assert!(check_value(variable_type::NUMBER, "4.5").is_err());
        assert!(check_value(variable_type::NUMBER, "2147483648").is_err() && check_value(variable_type::NUMBER, "-2147483648").is_ok());
        assert_eq!(check_value(variable_type::FLOAT, "4.5").unwrap(), "4.5");
        assert_eq!(check_value(variable_type::STRING, " a b ").unwrap(), " a b ");
        assert_eq!(type_name(13), "XML");
    }

    #[test]
    fn custom_flag() {
        let v = decode::Variable { device_id: VARIABLES_DEVICE, variable_id: 221, name: "Steps".into(), var_type: 2, value: "0".into(), ..Default::default() };
        let j = var_json(&v, &Names::default());
        assert_eq!((j["custom"].as_bool(), j["owner"].as_str(), j["key"].as_str()), (Some(true), Some("Variables"), Some("100001:221")));
    }
}
