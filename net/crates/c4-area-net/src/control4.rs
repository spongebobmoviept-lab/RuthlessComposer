//! Is this controller reachable, with everything Composer and this program need?
//!
//! Only connects and reads one status page that needs no sign-in. Nothing is sent to the
//! Director, no sign-in is tried, and nothing changes on the controller.
use crate::engine::Engine;
use crate::http::{Request, Url, speaks_tls};
use crate::target;
use c4_ctx::{AreaError, AreaResult, Value, json};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

/// What happened at a port.
#[derive(Debug, PartialEq)]
enum Knock {
    Open(f32),
    /// The device is there and says no.
    Closed,
    /// Nothing at all: a firewall, or no device.
    Silent,
}
async fn knock(ip: Ipv4Addr, port: u16) -> Knock {
    let t = Instant::now();
    match tokio::time::timeout(Duration::from_secs(3), TcpStream::connect((ip, port))).await {
        Ok(Ok(_)) => Knock::Open(t.elapsed().as_secs_f32() * 1000.0),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Knock::Closed,
        _ => Knock::Silent,
    }
}

/// Port, what it is called, what it is needed for.
const PORTS: [(u16, &str, &str); 3] = [(5021, "Director", "Composer and this program work through it"), (443, "Files and apps", "driver files, the phone app and touch screens"), (5810, "System manager", "logs and restarting services")];

pub async fn check(e: &Arc<Engine>, ip: Ipv4Addr) -> AreaResult<Value> {
    if !target::is_private(ip) && !ip.is_loopback() {
        return Err(AreaError::new(403, "public_address", "Only a controller on a private network is checked here."));
    }
    let host = ip.to_string();
    let ping = async {
        let p = e.pinger().ok()?;
        for _ in 0..3 {
            if let Some(ms) = p.ping(ip, Duration::from_millis(800)).await {
                return Some(ms);
            }
        }
        None
    };
    let (ping, a, b, c, secure, page) = tokio::join!(ping, knock(ip, PORTS[0].0), knock(ip, PORTS[1].0), knock(ip, PORTS[2].0), director(&host), status(ip));
    let open = |k: &Knock| matches!(k, Knock::Open(_));
    let there = ping.is_some() || [&a, &b, &c].iter().any(|k| **k != Knock::Silent);
    let mut steps = vec![json!({ "what": "Ping", "ok": ping.map(|_| true), "ms": ping, "says": match ping {
        Some(_) => "It answers.",
        None if there => "It does not answer a ping, but it is there.",
        None => "No answer.",
    } })];
    for (k, (port, name, why)) in [&a, &b, &c].into_iter().zip(PORTS) {
        let says = match k {
            Knock::Open(_) if port == 5021 && secure == Some(false) => "Something answers there, but not like a Director.".to_string(),
            Knock::Open(_) => "Open.".into(),
            Knock::Closed => "Closed: nothing runs there.".into(),
            Knock::Silent if there => "No answer: a firewall holds it back, or the controller is still starting.".into(),
            Knock::Silent => "No answer.".into(),
        };
        let ok = match k {
            Knock::Open(_) => Some(port != 5021 || secure != Some(false)),
            Knock::Closed => Some(false),
            // No answer is not the same as closed.
            Knock::Silent => None,
        };
        steps.push(json!({ "what": name, "port": port, "why": why, "ok": ok, "ms": if let Knock::Open(ms) = k { Some(*ms) } else { None }, "says": says }));
    }
    // On the main controller the status page says "connected"; on the others "disabled".
    let director = page.as_ref().and_then(|v| v["director"].as_str()).map(str::to_lowercase);
    let main = match director.as_deref() {
        Some("connected") => Some(true),
        Some("disabled") => Some(false),
        _ => None,
    };
    let text = match (there, main, open(&a)) {
        (false, ..) => "Nothing answers at this address.",
        (_, Some(false), _) => "This is not the main controller of its system. Connect to the main one.",
        (_, _, true) if secure == Some(false) => "Something else than a Director answers here.",
        (_, Some(true), true) => "This is the main controller, and its Director answers.",
        (_, _, true) => "Its Director answers.",
        (_, Some(true), false) => "This is the main controller, but its Director does not answer on port 5021.",
        (_, None, false) if a == Knock::Closed => "Its Director does not run: it is starting, stopped, or this is not the main controller.",
        _ => "It is there, but port 5021 does not answer.",
    };
    let good = open(&a) && secure != Some(false) && main != Some(false);
    Ok(json!({ "address": ip.to_string(), "good": good, "main": main, "director": director, "text": text, "steps": steps, "at": crate::device::now() }))
}

/// A Director speaks TLS and wants to see the certificate of Composer. We show none: it breaks
/// off, and that is answer enough.
async fn director(host: &str) -> Option<bool> {
    speaks_tls(host, PORTS[0].0).await
}
async fn status(ip: Ipv4Addr) -> Option<Value> {
    let u = Url::parse(&format!("https://{ip}/api/v1/status")).ok()?;
    let r = Request::get(u).limit(Duration::from_secs(6)).most(64 << 10).send().await.ok()?;
    (r.status == 200).then(|| serde_json::from_str(&r.text()).ok()).flatten()
}
