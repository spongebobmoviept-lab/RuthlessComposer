//! Run ops by hand over one session, for checks on a test controller:
//!   printf 'find/uses {"device":31}\n' | C4_HOST=.. C4_CERT=.. C4_KEY=.. cargo run --example ops
//! One line in, one line of JSON out. `sleep 500` waits. Never opens a second session.
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::io::{BufRead, Write};

#[tokio::main]
async fn main() {
    let ctx = Ctx::from_env();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { continue }
        let (what, args) = line.split_once(' ').unwrap_or((line, "{}"));
        if what == "sleep" { tokio::time::sleep(std::time::Duration::from_millis(args.trim().parse().unwrap_or(500))).await; continue }
        let args: Value = match serde_json::from_str(args) { Ok(v) => v, Err(e) => { println!("bad arguments: {e}"); continue } };
        let (area, op) = what.split_once('/').unwrap_or(("find", what));
        let t = std::time::Instant::now();
        let r = match area {
            "core" => core(op, args, &ctx).await,
            "programming" => c4_area_programming::dispatch(op, args, &ctx).await,
            "agents" => c4_area_agents::dispatch(op, args, &ctx).await,
            "connections" => c4_area_connections::dispatch(op, args, &ctx).await,
            _ => c4_area_find::dispatch(op, args, &ctx).await,
        };
        match r { Ok(v) => println!("{v}"), Err(e) => println!("{{\"error\":{:?},\"code\":{:?},\"detail\":{}}}", e.message, e.code, e.detail.unwrap_or(Value::Null)) }
        eprintln!("{what}: {} ms", t.elapsed().as_millis());
        let _ = std::io::stdout().flush();
    }
}

/// Rooms of our own, to try things on: only ones whose name begins with ZZ_ACT are ever removed.
async fn core(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    let d = ctx.director().await?;
    match op {
        "add_room" => { let (r, id) = d.add_room(a.i64("floor")?, a.str("name")?, None).await?; r.check()?; ctx.items_fresh().await?; Ok(json!({ "id": id })) }
        "remove_room" => {
            let id = a.i64("id")?;
            if !ctx.items_fresh().await?.by_id(id).is_some_and(|n| n.item_type == 8 && n.name.starts_with("ZZ_ACT")) { return Err(AreaError::bad_request("Not one of ours.")) }
            d.remove_item(id).await?.check()?;
            Ok(json!({ "gone": ctx.items_fresh().await?.by_id(id).is_none() }))
        }
        "remove_macros" => {
            let all = ctx.items_fresh().await?;
            let id = a.i64("id")?;
            if !all.by_id(id).is_some_and(|n| n.driver_file.as_deref() == Some("control4_agent_macros.c4i")) { return Err(AreaError::bad_request("Not the Macros agent.")) }
            d.remove_item(id).await?.check()?;
            Ok(json!({ "gone": ctx.items_fresh().await?.by_id(id).is_none() }))
        }
        _ => Err(AreaError::unknown_op("core", op)),
    }
}
