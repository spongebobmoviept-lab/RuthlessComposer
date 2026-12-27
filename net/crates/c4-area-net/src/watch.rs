//! Ping one or many addresses for as long as it is wanted, the way to an address, and names.
use crate::engine::Engine;
use crate::icmp::{Hop, hop};
use crate::{discover, http, sys};
use c4_ctx::{AreaError, AreaResult, Value, json};
use hickory_proto::op::{Message, MessageType, OpCode, Query};
use hickory_proto::rr::{Name, RData, RecordType};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Answers kept for each address: a day at one a second.
const KEEP: usize = 86_400;
const MOST: usize = 64;

struct Watch {
    target: String,
    ip: Ipv4Addr,
    started: i64,
    every: u64,
    /// Time and milliseconds; no milliseconds means no answer.
    samples: VecDeque<(i64, Option<f32>)>,
    /// Beginning and end of each time without an answer (two in a row or more).
    outages: Vec<(i64, Option<i64>)>,
    lost_in_row: u32,
    total: u64,
    lost: u64,
    running: bool,
    task: Option<tokio::task::AbortHandle>,
}
#[derive(Default)]
pub struct Watches(Mutex<(i64, BTreeMap<i64, Watch>)>);

#[derive(Serialize, Default, Debug, PartialEq)]
struct Stats {
    sent: u64,
    lost: u64,
    percent: f32,
    low: Option<f32>,
    middle: Option<f32>,
    high: Option<f32>,
    /// How much one answer differs from the next, on average.
    jitter: Option<f32>,
}
fn stats(s: impl Iterator<Item = Option<f32>>) -> Stats {
    let all: Vec<Option<f32>> = s.collect();
    let got: Vec<f32> = all.iter().flatten().copied().collect();
    let n = got.len() as f32;
    let some = |v: f32| (n > 0.0).then_some(v);
    Stats {
        sent: all.len() as u64,
        lost: (all.len() - got.len()) as u64,
        percent: if all.is_empty() { 0.0 } else { (all.len() - got.len()) as f32 * 100.0 / all.len() as f32 },
        low: some(got.iter().copied().fold(f32::MAX, f32::min)),
        middle: some(got.iter().sum::<f32>() / n.max(1.0)),
        high: some(got.iter().copied().fold(0.0, f32::max)),
        jitter: (got.len() > 1).then(|| got.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (n - 1.0)),
    }
}

/// `spread`: the answers of a long time drawn as `most` points: worst time and loss of each part.
fn points(s: &VecDeque<(i64, Option<f32>)>, since: i64, most: usize) -> Vec<Value> {
    let from = s.partition_point(|(t, _)| *t < since);
    let n = s.len() - from;
    let step = n.div_ceil(most.max(1)).max(1);
    let all: Vec<&(i64, Option<f32>)> = s.range(from..).collect();
    all.chunks(step)
        .map(|c| {
            let worst = c.iter().filter_map(|(_, m)| *m).fold(None, |a: Option<f32>, b| Some(a.map_or(b, |a| a.max(b))));
            json!([c[0].0, worst, c.iter().filter(|(_, m)| m.is_none()).count(), c.len()])
        })
        .collect()
}

impl Watches {
    pub async fn start(e: &Arc<Engine>, targets: &[String], every: u64) -> AreaResult<Vec<i64>> {
        let pinger = e.pinger().map_err(|x| AreaError::unsupported(format!("This computer does not allow ping: {x}")))?;
        let every = every.clamp(200, 60_000);
        let mut ids = vec![];
        for t in targets.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            let IpAddr::V4(ip) = http::resolve(t, 0).await?.ip() else { return Err(AreaError::unsupported(format!("{t} only has an IPv6 address, which cannot be watched yet."))) };
            let id = {
                let mut w = e.watches.0.lock().unwrap();
                let old = w.1.iter().find(|(_, x)| x.target == t).map(|(id, _)| *id);
                if old.is_none() && w.1.len() >= MOST {
                    return Err(AreaError::conflict(format!("{MOST} addresses are watched already. Take one off first.")));
                }
                let id = old.unwrap_or(w.0 + 1);
                w.0 = w.0.max(id);
                if let Some(o) = w.1.get_mut(&id) {
                    if o.running && o.every == every {
                        ids.push(id);
                        continue;
                    }
                    if let Some(t) = o.task.take() { t.abort() }
                    (o.running, o.every, o.ip, o.lost_in_row) = (true, every, ip, 0);
                } else {
                    w.1.insert(id, Watch { target: t.into(), ip, started: crate::device::now(), every, samples: VecDeque::new(), outages: vec![], lost_in_row: 0, total: 0, lost: 0, running: true, task: None });
                }
                id
            };
            let (me, p) = (e.clone(), pinger.clone());
            let task = tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(every));
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tick.tick().await;
                    let at = crate::device::now();
                    let ms = p.ping(ip, Duration::from_millis(every.clamp(1000, 3000))).await;
                    {
                        let mut w = me.watches.0.lock().unwrap();
                        let Some(w) = w.1.get_mut(&id) else { return };
                        w.add(at, ms);
                    }
                    me.ctx.emit("net", "ping", json!({ "id": id, "at": at, "ms": ms }));
                }
            });
            if let Some(w) = e.watches.0.lock().unwrap().1.get_mut(&id) { w.task = Some(task.abort_handle()) }
            ids.push(id);
        }
        if ids.is_empty() { return Err(AreaError::bad_request("Give an address or a name to watch.")) }
        Ok(ids)
    }
    /// Without an id: all. `forget`: also take it off the list.
    pub fn stop(&self, id: Option<i64>, forget: bool) {
        let mut w = self.0.lock().unwrap();
        for (_, x) in w.1.iter_mut().filter(|(i, _)| id.is_none_or(|w| w == **i)) {
            if let Some(t) = x.task.take() { t.abort() }
            x.running = false;
        }
        if forget { w.1.retain(|i, _| id.is_some_and(|w| w != *i)) }
    }
    pub fn read(&self, minutes: i64, most: usize) -> Value {
        let since = crate::device::now() - minutes.max(1) * 60_000;
        let w = self.0.lock().unwrap();
        json!({ "since": since, "watches": w.1.iter().map(|(id, w)| json!({
            "id": id, "target": w.target, "ip": w.ip, "every": w.every, "running": w.running, "started": w.started,
            "last": w.samples.back().map(|s| json!({ "at": s.0, "ms": s.1 })), "down": w.lost_in_row >= 2,
            "total": w.total, "lost": w.lost, "outages": w.outages.iter().rev().take(50).collect::<Vec<_>>(),
            "stats": stats(w.samples.iter().filter(|s| s.0 >= since).map(|s| s.1)),
            "points": points(&w.samples, since, most),
        })).collect::<Vec<_>>() })
    }
}
impl Watch {
    fn add(&mut self, at: i64, ms: Option<f32>) {
        self.total += 1;
        match ms {
            Some(_) => {
                if self.lost_in_row >= 2 && let Some(o) = self.outages.last_mut() { o.1 = Some(at) }
                self.lost_in_row = 0;
            }
            None => {
                self.lost += 1;
                self.lost_in_row += 1;
                if self.lost_in_row == 2 {
                    self.outages.push((self.samples.back().map_or(at, |s| s.0), None));
                    if self.outages.len() > 1000 { self.outages.remove(0); }
                }
            }
        }
        if self.samples.len() >= KEEP { self.samples.pop_front(); }
        self.samples.push_back((at, ms));
    }
}

/// The routers on the way. Every step is asked three times.
pub async fn trace(e: &Arc<Engine>, to: &str) -> AreaResult<Value> {
    let IpAddr::V4(ip) = http::resolve(to.trim(), 0).await?.ip() else { return Err(AreaError::unsupported("Only IPv4 for now.")) };
    let servers = sys::nics().into_iter().flat_map(|n| n.dns.into_iter().chain(n.gateway.map(|g| g.to_string()))).collect::<Vec<_>>();
    let mut hops = vec![];
    let mut arrived = false;
    let mut silent = 0;
    for ttl in 1..=30u8 {
        let mut asks = tokio::task::JoinSet::new();
        for _ in 0..3 { asks.spawn_blocking(move || hop(ip, ttl, Duration::from_millis(1200))); }
        let (mut who, mut ms, mut refused) = (Vec::<Ipv4Addr>::new(), Vec::<Option<f32>>::new(), false);
        while let Some(h) = asks.join_next().await {
            let (from, t) = match h.unwrap_or(Hop::Silent) {
                Hop::Arrived(t) => { arrived = true; (Some(ip), Some(t)) }
                Hop::Router(r, t) => (Some(r), Some(t)),
                Hop::Refused(r, t) => { refused = true; (Some(r), Some(t)) }
                Hop::Silent => (None, None),
            };
            ms.push(t);
            if let Some(f) = from && !who.contains(&f) { who.push(f) }
        }
        let name = match who.first() { Some(w) => name_of(e, *w, &servers).await, None => String::new() };
        silent = if who.is_empty() { silent + 1 } else { 0 };
        let h = json!({ "hop": ttl, "addresses": who, "ms": ms, "name": name, "refused": refused });
        e.ctx.emit("net", "trace", json!({ "target": to, "hop": h }));
        hops.push(h);
        // Five silent steps in a row: whatever comes after does not answer either.
        if arrived || refused || silent >= 5 { break }
    }
    while !arrived && hops.len() > 1 && silent > 1 { hops.pop(); silent -= 1 }
    Ok(json!({ "target": to, "address": ip, "arrived": arrived, "hops": hops }))
}
/// One step of a way that is measured again and again.
#[derive(Clone, Default, Serialize)]
struct Step {
    hop: u8,
    addresses: Vec<Ipv4Addr>,
    name: String,
    sent: u32,
    lost: u32,
    last: Option<f32>,
    average: Option<f32>,
    worst: Option<f32>,
    #[serde(skip)]
    sum: f64,
}
impl Step {
    fn add(&mut self, who: Option<Ipv4Addr>, ms: Option<f32>) {
        self.sent += 1;
        self.last = ms;
        match ms {
            Some(ms) => {
                self.sum += ms as f64;
                self.average = Some((self.sum / (self.sent - self.lost) as f64) as f32);
                self.worst = Some(self.worst.map_or(ms, |w| w.max(ms)));
            }
            None => self.lost += 1,
        }
        if let Some(w) = who
            && !self.addresses.contains(&w)
            && self.addresses.len() < 8
        {
            self.addresses.push(w);
        }
    }
}
#[derive(Default, Serialize)]
struct Kept {
    target: String,
    address: String,
    running: bool,
    started: i64,
    rounds: u32,
    /// The target itself answers.
    arrived: bool,
    steps: Vec<Step>,
    #[serde(skip)]
    run: u64,
    #[serde(skip)]
    task: Option<tokio::task::AbortHandle>,
}
/// The way that is measured until somebody stops it. One at a time.
#[derive(Default)]
pub struct Way(Mutex<Kept>);
/// After so long it was forgotten.
const LONGEST: Duration = Duration::from_secs(4 * 3600);

/// Find the way once, and then ask every step once a second.
pub async fn way_start(e: &Arc<Engine>, to: &str) -> AreaResult<Value> {
    let found = trace(e, to).await?;
    let ip: Ipv4Addr = found["address"].as_str().unwrap_or("").parse().map_err(|_| AreaError::unsupported("Only IPv4 for now."))?;
    let steps: Vec<Step> = found["hops"].as_array().into_iter().flatten().map(|h| Step { hop: h["hop"].as_u64().unwrap_or(0) as u8, addresses: serde_json::from_value(h["addresses"].clone()).unwrap_or_default(), name: h["name"].as_str().unwrap_or("").into(), ..Default::default() }).collect();
    let most = steps.len() as u8;
    way_stop(e);
    let run = {
        let mut w = e.way.0.lock().unwrap();
        let run = w.run + 1;
        *w = Kept { target: to.trim().into(), address: ip.to_string(), running: true, started: crate::device::now(), arrived: found["arrived"] == true, steps, run, ..Default::default() };
        run
    };
    let me = e.clone();
    let task = tokio::spawn(async move {
        let end = tokio::time::Instant::now() + LONGEST;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while tokio::time::Instant::now() < end {
            tick.tick().await;
            let mut asks = tokio::task::JoinSet::new();
            for ttl in 1..=most {
                asks.spawn_blocking(move || (ttl, hop(ip, ttl, Duration::from_millis(1000))));
            }
            while let Some(r) = asks.join_next().await {
                let Ok((ttl, h)) = r else { continue };
                let (who, ms) = match h { Hop::Arrived(t) => (Some(ip), Some(t)), Hop::Router(w, t) | Hop::Refused(w, t) => (Some(w), Some(t)), Hop::Silent => (None, None) };
                let mut w = me.way.0.lock().unwrap();
                if w.run != run { return }
                if let Some(s) = w.steps.get_mut(ttl as usize - 1) { s.add(who, ms) }
            }
            me.way.0.lock().unwrap().rounds += 1;
        }
        me.way.0.lock().unwrap().running = false;
    });
    e.way.0.lock().unwrap().task = Some(task.abort_handle());
    Ok(way(e))
}
pub fn way_stop(e: &Engine) {
    let mut w = e.way.0.lock().unwrap();
    if let Some(t) = w.task.take() { t.abort() }
    w.running = false;
}
pub fn way(e: &Engine) -> Value { json!(*e.way.0.lock().unwrap()) }

async fn name_of(e: &Engine, ip: Ipv4Addr, servers: &[String]) -> String {
    if let Ok(d) = e.device(None, Some(&ip.to_string())) && !d.name.is_empty() { return d.name }
    discover::reverse_name(ip, servers, Duration::from_millis(600)).await.and_then(|h| h.facts.into_iter().next()).map(|f| f.1).unwrap_or_default()
}

pub const TYPES: &[&str] = &["A", "AAAA", "CNAME", "MX", "TXT", "NS", "SRV", "PTR", "SOA"];

/// Ask name servers one by one, so that a wrong one shows.
pub async fn dns(name: &str, kind: &str, servers: &[String]) -> AreaResult<Value> {
    let text = name.trim().trim_end_matches('.');
    let mut kind = kind.to_uppercase();
    if !TYPES.contains(&kind.as_str()) { return Err(AreaError::bad_request(format!("The kind of answer is one of {}.", TYPES.join(", ")))) }
    // An address asks for its name.
    let q = match text.parse::<Ipv4Addr>() {
        Ok(ip) => { kind = "PTR".into(); let o = ip.octets(); format!("{}.{}.{}.{}.in-addr.arpa.", o[3], o[2], o[1], o[0]) }
        Err(_) => format!("{text}."),
    };
    let bad = || AreaError::bad_request(format!("\"{text}\" is not a name that can be looked up."));
    if text.is_empty() { return Err(bad()) }
    let q = Name::from_utf8(&q).map_err(|_| bad())?;
    let ty = RecordType::from_str(&kind).map_err(|_| bad())?;
    let mut from: Vec<(String, &str)> = servers.iter().map(|s| (s.trim().to_string(), "")).filter(|s| !s.0.is_empty()).collect();
    if from.is_empty() { from = sys::name_servers().await.into_iter().map(|s| (s.address, s.who)).collect() }
    if from.is_empty() { return Err(AreaError::unsupported("This computer has no name server set. Give the address of one.")) }
    let mut out = vec![];
    // Asked beside the others, so nobody waits for it longer than for them.
    let all: Vec<String> = from.iter().map(|s| s.0.clone()).collect();
    let trap = tokio::spawn({ let q = q.clone(); async move { answered_by_others(&all, NOBODY, 53, &q, ty).await } });
    for (s, who) in from {
        let start = std::time::Instant::now();
        let r = ask(&s, &q, ty).await;
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        out.push(match r {
            Ok((code, records)) => json!({ "server": s, "who": who, "ms": ms, "code": code, "records": records }),
            Err(why) => json!({ "server": s, "who": who, "ms": null, "error": why, "records": [] }),
        });
    }
    let mut v = json!({ "name": text, "type": kind, "answers": out });
    if let Ok(Some(note)) = trap.await { v["note"] = json!(note) }
    Ok(v)
}
/// Nothing stands at this address, anywhere: it is kept for examples (RFC 5737).
const NOBODY: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);
/// Some routers answer every lookup themselves, whoever it was sent to (#74). One is sent to where nobody is: with an answer from
/// there, no answer of a server outside this network says anything of that server. Only asked when one of them is outside.
async fn answered_by_others(servers: &[String], nobody: Ipv4Addr, port: u16, name: &Name, ty: RecordType) -> Option<String> {
    let outside = |s: &String| s.parse::<Ipv4Addr>().is_ok_and(|ip| !ip.is_private() && !ip.is_loopback() && !ip.is_link_local());
    if !servers.iter().any(outside) { return None }
    let mut m = Message::new(rand::random(), MessageType::Query, OpCode::Query);
    m.metadata.recursion_desired = true;
    m.add_query(Query::query(name.clone(), ty));
    let b = discover::one_answer(nobody, port, &m.to_vec().ok()?, Duration::from_millis(1500)).await?;
    Message::from_vec(&b).ok().filter(|r| r.metadata.id == m.metadata.id)?;
    Some("This network answers name lookups itself, also those sent to a server outside: one sent to an address where nothing stands was answered too. So an answer here does not show that the server was reached.".into())
}
async fn ask(server: &str, name: &Name, ty: RecordType) -> Result<(String, Vec<Value>), String> {
    let ip: Ipv4Addr = server.parse().map_err(|_| "This is not the address of a name server.".to_string())?;
    let mut m = Message::new(rand::random(), MessageType::Query, OpCode::Query);
    m.metadata.recursion_desired = true;
    m.add_query(Query::query(name.clone(), ty));
    let q = m.to_vec().map_err(|e| e.to_string())?;
    let mut r = None;
    for _ in 0..2 {
        if let Some(b) = discover::one_answer(ip, 53, &q, Duration::from_millis(1500)).await { r = Message::from_vec(&b).ok().filter(|r| r.metadata.id == m.metadata.id); if r.is_some() { break } }
    }
    let mut r = r.ok_or("It did not answer.")?;
    // Too long for one packet: again over TCP.
    if r.metadata.truncation && let Ok(b) = long(ip, &q).await && let Ok(full) = Message::from_vec(&b) { r = full }
    let code = format!("{}", r.metadata.response_code);
    Ok((code, r.answers.iter().map(|a| json!({ "name": a.name.to_string().trim_end_matches('.'), "type": a.record_type().to_string(), "ttl": a.ttl, "value": match &a.data { RData::TXT(t) => t.to_string(), d => d.to_string().trim_end_matches('.').to_string() } })).collect()))
}
async fn long(ip: Ipv4Addr, q: &[u8]) -> std::io::Result<Vec<u8>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut s = tokio::net::TcpStream::connect((ip, 53)).await?;
        s.write_all(&[&(q.len() as u16).to_be_bytes()[..], q].concat()).await?;
        let n = s.read_u16().await? as usize;
        let mut b = vec![0; n];
        s.read_exact(&mut b).await?;
        Ok(b)
    }).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #74: the router answers for a server that is not there. A stand-in on this computer plays the router.
    #[tokio::test]
    async fn an_answer_from_nobody_is_told() {
        let router = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = router.local_addr().unwrap().port();
        let asked = tokio::spawn(async move {
            let (mut n, mut buf) = (0, [0u8; 512]);
            while let Ok(Ok((l, from))) = tokio::time::timeout(Duration::from_millis(2500), router.recv_from(&mut buf)).await {
                n += 1;
                // The first one keeps its number and is an answer; the next one is another's.
                buf[2] |= 0x80;
                if n > 1 { buf[0] ^= 0xff }
                router.send_to(&buf[..l], from).await.unwrap();
            }
            n
        });
        let q = Name::from_utf8("www.example.").unwrap();
        let ask = |s: &str| { let (s, q) = (vec![s.to_string()], q.clone()); async move { answered_by_others(&s, Ipv4Addr::LOCALHOST, port, &q, RecordType::A).await } };
        // A server of this network is itself: nothing is sent for it.
        for s in ["192.168.1.1", "10.0.0.1", "127.0.0.1", "not an address"] { assert_eq!(ask(s).await, None) }
        assert!(ask("198.51.100.7").await.unwrap().contains("answers name lookups itself"));
        assert_eq!(ask("198.51.100.7").await, None);
        assert_eq!(asked.await.unwrap(), 2);
    }

    fn w() -> Watch { Watch { target: "x".into(), ip: Ipv4Addr::LOCALHOST, started: 0, every: 1000, samples: VecDeque::new(), outages: vec![], lost_in_row: 0, total: 0, lost: 0, running: true, task: None } }

    #[test]
    fn one_lost_answer_is_not_an_outage() {
        let mut x = w();
        for (i, ms) in [Some(1.0), None, Some(2.0), None, None, None, Some(4.0), None, None].into_iter().enumerate() { x.add(i as i64 * 1000, ms) }
        assert_eq!(x.outages, [(3000, Some(6000)), (7000, None)]);
        assert_eq!((x.total, x.lost), (9, 6));
    }
    #[test]
    fn a_step_that_loses_some() {
        let mut s = Step::default();
        let who = "192.0.2.1".parse().ok();
        for ms in [Some(2.0), None, Some(6.0), Some(4.0)] { s.add(ms.and(who), ms) }
        assert_eq!((s.sent, s.lost, s.last, s.average, s.worst, s.addresses.len()), (4, 1, Some(4.0), Some(4.0), Some(6.0), 1));
    }
    #[test]
    fn numbers_of_a_minute() {
        let s = stats([Some(1.0), Some(3.0), None, Some(2.0)].into_iter());
        assert_eq!((s.sent, s.lost, s.percent, s.low, s.middle, s.high, s.jitter), (4, 1, 25.0, Some(1.0), Some(2.0), Some(3.0), Some(1.5)));
        assert_eq!(stats([None].into_iter()).middle, None);
    }
    #[test]
    fn a_long_time_keeps_its_worst_moments() {
        let mut x = w();
        for i in 0..1000 { x.add(i, if i == 500 { None } else if i == 700 { Some(99.0) } else { Some(1.0) }) }
        let p = points(&x.samples, 0, 100);
        assert_eq!(p.len(), 100);
        assert_eq!((p[50][2].as_i64(), p[70][1].as_f64()), (Some(1), Some(99.0)));
    }
}
