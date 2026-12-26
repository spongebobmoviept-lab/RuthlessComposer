//! A deeper read-only pass over a live Director, through the reconnecting session.
//!
//!   C4_HOST=<controller> C4_CERT=<client-cert.pem> C4_KEY=<client-key.pem> \
//!     cargo run --example tour
//!
//! One connection (plus exactly one requested reconnect, to prove it). Nothing is written.
//! Prints counts and sizes only: no names from the project appear in the output.
//! Optional: `C4_TOUR_EXPORT=1` also reads the whole project (`Upload`, megabytes).

use c4_core::session::{Connector, Session, SessionOptions};
use c4_core::{agents, catalog, decode, program, ConnectOptions, Identity, DIRECTOR_PORT};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("TOUR FAILED: {e}");
        std::process::exit(1);
    }
}

fn s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

async fn run() -> Result<(), String> {
    let host = std::env::var("C4_HOST").map_err(|_| "set C4_HOST".to_string())?;
    let port: u16 = std::env::var("C4_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DIRECTOR_PORT);
    let identity = Identity::from_env().map_err(s)?;
    let session = Session::start(
        Connector::local(&host, port, &identity, ConnectOptions::default()),
        SessionOptions::default(),
    );
    let mut events = session.events();
    let t = Instant::now();
    let d = session.director().await.map_err(s)?;
    println!("session         : {} connected in {:?} ({})", session.label(), t.elapsed(), d.tls_info());

    // Heavy reads: the second one comes from the cache.
    let t = Instant::now();
    let items = session.items().await.map_err(s)?;
    let first = t.elapsed();
    let t = Instant::now();
    let again = session.items().await.map_err(s)?;
    println!(
        "items           : {} bytes, first read {:?}, second {:?} (same value: {})",
        items.raw.len(),
        first,
        t.elapsed(),
        std::sync::Arc::ptr_eq(&items, &again)
    );
    let flat = decode::items_flat(&items.root);
    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    for i in &flat {
        *by_type.entry(i.item_type.clone().unwrap_or_default()).or_default() += 1;
    }
    println!("item types      : {by_type:?}");

    let t = Instant::now();
    let full = session.items_full().await.map_err(s)?;
    println!("items with state: {} bytes in {:?}", full.raw.len(), t.elapsed());
    let vars = session.variables(Duration::from_secs(30)).await.map_err(s)?;
    let code = session.code_items(Duration::from_secs(30)).await.map_err(s)?;

    // Programming as text.
    let names = program::Names::from_replies(&full.root, Some(&vars.root));
    let evs = program::decode_events(&code.root, false);
    let text = program::render(&evs, &names);
    let steps: usize = evs.iter().map(|e| e.steps.len()).sum();
    let unnamed = text.lines().filter(|l| l.contains("Device #") || l.contains("event #")).count();
    println!(
        "programming     : {} events with code, {} top-level steps, {} lines of text, {} lines with an unresolved name",
        evs.len(),
        steps,
        text.lines().count(),
        unnamed
    );
    println!(
        "name maps       : {} devices, {} variables, {} declared events",
        names.devices.len(),
        names.variables.len(),
        program::declared_events(&full.root).len()
    );

    // Agents.
    let ag = agents::decode(&full.root);
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for a in &ag {
        *kinds.entry(a["kind"].as_str().unwrap_or("?").to_string()).or_default() += 1;
    }
    println!("agents          : {} decoded: {kinds:?}", ag.len());
    let dump = serde_json::to_string(&ag).map_err(s)?;
    println!("agents model    : {} bytes of JSON, {} redacted values", dump.len(), dump.matches("[redacted]").count());

    // Read-only agent requests, to the agents this project has.
    let agent_files: Vec<&str> = flat
        .iter()
        .filter(|i| i.item_type.as_deref() == Some("9"))
        .filter_map(|i| i.driver.as_deref())
        .collect();
    println!("agent drivers   : {agent_files:?}");
    let agent_id = |file: &str| {
        flat.iter()
            .find(|i| i.item_type.as_deref() == Some("9") && i.driver.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(file)))
            .and_then(|i| i.id.parse::<i64>().ok())
    };
    if let Some(id) = agent_id("control4_agent_adv_lighting.c4i") {
        let list = d.get_scene_list(id).await.map_err(s)?;
        let ids: Vec<i64> = list.root.iter("scene_id").filter_map(|e| e.text.trim().parse().ok()).collect();
        println!("lighting scenes : {} in GET_SCENE_LIST ({} bytes, ok={})", ids.len(), list.raw.len(), list.ok());
        if let Some(first) = ids.first() {
            let sc = d.get_scene(id, *first).await.map_err(s)?;
            let members = sc.root.iter("AdvSceneMember").count();
            let elements: Vec<_> = sc
                .root
                .iter("AdvSceneMember")
                .flat_map(|m| m.find_all("all_elements/element"))
                .collect();
            println!("one scene       : {} members, {} elements ({} bytes)", members, elements.len(), sc.raw.len());
            if let Some(e) = elements.first() {
                // The stored value formats (what an EDIT_ELEMENT would have to send back).
                let fields: Vec<String> = e.children.iter().map(|c| format!("{}={:?}", c.name, c.text.trim())).collect();
                println!("element fields  : {}", fields.join(" "));
                println!("element as edits: {} edit commands", c4_core::agentcmd::ElementEdit::all_from_element(e).len());
            }
        }
    } else {
        println!("lighting scenes : no Advanced Lighting agent in this project");
    }
    if let Some(id) = agent_id("control4_agent_timer.c4i") {
        let r = d.agent_timers(id).await.map_err(s)?;
        println!("timer agent     : {} timers (ok={})", r.root.iter("timer").count(), r.ok());
    }
    if let Some(id) = agent_id("control4_agent_scheduler.c4i") {
        let r = d.get_agent_info(id).await.map_err(s)?;
        println!("scheduler info  : {} bytes (ok={}, fault={:?})", r.raw.len(), r.ok(), r.fault().unwrap_or(""));
        if r.raw.len() < 200 {
            println!("  short reply   : {}", r.raw);
        }
        let occ = d.get_schedule_occurrences((1, 1, 2027), (7, 1, 2027)).await.map_err(s)?;
        println!("occurrences     : {} bytes (ok={}), elements: {:?}", occ.raw.len(), occ.ok(), occ.root.children.iter().map(|c| c.name.as_str()).take(4).collect::<Vec<_>>());
    }
    let sun = d.get_sunrise_sunset(21, 6, 2026).await.map_err(s)?;
    println!("sunrise/sunset  : ok={} fault={:?} {} bytes", sun.ok(), sun.fault().unwrap_or(""), sun.raw.len());
    println!("  reply shape   : {:?}", sun.root.descendants().map(|e| e.name.clone()).take(12).collect::<Vec<_>>());
    // One proxy device: the lists Composer's programming pane asks for.
    let light = flat.iter().find(|i| i.item_type.as_deref() == Some("7") && i.proxy.as_deref() == Some("light_v2"));
    let any = flat.iter().find(|i| i.item_type.as_deref() == Some("7"));
    if let Some(dev) = light.or(any).and_then(|i| i.id.parse::<i64>().ok()) {
        let c = d.get_device_commands(dev).await.map_err(s)?;
        let e = d.get_device_events(dev).await.map_err(s)?;
        let k = d.get_device_conditionals(dev).await.map_err(s)?;
        println!(
            "one device      : GET_COMMANDS ok={} {} bytes, GET_EVENTS ok={} {} bytes, GET_CONDITIONALS ok={} {} bytes",
            c.ok(), c.raw.len(), e.ok(), e.raw.len(), k.ok(), k.raw.len()
        );
        for r in [&c, &e, &k] {
            if r.raw.len() < 200 {
                println!("  short reply   : {}", r.raw);
            }
        }
    }

    if std::env::var("C4_TOUR_EXPORT").ok().as_deref() == Some("1") {
        let t = Instant::now();
        let xml = d.export_project(None).await.map_err(s)?;
        println!("export project  : {} bytes in {:?}, starts with <currentstate: {}", xml.len(), t.elapsed(), xml.starts_with("<currentstate"));
    }

    // Events: everything seen must be a name the catalog knows.
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let until = Instant::now() + Duration::from_secs(6);
    while let Ok(Ok(ev)) = tokio::time::timeout_at(until.into(), events.recv()).await {
        *seen.entry(ev.name).or_default() += 1;
    }
    let unknown: Vec<&String> = seen.keys().filter(|n| catalog::event(n).is_none()).collect();
    println!("events so far   : {seen:?}; not in the catalog: {unknown:?}");
    println!("link            : idle {:?}, age {:?}", d.idle(), d.age());

    // One requested reconnect: the same event receiver keeps working on the new connection.
    session.reconnect_now();
    let t = Instant::now();
    let mut state = session.state();
    while session.stats().connects < 2 || !session.is_connected() {
        tokio::time::timeout(Duration::from_secs(30), state.changed())
            .await
            .map_err(|_| "no reconnect within 30 s".to_string())?
            .map_err(s)?;
    }
    println!("reconnect       : back in {:?}; old handle connected: {}", t.elapsed(), d.is_connected());
    let ev = tokio::time::timeout(Duration::from_secs(20), events.recv())
        .await
        .map_err(|_| "no event after the reconnect".to_string())?
        .map_err(s)?;
    println!("event after     : {}", ev.name);
    let t = Instant::now();
    let after = session.items().await.map_err(s)?;
    println!("items after     : {} bytes in {:?} (read again: {})", after.raw.len(), t.elapsed(), !std::sync::Arc::ptr_eq(&items, &after));
    println!("session stats   : {:?}", session.stats());
    session.close().await;
    println!("TOUR OK");
    Ok(())
}
