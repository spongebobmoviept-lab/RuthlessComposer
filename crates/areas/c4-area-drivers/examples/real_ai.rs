//! The Workshop with the real AI of this computer and its sign-in, without a window and without a controller:
//! `cargo run -p c4-area-drivers --example real_ai -- <folder for the driver> "<what it should make>"`.
//! It costs some of the plan of that AI, so it is no test.
use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::time::{Duration, Instant};

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    // The AI starts this program again to reach its tools, as it does with Composer.
    if let Some(i) = a.iter().position(|x| x == c4_ai::door::FLAG) {
        let _ = c4_ai::door::carry(a[i + 1].as_ref(), tokio::io::stdin(), tokio::io::stdout()).await;
        std::process::exit(0);
    }
    let [at, wish] = &a[..] else { panic!("give a folder and a wish") };
    let at = std::path::PathBuf::from(at);
    std::fs::create_dir_all(at.join("docs")).unwrap();
    std::fs::write(at.join("user-dirs.dirs"), format!("XDG_DOCUMENTS_DIR=\"{}\"\n", at.join("docs").display())).unwrap();
    std::env::set_var("XDG_CONFIG_HOME", &at);
    let ctx = Ctx::new(CtxConfig { auto_connect: false, data_dir: at.join("data"), ..Default::default() });
    let began = Instant::now();
    Box::pin(c4_area_drivers::dispatch("workshop_ai_ask", json!({ "text": wish }), &ctx)).await.unwrap();
    let mut seen = 0;
    let v: Value = loop {
        let v = c4_area_drivers::ai::follow();
        let steps = v["steps"].as_array().cloned().unwrap_or_default();
        for s in &steps[seen.min(steps.len())..] { println!("{:4} s  {}", began.elapsed().as_secs(), s["text"].as_str().unwrap_or("")) }
        seen = steps.len();
        if v["state"] != "running" { break v }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    println!("\n{} after {} s, faults {}, {}\n{}\n\n{}", v["state"], began.elapsed().as_secs(), v["faults"], v["error"], v["folder"], v["said"].as_str().unwrap_or(""));
}
