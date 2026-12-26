//! A report: kept on disk as it happened, cleaned when it is shown or sent.
use crate::disk::write_private;
use crate::scrub::{Clean, Names};
use area::log::{Entry, Filter, Level, Source, log};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Written by a person.
    Problem,
    /// Something in the program stopped with an error.
    Crash,
    /// The program was gone without closing: killed, or stopped by the system.
    Gone,
    /// The window did not answer for a long time.
    Frozen,
}
impl Kind { pub fn name(self) -> &'static str { match self { Kind::Problem => "Problem", Kind::Crash => "Crash", Kind::Gone => "Stopped suddenly", Kind::Frozen => "Window frozen" } } }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "is")]
pub enum State {
    /// Shown to the user, not released yet.
    Draft,
    Waiting,
    Sent { issue: u64, url: String },
    /// The form of the public page was opened with it. Whether the person pressed Create there is not known here.
    Opened,
    /// Will not go by itself; `why` says what is in the way.
    Held { why: String },
}

/// A line of the log, as it is kept in a report file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept { ms: u64, level: u8, source: String, area: String, op: String, took: Option<u32>, text: String, cause: u64, count: u32 }
impl From<&Entry> for Kept { fn from(e: &Entry) -> Kept { Kept { ms: e.ms, level: e.level as u8, source: format!("{:?}", e.source), area: e.area.clone(), op: e.op.clone(), took: e.took, text: e.text.clone(), cause: e.cause, count: e.count } } }
impl Kept {
    fn entry(&self) -> Entry {
        let level = [Level::Debug, Level::Info, Level::Warn, Level::Error][self.level.min(3) as usize];
        let source = match self.source.as_str() { "Ui" => Source::Ui, "Op" => Source::Op, "Director" => Source::Director, "Mcp" => Source::Mcp, _ => Source::App };
        Entry { seq: 0, ms: self.ms, level, source, area: self.area.clone(), op: self.op.clone(), took: self.took, text: self.text.clone(), cause: self.cause, count: self.count }
    }
}

/// What leaves the computer, word for word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ready { pub title: String, pub body: String, pub log: String, /** The names of the system were not known, so only times and codes are in it. */ pub strict: bool }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub id: String,
    pub kind: Kind,
    pub ms: u64,
    pub note: String,
    pub app: String,
    pub computer: String,
    /// OS version of the controller, if one was connected.
    pub controller: String,
    /// When the last session began. 0: never connected.
    pub connected: u64,
    pub place: String,
    pub message: String,
    pub frames: String,
    pub entries: Vec<Kept>,
    pub signature: String,
    pub count: u32,
    pub state: State,
    /// It was tried before, so it may be there already.
    pub tried: bool,
    pub ready: Option<Ready>,
}

pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }
pub fn version() -> &'static str { env!("CARGO_PKG_VERSION") }
/// Lines of the log that go into a report.
const LINES: usize = 3000;

impl Report {
    pub fn new(kind: Kind, note: &str, message: &str, place: &str, frames: &str) -> Report {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let ms = now();
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let salt = hex(&Sha256::digest(format!("{ms} {} {n}", std::process::id())), 2);
        let at = chrono::DateTime::from_timestamp_millis(ms as i64).unwrap_or_default();
        Report {
            id: format!("{}-{salt}", at.format("%Y%m%d-%H%M%S")), kind, ms, note: note.trim().into(), app: version().into(), computer: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH), controller: String::new(), connected: 0,
            place: place.into(), message: message.into(), frames: frames.into(), entries: vec![], signature: signature(kind, message, place), count: 1, state: State::Waiting, tried: false, ready: None,
        }
    }
    /// With what the program did last.
    pub fn with_log(self) -> Report { let e = log().find(&Filter::default(), LINES); self.with_entries(e.iter().map(Kept::from).collect()) }
    pub fn with_entries(mut self, e: Vec<Kept>) -> Report {
        self.connected = e.iter().rev().find(|e| e.op == "session" && e.text.starts_with("connected")).map_or(0, |e| e.ms);
        // The time in the file is cut to whole milliseconds, and so is the time names were read.
        self.entries = e;
        self
    }
    /// The file the log goes to in the repository.
    pub fn log_path(&self) -> String { format!("reports/{}/{}.log", &self.id[..4], self.id) }

    /// Clean it. An error means that it must not be sent.
    pub fn clean(&self, names: &Names) -> Result<Ready, String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.clean_now(names))).unwrap_or_else(|_| Err("The report could not be cleaned. It was not sent.".into()))
    }
    fn clean_now(&self, names: &Names) -> Result<Ready, String> {
        let mut c = Clean::new(names);
        c.strict = self.connected > 0 && names.learned < self.connected;
        let all: Vec<Entry> = self.entries.iter().map(Kept::entry).collect();
        c.learn_entries(&all);
        let lines: Vec<(usize, String)> = all.iter().enumerate().map(|(i, e)| (i, cut(&c.entry(e), 700))).collect();
        let own = |c: &mut Clean, s: &str| c.mark(s);
        let what = if self.kind == Kind::Problem { c.text(&self.note) } else if c.strict { c.mark("The text of the error is left out.") } else { c.message(&self.message) };
        let place = own(&mut c, &self.place);
        let mut title = match self.kind { Kind::Problem => cut(what.lines().next().unwrap_or(""), 80), Kind::Crash => { let a = own(&mut c, "Crash: "); let b = own(&mut c, " at "); format!("{a}{}{b}{place}", cut(what.lines().next().unwrap_or(""), 80)) } k => own(&mut c, k.name()) };
        if title.trim().is_empty() { title = own(&mut c, "Problem without a description") }
        let mut body = String::new();
        let mut part = |c: &mut Clean, head: &str, text: String, code: bool| if !text.trim().is_empty() {
            let h = c.mark(format!("## {head}\n\n{}", if code { "```\n" } else { "" }));
            let e = c.mark(if code { "\n```\n\n" } else { "\n\n" });
            body.push_str(&h); body.push_str(&if code { text.replace("```", "'''") } else { text.replace('@', "@\u{200b}") }); body.push_str(&e);
        };
        let what = if what.is_empty() { c.mark(self.kind.name()) } else { what };
        part(&mut c, "What happened", what, false);
        let at = chrono::DateTime::from_timestamp_millis(self.ms as i64).unwrap_or_default();
        let about = c.mark(format!("- Kind: {}\n- Version: {}\n- Computer: {}\n- Controller OS: {}\n- When: {} UTC\n- Report: {}\n- Log: `{}` in this repository{}", self.kind.name(), self.app, self.computer, if self.controller.is_empty() { "not connected" } else { &self.controller }, at.format("%Y-%m-%d %H:%M:%S"), self.id, self.log_path(), if c.strict { "\n- Details are left out: the names of this system were not known, so they could not be replaced" } else { "" }));
        part(&mut c, "Program", about, false);
        let pick = |f: &dyn Fn(&Entry) -> bool, n: usize| { let mut v: Vec<&str> = lines.iter().rev().filter(|(i, _)| f(&all[*i])).take(n).map(|(_, l)| l.as_str()).collect(); v.reverse(); v.join("\n") };
        part(&mut c, "Last steps", pick(&|e| e.source == Source::Ui || e.source == Source::Mcp, 30), true);
        part(&mut c, "Errors", pick(&|e| e.level == Level::Error, 20), true);
        let frames = c.frames(&self.frames);
        part(&mut c, "Where it stopped", frames, true);
        let log = lines.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>().join("\n");
        let (title, body, mut log) = (c.finish(&title)?, c.finish(&body)?, c.finish(&log)?);
        if log.is_empty() { log = "The log was empty.".into() }
        if log.len() > 900_000 { let mut a = log.len() - 900_000; while !log.is_char_boundary(a) { a += 1 } log = format!("(the beginning is left out)\n{}", &log[a..]) }
        // The marker lets a second try find the first one.
        let body = format!("{}\n<!-- report:{} -->\n", cut(&body, 58_000), self.id);
        Ok(Ready { title: cut(&title, 200).replace('\n', " "), body, log: log + "\n", strict: c.strict })
    }
}
fn cut(s: &str, n: usize) -> String { if s.chars().count() <= n { s.to_string() } else { s.chars().take(n).collect::<String>() + "..." } }
fn hex(b: &[u8], n: usize) -> String { b.iter().take(n).map(|b| format!("{b:02x}")).collect() }
/// The same crash gives the same letters, whatever ids and names were in its message.
fn signature(kind: Kind, message: &str, place: &str) -> String {
    let m = regex::Regex::new(r#""[^"]*"|'[^']*'|\d+"#).unwrap().replace_all(message.lines().next().unwrap_or(""), "*").into_owned();
    // A line number moves with every version; the file does not.
    let file = place.split(':').next().unwrap_or("");
    hex(&Sha256::digest(format!("{kind:?}|{file}|{m}")), 5)
}

/// The reports on this computer.
#[derive(Clone)]
pub struct Store(pub PathBuf);
impl Store {
    fn path(&self, id: &str) -> Option<PathBuf> { (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| self.0.join(format!("{id}.json"))) }
    pub fn get(&self, id: &str) -> Option<Report> { serde_json::from_slice(&std::fs::read(self.path(id)?).ok()?).ok() }
    pub fn put(&self, r: &Report) -> std::io::Result<()> { write_private(&self.path(&r.id).ok_or_else(|| std::io::Error::other("not a report"))?, &serde_json::to_vec(r)?) }
    pub fn remove(&self, id: &str) -> bool { self.path(id).is_some_and(|p| std::fs::remove_file(p).is_ok()) }
    /// Newest first.
    pub fn all(&self) -> Vec<Report> {
        let mut v: Vec<Report> = std::fs::read_dir(&self.0).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()).collect();
        v.sort_by(|a, b| b.ms.cmp(&a.ms).then_with(|| b.id.cmp(&a.id)));
        v
    }
    /// Keep a crash. The same one waiting already only counts up.
    pub fn add_crash(&self, r: Report) -> std::io::Result<String> {
        if let Some(mut old) = self.all().into_iter().find(|o| o.id != r.id && o.kind != Kind::Problem && o.signature == r.signature && matches!(o.state, State::Waiting | State::Held { .. })) {
            old.count += r.count;
            old.ms = r.ms;
            self.put(&old)?;
            self.remove(&r.id);
            return Ok(old.id);
        }
        self.put(&r)?;
        Ok(r.id)
    }
    /// Sent ones go after 90 days or when there are more than 200; drafts nobody sent after a day.
    pub fn tidy(&self) {
        const DAY: u64 = 86_400_000;
        let mut sent = 0;
        for r in self.all() {
            let old = now().saturating_sub(r.ms);
            let go = match r.state { State::Sent { .. } | State::Opened => { sent += 1; sent > 200 || old > 90 * DAY } State::Draft => old > DAY, _ => false };
            if go { self.remove(&r.id); }
        }
    }
}

/// The lines of the log file since `from`, for a program that is gone.
pub fn from_file(dir: &Path, from: u64) -> Vec<Kept> {
    static LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}) (Debug|Info|Warn|Error) +(Ui|Op|Director|Mcp|App) +#\d+ <(\d+) (?:([a-z][a-z0-9_-]*)/)?(double click|\S+) ?(.*?)(?: \((\d+) ms\))?$").unwrap());
    let mut text = std::fs::read(dir.join("composer.1.log")).unwrap_or_default();
    text.extend(std::fs::read(dir.join("composer.log")).unwrap_or_default());
    let text = String::from_utf8_lossy(&text);
    let mut v: Vec<Kept> = text.lines().rev().take(LINES * 2).filter_map(|l| {
        let c = LINE.captures(l)?;
        let at = chrono::NaiveDateTime::parse_from_str(&c[1], "%Y-%m-%d %H:%M:%S%.3f").ok()?.and_local_timezone(chrono::Local).earliest()?.timestamp_millis() as u64;
        let level = match &c[2] { "Debug" => 0, "Info" => 1, "Warn" => 2, _ => 3 };
        Some(Kept { ms: at, level, source: c[3].into(), area: c.get(5).map_or("", |m| m.as_str()).into(), op: c[6].into(), took: c.get(8).and_then(|m| m.as_str().parse().ok()), text: c[7].into(), cause: c[4].parse().unwrap_or(0), count: 1 })
    }).take_while(|k| k.ms + 1000 >= from).take(LINES).collect();
    v.reverse();
    v
}
