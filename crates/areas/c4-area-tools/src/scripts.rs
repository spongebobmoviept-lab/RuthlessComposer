//! The controller's own support scripts: what the C4 ToolBox runs. Seen on 2026-12-25, when ToolBox 4.2.0.8 was recorded
//! against an OS 3.4.2 controller and a stand-in: `POST localjwt` for the token, `GET sysman/support_scripts?jwt=` for the
//! list, `POST sysman/support_scripts/<id>?jwt=` with `{"command":"<script> <arguments>"}`. The answer is what the script
//! prints, while it prints it.
//!
//! The numbers belong to one controller: a script is looked up by its **name** every time, and what is not in the list is
//! not possible there. Only commands with the arguments that were seen stand in [`JOBS`]. The restarts, the reboot and what
//! erases were recorded against the stand-in: **not tried on a real controller**, and neither is the install of a patch. So was the good answer of every test that
//! the recorded controller could not do; it is told line by line as it comes.
use crate::sysline::{self, Spot};
use c4_ctx::c4_core::{http::Request, net::Dialer, redact, ConnectOptions, ControllerRest, Error};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// `asks`: what it does to the house, said before it is done. `one`: it is about one controller, not about the project.
pub struct Job { pub key: &'static str, pub title: &'static str, script: &'static str, args: &'static str, asks: &'static str, erases: bool, one: bool }
const fn j(key: &'static str, title: &'static str, script: &'static str, args: &'static str, asks: &'static str, one: bool) -> Job { Job { key, title, script, args, asks, erases: false, one } }
pub const JOBS: &[Job] = &[
    j("health", "System Health Check", "system_health.lua", "--dealer", "", true),
    j("inspector", "Run Inspector", "patch-manager.sh", "--inspector", "", true),
    j("light", "Ambient Light Levels", "ambient_light_levels.lua", "--json", "", false),
    j("thermal", "Thermal Test", "heatsink.sh", "--json", "The processor of the controller works as hard as it can for the test, so the house can be slow meanwhile.", true),
    j("airplay", "AirPlay 2 Test", "apple_auth_coprocessor.sh", "--json", "", true),
    j("unused", "Driver Cleanup (list only)", "driver_cleanup.sh", "--list", "", false),
    j("intercom", "Restart Intercom Devices", "restart_all_intercom.sh", "--json", "Every intercom and doorbell of the project starts again. Calls end.", false),
    j("zigbee", "Restart Zigbee Devices", "restart_zigbee_nodes.sh", "--json", "The Zigbee devices of the project start again: dimmers, keypads, remotes. They do not answer meanwhile.", false),
    j("navigators", "Restart All On-Screen Menus", "restart_all_navigators.lua", "--json", "The menus of every controller start again. The TV shows nothing of them meanwhile.", false),
    j("reboot_all", "Reboot Secondary Devices", "reboot_all_the_things.sh", "--json", "Every other controller and touch screen of the project reboots. The main controller stays on.", false),
    Job { erases: true, ..j("factory", "Factory Restore", "patch-manager.sh", "--factory-restore", "The controller is put back as it came from the factory. The project on it is gone.", true) },
    Job { erases: true, ..j("image", "Device Image Updater", "C4_Device_Image_Updater_V2.sh", "--techsupport", "The system of the controller is installed anew. The project on it is gone.", true) },
];
/// What the ToolBox itself waits for its longest job.
const LIMIT: Duration = Duration::from_secs(20 * 60);
const KEEP: usize = 5000;
/// More than this is not kept: a script that never stops printing must not fill this computer.
const MOST: usize = 64 << 20;

/// The way to the web service of one controller.
struct Way { rest: ControllerRest, dialer: Dialer, host: String }
fn way(at: &Spot) -> Way {
    let o = ConnectOptions::default();
    Way { rest: ControllerRest::with_port(&at.host, 443, &at.identity, &o), dialer: Dialer::tls(&at.host, 443, &at.identity, &o), host: at.host.clone() }
}
fn sorry(e: Error) -> AreaError {
    match &e {
        Error::Fault { message, .. } if message == "HTTP 404" => AreaError::conflict("This controller does not offer its support scripts, so the jobs of the C4 ToolBox cannot run on it."),
        Error::Fault { message, .. } if message == "HTTP 401" || message == "HTTP 403" => AreaError::conflict("This controller does not accept the dealer certificate for its support scripts."),
        _ => e.into(),
    }
}
/// The scripts of this controller, and the token that runs them.
async fn list(w: &Way) -> AreaResult<(String, Vec<Value>)> {
    let token = w.rest.login().await.map_err(sorry)?;
    let body = w.rest.request("GET", &format!("sysman/support_scripts?jwt={token}"), None, false, None).await.map_err(sorry)?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| AreaError::conflict("The controller's list of scripts could not be read."))?;
    Ok((token, v.as_array().cloned().ok_or_else(|| AreaError::conflict("The controller's list of scripts could not be read."))?))
}
fn find<'a>(all: &'a [Value], script: &str) -> Option<&'a Value> { all.iter().find(|s| s["name"] == script && s["id"].as_u64().is_some()) }

/// What a controller is called in its project: the name that is typed before it is erased.
async fn called(ctx: &Ctx, at: &Spot) -> AreaResult<String> {
    if at.id.is_some() { return Ok(at.name.clone()) }
    let all = crate::zigbee::controllers(&*ctx.items().await?).into_iter().map(|n| (n.id, n.name.clone())).collect::<Vec<_>>();
    let far: Vec<i64> = if all.len() < 2 { vec![] } else { sysline::others(ctx).await?["controllers"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_i64()).collect() };
    let mut mine = all.into_iter().filter(|c| !far.contains(&c.0));
    match (mine.next(), mine.next()) { (Some(c), None) => Ok(c.1), _ => Err(AreaError::conflict("Which controller of the project this one is cannot be told, so it is not erased from here.")) }
}

/// `toolbox_jobs`: what this controller can do of it.
pub async fn jobs(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = sysline::spot(ctx, a).await?;
    let (_, all) = list(&way(&at)).await?;
    let rows: Vec<Value> = JOBS.iter().map(|j| { let s = find(&all, j.script); json!({ "key": j.key, "title": j.title, "there": s.is_some(), "about": s.map(|s| &s["detailedDescription"]), "asks": j.asks, "erases": j.erases, "one": j.one }) }).collect();
    Ok(json!({ "id": at.id, "name": called(ctx, &at).await.unwrap_or_default(), "jobs": rows, "scripts": all.len() }))
}

/// The version in the form that was seen: 3.4.3.741643-res.
fn version(v: &str) -> bool {
    let (n, end) = v.split_once('-').unwrap_or((v, ""));
    let n: Vec<&str> = n.split('.').collect();
    n.len() == 4 && n.iter().all(|p| !p.is_empty() && p.len() < 10 && p.bytes().all(|b| b.is_ascii_digit())) && (!v.contains('-') || !end.is_empty() && end.bytes().all(|b| b.is_ascii_alphanumeric()))
}
fn command(j: &Job, a: &Args) -> AreaResult<String> {
    if j.key != "image" { return Ok(format!("{} {}", j.script, j.args)) }
    let (v, r) = (a.str("version")?.trim().to_string(), a.str("repository")?.trim().to_string());
    if !version(&v) { return Err(AreaError::bad_request("The version looks like 3.4.3.741643-res.")) }
    // The same rule as for updates (`update.rs`): nothing here brings a house to OS 4.
    if v.split('.').next().and_then(|m| m.parse::<u32>().ok()).is_none_or(|m| m >= 4) { return Err(AreaError::unsupported("This program does not install OS 4 on a controller. Choose a version that begins with 3.")) }
    if !["release", "experience"].contains(&r.as_str()) { return Err(AreaError::bad_request("The repository is release or experience.")) }
    Ok(format!("{} {} {v} {r} Production", j.script, j.args))
}

// ------------------------------------------------------------------ one job at a time

#[derive(Default)]
struct Run { n: u64, key: &'static str, title: &'static str, on: String, running: bool, state: &'static str, says: String, next: u64, lines: VecDeque<(u64, Line)>, task: Option<tokio::task::JoinHandle<()>> }
impl Run { fn line(&mut self, mut l: Line) { if l.text.len() > 2000 { l.text = l.text.chars().take(2000).collect() } self.next += 1; self.lines.push_back((self.next, l)); if self.lines.len() > KEEP { self.lines.pop_front(); } } }
fn now() -> &'static Mutex<Run> { static T: OnceLock<Mutex<Run>> = OnceLock::new(); T.get_or_init(Mutex::default) }
fn told(r: &Run, since: u64) -> Value {
    json!({ "key": r.key, "title": r.title, "on": r.on, "running": r.running, "state": r.state, "says": r.says, "last_seq": r.next, "lines": r.lines.iter().filter(|l| l.0 > since).map(|l| json!({ "seq": l.0, "text": l.1.text, "tone": l.1.tone, "head": l.1.head })).collect::<Vec<_>>() })
}

/// Without the colours of a terminal, and without what nobody should see.
fn clean(b: &[u8]) -> String {
    let t = String::from_utf8_lossy(b);
    let (mut out, mut it) = (String::new(), t.chars());
    while let Some(c) = it.next() {
        if c == '\x1b' { if it.next() == Some('[') { for c in it.by_ref() { if c.is_ascii_alphabetic() { break } } } } else { out.push(c) }
    }
    redact::people(&redact::text(out.trim_end()))
}
/// JSON as lines for a person: one for each value, one for each row of a list.
fn words(name: &str, v: &Value, out: &mut Vec<String>) {
    let short = |v: &Value| match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() };
    let head = |t: String| if name.is_empty() { t } else { format!("{name}: {t}") };
    // The light sensors: a sentence for each.
    if let (Some(n), Some(of)) = (v["ambient_level"].as_f64(), v["ambient_scale"].as_f64().filter(|s| *s > 0.0)) { return out.push(format!("{}: {:.0}% ({n} of {of})", v["full_location"].as_str().or(v["device_name"].as_str()).unwrap_or("A sensor"), n * 100.0 / of)) }
    match v {
        Value::Object(o) => for (k, v) in o { words(&if name.is_empty() { k.clone() } else { format!("{name}, {k}") }, v, out) },
        Value::Array(a) if a.is_empty() => out.push(head("none".into())),
        Value::Array(a) if a[0]["ambient_level"].is_number() => for x in a { words("", x, out) },
        Value::Array(a) => for x in a { out.push(match x { Value::Object(o) => o.values().map(short).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  "), x => short(x) }) },
        v => out.push(head(short(v))),
    }
}
/// The first JSON in what a script printed: some write a complaint before it, and most a line after it.
fn data(all: &str) -> Option<Value> {
    let mut at = 0;
    for l in all.split_inclusive('\n') {
        if l.trim_start().starts_with(['[', '{']) {
            if let Some(Ok(v)) = serde_json::Deserializer::from_str(&all[at..]).into_iter::<Value>().next() { if v.is_object() || v.as_array().is_some_and(|a| a.is_empty() || !a[0].is_number()) { return Some(v) } }
        }
        at += l.len();
    }
    None
}
/// One line of what comes. `tone`: the worst colour the script gave it (red bad, yellow look, green ok). `head`: words
/// between dashes. The health check writes the time and the name of the controller before every line: they are left out.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
struct Line { text: String, tone: &'static str, head: bool }
fn read(raw: &[u8]) -> Line {
    let t = String::from_utf8_lossy(raw);
    let has = |c: &str| t.contains(c);
    let mut tone = if has("\x1b[91m") { "bad" } else if has("\x1b[93m") { "look" } else if has("\x1b[92m") { "ok" } else { "" };
    let mut text = clean(raw);
    let timed = text.get(..11).is_some_and(|h| h.ends_with(" - ") && h[..8].split(':').count() == 3 && h[..8].bytes().all(|b| b.is_ascii_digit() || b == b':'));
    if timed {
        let mut rest = text[11..].to_string();
        for level in ["INFO - ", "WARNING - ", "ERROR - "] { if let Some(r) = rest.strip_prefix(level) { if level == "ERROR - " { tone = "bad" } rest = r.to_string(); break } }
        if let Some((host, r)) = rest.split_once(" - ") { if !host.is_empty() && host.contains('_') && !host.contains(char::is_whitespace) { rest = r.into() } }
        text = rest.replace('\t', "    ").trim_end().into();
    }
    let core = text.trim_matches('-').trim();
    let head = timed && !core.is_empty() && text.starts_with("--") && text.ends_with("--");
    // A line of nothing but signs is only a frame.
    if head { text = core.into() } else if timed && text.len() > 8 && text.chars().all(|c| "-=".contains(c)) { text = String::new() }
    Line { text, tone, head }
}
type Disks = Vec<(String, String, u32, &'static str)>;
/// What the last health check of a controller told, for `controller_health`: when, its disks, and how many lines were red and yellow.
#[derive(Clone, Debug, Default)]
pub struct Checked { pub at: String, pub disks: Disks, pub red: usize, pub yellow: usize }
static CHECKED: Mutex<Vec<(String, Checked)>> = Mutex::new(Vec::new());
/// `Directory /mnt/internal | Available: 3.47 GB | Used (%): 37`
fn disks(l: &[Line]) -> Disks {
    l.iter().filter_map(|l| {
        let mut w = l.text.strip_prefix("Directory ")?.split('|').map(str::trim);
        Some((w.next()?.to_string(), w.next()?.strip_prefix("Available:")?.trim().to_string(), w.next()?.strip_prefix("Used (%):")?.trim().parse().ok()?, l.tone))
    }).collect()
}
/// The last health check of this controller, if there was one since the program started.
pub fn checked(at: &Spot) -> Option<Checked> { CHECKED.lock().unwrap().iter().find(|d| d.0 == at.host).map(|d| d.1.clone()) }

/// The whole entries of a list that broke off before its end, and `None` where the text is no such list.
fn broken(all: &str) -> Option<Vec<Value>> {
    let at = all.find('[').filter(|_| all.starts_with(['[', '{']))?;
    let mut rest = all[at + 1..].trim_start();
    if !rest.starts_with(['{', '"']) { return None }
    let mut out = vec![];
    loop {
        let mut s = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        let Some(Ok(v)) = s.next() else { break };
        let end = s.byte_offset();
        out.push(v);
        rest = rest[end..].trim_start().trim_start_matches(',').trim_start();
    }
    Some(out)
}
/// How it went, from what the script printed, and its lines for a person where it answered in JSON.
fn verdict(all: &str) -> (&'static str, String, Option<Vec<String>>) {
    let all = all.trim();
    if let Some(v) = data(all) {
        let mut lines = vec![];
        words("", &v, &mut lines);
        let t = |k: &str| v[k].as_str().map(str::to_string);
        let (state, says) = if let Some(e) = t("error") { ("bad", e) } else if v["ok"] == false { ("bad", "The controller says that it did not work".into()) } else {
            match t("status").as_deref() { Some("blocked") => ("look", t("message").unwrap_or_else(|| "The controller cannot do this".into())), Some("error" | "failed" | "fail") => ("bad", t("message").unwrap_or_else(|| "The controller says that it did not work".into())), _ => ("ok", t("message").unwrap_or_else(|| "Done".into())) }
        };
        return (state, says, Some(lines));
    }
    if all.is_empty() { return ("unknown", "The controller ended the job without a word, so whether it worked cannot be told".into(), None) }
    if let Some(rows) = broken(all) {
        let mut lines = vec![];
        if !rows.is_empty() { words("", &Value::Array(rows.clone()), &mut lines) }
        return ("look", if rows.is_empty() { "The answer broke off, so it could not be read".into() } else { format!("The answer broke off. These are the first {}, there can be more", rows.len()) }, Some(lines));
    }
    if all.contains("stack traceback:") { return ("bad", "The script broke off on the controller".into(), None) }
    if let Some(l) = all.lines().find_map(|l| l.split_once(" - ERROR - ")) { return ("look", format!("The controller reports: {}", l.1.trim()), None) }
    ("ok", "Done".into(), None)
}

/// Sends the command and hands on what comes back, as it comes.
async fn stream(w: &Way, id: u64, token: &str, command: &str, mut got: impl FnMut(&[u8])) -> Result<(), String> {
    let e = |e: std::io::Error| format!("The connection broke off ({e})");
    let body = json!({ "command": command }).to_string();
    let req = Request::new("POST", &w.host, &format!("/api/v1/sysman/support_scripts/{id}?jwt={token}")).header("Accept", "application/json").header("Content-Type", "application/json").body(body.clone());
    let mut s = tokio::time::timeout(Duration::from_secs(15), w.dialer.dial()).await.map_err(|_| "The controller did not answer in time".to_string())?.map_err(|e| e.to_string())?;
    s.write_all(&req.head_bytes()).await.map_err(e)?;
    s.write_all(body.as_bytes()).await.map_err(e)?;
    s.flush().await.map_err(e)?;
    const GONE: &str = "The connection ended before the answer was whole";
    let (mut b, mut part) = (vec![], vec![0u8; 16 * 1024]);
    let head = loop {
        if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") { let h = String::from_utf8_lossy(&b[..i]).to_ascii_lowercase(); b.drain(..i + 4); break h }
        if b.len() > 64 * 1024 { return Err("The controller's answer could not be read".into()) }
        match s.read(&mut part).await.map_err(e)? { 0 => return Err(GONE.into()), n => b.extend_from_slice(&part[..n]) }
    };
    let status: u16 = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    if !(200..300).contains(&status) { return Err(format!("The controller refused it (HTTP {status})")) }
    let field = |k: &str| head.lines().filter_map(|l| l.split_once(':')).find(|l| l.0 == k).map(|l| l.1.trim().to_string());
    let chunked = field("transfer-encoding").is_some_and(|v| v.contains("chunked"));
    let mut left: Option<usize> = field("content-length").and_then(|v| v.parse().ok()).filter(|_| !chunked);
    let mut chunk = 0; // what is still to come of this chunk
    loop {
        if chunked {
            // Every whole piece that is there.
            loop {
                if chunk > 0 { let n = chunk.min(b.len()); if n == 0 { break } got(&b[..n]); b.drain(..n); chunk -= n; continue }
                // The line end behind the last chunk, then the size of the next.
                if b.starts_with(b"\r\n") { b.drain(..2); }
                let Some(i) = b.windows(2).position(|w| w == b"\r\n") else { break };
                let size = String::from_utf8_lossy(&b[..i]).split(';').next().and_then(|h| usize::from_str_radix(h.trim(), 16).ok()).ok_or("The controller's answer could not be read")?;
                b.drain(..i + 2);
                if size == 0 { return Ok(()) }
                chunk = size;
            }
        } else {
            let n = left.map_or(b.len(), |l| l.min(b.len()));
            got(&b[..n]); b.clear();
            if let Some(l) = &mut left { *l -= n; if *l == 0 { return Ok(()) } }
        }
        match s.read(&mut part).await {
            Ok(0) if !chunked && left.is_none() => return Ok(()),
            Ok(0) => return Err(GONE.into()),
            Ok(n) => b.extend_from_slice(&part[..n]),
            Err(x) if x.kind() == std::io::ErrorKind::UnexpectedEof => return if !chunked && left.is_none() { Ok(()) } else { Err(GONE.into()) },
            Err(x) => return Err(e(x)),
        }
    }
}
/// What is done when the script has ended.
enum After { Nothing, /** The list of patches is read again: the script says "successfully" whatever happened. */ Patch(String, String) }
async fn follow(w: Way, id: u64, token: String, command: String, n: u64, j: &'static Job, after: After) {
    let (mut all, mut at) = (vec![], 0);
    let mut much = false;
    let mine = |f: &mut dyn FnMut(&mut Run)| { let mut r = now().lock().unwrap(); if r.n == n { f(&mut r) } };
    let work = stream(&w, id, &token, &command, |b| {
        if all.len() + b.len() > MOST { much = true; return }
        all.extend_from_slice(b);
        while let Some(i) = all[at..].iter().position(|b| *b == b'\n') { let l = read(&all[at..at + i]); at += i + 1; mine(&mut |r| r.line(l.clone())) }
    });
    let end = tokio::time::timeout(LIMIT, work).await.unwrap_or_else(|_| Err("It took longer than 20 minutes".into()));
    let rest = read(&all[at..]);
    let changes = !j.asks.is_empty();
    let (mut state, mut says, lines) = match end {
        Ok(()) => verdict(&clean(&all)),
        Err(e) if changes => ("look", format!("{e}. The controller may have done it all the same: look before you do it again"), None),
        Err(e) => ("bad", e, None),
    };
    if much { says += ". It printed more than is kept here" }
    if j.key == "health" {
        let told: Vec<Line> = all.split(|b| *b == b'\n').map(read).collect();
        let of = |t: &str| told.iter().filter(|l| l.tone == t && !l.text.is_empty()).count();
        let (bad, look) = (of("bad"), of("look"));
        if state != "bad" && told.len() > 5 {
            let c = Checked { at: chrono::Local::now().format("%H:%M").to_string(), disks: disks(&told), red: bad, yellow: look };
            let mut all = CHECKED.lock().unwrap();
            all.retain(|d| d.0 != w.host);
            all.push((w.host.clone(), c));
        }
        if state != "bad" && told.len() > 5 { (state, says) = if bad + look == 0 { ("ok", "The controller found nothing wrong".into()) } else { ("look", format!("{bad} red and {look} yellow lines, summed up at the end. Not every one has to be a fault")) } }
    }
    if let After::Patch(folder, version) = &after { (state, says) = installed(patches(&w).await, folder, version) }
    mine(&mut |r| {
        if !rest.text.is_empty() { r.line(rest.clone()) }
        if let Some(l) = &lines { r.lines.clear(); for l in l { r.line(Line { text: l.clone(), ..Line::default() }) } }
        (r.running, r.state, r.says) = (false, state, says.trim_end_matches('.').to_string());
    });
}
/// Looks the script up and starts it. `free`: asked once more, right before anything is sent.
async fn begin(w: Way, j: &'static Job, command: String, on: String, after: After, free: impl FnOnce() -> AreaResult<()>) -> AreaResult {
    let (token, all) = list(&w).await?;
    let id = find(&all, j.script).and_then(|s| s["id"].as_u64()).ok_or_else(|| AreaError::conflict(format!("{on} cannot do this: its system has no \"{}\".", j.script)))?;
    let mut r = now().lock().unwrap();
    if r.running { return Err(AreaError::conflict(format!("\"{}\" still runs. One job at a time.", r.title))) }
    free()?;
    *r = Run { n: r.n + 1, key: j.key, title: j.title, on, running: true, ..Run::default() };
    r.task = Some(tokio::spawn(follow(w, id, token, command, r.n, j, after)));
    Ok(told(&r, 0))
}
async fn start(ctx: &Ctx, a: &Args, erases: bool) -> AreaResult {
    let key = a.str("job")?;
    let j = JOBS.iter().find(|j| j.key == key && j.erases == erases).ok_or_else(|| AreaError::bad_request(format!("There is no job \"{key}\" here. The jobs: {}.", JOBS.iter().filter(|j| j.erases == erases).map(|j| j.key).collect::<Vec<_>>().join(", "))))?;
    let command = command(j, a)?;
    if a.has("id") && !j.one { return Err(AreaError::bad_request(format!("{} is about the whole project: leave id out.", j.title))) }
    if !j.asks.is_empty() && !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", format!("{} Send confirm: true.", j.asks))) }
    let at = sysline::spot(ctx, a).await?;
    if erases {
        let name = called(ctx, &at).await?;
        if a.opt_str("typed")?.is_none_or(|t| t.trim().to_lowercase() != name.trim().to_lowercase()) { return Err(AreaError::new(409, "wrong_name", "The name that was typed is not the name of this controller. Nothing was sent.")) }
        // The project is on the connected one and goes with it. The same rule as before an update.
        if at.id.is_none() && !crate::update::saved(ctx, &crate::update::project(ctx).await?).await { return Err(AreaError::new(409, "no_backup", "There is no complete backup of this project from the last hour. Make one first: Tools > Backup and Restore. Nothing was sent.")) }
    }
    begin(way(&at), j, command.clone(), at.name.clone(), After::Nothing, || ctx.before_change(&command, j.title)).await
}
/// `toolbox_run`: a check or a restart.
pub async fn run(ctx: &Ctx, a: &Args) -> AreaResult { start(ctx, a, false).await }
/// `toolbox_erase`: what erases a controller. Its name has to be typed.
pub async fn erase(ctx: &Ctx, a: &Args) -> AreaResult { start(ctx, a, true).await }
// ------------------------------------------------------------------ patches

const PATCH: Job = j("patch", "Install Patch", "patch-manager.sh", "--install", "The patch changes the system of the controller.", true);
static INSTALL: &Job = &PATCH;
/// Everything one short script prints.
async fn whole(w: &Way, script: &str, args: &str) -> AreaResult<String> {
    let (token, all) = list(w).await?;
    let id = find(&all, script).and_then(|s| s["id"].as_u64()).ok_or_else(|| AreaError::conflict(format!("This controller cannot do this: its system has no \"{script}\".")))?;
    let mut out = vec![];
    tokio::time::timeout(Duration::from_secs(240), stream(w, id, &token, &format!("{script} {args}"), |b| if out.len() < MOST { out.extend_from_slice(b) })).await.map_err(|_| AreaError::conflict("The controller did not answer within 4 minutes."))?.map_err(AreaError::conflict)?;
    Ok(clean(&out))
}
/// 1.0.1.728946 as numbers.
fn number(v: &str) -> Vec<u64> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() }
/// The rows of `--list`, each with `installed`, `newest` (what is installed of the same patch) and `older`: the list
/// offers a version as an update that is older than the one that is there.
fn patch_rows(printed: &str) -> AreaResult<Vec<Value>> {
    let v = data(printed).ok_or_else(|| AreaError::conflict(if printed.is_empty() { "The controller gave no list of patches.".to_string() } else { format!("The list of patches could not be read: {}", printed.lines().next_back().unwrap_or("")) }))?;
    if let Some(e) = v["error"].as_str() { return Err(AreaError::conflict(e.to_string())) }
    let all = v.as_array().cloned().unwrap_or_default();
    let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
    let there = |folder: &str| all.iter().filter(|r| s(r, "patchFolder") == folder && s(r, "installationStatus") == "Installed").map(|r| s(r, "patchVersion")).max_by_key(|v| number(v));
    Ok(all.iter().filter(|r| r["patchFolder"].is_string()).map(|r| {
        let (folder, version) = (s(r, "patchFolder"), s(r, "patchVersion"));
        let has = there(&folder);
        let installed = s(r, "installationStatus") == "Installed";
        json!({ "name": s(r, "name"), "title": s(r, "kbTitle"), "version": version, "folder": folder, "status": s(r, "installationStatus"), "installed": installed, "reboot": s(r, "rebootRequired") == "Yes", "primary_only": r["primaryOnly"] == true, "url": s(r, "kbUrl"), "has": has, "older": !installed && has.is_some_and(|h| number(&h) > number(&version)) })
    }).collect())
}
async fn patches(w: &Way) -> AreaResult<Vec<Value>> { patch_rows(&whole(w, "patch-manager.sh", "--list").await?) }
/// What the list says after an install, which is the only proof.
fn installed(list: AreaResult<Vec<Value>>, folder: &str, version: &str) -> (&'static str, String) {
    match list {
        Ok(l) => match l.iter().find(|p| p["folder"] == folder && p["version"] == version) {
            Some(p) if p["installed"] == true => ("ok", if p["reboot"] == true { "It is installed. It works after a reboot of the controller".into() } else { "It is installed".into() }),
            Some(p) => ("bad", format!("It is NOT installed. The controller lists it as \"{}\"", p["status"].as_str().unwrap_or(""))),
            None => ("bad", "The controller does not list this patch any more, so whether it is installed cannot be told".into()),
        },
        Err(e) => ("look", format!("Whether it is installed cannot be told: {}", e.message)),
    }
}
/// `toolbox_patches`: what is installed and what can be. The controller asks Control4 for the list itself.
pub async fn patch_list(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = sysline::spot(ctx, a).await?;
    ctx.before_change("patch-manager.sh --list", "asking for the list of patches")?;
    let l = patches(&way(&at)).await?;
    Ok(json!({ "id": at.id, "name": at.name, "count": l.len(), "patches": l }))
}
/// `toolbox_patch_install`: one patch. The list is read before, and after, and the second one is what is told.
pub async fn patch_install(ctx: &Ctx, a: &Args) -> AreaResult {
    let (folder, version) = (a.str("folder")?.trim().to_string(), a.str("version")?.trim().to_string());
    if [&folder, &version].iter().any(|s| s.is_empty() || !s.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))) { return Err(AreaError::bad_request("Take folder and version from toolbox_patches.")) }
    if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", "A patch changes the system of the controller, and there is no way here to take it off again. Send confirm: true.")) }
    let at = sysline::spot(ctx, a).await?;
    let w = way(&at);
    let command = format!("patch-manager.sh --install {folder} patch_version={version}");
    ctx.before_change(&command, "installing a patch")?;
    let l = patches(&w).await?;
    may(&l, &folder, &version, a.bool_or("older", false)?)?;
    begin(w, INSTALL, command.clone(), at.name.clone(), After::Patch(folder, version), || ctx.before_change(&command, "installing a patch")).await
}
fn may(l: &[Value], folder: &str, version: &str, older: bool) -> AreaResult<()> {
    let p = l.iter().find(|p| p["folder"] == folder && p["version"] == version).ok_or_else(|| AreaError::not_found("The controller does not offer this patch."))?;
    if p["installed"] == true { return Err(AreaError::conflict("This patch is installed already.")) }
    if p["older"] == true && !older { return Err(AreaError::conflict(format!("This is older than what is installed ({}). Send older: true to install it all the same.", p["has"].as_str().unwrap_or("")))) }
    Ok(())
}

/// `toolbox_output`: what the running or the last job printed so far.
pub fn output(a: &Args) -> AreaResult { let since = a.i64_or("since", 0)?.max(0) as u64; Ok(told(&now().lock().unwrap(), since)) }
/// `toolbox_stop`: stop waiting. There is no command that ends a script on the controller.
pub fn stop() -> AreaResult {
    let mut r = now().lock().unwrap();
    if let Some(t) = r.task.take() { t.abort() }
    if r.running { (r.running, r.state, r.says) = (false, "unknown", "Not waited for any longer. The controller may go on with it".into()) }
    Ok(told(&r, r.next))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A made-up web service: its scripts have other numbers than the recorded controller. `answer` comes in small chunks.
    async fn made_up(answer: &'static str, cut: bool) -> (Way, std::sync::Arc<Mutex<Vec<String>>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let heard = std::sync::Arc::new(Mutex::new(vec![]));
        let h = heard.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let h = h.clone();
                tokio::spawn(async move {
                    let (mut b, mut p) = (vec![], [0u8; 4096]);
                    let t = loop {
                        let n = c.read(&mut p).await.unwrap_or(0);
                        b.extend_from_slice(&p[..n]);
                        let t = String::from_utf8_lossy(&b).to_string();
                        if n == 0 || t.starts_with("GET") && t.contains("\r\n\r\n") || t.contains("localjwt") || t.ends_with('}') { break t }
                    };
                    let line = t.lines().next().unwrap_or("").to_string();
                    h.lock().unwrap().push(format!("{line} | {}", t.split("\r\n\r\n").nth(1).unwrap_or("")));
                    let plain = |b: &str| format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{b}", b.len());
                    if line.contains("localjwt") { let _ = c.write_all(plain("{\"token\":\"T\"}").as_bytes()).await; }
                    else if line.starts_with("GET") { let _ = c.write_all(plain("[{\"id\":7,\"name\":\"heatsink.sh\",\"detailedDescription\":\"\"},{\"id\":90,\"name\":\"system_health.lua\"},{\"id\":3,\"name\":\"patch-manager.sh\"}]").as_bytes()).await; }
                    else {
                        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").await;
                        for x in answer.as_bytes().chunks(5) { let _ = c.write_all(format!("{:x}\r\n", x.len()).as_bytes()).await; let _ = c.write_all(x).await; let _ = c.write_all(b"\r\n").await; tokio::task::yield_now().await }
                        if !cut { let _ = c.write_all(b"0\r\n\r\n").await; }
                    }
                });
            }
        });
        let d = Dialer::tcp("127.0.0.1", port, Duration::from_secs(2));
        (Way { rest: ControllerRest::over(d.clone(), "192.0.2.7"), dialer: d, host: "192.0.2.7".into() }, heard)
    }
    fn job(k: &str) -> &'static Job { JOBS.iter().find(|j| j.key == k).unwrap() }
    async fn done() -> Value { for _ in 0..400 { let v = output(&Args::new(json!({}))).unwrap(); if v["running"] == false { return v } tokio::time::sleep(Duration::from_millis(5)).await } panic!("it never ends") }

    /// One test, because there is one job at a time in the whole program.
    #[tokio::test]
    async fn a_script_runs_by_its_name_and_its_words_come_as_it_prints() {
        let (w, heard) = made_up("09:36:18 - INFO - Disk\n09:36:19 - ERROR - \x1b[91mDisk is full\x1b[0m\n", false).await;
        begin(w, job("health"), command(job("health"), &Args::new(json!({}))).unwrap(), "This controller".into(), After::Nothing, || Ok(())).await.unwrap();
        let v = done().await;
        assert_eq!((v["state"].as_str(), v["says"].as_str()), (Some("look"), Some("The controller reports: Disk is full")));
        assert_eq!((v["lines"][0]["text"].as_str(), v["lines"][1]["text"].as_str()), (Some("Disk"), Some("Disk is full")), "without the colours of a terminal, and without the time");
        assert_eq!(heard.lock().unwrap().last().unwrap(), "POST /api/v1/sysman/support_scripts/90?jwt=T HTTP/1.1 | {\"command\":\"system_health.lua --dealer\"}");
        // Not in the list of this controller: nothing is sent.
        let (w, heard) = made_up("", false).await;
        let e = begin(w, job("light"), "x".into(), "This controller".into(), After::Nothing, || Ok(())).await.unwrap_err();
        assert!(e.message.contains("ambient_light_levels.lua"), "{}", e.message);
        assert!(!heard.lock().unwrap().iter().any(|l| l.contains("support_scripts/")));
        // Refused on this computer (look only): nothing is sent either.
        let (w, heard) = made_up("", false).await;
        assert!(begin(w, job("factory"), "x".into(), "x".into(), After::Nothing, || Err(AreaError::read_only())).await.is_err());
        assert!(!heard.lock().unwrap().iter().any(|l| l.contains("support_scripts/")));
        // The line breaks in the middle of something that changes the house.
        let (w, _) = made_up("half", true).await;
        begin(w, job("factory"), "x".into(), "x".into(), After::Nothing, || Ok(())).await.unwrap();
        assert!(done().await["says"].as_str().unwrap().contains("may have done it all the same"));
    }
    /// The list of the recorded controller, shortened. It offers an older version of what is installed as an update.
    const LIST: &str = "[INFO] looking\n[\n{\n \"name\": \"patch-342-sysmand\", \"patchVersion\": \"1.0.1.728946\", \"patchFolder\": \"C4_342_Sysmand_Patch\", \"installationStatus\": \"Installed\", \"rebootRequired\": \"No\", \"primaryOnly\": true, \"kbTitle\": \"Leak\", \"kbUrl\": \"\"\n},\n{ \"name\": \"patch-342-sysmand\", \"patchVersion\": \"1.0.0.728946\", \"patchFolder\": \"C4_342_Sysmand_Patch\", \"installationStatus\": \"Update available\", \"rebootRequired\": \"No\" },\n{ \"name\": \"new\", \"patchVersion\": \"2.0.0.1\", \"patchFolder\": \"C4_New\", \"installationStatus\": \"Available\", \"rebootRequired\": \"Yes\" }\n]\n\x1b[0;34m[INFO]\x1b[0m 2026-12-25: patch-manager.sh completed successfully\n";
    #[test]
    fn the_patches_and_which_of_them_is_older() {
        let l = patch_rows(&clean(LIST.as_bytes())).unwrap();
        assert_eq!(l.iter().map(|p| (p["installed"] == true, p["older"] == true)).collect::<Vec<_>>(), [(true, false), (false, true), (false, false)]);
        let may = |f: &str, v: &str, older| super::may(&l, f, v, older).map_err(|e| e.message);
        assert!(may("C4_New", "2.0.0.1", false).is_ok());
        assert!(may("C4_New", "3.0.0.1", false).is_err(), "not offered");
        assert!(may("C4_342_Sysmand_Patch", "1.0.1.728946", false).unwrap_err().contains("installed already"));
        assert!(may("C4_342_Sysmand_Patch", "1.0.0.728946", false).unwrap_err().contains("older than what is installed (1.0.1.728946)"));
        assert!(may("C4_342_Sysmand_Patch", "1.0.0.728946", true).is_ok());
        // What counts is the list afterwards, not what the script said.
        assert_eq!(installed(Ok(l.clone()), "C4_New", "2.0.0.1").0, "bad");
        assert_eq!(installed(Ok(l), "C4_342_Sysmand_Patch", "1.0.1.728946"), ("ok", "It is installed".into()));
        assert!(patch_rows("no list today").is_err() && patch_rows("").is_err());
    }
    #[test]
    fn the_health_check_line_by_line() {
        let l = |t: &str| read(t.as_bytes());
        assert_eq!(l("09:45:52 - INFO - ea1_00AA - -----------------Checking Disk Usage---------------"), Line { text: "Checking Disk Usage".into(), tone: "", head: true });
        assert_eq!(l("09:45:52 - INFO - ea1_00AA - cpu1 temperature: \x1b[91m73\x1b[0m"), Line { text: "cpu1 temperature: 73".into(), tone: "bad", head: false });
        assert_eq!(l("09:45:52 - INFO - Device: \x1b[1;37mea1\x1b[0m").text, "Device: ea1");
        assert_eq!(l("plain - words - stay").text, "plain - words - stay");
        let d = disks(&[l("09:45:53 - INFO - ea1_00AA - Directory /mnt/internal    | Available: 3.47 GB | Used (%): \x1b[92m37\x1b[0m"), l("09:45:53 - INFO - ea1_00AA - else")]);
        assert_eq!(d, [("/mnt/internal".to_string(), "3.47 GB".to_string(), 37, "ok")]);
    }
    /// The answers are the ones that were recorded.
    #[test]
    fn how_it_went_in_words() {
        let v = verdict("cat: can't open '/proc/c4board/name': No such file or directory\n{\"status\":\"blocked\",\"board_name\":\"\",\"coprocessor_found\":false,\"message\":\"Board is not a core; test does not apply.\"}\n");
        assert_eq!((v.0, v.1.as_str()), ("look", "Board is not a core; test does not apply."));
        assert_eq!(verdict("{\"error\":\"Not the correct controller type for this script.\"}").0, "bad");
        assert_eq!(verdict("luajit: /x.lua:66: bad argument\nstack traceback:\n\t[C]: in function 'find'").0, "bad");
        assert_eq!(verdict("").0, "unknown", "no word is not a good word");
        // As recorded: the list of old driver files ends in the middle.
        let v = verdict("{\"status\":\"ok\",\"candidates\":[{\"kind\":\"c4zFile\",\"name\":\"a\"},{\"kind\":\"c4i\",\"name\":\"b\"},{\"kind\":\"c4");
        assert_eq!((v.0, v.1.as_str(), v.2.unwrap().len()), ("look", "The answer broke off. These are the first 2, there can be more", 2));
        assert_eq!(verdict("[INFO] all is well").2, None, "a line in brackets is no list");
        assert_eq!(verdict("    [{\"ambient_level\":51,\"ambient_scale\":255,\"device_id\":2,\"device_name\":\"Hall\",\"full_location\":\"Main > Hall(2)\"}]\n").2.unwrap(), ["Main > Hall(2): 20% (51 of 255)"]);
        let v = verdict("{\"status\":\"ok\",\"mode\":\"list\",\"candidates\":[{\"kind\":\"c4zFile\",\"name\":\"a\",\"path\":\"/mnt/internal/c4z/a.c4z\"}]}");
        let mut l = v.2.unwrap();
        l.sort();
        assert_eq!((v.0, l), ("ok", vec!["c4zFile  a  /mnt/internal/c4z/a.c4z".to_string(), "mode: list".into(), "status: ok".into()]));
    }
    #[test]
    fn only_commands_that_were_seen() {
        let image = |v: &str, r: &str| command(job("image"), &Args::new(json!({ "version": v, "repository": r })));
        assert_eq!(image("3.4.3.741643-res", "release").unwrap(), "C4_Device_Image_Updater_V2.sh --techsupport 3.4.3.741643-res release Production");
        for bad in ["", "3.4.3", "3.4.3.1; reboot", "3.4.3.1 x", "3.4.3.1-", "$(x).1.1.1"] { assert!(image(bad, "release").is_err(), "{bad}") }
        assert!(image("3.4.3.1-res", "beta").is_err());
        assert!(image("4.0.0.1-res", "release").unwrap_err().message.contains("OS 4"));
        assert_eq!(command(job("factory"), &Args::new(json!({}))).unwrap(), "patch-manager.sh --factory-restore");
        // Whatever stops or erases something asks first.
        for k in ["intercom", "zigbee", "navigators", "reboot_all", "factory", "image", "thermal"] { assert!(!job(k).asks.is_empty(), "{k}") }
    }
}
