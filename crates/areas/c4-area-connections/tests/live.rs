//! Reads only, on a real controller (C4_HOST, C4_CERT, C4_KEY), over one session:
//! `cargo test -p c4-area-connections --test live -- --ignored --nocapture`
//! Prints counts and class names, never names of rooms or devices.

use c4_area_connections::dispatch;
use c4_ctx::{json, Ctx, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

fn keys(points: &Value) -> BTreeSet<String> {
    points.as_array().unwrap().iter().map(|p| p["key"].as_str().unwrap().to_string()).collect()
}

/// What fits is worked out from one read of the whole project. It has to be exactly what
/// the Director answers for each class and side, which is how Composer asks.
#[tokio::test]
#[ignore = "needs a controller"]
async fn one_read_of_the_project_equals_the_reads_by_class() {
    let ctx = Ctx::from_env();
    let run = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { let t = Instant::now(); let r = dispatch(op, a, &ctx).await.unwrap(); (r, t.elapsed().as_millis()) } };
    let (all, ms) = run("all", json!({})).await;
    let points = all["points"].as_array().unwrap();
    println!("{} points, {} classes, {ms} ms, types {}", points.len(), all["classes"].as_array().unwrap().len(), all["types"]);
    let mut offered: BTreeMap<(String, bool), BTreeSet<String>> = BTreeMap::new();
    for p in points {
        for c in p["classes"].as_array().unwrap() {
            offered.entry((c["class"].as_str().unwrap().into(), p["provider"] == true)).or_default().insert(p["key"].as_str().unwrap().into());
        }
    }
    let mut wrong = 0;
    for ((class, side), mine) in &offered {
        let (r, _) = run("by_class", json!({ "class": class, "provider": side })).await;
        let theirs = keys(&r["points"]);
        if theirs != *mine {
            wrong += 1;
            println!("{class} output={side}: one read {} / by class {}", mine.len(), theirs.len());
        }
    }
    println!("{} class sides compared, {wrong} differ", offered.len());
    // A point with more than one connection, or a type nobody named, is worth knowing about.
    println!("inputs with several outputs: {}", points.iter().filter(|p| p["provider"] == false && p["bound"].as_array().unwrap().len() > 1).count());
    for op in ["tree", "rooms", "network", "available", "servers"] {
        let (r, ms) = run(op, json!({})).await;
        println!("{op}: {ms} ms, {} bytes", r.to_string().len());
        if op == "network" {
            for n in r["rows"].as_array().unwrap() { println!("  type {} identified {} online {} status {:?} link {} search {}", n["address_type"], n["identified"], n["online"], n["status"], n["link_up"], n["ssdp_type"]) }
        }
        if op == "available" { for d in r["devices"].as_array().unwrap() { println!("  found type {} driver {}", d["type"], d["driver"]) } println!("  other {}", r["other"]) }
    }
    assert_eq!(wrong, 0);
}
