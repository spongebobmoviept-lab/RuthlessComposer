//! The move itself, step by step. Every step proves what it did by reading it back, the state goes to the disk before and
//! after each one, and the first failure stops everything. The way back uses the same steps in the other direction.
use crate::look::is_ip;
use crate::plan::{self, many};
use crate::state::{self, Is, Saved, Side, Step, Whole};
use crate::sysman::Line;
use crate::wires::{At, Wire};
use crate::zigbee::{self, Mesh};
use crate::{ask, report, rules, KEY};
use c4_core::{decode, guard, Element, Identity};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::Duration;
use tokio::time::{sleep, timeout, Instant};

/// What is switched off on the old controller and on on the new one, where they have it. The app connection of the new
/// one is switched off and on around it.
const SERVICES: [&str; 4] = ["director", "mosquitto-jwt-auth", "mosquitto", "zserver3"];
const PAUSE: Duration = Duration::from_millis(1500);
static LIVE: AtomicBool = AtomicBool::new(false);
static HALT: AtomicBool = AtomicBool::new(false);
/// What the running step is at.
static NOW: Mutex<String> = Mutex::new(String::new());

/// How a step ended, when it did not fail.
enum End { Done(String), Skip(String), Hand(String), Ask(String) }
type Went = Result<End, String>;

struct Run { ctx: Ctx, s: Saved, identity: Identity }

fn whole_said(s: &Saved, live: bool) -> &'static str {
    match s.is {
        Whole::Running if !live => "broken_off", Whole::GoingBack if !live => "back_failed",
        Whole::Running => "running", Whole::Asks => "asks", Whole::Stopped => "stopped", Whole::Failed => "failed", Whole::Done => "done", Whole::GoingBack => "going_back", Whole::BackFailed => "back_failed", Whole::BackDone => "back_done",
    }
}
fn told(ctx: &Ctx, mut s: Saved) -> Value {
    let live = LIVE.load(SeqCst) || state::somebody(ctx);
    let is = whole_said(&s, live);
    if !live { match s.is { Whole::Running => s.is = Whole::Stopped, Whole::GoingBack => s.is = Whole::BackFailed, _ => {} } }
    let (old, new) = s.stand();
    json!({
        "there": true, "state": is, "running": live, "now": if live { NOW.lock().unwrap().clone() } else { String::new() }, "project": s.project, "from": s.old, "to": s.new, "moves": s.moves,
        "steps": s.steps, "back": s.back, "wires": s.wires, "not_moved": s.alone, "warnings": s.warnings, "backup": s.backup, "file": s.file, "began": s.began, "ended": s.ended,
        "old_is": old, "new_is": new, "next": s.way(), "report": s.report,
        "can_go_on": !live && matches!(s.is, Whole::Asks | Whole::Stopped | Whole::Failed), "can_go_back": !live && s.is != Whole::BackDone,
    })
}
/// `status`: the move that runs, or the last one. Answers without a connection.
pub fn status(ctx: &Ctx) -> AreaResult { Ok(state::load(ctx).map_or_else(|| json!({ "there": false, "state": "none", "running": false }), |s| told(ctx, s))) }
/// `report`: what was done and what is left, as text.
pub fn report_op(ctx: &Ctx) -> AreaResult {
    let s = state::load(ctx).ok_or_else(|| AreaError::not_found("No move was made from this computer yet."))?;
    Ok(json!({ "text": report::text(&s), "name": format!("Move to {} {}.txt", s.new.name, s.id), "file": s.report }))
}
fn confirmed(a: &Args, what: String) -> AreaResult<()> { if a.bool_or("confirm", false)? { Ok(()) } else { Err(AreaError::new(409, "needs_confirm", format!("{what} Send confirm: true."))) } }
fn free(ctx: &Ctx) -> AreaResult<()> { if LIVE.load(SeqCst) || state::somebody(ctx) { Err(AreaError::conflict("A move is running already. status tells how far it is.")) } else { Ok(()) } }
/// Changes to a controller go over lines of our own too, so both are asked whether they may be changed.
fn may(ctx: &Ctx, s: &Saved, what: &str) -> AreaResult<()> {
    ctx.before_change("Move to a new controller", what)?;
    if [&s.old, &s.new].iter().any(|c| guard::is_host_read_only(&c.address)) { return Err(AreaError::read_only()) }
    Ok(())
}

/// `run`: plan it once more, then begin.
pub async fn run(ctx: &Ctx, a: &Args) -> AreaResult {
    free(ctx)?;
    if let Some(s) = state::load(ctx).filter(|s| !s.over()) { return Err(AreaError::conflict(format!("The move from {} to {} is not finished. Continue it, go back, or put it away first.", s.old.name, s.new.name))) }
    let p = plan::make(ctx, a).await?;
    let mut s = p.saved;
    if let Some(why) = p.why_not { return Err(AreaError::conflict(format!("This move is not possible. {why}"))) }
    let what = if s.moves.project { format!("This takes the whole project off {} ({}) and puts it on {} ({}). The house does not work meanwhile.", s.old.name, s.old.address, s.new.name, s.new.address) } else { format!("This moves what you chose from {} ({}) to {} ({}).", s.old.name, s.old.address, s.new.name, s.new.address) };
    confirmed(a, what)?;
    may(ctx, &s, &format!("from {} to {}", s.old.name, s.new.name))?;
    let now = chrono::Local::now();
    (s.id, s.began) = (now.format("%Y-%m-%d %H%M").to_string(), now.format("%Y-%m-%d %H:%M:%S").to_string());
    start(ctx, s).await
}
/// `resume`: after a question, a failure or a crash. `go_on`: the person took care of what the step asked for.
pub async fn resume(ctx: &Ctx, a: &Args) -> AreaResult {
    free(ctx)?;
    let mut s = state::load(ctx).ok_or_else(|| AreaError::not_found("There is no move to continue."))?;
    if s.over() { return Err(AreaError::conflict("This move is finished.")) }
    let back = !s.back.is_empty();
    confirmed(a, if back { format!("The way back to {} goes on where it stopped.", s.old.name) } else { format!("The move from {} to {} goes on where it stopped.", s.old.name, s.new.name) })?;
    may(ctx, &s, "the move goes on")?;
    if a.bool_or("go_on", false)? {
        let Some(x) = if back { &mut s.back } else { &mut s.steps }.iter_mut().find(|x| !x.is.over()) else { return Err(AreaError::conflict("No step waits.")) };
        let key = x.key.clone();
        match (x.is, key.as_str()) {
            (Is::Asks, _) => { x.is = Is::Done; x.said = format!("You looked at it yourself and went on. It said: {}", x.said) }
            (Is::Failed, "zigbee") => { x.is = Is::ByHand; x.said = format!("{} {}", x.said, zigbee::by_hand(&s.old.name, &s.new.name)) }
            _ => return Err(AreaError::conflict(format!("\"{}\" cannot be left out. Continue tries it again.", x.title))),
        }
        if key == "back_restore" { s.is_back() }
    }
    s.is = if back { Whole::GoingBack } else { Whole::Running };
    start(ctx, s).await
}
/// `rollback`: the old controller becomes the one in use again.
pub async fn rollback(ctx: &Ctx, a: &Args) -> AreaResult {
    free(ctx)?;
    let mut s = state::load(ctx).ok_or_else(|| AreaError::not_found("There is no move to take back."))?;
    if s.is == Whole::BackDone { return Err(AreaError::conflict("This move was taken back already.")) }
    let lost = if s.is == Whole::Done && s.moves.project { format!(" What was changed in the project since then is lost on {}.", s.old.name) } else { String::new() };
    confirmed(a, format!("This makes {} the controller in use again.{lost}", s.old.name))?;
    may(ctx, &s, &format!("back to {}", s.old.name))?;
    if s.back.is_empty() { s.back = way_back(&s) }
    s.is = Whole::GoingBack;
    start(ctx, s).await
}
/// `stop`: the running step still comes to its end.
pub fn stop(ctx: &Ctx) -> AreaResult {
    if !LIVE.load(SeqCst) { return Err(AreaError::conflict(if state::somebody(ctx) { "The move runs in another window of this program. Stop it there." } else { "No move is running." })) }
    HALT.store(true, SeqCst);
    Ok(json!({ "stopping": true, "says": "It stops when the running step is finished." }))
}
/// `put_away`: forget the last move. Changes nothing on a controller.
pub fn put_away(ctx: &Ctx, a: &Args) -> AreaResult {
    free(ctx)?;
    let s = state::load(ctx).ok_or_else(|| AreaError::not_found("There is no move to put away."))?;
    if !s.over() { confirmed(a, format!("The move from {} to {} is not finished. Put away, it can neither be continued nor taken back from here. The backup stays.", s.old.name, s.new.name))? }
    state::forget(ctx)?;
    Ok(json!({ "put_away": true }))
}

fn way_back(s: &Saved) -> Vec<Step> {
    let st = |key: &str, title: &str| Step { key: key.into(), title: title.into(), ..Default::default() };
    let mut v = vec![];
    if s.moves.zigbee { v.push(st("back_zigbee", "Move the Zigbee network back")) }
    if s.moves.project {
        v.extend([st("back_stop_new", "Stop the Director on the new controller"), st("back_start_old", "Start the Director on the old controller"), st("back_connect", "Connect to the old controller"), st("back_restore", "Put the project back on the old controller"), st("back_register", "Register the old controller again")]);
    } else if s.moves.wires { v.push(st("back_wires", "Move the connections back")) }
    v
}

/// After a crash nothing is connected any more: the certificate then comes from opening the controller that should run.
async fn identity(ctx: &Ctx, s: &Saved) -> AreaResult<Identity> {
    if let Some(t) = ctx.target() { return Ok(t.identity) }
    let host = if s.did("connect") { &s.new.address } else { &s.host };
    let went = ctx.connect(host, Some(s.port), None).await;
    ctx.target().map(|t| t.identity).ok_or_else(|| went.err().unwrap_or_else(|| AreaError::not_connected("Connect to one of the two controllers first.")))
}

async fn start(ctx: &Ctx, s: Saved) -> AreaResult {
    let identity = identity(ctx, &s).await?;
    if LIVE.swap(true, SeqCst) { return Err(AreaError::conflict("A move is running already.")) }
    HALT.store(false, SeqCst);
    NOW.lock().unwrap().clear();
    if let Err(e) = state::save(ctx, &s) { LIVE.store(false, SeqCst); return Err(e) }
    state::at_it(ctx);
    let mut r = Run { ctx: ctx.clone(), s, identity };
    let beat = { let ctx = ctx.clone(); tokio::spawn(async move { loop { state::at_it(&ctx); sleep(Duration::from_secs(5)).await } }) };
    let inner = tokio::spawn(async move {
        let _work = c4_ctx::work::begin("the move to a new controller");
        r.go().await;
    });
    let end = ctx.clone();
    tokio::spawn(async move {
        // Also when it broke down in the middle: then the state on the disk says how far it was.
        let _ = inner.await;
        beat.abort();
        let _ = beat.await;
        state::not_at_it(&end);
        LIVE.store(false, SeqCst);
        end.invalidate("");
        if let Some(s) = state::load(&end) { let v = told(&end, s); end.emit(KEY, "done", json!({ "state": v["state"] })) }
    });
    status(ctx)
}

impl Run {
    fn save(&self) -> Result<(), String> { state::save(&self.ctx, &self.s).map_err(|e| format!("What was done could not be written down on this computer: {}", e.message)) }
    fn say(&self, t: impl Into<String>) {
        let t = t.into();
        let mut n = NOW.lock().unwrap();
        if *n == t { return }
        n.clone_from(&t);
        drop(n);
        self.ctx.emit(KEY, "progress", json!({ "now": t }));
    }
    async fn go(&mut self) {
        let back = self.s.is == Whole::GoingBack;
        loop {
            let list = if back { &mut self.s.back } else { &mut self.s.steps };
            let Some(x) = list.iter_mut().find(|x| !x.is.over()) else { self.s.is = if back { Whole::BackDone } else { Whole::Done }; break };
            if HALT.swap(false, SeqCst) { self.s.is = if back { Whole::BackFailed } else { Whole::Stopped }; break }
            x.is = Is::Running;
            x.said.clear();
            let (key, title) = (x.key.clone(), x.title.clone());
            // Nothing is sent that could not be written down first.
            let went = match self.save() { Ok(()) => { self.say(title); self.one(&key).await } Err(e) => Err(e) };
            let (is, said) = match went { Ok(End::Done(t)) => (Is::Done, t), Ok(End::Skip(t)) => (Is::Skipped, t), Ok(End::Hand(t)) => (Is::ByHand, t), Ok(End::Ask(t)) => (Is::Asks, t), Err(e) => (Is::Failed, e) };
            if let Some(x) = self.s.step(&key) { (x.is, x.said) = (is, said) }
            match is { Is::Asks => self.s.is = Whole::Asks, Is::Failed => self.s.is = if back { Whole::BackFailed } else { Whole::Failed }, _ => { let _ = self.save(); self.ctx.emit(KEY, "step", json!({ "key": key })); continue } }
            break;
        }
        self.s.ended = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.s.report = report::write(&self.ctx, &self.s).unwrap_or_default();
        let _ = self.save();
    }
    async fn one(&mut self, key: &str) -> Went {
        match key {
            "backup" => self.backup().await,
            "unregister" => self.unregister().await,
            "clear" => self.clear().await,
            "stop_old" => self.stop_old().await,
            "start_new" => self.start_new().await,
            "connect" => { let new = self.s.new.clone(); self.connect(&new, false).await }
            "restore" => self.restore(false).await,
            "register" => { let new = self.s.new.clone(); self.registered(&new, "Register it with a new code in Tools > Account Services, or in OvrC. Until then phones and remote access do not find it.").await }
            "wires" => self.wires(true).await,
            "zigbee" => self.zigbee().await,
            "proof" => self.proof().await,
            "back_zigbee" => self.back_zigbee().await,
            "back_stop_new" => self.back_stop_new().await,
            "back_start_old" => self.back_start_old().await,
            "back_connect" => { let old = self.s.old.clone(); self.connect(&old, true).await }
            "back_restore" => self.restore(true).await,
            "back_register" => {
                if !self.s.was_registered { return Ok(End::Skip("It was not registered before either.".into())) }
                let old = self.s.old.clone();
                self.registered(&old, "Register it again with a new code in Tools > Account Services, or in OvrC.").await
            }
            "back_wires" => self.wires(false).await,
            _ => Err(format!("This program does not know the step \"{key}\". Update it.")),
        }
    }

    // ------------------------------------------------------------ helpers

    fn line(&self, c: &Side) -> Line { Line::new(&c.address, &self.identity) }
    async fn tools(&self, op: &str, args: Value) -> Result<Value, String> { ask(&self.ctx, "tools", op, args).await.map_err(|e| e.message) }
    /// The session is on this controller, whatever else was opened meanwhile.
    async fn on(&self, host: &str) -> Result<(), String> {
        let there = self.ctx.is_connected() && self.ctx.status()["route"] != "remote" && self.ctx.target().is_some_and(|t| t.host == host);
        if !there { self.ctx.connect(host, Some(self.s.port), Some(self.identity.clone())).await.map_err(|e| format!("{host} could not be reached: {}", e.message))?; }
        let uuid = self.uuid().await?;
        let (old, new) = (&self.s.old, &self.s.new);
        let want = if host == self.s.host { &old.uuid } else if host == new.address { &new.uuid } else { return Ok(()) };
        if !want.is_empty() && !uuid.is_empty() && *want != uuid { return Err(format!("Another controller answers at {host} than before. Nothing was changed on it. Check the addresses of both controllers.")) }
        Ok(())
    }
    async fn uuid(&self) -> Result<String, String> {
        let d = self.ctx.director().await.map_err(|e| e.message)?;
        Ok(decode::director_info(&d.director_info().await.and_then(|r| r.check()).map_err(|e| e.to_string())?.root).uuid)
    }
    /// Where the project is now.
    fn home(&self) -> String { if self.s.did("connect") { self.s.new.address.clone() } else { self.s.host.clone() } }
    /// A backup, a clearing or a restore of the area `tools`, until it is over.
    async fn job(&self, op: &str, args: Value) -> Result<Value, String> {
        let mut v = self.tools(op, args).await?;
        let id = v["id"].clone();
        loop {
            if v["id"] != id { return Err("Another backup or restore began meanwhile, so it is not known how this one ended.".into()) }
            match v["state"].as_str() {
                Some("running") => { let (d, t) = (v["done"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0)); self.say(if t > 0 { format!("{} ({d} of {t})", v["stage"].as_str().unwrap_or("")) } else { v["stage"].as_str().unwrap_or("").to_string() }) }
                Some("done") => return Ok(v),
                _ => return Err(v["error"].as_str().unwrap_or("It did not finish.").to_string()),
            }
            sleep(Duration::from_millis(400)).await;
            v = self.tools("backup_status", json!({})).await?;
        }
    }
    async fn open(&self, c: &Side) -> bool { matches!(timeout(Duration::from_secs(4), tokio::net::TcpStream::connect((c.address.as_str(), self.s.port))).await, Ok(Ok(_))) }
    /// Until the Director of a controller answers, or does not any more.
    async fn until(&self, c: &Side, up: bool, most: Duration) -> bool {
        let began = Instant::now();
        loop {
            if self.open(c).await == up { return true }
            if began.elapsed() >= most { return false }
            let secs = began.elapsed().as_secs();
            self.say(if up { format!("Waiting for the Director of {} to answer ({}:{:02})", c.name, secs / 60, secs % 60) } else { format!("Waiting for the Director of {} to stop", c.name) });
            sleep(Duration::from_secs(3)).await;
        }
    }
    fn most(&self) -> Duration { Duration::from_secs(60 * self.s.wait.max(1)) }

    // ------------------------------------------------------------ there

    async fn backup(&mut self) -> Went {
        self.on(&self.s.host).await?;
        let v = self.job("backup_start", json!({ "note": format!("Before the move to {}", self.s.new.name) })).await?;
        if v["complete"] != true { return Err("Something is missing in the backup, so nothing was changed. Tools > Backup and Restore shows what.".into()) }
        let name = v["name"].as_str().unwrap_or("").to_string();
        self.good(&name).await?;
        let dir = self.ctx.data_dir(KEY).map_err(|e| e.message)?;
        let file = self.tools("backup_copy", json!({ "name": name, "folder": dir.to_string_lossy() })).await?["file"].as_str().unwrap_or("").to_string();
        (self.s.backup, self.s.file) = (name, file);
        Ok(End::Done(format!("Backed up and checked. It is \"{}\" in Tools > Backup and Restore.", self.s.backup)))
    }
    /// The backup is whole, and could be put back.
    async fn good(&self, name: &str) -> Result<(), String> {
        if name.is_empty() { return Err("There is no backup. Nothing was changed.".into()) }
        let v = self.tools("restore_check", json!({ "name": name })).await?;
        if v["can"] == true { Ok(()) } else { Err(format!("The backup cannot be put back, so nothing more is changed. {}", v["why_not"].as_str().unwrap_or(""))) }
    }
    async fn unregister(&mut self) -> Went {
        self.on(&self.s.host).await?;
        let v = self.tools("account_state", json!({})).await?;
        let o = &self.s.old.name;
        Ok(match v["registered"].as_str() {
            Some("no") => End::Done(format!("{o} is not registered any more, or never was.")),
            Some("yes") => { self.s.was_registered = true; End::Ask(format!("Unregister {o} now: in Tools > Account Services, or in OvrC if it was registered there. Then press Continue.")) }
            _ => End::Ask(format!("It cannot be told whether {o} is registered. Look in OvrC. If it is, unregister it there. Then press I Did It.")),
        })
    }
    async fn clear(&mut self) -> Went {
        self.on(&self.s.host).await?;
        self.good(&self.s.backup).await?;
        let before = self.s.cleared;
        self.s.cleared = true;
        self.save()?;
        match self.job("project_clear", json!({ "confirm": true })).await {
            Ok(_) => Ok(End::Done(format!("{} has no project any more. It was read back.", self.s.old.name))),
            Err(e) => { if e.starts_with("Nothing was changed.") { self.s.cleared = before } Err(e) }
        }
    }
    async fn stop_old(&mut self) -> Went {
        self.ctx.disconnect().await;
        sleep(PAUSE).await;
        let (old, line) = (self.s.old.clone(), self.line(&self.s.old));
        let bad = |e: String| format!("The System Manager of {}: {e}.", old.name);
        let there = line.services().await.map_err(bad)?;
        for n in SERVICES {
            if there.get(n) != Some(&true) { continue }
            if !self.s.off_old.iter().any(|x| x == n) { self.s.off_old.push(n.into()) }
            self.save()?;
            line.set(n, false).await.map_err(bad)?;
            sleep(PAUSE).await;
        }
        if !self.until(&old, false, Duration::from_secs(60)).await { return Err(format!("The Director of {} is switched off, but still answers. Two Directors must not run the same house, so it stops here.", old.name)) }
        Ok(End::Done(format!("The Director of {} is off and does not answer any more.", old.name)))
    }
    async fn start_new(&mut self) -> Went {
        let (new, line) = (self.s.new.clone(), self.line(&self.s.new));
        let bad = |e: String| format!("The System Manager of {}: {e}.", new.name);
        let there = line.services().await.map_err(bad)?;
        if !there.contains_key("director") { return Err(format!("{} has no Director.", new.name)) }
        let broker = there.get("broker").copied();
        if self.s.broker_was.is_none() { self.s.broker_was = broker }
        if broker == Some(true) { self.save()?; line.set("broker", false).await.map_err(bad)?; sleep(PAUSE).await }
        for n in ["director", "broker", SERVICES[1], SERVICES[2], SERVICES[3]] {
            let Some(on) = there.get(n) else { continue };
            // The broker is off now, whatever it was.
            if n != "broker" && *on { continue }
            let was = if n == "broker" { self.s.broker_was == Some(true) } else { false };
            if !was && !self.s.on_new.iter().any(|x| x == n) { self.s.on_new.push(n.into()) }
            self.save()?;
            line.set(n, true).await.map_err(bad)?;
            sleep(PAUSE).await;
        }
        if !self.until(&new, true, self.most()).await { return Err(format!("The Director of {} is switched on, but did not answer within {}.", new.name, many(self.s.wait as usize, "minute"))) }
        Ok(End::Done(format!("The Director of {} is on and answers.", new.name)))
    }
    async fn connect(&mut self, to: &Side, back: bool) -> Went {
        if back && self.ctx.is_connected() && self.on(&to.address).await.is_ok() { return Ok(End::Done(format!("Connected to {}.", to.name))) }
        if !is_ip(&to.address) && to.address.is_empty() { return Err(format!("The address of {} is not known.", to.name)) }
        let end = Instant::now() + self.most();
        let uuid = loop {
            // It answers on the network some time before it takes a connection.
            let went = match self.ctx.connect(&to.address, Some(self.s.port), Some(self.identity.clone())).await { Ok(_) => self.uuid().await, Err(e) => Err(e.message) };
            match went { Ok(u) => break u, Err(e) if Instant::now() > end => return Err(format!("{} could not be opened: {e}", to.name)), Err(_) => { self.say(format!("Waiting until {} lets us in", to.name)); sleep(Duration::from_secs(3)).await } }
        };
        let old = &self.s.old.uuid;
        let wrong = if back { !old.is_empty() && !uuid.is_empty() && uuid != *old } else { !uuid.is_empty() && uuid == *old };
        if wrong { self.ctx.disconnect().await; return Err(format!("At {} another controller answers than {}. Nothing was changed on it. Check the addresses of both controllers.", to.address, to.name)) }
        if !back { self.s.new.uuid = uuid }
        Ok(End::Done(format!("Connected to {} at {}.", to.name, to.address)))
    }
    /// Put the backup on the new controller, or back on the old one.
    async fn restore(&mut self, back: bool) -> Went {
        let to = if back { self.s.old.clone() } else { self.s.new.clone() };
        if back && !self.s.cleared { return Ok(End::Skip(format!("The project of {} was never touched.", to.name))) }
        self.on(&to.address).await?;
        let before = self.s.filled;
        if !back { self.s.filled = true; self.save()? }
        let went = self.job("restore_start", json!({ "name": self.s.backup, "confirm": true })).await;
        // A controller with another time zone starts again by itself once the project is on it.
        let zones = (&self.s.old.timezone, &self.s.new.timezone);
        let restarts = !back && zones.0 != zones.1 && !zones.0.is_empty() && !zones.1.is_empty();
        if restarts && (went.is_ok() || went.as_ref().is_err_and(|e| e.contains("was sent"))) {
            if self.until(&to, false, Duration::from_secs(120)).await && !self.until(&to, true, self.most()).await { return Err(format!("{} started again after the project was put on it, and does not answer yet. Press Continue when it is back.", to.name)) }
            self.connect(&to, false).await?;
        } else if let Err(e) = &went {
            if !back && (e.starts_with("Nothing was changed.") || e.starts_with("The project was not changed.")) { self.s.filled = before }
            return Err(e.clone());
        }
        self.whole().await?;
        // The proof that does not come from the restore itself.
        let v = self.tools("restore_check", json!({ "name": self.s.backup })).await?;
        let of = |f: &dyn Fn(&str) -> bool| -> u64 { v["kinds"].as_array().into_iter().flatten().filter(|k| k["kind"].as_str().is_some_and(f)).filter_map(|k| k["differences"].as_u64()).sum() };
        // The controller may write a connection down at its other end, which the comparison counts as two differences.
        let xml = |name: String| { let ctx = self.ctx.clone(); async move { c4_area_tools::backup::project_xml(&ctx, &name).await.map_err(|e| e.message).map(|t| joins(&t)) } };
        let same = of(&|k| k == "connections") == 0 || { let (a, b) = (xml("live".into()).await?, xml(self.s.backup.clone()).await?); a.as_ref().is_some_and(|a| !a.is_empty()) && a == b };
        let (hard, soft) = (of(&|k| k != "settings" && !(same && k == "connections")), of(&|k| k == "settings"));
        if hard > 0 { return Ok(End::Ask(format!("The project is on {}, but {} different from the backup. Look at it in Tools > Backup and Restore > Compare. Press I Did It to go on, or Go Back.", to.name, if hard == 1 { "1 thing is".to_string() } else { format!("{hard} things are") }))) }
        if back { self.s.is_back() }
        Ok(End::Done(format!("The project is on {} and is the same as in the backup.{}", to.name, if soft > 0 { format!(" {} of drivers changed by themselves.", many(soft as usize, "setting")) } else { String::new() })))
    }
    /// Both controllers are in the project that is open.
    async fn whole(&self) -> Result<(), String> {
        let items = self.ctx.items_fresh().await.map_err(|e| e.message)?;
        if [self.s.old.id, self.s.new.id].iter().all(|i| items.by_id(*i).is_some()) { Ok(()) } else { Err("The project was sent, but the controller does not show it.".into()) }
    }
    async fn registered(&mut self, c: &Side, by_hand: &str) -> Went {
        self.on(&c.address).await?;
        let v = self.tools("account_state", json!({})).await;
        Ok(if v.is_ok_and(|v| v["registered"] == "yes") { End::Done(format!("{} is registered.", c.name)) } else { End::Hand(format!("{} is not registered yet. {by_hand}", c.name)) })
    }

    // ------------------------------------------------------------ connections

    /// Where a connection is now, read from both controllers.
    async fn place(&self, w: &Wire) -> Result<At, String> {
        for (p, at) in [(w.new, At::New), (w.old, At::Old)] {
            let v = ask(&self.ctx, "connections", "bindings", json!({ "id": p.0, "parts": false })).await.map_err(|e| e.message)?;
            if joined(&v, p, w.other) { return Ok(at) }
        }
        Ok(At::Nowhere)
    }
    async fn wire(&self, op: &str, args: Value) -> Result<(), String> { ask(&self.ctx, "connections", op, args).await.map(|_| ()).map_err(|e| e.message) }
    async fn shift(&self, w: &Wire, there: bool) -> Result<At, String> {
        let (from, to, want) = if there { (w.old, w.new, At::New) } else { (w.new, w.old, At::Old) };
        let now = self.place(w).await?;
        if now == want { return Ok(now) }
        let join = |p: (i64, i64), replace: bool| json!({ "device": p.0, "binding": p.1, "to_device": w.other.0, "to_binding": w.other.1, "class": w.class, "replace": replace });
        let went = if w.output { self.wire("connect", join(to, now != At::Nowhere)).await } else {
            let off = if now == At::Nowhere { Ok(()) } else { self.wire("disconnect", json!({ "device": from.0, "binding": from.1, "from_device": w.other.0, "from_binding": w.other.1 })).await };
            match off { Ok(()) => self.wire("connect", join(to, false)).await, e => e }
        };
        let mut at = self.place(w).await?;
        if at == want { return Ok(at) }
        let why = went.err().unwrap_or_else(|| "it does not show up".into());
        // Half done is worse than not done: it goes back to where it was.
        if at == At::Nowhere && now != At::Nowhere { let _ = self.wire("connect", join(from, false)).await; at = self.place(w).await? }
        Err(format!("{why}{}", if at == At::Nowhere { " It is on neither controller now." } else { " It is where it was." }))
    }
    async fn wires(&mut self, there: bool) -> Went {
        self.on(&if there { self.home() } else { self.s.host.clone() }).await?;
        let want = if there { At::New } else { At::Old };
        let todo: Vec<usize> = self.s.wires.iter().enumerate().filter(|(_, w)| w.at != At::Left && w.at != want).map(|(i, _)| i).collect();
        for (n, i) in todo.iter().enumerate() {
            let w = self.s.wires[*i].clone();
            self.say(format!("Connection {} of {}: {}", n + 1, todo.len(), w.other_name));
            match self.shift(&w, there).await {
                Ok(at) => { let x = &mut self.s.wires[*i]; (x.at, x.said) = (at, String::new()) }
                Err(e) => {
                    let at = self.place(&w).await.unwrap_or(w.at);
                    let x = &mut self.s.wires[*i];
                    (x.at, x.said) = (at, e.clone());
                    return Err(format!("The connection of {} could not be moved: {e} {n} of {} are done.", w.other_name, todo.len()));
                }
            }
            self.save()?;
        }
        let (left, alone) = (self.s.wires.iter().filter(|w| w.at == At::Left).count(), self.s.alone.len());
        let mut t = if todo.is_empty() { "There was nothing to move.".to_string() } else { format!("{} moved and read back.", many(todo.len(), "connection")) };
        if there && left > 0 { t += &format!(" {left} stayed where you wanted.") }
        if there && alone > 0 { t += &format!(" {} found no place on the new controller: connect {} by hand. The report lists {}.", many(alone, "connection"), if alone == 1 { "it" } else { "them" }, if alone == 1 { "it" } else { "them" }) }
        Ok(End::Done(t))
    }

    // ------------------------------------------------------------ Zigbee

    async fn zigbee(&mut self) -> Went {
        self.on(&self.home()).await?;
        let (o, n) = (self.s.old.clone(), self.s.new.clone());
        match self.s.mesh {
            Mesh::None => return Ok(End::Skip(format!("{} runs no Zigbee network.", o.name))),
            _ if !rules::has_zigbee(&n.kind) => return Ok(End::Hand(format!("{} has no Zigbee radio. If {} runs a Zigbee network, choose another controller for it.", n.name, o.name))),
            Mesh::Three => return Ok(End::Hand(zigbee::by_hand(&o.name, &n.name))),
            Mesh::Unknown => return Ok(End::Hand(format!("Look in Tools > Zigbee whether {} runs a Zigbee network. If it does: {}", o.name, zigbee::by_hand(&o.name, &n.name)))),
            Mesh::Classic => {}
        }
        if zigbee::leads(&self.ctx, n.id).await && !zigbee::leads(&self.ctx, o.id).await { self.s.mesh_moved = true; return Ok(End::Done(format!("{} leads the Zigbee network already.", n.name))) }
        self.say("Moving the Zigbee network. This can take two minutes.");
        let went = zigbee::go(&self.ctx, o.id, n.id).await;
        self.s.mesh_moved = went.is_ok() || zigbee::leads(&self.ctx, n.id).await;
        went.map(End::Done)
    }
    async fn back_zigbee(&mut self) -> Went {
        if !self.s.mesh_moved { return Ok(End::Skip("The Zigbee network was not moved.".into())) }
        let (o, n) = (self.s.old.clone(), self.s.new.clone());
        let went = match self.on(&self.home()).await { Ok(()) => zigbee::go(&self.ctx, n.id, o.id).await, Err(e) => Err(e) };
        // The project matters more: the way back does not stop at this.
        Ok(match went { Ok(t) => { self.s.mesh_moved = false; End::Done(t) } Err(e) => End::Hand(format!("{e} {}", zigbee::by_hand(&n.name, &o.name))) })
    }

    // ------------------------------------------------------------ the end, and back

    async fn proof(&mut self) -> Went {
        self.on(&self.home()).await?;
        self.whole().await?;
        let mut lost = vec![];
        for i in 0..self.s.wires.len() {
            if self.s.wires[i].at == At::Left { continue }
            let at = self.place(&self.s.wires[i]).await?;
            self.s.wires[i].at = at;
            if at != At::New { lost.push(self.s.wires[i].other_name.clone()) }
        }
        if !lost.is_empty() {
            // Continue then moves them again, and does not only look again.
            if let Some(x) = self.s.step("wires") { x.is = Is::Waiting; x.said.clear() }
            return Err(format!("{} not on {}: {}. Continue moves {} again.", if lost.len() == 1 { "1 connection is".to_string() } else { format!("{} connections are", lost.len()) }, self.s.new.name, lost.join(", "), if lost.len() == 1 { "it" } else { "them" }));
        }
        if self.s.moves.project && self.open(&self.s.old).await { return Err(format!("The Director of {} answers again. Two Directors must not run the same house. Turn it off in Tools > Services, or unplug it, then press Continue.", self.s.old.name)) }
        Ok(End::Done(if self.s.moves.project { format!("{} runs the project. {} is off.", self.s.new.name, self.s.old.name) } else { "Everything that was moved is where it belongs.".into() }))
    }
    async fn back_stop_new(&mut self) -> Went {
        if self.s.on_new.is_empty() && self.s.broker_was.is_none() { return Ok(End::Skip("Nothing was started on the new controller.".into())) }
        self.ctx.disconnect().await;
        sleep(PAUSE).await;
        let (new, line) = (self.s.new.clone(), self.line(&self.s.new));
        let there = match line.services().await {
            Ok(t) => t,
            Err(_) if !self.open(&new).await => return Ok(End::Hand(format!("{} does not answer at all. Unplug it and leave it unplugged: two Directors must not run the same house.", new.name))),
            Err(e) => return Err(format!("The Director of {} runs and cannot be switched off: {e}. Unplug it, then press Go Back again.", new.name)),
        };
        for n in self.s.on_new.clone().iter().rev() {
            if there.get(n) == Some(&true) { line.set(n, false).await.map_err(|e| format!("The System Manager of {}: {e}.", new.name))?; sleep(PAUSE).await }
        }
        // It was switched off for the start, and the start may have failed right after.
        if self.s.broker_was == Some(true) && there.get("broker") == Some(&false) { line.set("broker", true).await.map_err(|e| format!("The System Manager of {}: {e}.", new.name))? }
        if self.s.on_new.iter().any(|n| n == "director") && !self.until(&new, false, Duration::from_secs(60)).await { return Err(format!("The Director of {} is switched off, but still answers. Unplug it, then press Go Back again.", new.name)) }
        self.s.on_new.clear();
        self.s.broker_was = None;
        Ok(End::Done(format!("What was started on {} is off again.", new.name)))
    }
    async fn back_start_old(&mut self) -> Went {
        if self.s.off_old.is_empty() { return Ok(End::Skip("Nothing was stopped on the old controller.".into())) }
        let (old, line) = (self.s.old.clone(), self.line(&self.s.old));
        let bad = |e: String| format!("The System Manager of {}: {e}.", old.name);
        let there = line.services().await.map_err(bad)?;
        for n in &self.s.off_old { if there.get(n) == Some(&false) { line.set(n, true).await.map_err(bad)?; sleep(PAUSE).await } }
        if !self.until(&old, true, self.most()).await { return Err(format!("The Director of {} is switched on, but did not answer within {}.", old.name, many(self.s.wait as usize, "minute"))) }
        self.s.off_old.clear();
        Ok(End::Done(format!("The Director of {} runs again.", old.name)))
    }
}
/// Every connection of a project file, whichever end it is written at.
fn joins(xml: &str) -> Option<BTreeSet<[(i64, i64); 2]>> {
    let root = Element::parse(xml).ok()?;
    let end = |e: &Element| Some((e.child_text("deviceid")?.trim().parse().ok()?, e.child_text("bindingid")?.trim().parse().ok()?));
    // `boundconsumers` holds a list of `bound`, `boundprovider` may be the other end itself.
    let others = |b: &Element| -> Vec<(i64, i64)> { b.iter("bound").chain(b.children_named("boundprovider")).filter_map(end).collect() };
    Some(root.iter("boundbinding").flat_map(|b| others(b).into_iter().filter_map(|o| { let mut p = [end(b)?, o]; p.sort_unstable(); Some(p) }).collect::<Vec<_>>()).collect())
}
/// Is this point joined to that one?
fn joined(v: &Value, p: (i64, i64), other: (i64, i64)) -> bool {
    v["points"].as_array().into_iter().flatten().filter(|x| x["device_id"] == p.0 && x["binding_id"] == p.1).flat_map(|x| x["bound"].as_array().into_iter().flatten()).any(|b| b["device_id"] == other.0 && b["binding_id"] == other.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Moves;
    use crate::wires::Alone;

    fn ctx(dir: &std::path::Path) -> Ctx { Ctx::new(c4_ctx::CtxConfig { data_dir: dir.into(), auto_connect: false, ..Default::default() }) }
    fn side(id: i64, name: &str) -> Side { Side { id, name: name.into(), model: "EA-3".into(), kind: "ea3".into(), address: format!("192.0.2.{id}"), version: "4.3.0".into(), ..Default::default() } }
    fn saved(is: Whole) -> Saved {
        let mut s = Saved { id: "x".into(), project: "Example House".into(), old: side(1, "Rack Old"), new: side(2, "Rack New"), host: "192.0.2.1".into(), port: 5021, moves: Moves { project: true, wires: true, zigbee: true }, is, backup: "b1".into(), wait: 1, ..Default::default() };
        s.steps = plan::steps(&s, "yes");
        s
    }
    fn at(s: &mut Saved, key: &str, is: Is) { for x in &mut s.steps { if x.key == key { x.is = is; break } x.is = Is::Done } }

    #[test]
    fn a_crash_is_told_and_can_be_continued_or_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(dir.path());
        assert_eq!(status(&c).unwrap()["state"], "none");
        let mut s = saved(Whole::Running);
        at(&mut s, "restore", Is::Running);
        (s.cleared, s.filled, s.off_old, s.on_new) = (true, true, vec!["director".into()], vec!["director".into()]);
        state::save(&c, &s).unwrap();
        assert_eq!(state::load(&c).unwrap(), s);
        let v = status(&c).unwrap();
        assert_eq!((&v["state"], &v["can_go_on"], &v["can_go_back"]), (&json!("broken_off"), &json!(true), &json!(true)));
        assert!(v["old_is"].as_str().unwrap().contains("in the backup") && v["new_is"].as_str().unwrap().contains("only a part"), "{v:#}");
        // Another program that is at it has left its mark a moment ago.
        state::at_it(&c);
        assert_eq!(status(&c).unwrap()["state"], "running");
        assert!(free(&c).is_err());
        state::not_at_it(&c);
        assert!(free(&c).is_ok());
    }
    #[tokio::test]
    async fn nothing_begins_without_a_yes_or_over_an_unfinished_move() {
        let dir = tempfile::tempdir().unwrap();
        let c = ctx(dir.path());
        assert_eq!(resume(&c, &Args::new(json!({}))).await.unwrap_err().code, "not_found");
        state::save(&c, &saved(Whole::Failed)).unwrap();
        for e in [resume(&c, &Args::new(json!({}))).await, rollback(&c, &Args::new(json!({}))).await, put_away(&c, &Args::new(json!({})))] { assert_eq!(e.unwrap_err().code, "needs_confirm") }
        assert!(run(&c, &Args::new(json!({ "from": 1, "to": 2, "confirm": true }))).await.unwrap_err().message.contains("not finished"));
        // A failed step cannot be waved through, only the last one that a person can do elsewhere.
        assert!(resume(&c, &Args::new(json!({ "confirm": true, "go_on": true }))).await.unwrap_err().message.contains("cannot be left out"));
        put_away(&c, &Args::new(json!({ "confirm": true }))).unwrap();
        assert!(state::load(&c).is_none());
    }
    #[test]
    fn both_controllers_are_described_at_every_point() {
        let mut s = saved(Whole::Failed);
        assert!(s.stand().0.contains("whole project and runs it") && s.stand().1.contains("not changed"));
        s.cleared = true;
        assert!(s.stand().0.contains("only a part"));
        s.off_old = vec!["director".into()];
        s.on_new = vec!["director".into()];
        assert!(s.stand().0.contains("Director is off") && s.stand().1.contains("does not have the project yet"));
        s.filled = true;
        at(&mut s, "wires", Is::Failed);
        assert!(s.stand().1.contains("has the project and runs it"));
        s.is = Whole::BackDone;
        assert!(s.stand().0.contains("has its project back"));
        s.is = Whole::BackFailed;
        assert!(s.way().contains("\"b1\"") && s.way().contains("192.0.2.1"));
        assert_eq!(way_back(&s).iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["back_zigbee", "back_stop_new", "back_start_old", "back_connect", "back_restore", "back_register"]);
        s.moves.project = false;
        assert_eq!(way_back(&s).iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["back_zigbee", "back_wires"]);
    }
    #[test]
    fn the_report_names_what_is_left() {
        let mut s = saved(Whole::Done);
        for x in &mut s.steps { x.is = Is::Done }
        let x = s.step("zigbee").unwrap();
        (x.is, x.said) = (Is::ByHand, zigbee::by_hand("Rack Old", "Rack New"));
        s.alone.push(Alone { old_name: "IR Blaster".into(), other_name: "Den > TV".into(), class: "IR_OUT".into(), why: "The new controller has no free connection of this sort.".into() });
        let t = report::text(&s);
        for w in ["Finished.", "[BY HAND]", "Migration Wizard, choose Rack Old as source and Rack New as target", "Connect by hand: Den > TV (IR_OUT) was on \"IR Blaster\""] { assert!(t.contains(w), "{w}\n{t}") }
    }
    #[test]
    fn a_connection_is_the_same_from_either_end() {
        let x = |d: i64, b: i64, e: i64, f: i64| joins(&format!("<currentstate><bindings><boundbinding><deviceid>{d}</deviceid><bindingid>{b}</bindingid><boundconsumers><bound><deviceid>{e}</deviceid><bindingid>{f}</bindingid></bound></boundconsumers></boundbinding></bindings></currentstate>")).unwrap();
        assert_eq!(x(93, 1, 201, 100), x(201, 100, 93, 1));
        assert_ne!(x(93, 1, 201, 100), x(93, 1, 201, 101));
        assert!(x(93, 1, 201, 100).len() == 1 && joins("no project").is_none());
    }
    #[test]
    fn a_connection_is_found_by_both_its_ends() {
        let v = json!({ "points": [{ "device_id": 1, "binding_id": 13, "bound": [{ "device_id": 50, "binding_id": 1 }] }] });
        assert!(joined(&v, (1, 13), (50, 1)) && !joined(&v, (1, 13), (50, 2)) && !joined(&v, (1, 14), (50, 1)));
    }
}
