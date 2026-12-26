//! How fast: to the internet, or to another computer that runs this program or iperf3.
//!
//! The internet test fetches and sends made-up bytes over several connections at once and counts
//! them; it runs only when it is asked for and stops at a limit of data. The test between two
//! computers speaks the iperf3 protocol, both sides of it: one connection for the talk (single
//! bytes for each step, JSON with its length in front) and one or more for the data.
use crate::device::now;
use crate::engine::{Engine, read_json, slug, write_json};
use crate::http::{self, Url};
use crate::tools::{Services, friend, here, no_port};
use crate::{sys, target};
use c4_ctx::{AreaError, AreaResult, Value, json};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

/// Used when no other server is given. It is asked only when a person starts the test.
const SERVER: &str = "https://speed.cloudflare.com";
/// The port of iperf3.
pub const PORT: u16 = 5201;
const BLOCK: usize = 128 << 10;

/// One direction.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    pub mbps: f64,
    pub bytes: u64,
    /// Seconds and Mb/s, five times a second.
    pub points: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub at: i64,
    /// "internet" or "computer"
    pub kind: String,
    pub to: String,
    pub down: Option<Way>,
    pub up: Option<Way>,
    /// Milliseconds until the other side answers: quiet, and while the line is full.
    pub ping: Option<f32>,
    pub loaded: Option<f32>,
    /// Which network of this computer it went over, and how fast that link is.
    pub over: String,
    pub link: Option<u64>,
    /// Why a part is missing.
    pub note: String,
}

/// The running test, to stop it, and one at a time.
#[derive(Default)]
pub struct Speed {
    turn: tokio::sync::Mutex<()>,
    stop: tokio::sync::Notify,
}

pub struct Ask<'a> {
    pub to: &'a str,
    pub server: &'a str,
    pub port: u16,
    pub seconds: u64,
    pub streams: usize,
    /// Bytes for each direction.
    pub most: u64,
}

pub fn stop(e: &Engine) {
    e.speed.stop.notify_waiters();
}

pub async fn test(e: &Arc<Engine>, a: Ask<'_>) -> AreaResult<Value> {
    let Ok(_turn) = e.speed.turn.try_lock() else { return Err(AreaError::conflict("A speed test is running already.")) };
    let work = async {
        let mut o = if a.to == "internet" { internet(e, &a).await? } else { computer(e, &a).await? };
        o.at = now();
        Ok::<_, AreaError>(o)
    };
    let o = tokio::select! {
        r = work => r?,
        _ = e.speed.stop.notified() => return Err(AreaError::new(409, "stopped", "Stopped. Nothing was kept.")),
    };
    let file = file(e);
    let mut all: Vec<Outcome> = read_json(&file).unwrap_or_default();
    all.insert(0, o.clone());
    all.truncate(100);
    let _ = write_json(&file, &all);
    Ok(json!(o))
}
fn file(e: &Engine) -> PathBuf {
    e.dir.join("speeds").join(format!("{}.json", slug(&e.job.lock().unwrap().name)))
}
/// The results of this job, newest first.
pub fn kept(e: &Engine) -> Value {
    json!({ "results": read_json::<Vec<Outcome>>(&file(e)).unwrap_or_default() })
}

/// The network of this computer that leads to an address.
fn over(to: IpAddr) -> (String, Option<u64>) {
    let IpAddr::V4(to) = to else { return ("IPv6".into(), None) };
    let all = sys::nics();
    let n = all.iter().find(|n| target::in_net(to, n.ip, n.prefix)).or(all.iter().find(|n| n.default));
    n.map_or((String::new(), None), |n| (format!("{} ({})", n.label, n.name), n.speed))
}

/// Count what the workers move, five times a second, until the time or the data is used up.
/// The workers are still running after it: the caller ends them.
async fn count(e: &Engine, phase: &str, bytes: &AtomicU64, work: &mut JoinSet<AreaResult<()>>, seconds: f32, most: u64) -> AreaResult<Way> {
    let start = Instant::now();
    let mut way = Way::default();
    let mut marks: Vec<(f32, u64)> = vec![(0.0, 0)];
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    tick.tick().await;
    let mut failed = None;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            Some(r) = work.join_next() => {
                if let Ok(Err(x)) = r { failed = Some(x) }
                if !work.is_empty() { continue }
            }
        }
        let (t, n) = (start.elapsed().as_secs_f32(), bytes.load(Relaxed));
        if t - marks.last().unwrap().0 > 0.05 {
            marks.push((t, n));
            // Over the last half second: single steps jump too much for the eye.
            let (a, b) = marks[marks.len().saturating_sub(4)];
            let mbps = (n - b) as f32 * 8e-6 / (t - a).max(0.01);
            way.points.push((t, mbps));
            e.ctx.emit("net", "speed", json!({ "phase": phase, "t": t, "mbps": mbps, "of": seconds }));
        }
        if t >= seconds || n >= most || work.is_empty() {
            break;
        }
    }
    let (end, all) = *marks.last().unwrap();
    if all == 0 {
        return Err(failed.unwrap_or_else(|| AreaError::new(502, "nothing", "Nothing came through.")));
    }
    // The first moments, while the connections get up to speed, do not count.
    let warm = (end * 0.25).min(1.5);
    let from = marks.iter().find(|m| m.0 >= warm).filter(|m| end - m.0 > 0.3).unwrap_or(&marks[0]);
    way.bytes = all;
    way.mbps = (all - from.1) as f64 * 8e-6 / (end - from.0).max(0.01) as f64;
    Ok(way)
}

// -------------------------------------------------------------------- internet

async fn knock(to: SocketAddr) -> Option<f32> {
    let t = Instant::now();
    tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(to)).await.ok()?.ok()?;
    Some(t.elapsed().as_secs_f32() * 1000.0)
}
fn typical(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}
/// Answer times while the line is full, until this is dropped.
struct Busy {
    task: tokio::task::AbortHandle,
    all: Arc<std::sync::Mutex<Vec<f32>>>,
}
impl Drop for Busy {
    fn drop(&mut self) {
        self.task.abort();
    }
}
fn watch(to: SocketAddr) -> Busy {
    let all = Arc::new(std::sync::Mutex::new(vec![]));
    let mine = all.clone();
    let task = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if let Some(ms) = knock(to).await {
                mine.lock().unwrap().push(ms);
            }
        }
    });
    Busy { task: task.abort_handle(), all }
}

/// The certificate is not one that this computer trusts. Is it somebody else who answered? Only then no test makes sense: a
/// guest page has a certificate for another name. The right name with a signature that is not known is the internet all the
/// same, seen through a virus scanner or with a wrong clock: then the test runs, and this is the note to it.
fn doubt(t: &http::Tls, host: &str) -> AreaResult<Option<String>> {
    if t.trusted {
        return Ok(None);
    }
    let names = |c: &http::Cert| c.names.iter().any(|n| n.eq_ignore_ascii_case(host) || n.strip_prefix("*.").is_some_and(|end| host.split_once('.').is_some_and(|(_, rest)| rest.eq_ignore_ascii_case(end))));
    if !t.chain.first().is_some_and(names) {
        return Err(AreaError::new(502, "not_the_internet", "Something else answered in place of the internet, like the sign-in page of a guest network. Open a web page once, then test again."));
    }
    Ok(Some(format!("The speed is right, but this computer does not trust the certificate of {host} ({}). A virus scanner that looks into secure connections does that, or a clock that is wrong.", t.why_not.as_deref().unwrap_or("no reason given"))))
}

/// `speed_partners`: which computers of the list take a test right now? Each is only asked whether the port of the test is open.
pub async fn partners(e: &Arc<Engine>) -> Value {
    let all: Vec<crate::device::Device> = {
        let j = e.job.lock().unwrap();
        j.devices.iter().filter(|d| matches!(d.kind.as_str(), "computer" | "storage" | "") && !d.is_me() && !matches!(d.mark.as_str(), "gone" | "unchecked") && d.ip.parse().is_ok_and(target::is_private)).cloned().collect()
    };
    let mut asks = JoinSet::new();
    for (i, d) in all.iter().enumerate() {
        let Ok(ip) = d.ip.parse::<std::net::Ipv4Addr>() else { continue };
        asks.spawn(async move { (i, tokio::time::timeout(Duration::from_millis(900), TcpStream::connect((ip, PORT))).await.is_ok_and(|r| r.is_ok())) });
    }
    let mut ready = vec![false; all.len()];
    while let Some(r) = asks.join_next().await {
        if let Ok((i, yes)) = r {
            ready[i] = yes;
        }
    }
    let of = |want: bool| all.iter().zip(&ready).filter(|(d, r)| **r == want && (want || d.kind == "computer")).map(|(d, _)| json!({ "address": d.ip, "name": d.label() })).collect::<Vec<_>>();
    json!({ "ready": of(true), "not": of(false), "asked": all.len(), "at": crate::device::now() })
}

async fn internet(e: &Arc<Engine>, a: &Ask<'_>) -> AreaResult<Outcome> {
    // The made-up house has a server of its own; nothing of it reaches the real internet.
    let house = std::env::var("C4NET_SPEED").unwrap_or_default();
    let u = Url::parse(match (a.server, house.as_str()) { ("", "") => SERVER, ("", h) => h, (s, _) => s })?;
    // The first connection also tells whether this really is the internet.
    let c = http::connect(&u.host, u.port, u.tls).await.map_err(|x| AreaError::new(502, "no_internet", format!("The internet did not answer. {}", x.message)))?;
    let note = c.tls.as_ref().map_or(Ok(None), |t| doubt(t, &u.host))?;
    let to = c.address;
    drop(c);
    let mut quiet = vec![];
    for i in 0..5 {
        quiet.extend(knock(to).await);
        e.ctx.emit("net", "speed", json!({ "phase": "ping", "t": i, "mbps": 0.0, "of": 5 }));
    }
    let (over, link) = over(to.ip());
    let mut o = Outcome { kind: "internet".into(), to: u.host.clone(), ping: typical(quiet), over, link, note: note.unwrap_or_default(), ..Default::default() };
    let busy = watch(to);
    for down in [true, false] {
        let bytes = Arc::new(AtomicU64::new(0));
        let mut work = JoinSet::new();
        for _ in 0..a.streams.clamp(1, 16) {
            let (u, bytes) = (u.clone(), bytes.clone());
            work.spawn(async move { if down { pull(&u, &bytes).await } else { push(&u, &bytes).await } });
        }
        match count(e, if down { "down" } else { "up" }, &bytes, &mut work, a.seconds as f32, a.most).await {
            Ok(w) if down => o.down = Some(w),
            Ok(w) => o.up = Some(w),
            Err(x) if down => return Err(x),
            Err(x) => o.note = format!("Sending was not measured. {} {}", x.message, o.note).trim().into(),
        }
        work.shutdown().await;
    }
    o.loaded = typical(busy.all.lock().unwrap().clone());
    Ok(o)
}

/// The head of an answer: its number, and how many bytes follow.
async fn head(c: &mut (impl AsyncRead + Unpin), host: &str) -> AreaResult<(u16, Option<u64>, Vec<u8>)> {
    let mut b = vec![];
    let mut part = [0; 2048];
    let end = loop {
        if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = c.read(&mut part).await.map_err(|x| http::broken(host, &x))?;
        if n == 0 || b.len() > 64 << 10 {
            return Err(AreaError::new(502, "closed", format!("{host} closed the connection.")));
        }
        b.extend_from_slice(&part[..n]);
    };
    let text = String::from_utf8_lossy(&b[..end]).into_owned();
    let status = text.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let size = text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))?.1.trim().parse().ok());
    match status {
        200..300 => Ok((status, size, b.split_off(end))),
        429 => Err(AreaError::new(502, "busy", format!("{host} had enough tests from here for now. Try again in some minutes."))),
        _ => Err(AreaError::new(502, "refused", format!("{host} does not offer a speed test (answer {status})."))),
    }
}
async fn pull(u: &Url, bytes: &AtomicU64) -> AreaResult<()> {
    let mut c = http::connect(&u.host, u.port, u.tls).await?.stream;
    let ask = format!("GET {}/__down?bytes=50000000 HTTP/1.1\r\nHost: {}\r\nUser-Agent: network tools\r\nAccept: */*\r\n\r\n", u.path.trim_end_matches('/'), u.host_header());
    let mut b = vec![0; BLOCK];
    loop {
        c.write_all(ask.as_bytes()).await.map_err(|x| http::broken(&u.host, &x))?;
        let (_, size, first) = head(&mut c, &u.host).await?;
        bytes.fetch_add(first.len() as u64, Relaxed);
        let mut left = size.map_or(u64::MAX, |s| s.saturating_sub(first.len() as u64));
        while left > 0 {
            let most = left.min(BLOCK as u64) as usize;
            let n = c.read(&mut b[..most]).await.map_err(|x| http::broken(&u.host, &x))?;
            if n == 0 {
                return if size.is_none() { Ok(()) } else { Err(AreaError::new(502, "closed", format!("{} closed the connection.", u.host))) };
            }
            bytes.fetch_add(n as u64, Relaxed);
            left -= n as u64;
        }
    }
}
async fn push(u: &Url, bytes: &AtomicU64) -> AreaResult<()> {
    const SIZE: usize = 25_000_000;
    let mut c = http::connect(&u.host, u.port, u.tls).await?.stream;
    let ask = format!("POST {}/__up HTTP/1.1\r\nHost: {}\r\nUser-Agent: network tools\r\nContent-Type: application/octet-stream\r\nContent-Length: {SIZE}\r\n\r\n", u.path.trim_end_matches('/'), u.host_header());
    let b = noise();
    loop {
        c.write_all(ask.as_bytes()).await.map_err(|x| http::broken(&u.host, &x))?;
        let mut left = SIZE;
        while left > 0 {
            let n = c.write(&b[..left.min(b.len())]).await.map_err(|x| http::broken(&u.host, &x))?;
            bytes.fetch_add(n as u64, Relaxed);
            left -= n;
        }
        c.flush().await.map_err(|x| http::broken(&u.host, &x))?;
        let (_, size, first) = head(&mut c, &u.host).await?;
        let mut left = size.unwrap_or(0).saturating_sub(first.len() as u64);
        let mut rest = [0; 4096];
        while left > 0 {
            let n = c.read(&mut rest).await.map_err(|x| http::broken(&u.host, &x))?;
            if n == 0 {
                return Ok(());
            }
            left = left.saturating_sub(n as u64);
        }
    }
}
/// Bytes that no line on the way can make smaller.
fn noise() -> Vec<u8> {
    let mut b = vec![0; BLOCK];
    rand::fill(&mut b[..]);
    b
}

// -------------------------------------------------------------------- iperf3

/// The steps of a test, as iperf3 numbers them.
mod step {
    pub const START: u8 = 1;
    pub const RUNNING: u8 = 2;
    pub const END: u8 = 4;
    pub const PARAMS: u8 = 9;
    pub const STREAMS: u8 = 10;
    pub const SERVER_STOPS: u8 = 11;
    pub const CLIENT_STOPS: u8 = 12;
    pub const RESULTS: u8 = 13;
    pub const SHOW: u8 = 14;
    pub const DONE: u8 = 16;
    pub const DENIED: u8 = 0xFF;
    pub const ERROR: u8 = 0xFE;
}
/// 36 letters and a zero: every connection of a test starts with it.
type Cookie = [u8; 37];

async fn say(c: &mut (impl AsyncWrite + Unpin), v: &Value) -> std::io::Result<()> {
    let b = serde_json::to_vec(v)?;
    c.write_all(&(b.len() as u32).to_be_bytes()).await?;
    c.write_all(&b).await
}
async fn hear(c: &mut (impl AsyncRead + Unpin)) -> std::io::Result<Value> {
    let n = c.read_u32().await?;
    if n > 1 << 20 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "too long"));
    }
    let mut b = vec![0; n as usize];
    c.read_exact(&mut b).await?;
    Ok(serde_json::from_slice(&b)?)
}
/// iperf3 gives the first stream the number 1 and the next ones 3, 4, 5.
fn stream_id(i: usize) -> usize {
    if i == 0 { 1 } else { i + 2 }
}
fn results(bytes: &[Arc<AtomicU64>], seconds: f64) -> Value {
    let streams: Vec<Value> = bytes.iter().enumerate().map(|(i, b)| json!({ "id": stream_id(i), "bytes": b.load(Relaxed), "retransmits": -1, "jitter": 0, "errors": 0, "omitted_errors": 0, "packets": 0, "omitted_packets": 0, "start_time": 0, "end_time": seconds })).collect();
    json!({ "cpu_util_total": 0, "cpu_util_user": 0, "cpu_util_system": 0, "sender_has_retransmits": 0, "streams": streams })
}
async fn take(mut s: impl AsyncRead + Unpin, bytes: Arc<AtomicU64>) {
    let mut b = vec![0; BLOCK];
    while let Ok(n) = s.read(&mut b).await {
        if n == 0 {
            break;
        }
        bytes.fetch_add(n as u64, Relaxed);
    }
}
async fn give(mut s: impl AsyncWrite + Unpin, bytes: Arc<AtomicU64>) {
    let b = noise();
    while let Ok(n) = s.write(&b).await {
        bytes.fetch_add(n as u64, Relaxed);
    }
}

async fn computer(e: &Arc<Engine>, a: &Ask<'_>) -> AreaResult<Outcome> {
    let to = http::resolve(a.to.trim(), a.port).await?;
    if let IpAddr::V4(ip) = to.ip()
        && !target::is_private(ip)
        && !ip.is_loopback()
    {
        return Err(AreaError::new(403, "public_address", "This test fills the whole line. It only runs to a computer on a private network."));
    }
    let quiet = {
        let p = e.pinger();
        let mut v = vec![];
        if let (Ok(p), IpAddr::V4(ip)) = (p, to.ip()) {
            for _ in 0..4 {
                v.extend(p.ping(ip, Duration::from_millis(600)).await);
            }
        }
        typical(v)
    };
    let (over, link) = over(to.ip());
    let mut o = Outcome { kind: "computer".into(), to: a.to.trim().into(), ping: quiet, over, link, ..Default::default() };
    // Down first: the other side sends to us. iperf3 calls that "reverse".
    o.down = Some(client(e, a, to, true).await?);
    // The other side needs a moment before it takes the next test.
    for turn in 1.. {
        tokio::time::sleep(Duration::from_millis(300)).await;
        match client(e, a, to, false).await {
            Ok(w) => o.up = Some(w),
            Err(x) if turn < 4 && ["no_test", "busy"].contains(&x.code.as_ref()) => continue,
            Err(x) => o.note = format!("Sending was not measured. {}", x.message),
        }
        break;
    }
    Ok(o)
}

/// One test as the side that asks.
async fn client(e: &Engine, a: &Ask<'_>, to: SocketAddr, down: bool) -> AreaResult<Way> {
    let host = a.to.trim();
    let lost = |x: std::io::Error| match x.kind() {
        std::io::ErrorKind::ConnectionRefused => AreaError::new(502, "no_test", format!("Nothing on {host} takes a speed test. Open this page there and switch on \"Let other computers test against this one\", or start iperf3 -s.")),
        std::io::ErrorKind::UnexpectedEof => AreaError::new(502, "broken_off", format!("{host} broke the test off.")),
        _ => http::broken(host, &x),
    };
    let limit = Duration::from_secs(5);
    let mut c = tokio::time::timeout(limit, TcpStream::connect(to)).await.map_err(|_| http::slow(host))?.map_err(lost)?;
    let _ = c.set_nodelay(true);
    let mut cookie: Cookie = [0; 37];
    for b in &mut cookie[..36] {
        *b = b"abcdefghijklmnopqrstuvwxyz234567"[rand::random_range(0..32)];
    }
    c.write_all(&cookie).await.map_err(lost)?;
    let streams = a.streams.clamp(1, 16);
    let each: Vec<Arc<AtomicU64>> = (0..streams).map(|_| Arc::default()).collect();
    let mut parts = vec![];
    // Kept until the talk is over: closing the data first looks like a fault to the other side.
    let mut work = JoinSet::new();
    let over = Arc::new(AtomicBool::new(false));
    let mut way = Way::default();
    let mut there: Option<Value> = None;
    loop {
        let s = tokio::time::timeout(Duration::from_secs(10), c.read_u8()).await.map_err(|_| http::slow(host))?.map_err(lost)?;
        match s {
            step::PARAMS => {
                let mut p = json!({ "tcp": true, "omit": 0, "time": a.seconds, "num": 0, "blockcount": 0, "parallel": streams, "len": BLOCK, "pacing_timer": 1000, "client_version": "3.16" });
                if down {
                    p["reverse"] = json!(true);
                }
                say(&mut c, &p).await.map_err(lost)?;
            }
            step::STREAMS => {
                for _ in 0..streams {
                    let mut s = tokio::time::timeout(limit, TcpStream::connect(to)).await.map_err(|_| http::slow(host))?.map_err(lost)?;
                    sys::short_queue(&s);
                    s.write_all(&cookie).await.map_err(lost)?;
                    parts.push(s);
                }
            }
            step::START => {}
            step::RUNNING => {
                let all = Arc::new(AtomicU64::new(0));
                for (mut s, own) in parts.drain(..).zip(&each) {
                    // Counted twice: each for the results, all together for the picture.
                    let (own, sum, over) = (own.clone(), all.clone(), over.clone());
                    work.spawn(async move {
                        let mut b = if down { vec![0; BLOCK] } else { noise() };
                        while down || !over.load(Relaxed) {
                            let n = if down { s.read(&mut b).await } else { s.write(&b).await };
                            let Ok(n @ 1..) = n else { break };
                            if !over.load(Relaxed) {
                                own.fetch_add(n as u64, Relaxed);
                                sum.fetch_add(n as u64, Relaxed);
                            }
                        }
                        // The connection stays open until the caller ends it.
                        std::future::pending::<AreaResult<()>>().await
                    });
                }
                let r = count(e, if down { "down" } else { "up" }, &all, &mut work, a.seconds as f32, u64::MAX).await;
                over.store(true, Relaxed);
                c.write_u8(step::END).await.map_err(lost)?;
                way = r?;
            }
            step::RESULTS => {
                let sent = results(&each, a.seconds as f64);
                say(&mut c, &sent).await.map_err(lost)?;
                there = Some(hear(&mut c).await.map_err(lost)?);
            }
            step::SHOW => {
                let _ = c.write_u8(step::DONE).await;
                break;
            }
            step::DENIED => return Err(AreaError::new(409, "busy", format!("{host} is in the middle of another test. Try again in a moment."))),
            step::ERROR | step::SERVER_STOPS => return Err(AreaError::new(502, "refused", format!("{host} stopped the test."))),
            _ => return Err(AreaError::new(502, "not_iperf", format!("What answers on {host} is not a speed test."))),
        }
    }
    // What arrived counts, not what was sent.
    if !down && let Some(v) = there {
        let got = v["streams"].as_array().into_iter().flatten().filter_map(|s| s["bytes"].as_f64()).sum::<f64>();
        let secs = v["streams"].as_array().into_iter().flatten().filter_map(|s| s["end_time"].as_f64()).fold(0.0, f64::max);
        if got > 0.0 && secs > 0.5 {
            (way.bytes, way.mbps) = (got as u64, got * 8e-6 / secs);
        }
    }
    Ok(way)
}

/// Let other computers test against this one, until it is stopped.
pub async fn serve(e: &Arc<Engine>, port: u16) -> AreaResult<i64> {
    let l = TcpListener::bind(("0.0.0.0", port)).await.map_err(|x| no_port(port, x))?;
    let me = e.clone();
    Ok(Services::add(e, "speed", "Speed test for other computers".into(), here(port), move |id| {
        tokio::spawn(async move {
            loop {
                let Ok((mut c, from)) = l.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                if !friend(from) {
                    continue;
                }
                let _ = c.set_nodelay(true);
                let mut cookie: Cookie = [0; 37];
                if tokio::time::timeout(Duration::from_secs(5), c.read_exact(&mut cookie)).await.is_ok_and(|r| r.is_ok())
                    && let Ok(Ok(said)) = tokio::time::timeout(Duration::from_secs(180), one(&l, &mut c, &cookie)).await
                {
                    Services::hear(&me, id, from.ip().to_string(), said.as_bytes());
                }
            }
        })
        .abort_handle()
    }))
}
/// One test as the side that is asked.
async fn one(l: &TcpListener, c: &mut TcpStream, cookie: &Cookie) -> std::io::Result<String> {
    c.write_u8(step::PARAMS).await?;
    let p = tokio::time::timeout(Duration::from_secs(10), hear(c)).await??;
    let on = |k: &str| p[k].as_bool().unwrap_or(false) || p[k].as_i64().unwrap_or(0) > 0;
    let streams = p["parallel"].as_u64().unwrap_or(1) as usize;
    if on("udp") || on("sctp") || on("bidirectional") || !(1..=64).contains(&streams) {
        c.write_u8(step::ERROR).await?;
        // "Not implemented", and no error of the system.
        c.write_all(&[0, 0, 0, 13, 0, 0, 0, 0]).await?;
        return Err(std::io::Error::other("not offered"));
    }
    let reverse = on("reverse");
    // A test for an amount of data has no time in it.
    let omit = p["omit"].as_u64().unwrap_or(0).min(60);
    let time = p["time"].as_u64().filter(|t| *t > 0).unwrap_or(120) + omit;
    let limit = Duration::from_secs(time.min(140) + 10);
    c.write_u8(step::STREAMS).await?;
    let mut parts = vec![];
    while parts.len() < streams {
        let (mut s, _) = tokio::time::timeout(Duration::from_secs(10), l.accept()).await??;
        let mut k: Cookie = [0; 37];
        tokio::time::timeout(Duration::from_secs(5), s.read_exact(&mut k)).await??;
        if k == *cookie {
            sys::short_queue(&s);
            parts.push(s);
        } else {
            // Somebody else wants a test in the meantime.
            let _ = s.write_u8(step::DENIED).await;
        }
    }
    c.write_u8(step::START).await?;
    c.write_u8(step::RUNNING).await?;
    let mut start = Instant::now();
    let each: Vec<Arc<AtomicU64>> = (0..streams).map(|_| Arc::default()).collect();
    let mut work = JoinSet::new();
    for (s, own) in parts.into_iter().zip(&each) {
        let own = own.clone();
        work.spawn(async move { if reverse { give(s, own).await } else { take(s, own).await } });
    }
    let end = tokio::time::timeout(limit, async {
        let mut warm = omit > 0;
        let ready = tokio::time::sleep(Duration::from_secs(omit));
        tokio::pin!(ready);
        loop {
            tokio::select! {
                s = c.read_u8() => break s,
                // The first seconds were only to warm up: count from here.
                _ = &mut ready, if warm => {
                    warm = false;
                    each.iter().for_each(|b| b.store(0, Relaxed));
                    start = Instant::now();
                }
                // Another computer in the middle of this test.
                Ok((mut s, _)) = l.accept() => { let _ = s.write_u8(step::DENIED).await; }
            }
        }
    })
    .await??;
    let seconds = start.elapsed().as_secs_f64();
    if end == step::CLIENT_STOPS {
        return Err(std::io::Error::other("stopped"));
    }
    if reverse {
        work.shutdown().await;
    }
    c.write_u8(step::RESULTS).await?;
    let _ = hear(c).await?;
    say(c, &results(&each, seconds)).await?;
    c.write_u8(step::SHOW).await?;
    let _ = tokio::time::timeout(Duration::from_secs(5), c.read_u8()).await;
    let mbps = each.iter().map(|b| b.load(Relaxed)).sum::<u64>() as f64 * 8e-6 / seconds.max(0.01);
    Ok(format!("{} {mbps:.0} Mb/s", if reverse { "Got from here" } else { "Sent to here" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_streams_like_iperf3() {
        assert_eq!((0..4).map(stream_id).collect::<Vec<_>>(), [1, 3, 4, 5]);
        assert_eq!(typical(vec![9.0, 1.0, 5.0]), Some(5.0));
        assert_eq!(typical(vec![]), None, "no answer is not 0 ms");
    }

    #[test]
    fn only_a_stranger_is_not_the_internet() {
        let tls = |names: &[&str], trusted: bool| http::Tls { trusted, why_not: (!trusted).then(|| "self-signed certificate".into()), chain: vec![http::Cert { names: names.iter().map(|n| n.to_string()).collect(), ..Default::default() }], ..Default::default() };
        assert_eq!(doubt(&tls(&["speed.example.com"], true), "speed.example.com").unwrap(), None);
        // A guest page answers for everybody with its own certificate.
        assert_eq!(doubt(&tls(&["login.hotel.example"], false), "speed.example.com").unwrap_err().code, "not_the_internet");
        assert_eq!(doubt(&http::Tls::default(), "speed.example.com").unwrap_err().code, "not_the_internet");
        // The right name, signed by a virus scanner: that is the internet.
        assert!(doubt(&tls(&["*.example.com"], false), "speed.example.com").unwrap().unwrap().contains("virus scanner"));
    }

    #[tokio::test]
    async fn long_talk_is_refused() {
        let (mut a, mut b) = tokio::io::duplex(64);
        a.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
        assert!(hear(&mut b).await.is_err());
        say(&mut a, &json!({ "a": 1 })).await.unwrap();
        assert_eq!(hear(&mut b).await.unwrap()["a"], 1);
    }
}
