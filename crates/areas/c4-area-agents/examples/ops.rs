//! Run ops by hand over one session, for checks on a test controller:
//!   printf 'scenes\n' | C4_HOST=.. C4_CERT=.. C4_KEY=.. cargo run --example ops
//! One line in, one line of JSON out. `sleep 500` waits. Never opens a second session.
use c4_ctx::{Ctx, Value};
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
        let (area, op) = what.split_once('/').unwrap_or(("agents", what));
        let r = match area {
            _ => c4_area_agents::dispatch(op, args, &ctx).await,
        };
        match r { Ok(v) => println!("{v}"), Err(e) => println!("{{\"error\":{:?},\"code\":{:?},\"detail\":{}}}", e.message, e.code, e.detail.unwrap_or(Value::Null)) }
        let _ = std::io::stdout().flush();
    }
}
