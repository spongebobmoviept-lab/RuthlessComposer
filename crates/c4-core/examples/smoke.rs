//! Smoke test against a live Director. Read-only.
//!
//!   C4_HOST=<controller> C4_CERT=<client-cert.pem> C4_KEY=<client-key.pem> \
//!     cargo run --example smoke
//!
//! Optional: C4_PORT (default 5021). Prints the Director name, the item, variable and
//! code-item counts, and the first event received. Exits non-zero on any failure.

use c4_core::{decode, Director, Identity, DIRECTOR_PORT};
use std::time::{Duration, Instant};

fn env(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("set the environment variable {name}"))
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("SMOKE FAILED: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let host = env("C4_HOST")?;
    let port: u16 = match std::env::var("C4_PORT") {
        Ok(p) => p.parse().map_err(|_| "C4_PORT is not a port number".to_string())?,
        Err(_) => DIRECTOR_PORT,
    };
    let identity = Identity::from_env().map_err(|e| e.to_string())?;

    let t = Instant::now();
    let d = Director::connect(&host, port, &identity)
        .await
        .map_err(|e| e.to_string())?;
    println!("connected to {host}:{port} in {:?} ({})", t.elapsed(), d.tls_info());

    let info = d
        .director_info()
        .await
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| e.to_string())?;
    let info = decode::director_info(&info.root);
    println!("director name   : {}", info.name);
    println!("director uuid   : {}", info.uuid);
    let cn = d.common_name().await.map_err(|e| e.to_string())?;
    println!("common name     : {}", cn.root.find_text("common_name").unwrap_or(""));
    for v in decode::versions(&d.version_info().await.map_err(|e| e.to_string())?.root)
        .iter()
        .take(1)
    {
        println!("version         : {} {}", v.name, v.version);
    }

    // Subscribe before enabling so the very first event is not missed.
    let mut events = d.events();
    let en = d.enable_events().await.map_err(|e| e.to_string())?;
    println!("enable events   : ok={}", en.ok());

    let t = Instant::now();
    let items = d
        .get_items_composer()
        .await
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| e.to_string())?;
    println!(
        "item count      : {} project items ({} <item> elements, {} bytes, {:?})",
        decode::count_items(&items.root),
        items.root.iter("item").count(),
        items.raw.len(),
        t.elapsed()
    );

    let t = Instant::now();
    let vars = d
        .get_variables(false)
        .await
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| e.to_string())?;
    println!(
        "variable count  : {} ({} bytes, {:?})",
        decode::variables(&vars.root).len(),
        vars.raw.len(),
        t.elapsed()
    );

    let t = Instant::now();
    let code = d
        .get_code_items()
        .await
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| e.to_string())?;
    let evs = decode::code_events(&code.root);
    println!(
        "code item count : {} <codeitem> elements = {} events + {} steps ({} bytes, {:?})",
        code.root.iter("codeitem").count(),
        evs.len(),
        evs.iter().map(|e| e.count_steps()).sum::<usize>(),
        code.raw.len(),
        t.elapsed()
    );

    // An unknown method must come back as a fault even though it says result="1".
    let bogus = d.call("NoSuchMethodSmokeTest", &[]).await.map_err(|e| e.to_string())?;
    if bogus.ok() || bogus.result.as_deref() != Some("1") {
        return Err("fault detection is broken".to_string());
    }
    println!(
        "fault detection : result={:?} ok={} fault={:?}",
        bogus.result.as_deref().unwrap_or(""),
        bogus.ok(),
        bogus.fault().unwrap_or("")
    );

    match tokio::time::timeout(Duration::from_secs(30), events.recv()).await {
        Ok(Ok(ev)) => {
            let mut line: String = ev.raw.chars().take(160).collect();
            if ev.raw.len() > line.len() {
                line.push_str("...");
            }
            println!("first event     : {} {}", ev.name, line);
        }
        Ok(Err(e)) => return Err(format!("event stream failed: {e}")),
        Err(_) => return Err("no event within 30 s".to_string()),
    }

    println!("stats           : {:?}", d.stats());
    d.close().await;
    println!("SMOKE OK");
    Ok(())
}
