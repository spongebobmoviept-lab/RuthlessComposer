//! Run ops of this area from a terminal, in order, in one session:
//! `cargo run -p c4-area-drivers --example op -- online_search '{"q":"sonos"}' library '{}'`
//! The controller comes from C4_HOST, C4_CERT and C4_KEY; without them only local and online ops work.
use c4_ctx::{Ctx, CtxConfig, Value};

#[tokio::main]
async fn main() {
    let ctx = Ctx::new(CtxConfig::from_env());
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut bad = false;
    for c in a.chunks(2) {
        let args: Value = c.get(1).map_or(Ok(Value::Null), |s| serde_json::from_str(s)).expect("arguments as JSON");
        let t = std::time::Instant::now();
        let r = c4_area_drivers::dispatch(&c[0], args, &ctx).await;
        eprintln!("-- {} {} ms", c[0], t.elapsed().as_millis());
        match r {
            Ok(v) => println!("{v:#}"),
            Err(e) => { bad = true; println!("error {}: {}", e.code, e.message) }
        }
    }
    if bad { std::process::exit(1) }
}
