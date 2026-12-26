//! Run ops by hand over one session, for checks on a test controller:
//!   printf 'navigator/settings {"room":31}\n' | C4_HOST=.. C4_CERT=.. C4_KEY=.. cargo run --example ops
//! One line in, one line of JSON out. Never opens a second session.
//!
//! `$name` in the arguments is what an earlier `name=area/op {..}` gave as its `id`, so a check can
//! add a room, use it and remove it again. The first error ends the run, except for lines that start
//! with `!`: those always run, so what was added is also removed.
use c4_ctx::{Ctx, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let ctx = Ctx::from_env();
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut failed = false;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let line = line.trim();
        let (always, line) = line.strip_prefix('!').map_or((false, line), |l| (true, l));
        if line.is_empty() || line.starts_with('#') || (failed && !always) {
            continue;
        }
        let (what, args) = line.split_once(' ').unwrap_or((line, "{}"));
        let (name, what) = what.split_once('=').map_or((None, what), |(n, w)| (Some(n), w));
        let mut args = args.to_string();
        for (k, v) in &ids {
            args = args.replace(&format!("${k}"), v);
        }
        // A room that was never added cannot be used or removed.
        if args.contains('$') {
            println!("skipped: {what} {args}");
            continue;
        }
        let args: Value = match serde_json::from_str(&args) {
            Ok(v) => v,
            Err(e) => {
                println!("bad arguments: {e}");
                failed = true;
                continue;
            }
        };
        let (area, op) = what.split_once('/').unwrap_or(("navigator", what));
        let r = match area {
            "system" => c4_area_system::dispatch(op, args, &ctx).await,
            "media" => c4_area_media::dispatch(op, args, &ctx).await,
            _ => c4_area_navigator::dispatch(op, args, &ctx).await,
        };
        match r {
            Ok(v) => {
                if let (Some(n), Some(id)) = (name, v["id"].as_i64()) {
                    ids.insert(n.to_string(), id.to_string());
                }
                println!("{what} -> {v}");
            }
            Err(e) => {
                println!("{what} -> ERROR {:?}: {} {}", e.code, e.message, e.detail.unwrap_or(Value::Null));
                failed = true;
            }
        }
        let _ = std::io::stdout().flush();
    }
    if failed { std::process::ExitCode::FAILURE } else { std::process::ExitCode::SUCCESS }
}
