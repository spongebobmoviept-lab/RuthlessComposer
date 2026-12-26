//! A recorded project with the real network engine behind it, for the screen tests and for
//! pictures (`c4-net --session`). No controller is involved.
use area::record::Recording;
use area::{Ctx, Value, json};
use std::sync::{Arc, Mutex};

/// What the engine answers from its own files, without sending anything to any network. Only
/// these run for real in a test: a test must never look at the network of the computer it runs on.
#[allow(dead_code)]
pub const QUIET: &[&str] = &["devices", "device", "device_set", "device_forget", "jobs", "job_open", "job_delete", "scans", "scan_compare", "list_set", "list_check", "export", "project_check", "project_accept", "term_logs", "commands", "command_set", "subnet", "maker", "speeds", "port_check_stop"];

/// Answer these ops of the network engine for real.
pub fn engine(mut rec: Recording, ctx: &Ctx, rt: &tokio::runtime::Handle, wanted: impl Fn(&str) -> bool) -> Recording {
    for o in c4_area_net::OPS.iter().filter(|o| wanted(o.name)) {
        let (ctx, rt) = (ctx.clone(), rt.clone());
        rec = rec.on("net", o.name, move |a| rt.block_on(c4_area_net::dispatch(o.name, a.clone(), &ctx)));
    }
    rec
}

/// The addresses of a recorded project can be changed, like on a controller.
pub fn project(rec: Recording) -> Recording {
    let of = |op: &str| rec.answers.iter().find(|a| a.area == "connections" && a.op == op).and_then(|a| a.ok.clone()).unwrap_or_default();
    let (state, found) = (Arc::new(Mutex::new(of("network"))), of("available"));
    let (a, b, c) = (state.clone(), state.clone(), state);
    fn row<'a>(v: &'a mut Value, q: &Value) -> &'a mut Value { v["rows"].as_array_mut().unwrap().iter_mut().find(|r| r["device_id"] == q["device"] && r["binding_id"] == q["binding"]).expect("a row of the project") }
    fn before(r: &Value) -> Value {
        let id = json!({ "device": r["device_id"], "binding": r["binding_id"] });
        if r["identified"] != true { return json!([{ "op": "network_clear", "args": id }]) }
        json!([{ "op": "network_set", "args": { "device": r["device_id"], "binding": r["binding_id"], "address": r["address"], "type": r["address_type"], "search_type": r["ssdp_type"] } }])
    }
    rec.on("connections", "network", move |_| Ok(a.lock().unwrap().clone()))
        .on("connections", "network_set", move |q| {
            let mut s = b.lock().unwrap();
            let r = row(&mut s, q);
            let undo = before(r);
            let auto = q["type"] == 1;
            let ip = if auto { found["devices"].as_array().unwrap().iter().find(|f| f["uuid"] == q["address"]).map_or(json!(""), |f| f["address"].clone()) } else { q["address"].clone() };
            (r["address"], r["address_type"], r["identified"], r["ip"], r["uuid"]) = (q["address"].clone(), q["type"].clone(), json!(true), ip, if auto { q["address"].clone() } else { json!("") });
            Ok(json!({ "set": true, "undo": undo }))
        })
        .on("connections", "network_clear", move |q| {
            let mut s = c.lock().unwrap();
            let r = row(&mut s, q);
            let undo = before(r);
            for k in ["address", "ip", "uuid"] { r[k] = json!("") }
            r["identified"] = json!(false);
            Ok(json!({ "cleared": true, "undo": undo }))
        })
}
