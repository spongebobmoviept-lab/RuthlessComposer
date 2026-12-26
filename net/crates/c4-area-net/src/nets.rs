//! Every network there is a sign of: the ones this computer is on, its routes, addresses that devices announce from
//! another network, the addresses in the project, what the router turned out to have, what a person added, and
//! earlier scans. Nothing is sent to make this list; only [`find`] asks, and only the own router.
use crate::engine::{Engine, Job};
use crate::icmp::{Hop, hop};
use crate::scan::{Pace, net_of};
use crate::sys::{self, Nic, Route};
use crate::target;
use c4_ctx::{AreaError, AreaResult, Value, json};
use serde::Serialize;
use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Known {
    /// How it is typed: "192.168.2.0/24".
    pub range: String,
    /// "Wired network", "Behind the router".
    pub name: String,
    /// How it is known, in words.
    pub why: String,
    /// `own`, `route`, `heard`, `project`, `found`, `added`, `earlier`, or `stray`: only devices on the own cable with an
    /// address that does not fit there.
    pub from: &'static str,
    /// This computer is on it, so neighbours and announcements are heard.
    pub near: bool,
    pub virtual_net: bool,
    pub addresses: usize,
    /// Devices of the list that are in it.
    pub devices: usize,
    /// A scan of this job went through all of it.
    pub scanned: bool,
    /// Why it cannot be scanned in one go. Empty: it can.
    pub off: String,
}

/// An address of a network that somebody could want to scan.
pub fn worth(ip: Ipv4Addr) -> bool {
    // 172.17: what Docker gives to the insides of one computer.
    target::is_private(ip) && !ip.is_loopback() && !ip.is_link_local() && ip.octets()[..2] != [172, 17]
}
fn ends(range: &str) -> Option<(Ipv4Addr, Ipv4Addr, usize)> {
    let all = target::parse(range).ok()?;
    Some((*all.first()?, *all.last()?, all.len()))
}
fn inside(range: &str, of: &str) -> bool {
    match (ends(range), ends(of)) {
        (Some(a), Some(b)) => a.0 >= b.0 && a.1 <= b.1,
        _ => false,
    }
}
fn tokens(ranges: &str) -> Vec<String> {
    ranges.replace(" - ", "-").split([',', ';', ' ', '\n']).map(str::trim).filter(|r| !r.is_empty()).map(str::to_string).collect()
}

/// The list, the own networks first, each network once.
pub fn known(nics: &[Nic], routes: &[Route], j: &Job) -> Vec<Known> {
    let mut out: Vec<Known> = vec![];
    let mut add = |k: Known| {
        if out.iter().any(|o| o.off.is_empty() && inside(&k.range, &o.range) || o.range == k.range) {
            return;
        }
        out.push(k);
    };
    let near = |r: &str| ends(r).is_some_and(|e| nics.iter().any(|n| target::in_net(e.0, n.ip, n.prefix)));
    for n in nics {
        let what = if n.virtual_net { "Virtual network or VPN".into() } else { format!("{} network", n.label) };
        let part = if n.prefix < 22 { ". Large network: only the 254 addresses around this computer" } else { "" };
        add(Known { range: target::usual(n), name: what, why: format!("This computer is {} on {}{part}", n.ip, n.name), from: "own", near: true, virtual_net: n.virtual_net, ..Default::default() });
    }
    let other = |range: String, from: &'static str, why: String| {
        let near = near(&range);
        Known { name: if near { "Part of the own network" } else { "Another network" }.into(), range, why, from, near, ..Default::default() }
    };
    for r in routes.iter().filter(|r| worth(r.net) && !nics.iter().any(|n| (n.prefix == r.prefix) && target::in_net(r.net, n.ip, n.prefix))) {
        let mut k = other(format!("{}/{}", r.net, r.prefix), "route", r.through.map_or("This computer has a way there".into(), |g| format!("This computer has a way there, through {g}")));
        if r.prefix < 21 {
            k.off = "Too large for one scan. Type a part of it.".into();
        }
        add(k);
    }
    for r in &j.found_nets {
        add(other(r.clone(), "found", "Your router has this network".into()));
    }
    // How many, and whether all of them are on the own cable with an address that does not fit there.
    let mut heard: Vec<(String, usize, bool)> = vec![];
    for d in &j.devices {
        let Some(ip) = d.ip.parse().ok().filter(|ip| worth(*ip)) else { continue };
        let net = net_of(ip);
        let here = d.problems.iter().any(|p| p.starts_with("Wrong subnet"));
        match heard.iter_mut().find(|h| h.0 == net) {
            Some(h) => (h.1, h.2) = (h.1 + 1, h.2 && here),
            None => heard.push((net, 1, here)),
        }
    }
    let mut stray = vec![];
    for (net, n, here) in heard {
        let who = if n == 1 { "One device".to_string() } else { format!("{n} devices") };
        if here {
            stray.push(Known { off: "Nothing to scan there: such devices hang on this cable and are in the list".into(), ..other(net, "stray", format!("{who} on this cable with an address that does not fit here")) });
        } else {
            add(other(net, "heard", format!("{who} with such an address {} heard", if n == 1 { "was" } else { "were" })));
        }
    }
    for r in &j.project_nets {
        add(other(r.clone(), "project", "The open project has addresses there".into()));
    }
    for r in j.whole.iter().chain([&j.ranges]).flat_map(|r| tokens(r)).filter(|r| target::parse(r).is_ok()) {
        add(other(r, "earlier", "Scanned before in this job".into()));
    }
    for r in &j.nets {
        add(other(r.clone(), "added", "You added it".into()));
    }
    stray.into_iter().for_each(&mut add);
    let whole: BTreeSet<Ipv4Addr> = j.whole.iter().filter_map(|r| target::parse(r).ok()).flatten().collect();
    for k in &mut out {
        let Ok(all) = target::parse(&k.range) else { continue };
        k.addresses = all.len();
        k.devices = j.devices.iter().filter(|d| d.mark != "gone").filter_map(|d| d.ip.parse().ok()).filter(|ip| all.binary_search(ip).is_ok()).count();
        k.scanned = all.iter().all(|ip| whole.contains(ip));
        if k.from == "heard" && k.scanned {
            k.why = "Scanned before in this job".into();
        }
        if !k.near && !matches!(k.from, "own" | "route" | "found") && k.off.is_empty() {
            k.why += ". Behind the router";
        }
    }
    out
}

/// Every address of these ranges is in a known network that is not this computer's own.
pub fn covers(known: &[Known], ranges: &str) -> bool {
    let all = tokens(ranges);
    !all.is_empty() && all.iter().all(|r| known.iter().any(|k| k.off.is_empty() && inside(r, &k.range)))
}

impl Engine {
    pub async fn known_nets(&self) -> Vec<Known> {
        let (nics, routes) = (sys::nics(), sys::routes().await);
        known(&nics, &routes, &self.job.lock().unwrap())
    }
    /// Networks that a person typed, kept with the job.
    pub fn net_add(&self, text: &str) -> AreaResult<Vec<String>> {
        let ips = target::parse(text)?;
        target::check(&ips, &[], true)?;
        let mut j = self.job.lock().unwrap();
        let new: Vec<String> = tokens(text).into_iter().filter(|r| !j.nets.contains(r)).collect();
        j.nets.extend(new);
        self.save(&j);
        Ok(j.nets.clone())
    }
    pub fn net_forget(&self, range: &str) {
        let mut j = self.job.lock().unwrap();
        j.nets.retain(|r| r != range);
        j.found_nets.retain(|r| r != range);
        self.save(&j);
    }
}

/// Everything that is known and small enough, for one scan.
pub fn all(known: &[Known]) -> AreaResult<String> {
    let can: Vec<&Known> = known.iter().filter(|k| k.off.is_empty()).collect();
    if can.is_empty() {
        return Err(AreaError::conflict("This computer is not on a network. Plug in a cable or join a Wi-Fi network first."));
    }
    let n: usize = can.iter().map(|k| k.addresses).sum();
    if n > target::MOST {
        return Err(AreaError::bad_request(format!("All networks together have {n} addresses. One scan can take {}: choose some of them.", target::MOST)));
    }
    Ok(can.iter().map(|k| k.range.as_str()).collect::<Vec<_>>().join(", "))
}

/// So many addresses are asked before the page hears about them: about two seconds.
const PART: usize = 300;
/// The networks of these doors, each once.
fn distinct(doors: &[Ipv4Addr]) -> Vec<String> {
    let all: BTreeSet<Ipv4Addr> = doors.iter().copied().collect();
    let mut nets: Vec<String> = all.into_iter().map(net_of).collect();
    nets.dedup();
    nets
}

/// Where the router of a house usually is in its other networks: the first or the last address of each. The numbers that
/// people choose first stand first.
fn doors(own: Ipv4Addr) -> Vec<Ipv4Addr> {
    let [a, b, ..] = own.octets();
    let mut out = vec![];
    let common = |n: &u8| *n <= 30 || n.is_multiple_of(10) || *n >= 250;
    for n in (0..=255u8).filter(common) { out.extend([[a, b, n, 1], [a, b, n, 254], [192, 168, n, 1], [10, 0, n, 1], [10, n, 0, 1]]) }
    for n in 0..=255u8 { out.extend([[a, b, n, 1], [a, b, n, 254]]) }
    for n in 0..=255u8 { out.extend([[192, 168, n, 1], [10, 0, n, 1], [10, n, 0, 1]]) }
    out.extend((16..32).map(|n| [172, n, 0, 1]));
    let mut seen = BTreeSet::new();
    out.into_iter().map(Ipv4Addr::from).filter(|ip| worth(*ip) && seen.insert(*ip)).collect()
}

/// Which other networks does the own router have? It is asked at the addresses that a router usually has there. Every
/// question may pass no router at all, so only the own one can answer, and nothing leaves the house.
pub async fn find(e: &Arc<Engine>) -> AreaResult<Value> {
    if e.live.lock().unwrap().status.running {
        return Err(AreaError::conflict("A scan is running. Look for more networks when it is done."));
    }
    let _one = e.finding.try_lock().map_err(|_| AreaError::conflict("It is looking already."))?;
    let nics = sys::nics();
    let way = nics.iter().find(|n| n.default && n.gateway.is_some()).or(nics.iter().find(|n| n.gateway.is_some()));
    let Some(way) = way else { return Err(AreaError::conflict("This computer knows no router, so there is nobody to ask.")) };
    // What this computer holds for itself, for a virtual machine for example, it would answer itself.
    let mine = sys::own_nets().await;
    let near = |ip: Ipv4Addr| nics.iter().any(|n| target::in_net(ip, n.ip, n.prefix)) || mine.iter().any(|(net, prefix)| target::in_net(ip, *net, *prefix));
    let ask: Vec<Ipv4Addr> = doors(way.ip).into_iter().filter(|ip| !near(*ip)).collect();
    let pace = Pace::of(150.0);
    let before = e.job.lock().unwrap().found_nets.clone();
    let (total, mut done) = (ask.len(), 0);
    let mut found: Vec<Ipv4Addr> = vec![];
    // The likely ones first, and what each part found is told at once: the whole of it takes a while.
    for part in ask.chunks(PART) {
        let mut all = tokio::task::JoinSet::new();
        for ip in part.iter().copied() {
            pace.turn().await;
            all.spawn_blocking(move || matches!(hop(ip, 1, Duration::from_millis(400)), Hop::Arrived(_)).then_some(ip));
        }
        let had = found.len();
        while let Some(r) = all.join_next().await {
            found.extend(r.ok().flatten());
        }
        done += part.len();
        if distinct(&found).len() > 60 {
            e.job.lock().unwrap().found_nets = before;
            e.ctx.emit("net", "nets", json!({ "known": e.known_nets().await, "done": total, "total": total }));
            return Err(AreaError::conflict("This router answers at every address, so it does not tell which networks it has. Add them by hand."));
        }
        if found.len() > had {
            let mut now = distinct(&found);
            now.extend(before.iter().filter(|b| !now.contains(b)).cloned().collect::<Vec<_>>());
            e.job.lock().unwrap().found_nets = now;
            e.ctx.emit("net", "nets", json!({ "known": e.known_nets().await, "done": done, "total": total }));
        } else {
            e.ctx.emit("net", "nets", json!({ "done": done, "total": total }));
        }
    }
    found.sort();
    let doors = found.iter().map(Ipv4Addr::to_string).collect();
    let nets = distinct(&found);
    {
        let mut j = e.job.lock().unwrap();
        j.found_nets = nets.clone();
        j.found_doors = doors;
        e.save(&j);
    }
    Ok(json!({ "found": nets, "asked": ask.len(), "known": e.known_nets().await }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Device;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }
    fn nic(a: &str, prefix: u8) -> Nic {
        Nic { name: "eth0".into(), label: "Wired".into(), ip: ip(a), prefix, ..Default::default() }
    }
    #[allow(clippy::field_reassign_with_default)]
    fn job(ips: &[&str]) -> Job {
        let mut j = Job::default();
        j.devices = ips.iter().map(|i| Device { ip: i.to_string(), ..Default::default() }).collect();
        j
    }

    #[test]
    fn every_sign_of_a_network_counts_once() {
        let mut j = job(&["10.77.0.10", "10.88.0.24", "10.88.0.25", "169.254.3.4", "172.17.0.2", "8.8.8.8"]);
        j.project_nets = vec!["10.88.0.0/24".into(), "10.99.0.0/24".into()];
        j.found_nets = vec!["10.66.0.0/24".into()];
        j.nets = vec!["10.55.0.10-20".into(), "10.77.0.0/24".into()];
        j.whole = vec!["10.77.0.0/24, 10.44.0.0/24".into(), "10.77.0.1-20".into()];
        let routes = [Route { net: ip("10.33.0.0"), prefix: 24, through: Some(ip("10.77.0.2")) }, Route { net: ip("10.77.0.0"), prefix: 24, through: None }, Route { net: ip("10.0.0.0"), prefix: 8, through: Some(ip("10.77.0.3")) }];
        let all_nets = known(&[nic("10.77.0.50", 24)], &routes, &j);
        let got: Vec<_> = all_nets.iter().map(|k| (k.range.as_str(), k.from, k.near, k.devices, k.scanned)).collect();
        assert_eq!(got, [
            ("10.77.0.0/24", "own", true, 1, true), ("10.33.0.0/24", "route", false, 0, false), ("10.0.0.0/8", "route", false, 0, false), ("10.66.0.0/24", "found", false, 0, false),
            ("10.88.0.0/24", "heard", false, 2, false), ("10.99.0.0/24", "project", false, 0, false), ("10.44.0.0/24", "earlier", false, 0, true), ("10.55.0.10-20", "added", false, 0, false),
        ]);
        assert!(!all_nets[2].off.is_empty(), "too large");
        assert_eq!(all_nets[4].why, "2 devices with such an address were heard. Behind the router");
        assert_eq!(all(&all_nets).unwrap(), "10.77.0.0/24, 10.33.0.0/24, 10.66.0.0/24, 10.88.0.0/24, 10.99.0.0/24, 10.44.0.0/24, 10.55.0.10-20");
        assert!(all(&[]).is_err());
    }

    #[test]
    fn a_part_of_a_large_own_network_is_near() {
        let k = known(&[nic("10.77.3.50", 16)], &[], &job(&["10.77.9.9"]));
        assert_eq!((k[0].range.as_str(), k[1].range.as_str(), k[1].near), ("10.77.3.0/24", "10.77.9.0/24", true));
        assert!(!k[1].why.contains("router"));
    }

    #[test]
    fn asks_only_private_doors_and_not_too_many() {
        let d = doors(ip("192.168.4.20"));
        assert!(d.len() < 1700 && d.iter().all(|ip| target::is_private(*ip)), "{}", d.len());
        let first = &d[..PART];
        assert!(["192.168.10.1", "192.168.1.254", "10.0.20.1", "10.10.0.1"].iter().all(|a| first.contains(&ip(a))), "the usual ones are known after two seconds");
        assert_eq!(distinct(&[ip("192.168.9.254"), ip("192.168.2.1"), ip("192.168.9.1")]), ["192.168.2.0/24", "192.168.9.0/24"]);
        assert!(d.contains(&ip("192.168.20.1")) && d.contains(&ip("10.0.30.1")) && d.contains(&ip("192.168.7.254")));
    }
}
