//! The Timer agent: named countdown timers.
//!
//! Agent-request channel to the Timer agent. `GetTimers` and `AddTimer` (`name`, `timeval`
//! in milliseconds, `repeating` 0/1) are the calls of `engine/build_from_template.py`.
//! `ModifyTimer` (`id`, `name`, `timeval`, `repeating`) and `DeleteTimer` (`id`) are what
//! Composer's own Timer editor sends. `StartTimer`, `StopTimer` and the other run commands
//! are sent in the exact form stored timer programming has on the lab:
//! `<devicecommand owneridtype="agent" owneriditem="ID"><command>StartTimer</command>` with
//! an `INTEGER` param `id`.
//!
//! Each write is read back with `GetTimers`. Confirmed on the lab that way, on a test
//! timer: `AddTimer`, `ModifyTimer`, `DeleteTimer`, `StartTimer`, `PauseTimer`,
//! `ResumeTimer`, `StopTimer`, `RestartTimer`. `ResetTimer` cannot be read back.

use crate::state::{agent_failure, find_agent};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::{cmd_param, device_command, Param, Response};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// Longest interval the editor accepts: 99 h 59 m 59 s.
pub const MAX_INTERVAL_MS: i64 = (99 * 3600 + 59 * 60 + 59) * 1000;

async fn request(ctx: &Ctx, agent: i64, command: &str, params: &[(&str, &str)]) -> AreaResult<Response> {
    let d = ctx.director().await?;
    let r = d.agent_request(agent, command, params).await?.check()?;
    if let Some(why) = agent_failure(&r.root) {
        return Err(AreaError::fault(command, why));
    }
    Ok(r)
}

fn changed(ctx: &Ctx) {
    ctx.invalidate("agents:item:");
    ctx.invalidate("programming:agents");
    ctx.emit(crate::KEY, "timers_changed", json!({}));
}

/// One `<timer .../>` as JSON.
pub fn timer_json(t: &Element) -> Option<Value> {
    let int = |n: &str| t.attr(n).and_then(|v| v.trim().parse::<i64>().ok());
    let id = int("id")?;
    let running = int("status").unwrap_or(0) != 0;
    let expired = int("expired").unwrap_or(0) != 0;
    let paused_remaining = int("paused_remaining").unwrap_or(0);
    let state = if paused_remaining > 0 {
        "paused"
    } else if running {
        "running"
    } else if expired {
        "expired"
    } else {
        "stopped"
    };
    Some(json!({
        "id": id,
        "name": t.attr("name").unwrap_or(""),
        "interval_ms": int("timeval").unwrap_or(0),
        "repeating": int("repeating").unwrap_or(0) != 0,
        "running": running,
        "expired": expired,
        "paused_remaining_ms": paused_remaining,
        "state": state,
    }))
}

fn timers_of(r: &Response) -> Vec<Value> {
    r.root.iter("timer").filter_map(timer_json).collect()
}

async fn read(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Value>> {
    Ok(timers_of(&request(ctx, agent, "GetTimers", &[]).await?))
}

/// `timers`: every timer with its interval and state.
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = find_agent(ctx, "timer").await?;
    let timers = read(ctx, agent).await?;
    Ok(json!({ "agent_id": agent, "timers": timers, "max_interval_ms": MAX_INTERVAL_MS }))
}

fn check(name: &str, interval_ms: i64) -> AreaResult<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AreaError::bad_request("A timer needs a name."));
    }
    if !(1000..=MAX_INTERVAL_MS).contains(&interval_ms) {
        return Err(AreaError::bad_request("The interval must be between 1 second and 99:59:59."));
    }
    Ok(name)
}

fn find(timers: &[Value], id: i64) -> Option<&Value> {
    timers.iter().find(|t| t["id"].as_i64() == Some(id))
}

/// `timer_add`: `AddTimer` with `name`, `timeval`, `repeating`.
pub async fn add(ctx: &Ctx, args: &Args) -> AreaResult {
    let interval = args.i64("interval_ms")?;
    let name = check(args.str("name")?, interval)?;
    let repeating = args.bool_or("repeating", false)?;
    let agent = find_agent(ctx, "timer").await?;
    let before = read(ctx, agent).await?;
    if before.iter().any(|t| t["name"].as_str().map(|n| n.eq_ignore_ascii_case(name)).unwrap_or(false)) {
        return Err(AreaError::conflict(format!("There is already a timer called \"{name}\".")));
    }
    request(
        ctx,
        agent,
        "AddTimer",
        &[("name", name), ("timeval", &interval.to_string()), ("repeating", if repeating { "1" } else { "0" })],
    )
    .await?;
    changed(ctx);
    let after = read(ctx, agent).await?;
    let new = after
        .iter()
        .find(|t| t["name"].as_str() == Some(name) && find(&before, t["id"].as_i64().unwrap_or(-1)).is_none());
    match new {
        Some(t) if t["interval_ms"].as_i64() == Some(interval) && t["repeating"].as_bool() == Some(repeating) => { let mut v = t.clone(); v["undo"] = json!([{ "op": "timer_delete", "args": { "id": t["id"] } }]); Ok(v) }
        Some(t) => Err(AreaError::not_confirmed(
            "The timer was created, but the controller stored a different interval or repeat setting.",
        )
        .with_detail(t.clone())),
        None => Err(AreaError::not_confirmed("The Director accepted the new timer but it is not in the timer list.")),
    }
}

/// `timer_modify`: `ModifyTimer` with `id`, `name`, `timeval`, `repeating`.
pub async fn modify(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = find_agent(ctx, "timer").await?;
    let before = read(ctx, agent).await?;
    let Some(current) = find(&before, id) else {
        return Err(AreaError::not_found(format!("There is no timer {id}.")));
    };
    let interval = args.opt_i64("interval_ms")?.unwrap_or_else(|| current["interval_ms"].as_i64().unwrap_or(0));
    let name_arg = args.opt_str("name")?.map(str::to_string);
    let name_owned = name_arg.unwrap_or_else(|| current["name"].as_str().unwrap_or("").to_string());
    let name = check(&name_owned, interval)?;
    let repeating = args.opt_bool("repeating")?.unwrap_or_else(|| current["repeating"].as_bool().unwrap_or(false));
    if before
        .iter()
        .any(|t| t["id"].as_i64() != Some(id) && t["name"].as_str().map(|n| n.eq_ignore_ascii_case(name)).unwrap_or(false))
    {
        return Err(AreaError::conflict(format!("There is already a timer called \"{name}\".")));
    }
    request(
        ctx,
        agent,
        "ModifyTimer",
        &[
            ("id", &id.to_string()),
            ("name", name),
            ("timeval", &interval.to_string()),
            ("repeating", if repeating { "1" } else { "0" }),
        ],
    )
    .await?;
    changed(ctx);
    let after = read(ctx, agent).await?;
    match find(&after, id) {
        Some(t)
            if t["name"].as_str() == Some(name)
                && t["interval_ms"].as_i64() == Some(interval)
                && t["repeating"].as_bool() == Some(repeating) =>
        {
            let mut v = t.clone();
            v["undo"] = json!([{ "op": "timer_modify", "args": { "id": id, "name": current["name"], "interval_ms": current["interval_ms"], "repeating": current["repeating"] } }]);
            Ok(v)
        }
        Some(_) => Err(AreaError::not_confirmed("The Director accepted the change but the timer still has its old settings.")),
        None => Err(AreaError::not_confirmed("The timer is gone after the change.")),
    }
}

/// `timer_delete`: `DeleteTimer` with `id`.
pub async fn delete(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = find_agent(ctx, "timer").await?;
    let before = read(ctx, agent).await?;
    let Some(old) = find(&before, id) else {
        return Err(AreaError::not_found(format!("There is no timer {id}.")));
    };
    let name = old["name"].as_str().unwrap_or("");
    let runs = matches!(old["state"].as_str(), Some("running" | "paused"));
    let lost = if runs { vec![format!("{name} was {}. It comes back stopped.", old["state"].as_str().unwrap_or("running"))] } else { vec![] };
    let make = json!({ "name": name, "interval_ms": old["interval_ms"], "repeating": old["repeating"] });
    let kept = crate::back::keep(ctx, "timer", agent, id, name, make, lost).await;
    request(ctx, agent, "DeleteTimer", &[("id", &id.to_string())]).await?;
    changed(ctx);
    let after = read(ctx, agent).await?;
    if find(&after, id).is_some() {
        return Err(AreaError::not_confirmed("The Director accepted the delete but the timer is still in the list."));
    }
    Ok(kept.answer(ctx, json!({ "id": id, "deleted": true })).await)
}

/// `timer_run`: start, stop, restart, reset, pause or resume a timer now. A timer that
/// expires runs its programming.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let action = args.str("action")?;
    let command = match action {
        "start" => "StartTimer",
        "stop" => "StopTimer",
        "restart" => "RestartTimer",
        "reset" => "ResetTimer",
        "pause" => "PauseTimer",
        "resume" => "ResumeTimer",
        _ => return Err(AreaError::bad_request("The action is start, stop, restart, reset, pause or resume.")),
    };
    let agent = find_agent(ctx, "timer").await?;
    let before = read(ctx, agent).await?;
    let Some(old) = find(&before, id) else {
        return Err(AreaError::not_found(format!("There is no timer {id}.")));
    };
    if action == "reset" && !matches!(old["state"].as_str(), Some("running" | "paused")) {
        return Err(AreaError::conflict("The timer is stopped, so there is nothing to set back."));
    }
    let data = device_command(command, &cmd_param("id", id, "INTEGER"), "agent", &id.to_string());
    let r = ctx
        .call("SendToDevice", &[Param::number("iddevice", agent), Param::raw("data", data)])
        .await?;
    if let Some(why) = agent_failure(&r.root) {
        return Err(AreaError::fault(command, why));
    }
    changed(ctx);
    let after = read(ctx, agent).await?;
    let Some(t) = find(&after, id) else {
        return Err(AreaError::not_confirmed("The timer is gone after the command."));
    };
    let state = t["state"].as_str().unwrap_or("");
    let ok = match action {
        // The count starts over and the timer goes on, or stays paused (seen on 4.3.0). How much time
        // is left is told of a paused one only.
        "reset" => state == "running" || (state == "paused" && t["paused_remaining_ms"] == t["interval_ms"]),
        "start" | "restart" | "resume" => state == "running",
        "stop" => state != "running" && state != "paused",
        "pause" => state == "paused",
        _ => false,
    };
    if !ok {
        return Err(AreaError::not_confirmed(format!(
            "The Director accepted the command but the timer is {state}."
        ))
        .with_detail(t.clone()));
    }
    Ok(t.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_timers() {
        let e = Element::parse(
            "<timers><lastid>2</lastid><timer name=\"Porch\" id=\"1\" timeval=\"10500000\" repeating=\"0\" status=\"0\" paused_remaining=\"0\" expired=\"0\"/>\
             <timer name=\"Loop\" id=\"2\" timeval=\"60000\" repeating=\"1\" status=\"1\" paused_remaining=\"0\" expired=\"0\"/>\
             <timer name=\"Held\" id=\"3\" timeval=\"60000\" repeating=\"0\" status=\"0\" paused_remaining=\"1500\" expired=\"0\"/></timers>",
        )
        .unwrap();
        let t: Vec<Value> = e.iter("timer").filter_map(timer_json).collect();
        assert_eq!(t.len(), 3);
        assert_eq!((t[0]["name"].as_str(), t[0]["interval_ms"].as_i64(), t[0]["state"].as_str()), (Some("Porch"), Some(10_500_000), Some("stopped")));
        assert_eq!((t[1]["repeating"].as_bool(), t[1]["state"].as_str()), (Some(true), Some("running")));
        assert_eq!(t[2]["state"], "paused");
    }

    #[test]
    fn checks() {
        assert!(check(" ", 1000).is_err());
        assert!(check("x", 999).is_err());
        assert!(check("x", MAX_INTERVAL_MS + 1).is_err());
        assert_eq!(check(" Porch ", 60_000).unwrap(), "Porch");
    }
}
