//! The System Manager of a real controller: its log files, processor and processes, network, services, and the reboot.
//!
//! It answers one line at a time on port 5810 (TLS), or 5800 (plain) where that one is closed: the order Composer's own
//! System Diagnostics uses. Every command here was captured from Composer 2026.11.11 on 2026-12-23: `log`, `log <name>`,
//! `log <name> <level>`, `procpoll`, `net iface eth0 real`, `net real`, `status`, `enable <service>`,
//! `disable <service>`, `reboot`, and `tail <file>` on a connection of its own, which runs until it is closed. The
//! answers were seen on a real OS 3.4.2 controller. An answer ends with a line `OK`.
//!
//! A virtual controller has none of this.
//!
//! Every job takes `id`, another controller of the project (`controllers_other`), and where it makes sense `all`. Another
//! controller is reached through the address the project knows, with the same lines. **Not tried on a real system with
//! more than one controller.**

use crate::diag::status_rows;
use c4_ctx::c4_core::{redact, Element, Identity};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use openssl::ssl::{SslConnector, SslFiletype, SslMethod, SslVerifyMode};
use std::collections::{HashMap, VecDeque};
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

const SECURE: u16 = 5810;
const PLAIN: u16 = 5800;
const WAIT: Duration = Duration::from_secs(8);
/// Lines of a log that are kept while it is read.
const KEEP: usize = 5000;
/// A log nobody looks at any more is let go after this.
const FORGOTTEN: Duration = Duration::from_secs(60);
/// The levels Composer offers.
pub const LEVELS: &[&str] = &["fatal", "error", "warning", "info", "debug", "trace", "default"];

trait Both: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Both for T {}
type Stream = Box<dyn Both>;

fn none(why: &str) -> AreaError { AreaError::conflict(why.to_string()) }

async fn tls(host: &str, port: u16, id: &Identity) -> Result<Stream, String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let mut b = SslConnector::builder(SslMethod::tls_client()).map_err(|x| e(&x))?;
    b.set_verify(SslVerifyMode::NONE);
    b.set_certificate_chain_file(&id.cert_path).map_err(|x| e(&x))?;
    b.set_private_key_file(&id.key_path, SslFiletype::PEM).map_err(|x| e(&x))?;
    let mut cfg = b.build().configure().map_err(|x| e(&x))?;
    cfg.set_verify_hostname(false);
    let tcp = TcpStream::connect((host, port)).await.map_err(|x| e(&x))?;
    let mut s = tokio_openssl::SslStream::new(cfg.into_ssl(host).map_err(|x| e(&x))?, tcp).map_err(|x| e(&x))?;
    Pin::new(&mut s).connect().await.map_err(|x| e(&x))?;
    Ok(Box::new(s))
}
async fn connect(host: &str, ports: (u16, u16), id: &Identity) -> Result<Stream, String> {
    let first = match tokio::time::timeout(WAIT, tls(host, ports.0, id)).await { Ok(Ok(s)) => return Ok(s), Ok(Err(e)) => e, Err(_) => "no answer in time".into() };
    match tokio::time::timeout(WAIT, TcpStream::connect((host, ports.1))).await { Ok(Ok(s)) => Ok(Box::new(s)), _ => Err(first) }
}
/// What is said where neither port is open.
pub const NOBODY: &str = "This controller has no System Manager to ask. A virtual controller never has one. A real controller needs half a minute after a start.";
/// One controller a job works on. `id`: another one of the project, not the one this session is on.
#[derive(Clone)]
pub struct Spot { pub id: Option<i64>, pub name: String, pub host: String, ports: (u16, u16), pub identity: Identity }
impl Spot {
    async fn open(&self) -> AreaResult<Stream> {
        connect(&self.host, self.ports, &self.identity).await.map_err(|e| match (e.to_lowercase().contains("refused"), self.id) {
            (true, None) => none(NOBODY),
            (true, Some(_)) => none(&format!("{} has no System Manager to ask. A controller needs half a minute after a start.", self.name)),
            (false, _) => none(&format!("The System Manager of {} could not be reached: {e}", self.name)),
        })
    }
}
/// The controller this session is on.
fn here(ctx: &Ctx) -> AreaResult<Spot> {
    if ctx.status()["route"] == "remote" { return Err(none("This is not reached through a remote connection. Connect on the same network as the controller.")) }
    let t = ctx.target().ok_or_else(|| AreaError::not_connected("Connect to a system first."))?;
    Ok(Spot { id: None, name: "This controller".into(), host: t.host, ports: (SECURE, PLAIN), identity: t.identity })
}
/// The controller a job names: `id`, or the one this session is on. Never an address: only what the project knows is reached.
pub async fn spot(ctx: &Ctx, a: &Args) -> AreaResult<Spot> {
    let me = here(ctx)?;
    let Some(id) = a.opt_i64("id")? else { return Ok(me) };
    let all = known(ctx).await?;
    let c = all["controllers"].as_array().into_iter().flatten().find(|c| c["id"] == id).ok_or_else(|| AreaError::not_found("This project has no other controller with that number, or it did not tell its address."))?;
    Ok(Spot { id: Some(id), name: c["name"].as_str().unwrap_or("The other controller").into(), host: c["address"].as_str().unwrap_or("").into(), ..me })
}
/// The controllers a job is for, and those that are left out because they are offline. `all`: every one, `others`: every
/// one but this. This one comes last: what restarts it can break the line to it.
async fn spots(ctx: &Ctx, a: &Args) -> AreaResult<(Vec<Spot>, Vec<String>)> {
    let (all, others) = (a.bool_or("all", false)?, a.bool_or("others", false)?);
    if !all && !others { return Ok((vec![spot(ctx, a).await?], vec![])) }
    if a.has("id") { return Err(AreaError::bad_request("Give id for one controller, or all for every one, not both.")) }
    let me = here(ctx)?;
    let (mut list, mut off) = (vec![], vec![]);
    for c in known(ctx).await?["controllers"].as_array().into_iter().flatten() {
        let name = c["name"].as_str().unwrap_or("").to_string();
        if c["online"] == false { off.push(name); continue }
        list.push(Spot { id: c["id"].as_i64(), name, host: c["address"].as_str().unwrap_or("").into(), ..me.clone() });
    }
    if all { list.push(me) }
    if list.is_empty() { return Err(none("There is no other controller that can be reached.")) }
    Ok((list, off))
}
/// The other controllers, asked for again after a minute: the answer takes some seconds, and a page asks for several things.
async fn known(ctx: &Ctx) -> AreaResult<Value> {
    static KEPT: Mutex<Option<(String, Instant, Value)>> = Mutex::new(None);
    let host = ctx.target().map(|t| t.host).unwrap_or_default();
    let ids: Vec<i64> = crate::zigbee::controllers(&*ctx.items().await?).iter().map(|n| n.id).collect();
    if let Some((h, at, v)) = &*KEPT.lock().unwrap() {
        // Only while it is the same project: every number still is a controller of it.
        if *h == host && at.elapsed() < Duration::from_secs(60) && v["controllers"].as_array().is_some_and(|c| c.iter().all(|c| c["id"].as_i64().is_some_and(|i| ids.contains(&i)))) { return Ok(v.clone()) }
    }
    let v = others(ctx).await?;
    *KEPT.lock().unwrap() = Some((host, Instant::now(), v.clone()));
    Ok(v)
}

/// The end of an answer: a line with nothing but OK, or ERROR.
fn ended(b: &[u8]) -> bool {
    let t = String::from_utf8_lossy(b);
    matches!(t.trim_end().rsplit('\n').next().map(str::trim), Some("OK" | "ERROR"))
}
/// The answer without its end. `ERROR: reason` and `ERROR` is a refusal.
fn said(data: &[u8]) -> Result<String, String> {
    let t = String::from_utf8_lossy(data).trim_end().to_string();
    if t.rsplit('\n').next().map(str::trim) == Some("ERROR") {
        let why = t.lines().rev().find_map(|l| l.trim().strip_prefix("ERROR:").map(|w| w.trim().to_string())).unwrap_or_default();
        return Err(if why.is_empty() { "the controller refused it".into() } else { format!("the controller refused it: {}", redact::text(&why)) });
    }
    Ok(t.strip_suffix("OK").unwrap_or(&t).trim_end().to_string())
}
async fn ask(s: &mut Stream, line: &str) -> Result<String, String> {
    s.write_all(format!("{line}\n").as_bytes()).await.map_err(|e| e.to_string())?;
    s.flush().await.map_err(|e| e.to_string())?;
    let (mut data, mut part) = (vec![], vec![0u8; 64 * 1024]);
    while !ended(&data) {
        match tokio::time::timeout(WAIT, s.read(&mut part)).await {
            Ok(Ok(0)) => return Err("the controller closed the connection".into()),
            Ok(Ok(n)) => data.extend_from_slice(&part[..n]),
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => return Err("no whole answer in time".into()),
        }
    }
    said(&data)
}
async fn close(mut s: Stream) { let _ = s.write_all(b"QUIT\n").await; let _ = s.shutdown().await; }
/// One of the reading lines of `diag::sysman`, exactly as it was answered. An answer without an end is told as far as it came.
pub async fn read_line(at: &Spot, line: &str) -> AreaResult<String> {
    let mut s = at.open().await?;
    let e = |e: std::io::Error| none(&format!("The controller did not answer \"{line}\": {e}."));
    s.write_all(format!("{line}\n").as_bytes()).await.map_err(e)?;
    s.flush().await.map_err(e)?;
    let (mut data, mut part) = (vec![], vec![0u8; 64 * 1024]);
    while !ended(&data) { match tokio::time::timeout(WAIT, s.read(&mut part)).await { Ok(Ok(n)) if n > 0 => data.extend_from_slice(&part[..n]), _ => break } }
    close(s).await;
    Ok(String::from_utf8_lossy(&data).to_string())
}
/// Several questions, each with its own answer or the reason why there is none. After a missing answer the line may still
/// give a late one: a fresh line is used.
pub async fn each(at: &Spot, lines: &[&str]) -> AreaResult<Vec<Result<String, String>>> {
    let mut line = Some(at.open().await?);
    let mut out = vec![];
    for l in lines {
        let mut s = match line.take() { Some(s) => s, None => match at.open().await { Ok(s) => s, Err(e) => { out.push(Err(e.message)); continue } } };
        let r = ask(&mut s, l).await;
        if r.is_ok() { line = Some(s) }
        out.push(r);
    }
    if let Some(s) = line { close(s).await }
    Ok(out)
}
/// Several questions on one line, one answer for each.
pub async fn talk(at: &Spot, lines: &[&str]) -> AreaResult<Vec<String>> {
    let mut s = at.open().await?;
    let mut out = vec![];
    for l in lines { out.push(ask(&mut s, l).await.map_err(|e| none(&format!("The controller did not answer \"{l}\": {e}.")))?) }
    close(s).await;
    Ok(out)
}
/// A name goes into a line of its own: nothing else may slip in with it.
fn plain(name: &str) -> AreaResult<&str> {
    let n = name.trim();
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) { return Err(AreaError::bad_request(format!("\"{n}\" is not a name the controller knows."))) }
    Ok(n)
}

// ------------------------------------------------------------------ logs

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Log { pub name: String, #[serde(rename = "type")] pub kind: String, pub level: String, pub file: Option<String> }
/// `Logger Type Level Status Appender Destination`; the last two are left out where a log writes nothing.
pub fn logs(text: &str) -> Vec<Log> {
    let mut all: Vec<Log> = text.lines().filter_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 4 || w[0] == "Logger" && w[1] == "Type" { return None }
        Some(Log { name: w[0].into(), kind: w[1].into(), level: w[2].into(), file: w.get(5).filter(|f| f.starts_with("/var/log/")).map(|f| f.to_string()) })
    }).collect();
    // Director, for one, stands there twice: the program sends its lines on, and the line of the same name says into which file.
    for i in 0..all.len() {
        if all[i].file.is_none() { all[i].file = all.iter().find(|o| o.name == all[i].name && o.file.is_some()).and_then(|o| o.file.clone()) }
    }
    all
}
/// The one Composer means by a name: the log of the program.
fn program(all: Vec<Log>, name: &str) -> Option<Log> { all.into_iter().find(|l| l.name == name && l.kind == "program") }

/// `controller_logs`: the logs of the programs on the controller.
pub async fn list(ctx: &Ctx, a: &Args) -> AreaResult {
    let r = talk(&spot(ctx, a).await?, &["log"]).await?;
    let l: Vec<Log> = logs(&r[0]).into_iter().filter(|l| l.kind == "program").collect();
    Ok(json!({ "count": l.len(), "chatty": chatty(&l), "logs": l, "levels": LEVELS }))
}

/// The logs that write at debug or trace. Some programs do that from the start: a real controller has one or two.
pub fn chatty(l: &[Log]) -> Vec<String> { l.iter().filter(|l| l.kind == "program" && matches!(l.level.as_str(), "debug" | "trace")).map(|l| l.name.clone()).collect() }

/// `controller_log_level`: how much one program writes into its log. Read back.
pub async fn level(ctx: &Ctx, a: &Args) -> AreaResult {
    let (name, to) = (plain(a.str("name")?)?.to_string(), a.str("level")?.trim().to_string());
    if !LEVELS.contains(&to.as_str()) { return Err(AreaError::bad_request(format!("The level is one of {}.", LEVELS.join(", ")))) }
    let at = spot(ctx, a).await?;
    let mut s = at.open().await?;
    let bad = |e: String| none(&format!("The level of {name} could not be changed: {e}."));
    let one = format!("log {name}");
    let was = program(logs(&ask(&mut s, &one).await.map_err(bad)?), &name).ok_or_else(|| AreaError::not_found(format!("The controller has no log {name}.")))?;
    ctx.before_change(&format!("log {name} {to}"), &format!("the log level of {name}"))?;
    ask(&mut s, &format!("log {name} {to}")).await.map_err(bad)?;
    let now = program(logs(&ask(&mut s, &one).await.map_err(bad)?), &name).map(|l| l.level).unwrap_or_default();
    close(s).await;
    // "default" is whatever the program starts with: the controller then tells that one.
    if to != "default" && now != to { return Err(none(&format!("The controller did not take it: {name} still logs at {now}."))) }
    let call = |l: &str| json!([{ "area": "tools", "op": "controller_log_level", "args": with(&at, json!({ "name": name, "level": l })) }]);
    Ok(json!({ "name": name, "level": now, "was": was.level, "undo": call(&was.level), "redo": call(&to) }))
}

/// The controller goes into the call that undoes something.
fn with(at: &Spot, mut args: Value) -> Value { if let Some(id) = at.id { args["id"] = json!(id) } args }

#[derive(Default)]
struct Tail { run: u64, name: String, file: String, running: bool, error: String, next: u64, lines: VecDeque<(u64, String)>, asked: Option<Instant>, task: Option<tokio::task::JoinHandle<()>> }
fn tail() -> &'static Mutex<Tail> { static T: OnceLock<Mutex<Tail>> = OnceLock::new(); T.get_or_init(Mutex::default) }
fn told(t: &Tail, since: u64) -> Value {
    let lines: Vec<Value> = t.lines.iter().filter(|l| l.0 > since).map(|l| json!({ "seq": l.0, "text": l.1 })).collect();
    json!({ "name": t.name, "file": t.file, "running": t.running, "error": t.error, "last_seq": t.next, "lines": lines })
}
async fn follow(mut s: Stream, file: String, run: u64) {
    let end = |why: String| { let mut t = tail().lock().unwrap(); if t.run == run { t.running = false; t.error = why } };
    if let Err(e) = s.write_all(format!("tail {file}\n").as_bytes()).await { return end(e.to_string()) }
    let _ = s.flush().await;
    let (mut data, mut part) = (vec![], vec![0u8; 64 * 1024]);
    loop {
        let got = tokio::time::timeout(Duration::from_secs(2), s.read(&mut part)).await;
        match got {
            Ok(Ok(0)) => return end("The controller closed the log. Press Start Tail to read it again.".into()),
            Ok(Err(e)) => return end(format!("The connection ended: {e}")),
            Ok(Ok(n)) => data.extend_from_slice(&part[..n]),
            Err(_) => {}
        }
        let mut t = tail().lock().unwrap();
        if t.run != run { return }
        while let Some(n) = data.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = data.drain(..=n).collect();
            let line = redact::people(&redact::text(String::from_utf8_lossy(&line).trim_end()));
            t.next += 1;
            let seq = t.next;
            t.lines.push_back((seq, line));
            if t.lines.len() > KEEP { t.lines.pop_front(); }
        }
        if t.asked.is_none_or(|a| a.elapsed() > FORGOTTEN) { t.running = false; t.error = "Stopped by itself, because nobody was looking.".into(); break }
    }
    // Composer closes it the same way.
    let _ = s.write_all(b"QUIT").await;
}
/// `controller_log_tail`: start to read a log as it is written. One at a time; another one takes its place.
pub async fn tail_start(ctx: &Ctx, a: &Args) -> AreaResult {
    let name = plain(a.str("name")?)?.to_string();
    let at = spot(ctx, a).await?;
    let mut s = at.open().await?;
    let log = ask(&mut s, "log").await.map(|t| program(logs(&t), &name)).map_err(|e| none(&format!("The logs could not be read: {e}.")))?;
    close(s).await;
    let file = log.ok_or_else(|| AreaError::not_found(format!("The controller has no log {name}.")))?.file.ok_or_else(|| none(&format!("{name} writes no log file on the controller.")))?;
    let s = at.open().await?;
    stop();
    let run = {
        let mut t = tail().lock().unwrap();
        *t = Tail { run: t.run + 1, name, file: file.clone(), running: true, asked: Some(Instant::now()), ..Tail::default() };
        t.run
    };
    let task = tokio::spawn(follow(s, file, run));
    let mut t = tail().lock().unwrap();
    t.task = Some(task);
    Ok(told(&t, 0))
}
/// `controller_log_lines`: what arrived so far.
pub fn tail_lines(a: &Args) -> AreaResult {
    let since = a.i64_or("since", 0)?.max(0) as u64;
    let mut t = tail().lock().unwrap();
    t.asked = Some(Instant::now());
    Ok(told(&t, since))
}
fn stop() {
    let mut t = tail().lock().unwrap();
    t.running = false;
    // Dropping the connection ends `tail` on the controller.
    if let Some(task) = t.task.take() { task.abort() }
}
/// `controller_log_stop`
pub fn tail_stop() -> AreaResult { stop(); let t = tail().lock().unwrap(); Ok(told(&t, t.next)) }

// ------------------------------------------------------------------ processor, network

/// `procpoll`: load, memory, and every process with its memory and its share of the processor.
pub fn load(xml: &str) -> Option<Value> {
    let e = Element::parse(xml.trim()).ok()?;
    let e = if e.name == "procpoll" { e } else { e.child("procpoll")?.clone() };
    let text = |k: &str| e.child_text(k).unwrap_or("");
    let load: Vec<f64> = text("load").split_whitespace().take(3).filter_map(|w| w.parse().ok()).collect();
    let mem: HashMap<&str, f64> = text("memory").lines().filter_map(|l| { let (k, v) = l.split_once(':')?; Some((k.trim(), v.split_whitespace().next()?.parse::<f64>().ok()? * 1024.0)) }).collect();
    // `PID COMMAND NUMBER`; a command can have blanks in it.
    let rows = |k: &str| -> Vec<(i64, String, f64)> {
        text(k).lines().filter_map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); let (n, c) = (w.last()?.parse().ok()?, w.get(1..w.len() - 1)?.join(" ")); Some((w[0].parse().ok()?, c, n)) }).collect()
    };
    let cpu: HashMap<i64, (String, f64)> = rows("cpu").into_iter().map(|(i, n, v)| (i, (n, v.max(0.0)))).collect();
    // Names are cut after 15 letters in the first list; the second has them whole.
    let list: Vec<Value> = rows("procs").into_iter().map(|(i, n, kb)| { let c = cpu.get(&i); json!({ "pid": i, "name": c.map_or(n, |c| c.0.clone()), "memory_bytes": kb * 1024.0, "cpu_percent": c.map(|c| c.1) }) }).collect();
    // Older controllers (an EA-1 with OS 3) do not say what is available: what is kept only to be quick can be given back.
    let free = mem.get("MemAvailable").copied().or_else(|| Some(mem.get("MemFree")? + ["Buffers", "Cached", "SReclaimable"].iter().filter_map(|k| mem.get(k)).sum::<f64>()));
    Some(json!({ "load": load, "memory_total": mem.get("MemTotal"), "memory_used": mem.get("MemTotal").zip(free).map(|(t, f)| t - f), "swap_total": mem.get("SwapTotal"), "swap_free": mem.get("SwapFree"), "cpu_percent": cpu.values().map(|c| c.1).sum::<f64>(), "processes": list }))
}
/// `controller_load`
pub async fn processes(ctx: &Ctx, a: &Args) -> AreaResult {
    let r = talk(&spot(ctx, a).await?, &["procpoll"]).await?;
    let mut v = load(&r[0]).ok_or_else(|| none("The controller's answer about its processor could not be read."))?;
    v["at_ms"] = json!(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0));
    Ok(v)
}
/// How the memory stands: `bad` is almost none left, `look` is little left. The swap is what a controller lives on when its
/// memory is full; when that is gone too every command takes seconds (seen on an EA-1 on 2026-12-25: 6% free, no swap left).
pub fn left(v: &Value) -> Option<(&'static str, f64)> {
    let (used, total) = (v["memory_used"].as_f64()?, v["memory_total"].as_f64().filter(|t| *t > 0.0)?);
    let free = 1.0 - used / total;
    let swap = v["swap_total"].as_f64().filter(|t| *t > 0.0).and_then(|t| Some(v["swap_free"].as_f64()? / t));
    Some((match swap { Some(s) if free < 0.15 && s < 0.1 => "bad", _ if free < 0.05 => "bad", _ if free < 0.15 => "look", _ => "ok" }, free))
}
/// `memory_left`: asked every few minutes for the bar at the bottom, so a controller that does not answer is no fault here.
pub async fn memory_left(ctx: &Ctx) -> AreaResult {
    let v = match processes(ctx, &Args::new(json!({}))).await { Ok(v) => v, Err(e) => return Ok(json!({ "state": "unknown", "says": e.message })) };
    let Some((state, free)) = left(&v) else { return Ok(json!({ "state": "unknown", "says": "The controller did not tell its memory." })) };
    Ok(json!({ "state": state, "free": free, "swap_total": v["swap_total"], "swap_free": v["swap_free"], "at_ms": v["at_ms"], "says": match state {
        "bad" => "The controller is almost out of memory. That makes everything in the house slow.",
        "look" => "The controller has little memory left.",
        _ => "The controller has enough memory.",
    } }))
}
pub const NET: [&str; 2] = ["net iface eth0 real", "net real"];
pub fn pairs(t: &str) -> HashMap<String, String> { t.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect() }
/// `controller_network`: how the controller itself is on the network.
pub async fn network(ctx: &Ctx, a: &Args) -> AreaResult {
    let r = talk(&spot(ctx, a).await?, &NET).await?;
    Ok(net(&r[0], &r[1]))
}
pub fn net(iface: &str, names: &str) -> Value {
    let (i, n) = (pairs(iface), pairs(names));
    let get = |m: &HashMap<String, String>, k: &str| m.get(k).cloned().unwrap_or_default();
    let yes = |k: &str| match get(&i, k).as_str() { "1" => "Yes".to_string(), "0" => "No".into(), v => v.into() };
    let how = |v: String| match v.as_str() { "static" => "Fixed (static)".to_string(), "dhcp" => "Given by the router (DHCP)".into(), _ => v };
    let dns: Vec<String> = (1..=3).map(|x| get(&n, &format!("nameserver{x}"))).filter(|s| !s.is_empty()).collect();
    let rows = [("Host name", get(&n, "hostname")), ("Domain", get(&n, "domain")), ("Network port", get(&i, "name")), ("Cable connected", yes("up")), ("Enabled", yes("enabled")), ("Address is", how(get(&i, "type"))), ("IP Address", get(&i, "address")), ("Subnet mask", get(&i, "netmask")), ("MAC Address", get(&i, "mac")), ("DNS servers", dns.join(", ")), ("DNS servers are", how(get(&n, "nstype")))];
    json!({ "rows": rows.iter().filter(|r| !r.1.is_empty()).map(|(k, v)| json!({ "name": k, "value": v })).collect::<Vec<_>>() })
}

// ------------------------------------------------------------------ services, reboot

/// `controller_service`: start or stop a program on the controller. Read back.
pub async fn service(ctx: &Ctx, a: &Args) -> AreaResult {
    let (name, on) = (plain(a.str("name")?)?.to_string(), a.bool("on")?);
    if !on && !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", format!("Stopping {name} takes away what it does until somebody starts it again. Send confirm: true."))) }
    if !on && name == "sysmand" { return Err(none("This is the program that answers here. Without it nobody could start it again.")) }
    let at = spot(ctx, a).await?;
    let mut s = at.open().await?;
    let bad = |e: String| none(&format!("{name} could not be {}: {e}.", if on { "started" } else { "stopped" }));
    let state = |t: &str| status_rows(t).as_array().into_iter().flatten().find(|r| r["name"] == name.as_str()).and_then(|r| r["state"].as_str().map(str::to_string));
    let was = state(&ask(&mut s, "status").await.map_err(bad)?).ok_or_else(|| AreaError::not_found(format!("The controller has no service {name}.")))?;
    let (verb, want) = if on { ("enable", "enabled") } else { ("disable", "disabled") };
    ctx.before_change(&format!("{verb} {name}"), &format!("the service {name}"))?;
    ask(&mut s, &format!("{verb} {name}")).await.map_err(bad)?;
    let now = state(&ask(&mut s, "status").await.map_err(bad)?).unwrap_or_default();
    close(s).await;
    if now != want { return Err(none(&format!("The controller did not do it: {name} is still {now}."))) }
    let call = |on: bool| json!([{ "area": "tools", "op": "controller_service", "args": with(&at, json!({ "name": name, "on": on, "confirm": true })) }]);
    Ok(json!({ "name": name, "on": on, "undo": call(was == "enabled"), "redo": call(on) }))
}
/// Sends `reboot`. It may answer OK or be gone at once. A refusal is told; nothing at all is no proof of either.
async fn send_reboot(at: &Spot) -> Result<String, String> {
    let mut s = at.open().await.map_err(|e| e.message)?;
    s.write_all(b"reboot\n").await.map_err(|e| format!("the reboot could not be sent: {e}"))?;
    let _ = s.flush().await;
    let mut part = vec![0u8; 4096];
    let answer = match tokio::time::timeout(Duration::from_secs(5), s.read(&mut part)).await { Ok(Ok(n)) => String::from_utf8_lossy(&part[..n]).trim().to_string(), _ => String::new() };
    if answer.is_empty() { return Ok(answer) }
    if !ended(answer.as_bytes()) { return Err(format!("it answered: {}", redact::text(&answer))) }
    said(answer.as_bytes()).map(|_| answer)
}
/// `controller_reboot`: restart the whole controller, another one, or all the others.
pub async fn reboot(ctx: &Ctx, a: &Args) -> AreaResult {
    if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", "Everything the controller does stops for some minutes. Send confirm: true.")) }
    if a.bool_or("all", false)? { return Err(AreaError::bad_request("Reboot the others first (others: true), then this one.")) }
    let (list, off) = spots(ctx, a).await?;
    ctx.before_change("reboot", &names(&list))?;
    if !a.bool_or("others", false)? {
        let at = &list[0];
        let answer = send_reboot(at).await.map_err(|e| none(&if at.id.is_none() { e } else { format!("{} was not rebooted: {e}", at.name) }))?;
        let note = if at.id.is_none() { "The controller is rebooting. It is back in a few minutes: then connect again.".to_string() } else { format!("{} is rebooting. It is back in a few minutes.", at.name) };
        return Ok(json!({ "sent": true, "answer": answer, "note": note }));
    }
    let mut done = vec![];
    for at in &list { done.push((at.clone(), send_reboot(at).await)) }
    let (good, rows) = told_each(done, |v| json!({ "answer": v }));
    let (n, all) = (good.len(), list.len());
    let note = sum(&if n == 0 { "No controller was rebooted".into() } else { format!("{} {} rebooting and back in a few minutes: {}", many(n, "controller"), if n == 1 { "is" } else { "are" }, good.join(", ")) }, &rows, &off);
    Ok(json!({ "ok": n == all, "sent": n > 0, "controllers": rows, "offline": off, "note": note }))
}
fn many(n: usize, one: &str) -> String { format!("{n} {one}{}", if n == 1 { "" } else { "s" }) }
fn names(l: &[Spot]) -> String { l.iter().map(|s| if s.id.is_none() { "the whole controller".into() } else { s.name.clone() }).collect::<Vec<_>>().join(", ") }
/// The names of those where it went well, and a row for each.
fn told_each<T>(done: Vec<(Spot, Result<T, String>)>, more: impl Fn(&T) -> Value) -> (Vec<String>, Vec<Value>) {
    let good = done.iter().filter(|d| d.1.is_ok()).map(|d| d.0.name.clone()).collect();
    let rows = done.iter().map(|(at, r)| {
        let mut v = match r { Ok(t) => more(t), Err(e) => json!({ "error": e }) };
        (v["id"], v["name"], v["ok"]) = (json!(at.id), json!(at.name), json!(r.is_ok()));
        v
    }).collect();
    (good, rows)
}
/// One sentence for all: what went well, and every one where it did not, with why.
fn sum(good: &str, rows: &[Value], off: &[String]) -> String {
    let mut t = format!("{good}.");
    for r in rows.iter().filter(|r| r["ok"] == false) { t += &format!(" {}: {}.", r["name"].as_str().unwrap_or(""), r["error"].as_str().unwrap_or("").trim_end_matches('.')) }
    if !off.is_empty() { t += &format!(" Left out, because offline: {}.", off.join(", ")) }
    t
}
/// `controllers_other`: the controllers of the project beside the one this session is on, with their addresses.
pub async fn others(ctx: &Ctx) -> AreaResult {
    if ctx.status()["route"] == "remote" { return Err(none("Other controllers are not reached through a remote connection. Connect on the same network.")) }
    let items = ctx.items().await?;
    let known: Vec<i64> = crate::zigbee::controllers(&items).iter().map(|n| n.id).collect();
    // One controller: nothing to ask.
    if known.len() < 2 { return Ok(json!({ "controllers": [], "without_address": 0 })) }
    let here = ctx.target().map(|t| t.host).unwrap_or_default();
    let local = ctx.director().await?.call("GetLocalAddress", &[]).await?.check()?;
    let local = crate::util::scalar(&local.root).trim().to_string();
    let state = crate::update::state(ctx, &Args::new(json!({}))).await?;
    let all: Vec<&Value> = state["devices"].as_array().into_iter().flatten().filter(|d| d["id"].as_i64().is_some_and(|i| known.contains(&i))).collect();
    let far = |d: &&&Value| { let a = d["address"].as_str().unwrap_or(""); !a.is_empty() && a != here && a != local };
    let list: Vec<Value> = all.iter().filter(far).map(|d| json!({ "id": d["id"], "name": d["name"], "room": d["room"], "address": d["address"], "online": d["online"] })).collect();
    let told = all.iter().filter(|d| d["address"].as_str().is_some_and(|a| !a.is_empty())).count();
    Ok(json!({ "controllers": list, "without_address": known.len() - told }))
}

/// Nothing of it runs on that controller.
const IDLE: &str = "it is not running on this controller, so there is nothing to restart";
/// How often a service is asked to start again, and how long is waited in between.
const TRIES: usize = 6;
/// Stops and starts these programs, one after the other. Whatever goes wrong with stopping, starting is always tried.
async fn cycle(host: String, ports: (u16, u16), id: Identity, names: Vec<String>, pause: Duration) -> Result<Vec<String>, String> {
    let state = |t: &str, name: &str| status_rows(t).as_array().into_iter().flatten().find(|r| r["name"] == name).and_then(|r| r["state"].as_str().map(str::to_string));
    let mut s = connect(&host, ports, &id).await?;
    let now = ask(&mut s, "status").await?;
    // What is switched off stays off, and what this controller does not have is left out.
    let names: Vec<String> = names.into_iter().filter(|n| state(&now, n).as_deref() == Some("enabled")).collect();
    if names.is_empty() { close(s).await; return Err(IDLE.into()) }
    for n in &names {
        let mut line = Some(s);
        let stopped = ask(line.as_mut().unwrap(), &format!("disable {n}")).await;
        // After a missing answer the line may still give a late one: a fresh line is used.
        if stopped.is_err() { line = None } else { tokio::time::sleep(pause / 3).await }
        let mut last = String::new();
        let mut good = None;
        for _ in 0..TRIES {
            let mut l = match line.take() { Some(l) => l, None => match connect(&host, ports, &id).await { Ok(l) => l, Err(e) => { last = e; tokio::time::sleep(pause).await; continue } } };
            let r = match ask(&mut l, &format!("enable {n}")).await { Ok(_) => ask(&mut l, "status").await, e => e };
            match r {
                Ok(t) if state(&t, n).as_deref() == Some("enabled") => { good = Some(l); break }
                Ok(_) => { last = "it is still stopped".into(); line = Some(l) }
                Err(e) => last = e,
            }
            tokio::time::sleep(pause).await;
        }
        s = good.ok_or_else(|| format!("{n} WAS STOPPED AND DID NOT START AGAIN ({last}). Press Start in Tools > Services, or reboot the controller"))?;
        if let Err(e) = stopped { close(s).await; return Err(format!("{n} did not confirm that it stopped ({e}). It is running")) }
    }
    close(s).await;
    Ok(names)
}
/// `controller_restart`: stop and start programs of the controller.
pub async fn restart(ctx: &Ctx, a: &Args) -> AreaResult {
    let mut names = vec![];
    for n in a.str("names")?.split(',') { let n = plain(n)?.to_string(); if !names.contains(&n) { names.push(n) } }
    if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", format!("What {} does stands still for a moment. Send confirm: true.", names.join(" and ")))) }
    if names.iter().any(|n| n == "sysmand") { return Err(none("This is the program that answers here. Reboot the controller to restart it.")) }
    let (list, off) = spots(ctx, a).await?;
    let one = list.len() == 1 && !a.bool_or("all", false)? && !a.bool_or("others", false)?;
    // Says why, where there is no System Manager.
    if one { close(list[0].open().await?).await }
    ctx.before_change(&format!("restart {}", names.join(" ")), &format!("the services {}", names.join(", ")))?;
    // On its own: a page that is closed meanwhile must not leave a service stopped.
    let work = async move { let mut done = vec![]; for at in list { let r = cycle(at.host.clone(), at.ports, at.identity.clone(), names.clone(), Duration::from_secs(3)).await; done.push((at, r)) } done };
    let mut done = tokio::spawn(work).await.map_err(|e| none(&format!("The restart broke off: {e}. Look at the services.")))?;
    if one {
        let (at, r) = done.remove(0);
        let names = r.map_err(|e| none(&if at.id.is_none() { format!("The restart did not go well: {e}.") } else { format!("The restart on {} did not go well: {e}.", at.name) }))?;
        return Ok(json!({ "restarted": names }));
    }
    // A controller that does not run it has nothing to do: no mistake.
    let (idle, done): (Vec<_>, Vec<_>) = done.into_iter().partition(|(_, r)| r.as_ref().err().is_some_and(|e| e == IDLE));
    let idle: Vec<String> = idle.into_iter().map(|(at, _)| at.name).collect();
    if done.is_empty() { return Err(none("It runs on none of the controllers, so there is nothing to restart.")) }
    let (good, rows) = told_each(done, |n| json!({ "restarted": n }));
    let note = sum(&if good.is_empty() { "It was restarted nowhere".into() } else { format!("Restarted on {}: {}", many(good.len(), "controller"), good.join(", ")) }, &rows, &off);
    Ok(json!({ "ok": good.len() == rows.len(), "controllers": rows, "not_running_on": idle, "offline": off, "note": note }))
}
/// What `level_all` did on one controller.
#[derive(Default)]
struct Levels { programs: usize, /** They have another level than the one that was asked for. */ missed: Vec<String>, /** At debug or trace now. */ chatty: Vec<String>, /** Something is different from before. */ moved: bool, back: Vec<(String, String)> }
/// One level for every log (`to`), or for each of these its own.
/// It is one program after the other, more than a second each: `told` hears how many are done, of how many, and which is next.
async fn set_levels(at: &Spot, to: &str, each: &[(String, String)], told: impl Fn(usize, usize, &str)) -> Result<Levels, String> {
    let mut s = at.open().await.map_err(|e| e.message)?;
    let had: Vec<Log> = logs(&ask(&mut s, "log").await?).into_iter().filter(|l| l.kind == "program" && plain(&l.name).is_ok()).collect();
    let want: Vec<(&Log, &str)> = had.iter().filter_map(|l| if each.is_empty() { Some((l, to)) } else { each.iter().find(|e| e.0 == l.name).map(|e| (l, e.1.as_str())) }).collect();
    for (n, (l, to)) in want.iter().enumerate() {
        told(n, want.len(), &l.name);
        ask(&mut s, &format!("log {} {to}", l.name)).await?;
    }
    told(want.len(), want.len(), "");
    let now = logs(&ask(&mut s, "log").await?);
    close(s).await;
    let is = |name: &str| program(now.clone(), name).map(|l| l.level);
    let back: Vec<(String, String)> = had.iter().filter(|l| is(&l.name).is_some_and(|n| n != l.level)).map(|l| (l.name.clone(), l.level.clone())).collect();
    Ok(Levels {
        programs: want.len(),
        // "default" is whatever the program starts with: there the level itself proves nothing, only what still writes at debug.
        missed: want.iter().filter(|(l, to)| *to != "default" && is(&l.name).as_deref() != Some(to)).map(|(l, _)| l.name.clone()).collect(),
        chatty: chatty(&now), moved: !back.is_empty(), back,
    })
}
/// The outcome in words. False: it did not work.
fn levels_said(to: &str, l: &Levels) -> (bool, String) {
    let (all, loud) = (l.programs, l.chatty.len());
    let some = |n: &[String]| if n.len() > 6 { format!("{} and {} more", n[..5].join(", "), n.len() - 5) } else { n.join(", ") };
    match to {
        "default" if loud == 0 => (true, "Every log is back to normal".into()),
        // Nothing at all changed, and the greater part still writes everything: it was not taken.
        "default" if !l.moved && loud * 2 > all => (false, format!("The controller did not put them back: {loud} of {} still write at debug", many(all, "log"))),
        "default" => (true, format!("The logs were told to go back to normal. {loud} of {all} still write at debug: {}. Some programs always do", some(&l.chatty))),
        _ if l.missed.is_empty() => (true, if to.is_empty() { "The logs have their levels from before".into() } else { format!("Every log writes at {to} now") }),
        _ => (l.missed.len() < all, format!("{} of {} did not take it: {}", l.missed.len(), many(all, "log"), some(&l.missed))),
    }
}
/// `controller_logs_all`: one log level for every program of the controller, of another one, or of all of them. `back`
/// gives each log its own level again: the way back.
pub async fn level_all(ctx: &Ctx, a: &Args) -> AreaResult {
    let known = |l: &str| if LEVELS.contains(&l) { Ok(l.to_string()) } else { Err(AreaError::bad_request(format!("The level is one of {}.", LEVELS.join(", ")))) };
    // Each log its own: { id, name, level }, whichever controllers they are on.
    let mut own: Vec<(Option<i64>, String, String)> = vec![];
    for b in a.get("back").and_then(Value::as_array).into_iter().flatten() { own.push((b["id"].as_i64(), plain(b["name"].as_str().unwrap_or(""))?.into(), known(b["level"].as_str().unwrap_or(""))?)) }
    let to = if own.is_empty() { known(a.str("level")?.trim())? } else { String::new() };
    let (list, off) = if own.is_empty() { spots(ctx, a).await? } else {
        let mut ids: Vec<Option<i64>> = own.iter().map(|o| o.0).collect();
        ids.sort(); ids.dedup();
        let mut l = vec![];
        for id in ids { l.push(spot(ctx, &Args::new(json!({ "id": id }))).await?) }
        (l, vec![])
    };
    ctx.before_change(&format!("log * {}", if to.is_empty() { "as before" } else { &to }), "the log level of every program")?;
    let mut done = vec![];
    for at in list {
        let mine: Vec<(String, String)> = own.iter().filter(|o| o.0 == at.id).map(|o| (o.1.clone(), o.2.clone())).collect();
        // The page shows how far it is: 47 programs took 79 seconds on an EA-1.
        let r = set_levels(&at, &to, &mine, |n, of, now| ctx.emit("tools", "levels", json!({ "on": at.name, "done": n, "total": of, "now": now }))).await;
        done.push((at, r));
    }
    if let [(_, Err(e))] = &done[..] { return Err(none(&format!("The log levels could not be changed: {}.", e.trim_end_matches('.')))) }
    let back: Vec<Value> = done.iter().flat_map(|(at, r)| r.iter().flat_map(|l| l.back.iter().map(|(n, v)| json!({ "id": at.id, "name": n, "level": v })))).collect();
    let undo = if back.is_empty() { json!([]) } else { json!([{ "area": "tools", "op": "controller_logs_all", "args": { "back": back } }]) };
    let again = if own.is_empty() { let mut g = json!({ "level": to }); for k in ["id", "all", "others"] { if let Some(v) = a.get(k) { g[k] = v.clone() } } g } else { json!({ "back": a.get("back") }) };
    let mut out = match &done[..] {
        [(at, Ok(l))] => { let (ok, note) = levels_said(&to, l); json!({ "ok": ok, "programs": l.programs, "missed": l.missed, "still_debug": l.chatty, "note": if at.id.is_none() { format!("{note}.") } else { format!("{}: {note}.", at.name) } }) }
        _ => {
            let rows: Vec<Value> = done.iter().map(|(at, r)| {
                let (ok, note, l) = match r { Ok(l) => { let (o, n) = levels_said(&to, l); (o, n, Some(l)) } Err(e) => (false, e.trim_end_matches('.').to_string(), None) };
                json!({ "id": at.id, "name": at.name, "ok": ok, "note": note, "programs": l.map(|l| l.programs), "missed": l.map(|l| &l.missed), "still_debug": l.map(|l| &l.chatty) })
            }).collect();
            let mut note = rows.iter().map(|r| format!("{}: {}.", r["name"].as_str().unwrap_or(""), r["note"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(" ");
            if !off.is_empty() { note += &format!(" Left out, because offline: {}.", off.join(", ")) }
            json!({ "ok": rows.iter().all(|r| r["ok"] == true), "controllers": rows, "offline": off, "note": note })
        }
    };
    (out["level"], out["undo"], out["redo"]) = (json!(to), undo, json!([{ "area": "tools", "op": "controller_logs_all", "args": again }]));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const LOG: &str = "Logger                    Type     Level    Status    Appender        Destination\nalerts                    syslog   alert    set       file            /var/log/alerts.log\nappled                    program  debug    set       rootAppender    /var/log/debug/appled.log\naudio3client_nl           named    debug    set      \naudio3client              program  info     set       rootAppender    localhost,audio3client,local2\nOK\n";
    #[test]
    fn the_logs_of_the_programs() {
        assert!(ended(LOG.as_bytes()) && ended(b"OK\n") && !ended(b"Logger OK") && !ended(b"name BOOK\n"));
        let l = logs(LOG);
        assert_eq!(l.len(), 4);
        assert_eq!(program(l.clone(), "appled").unwrap(), Log { name: "appled".into(), kind: "program".into(), level: "debug".into(), file: Some("/var/log/debug/appled.log".into()) });
        assert_eq!(program(l.clone(), "audio3client").unwrap().file, None);
        assert_eq!(program(l, "alerts"), None);
        let l = logs("director                  syslog   debug    set       file            /var/log/debug/director.log\ndirector                  program  info     set       rootAppender    localhost,director,uucp\n");
        let d = program(l, "director").unwrap();
        assert_eq!((d.level.as_str(), d.file.as_deref()), ("info", Some("/var/log/debug/director.log")));
    }
    /// A made-up System Manager on the plain port. `deaf`: it swallows the answer to so many lines that begin with this.
    async fn made_up(deaf: (&'static str, usize)) -> (u16, std::sync::Arc<Mutex<Vec<String>>>) {
        use tokio::io::AsyncBufReadExt;
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let heard = std::sync::Arc::new(Mutex::new(vec![]));
        let on = std::sync::Arc::new(Mutex::new(HashMap::from([("zap".to_string(), true), ("zserver2".to_string(), true), ("openvpn".to_string(), false)])));
        let left = std::sync::Arc::new(Mutex::new(deaf.1));
        let h = heard.clone();
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                let (h, on, left) = (h.clone(), on.clone(), left.clone());
                tokio::spawn(async move {
                    let (r, mut w) = c.into_split();
                    let mut lines = tokio::io::BufReader::new(r).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if line == "QUIT" { return }
                        h.lock().unwrap().push(line.clone());
                        let drop = { let mut n = left.lock().unwrap(); let d = line.starts_with(deaf.0) && *n > 0; if d { *n -= 1 } d };
                        // The line breaks: for a stop after it was done, for a start before.
                        if drop && line.starts_with("enable") { return }
                        if let Some((v, n)) = line.split_once(' ') { on.lock().unwrap().insert(n.into(), v == "enable"); }
                        if drop { return }
                        let mut out = String::new();
                        if line == "status" { out = "NAME STATE\n".into(); for (n, o) in on.lock().unwrap().iter() { out += &format!("{n} {}\n", if *o { "enabled" } else { "disabled" }) } }
                        if w.write_all(format!("{out}OK\n").as_bytes()).await.is_err() { return }
                    }
                });
            }
        });
        (port, heard)
    }
    async fn run(port: u16, names: &[&str]) -> Result<Vec<String>, String> {
        cycle("127.0.0.1".into(), (1, port), Identity::new("/nowhere/c.pem", "/nowhere/k.pem"), names.iter().map(|n| n.to_string()).collect(), Duration::from_millis(20)).await
    }
    /// A controller with two logs, on the plain port. `keeps`: it says OK to `default` and does nothing.
    async fn with_logs(keeps: bool) -> Spot {
        use tokio::io::AsyncBufReadExt;
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let at = std::sync::Arc::new(Mutex::new(std::collections::BTreeMap::from([("appled".to_string(), "debug".to_string()), ("director".into(), "info".into()), ("zap".into(), "info".into())])));
        tokio::spawn(async move {
            while let Ok((c, _)) = l.accept().await {
                let at = at.clone();
                tokio::spawn(async move {
                    let (r, mut w) = c.into_split();
                    let mut lines = tokio::io::BufReader::new(r).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let w_: Vec<&str> = line.split(' ').collect();
                        let out = match w_[..] {
                            ["log"] => at.lock().unwrap().iter().map(|(n, l)| format!("{n} program {l} set rootAppender /var/log/debug/{n}.log\n")).collect::<String>() + "OK\n",
                            ["log", n, "default"] => { if !keeps { at.lock().unwrap().insert(n.into(), if n == "appled" { "debug" } else { "info" }.into()); } "OK\n".into() }
                            ["log", n, l] => { at.lock().unwrap().insert(n.into(), l.into()); "OK\n".into() }
                            ["version"] => "core 3.4.2.1000\nOK\n".into(),
                            ["reboot"] => "ERROR: not now\nERROR\n".into(),
                            _ => return,
                        };
                        if w.write_all(out.as_bytes()).await.is_err() { return }
                    }
                });
            }
        });
        Spot { id: Some(7), name: "Theater".into(), host: "127.0.0.1".into(), ports: (1, port), identity: Identity::new("/nowhere/c.pem", "/nowhere/k.pem") }
    }
    #[tokio::test]
    async fn the_logs_go_up_and_each_comes_back_to_its_own_level() {
        let at = with_logs(false).await;
        let steps = Mutex::new(vec![]);
        let l = set_levels(&at, "debug", &[], |n, of, now| steps.lock().unwrap().push((n, of, now.to_string()))).await.unwrap();
        let steps = steps.into_inner().unwrap();
        assert!(steps[0].0 == 0 && !steps[0].2.is_empty() && steps.last().is_some_and(|s| s.0 == s.1 && s.1 == l.programs), "it tells how far it is: {steps:?}");
        assert_eq!((l.programs, l.missed.len(), l.chatty.len()), (3, 0, 3));
        assert_eq!(l.back, [("director".to_string(), "info".to_string()), ("zap".into(), "info".into())], "the one that was at debug before is left out");
        let b = set_levels(&at, "", &l.back, |_, _, _| ()).await.unwrap();
        assert_eq!((b.programs, b.chatty.clone()), (2, vec!["appled".to_string()]));
        assert_eq!(levels_said("", &b).1, "The logs have their levels from before");
        set_levels(&at, "debug", &[], |_, _, _| ()).await.unwrap();
        let (ok, says) = levels_said("default", &set_levels(&at, "default", &[], |_, _, _| ()).await.unwrap());
        assert!(ok && says.contains("1 of 3 still write at debug: appled"), "{says}");
    }
    /// It said OK and did nothing: that is not "every log is back to normal".
    #[tokio::test]
    async fn logs_that_stay_on_debug_are_not_called_normal() {
        let at = with_logs(true).await;
        set_levels(&at, "debug", &[], |_, _, _| ()).await.unwrap();
        assert_eq!(levels_said("default", &set_levels(&at, "default", &[], |_, _, _| ()).await.unwrap()), (false, "The controller did not put them back: 3 of 3 logs still write at debug".into()));
    }
    #[tokio::test]
    async fn the_plain_port_answers_where_the_other_is_closed_and_a_refusal_is_told() {
        let at = with_logs(false).await;
        assert_eq!(read_line(&at, "version").await.unwrap(), "core 3.4.2.1000\nOK\n");
        assert_eq!(send_reboot(&at).await.unwrap_err(), "the controller refused it: not now");
    }
    fn changes(h: &Mutex<Vec<String>>) -> Vec<String> { h.lock().unwrap().iter().filter(|l| *l != "status").cloned().collect() }
    #[tokio::test]
    async fn a_restart_stops_and_starts_only_what_runs() {
        let (port, h) = made_up(("", 0)).await;
        assert_eq!(run(port, &["zserver2", "zserver", "zap", "openvpn"]).await.unwrap(), ["zserver2", "zap"]);
        assert_eq!(changes(&h), ["disable zserver2", "enable zserver2", "disable zap", "enable zap"]);
        assert!(run(port, &["openvpn"]).await.is_err());
        assert_eq!(changes(&h).len(), 4, "what is switched off is not touched");
    }
    /// The numbers of a real EA-1 that took seconds for every command, and of the same one an hour after its restart.
    #[test]
    fn a_controller_without_memory_is_noticed_and_a_healthy_one_is_not() {
        let at = |free, cached, swap| left(&load(&format!("<procpoll>\n<load>1 1 1 1/2 3</load>\n<memory>MemTotal: 1597772 kB\nMemFree: {free} kB\nBuffers: 1352 kB\nCached: {cached} kB\nSwapTotal: 2097148 kB\nSwapFree: {swap} kB</memory>\n<procs></procs>\n<cpu></cpu>\n</procpoll>")).unwrap()).unwrap().0;
        assert_eq!(at(47772, 32704, 0), "bad");
        assert_eq!(at(60000, 420000, 2097148), "ok", "most of it is only kept to be quick");
        assert_eq!(at(60000, 90000, 1900000), "look");
        assert!(left(&json!({})).is_none());
    }
    #[tokio::test]
    async fn a_restart_never_leaves_it_stopped_quietly() {
        let (port, h) = made_up(("disable", 1)).await;
        assert!(run(port, &["zap"]).await.unwrap_err().contains("It is running"));
        assert_eq!(changes(&h).last().unwrap(), "enable zap", "the line broke after the stop: it is started all the same");
        let (port, _) = made_up(("enable", 2)).await;
        assert_eq!(run(port, &["zap"]).await.unwrap(), ["zap"], "tried again until it runs");
        let (port, _) = made_up(("enable", 99)).await;
        assert!(run(port, &["zap"]).await.unwrap_err().contains("DID NOT START AGAIN"));
    }
    #[test]
    fn a_name_cannot_carry_a_second_command() {
        assert!(plain("audio3client").is_ok() && plain("c4-mdns_nl").is_ok());
        for bad in ["", "x\nreboot", "a b", "x;y", "/etc/passwd"] { assert!(plain(bad).is_err(), "{bad}") }
    }
    #[test]
    fn processor_memory_and_processes() {
        let v = load("<procpoll>\n<load>1.01 1.05 0.84 1/253 13746</load>\n<memory>MemTotal:        2000 kB\nMemFree:          100 kB\nMemAvailable:    1500 kB</memory>\n<procs>  PID COMMAND            RSS\n 3546 director        243016\n   20 cpuhp/0 x           0</procs>\n<cpu> PID       COMMAND       %CPU\n 3546 director              12\n   20 cpuhp/0 x               -1</cpu>\n</procpoll>").unwrap();
        assert_eq!(v["load"], json!([1.01, 1.05, 0.84]));
        assert_eq!((v["memory_total"].as_f64(), v["memory_used"].as_f64()), (Some(2048000.0), Some(512000.0)));
        assert_eq!(v["processes"][0], json!({ "pid": 3546, "name": "director", "memory_bytes": 248848384.0, "cpu_percent": 12.0 }));
        assert_eq!(v["processes"][1]["name"], "cpuhp/0 x");
        assert_eq!(v["cpu_percent"], 12.0);
        assert!(load("no").is_none());
    }
    #[test]
    fn the_network_in_words() {
        let v = net("name=eth0\nenabled=1\ntype=static\naddress=192.0.2.7\nnetmask=255.255.255.0\nmac=00:00:00:00:00:01\nup=1", "hostname=house\ndomain=\nnstype=dhcp\nnameserver1=192.0.2.1\nnameserver2=\nnameserver3=");
        let get = |k: &str| v["rows"].as_array().unwrap().iter().find(|r| r["name"] == k).map(|r| r["value"].clone());
        assert_eq!((get("IP Address"), get("Address is"), get("DNS servers"), get("Domain")), (Some(json!("192.0.2.7")), Some(json!("Fixed (static)")), Some(json!("192.0.2.1")), None));
    }
}
