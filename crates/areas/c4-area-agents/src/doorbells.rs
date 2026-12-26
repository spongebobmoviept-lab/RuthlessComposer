//! The Communication V2 agent: doorbells and door stations that ring in Surveillance in place of the intercom, and
//! the touch panels that ring for each. What is sent is what the agent's own Settings page sends (its Lua and its
//! page are in the open in the driver file); what is there stands in its variables 5001 to 5005.

use crate::extra::{changed, find, send};
use crate::state::{truthy, Names};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

const DEVICES: i64 = 5001;
/// Whether the first Communication agent is there: a doorbell that is taken out of this one goes back to it.
const FIRST: i64 = 5002;
const ALL: i64 = 5003;
const PANELS: i64 = 5005;

async fn variable(ctx: &Ctx, agent: i64, id: i64) -> AreaResult<String> {
    let r = ctx.director().await?.get_variable(agent, id).await?.check()?;
    c4_ctx::c4_core::decode::variables(&r.root).into_iter().find(|v| v.variable_id == id).map(|v| v.value.trim().to_string())
        .ok_or_else(|| AreaError::not_confirmed("The Communication V2 agent did not say what it holds. It starts a moment after the controller; try again."))
}
/// The agent knows the name of a panel, the project its room: the item itself is called after its driver file.
fn called_in(label: &str, name: Option<&str>) -> String {
    match (label.rsplit_once(" > "), name) { (Some((room, _)), Some(n)) => format!("{room} > {n}"), (None, Some(n)) => n.into(), (_, None) => label.into() }
}
fn ids(v: &Value) -> Vec<i64> { v.as_array().into_iter().flatten().filter_map(|x| x.as_i64().or_else(|| x.as_str()?.parse().ok())).collect() }
/// One device as the agent tells it. All panels ring but those that are left out, also panels that come later.
fn device(d: &Value, panels: &[i64]) -> Value {
    let out = ids(&d["excludedTouchPanels"]);
    let id = d["deviceId"].as_i64().or_else(|| d["deviceId"].as_str()?.parse().ok()).unwrap_or(0);
    let has = |k: &str| d["attributes"][k] == true || d["attributes"][k] == "true";
    json!({ "id": id, "name": d["name"], "on": d["livekitEnabled"] == true, "available": d["availableStatus"], "call": d["callStatus"], "button": has("BUTTON_1"), "always_on": d["attributes"]["CAMERA_LIVEKIT_BRIDGE_REQUIRED"] == false, "panels": panels.iter().filter(|p| !out.contains(p)).collect::<Vec<_>>() })
}
async fn now(ctx: &Ctx, agent: i64) -> AreaResult<(bool, Vec<Value>, Vec<i64>, Value)> {
    let called: Value = serde_json::from_str(&variable(ctx, agent, PANELS).await?).unwrap_or_default();
    let mut panels: Vec<i64> = called.as_object().into_iter().flatten().filter_map(|(k, _)| k.parse().ok()).collect();
    panels.sort();
    // An empty list comes as {}.
    let all: Value = serde_json::from_str(&variable(ctx, agent, DEVICES).await?).unwrap_or_default();
    Ok((truthy(&variable(ctx, agent, ALL).await?), all.as_array().into_iter().flatten().map(|d| device(d, &panels)).collect(), panels, called))
}
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = find(ctx, "communication_agent_v2", "Communication V2").await?;
    let (all, devices, panels, called) = now(ctx, agent).await?;
    let names = Names::load(ctx).await?;
    Ok(json!({ "agent_id": agent, "all": all, "devices": devices, "panels": panels.iter().map(|p| json!({ "id": p, "name": called_in(&names.label(*p), called[p.to_string()].as_str()) })).collect::<Vec<_>>(), "first_agent": truthy(&variable(ctx, agent, FIRST).await?) }))
}
/// `doorbells_set`: all of them at once (`on` alone), or one: on or off, and the panels that ring for it.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "communication_agent_v2", "Communication V2").await?;
    let (all, devices, panels, _) = now(ctx, agent).await?;
    let on = args.opt_bool("on")?;
    let act = |name: &str, more: Vec<(&'static str, String)>| { let mut p = vec![("ACTION", name.to_string())]; p.extend(more); p };
    let (mut todo, mut back, mut after) = (vec![], json!({}), vec![]);
    let one = match args.opt_i64("device_id")? {
        None => {
            let on = on.ok_or_else(|| AreaError::bad_request("Give on, or a device_id with what to change."))?;
            back["on"] = json!(all);
            // Off for all is off for each: those that were on go on again.
            if !all { after = devices.iter().filter(|d| d["on"] == true && d["always_on"] != true).map(|d| json!({ "op": "doorbells_set", "args": { "device_id": d["id"], "on": true } })).collect() }
            todo.push(act("ENABLE_LIVEKIT_GLOBAL", vec![("ENABLED", on.to_string())]));
            None
        }
        Some(id) => {
            let d = devices.iter().find(|d| d["id"] == id).ok_or_else(|| AreaError::not_found(format!("There is no registered device {id}.")))?;
            back["device_id"] = json!(id);
            if let Some(on) = on {
                if !on && d["always_on"] == true { return Err(AreaError::bad_request("This device only works with Communication V2 and stays on.")) }
                if !on && !truthy(&variable(ctx, agent, FIRST).await?) { return Err(AreaError::bad_request("Add the agent Communication first: the device rings through it when it is off here.")) }
                back["on"] = d["on"].clone();
                todo.push(act(if on { "ENABLE_LIVEKIT" } else { "DISABLE_LIVEKIT" }, vec![("DEVICE_ID", id.to_string())]));
            }
            if let Some(p) = args.get("panels") {
                let p = ids(p);
                if let Some(x) = p.iter().find(|x| !panels.contains(x)) { return Err(AreaError::not_found(format!("There is no touch panel {x}."))) }
                back["panels"] = d["panels"].clone();
                // With commas between, not as a list: the controller breaks a list on its way to the agent.
                todo.push(act("SET_DOORSTATION_TOUCH_PANELS", vec![("DEVICE_ID", id.to_string()), ("TOUCH_PANEL_IDS", p.iter().map(i64::to_string).collect::<Vec<_>>().join(","))]));
            }
            if todo.is_empty() { return Err(AreaError::bad_request("Give on or panels.")) }
            Some(id)
        }
    };
    for p in &todo { send(ctx, agent, "LUA_ACTION", &p.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>()).await?; }
    changed(ctx);
    // The agent changes its variables on its own time.
    let fits = |all: bool, devices: &[Value]| match one {
        None => on == Some(all),
        Some(id) => devices.iter().find(|d| d["id"] == id).is_some_and(|d| on.is_none_or(|on| d["on"] == on) && args.get("panels").is_none_or(|p| { let (mut a, mut b) = (ids(p), ids(&d["panels"])); a.sort(); b.sort(); a == b })),
    };
    for _ in 0..10 {
        let (all, devices, ..) = now(ctx, agent).await?;
        if fits(all, &devices) { let mut v = list(ctx).await?; let mut undo = vec![json!({ "op": "doorbells_set", "args": back })]; undo.append(&mut after); v["undo"] = json!(undo); return Ok(v) }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    Err(AreaError::conflict("The agent took it, but still tells the old setting."))
}
/// `doorbell_test`: as if somebody pressed it.
pub async fn test(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = find(ctx, "communication_agent_v2", "Communication V2").await?;
    let id = args.i64("device_id")?;
    let (_, devices, ..) = now(ctx, agent).await?;
    let d = devices.iter().find(|d| d["id"] == id).ok_or_else(|| AreaError::not_found(format!("There is no registered device {id}.")))?;
    if d["button"] != true { return Err(AreaError::bad_request("This device has no doorbell button.")) }
    send(ctx, agent, "LUA_ACTION", &[("ACTION", "TEST_DOORBELL_PRESS"), ("DEVICE_ID", &id.to_string())]).await?;
    Ok(json!({ "device_id": id, "name": d["name"], "sent": true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_panel_rings_but_those_left_out() {
        let d = device(&json!({ "deviceId": "310", "name": "Front Door", "livekitEnabled": true, "excludedTouchPanels": ["217"], "attributes": { "BUTTON_1": true, "CAMERA_LIVEKIT_BRIDGE_REQUIRED": false } }), &[213, 217]);
        assert_eq!((d["id"].clone(), d["on"].clone(), d["button"].clone(), d["always_on"].clone(), d["panels"].clone()), (json!(310), json!(true), json!(true), json!(true), json!([213])));
        assert_eq!(called_in("Hall > uidevice_ts_t5", Some("T5 Panel")), "Hall > T5 Panel");
        assert_eq!(device(&json!({ "deviceId": 1, "name": "x" }), &[213])["panels"], json!([213]));
    }
}
