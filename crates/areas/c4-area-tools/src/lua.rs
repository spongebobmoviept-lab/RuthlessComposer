//! Driver Lua: what drivers print, and running a line of Lua inside one.
//!
//! * Output: `OnDataToUI` with `LUA_OUTPUT` (see [`crate::events::printed`]).
//! * Running: `SendToDevice(<driver item>, LUA_COMMANDS { COMMANDS })`, the command Composer's own
//!   Lua page sends (`coverage/device-commands.json`, screen `lua_gen`). The proof that it ran is
//!   what the driver prints back. A driver that does not allow it says so with a status message.
//!   Tried on the lab on 2026-12-23 with a harmless `print`.

use crate::events;
use crate::util::Names;
use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::time::{Duration, Instant};

fn runs_lua(file: Option<&str>) -> bool {
    file.is_some_and(|f| f.to_ascii_lowercase().ends_with(".c4z"))
}

/// `lua_drivers`: the drivers that can run Lua (every `.c4z`), with how much each has printed.
pub async fn drivers(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let names = Names::new(&items);
    let lines = events::lines_after(0, None);
    let list: Vec<Value> = items
        .all()
        .into_iter()
        // Some drivers are one item that is driver and proxy at once.
        .filter(|n| runs_lua(n.driver_file.as_deref()) && (n.item_type != item_type::PROXY || items.by_id(n.parent).is_none_or(|p| p.item_type != item_type::DRIVER)))
        .map(|n| {
            json!({
                "id": n.id, "name": names.name(n.id), "room": names.room(n.id), "driver_file": n.driver_file,
                "lines": lines.iter().filter(|l| l.device_id == n.id).count(),
            })
        })
        .collect();
    Ok(json!({ "count": list.len(), "drivers": list }))
}

/// `lua_output`: what drivers printed, newest last.
pub async fn output(ctx: &Ctx, args: &Args) -> AreaResult {
    let since = args.i64_or("since", 0)?.max(0) as u64;
    let limit = args.i64_or("limit", 500)?.clamp(1, 4000) as usize;
    let mut lines = events::lines_after(since, args.opt_i64("device_id")?);
    lines.drain(..lines.len().saturating_sub(limit));
    let names = Names::new(&*ctx.items().await?);
    let rows: Vec<Value> = lines
        .iter()
        .map(|l| json!({ "seq": l.seq, "ts": l.ts, "device_id": l.device_id, "device": names.name(l.device_id), "room": names.room(l.device_id), "text": l.text }))
        .collect();
    Ok(json!({ "count": rows.len(), "lines": rows, "last_seq": events::last_seq() }))
}

fn locked(name: &str) -> AreaError { AreaError::new(422, "refused", format!("The maker of the driver of {name} locked its Lua, so no code can be run in it. Nothing ran.")) }

/// `lua_run`: run Lua in one driver and give back what it printed.
pub async fn run(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("device_id")?;
    let code = args.str("code")?;
    if code.trim().is_empty() {
        return Err(AreaError::bad_request("Type some Lua first."));
    }
    let wait = Duration::from_millis(args.i64_or("wait_ms", 2000)?.clamp(200, 20_000) as u64);
    let items = ctx.items().await?;
    let Some(item) = items.by_id(id) else { return Err(AreaError::not_found(format!("There is no item {id}."))) };
    if !runs_lua(item.driver_file.as_deref()) {
        return Err(AreaError::bad_request(format!("{} is not a Lua driver, so it cannot run Lua.", item.name)));
    }
    // The controller drops the code for a locked driver without a word, so the driver is asked first, as Composer does.
    if c4_area_agents::lua_allowed(ctx, id).await == Some(false) { return Err(locked(&item.name)) }
    let since = events::last_seq();
    let started = Instant::now();
    let d = ctx.director().await?;
    d.agent_request(id, "LUA_COMMANDS", &[("COMMANDS", code)]).await?.check()?;
    // Output comes as events. Wait for the first line, then until it has been quiet for a moment.
    let mut lines = Vec::new();
    let mut quiet = Instant::now();
    while started.elapsed() < wait {
        tokio::time::sleep(Duration::from_millis(60)).await;
        if events::refused_after(since, id) {
            return Err(locked(&item.name));
        }
        let now = events::lines_after(since, Some(id));
        if now.len() > lines.len() {
            quiet = Instant::now();
            lines = now;
        } else if !lines.is_empty() && quiet.elapsed() > Duration::from_millis(300) {
            break;
        }
    }
    Ok(json!({
        "device_id": id, "device": item.name, "printed": !lines.is_empty(),
        "output": lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
        "ms": started.elapsed().as_millis() as u64,
        "note": if lines.is_empty() { "Sent. The driver printed nothing, so there is no proof that it ran. End with print(...) to see a result." } else { "" },
    }))
}
