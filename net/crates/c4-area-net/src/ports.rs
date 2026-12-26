//! The ports of one device: the usual ones, more, all of them, or the ones that somebody types.
use crate::device::Hint;
use crate::engine::Engine;
use crate::scan::{self, Mode, Pace};
use crate::services;
use c4_ctx::{AreaError, AreaResult, Value, json};
use serde::Serialize;
use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub address: String,
    pub running: bool,
    pub stopped: bool,
    pub done: usize,
    pub total: usize,
    pub open: Vec<u16>,
    /// Something to know about the answer, in words.
    pub note: String,
}
#[derive(Default)]
pub struct Check(Mutex<(u64, Status, Option<tokio::task::AbortHandle>)>);
impl Check {
    pub fn status(&self) -> Status {
        self.0.lock().unwrap().1.clone()
    }
}

/// "80, 8000-8100" to ports, or one of the words.
pub fn parse(text: &str) -> AreaResult<BTreeSet<u16>> {
    match text.trim().to_lowercase().as_str() {
        "" | "usual" => return Ok(Mode::Normal.ports().collect()),
        "more" => return Ok(Mode::Deep.ports().collect()),
        "all" => return Ok((1..=u16::MAX).collect()),
        _ => {}
    }
    let bad = |s: &str| AreaError::bad_request(format!("\"{s}\" is not a port. Write ports like 80, 443 or 8000-8100. The highest is 65535."));
    let mut out = BTreeSet::new();
    for s in text.replace(" - ", "-").split([',', ';', ' ']).map(str::trim).filter(|s| !s.is_empty()) {
        let port = |t: &str| t.trim().parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| bad(s));
        match s.split_once('-') {
            Some((a, b)) if port(a)? <= port(b)? => out.extend(port(a)?..=port(b)?),
            Some(_) => return Err(AreaError::bad_request(format!("\"{s}\" ends before it starts."))),
            None => drop(out.insert(port(s)?)),
        }
    }
    if out.is_empty() { Err(bad(text)) } else { Ok(out) }
}

/// Ask these ports of one device in the list. Answers at once; the end comes as the event `net.ports`.
pub fn start(e: &Arc<Engine>, address: &str, text: &str) -> AreaResult<Status> {
    let mut ports = parse(text)?;
    let d = e.device(None, Some(address))?;
    let ip: Ipv4Addr = d.ip.parse().map_err(|_| AreaError::bad_request("This device has no address."))?;
    crate::target::check(&[ip], &[], true)?;
    if e.live.lock().unwrap().status.running {
        return Err(AreaError::conflict("A scan is running. Check the ports when it is done, or stop it first."));
    }
    let router = e.job.lock().unwrap().router_ports.get(&scan::net_of(ip)).cloned().unwrap_or_default();
    let left_out: Vec<u16> = router.into_iter().filter(|p| ports.remove(p)).collect();
    if ports.is_empty() {
        return Err(AreaError::conflict("On these ports the router answers for every address of that network, so nothing can be said about this device."));
    }
    let status = Status {
        address: d.ip.clone(),
        running: true,
        total: ports.len(),
        note: if left_out.is_empty() { String::new() } else { format!("Without port {}: there the router answers for everybody.", left_out.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")) },
        ..Default::default()
    };
    let run = {
        let mut c = e.check.0.lock().unwrap();
        if c.1.running {
            return Err(AreaError::conflict(format!("The ports of {} are being checked. Stop that first.", c.1.address)));
        }
        c.0 += 1;
        c.1 = status.clone();
        c.0
    };
    let me = e.clone();
    let task = tokio::spawn(async move { work(me, ip, ports, d.ports.into_keys().collect(), run).await });
    e.check.0.lock().unwrap().2 = Some(task.abort_handle());
    e.ctx.emit("net", "ports", json!(status));
    Ok(status)
}
pub fn stop(e: &Engine) -> bool {
    let s = {
        let mut c = e.check.0.lock().unwrap();
        if !c.1.running {
            return false;
        }
        if let Some(t) = c.2.take() {
            t.abort();
        }
        (c.1.running, c.1.stopped) = (false, true);
        c.1.clone()
    };
    e.keep();
    e.ctx.emit("net", "ports", json!(s));
    true
}

async fn work(e: Arc<Engine>, ip: Ipv4Addr, ports: BTreeSet<u16>, known: BTreeSet<u16>, run: u64) {
    // A handful at the pace of a scan. All of them would take seven minutes that way.
    let pace = Pace::of(if ports.len() > 2000 { 400.0 } else { 150.0 });
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Hint>();
    let all: Vec<u16> = ports.iter().copied().collect();
    let count = |p: u16, open: bool| {
        let mut c = e.check.0.lock().unwrap();
        if c.0 == run {
            c.1.done += 1;
            if open {
                c.1.open.push(p);
            }
        }
    };
    let look = scan::look_at_ports(ip, &all, &known, &pace, &tx, count);
    let mut look = std::pin::pin!(look);
    let mut tick = tokio::time::interval(Duration::from_millis(400));
    loop {
        tokio::select! {
            () = &mut look => break,
            Some(h) = rx.recv() => e.learn(ip, &[h], &BTreeSet::new()),
            _ = tick.tick() => e.ctx.emit("net", "ports", json!(e.check.status())),
        }
    }
    let mut last = vec![];
    while let Ok(h) = rx.try_recv() {
        last.push(h);
    }
    let status = {
        let mut c = e.check.0.lock().unwrap();
        if c.0 != run {
            return;
        }
        (c.1.running, c.1.done) = (false, c.1.total);
        c.1.open.sort_unstable();
        c.2 = None;
        c.1.clone()
    };
    let closed = ports.into_iter().filter(|p| !status.open.contains(p)).collect();
    e.learn(ip, &last, &closed);
    e.keep();
    e.ctx.emit("net", "ports", json!(status));
}

/// The status with the services in words, for who asked with `wait`.
pub async fn wait(e: &Arc<Engine>) -> Value {
    while e.check.status().running {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let s = e.check.status();
    let device = e.device(None, Some(&s.address)).ok();
    let answers: Vec<services::Service> = device.map(|d| d.answers).unwrap_or_default();
    let mut v = json!(s);
    v["answers"] = json!(answers);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ports() {
        let n = |t: &str| parse(t).map(|p| p.into_iter().collect::<Vec<_>>());
        assert_eq!(n("443, 80 8000-8002").unwrap(), [80, 443, 8000, 8001, 8002]);
        assert_eq!((n("usual").unwrap().len(), n("more").unwrap().len(), n("all").unwrap().len()), (services::PORTS.len(), services::PORTS.len() + services::MORE.len(), 65535));
        for bad in ["http", "0", "70000", "90-80", "-", ","] {
            assert_eq!(n(bad).unwrap_err().status, 400, "{bad}");
        }
    }
}
