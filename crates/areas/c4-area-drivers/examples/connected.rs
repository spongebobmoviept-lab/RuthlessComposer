//! Connect as the program does (nothing set at the start), then ask the controller for its driver files. Only reads.
//!   connected <host> <certificate> <key>
use c4_ctx::c4_core::Identity;
use c4_ctx::{Ctx, CtxConfig};

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let ctx = Ctx::new(CtxConfig { target: None, default_identity: None, reconnect: false, data_dir: std::env::temp_dir().join("c4-connected"), ..CtxConfig::default() });
    println!("connected: {}", ctx.connect(&a[0], None, Some(Identity::new(&a[1], &a[2]))).await.map(|s| s["state"].clone()).unwrap());
    match c4_area_drivers::project::controller_files(&ctx).await {
        Ok(v) => println!("driver files: {}", v["files"].as_array().map_or(0, Vec::len)),
        Err(e) => println!("{}: {}", e.code, e.message),
    }
    ctx.disconnect().await;
}
