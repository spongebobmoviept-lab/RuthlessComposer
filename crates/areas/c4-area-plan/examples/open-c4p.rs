//! `open-c4p file…`: open project files saved by Composer the way the program does, in a folder that is thrown away,
//! and say what it thinks of them.
use c4_ctx::{json, Ctx, CtxConfig};

#[tokio::main]
async fn main() {
    let dir = std::env::temp_dir().join(format!("open-c4p-{}", std::process::id()));
    let ctx = Ctx::new(CtxConfig { data_dir: dir.clone(), target: None, ..CtxConfig::from_env() });
    for (n, f) in std::env::args().skip(1).enumerate() {
        match c4_area_tools::dispatch("backup_open", json!({ "path": f }), &ctx).await {
            Ok(s) => println!("{n}: complete {}, {} problems, first {}, built in {}", s["complete"], s["problems"].as_array().map_or(0, Vec::len), s["problems"][0], s["built_into_controller"]),
            Err(e) => println!("{n}: {}", e.message),
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
