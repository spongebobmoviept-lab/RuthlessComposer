//! Every read of this area against one controller, in one session, plus one `print` in a driver
//! when `LUA_DEVICE` is set. Address and certificate come from C4_HOST, C4_CERT and C4_KEY.
//!
//!     cargo run -p c4-area-tools --example live -- <folder for the answers>
//!
//! Only the Director's own port is used: no System Manager line, no driver files.
use c4_ctx::{json, Ctx, Value};
use std::time::{Duration, Instant};

#[tokio::main]
async fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder for the answers"));
    std::fs::create_dir_all(&dir).unwrap();
    let ctx = Ctx::from_env();
    let mut calls: Vec<(&str, Value)> = [
        "ping", "diagnostics", "memory", "network", "devices", "controller_status", "connections", "programming", "variables", "items", "zigbee", "check", "report", "lua_drivers",
        "variable_log", "lua_output", "events_recent",
    ]
    .into_iter()
    .map(|o| (o, json!({})))
    .collect();
    calls.push(("compare", json!({ "a": "live", "b": "live" })));
    calls.push(("query", json!({ "method": "GetVersionInfo" })));
    // One or more items, with commas between.
    for id in std::env::var("LUA_DEVICE").unwrap_or_default().split(',').filter_map(|i| i.parse::<i64>().ok()) {
        calls.push(("lua_run", json!({ "device_id": id, "code": "print('composer check ' .. (6 * 7))", "wait_ms": 4000 })));
    }
    // `ONLY=lua_run,lua_output` runs just those.
    if let Ok(only) = std::env::var("ONLY") {
        calls.retain(|(op, _)| only.split(',').any(|o| o == *op));
    }
    for (n, (op, args)) in calls.into_iter().enumerate() {
        let t = Instant::now();
        let r = tokio::time::timeout(Duration::from_secs(120), c4_area_tools::dispatch(op, args, &ctx)).await;
        let line = match r {
            Ok(Ok(v)) => {
                std::fs::write(dir.join(format!("{n:02}-{op}.json")), serde_json::to_vec_pretty(&v).unwrap()).unwrap();
                format!("ok, {} characters", v.to_string().len())
            }
            Ok(Err(e)) => format!("FAILED: {}", e.message),
            Err(_) => "FAILED: no answer in time".into(),
        };
        println!("{op:18} {:6} ms  {line}", t.elapsed().as_millis());
    }
}
